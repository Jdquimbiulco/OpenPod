//! Motor de sincronización de música hacia el iPod mediante el protocolo oficial
//! Apple AirTraffic (`com.apple.atc`) + AFC + firma Grappa (`.cig`).
//!
//! Usa siempre `SyncTypes.Media = 1` (DeltaSync): nunca borra ni reemplaza las
//! canciones existentes del dispositivo. La base `MediaLibrary.sqlitedb` jamás
//! se edita directamente; el propio demonio `medialibraryd` del iPod importa las
//! canciones a partir de `iTunes_Control/Sync/Media/Sync_00000000.plist` + `.cig`.

use super::validation::{sha256_file, LocalTrack};
use super::OpEvent;
use crate::library::metadata::read_cover;
use aes::cipher::{block_padding::NoPadding, BlockDecryptMut, BlockEncrypt, KeyInit, KeyIvInit};
use aes::Aes128;
use anyhow::{anyhow, bail, ensure, Context, Result};
use hmac::{Hmac, Mac};
use idevice::afc::opcode::AfcFopenMode;
use idevice::afc::AfcClient;
use idevice::usbmuxd::{UsbmuxdAddr, UsbmuxdConnection};
use idevice::{Idevice, IdeviceError, IdeviceService, ReadWrite};
use lofty::prelude::*;
use lofty::probe::Probe;
use plist::{Dictionary, Value};
use rusqlite::{Connection, OpenFlags};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

const MAX_FRAME: usize = 16 * 1024 * 1024;
const MAX_OPERATION_BYTES: usize = 4 * 1024 * 1024;
const AFC_CHUNK: usize = 256 * 1024;
const SYNC_PLIST_PATH: &str = "iTunes_Control/Sync/Media/Sync_00000000.plist";
const SYNC_CIG_PATH: &str = "iTunes_Control/Sync/Media/Sync_00000000.plist.cig";

// ── Firma Grappa (.cig de 21 bytes) ─────────────────────────────────────────

pub const HOST_REQUEST: [u8; 84] = [
    0x01, 0x01, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11,
    0x11, 0x11, 0x04, 0x40, 0xbc, 0x27, 0x85, 0xe0, 0xdb, 0xf1, 0x66, 0x36, 0x1e, 0x07, 0x98, 0x0a,
    0x5e, 0xa4, 0x8d, 0xba, 0x95, 0xb3, 0xb8, 0xea, 0x26, 0x5d, 0x62, 0xae, 0xfe, 0xa5, 0x1b, 0xb7,
    0xb1, 0x90, 0xe0, 0xb7, 0x71, 0x26, 0x29, 0x0a, 0xd3, 0x9b, 0xb1, 0x3f, 0xec, 0xc0, 0x8c, 0x25,
    0xa9, 0x56, 0x1c, 0x51, 0x7a, 0xc1, 0x1e, 0x64, 0x90, 0x5d, 0xa0, 0x29, 0xe6, 0x1b, 0xdf, 0xd0,
    0xba, 0x22, 0xc3, 0x13,
];

const WRAP_KEY: [u8; 16] = [
    0x77, 0x76, 0xeb, 0x98, 0xab, 0x6c, 0xe6, 0x02, 0xe8, 0xe8, 0x92, 0xe4, 0x1b, 0xa7, 0xe9, 0x15,
];
const KEY_XOR: [u8; 16] = [
    0xc6, 0xc7, 0xc4, 0xc5, 0xca, 0xcb, 0xc8, 0xc9, 0xce, 0xcf, 0xcc, 0xcd, 0xb2, 0xb3, 0xb0, 0xb1,
];
const TAG_XOR: [u8; 20] = [
    0xf9, 0xfa, 0xfb, 0xfc, 0xfd, 0xfe, 0xff, 0xf0, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xe8,
    0xe9, 0xea, 0xeb, 0xec,
];

pub struct GrappaSession {
    key: [u8; 16],
    tag_mask: [u8; 20],
}

impl GrappaSession {
    pub fn from_reply(reply: &[u8]) -> Result<Self> {
        ensure!(
            reply.len() == 83,
            "La respuesta Grappa debe tener 83 bytes (recibidos {})",
            reply.len()
        );
        ensure!(
            reply[..2] == [1, 1] && reply[18] == 64,
            "Cabecera Grappa no reconocida ({:02x} {:02x} .. {:02x})",
            reply[0],
            reply[1],
            reply[18]
        );
        let mut decoded: [u8; 64] = reply[19..83].try_into()?;
        cbc::Decryptor::<Aes128>::new_from_slices(&[0x95; 16], &reply[2..18])
            .map_err(|_| anyhow!("Dimensiones AES-CBC inválidas"))?
            .decrypt_padded_mut::<NoPadding>(&mut decoded)
            .map_err(|_| anyhow!("Error descifrando bloque Grappa"))?;
        let mut key = [0u8; 16];
        for (i, b) in key.iter_mut().enumerate() {
            *b = decoded[1 + i] ^ decoded[39 + i] ^ KEY_XOR[i];
        }
        Aes128::new(&WRAP_KEY.into()).encrypt_block((&mut key).into());
        let mut tag_mask = [0u8; 20];
        for (i, b) in tag_mask.iter_mut().enumerate() {
            *b = decoded[18 + i] ^ TAG_XOR[i];
        }
        Ok(Self { key, tag_mask })
    }

    pub fn sign(&self, plist_bytes: &[u8]) -> Result<[u8; 21]> {
        ensure!(
            !plist_bytes.is_empty() && plist_bytes.len() <= MAX_OPERATION_BYTES,
            "Tamaño de Sync plist fuera de rango"
        );
        let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(&self.key)
            .map_err(|_| anyhow!("Clave HMAC inválida"))?;
        mac.update(plist_bytes);
        let tag = mac.finalize().into_bytes();
        let mut sidecar = [0u8; 21];
        sidecar[0] = 1;
        for (i, b) in sidecar[1..].iter_mut().enumerate() {
            *b = tag[i] ^ self.tag_mask[i];
        }
        Ok(sidecar)
    }
}

// ── Cliente ATC (com.apple.atc) ─────────────────────────────────────────────

pub struct AtcClient {
    stream: Box<dyn ReadWrite>,
}

impl IdeviceService for AtcClient {
    fn service_name() -> Cow<'static, str> {
        "com.apple.atc".into()
    }

    async fn from_stream(idevice: Idevice) -> Result<Self, IdeviceError> {
        Ok(Self {
            stream: idevice
                .get_socket()
                .ok_or(IdeviceError::NoEstablishedConnection)?,
        })
    }

    fn get_socket(&mut self) -> Option<&mut Box<dyn ReadWrite>> {
        Some(&mut self.stream)
    }
}

impl AtcClient {
    pub async fn send(&mut self, value: &Value) -> Result<()> {
        let mut payload = Vec::new();
        value.to_writer_binary(&mut payload)?;
        ensure!(payload.len() <= MAX_FRAME, "Trama ATC demasiado grande");
        let len = (payload.len() as u32).to_le_bytes();
        self.stream.write_all(&len).await?;
        self.stream.write_all(&payload).await?;
        self.stream.flush().await?;
        Ok(())
    }

    pub async fn recv(&mut self, wait: Duration) -> Result<Value> {
        let mut hdr = [0u8; 4];
        timeout(wait, self.stream.read_exact(&mut hdr))
            .await
            .context("Tiempo agotado esperando respuesta del iPod (ATC)")??;
        let len = u32::from_le_bytes(hdr) as usize;
        ensure!(len > 0 && len <= MAX_FRAME, "Longitud de trama ATC inválida: {len}");
        let mut buf = vec![0u8; len];
        timeout(wait, self.stream.read_exact(&mut buf))
            .await
            .context("Tiempo agotado leyendo cuerpo de trama ATC")??;
        Value::from_reader(Cursor::new(&buf)).context("Trama ATC no es un plist válido")
    }
}

// ── Lectura de identidad (iTunesPrefs) y estado de catálogo ─────────────────

pub fn parse_library_id(input: &[u8]) -> Result<String> {
    let doc;
    let raw = if input.starts_with(b"frpd") {
        input
    } else {
        doc = Value::from_reader(Cursor::new(input))
            .context("iTunesPrefs.plist no es un plist válido")?;
        doc.as_dictionary()
            .and_then(|d| d.get("iPodPrefs"))
            .and_then(Value::as_data)
            .context("iTunesPrefs.plist no contiene iPodPrefs")?
    };
    ensure!(raw.len() >= 28 && &raw[..4] == b"frpd", "Cabecera frpd inválida en iTunesPrefs");
    let catalog_id = u64::from_le_bytes(raw[12..20].try_into()?);
    let user_id = u64::from_le_bytes(raw[20..28].try_into()?);
    let combined = catalog_id ^ user_id;
    ensure!(combined != 0, "LibraryID en iTunesPrefs es cero");
    Ok(format!("{combined:016X}"))
}

#[derive(Clone, Debug)]
pub struct CatalogState {
    pub library_id: String,
    pub media_anchor: u32,
    pub db_pid: i64,
    pub primary_container_pid: i64,
}

async fn afc_read_all(afc: &mut AfcClient, path: &str) -> Result<Vec<u8>> {
    let mut f = afc.open(path, AfcFopenMode::RdOnly).await?;
    let data = f.read_entire().await?;
    f.close().await?;
    Ok(data)
}

async fn afc_write_bytes(afc: &mut AfcClient, path: &str, bytes: &[u8]) -> Result<()> {
    let mut f = afc.open(path, AfcFopenMode::WrOnly).await?;
    for chunk in bytes.chunks(AFC_CHUNK) {
        f.write_entire(chunk).await?;
    }
    f.close().await?;
    Ok(())
}

async fn read_catalog_state(afc: &mut AfcClient) -> Result<CatalogState> {
    let prefs = match afc_read_all(afc, "iTunes_Control/iTunes/iTunesPrefs").await {
        Ok(b) => b,
        Err(_) => afc_read_all(afc, "iTunes_Control/iTunes/iTunesPrefs.plist").await?,
    };
    let library_id = parse_library_id(&prefs)?;

    // Copia temporal de MediaLibrary.sqlitedb (+ WAL/SHM) en modo solo lectura sobre el original.
    let dir = std::env::temp_dir().join(format!(
        "openpod-atc-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir)?;
    struct Guard(PathBuf);
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _guard = Guard(dir.clone());

    let db_path = dir.join("MediaLibrary.sqlitedb");
    let db_bytes = afc_read_all(afc, "iTunes_Control/iTunes/MediaLibrary.sqlitedb").await?;
    std::fs::write(&db_path, db_bytes)?;
    for suffix in ["-wal", "-shm"] {
        if let Ok(b) = afc_read_all(afc, &format!("iTunes_Control/iTunes/MediaLibrary.sqlitedb{suffix}")).await {
            let _ = std::fs::write(dir.join(format!("MediaLibrary.sqlitedb{suffix}")), b);
        }
    }

    let conn = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let anchor_str: String = conn
        .query_row(
            "SELECT value FROM _MLDatabaseProperties WHERE key='MLSyncClientSyncAnchor'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "1".into());
    let media_anchor: u32 = anchor_str.trim().parse().unwrap_or(1).max(1);
    let (db_pid, primary_container_pid): (i64, i64) = conn.query_row(
        "SELECT db_pid, COALESCE(primary_container_pid, 0) FROM db_info LIMIT 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    Ok(CatalogState { library_id, media_anchor, db_pid, primary_container_pid })
}

// ── Utilidades plist & RNG ──────────────────────────────────────────────────

fn dict<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::Dictionary(entries.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn strings(items: &[&str]) -> Value {
    Value::Array(items.iter().map(|s| (*s).into()).collect())
}

fn cmd_of(v: &Value) -> &str {
    v.as_dictionary().and_then(|d| d.get("Command")).and_then(Value::as_string).unwrap_or("")
}

struct Rng(u64);
impl Rng {
    fn new() -> Self {
        let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        Self(t ^ ((std::process::id() as u64) << 32) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn pid(&mut self) -> i64 {
        // PID positivo de 63 bits distinto de cero
        ((self.next() >> 1) as i64) | 1
    }
    fn random_code4(&mut self) -> String {
        (0..4).map(|_| (b'A' + (self.next() % 26) as u8) as char).collect()
    }
}

struct PreparedTrack {
    idx: usize,
    pid: i64,
    path: PathBuf,
    ext: String,
    title: String,
    artist: String,
    album: String,
    genre: String,
    year: u32,
    track_number: u32,
    track_count: u32,
    disc_number: u32,
    disc_count: u32,
    duration_ms: u64,
    bit_rate: u32,
    sample_rate: u32,
    size: u64,
    cover: Option<Vec<u8>>,
    artwork_cache_id: u32,
}

fn prepare_tracks(local: &[LocalTrack], rng: &mut Rng) -> Vec<PreparedTrack> {
    let mut out = Vec::with_capacity(local.len());
    for (idx, lt) in local.iter().enumerate() {
        let ext = lt
            .path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_else(|| "mp3".into());
        let (mut bit_rate, mut sample_rate, mut track_number, mut track_count, mut disc_number, mut disc_count) =
            (128u32, 44100u32, 0u32, 0u32, 0u32, 0u32);
        if let Ok(tagged) = Probe::open(&lt.path)
            .ok()
            .and_then(|p| p.guess_file_type().ok())
            .ok_or(())
            .and_then(|p| p.read().map_err(|_| ()))
        {
            let props = tagged.properties();
            if let Some(br) = props.audio_bitrate() {
                bit_rate = br;
            }
            if let Some(sr) = props.sample_rate() {
                sample_rate = sr;
            }
            if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
                track_number = tag.track().unwrap_or(0);
                track_count = tag.track_total().unwrap_or(0);
                disc_number = tag.disk().unwrap_or(0);
                disc_count = tag.disk_total().unwrap_or(0);
            }
        }
        let cover = read_cover(&lt.path);
        let artwork_cache_id = if cover.is_some() { (rng.next() % 900_000 + 10_000) as u32 } else { 0 };
        out.push(PreparedTrack {
            idx,
            pid: rng.pid(),
            path: lt.path.clone(),
            ext,
            title: lt.track.title.clone(),
            artist: lt.track.artist.clone(),
            album: lt.track.album.clone(),
            genre: lt.track.genre.clone(),
            year: lt.track.year,
            track_number,
            track_count,
            disc_number,
            disc_count,
            duration_ms: lt.track.duration_ms.max(1000),
            bit_rate,
            sample_rate,
            size: lt.track.size,
            cover,
            artwork_cache_id,
        });
    }
    out
}

fn build_sync_plist(cat: &CatalogState, next_anchor: u32, tracks: &[PreparedTrack]) -> Result<Vec<u8>> {
    let now = plist::Date::from(SystemTime::now());
    let mut ops = Vec::with_capacity(tracks.len() + 1);
    ops.push(dict([
        ("operation", "update_db_info".into()),
        ("pid", cat.db_pid.into()),
        (
            "db_info",
            dict([
                ("audio_language", 0i64.into()),
                ("primary_container_pid", cat.primary_container_pid.into()),
                ("subtitle_language", 0i64.into()),
            ]),
        ),
    ]));

    for t in tracks {
        let is_mp3 = t.ext.eq_ignore_ascii_case("mp3");
        let audio_format: u64 = if is_mp3 { 301 } else { 502 };
        let kind = if is_mp3 { "MPEG Audio" } else { "AAC Audio" };
        let mut item = Dictionary::new();
        item.insert("title".into(), t.title.clone().into());
        item.insert("sort_name".into(), t.title.clone().into());
        item.insert("artist".into(), t.artist.clone().into());
        item.insert("sort_artist".into(), t.artist.clone().into());
        item.insert("album".into(), t.album.clone().into());
        item.insert("sort_album".into(), t.album.clone().into());
        item.insert("album_artist".into(), t.artist.clone().into());
        item.insert("sort_album_artist".into(), t.artist.clone().into());
        item.insert("album_pid".into(), 0i64.into());
        item.insert("artist_pid".into(), 0i64.into());
        item.insert("genre".into(), t.genre.clone().into());
        item.insert("composer".into(), "".into());
        item.insert("sort_composer".into(), "".into());
        item.insert("comment".into(), "".into());
        item.insert("description".into(), "".into());
        item.insert("grouping".into(), "".into());
        item.insert("is_song".into(), true.into());
        item.insert("total_time_ms".into(), t.duration_ms.into());
        item.insert("year".into(), u64::from(t.year).into());
        item.insert("track_number".into(), u64::from(t.track_number).into());
        item.insert("track_count".into(), u64::from(t.track_count).into());
        item.insert("disc_number".into(), u64::from(t.disc_number).into());
        item.insert("disc_count".into(), u64::from(t.disc_count).into());
        item.insert("date_created".into(), Value::Date(now));
        if t.artwork_cache_id != 0 {
            item.insert("artwork_cache_id".into(), u64::from(t.artwork_cache_id).into());
        }

        ops.push(dict([
            ("operation", "insert_track".into()),
            ("pid", t.pid.into()),
            ("item", Value::Dictionary(item)),
            (
                "avformat_info",
                dict([
                    ("audio_format", audio_format.into()),
                    ("bit_rate", u64::from(t.bit_rate).into()),
                    ("sample_rate", u64::from(t.sample_rate).into()),
                ]),
            ),
            ("location", dict([("kind", kind.into())])),
            (
                "item_stats",
                dict([
                    ("has_been_played", false.into()),
                    ("play_count_recent", 0u64.into()),
                    ("play_count_user", 0u64.into()),
                    ("skip_count_recent", 0u64.into()),
                    ("skip_count_user", 0u64.into()),
                ]),
            ),
        ]));
    }

    let root = dict([
        ("operations", Value::Array(ops)),
        ("revision", next_anchor.to_string().into()),
        ("timestamp", Value::Date(now)),
    ]);
    let mut bytes = Vec::new();
    root.to_writer_binary(&mut bytes)?;
    Ok(bytes)
}

async fn connect_usb_provider(udid: &str) -> Result<idevice::provider::UsbmuxdProvider> {
    let mut mux = UsbmuxdConnection::default()
        .await
        .context("No se pudo conectar a usbmuxd")?;
    let devices = mux.get_devices().await.context("Error listando dispositivos USB")?;
    let dev = devices
        .into_iter()
        .find(|d| d.udid.eq_ignore_ascii_case(udid))
        .ok_or_else(|| anyhow!("No se encontró el iPod {udid} en usbmuxd"))?;
    let addr = UsbmuxdAddr::from_env_var().unwrap_or_default();
    Ok(dev.to_provider(addr, "openpod-manager"))
}

async fn pick_free_music_path(afc: &mut AfcClient, rng: &mut Rng, ext: &str) -> Result<String> {
    for _ in 0..64 {
        let folder = format!("F{:02}", rng.next() % 50);
        let code = rng.random_code4();
        let path = format!("iTunes_Control/Music/{folder}/{code}.{ext}");
        if afc.get_file_info(&path).await.is_err() {
            return Ok(path);
        }
    }
    bail!("No se encontró una ruta libre en iTunes_Control/Music")
}

async fn upload_and_verify(
    afc: &mut AfcClient,
    local: &Path,
    remote_tmp: &str,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64),
) -> Result<()> {
    let expected_len = std::fs::metadata(local)?.len();
    let expected_hash = sha256_file(local)?;

    let mut reader = std::fs::File::open(local)?;
    let mut remote = afc.open(remote_tmp, AfcFopenMode::WrOnly).await?;
    let mut buf = vec![0u8; AFC_CHUNK];
    let mut done = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = remote.close().await;
            bail!("cancelado");
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        remote.write_entire(&buf[..n]).await?;
        done += n as u64;
        on_progress(done);
    }
    remote.close().await?;

    // Verificación por tamaño y SHA-256 leyendo el archivo recién subido
    let mut check = afc.open(remote_tmp, AfcFopenMode::RdOnly).await?;
    let mut h = Sha256::new();
    let mut read_len = 0u64;
    loop {
        let n = check.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        read_len += n as u64;
        h.update(&buf[..n]);
    }
    check.close().await?;
    ensure!(read_len == expected_len, "Tamaño distinto tras subir ({read_len} ≠ {expected_len})");
    let remote_hash: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    ensure!(remote_hash == expected_hash, "Hash SHA-256 distinto tras subir al iPod");
    Ok(())
}

/// Realiza el handshake `Ping` + `RequestingSync` -> `ReadyForSync` y valida la respuesta Grappa.
pub async fn probe_handshake(udid: &str) -> Result<(CatalogState, u32, usize)> {
    let provider = connect_usb_provider(udid).await?;
    let mut afc = AfcClient::connect(&provider).await.context("Error abriendo AFC")?;
    let cat = read_catalog_state(&mut afc).await?;
    let mut atc = AtcClient::connect(&provider).await.context("Error abriendo com.apple.atc")?;

    atc.send(&dict([("Session", 1u64.into()), ("Command", "Ping".into())])).await?;
    let host_info = dict([
        ("Grappa", Value::Data(HOST_REQUEST.to_vec())),
        ("Version", "13.2.4.123".into()),
        ("LibraryID", cat.library_id.clone().into()),
        ("SyncHostName", "OpenPod".into()),
        ("SyncedDataclasses", strings(&["Media"])),
        ("WindowsOSVersion", "10.0".into()),
        ("Type", "iTunes".into()),
        ("Wakeable", 0u64.into()),
        ("SyncedAssetTypes", strings(&["Music"])),
    ]);
    let anchors = dict([
        ("Media", cat.media_anchor.to_string().into()),
        ("VoiceMemo", "1".into()),
    ]);
    atc.send(&dict([
        ("Session", 2u64.into()),
        ("Command", "RequestingSync".into()),
        (
            "Params",
            dict([
                ("HostInfo", host_info),
                ("DataclassAnchors", anchors),
                ("Dataclasses", strings(&["Media", "Book", "Keybag"])),
            ]),
        ),
    ]))
    .await?;

    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        let msg = atc.recv(Duration::from_secs(15)).await?;
        let cmd = cmd_of(&msg);
        log::debug!("ATC probe recv: {cmd}");
        match cmd {
            "Ping" => {
                atc.send(&dict([("Session", 2u64.into()), ("Command", "Pong".into())])).await?;
            }
            "ReadyForSync" => {
                let params = msg.as_dictionary().and_then(|d| d.get("Params")).and_then(Value::as_dictionary);
                let grappa = params
                    .and_then(|p| p.get("DeviceInfo"))
                    .and_then(Value::as_dictionary)
                    .and_then(|di| di.get("Grappa"))
                    .and_then(Value::as_data)
                    .context("ReadyForSync sin blob Grappa")?;
                let _session = GrappaSession::from_reply(grappa)?;
                let dev_anchor = params
                    .and_then(|p| p.get("DataclassAnchors"))
                    .and_then(Value::as_dictionary)
                    .and_then(|a| a.get("Media"))
                    .and_then(Value::as_string)
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(cat.media_anchor);
                return Ok((cat, dev_anchor, grappa.len()));
            }
            "SyncFailed" => bail!("El iPod rechazó la sincronización: {msg:?}"),
            _ => {}
        }
    }
    bail!("Tiempo agotado esperando ReadyForSync del iPod")
}

/// Transfiere canciones locales al iPod mediante el protocolo oficial ATC (Delta Sync).
pub fn sync_tracks_to_ipod(
    id: u64,
    udid: String,
    local_tracks: Vec<LocalTrack>,
    cancel: Arc<AtomicBool>,
    emit: impl Fn(OpEvent),
) {
    let started = Instant::now();
    let names: Vec<String> = local_tracks
        .iter()
        .map(|l| format!("{} — {}", l.track.artist, l.track.title))
        .collect();
    let total_bytes: u64 = local_tracks.iter().map(|l| l.track.size).sum();
    emit(OpEvent::Start {
        id,
        title: format!("Sincronizando {} canciones al iPod (ATC)…", local_tracks.len()),
        names,
        total_bytes,
    });

    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            for idx in 0..local_tracks.len() {
                emit(OpEvent::FileDone { id, idx, result: Err(format!("runtime: {e}")) });
            }
            emit(OpEvent::Finished { id, ok: 0, failed: local_tracks.len(), cancelled: false, secs: started.elapsed().as_secs_f64() });
            return;
        }
    };

    let res = rt.block_on(sync_inner(id, &udid, &local_tracks, &cancel, &emit));
    match res {
        Ok((ok, failed, cancelled)) => {
            emit(OpEvent::Finished { id, ok, failed, cancelled, secs: started.elapsed().as_secs_f64() });
        }
        Err(e) => {
            let msg = format!("{e:#}");
            log::error!("ATC sync error: {msg}");
            for idx in 0..local_tracks.len() {
                emit(OpEvent::FileDone { id, idx, result: Err(msg.clone()) });
            }
            emit(OpEvent::Finished {
                id,
                ok: 0,
                failed: local_tracks.len(),
                cancelled: cancel.load(Ordering::SeqCst),
                secs: started.elapsed().as_secs_f64(),
            });
        }
    }
}

async fn sync_inner(
    id: u64,
    udid: &str,
    local_tracks: &[LocalTrack],
    cancel: &AtomicBool,
    emit: &impl Fn(OpEvent),
) -> Result<(usize, usize, bool)> {
    ensure!(!local_tracks.is_empty(), "No hay canciones seleccionadas");
    ensure!(local_tracks.len() < 500, "Máximo 499 canciones por sesión de sincronización");

    let provider = connect_usb_provider(udid).await?;
    let mut afc = AfcClient::connect(&provider).await.context("Error abriendo AFC")?;
    let cat = read_catalog_state(&mut afc).await?;

    let mut rng = Rng::new();
    let prepared = prepare_tracks(local_tracks, &mut rng);
    let by_pid: HashMap<String, &PreparedTrack> = prepared.iter().map(|t| (t.pid.to_string(), t)).collect();

    let mut atc = AtcClient::connect(&provider).await.context("Error abriendo com.apple.atc")?;

    // 1. Ping + RequestingSync
    atc.send(&dict([("Session", 1u64.into()), ("Command", "Ping".into())])).await?;
    let host_info = dict([
        ("Grappa", Value::Data(HOST_REQUEST.to_vec())),
        ("Version", "13.2.4.123".into()),
        ("LibraryID", cat.library_id.clone().into()),
        ("SyncHostName", "OpenPod".into()),
        ("SyncedDataclasses", strings(&["Media"])),
        ("WindowsOSVersion", "10.0".into()),
        ("Type", "iTunes".into()),
        ("Wakeable", 0u64.into()),
        ("SyncedAssetTypes", strings(&["Music"])),
    ]);
    atc.send(&dict([
        ("Session", 2u64.into()),
        ("Command", "RequestingSync".into()),
        (
            "Params",
            dict([
                ("HostInfo", host_info),
                (
                    "DataclassAnchors",
                    dict([
                        ("Media", cat.media_anchor.to_string().into()),
                        ("VoiceMemo", "1".into()),
                    ]),
                ),
                ("Dataclasses", strings(&["Media", "Book", "Keybag"])),
            ]),
        ),
    ]))
    .await?;

    // 2. Esperar ReadyForSync y derivar sesión Grappa
    let (grappa_session, active_anchor) = loop {
        ensure!(!cancel.load(Ordering::SeqCst), "cancelado");
        let msg = atc.recv(Duration::from_secs(30)).await?;
        match cmd_of(&msg) {
            "Ping" => atc.send(&dict([("Session", 2u64.into()), ("Command", "Pong".into())])).await?,
            "ReadyForSync" => {
                let params = msg.as_dictionary().and_then(|d| d.get("Params")).and_then(Value::as_dictionary);
                let reply = params
                    .and_then(|p| p.get("DeviceInfo"))
                    .and_then(Value::as_dictionary)
                    .and_then(|di| di.get("Grappa"))
                    .and_then(Value::as_data)
                    .context("ReadyForSync sin respuesta Grappa")?;
                let session = GrappaSession::from_reply(reply)?;
                let dev_anchor = params
                    .and_then(|p| p.get("DataclassAnchors"))
                    .and_then(Value::as_dictionary)
                    .and_then(|a| a.get("Media"))
                    .and_then(Value::as_string)
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(cat.media_anchor);
                break (session, dev_anchor);
            }
            "SyncFailed" => bail!("El iPod rechazó RequestingSync: {msg:?}"),
            other => log::debug!("ATC pre-ready msg: {other}"),
        }
    };

    let next_anchor = active_anchor.checked_add(1).context("Desbordamiento de Media anchor")?;

    // 3. Construir y firmar Sync_00000000.plist + .cig y subirlos por AFC
    let plist_bytes = build_sync_plist(&cat, next_anchor, &prepared)?;
    let cig_bytes = grappa_session.sign(&plist_bytes)?;
    let _ = afc.mk_dir("iTunes_Control/Sync").await;
    let _ = afc.mk_dir("iTunes_Control/Sync/Media").await;
    afc_write_bytes(&mut afc, SYNC_PLIST_PATH, &plist_bytes).await.context("Error escribiendo Sync_00000000.plist")?;
    afc_write_bytes(&mut afc, SYNC_CIG_PATH, &cig_bytes).await.context("Error escribiendo Sync_00000000.plist.cig")?;

    // 4. FinishedSyncingMetadata (Media: 1 = DeltaSync, jamás Reset!)
    atc.send(&dict([
        ("Session", 2u64.into()),
        ("Command", "FinishedSyncingMetadata".into()),
        (
            "Params",
            dict([
                (
                    "DataclassAnchors",
                    dict([
                        ("Media", next_anchor.to_string().into()),
                        ("VoiceMemo", "1".into()),
                    ]),
                ),
                (
                    "SyncTypes",
                    dict([
                        ("Media", 1u64.into()),
                        ("Book", 0u64.into()),
                        ("Keybag", 1u64.into()),
                    ]),
                ),
            ]),
        ),
    ]))
    .await?;

    // 5. Esperar AssetManifest (o SyncFinished directo) y subir archivos solicitados
    let cache = crate::database::open_cache().ok();
    let (mut ok, mut failed, mut base_done) = (0usize, 0usize, 0u64);
    let mut completed_indices = vec![false; prepared.len()];

    loop {
        let msg = atc.recv(Duration::from_secs(40)).await?;
        match cmd_of(&msg) {
            "Ping" => {
                atc.send(&dict([("Session", 2u64.into()), ("Command", "Pong".into())])).await?;
            }
            "Progress" | "SyncAllowed" | "AssetMetrics" | "InstalledAssets" => {}
            "AssetManifest" => {
                let entries = msg
                    .as_dictionary()
                    .and_then(|d| d.get("Params"))
                    .and_then(Value::as_dictionary)
                    .and_then(|p| p.get("AssetManifest"))
                    .and_then(Value::as_dictionary)
                    .and_then(|m| m.get("Media"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();

                let mut declinations = Vec::new();
                for entry in entries {
                    let Some(ed) = entry.as_dictionary() else { continue };
                    let is_download = ed.get("IsDownload").and_then(Value::as_boolean).unwrap_or(true);
                    if !is_download {
                        continue;
                    }
                    let Some(asset_id) = ed.get("AssetID").and_then(Value::as_string) else { continue };
                    let parts = ed
                        .get("Variant")
                        .and_then(Value::as_dictionary)
                        .and_then(|v| v.get("AssetParts"))
                        .and_then(Value::as_unsigned_integer)
                        .unwrap_or(1);

                    if let Some(tr) = by_pid.get(asset_id) {
                        if cancel.load(Ordering::SeqCst) {
                            return Ok((ok, failed, true));
                        }
                        let _ = afc.mk_dir("Airlock").await;
                        let _ = afc.mk_dir("Airlock/Media").await;
                        let airlock_tmp = format!("Airlock/Media/{asset_id}.{}", tr.ext);
                        let airlock_final = format!("Airlock/Media/{asset_id}");

                        let up_res = upload_and_verify(&mut afc, &tr.path, &airlock_tmp, cancel, |d| {
                            emit(OpEvent::FileProgress {
                                id,
                                idx: tr.idx,
                                done: d,
                                total: tr.size,
                                total_done: base_done + d,
                            });
                        })
                        .await;

                        match up_res {
                            Ok(()) => {
                                afc.rename(&airlock_tmp, &airlock_final)
                                    .await
                                    .context("Error renombrando archivo en Airlock")?;
                                if (parts & 2) != 0 {
                                    if let Some(cover) = &tr.cover {
                                        let _ = afc.mk_dir("Airlock/Media/Artwork").await;
                                        let _ = afc_write_bytes(
                                            &mut afc,
                                            &format!("Airlock/Media/Artwork/{asset_id}"),
                                            cover,
                                        )
                                        .await;
                                    }
                                }
                                let perm = pick_free_music_path(&mut afc, &mut rng, &tr.ext).await?;
                                atc.send(&dict([
                                    ("Session", 2u64.into()),
                                    ("Command", "FileComplete".into()),
                                    (
                                        "Params",
                                        dict([
                                            ("AssetID", asset_id.into()),
                                            ("Dataclass", "Media".into()),
                                            ("AssetPath", perm.clone().into()),
                                        ]),
                                    ),
                                ]))
                                .await?;
                                base_done += tr.size;
                                ok += 1;
                                completed_indices[tr.idx] = true;
                                if let Some(c) = &cache {
                                    crate::database::repository::log_op(c, udid, "sync_to_ipod", &perm, "ok");
                                }
                                emit(OpEvent::FileDone { id, idx: tr.idx, result: Ok(()) });
                            }
                            Err(e) => {
                                let es = format!("{e:#}");
                                failed += 1;
                                completed_indices[tr.idx] = true;
                                if let Some(c) = &cache {
                                    crate::database::repository::log_op(c, udid, "sync_to_ipod", &tr.title, &es);
                                }
                                emit(OpEvent::FileDone { id, idx: tr.idx, result: Err(es) });
                                declinations.push(asset_id.to_string());
                            }
                        }
                    } else {
                        declinations.push(asset_id.to_string());
                    }
                }

                // Declinar limpiamente los assets ajenos (carátulas/Genius de canciones previas)
                for asset_id in declinations {
                    atc.send(&dict([
                        ("Session", 2u64.into()),
                        ("Command", "FileError".into()),
                        (
                            "Params",
                            dict([
                                ("AssetID", asset_id.into()),
                                ("Dataclass", "Media".into()),
                                ("ErrorCode", 16i64.into()),
                                ("ErrorIsVisible", false.into()),
                            ]),
                        ),
                    ]))
                    .await?;
                }
            }
            "SyncFinished" => {
                // Marcar cualquier pista no pedida (si hubiera) como error informativo
                for (idx, done) in completed_indices.iter().enumerate() {
                    if !done {
                        failed += 1;
                        emit(OpEvent::FileDone {
                            id,
                            idx,
                            result: Err("El iPod terminó sin solicitar el archivo de audio".into()),
                        });
                    }
                }
                return Ok((ok, failed, false));
            }
            "SyncFailed" => {
                bail!("El iPod informó SyncFailed: {msg:?}");
            }
            other => {
                log::debug!("ATC msg ignorado: {other}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grappa_rejects_bad_reply() {
        assert!(GrappaSession::from_reply(&[0u8; 10]).is_err());
        assert!(GrappaSession::from_reply(&[0u8; 83]).is_err());
    }

    #[test]
    fn parses_real_ipod_prefs_shape() {
        let mut raw = vec![0u8; 1232];
        raw[..4].copy_from_slice(b"frpd");
        raw[12..20].copy_from_slice(&0x1122334455667788u64.to_le_bytes());
        raw[20..28].copy_from_slice(&0x0102030405060708u64.to_le_bytes());
        assert_eq!(parse_library_id(&raw).unwrap(), "1020304050607080");
    }

    /// Prueba en vivo de solo lectura (handshake ATC sin escribir nada en el iPod):
    /// OPENPOD_UDID=<udid> cargo test probe_live_atc_handshake -- --ignored --nocapture
    #[test]
    #[ignore]
    fn probe_live_atc_handshake() {
        let udid = std::env::var("OPENPOD_UDID").expect("OPENPOD_UDID");
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let (cat, dev_anchor, grappa_len) = rt.block_on(probe_handshake(&udid)).unwrap();
        println!("ATC HANDSHAKE OK! library_id={}, sql_anchor={}, dev_anchor={}, grappa_len={}", cat.library_id, cat.media_anchor, dev_anchor, grappa_len);
        assert_eq!(grappa_len, 83);
    }
}

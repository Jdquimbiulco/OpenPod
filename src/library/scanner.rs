//! Módulo C: lectura de la biblioteca del dispositivo.
//!
//! Estrategia:
//! 1. Copiar MediaLibrary.sqlitedb (+ -wal y -shm) a un directorio temporal y abrir la COPIA,
//!    de modo que el WAL se respeta y la base original jamás se abre ni se modifica.
//! 2. Si la base no se puede interpretar, caer a un escaneo de archivos con lectura de etiquetas.

use super::metadata::{extension_of, file_stem, read_tags};
use crate::core::models::{LibraryScan, Track, TrackSource};
use crate::database::repository as repo;
use anyhow::{anyhow, Result};
use rusqlite::{Connection, OpenFlags};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub const MUSIC_DIR: &str = "iTunes_Control/Music";
const DB_REL: &str = "iTunes_Control/iTunes/MediaLibrary.sqlitedb";

#[derive(Clone, Debug)]
pub struct FileEntry {
    pub rel: String,
    pub size: u64,
    pub mtime: i64,
}

pub fn list_music_files(root: &Path) -> Vec<FileEntry> {
    let mut out = vec![];
    let Ok(dirs) = std::fs::read_dir(root.join(MUSIC_DIR)) else { return out };
    for d in dirs.flatten() {
        let dname = d.file_name().to_string_lossy().into_owned();
        let Ok(files) = std::fs::read_dir(d.path()) else { continue };
        for f in files.flatten() {
            let Ok(md) = f.metadata() else { continue };
            if !md.is_file() {
                continue;
            }
            let mtime = md
                .modified()
                .ok()
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            out.push(FileEntry {
                rel: format!("{MUSIC_DIR}/{dname}/{}", f.file_name().to_string_lossy()),
                size: md.len(),
                mtime,
            });
        }
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    out
}

struct TempCopy(PathBuf);
impl Drop for TempCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn open_db_copy(root: &Path) -> Result<(Connection, TempCopy)> {
    let src = root.join(DB_REL);
    if !src.exists() {
        return Err(anyhow!("No existe MediaLibrary.sqlitedb en el dispositivo"));
    }
    let dir = std::env::temp_dir().join(format!("openpod-{}-{}", std::process::id(), repo::now()));
    std::fs::create_dir_all(&dir)?;
    let guard = TempCopy(dir.clone());
    let dst = dir.join("MediaLibrary.sqlitedb");
    std::fs::copy(&src, &dst)?;
    for suffix in ["-wal", "-shm"] {
        let s = PathBuf::from(format!("{}{suffix}", src.display()));
        if s.exists() {
            std::fs::copy(&s, PathBuf::from(format!("{}{suffix}", dst.display())))?;
        }
    }
    // Es una copia privada: se abre read-write únicamente para que SQLite pueda aplicar el WAL.
    let conn = Connection::open_with_flags(&dst, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    Ok((conn, guard))
}

fn columns(conn: &Connection, table: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    if let Ok(mut st) = conn.prepare(&format!("PRAGMA table_info({table})")) {
        if let Ok(rows) = st.query_map([], |r| r.get::<_, String>(1)) {
            set.extend(rows.flatten());
        }
    }
    set
}

pub struct DbRow {
    pub base: String,
    pub location: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub duration_ms: u64,
    pub size: u64,
    pub year: u32,
}

/// Lee las canciones de un MediaLibrary.sqlitedb (esquema iOS ≥ 7, adaptado a las columnas existentes).
pub fn query_media_library(conn: &Connection) -> Result<Vec<DbRow>> {
    let item = columns(conn, "item");
    let extra = columns(conn, "item_extra");
    if !item.contains("item_pid") || !extra.contains("location") || !extra.contains("item_pid") {
        return Err(anyhow!("Esquema de MediaLibrary no reconocido (faltan item/item_extra)"));
    }
    let has = |t: &str, c: &str| columns(conn, t).contains(c);
    let mut joins = String::new();
    let base = if item.contains("base_location_id") && has("base_location", "path") {
        joins += " LEFT JOIN base_location bl ON bl.base_location_id = i.base_location_id";
        "COALESCE(bl.path,'')"
    } else { "''" };
    let artist = if item.contains("item_artist_pid") && has("item_artist", "item_artist") {
        joins += " LEFT JOIN item_artist ia ON ia.item_artist_pid = i.item_artist_pid";
        "COALESCE(ia.item_artist,'')"
    } else { "''" };
    let album = if item.contains("album_pid") && has("album", "album") {
        joins += " LEFT JOIN album a ON a.album_pid = i.album_pid";
        "COALESCE(a.album,'')"
    } else { "''" };
    let genre = if item.contains("genre_id") && has("genre", "genre") {
        joins += " LEFT JOIN genre g ON g.genre_id = i.genre_id";
        "COALESCE(g.genre,'')"
    } else { "''" };
    let col = |name: &str, num: bool| -> String {
        if extra.contains(name) {
            format!("COALESCE(ie.{name},{})", if num { "0" } else { "''" })
        } else if num { "0".into() } else { "''".into() }
    };
    let sql = format!(
        "SELECT ie.location, {base}, {title}, {artist}, {album}, {genre}, {dur}, {size}, {year}
         FROM item i JOIN item_extra ie ON ie.item_pid = i.item_pid {joins}
         WHERE ie.location IS NOT NULL AND ie.location != ''",
        base = base,
        title = col("title", false),
        dur = col("total_time_ms", true),
        size = col("file_size", true),
        year = col("year", true),
    );
    let mut st = conn.prepare(&sql)?;
    let rows = st.query_map([], |r| {
        Ok(DbRow {
            location: r.get(0)?,
            base: r.get(1)?,
            title: r.get(2)?,
            artist: r.get(3)?,
            album: r.get(4)?,
            genre: r.get(5)?,
            duration_ms: r.get::<_, f64>(6)?.max(0.0) as u64,
            size: r.get::<_, i64>(7)?.max(0) as u64,
            year: r.get::<_, i64>(8)?.max(0) as u32,
        })
    })?;
    Ok(rows.flatten().collect())
}

pub fn normalize_location(base: &str, loc: &str) -> String {
    let loc = loc.trim_start_matches('/');
    let base = base.trim_matches('/');
    if loc.starts_with("iTunes_Control/") {
        loc.to_string()
    } else if !base.is_empty() {
        format!("{base}/{loc}")
    } else {
        format!("{MUSIC_DIR}/{loc}")
    }
}

fn tracks_from_db(rows: Vec<DbRow>, files: &HashMap<String, FileEntry>) -> (Vec<Track>, Vec<String>, Vec<String>) {
    let mut tracks = vec![];
    let mut missing = vec![];
    let mut seen = HashSet::new();
    for r in rows {
        let rel = normalize_location(&r.base, &r.location);
        let Some(f) = files.get(&rel) else {
            missing.push(rel);
            continue;
        };
        seen.insert(rel.clone());
        tracks.push(Track {
            title: if r.title.is_empty() { file_stem(&rel) } else { r.title },
            artist: if r.artist.is_empty() { "Artista desconocido".into() } else { r.artist },
            album: if r.album.is_empty() { "Álbum desconocido".into() } else { r.album },
            genre: r.genre,
            duration_ms: r.duration_ms,
            format: extension_of(&rel),
            size: f.size,
            year: r.year,
            duplicate: false,
            rel_path: rel,
        });
    }
    let orphans = files.keys().filter(|k| !seen.contains(*k)).cloned().collect();
    (tracks, orphans, missing)
}

fn scan_files(root: &Path, udid: &str, files: &[FileEntry], progress: &(dyn Fn(usize, usize) + Sync), on_batch: &(dyn Fn(Vec<Track>) + Sync)) -> Vec<Track> {
    let pending: Mutex<Vec<Track>> = Mutex::new(Vec::new());
    let total = files.len();
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let out = Mutex::new(Vec::with_capacity(total));
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                let cache = crate::database::open_cache().ok();
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(f) = files.get(i) else { break };
                    let t = cache
                        .as_ref()
                        .and_then(|c| repo::get_meta(c, udid, &f.rel, f.size, f.mtime))
                        .or_else(|| {
                            let tags = read_tags(&root.join(&f.rel)).ok()?;
                            let t = Track {
                                rel_path: f.rel.clone(),
                                title: if tags.title.is_empty() { file_stem(&f.rel) } else { tags.title },
                                artist: if tags.artist.is_empty() { "Artista desconocido".into() } else { tags.artist },
                                album: if tags.album.is_empty() { "Álbum desconocido".into() } else { tags.album },
                                genre: tags.genre,
                                duration_ms: tags.duration_ms,
                                format: extension_of(&f.rel),
                                size: f.size,
                                year: tags.year,
                                duplicate: false,
                            };
                            if let Some(c) = &cache {
                                let _ = repo::put_meta(c, udid, &t, f.mtime);
                            }
                            Some(t)
                        });
                    if let Some(t) = t {
                        out.lock().unwrap().push(t.clone());
                        let mut p = pending.lock().unwrap();
                        p.push(t);
                        if p.len() >= 20 {
                            on_batch(std::mem::take(&mut *p));
                        }
                    }
                    let d = done.fetch_add(1, Ordering::SeqCst) + 1;
                    if d % 10 == 0 || d == total {
                        progress(d, total);
                    }
                }
            });
        }
    });
    let rest = pending.into_inner().unwrap();
    if !rest.is_empty() {
        on_batch(rest);
    }
    out.into_inner().unwrap()
}

pub fn mark_duplicates(tracks: &mut [Track]) {
    let mut count: HashMap<String, usize> = HashMap::new();
    for t in tracks.iter() {
        *count.entry(t.dup_key()).or_default() += 1;
    }
    for t in tracks.iter_mut() {
        t.duplicate = count.get(&t.dup_key()).copied().unwrap_or(0) > 1;
    }
}

pub fn scan(root: &Path, udid: &str, progress: &(dyn Fn(usize, usize) + Sync), on_batch: &(dyn Fn(Vec<Track>) + Sync)) -> LibraryScan {
    on_batch(Vec::new()); // lote vacío = reiniciar la vista
    let files = list_music_files(root);
    let map: HashMap<String, FileEntry> = files.iter().map(|f| (f.rel.clone(), f.clone())).collect();

    let db_result = open_db_copy(root).and_then(|(conn, _guard)| query_media_library(&conn));
    let (mut result, note) = match db_result {
        Ok(rows) if !rows.is_empty() => {
            let (tracks, orphans, missing) = tracks_from_db(rows, &map);
            for chunk in tracks.chunks(100) {
                on_batch(chunk.to_vec());
            }
            (
                LibraryScan { tracks, source: TrackSource::MediaLibrary, orphans, missing, note: None },
                None,
            )
        }
        other => {
            let why = match other {
                Err(e) => format!("No se pudo leer MediaLibrary.sqlitedb ({e}); se muestran las canciones leyendo las etiquetas de los archivos."),
                _ => "MediaLibrary.sqlitedb no contiene canciones; se muestran las canciones leyendo las etiquetas de los archivos.".into(),
            };
            let tracks = scan_files(root, udid, &files, progress, on_batch);
            (
                LibraryScan { tracks, source: TrackSource::FileScan, orphans: vec![], missing: vec![], note: Some(why.clone()) },
                Some(why),
            )
        }
    };
    result.note = note;
    mark_duplicates(&mut result.tracks);
    result.tracks.sort_by(|a, b| {
        a.artist.to_lowercase().cmp(&b.artist.to_lowercase())
            .then(a.album.to_lowercase().cmp(&b.album.to_lowercase()))
            .then(a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    if let Ok(c) = crate::database::open_cache() {
        repo::save_sync_state(&c, udid, result.tracks.len(), if result.source == TrackSource::MediaLibrary { "MediaLibrary" } else { "FileScan" });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE base_location(base_location_id INTEGER PRIMARY KEY, path TEXT);
             INSERT INTO base_location VALUES(3840,'iTunes_Control/Music/F00');
             CREATE TABLE item(item_pid INTEGER PRIMARY KEY, item_artist_pid INT, album_pid INT, genre_id INT, base_location_id INT);
             CREATE TABLE item_extra(item_pid INT, title TEXT, location TEXT, total_time_ms INT, file_size INT, year INT);
             CREATE TABLE item_artist(item_artist_pid INTEGER PRIMARY KEY, item_artist TEXT);
             CREATE TABLE album(album_pid INTEGER PRIMARY KEY, album TEXT);
             CREATE TABLE genre(genre_id INTEGER PRIMARY KEY, genre TEXT);
             INSERT INTO item_artist VALUES(1,'Soda Stereo');
             INSERT INTO album VALUES(1,'Signos');
             INSERT INTO genre VALUES(1,'Rock');
             INSERT INTO item VALUES(10,1,1,1,3840);
             INSERT INTO item_extra VALUES(10,'Persiana Americana','ABCD.mp3',250000,5000,1986);",
        ).unwrap();
        c
    }

    #[test]
    fn reads_media_library_schema() {
        let rows = query_media_library(&fixture()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].artist, "Soda Stereo");
        assert_eq!(rows[0].duration_ms, 250000);
        assert_eq!(normalize_location(&rows[0].base, &rows[0].location), "iTunes_Control/Music/F00/ABCD.mp3");
    }

    #[test]
    fn detects_orphans_and_missing() {
        let rows = query_media_library(&fixture()).unwrap();
        let mut files = HashMap::new();
        files.insert("iTunes_Control/Music/F01/ZZZZ.mp3".to_string(), FileEntry { rel: "iTunes_Control/Music/F01/ZZZZ.mp3".into(), size: 1, mtime: 0 });
        let (tracks, orphans, missing) = tracks_from_db(rows, &files);
        assert!(tracks.is_empty());
        assert_eq!(orphans.len(), 1);
        assert_eq!(missing.len(), 1);
    }

    #[test]
    fn marks_duplicates() {
        let mut v = vec![
            Track { title: "A".into(), artist: "X".into(), duration_ms: 1000, ..Default::default() },
            Track { title: "a ".into(), artist: "x".into(), duration_ms: 1500, ..Default::default() },
            Track { title: "B".into(), artist: "X".into(), duration_ms: 1000, ..Default::default() },
        ];
        mark_duplicates(&mut v);
        assert!(v[0].duplicate && v[1].duplicate && !v[2].duplicate);
    }
}

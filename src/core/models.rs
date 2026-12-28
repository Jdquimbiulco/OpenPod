use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceInfo {
    pub udid: String,
    pub name: String,
    pub product_type: String,
    pub model_number: String,
    pub hardware_model: String,
    pub ios_version: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

impl DeviceInfo {
    pub fn friendly_model(&self) -> String {
        let base = match self.product_type.as_str() {
            "iPod1,1" => "iPod Touch (1.ª gen)",
            "iPod2,1" => "iPod Touch (2.ª gen)",
            "iPod3,1" => "iPod Touch (3.ª gen)",
            "iPod4,1" => "iPod Touch (4.ª gen)",
            "iPod5,1" => "iPod Touch (5.ª gen)",
            "iPod7,1" => "iPod Touch (6.ª gen)",
            "iPod9,1" => "iPod Touch (7.ª gen)",
            other if !other.is_empty() => other,
            _ => "Dispositivo Apple",
        };
        if self.model_number.is_empty() {
            base.to_string()
        } else {
            format!("{base} · {}", self.model_number)
        }
    }

    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.free_bytes)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DeviceState {
    NoDevice,
    Detected(String),
    PairingRequired(String),
    Connected(DeviceInfo, PathBuf),
    Error(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackSource {
    MediaLibrary,
    FileScan,
}

#[derive(Clone, Debug, Default)]
pub struct Track {
    /// Ruta relativa dentro del dispositivo, p. ej. `iTunes_Control/Music/F00/ABCD.mp3`.
    pub rel_path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub duration_ms: u64,
    pub format: String,
    pub size: u64,
    pub year: u32,
    pub duplicate: bool,
}

impl Track {
    pub fn duration_text(&self) -> String {
        let s = self.duration_ms / 1000;
        format!("{}:{:02}", s / 60, s % 60)
    }

    /// Clave normalizada para detectar duplicados.
    pub fn dup_key(&self) -> String {
        format!(
            "{}|{}|{}",
            self.title.trim().to_lowercase(),
            self.artist.trim().to_lowercase(),
            self.duration_ms / 3000
        )
    }
}

#[derive(Clone, Debug)]
pub struct LibraryScan {
    pub tracks: Vec<Track>,
    pub source: TrackSource,
    /// Archivos en Music/ que no están referenciados por la base de datos.
    pub orphans: Vec<String>,
    /// Entradas de la base de datos cuyo archivo no existe.
    pub missing: Vec<String>,
    pub note: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Photo,
    Video,
}

#[derive(Clone, Debug)]
pub struct MediaItem {
    /// Ruta relativa dentro del dispositivo, p. ej. `DCIM/100APPLE/IMG_0001.JPG`.
    pub rel_path: String,
    pub file_name: String,
    pub folder: String,
    pub kind: MediaKind,
    pub ext: String,
    pub size: u64,
    pub mtime: i64,
}

impl MediaItem {
    pub fn year_month(&self) -> String {
        format_unix_ym(self.mtime)
    }

    pub fn date_text(&self) -> String {
        format_unix_ymd(self.mtime)
    }
}

#[derive(Clone, Debug, Default)]
pub struct MediaScan {
    pub items: Vec<MediaItem>,
    pub ignored_sidecars: usize,
}

/// Conversión ligera de timestamp Unix (UTC) a YYYY-MM-DD sin dependencias externas.
fn unix_to_ymd(ts: i64) -> (i32, u32, u32) {
    if ts <= 0 {
        return (1970, 1, 1);
    }
    let z = ts.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (y, m, d)
}

pub fn format_unix_ym(ts: i64) -> String {
    let (y, m, _) = unix_to_ymd(ts);
    format!("{y:04}-{m:02}")
}

pub fn format_unix_ymd(ts: i64) -> String {
    let (y, m, d) = unix_to_ymd(ts);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn format_bytes(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

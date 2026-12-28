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

//! Módulo E: gestión de música local (validación de formatos y detección de duplicados).

use crate::core::models::Track;
use crate::library::metadata::{extension_of, file_stem, read_tags};
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Formatos aceptados; ampliable añadiendo extensiones.
pub const SUPPORTED_EXTENSIONS: &[&str] = &["mp3", "m4a", "aac"];

#[derive(Clone, Debug, PartialEq)]
pub enum LocalStatus {
    Ready,
    Duplicate,
    Unsupported(String),
}

#[derive(Clone, Debug)]
pub struct LocalTrack {
    pub path: PathBuf,
    pub track: Track,
    pub status: LocalStatus,
}

pub fn is_supported(path: &Path) -> bool {
    path.extension()
        .map(|e| SUPPORTED_EXTENSIONS.contains(&e.to_string_lossy().to_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0') { '_' } else { c })
        .collect::<String>()
        .trim()
        .chars()
        .take(180)
        .collect()
}

pub fn sha256_file(p: &Path) -> Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn collect(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        if let Ok(rd) = std::fs::read_dir(path) {
            let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            v.sort();
            for p in v {
                collect(&p, out);
            }
        }
    } else if path.is_file() {
        out.push(path.to_path_buf());
    }
}

/// Analiza archivos/carpetas locales y los compara con la biblioteca del dispositivo.
pub fn scan_local(paths: &[PathBuf], device: &[Track]) -> Vec<LocalTrack> {
    let mut files = vec![];
    for p in paths {
        collect(p, &mut files);
    }
    let mut keys: HashSet<String> = device.iter().map(|t| t.dup_key()).collect();
    let mut seen_paths = HashSet::new();
    let mut out = vec![];
    for f in files {
        if !seen_paths.insert(f.clone()) {
            continue;
        }
        let name = f.to_string_lossy().into_owned();
        let size = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
        if !is_supported(&f) {
            if f.extension().is_some() && paths.iter().any(|p| p.is_file()) {
                out.push(LocalTrack {
                    track: Track { title: file_stem(&name), format: extension_of(&name), size, ..Default::default() },
                    path: f,
                    status: LocalStatus::Unsupported("formato no soportado (usa MP3 o AAC/M4A)".into()),
                });
            }
            continue;
        }
        match read_tags(&f) {
            Ok(tags) => {
                let track = Track {
                    rel_path: name.clone(),
                    title: if tags.title.is_empty() { file_stem(&name) } else { tags.title },
                    artist: if tags.artist.is_empty() { "Artista desconocido".into() } else { tags.artist },
                    album: if tags.album.is_empty() { "Álbum desconocido".into() } else { tags.album },
                    genre: tags.genre,
                    duration_ms: tags.duration_ms,
                    format: extension_of(&name),
                    size,
                    year: tags.year,
                    duplicate: false,
                };
                let status = if keys.insert(track.dup_key()) { LocalStatus::Ready } else { LocalStatus::Duplicate };
                out.push(LocalTrack { path: f, track, status });
            }
            Err(e) => out.push(LocalTrack {
                track: Track { title: file_stem(&name), format: extension_of(&name), size, ..Default::default() },
                path: f,
                status: LocalStatus::Unsupported(format!("archivo ilegible: {e}")),
            }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_filter() {
        assert!(is_supported(Path::new("a/B.MP3")));
        assert!(is_supported(Path::new("x.m4a")));
        assert!(!is_supported(Path::new("x.flac")));
    }

    #[test]
    fn sanitizes() {
        assert_eq!(sanitize("AC/DC: Back?"), "AC_DC_ Back_");
    }
}

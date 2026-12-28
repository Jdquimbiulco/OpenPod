//! Módulo D (parte segura): copia del iPod al PC con verificación de tamaño y SHA-256.
//! Nunca escribe ni borra nada en el dispositivo.

use super::validation::{sanitize, sha256_file};
use super::OpEvent;
use crate::core::models::Track;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

fn unique_dest(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let stem = Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = Path::new(name).extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .unwrap()
}

/// Copia `src` a `dst` calculando el hash de lo leído; devuelve (bytes, hash).
fn copy_hashed(
    src: &Path,
    dst: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64),
) -> Result<String, String> {
    let mut r = File::open(src).map_err(|e| format!("abrir origen: {e}"))?;
    let mut w = File::create(dst).map_err(|e| format!("crear destino: {e}"))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelado".into());
        }
        let n = r.read(&mut buf).map_err(|e| format!("leer: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        w.write_all(&buf[..n]).map_err(|e| format!("escribir: {e}"))?;
        done += n as u64;
        on_progress(done);
    }
    w.sync_all().map_err(|e| format!("sync: {e}"))?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn export_tracks(
    id: u64,
    root: PathBuf,
    udid: String,
    tracks: Vec<Track>,
    dest: PathBuf,
    cancel: Arc<AtomicBool>,
    emit: impl Fn(OpEvent),
) {
    let started = Instant::now();
    let names: Vec<String> = tracks.iter().map(|t| format!("{} — {}", t.artist, t.title)).collect();
    let total_bytes: u64 = tracks.iter().map(|t| t.size).sum();
    emit(OpEvent::Start { id, title: format!("Exportar {} canciones a {}", tracks.len(), dest.display()), names, total_bytes });
    let cache = crate::database::open_cache().ok();
    let (mut ok, mut failed, mut cancelled) = (0, 0, false);
    let mut base_done = 0u64;
    for (idx, t) in tracks.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
            break;
        }
        let src = root.join(&t.rel_path);
        let ext = std::path::Path::new(&t.rel_path).extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "mp3".into());
        let out = unique_dest(&dest, &sanitize(&format!("{} - {}.{}", t.artist, t.title, ext)));
        let total = std::fs::metadata(&src).map(|m| m.len()).unwrap_or(t.size);
        let result = copy_hashed(&src, &out, &cancel, |d| {
            emit(OpEvent::FileProgress { id, idx, done: d, total, total_done: base_done + d });
        })
        .and_then(|src_hash| {
            let dst_len = std::fs::metadata(&out).map(|m| m.len()).map_err(|e| e.to_string())?;
            if dst_len != total {
                return Err(format!("tamaño distinto ({dst_len} ≠ {total})"));
            }
            let dst_hash = sha256_file(&out).map_err(|e| e.to_string())?;
            if dst_hash != src_hash {
                return Err("hash SHA-256 distinto tras la copia".into());
            }
            Ok(())
        });
        base_done += total;
        if result.is_err() {
            let _ = std::fs::remove_file(&out); // solo borra el archivo parcial que creamos en el PC
        }
        let status = match &result {
            Ok(()) => "ok".to_string(),
            Err(e) => format!("error: {e}"),
        };
        if let Some(c) = &cache {
            crate::database::repository::log_op(c, &udid, "export", &t.rel_path, &status);
        }
        match &result {
            Ok(()) => ok += 1,
            Err(e) if e == "cancelado" => cancelled = true,
            Err(_) => failed += 1,
        }
        emit(OpEvent::FileDone { id, idx, result });
        if cancelled {
            break;
        }
    }
    emit(OpEvent::Finished { id, ok, failed, cancelled, secs: started.elapsed().as_secs_f64() });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_is_verified_and_unique() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.mp3");
        std::fs::write(&src, vec![7u8; 3_000_000]).unwrap();
        let dst = d.path().join("b.mp3");
        let cancel = AtomicBool::new(false);
        let h = copy_hashed(&src, &dst, &cancel, |_| {}).unwrap();
        assert_eq!(h, sha256_file(&dst).unwrap());
        assert_eq!(unique_dest(d.path(), "a.mp3"), d.path().join("a (2).mp3"));
    }

    #[test]
    fn cancel_stops_copy() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("a.mp3");
        std::fs::write(&src, vec![1u8; 10]).unwrap();
        let cancel = AtomicBool::new(true);
        assert!(copy_hashed(&src, &d.path().join("c"), &cancel, |_| {}).is_err());
    }
}

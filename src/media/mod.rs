//! Módulo de fotos y videos (DCIM) en modo solo lectura sobre el iPod.
//!
//! Filtra archivos auxiliares de iOS (.AAE, .THM, .MISC) y permite generar
//! miniaturas en caché local y exportar al PC con verificación SHA-256.

use crate::core::models::{MediaItem, MediaKind, MediaScan};
use crate::sync::validation::{sanitize, sha256_file};
use crate::sync::OpEvent;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};

const PHOTO_EXTS: &[&str] = &["jpg", "jpeg", "png", "heic", "heif", "gif", "webp"];
const VIDEO_EXTS: &[&str] = &["mov", "mp4", "m4v", "3gp"];

pub fn classify_ext(ext: &str) -> Option<MediaKind> {
    let low = ext.to_lowercase();
    if PHOTO_EXTS.contains(&low.as_str()) {
        Some(MediaKind::Photo)
    } else if VIDEO_EXTS.contains(&low.as_str()) {
        Some(MediaKind::Video)
    } else {
        None
    }
}

pub fn scan_media(root: &Path) -> MediaScan {
    let dcim = root.join("DCIM");
    let Ok(dirs) = std::fs::read_dir(&dcim) else {
        return MediaScan::default();
    };
    let mut items = Vec::new();
    let mut ignored_sidecars = 0usize;

    for d in dirs.flatten() {
        let folder = d.file_name().to_string_lossy().into_owned();
        if folder.starts_with('.') {
            continue;
        }
        let Ok(files) = std::fs::read_dir(d.path()) else { continue };
        for f in files.flatten() {
            let file_name = f.file_name().to_string_lossy().into_owned();
            if file_name.starts_with('.') {
                continue;
            }
            let Ok(md) = f.metadata() else { continue };
            if !md.is_file() {
                continue;
            }
            let ext = Path::new(&file_name)
                .extension()
                .map(|e| e.to_string_lossy().to_uppercase())
                .unwrap_or_default();
            let Some(kind) = classify_ext(&ext) else {
                ignored_sidecars += 1;
                continue;
            };
            let mtime = md
                .modified()
                .ok()
                .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            items.push(MediaItem {
                rel_path: format!("DCIM/{folder}/{file_name}"),
                file_name,
                folder: folder.clone(),
                kind,
                ext,
                size: md.len(),
                mtime,
            });
        }
    }

    // Más recientes primero
    items.sort_by(|a, b| b.mtime.cmp(&a.mtime).then(a.file_name.cmp(&b.file_name)));
    MediaScan { items, ignored_sidecars }
}

fn thumb_cache_path(udid: &str, item: &MediaItem) -> PathBuf {
    let mut h = Sha256::new();
    h.update(item.rel_path.as_bytes());
    h.update(item.size.to_le_bytes());
    h.update(item.mtime.to_le_bytes());
    let key: String = h.finalize().iter().take(12).map(|b| format!("{b:02x}")).collect();
    let dir = crate::database::data_dir().join("thumbs").join(sanitize(udid));
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{key}.jpg"))
}

/// Devuelve la ruta de una miniatura JPEG en caché (generándola si aún no existe).
pub fn ensure_thumbnail(root: &Path, udid: &str, item: &MediaItem) -> Option<PathBuf> {
    let dst = thumb_cache_path(udid, item);
    if dst.exists() && std::fs::metadata(&dst).map(|m| m.len() > 0).unwrap_or(false) {
        return Some(dst);
    }
    let src = root.join(&item.rel_path);
    if !src.exists() {
        return None;
    }

    match item.kind {
        MediaKind::Photo => {
            // Para JPG/PNG/GIF/WEBP usamos gdk-pixbuf en memoria escalado a 240px y guardamos JPEG en caché.
            if !matches!(item.ext.as_str(), "HEIC" | "HEIF") {
                if let Ok(pb) = gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(&src, 240, 240, true) {
                    if pb.savev(&dst, "jpeg", &[("quality", "80")]).is_ok() {
                        return Some(dst);
                    }
                }
            }
            // Fallback (HEIC/HEIF o formatos raros): ffmpeg
            let ok = Command::new("ffmpeg")
                .args(["-y", "-loglevel", "error", "-i"])
                .arg(&src)
                .args(["-vf", "scale=240:-1", "-frames:v", "1"])
                .arg(&dst)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            ok.then_some(dst)
        }
        MediaKind::Video => {
            let ok = Command::new("ffmpegthumbnailer")
                .arg("-i")
                .arg(&src)
                .arg("-o")
                .arg(&dst)
                .args(["-s", "240", "-q", "7"])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok && dst.exists() {
                return Some(dst);
            }
            let ok = Command::new("ffmpeg")
                .args(["-y", "-loglevel", "error", "-ss", "00:00:01", "-i"])
                .arg(&src)
                .args(["-vf", "scale=240:-1", "-frames:v", "1"])
                .arg(&dst)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            ok.then_some(dst)
        }
    }
}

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

/// Exporta fotos y videos del iPod al PC con verificación de tamaño y SHA-256.
pub fn export_media(
    id: u64,
    root: PathBuf,
    udid: String,
    items: Vec<MediaItem>,
    dest: PathBuf,
    organize_by_date: bool,
    cancel: Arc<AtomicBool>,
    emit: impl Fn(OpEvent),
) {
    let started = Instant::now();
    let names: Vec<String> = items
        .iter()
        .map(|m| {
            let tag = if m.kind == MediaKind::Video { "Video" } else { "Foto" };
            format!("[{tag}] {} ({})", m.file_name, m.date_text())
        })
        .collect();
    let total_bytes: u64 = items.iter().map(|m| m.size).sum();
    emit(OpEvent::Start {
        id,
        title: format!("Exportando {} elementos multimedia a {}", items.len(), dest.display()),
        names,
        total_bytes,
    });

    let cache = crate::database::open_cache().ok();
    let (mut ok, mut failed, mut cancelled) = (0usize, 0usize, false);
    let mut base_done = 0u64;

    for (idx, item) in items.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
            break;
        }
        let target_dir = if organize_by_date {
            let sub = if item.kind == MediaKind::Video { "Videos" } else { "Fotos" };
            dest.join(sub).join(item.year_month())
        } else {
            dest.clone()
        };
        if let Err(e) = std::fs::create_dir_all(&target_dir) {
            failed += 1;
            emit(OpEvent::FileDone { id, idx, result: Err(format!("crear carpeta: {e}")) });
            continue;
        }
        let src = root.join(&item.rel_path);
        let out = unique_dest(&target_dir, &sanitize(&item.file_name));
        let total = std::fs::metadata(&src).map(|m| m.len()).unwrap_or(item.size);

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
            let _ = std::fs::remove_file(&out);
        }
        let status = match &result {
            Ok(()) => "ok".to_string(),
            Err(e) => format!("error: {e}"),
        };
        if let Some(c) = &cache {
            crate::database::repository::log_op(c, &udid, "export_media", &item.rel_path, &status);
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

    emit(OpEvent::Finished {
        id,
        ok,
        failed,
        cancelled,
        secs: started.elapsed().as_secs_f64(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_dcim_and_filters_sidecars() {
        let d = tempfile::tempdir().unwrap();
        let apple = d.path().join("DCIM/100APPLE");
        std::fs::create_dir_all(&apple).unwrap();
        std::fs::create_dir_all(d.path().join("DCIM/.MISC")).unwrap();
        std::fs::write(apple.join("IMG_0001.JPG"), b"jpg").unwrap();
        std::fs::write(apple.join("IMG_0001.AAE"), b"xml").unwrap();
        std::fs::write(apple.join("IMG_0002.MOV"), b"mov").unwrap();
        std::fs::write(d.path().join("DCIM/.MISC/hidden.JPG"), b"x").unwrap();

        let scan = scan_media(d.path());
        assert_eq!(scan.items.len(), 2);
        assert_eq!(scan.ignored_sidecars, 1);
        assert!(scan.items.iter().any(|i| i.kind == MediaKind::Photo && i.file_name == "IMG_0001.JPG"));
        assert!(scan.items.iter().any(|i| i.kind == MediaKind::Video && i.file_name == "IMG_0002.MOV"));
    }
}

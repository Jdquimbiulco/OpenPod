//! Montaje AFC (GVFS) del dispositivo: la ruta se detecta dinámicamente.

use std::path::{Path, PathBuf};
use std::process::Command;

fn gvfs_dir() -> Option<PathBuf> {
    if let Ok(rt) = std::env::var("XDG_RUNTIME_DIR") {
        let p = Path::new(&rt).join("gvfs");
        if p.exists() {
            return Some(p);
        }
    }
    let uid = Command::new("id").arg("-u").output().ok()?;
    let uid = String::from_utf8_lossy(&uid.stdout).trim().to_string();
    let p = PathBuf::from(format!("/run/user/{uid}/gvfs"));
    p.exists().then_some(p)
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase()
}

/// Busca el punto de montaje AFC (servicio de medios, sin `port=`) para el UDID.
pub fn find_mount(udid: &str) -> Option<PathBuf> {
    let dir = gvfs_dir()?;
    let want = norm(udid);
    let mut best: Option<PathBuf> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("afc:") && norm(&name).contains(&want) {
            if !name.contains("port=") {
                return Some(e.path());
            }
            best.get_or_insert(e.path());
        }
    }
    // Un montaje con port= es el de aplicaciones (house_arrest): no sirve para medios.
    let _ = best;
    None
}

/// Solicita a GVFS que monte el dispositivo y espera hasta ~8 s.
pub fn ensure_mounted(udid: &str) -> Result<PathBuf, String> {
    if let Some(p) = find_mount(udid) {
        return Ok(p);
    }
    let _ = Command::new("gio")
        .args(["mount", &format!("afc://{udid}/")])
        .output()
        .map_err(|e| format!("No se pudo ejecutar gio: {e}"))?;
    for _ in 0..16 {
        if let Some(p) = find_mount(udid) {
            return Ok(p);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    Err("El iPod está emparejado pero GVFS no lo montó (AFC). Comprueba que gvfs-afc esté instalado y que el iPod esté desbloqueado.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalizes_udids() {
        assert_eq!(norm("afc:host=AB-12"), "afchostab12");
    }
}

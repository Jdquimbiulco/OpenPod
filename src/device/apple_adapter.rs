//! Abstracción de comunicación con el dispositivo Apple.
//!
//! La única implementación real es `AfcAdapter`, que accede al servicio AFC
//! (com.apple.afc) a través del montaje GVFS. AFC permite leer/escribir archivos
//! del directorio multimedia, pero NO registra canciones en la biblioteca de iOS 9
//! (eso requiere el servicio ATC/sincronización de iTunes). Por eso la escritura
//! está deshabilitada y se explica técnicamente en `WriteSupport`.

use crate::core::models::DeviceInfo;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AdapterError {
    #[error("Operación no soportada: {0}")]
    Unsupported(String),
    #[error("Dispositivo no conectado")]
    Disconnected,
    #[error("E/S: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Debug)]
pub struct Capabilities {
    pub read_files: bool,
    pub read_library_db: bool,
    pub export_to_pc: bool,
    pub write_music: bool,
    pub write_reason: &'static str,
}

pub const WRITE_REASON: &str = "iOS 9.3.5 solo incorpora canciones a la app Música cuando se registran en \
MediaLibrary.sqlitedb mediante el protocolo de sincronización de iTunes (servicio ATC, \
propietario y no implementado en libimobiledevice). Copiar un MP3 por AFC a \
iTunes_Control/Music no lo hace visible, y editar la base de datos directamente \
puede corromper la biblioteca. libgpod solo soporta iPods clásicos/nano (iTunesDB), \
no iTunesCDB/MediaLibrary de iOS. Por seguridad, la escritura permanece deshabilitada.";

pub trait AppleDeviceAdapter {
    fn connect(&mut self) -> Result<(), AdapterError>;
    fn disconnect(&mut self);
    fn get_device_info(&self) -> &DeviceInfo;
    fn capabilities(&self) -> Capabilities;
    fn read_file(&self, rel: &str) -> Result<Vec<u8>, AdapterError>;
    fn transfer_file(&self, local: &Path, remote_rel: &str) -> Result<(), AdapterError>;
    fn sync_library(&self) -> Result<(), AdapterError>;
}

pub struct AfcAdapter {
    info: DeviceInfo,
    root: PathBuf,
    connected: bool,
}

impl AfcAdapter {
    pub fn new(info: DeviceInfo, root: PathBuf) -> Self {
        Self { info, root, connected: false }
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
}

impl AppleDeviceAdapter for AfcAdapter {
    fn connect(&mut self) -> Result<(), AdapterError> {
        if !self.root.join("iTunes_Control").exists() {
            return Err(AdapterError::Disconnected);
        }
        self.connected = true;
        Ok(())
    }
    fn disconnect(&mut self) {
        self.connected = false;
    }
    fn get_device_info(&self) -> &DeviceInfo {
        &self.info
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            read_files: true,
            read_library_db: true,
            export_to_pc: true,
            write_music: false,
            write_reason: WRITE_REASON,
        }
    }
    fn read_file(&self, rel: &str) -> Result<Vec<u8>, AdapterError> {
        if !self.connected {
            return Err(AdapterError::Disconnected);
        }
        if rel.contains("..") {
            return Err(AdapterError::Unsupported("ruta no válida".into()));
        }
        Ok(std::fs::read(self.root.join(rel))?)
    }
    fn transfer_file(&self, _local: &Path, _remote_rel: &str) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported(WRITE_REASON.into()))
    }
    fn sync_library(&self) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported(WRITE_REASON.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_are_refused() {
        let a = AfcAdapter::new(DeviceInfo::default(), PathBuf::from("/nonexistent"));
        assert!(matches!(a.transfer_file(Path::new("a.mp3"), "x"), Err(AdapterError::Unsupported(_))));
        assert!(!a.capabilities().write_music);
    }
}

pub mod atc;
pub mod transfer;
pub mod validation;

/// Eventos de una operación larga (exportación, etc.) hacia la interfaz.
#[derive(Clone, Debug)]
pub enum OpEvent {
    Start { id: u64, title: String, names: Vec<String>, total_bytes: u64 },
    FileProgress { id: u64, idx: usize, done: u64, total: u64, total_done: u64 },
    FileDone { id: u64, idx: usize, result: Result<(), String> },
    Finished { id: u64, ok: usize, failed: usize, cancelled: bool, secs: f64 },
}

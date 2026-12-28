//! Módulo F: la caché local nunca sustituye la información del dispositivo;
//! solo evita releer etiquetas de archivos que no han cambiado (tamaño + mtime).
#[allow(unused_imports)]
pub use crate::database::repository::{get_meta, put_meta};

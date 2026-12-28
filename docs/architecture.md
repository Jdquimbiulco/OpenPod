# Arquitectura

```
UI (GTK4 + libadwaita)  ──mensajes async-channel──  hilos de trabajo
 ui/window, library_view,                          app.rs (monitor USB, cada 2 s)
 device_view, transfers_view                       library::scanner (lectura biblioteca)
                                                   sync::transfer (exportar con SHA-256)
device/   detection (idevice*), connection (GVFS/AFC), apple_adapter (trait + AfcAdapter)
library/  scanner (MediaLibrary + fallback), metadata (lofty), cache
database/ caché SQLite local (~/.local/share/openpod/cache.db): devices, file_meta, operations, sync_state
sync/     validation (formatos, duplicados locales), transfer (exportación verificada)
```

Decisiones:
- **Sin Tokio**: hilos estándar + `async-channel` y el bucle de GLib; menos dependencias y RAM.
- **Procesos controlados** (`idevice_id`, `ideviceinfo`, `idevicepair`, `gio`) sin shell y con argumentos fijos para detección; los datos se leen por el sistema de archivos GVFS. No hay bindings Rust maduros de libimobiledevice.
- **rusqlite** en lugar de SQLx: sin runtime async, ligero.
- **Solo lectura por defecto**: la base original se copia a un directorio temporal junto con `-wal`/`-shm` y se abre la copia.
- La caché (tamaño + mtime) evita releer etiquetas de ~1040 archivos en cada conexión.
- Duplicados: clave título+artista+duración (±3 s).

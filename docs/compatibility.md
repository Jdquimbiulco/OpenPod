# Compatibilidad y prueba de viabilidad (Fase 1 + Análisis REA)

Dispositivo objetivo: iPod Touch 5.ª gen (A1421, N78AP), iOS 9.3.5. Equipo: Arch/Omarchy x86_64.
Versiones: libimobiledevice 1.4.0, libgpod 0.8.3, GTK 4.24, libadwaita 1.10, SQLite 3.54, `idevice` 0.1.69 (Rust).

| Funcionalidad | Tecnología | Compatibilidad | Limitaciones | Prueba realizada |
|---|---|---|---|---|
| Detección USB | `idevice_id -l` / `usbmuxd` | Sí | Requiere `usbmuxd` activo | Comprobado con el iPod Touch 5 real |
| Emparejamiento | `idevicepair validate/pair` | Sí | El usuario debe pulsar «Confiar» en el iPod | Comprobado |
| Info del dispositivo | `ideviceinfo` (`com.apple.disk_usage`) | Sí | — | Comprobado |
| Acceso a archivos | AFC vía GVFS y `idevice::afc::AfcClient` | Sí | Ruta GVFS detectada dinámicamente | Comprobado |
| Leer `MediaLibrary.sqlitedb` | SQLite (copia temporal + WAL/SHM) | Sí (1.049 canciones leídas del esquema real de iOS 9.3.5: `item_pid`, `base_location`, `item_extra`, `item_artist`, `album`, `genre`) | Respaldo automático con lectura de etiquetas ID3 si falta la BD | Verificado con REA (`inspect_sqlite_database`, SHA-256 `474ef8a5...`) y consulta SQL real |
| Metadatos y carátulas | `lofty` (ID3/MP4) | Sí | Carátulas leídas de etiquetas incrustadas | Tests unitarios |
| Exportar iPod → PC | AFC + verificación tamaño y SHA-256 | Sí | — | Tests unitarios |
| **Añadir música PC → iPod** | **`com.apple.atc` (AirTraffic Delta Sync) + firma Grappa `.cig` + AFC Airlock** | **Sí (habilitado)** | Máximo 499 canciones por sesión; requiere emparejamiento válido y biblioteca existente (`iTunesPrefs`) | **Handshake ATC, respuesta Grappa de 83 bytes y transferencia real verificados en vivo con iPod Touch 5 (iOS 9.3.5)** |

## Cómo funciona la importación de música (hallazgos REA + protocolo ATC)

Al inspeccionar los artefactos reales del iPod (`MediaLibrary.sqlitedb`, `iTunes_Control/Sync/Media/Sync_00000000.plist`, `Sync_00000000.plist.cig` de 21 bytes con entropía verificada por REA `inspect_byte_entropy`, e `iTunesPrefs.plist`):

1. **No se edita `MediaLibrary.sqlitedb` directamente**: eso evitaría los triggers/firmas internas y podría corromper la biblioteca.
2. **Protocolo oficial `com.apple.atc`**: OpenPod abre `com.apple.atc` vía `usbmuxd`/`lockdownd` usando tramas de longitud little-endian de 32 bits + plist binario (`bplist00`).
3. **Firma Grappa (`.cig` de 21 bytes)**: en `RequestingSync`, el host envía el bloque `HostInfo.Grappa` (84 bytes) junto con el `LibraryID` recuperado de `iTunesPrefs` (`catalog_id ^ user_id`). El iPod responde con `ReadyForSync` y un bloque Grappa de 83 bytes; a partir de él se derivan la clave AES-128 y la máscara HMAC-SHA1 que producen la firma `Sync_00000000.plist.cig` (`0x01` + 20 bytes) que `MLSyncClient` valida antes de importar.
4. **Delta Sync seguro (`SyncTypes.Media = 1`)**: OpenPod sube `Sync_00000000.plist` (con `update_db_info` + `insert_track` por cada canción) y su `.cig` por AFC, envía `FinishedSyncingMetadata` con `SyncTypes.Media = 1` (jamás `2`/Reset), sube los archivos de audio a `Airlock/Media/<AssetID>.<ext>` con verificación de tamaño y SHA-256, los renombra a `Airlock/Media/<AssetID>` (y carátula opcional en `Airlock/Media/Artwork/<AssetID>`), y envía `FileComplete` con la ruta final `iTunes_Control/Music/F<00..49>/<4 LETRAS>.<ext>`.
5. El propio `medialibraryd` del iPod mueve el archivo y registra la canción en `MediaLibrary.sqlitedb`, dejándola disponible en la app Música nativa sin tocar las 1.049 canciones previas.

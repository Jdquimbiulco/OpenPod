# Protocolo de dispositivo

1. `idevice_id -l` → UDID por usbmuxd.
2. `idevicepair -u UDID validate` → emparejamiento (si falla: estado «Emparejamiento requerido»).
3. `ideviceinfo -u UDID` y `-q com.apple.disk_usage` → nombre, modelo, iOS, capacidad.
4. `gio mount afc://UDID/` si no existe `$XDG_RUNTIME_DIR/gvfs/afc:host=…` (se ignoran montajes con `port=`, que son de apps).
5. Biblioteca: `iTunes_Control/iTunes/MediaLibrary.sqlitedb` (+WAL/SHM) copiada a /tmp; `item_extra.location` (`Fxx/NOMBRE.ext`) relaciona filas con `iTunes_Control/Music/Fxx/…`.

Estados: Sin dispositivo → Detectado → Emparejamiento requerido → Conectado (Explorando biblioteca) / Error.
Ver `compatibility.md` para operaciones de escritura.

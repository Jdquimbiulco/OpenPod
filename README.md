# OpenPod Manager

Aplicación de escritorio nativa para **Linux** escrita en **Rust + GTK4 + libadwaita** para explorar, respaldar y transferir música a dispositivos **iPod Touch y dispositivos iOS** directamente desde tu PC — **sin iTunes, sin Windows, sin máquinas virtuales y sin jailbreak**.

> Probado en hardware real con **iPod Touch 5.ª generación (A1421, iOS 9.3.5)** en Linux x86_64.

---

## Características principales

- **Detección automática por USB:** detecta tu dispositivo Apple al conectarlo, valida el emparejamiento y ofrece un botón para emparejar si aún no confía en el ordenador.
- **Información del dispositivo:** muestra nombre, modelo, hardware, versión de iOS, espacio usado/disponible y estadísticas de la biblioteca (canciones, duplicados, archivos huérfanos).
- **Lectura rápida y segura de la biblioteca:** lee `MediaLibrary.sqlitedb` desde una copia temporal (respetando WAL/SHM) sin abrir ni tocar nunca la base original del dispositivo, con carga progresiva en la interfaz y caché local SQLite.
- **Exploración completa:** vistas de **Biblioteca**, **Artistas**, **Álbumes** y **Canciones**, con búsqueda instantánea, ordenamiento por columna, filtro de duplicados, selección múltiple y visualización de carátulas.
- **Transferencia PC → iPod (app Música nativa):** añade archivos **MP3** y **M4A/AAC** (con metadatos y carátulas incrustadas) directamente a la app **Música** nativa de iOS mediante el protocolo oficial **Apple AirTraffic (`com.apple.atc`) + AFC Airlock** en modo **Delta Sync**, conservando intactas todas las canciones existentes.
- **Exportación iPod → PC:** respalda canciones seleccionadas del dispositivo hacia tu ordenador con barra de progreso, cancelación segura y verificación de tamaño y hash **SHA-256**.
- **Fotos y Videos (`DCIM`):** galería con miniaturas en caché (incluyendo videos vía `ffmpegthumbnailer`/`ffmpeg`), filtro por **Todo / Fotos / Videos**, ocultación automática de archivos auxiliares (`.AAE`, `.THM`, `.MISC`) y exportación al PC verificada con **SHA-256** (con opción de organizar en `Fotos/AAAA-MM` y `Videos/AAAA-MM`).
- **Ligero y nativo:** sin Electron ni servidores web locales; interfaz nativa GTK4 + libadwaita responsiva durante todas las operaciones.

---

## Compatibilidad de dispositivos

| Dispositivo | Estado | Notas |
|---|---|---|
| **iPod Touch 5.ª gen (iOS 9.3.5)** | **Probado y funcional** | Detección, lectura de biblioteca, exportación y transferencia de música verificadas en hardware real. |
| **Otros iPod Touch / iPhone / iPad con iOS** | **Compatible a nivel de protocolo (en pruebas)** | Usa el protocolo estándar `com.apple.atc` + `MediaLibrary.sqlitedb` (iOS 7 hasta versiones modernas). Requiere pruebas en más modelos/versiones. |
| **iPod Classic / Nano / Shuffle (sin iOS)** | **No soportado** | Esos modelos usan `iTunesDB` por almacenamiento masivo USB (`libgpod`), no `com.apple.atc`. |

### Requisitos en el dispositivo iOS para transferir música
1. El dispositivo debe estar **emparejado** («Confiar en este ordenador»).
2. Debe tener una identidad de biblioteca existente (`iTunes_Control/iTunes/iTunesPrefs`, creada si alguna vez se sincronizó con iTunes/Finder).
3. No debe tener **Biblioteca musical de iCloud / Apple Music Sync** activada (iOS bloquea la sincronización local por USB cuando la biblioteca está gestionada por iCloud).

---

## Requisitos del sistema (Linux)

Necesitas **Rust** (1.85+) y las bibliotecas de desarrollo de GTK4, libadwaita, SQLite y libimobiledevice:

### Arch Linux / Omarchy
```bash
sudo pacman -S gtk4 libadwaita libimobiledevice usbmuxd gvfs-afc sqlite pkgconf base-devel ffmpegthumbnailer
```

### Ubuntu / Debian
```bash
sudo apt install libgtk-4-dev libadwaita-1-dev libsqlite3-dev libimobiledevice-utils usbmuxd gvfs-backends pkg-config build-essential
```

### Fedora
```bash
sudo dnf install gtk4-devel libadwaita-devel sqlite-devel libimobiledevice-utils usbmuxd gvfs-afc pkgconf-pkg-config gcc
```

> Asegúrate de que el servicio `usbmuxd` esté activo al conectar tu dispositivo (`sudo systemctl enable --now usbmuxd` si tu distribución no lo inicia automáticamente por udev).

---

## Compilación y uso

```bash
git clone https://github.com/Jdquimbiulco/OpenPod.git
cd OpenPod
cargo build --release
```

Ejecuta la aplicación:

```bash
./target/release/openpod-manager
```

Si quieres ver registros detallados en la terminal:

```bash
RUST_LOG=info ./target/release/openpod-manager
```

### Cómo transferir música a tu dispositivo
1. Conecta y desbloquea tu iPod/iPhone por USB.
2. Espera a que aparezca la biblioteca en **OpenPod Manager**.
3. Ve a la pestaña **Transferencias** y pulsa **«Añadir música»** (o arrastra archivos/carpetas MP3 o M4A/AAC a la ventana).
4. Revisa la vista previa (los duplicados ya presentes en el dispositivo se detectan automáticamente).
5. Pulsa **«Transferir al iPod»** y espera a que finalice la sincronización. Tus canciones aparecerán en la app **Música** nativa.

---

## Seguridad e integridad de datos

OpenPod Manager está diseñado para proteger tu biblioteca:

- **Solo Delta Sync (`SyncTypes.Media = 1`):** nunca envía un Reset Sync; tus canciones anteriores no se borran ni se reemplazan.
- **Sin edición directa de `MediaLibrary.sqlitedb`:** la base de datos del dispositivo solo se lee mediante una copia temporal. Es el propio demonio `medialibraryd` de iOS quien importa cada pista recibida por `com.apple.atc`.
- **Verificación SHA-256:** tanto al subir archivos al dispositivo (Airlock) como al exportar al PC se verifica tamaño y hash SHA-256.
- **Máximo 499 canciones por sesión** para respetar el límite de operaciones por archivo de Apple.

---

## Estructura del proyecto

```text
src/
├── main.rs                 # Punto de entrada GTK4/libadwaita
├── app.rs                  # Monitor USB y canal de eventos hacia la UI
├── core/models.rs          # Modelos de dispositivo y canciones
├── device/                 # Detección (usbmuxd/libimobiledevice), montaje GVFS/AFC y adaptador
├── library/                # Lectura de MediaLibrary.sqlitedb, etiquetas (lofty) y caché
├── media/                  # Escaneo de DCIM (fotos/videos), miniaturas en caché y exportación SHA-256
├── sync/
│   ├── atc.rs              # Motor oficial Apple AirTraffic (com.apple.atc) + firma Grappa (.cig)
│   ├── transfer.rs         # Exportación verificada iPod → PC
│   └── validation.rs       # Validación de formatos y detección de duplicados
├── database/               # Caché local SQLite (~/.local/share/openpod/cache.db)
└── ui/                     # Ventana principal, barra lateral, biblioteca, transferencias y dispositivo
docs/
├── architecture.md
├── compatibility.md
└── device-protocol.md
```

---

## Pruebas

```bash
# Pruebas unitarias (sin dispositivo conectado)
cargo test

# Prueba de handshake ATC en vivo (solo lectura, con dispositivo conectado)
OPENPOD_UDID=<TU_UDID> cargo test probe_live_atc_handshake -- --ignored --nocapture
```

---

## Créditos y agradecimientos

- Protocolo `com.apple.atc` y documentación de ingeniería inversa inspirados en el proyecto de código abierto [rustunes](https://github.com/fbiba/rustunes) (MIT).
- Comunicación USB/Lockdown/AFC en Rust puro mediante el crate [`idevice`](https://crates.io/crates/idevice).
- Ecosistema [libimobiledevice](https://libimobiledevice.org/).

## Licencia

Distribuido bajo licencia **GPL-3.0-or-later**. Consulta el archivo [LICENSE](LICENSE) para más detalles.

## Aviso legal y marcas registradas

OpenPod Manager es un proyecto independiente de código abierto desarrollado con fines de interoperabilidad y **no está afiliado, patrocinado ni respaldado por Apple Inc.** *Apple, iPod, iPod Touch, iPhone, iPad, iOS, iTunes* y *Finder* son marcas registradas de Apple Inc. en EE. UU. y otros países. Esta herramienta está destinada únicamente a gestionar archivos de audio propios del usuario y no elude protecciones DRM de contenido comercial.

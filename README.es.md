<div align="center">

# OpenPod Manager

**Aplicación nativa de escritorio para Linux para sincronizar música y exportar fotos y videos desde tu iPod Touch o dispositivo iOS — sin iTunes, sin Windows y sin jailbreak.**

[![Licencia: GPL v3](https://img.shields.io/badge/Licencia-GPLv3-blue.svg)](LICENSE)
[![Hecho en Rust](https://img.shields.io/badge/Rust-GTK4%20%2B%20libadwaita-orange.svg)](#stack-tecnológico)
[![Plataforma: Linux](https://img.shields.io/badge/Plataforma-Linux-lightgrey.svg)](#instalación)

[English](README.md) · **Español**

<br>

<img src="docs/screenshots/library.png" alt="OpenPod Manager" width="680">

</div>

---

## ¿Por qué OpenPod?

Gestionar un iPod Touch o dispositivo iOS antiguo en Linux suele implicar máquinas virtuales con Windows, instalaciones rotas de iTunes o carpetas `DCIM/100APPLE` desordenadas llenas de archivos `.AAE`. **OpenPod Manager** reúne en una sola aplicación nativa y ligera de Linux la gestión de tu **música** y la exportación limpia de tus **fotos y videos** por USB.

> Probado en hardware real: **iPod Touch 5.ª generación (A1421, iOS 9.3.5)** en Arch/Omarchy Linux (`x86_64`).

---

## Características

- **Detección y emparejamiento automático por USB:** detecta dispositivos iOS vía `usbmuxd` y permite emparejar directamente desde la app.
- **Pasar música a la app Música nativa (PC → iPod):** transfiere archivos **MP3** y **M4A/AAC** (con etiquetas y carátulas incrustadas) mediante el protocolo oficial **Apple AirTraffic (`com.apple.atc`) en modo Delta Sync** — conserva intactas todas tus canciones existentes y nunca edita `MediaLibrary.sqlitedb` a mano.
- **Explorar y exportar música (iPod → PC):** buscador instantáneo, vistas de Artistas / Álbumes / Canciones, filtro de duplicados, vista previa de carátulas y exportación verificada con **SHA-256**.
- **Gestor de Fotos y Videos (`DCIM` → PC):**
  - Vistas en **Cuadrícula** y **Lista** con miniaturas en caché (incluyendo fotogramas reales de videos).
  - Filtros **Todo / Fotos / Videos** y búsqueda por nombre o fecha.
  - Oculta automáticamente archivos auxiliares de iOS (`.AAE`, `.THM`, `.MISC`).
  - Exportación al PC verificada con **SHA-256** y organización opcional por fecha (`Fotos/AAAA-MM` y `Videos/AAAA-MM`).
- **Progreso circular global:** indicador circular en la barra superior visible desde cualquier pestaña durante las transferencias, con acceso en un clic a **Transferencias** para ver detalles o cancelar.

---

## Compatibilidad

| Dispositivo | Estado | Notas |
|---|---|---|
| **iPod Touch 5.ª gen (iOS 9.3.5)** | **Verificado** | Lectura, sincronización y exportación de música + exportación de fotos y videos probadas en hardware real. |
| **Otros iPod Touch / iPhone / iPad (iOS 7+)** | **Compatible a nivel de protocolo** | Usa `com.apple.atc` + `MediaLibrary.sqlitedb` + `DCIM`. Se agradecen reportes de pruebas. |
| **iPod Classic / Nano / Shuffle** | **No soportado** | Usan `iTunesDB` por almacenamiento masivo (`libgpod`), no protocolos de iOS. |

**Requisitos para transferir música PC → iOS:** dispositivo emparejado («Confiar en este ordenador»), identidad de biblioteca existente (`iTunesPrefs` de una sincronización previa) y **Biblioteca musical de iCloud / Apple Music Sync** desactivada.

---

## Stack tecnológico

- **Lenguaje:** Rust
- **Interfaz gráfica:** GTK4 + libadwaita (`gtk4-rs`, `libadwaita-rs`, Cairo)
- **Protocolos Apple:** [`idevice`](https://crates.io/crates/idevice) (`com.apple.atc` AirTraffic + AFC sobre `usbmuxd`), `libimobiledevice`, GVFS-AFC
- **Metadatos y multimedia:** `lofty` (etiquetas ID3/MP4 y carátulas), `ffmpegthumbnailer` / `ffmpeg` (miniaturas de video)
- **Caché e integridad:** SQLite (`rusqlite`), verificación de transferencias con SHA-256

---

## Instalación

### Instalación rápida (Sin instalar Rust — Linux `x86_64`)

1. Instala las librerías de ejecución de tu distribución:

**Arch Linux / Omarchy**
```bash
sudo pacman -S gtk4 libadwaita libimobiledevice usbmuxd gvfs-afc ffmpegthumbnailer
```

**Ubuntu / Debian**
```bash
sudo apt install libgtk-4-1 libadwaita-1-0 libimobiledevice-utils usbmuxd gvfs-backends ffmpegthumbnailer
```

**Fedora**
```bash
sudo dnf install gtk4 libadwaita libimobiledevice-utils usbmuxd gvfs-afc ffmpegthumbnailer
```

2. Descarga e instala el binario precompilado + acceso en el lanzador de aplicaciones:

```bash
curl -fsSL https://raw.githubusercontent.com/Jdquimbiulco/OpenPod/main/install.sh | bash
```

*(Asegúrate de que `usbmuxd` esté activo al conectar tu dispositivo).*

### Compilar desde el código fuente (Desarrolladores)

Requiere **Rust 1.85+** y cabeceras de desarrollo (`libgtk-4-dev`, `libadwaita-1-dev`, `libsqlite3-dev`, `pkg-config`).

```bash
git clone https://github.com/Jdquimbiulco/OpenPod.git
cd OpenPod
cargo build --release
install -Dm755 target/release/openpod-manager ~/.local/bin/openpod-manager
install -Dm644 data/io.github.openpod.Manager.desktop ~/.local/share/applications/io.github.openpod.Manager.desktop
```

---

## Créditos

- Investigación del protocolo `com.apple.atc` inspirada en [rustunes](https://github.com/fbiba/rustunes) (MIT).
- Transporte USB/Lockdown/AFC en Rust puro gracias a [`idevice`](https://crates.io/crates/idevice) y el ecosistema [libimobiledevice](https://libimobiledevice.org/).

## Licencia y aviso legal

Distribuido bajo licencia **GPL-3.0-or-later** — consulta [LICENSE](LICENSE).

OpenPod Manager es un proyecto independiente de código abierto desarrollado con fines de interoperabilidad y **no está afiliado, patrocinado ni respaldado por Apple Inc.** *Apple, iPod, iPod Touch, iPhone, iPad, iOS, iTunes* y *Finder* son marcas registradas de Apple Inc. Esta herramienta está destinada únicamente a gestionar archivos multimedia propios del usuario y no elude protecciones DRM comerciales.

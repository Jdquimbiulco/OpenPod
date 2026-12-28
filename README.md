<div align="center">

# OpenPod Manager

**Native Linux desktop app to sync music and export photos & videos from iPod Touch & iOS devices — no iTunes, no Windows, no jailbreak.**

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Built with Rust](https://img.shields.io/badge/Rust-GTK4%20%2B%20libadwaita-orange.svg)](#tech-stack)
[![Platform: Linux](https://img.shields.io/badge/Platform-Linux-lightgrey.svg)](#installation)

**English** · [Español](README.es.md)

</div>

---

## Why OpenPod?

Managing an older iPod Touch or iOS device on Linux usually means fighting with Windows VMs, broken iTunes installs, or messy `DCIM/100APPLE` folders full of `.AAE` sidecar files. **OpenPod Manager** gives you one fast, native Linux app to handle both your **music library** and your **photos & videos** safely over USB.

> Tested on real hardware: **iPod Touch 5th Gen (A1421, iOS 9.3.5)** on Arch/Omarchy Linux (`x86_64`).

---

## Features

- **Automatic USB Detection & Pairing:** Detects connected iOS devices via `usbmuxd` and guides pairing right from the window.
- **Add Music to the Native iOS Music App (PC → iPod):** Transfers **MP3** and **M4A/AAC** files (with tags & embedded cover art) using Apple's official **AirTraffic (`com.apple.atc`) Delta Sync** protocol — never overwrites or deletes existing songs, and never hacks `MediaLibrary.sqlitedb`.
- **Browse & Export Music (iPod → PC):** Instant search, Artists / Albums / Songs views, duplicate filter, cover art preview, and **SHA-256 verified** export to your PC.
- **Photos & Videos Manager (`DCIM` → PC):**
  - Clean **Grid** and **List** views with cached thumbnails (including real video frames).
  - Filter by **All / Photos / Videos** and search by filename or date.
  - Automatically hides iOS clutter (`.AAE`, `.THM`, `.MISC`).
  - **SHA-256 verified** export with optional automatic folder organization (`Fotos/YYYY-MM` and `Videos/YYYY-MM`).
- **Live Global Progress:** Circular progress indicator in the header bar lets you monitor any transfer from any tab, with one-click jump to **Transfers** to view details or cancel.

---

## Compatibility

| Device | Status | Notes |
|---|---|---|
| **iPod Touch 5th Gen (iOS 9.3.5)** | **Verified** | Full music read/sync/export + photos & videos export tested on hardware. |
| **Other iPod Touch / iPhone / iPad (iOS 7+)** | **Protocol-compatible** | Uses standard `com.apple.atc` + `MediaLibrary.sqlitedb` + `DCIM`. Community testing welcome. |
| **iPod Classic / Nano / Shuffle** | **Not supported** | Uses legacy mass-storage `iTunesDB` (`libgpod`), not iOS protocols. |

**Requirements for PC → iOS music sync:** device must be paired ("Trust This Computer"), have an existing library identity (`iTunesPrefs` from a previous sync), and have **iCloud Music Library / Apple Music Sync** turned off.

---

## Tech Stack

- **Language:** Rust
- **UI:** GTK4 + libadwaita (`gtk4-rs`, `libadwaita-rs`, Cairo)
- **Apple Protocols:** [`idevice`](https://crates.io/crates/idevice) (`com.apple.atc` AirTraffic + AFC over `usbmuxd`), `libimobiledevice`, GVFS-AFC
- **Metadata & Media:** `lofty` (ID3/MP4 tags & cover art), `ffmpegthumbnailer` / `ffmpeg` (video thumbnails)
- **Local Cache & Integrity:** SQLite (`rusqlite`), SHA-256 transfer verification

---

## Installation

### 1. System Dependencies

**Arch Linux / Omarchy**
```bash
sudo pacman -S gtk4 libadwaita libimobiledevice usbmuxd gvfs-afc sqlite pkgconf base-devel ffmpegthumbnailer
```

**Ubuntu / Debian**
```bash
sudo apt install libgtk-4-dev libadwaita-1-dev libsqlite3-dev libimobiledevice-utils usbmuxd gvfs-backends pkg-config build-essential ffmpegthumbnailer
```

**Fedora**
```bash
sudo dnf install gtk4-devel libadwaita-devel sqlite-devel libimobiledevice-utils usbmuxd gvfs-afc pkgconf-pkg-config gcc ffmpegthumbnailer
```

*(Ensure `usbmuxd` is running when connecting your device.)*

### 2. Build & Install

Requires **Rust 1.85+**.

```bash
git clone https://github.com/Jdquimbiulco/OpenPod.git
cd OpenPod
cargo build --release

# Install locally (binary + desktop launcher entry)
install -Dm755 target/release/openpod-manager ~/.local/bin/openpod-manager
install -Dm644 data/io.github.openpod.Manager.desktop ~/.local/share/applications/io.github.openpod.Manager.desktop
```

Launch **OpenPod Manager** from your app launcher or run `openpod-manager` in a terminal.

---

## Credits

- Apple `com.apple.atc` sync protocol research inspired by [rustunes](https://github.com/fbiba/rustunes) (MIT).
- Pure-Rust USB/Lockdown/AFC transport powered by [`idevice`](https://crates.io/crates/idevice) and the [libimobiledevice](https://libimobiledevice.org/) ecosystem.

## License & Disclaimer

Licensed under **GPL-3.0-or-later** — see [LICENSE](LICENSE).

OpenPod Manager is an independent open-source interoperability project and is **not affiliated with, sponsored by, or endorsed by Apple Inc.** *Apple, iPod, iPod Touch, iPhone, iPad, iOS, iTunes*, and *Finder* are registered trademarks of Apple Inc. This tool is intended solely for managing your own local media files and does not bypass commercial DRM.

#!/usr/bin/env bash
set -euo pipefail

REPO="Jdquimbiulco/OpenPod"
ASSET="openpod-manager-linux-x86_64.tar.gz"
URL="https://github.com/${REPO}/releases/latest/download/${ASSET}"

if [ "$(uname -m)" != "x86_64" ]; then
  echo "Prebuilt binaries are currently provided for x86_64 Linux."
  echo "Please build from source with: cargo build --release"
  exit 1
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo "Downloading OpenPod Manager from ${URL}..."
curl -fL "$URL" -o "${TMP}/${ASSET}"
tar -xzf "${TMP}/${ASSET}" -C "$TMP"

install -Dm755 "${TMP}/openpod-manager" "${HOME}/.local/bin/openpod-manager"
install -Dm644 "${TMP}/io.github.openpod.Manager.desktop" "${HOME}/.local/share/applications/io.github.openpod.Manager.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "${HOME}/.local/share/applications" 2>/dev/null || true

echo ""
echo "OpenPod Manager installed to ~/.local/bin/openpod-manager"
echo "You can now launch it from your application menu or run: openpod-manager"
echo ""
if ! command -v idevice_id >/dev/null 2>&1; then
  echo "Note: 'libimobiledevice' / 'usbmuxd' not found in PATH."
  echo "Install runtime dependencies for your distro:"
  echo "  Arch/Omarchy: sudo pacman -S gtk4 libadwaita libimobiledevice usbmuxd gvfs-afc ffmpegthumbnailer"
  echo "  Ubuntu/Debian: sudo apt install libgtk-4-1 libadwaita-1-0 libimobiledevice-utils usbmuxd gvfs-backends ffmpegthumbnailer"
  echo "  Fedora: sudo dnf install gtk4 libadwaita libimobiledevice-utils usbmuxd gvfs-afc ffmpegthumbnailer"
fi

# Building ImageViewer installers

Packages land in `dist/` next to `Cargo.toml`.

## Windows: installer (.exe) and portable .zip

On Windows, in PowerShell:

```
powershell -ExecutionPolicy Bypass -File packaging\build-windows.ps1
```

You need Rust (https://rustup.rs) and Inno Setup 6 for the installer (`winget install JRSoftware.InnoSetup`).
The installer adds a Start menu entry, an optional desktop shortcut, and an "Open with" entry for picture types.

## Linux: .deb, AppImage and Flatpak

On Linux (Debian/Ubuntu shown):

```
sudo apt install build-essential pkg-config libx11-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev curl
bash packaging/build-linux.sh          # all three
bash packaging/build-linux.sh deb      # or just one: deb | appimage | flatpak
```

- **.deb** uses `cargo-deb` (installed automatically).
- **AppImage** downloads `appimagetool` automatically if it isn't installed.
- **Flatpak** needs `flatpak-builder` and the Freedesktop 24.08 runtime:
  `flatpak install flathub org.freedesktop.Platform//24.08 org.freedesktop.Sdk//24.08`.
  It packages the release binary built on your machine; build on a distro no newer than the runtime's
  glibc (Ubuntu 24.04 or similar) so it runs everywhere.

Linux packages must be built on Linux; the Windows installer on Windows.

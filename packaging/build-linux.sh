#!/usr/bin/env bash
# Build ImageViewer's Linux packages: .deb, AppImage and Flatpak.
# Run on Linux from anywhere:   bash packaging/build-linux.sh [deb|appimage|flatpak|all]
# Results go to dist/.
#
# Needs: a Rust toolchain (rustup), and for each package type:
#   .deb      cargo-deb            (installed automatically with `cargo install cargo-deb`)
#   AppImage  appimagetool         (downloaded automatically if missing; needs curl)
#   Flatpak   flatpak-builder plus the org.freedesktop.Platform/Sdk 24.08 runtimes
#             (sudo apt install flatpak-builder; flatpak install flathub org.freedesktop.Platform//24.08 org.freedesktop.Sdk//24.08)
# System libraries for building on Debian/Ubuntu:
#   sudo apt install build-essential pkg-config libx11-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev
set -euo pipefail

WHAT="${1:-all}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
cd "$ROOT"

VERSION="$(grep -m1 '^version' Cargo.toml | sed 's/.*"\(.*\)".*/\1/')"
ARCH="$(uname -m)"
DIST="$ROOT/dist"
mkdir -p "$DIST"

echo "==> Building ImageViewer $VERSION (release)"
cargo build --release
BIN="$ROOT/target/release/imageviewer"

echo "==> Writing the icon"
"$BIN" --export-icon "$HERE/linux/imageviewer.png"

build_deb() {
    echo "==> .deb"
    if ! cargo deb --version >/dev/null 2>&1; then
        cargo install cargo-deb
    fi
    cargo deb --no-build --output "$DIST/"
}

build_appimage() {
    echo "==> AppImage"
    local tool="$HERE/.tools/appimagetool-$ARCH.AppImage"
    if ! command -v appimagetool >/dev/null 2>&1 && [ ! -x "$tool" ]; then
        mkdir -p "$HERE/.tools"
        curl -fL -o "$tool" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$ARCH.AppImage"
        chmod +x "$tool"
    fi
    command -v appimagetool >/dev/null 2>&1 && tool="appimagetool"

    local appdir="$ROOT/target/ImageViewer.AppDir"
    rm -rf "$appdir"
    install -Dm755 "$BIN" "$appdir/usr/bin/imageviewer"
    install -Dm644 "$HERE/linux/imageviewer.desktop" "$appdir/usr/share/applications/imageviewer.desktop"
    install -Dm644 "$HERE/linux/imageviewer.png" "$appdir/usr/share/icons/hicolor/256x256/apps/imageviewer.png"
    cp "$HERE/linux/imageviewer.desktop" "$appdir/imageviewer.desktop"
    cp "$HERE/linux/imageviewer.png" "$appdir/imageviewer.png"
    ln -sf usr/bin/imageviewer "$appdir/AppRun"
    # APPIMAGE_EXTRACT_AND_RUN lets this work where FUSE isn't available (containers, CI).
    ARCH="$ARCH" APPIMAGE_EXTRACT_AND_RUN=1 "$tool" "$appdir" "$DIST/ImageViewer-$VERSION-$ARCH.AppImage"
}

build_flatpak() {
    echo "==> Flatpak"
    if ! command -v flatpak-builder >/dev/null 2>&1; then
        echo "flatpak-builder is not installed; skipping Flatpak (see the notes at the top of this script)." >&2
        return 1
    fi
    local manifest="$HERE/linux/flatpak/io.github.imageviewer.ImageViewer.yml"
    local build="$ROOT/target/flatpak-build"
    local repo="$ROOT/target/flatpak-repo"
    flatpak-builder --force-clean --repo="$repo" "$build" "$manifest"
    flatpak build-bundle "$repo" "$DIST/ImageViewer-$VERSION-$ARCH.flatpak" io.github.imageviewer.ImageViewer
}

case "$WHAT" in
    deb) build_deb ;;
    appimage) build_appimage ;;
    flatpak) build_flatpak ;;
    all)
        build_deb
        build_appimage
        build_flatpak || true
        ;;
    *) echo "Usage: $0 [deb|appimage|flatpak|all]" >&2; exit 2 ;;
esac

echo "==> Done. Packages are in $DIST"
ls -1 "$DIST"

# ImageViewer

A fast, modern picture viewer for Windows and Linux, written in Rust with egui.

## Features

- Opens JPEG, PNG, GIF (animated), WebP, TIFF, BMP, SVG, PSD, JPEG XL, HDR, EXR, QOI, TGA, DDS, ICO, PNM,
  camera RAW (DNG, CR2, NEF, ARW, …), and HEIC/AVIF when libheif, ImageMagick or ffmpeg is installed
- Single, filmstrip and grid views; back/forward buttons, arrow keys and mouse wheel to move between pictures
- Sort by date taken, date created, date modified or name, ascending or descending
- Non-destructive editing: crop (with presets and portrait/landscape switch), rotate, flip, zoom, and Markup
  (pen, highlighter, text, line, arrow, box, circle, eraser, colours) — saves copies as `name-iv.ext`
- Right-click "Edit in" any installed photo editor, and "Image details" with EXIF data
- Full-screen slideshow with transitions, speed control and slow zoom

## Build

Install Rust from <https://rustup.rs>, then:

```
cargo build --release
```

The program is `target/release/imageviewer` (`imageviewer.exe` on Windows).

On Debian/Ubuntu you may first need:
`sudo apt install build-essential pkg-config libx11-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev`

## Installers

See [packaging/README.md](packaging/README.md) for the Windows installer and the Linux .deb, AppImage and Flatpak.

<img width="128" height="128" alt="ImageViewer-128" src="https://github.com/user-attachments/assets/4aba862c-b73f-4fc3-b672-aea86fc7924e" />

# ImageViewer

A fast, modern picture viewer for Windows and Linux, written in Rust with egui.

Single Image View (Default)
<img width="1920" height="1032" alt="1  single" src="https://github.com/user-attachments/assets/2be78246-bc7a-46df-9944-df521eadf301" />

Filmstrip View
<img width="1920" height="1032" alt="2  filmstrip" src="https://github.com/user-attachments/assets/bff62d92-6e5d-4a50-9c78-9bb21bf5eaed" />

Grid View
<img width="1920" height="1032" alt="3  grid" src="https://github.com/user-attachments/assets/4f6a5a9e-1bee-42f4-97a2-112191d6f4ba" />

Crop Tool
<img width="1920" height="1032" alt="4  crop-tool" src="https://github.com/user-attachments/assets/b4e649f8-d3cd-4de3-a05d-c455b28c94e4" />

Markup Tool
<img width="1920" height="1032" alt="5  markup" src="https://github.com/user-attachments/assets/b36e2c9f-bf42-4aec-85c4-19d33326741f" />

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

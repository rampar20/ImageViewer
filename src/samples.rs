//! Simple generated pictures (gradients and shapes) used for the screenshot
//! check when no files are given, so the viewer has something to show.

use std::path::PathBuf;

use image::{ImageEncoder, Rgb, RgbImage};

struct Palette {
    sky_top: [f32; 3],
    sky_bottom: [f32; 3],
    sun: [f32; 3],
    far: [f32; 3],
    near: [f32; 3],
}

const PALETTES: &[Palette] = &[
    Palette { sky_top: [255., 138., 92.], sky_bottom: [255., 214., 153.], sun: [255., 245., 220.], far: [168., 92., 120.], near: [70., 40., 80.] },
    Palette { sky_top: [40., 80., 160.], sky_bottom: [140., 190., 235.], sun: [255., 250., 230.], far: [70., 110., 150.], near: [30., 60., 70.] },
    Palette { sky_top: [20., 24., 60.], sky_bottom: [90., 60., 140.], sun: [240., 240., 255.], far: [50., 40., 90.], near: [18., 16., 40.] },
    Palette { sky_top: [120., 200., 210.], sky_bottom: [230., 245., 220.], sun: [255., 255., 240.], far: [90., 160., 120.], near: [40., 100., 70.] },
    Palette { sky_top: [200., 80., 60.], sky_bottom: [250., 180., 90.], sun: [255., 230., 160.], far: [130., 70., 50.], near: [60., 30., 25.] },
    Palette { sky_top: [170., 190., 210.], sky_bottom: [235., 235., 240.], sun: [255., 255., 255.], far: [130., 140., 160.], near: [80., 90., 110.] },
    Palette { sky_top: [60., 30., 90.], sky_bottom: [240., 120., 140.], sun: [255., 220., 200.], far: [110., 50., 100.], near: [40., 20., 50.] },
    Palette { sky_top: [10., 90., 120.], sky_bottom: [120., 210., 200.], sun: [250., 255., 230.], far: [20., 120., 120.], near: [5., 60., 70.] },
];

fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn ridge(x: f32, seed: f32, base: f32, amp: f32) -> f32 {
    base + amp
        * (0.55 * (x * 3.1 + seed).sin()
            + 0.3 * (x * 7.3 + seed * 2.1).sin()
            + 0.15 * (x * 17.0 + seed * 3.7).sin())
}

fn make(i: usize, w: u32, h: u32) -> RgbImage {
    let p = &PALETTES[i % PALETTES.len()];
    let seed = i as f32 * 1.7 + 0.4;
    let sun = (0.25 + 0.5 * ((i * 37 % 10) as f32 / 10.0), 0.32 + 0.1 * ((i % 3) as f32));
    RgbImage::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        let mut c = lerp(p.sky_top, p.sky_bottom, v.powf(0.8));
        let aspect = w as f32 / h as f32;
        let d = (((u - sun.0) * aspect).powi(2) + (v - sun.1).powi(2)).sqrt();
        let r = 0.09;
        if d < r {
            c = p.sun;
        } else {
            let glow = (1.0 - (d - r) / 0.35).clamp(0.0, 1.0).powi(2) * 0.45;
            c = lerp(c, p.sun, glow);
        }
        if v > ridge(u, seed, 0.6, 0.07) {
            let t = ((v - 0.55) * 2.0).clamp(0.0, 1.0);
            c = lerp(p.far, p.near, t * 0.4);
        }
        if v > ridge(u, seed * 1.9 + 3.0, 0.76, 0.05) {
            let t = ((v - 0.7) * 3.0).clamp(0.0, 1.0);
            c = lerp(p.near, [p.near[0] * 0.6, p.near[1] * 0.6, p.near[2] * 0.6], t);
        }
        Rgb([c[0] as u8, c[1] as u8, c[2] as u8])
    })
}

/// Write a handful of sample pictures to a temporary folder and return it.
pub fn write_samples() -> Option<PathBuf> {
    let dir = std::env::temp_dir().join("imageviewer-samples");
    std::fs::create_dir_all(&dir).ok()?;
    let names = ["Dune Evening", "Lake Morning", "Night Ridge", "Green Valley", "Canyon", "Snow Field", "Dusk", "Lagoon"];
    for (i, name) in names.iter().enumerate() {
        let path = dir.join(format!("{:02} {}.png", i + 1, name));
        if !path.exists() {
            let (w, h) = if i % 4 == 2 { (900, 1200) } else { (1600, 1000) };
            make(i, w, h).save(&path).ok()?;
        }
    }
    Some(dir)
}

/// The window icon, drawn from ImageViewer.svg at this pixel size.
pub fn icon() -> egui::IconData {
    icon_sized(256)
}

/// The icon at any size. Each size is rendered from the vectors.
pub fn icon_sized(s: u32) -> egui::IconData {
    crate::logo::icon_data(s)
}

/// Write the icon as a PNG (256 px) or a multi-size Windows .ico.
pub fn export_icon(path: &std::path::Path) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let is_ico = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ico"));
    if !is_ico {
        let i = icon_sized(256);
        return image::save_buffer(path, &i.rgba, i.width, i.height, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string());
    }
    let mut frames = Vec::new();
    for s in [16u32, 24, 32, 48, 64, 128, 256] {
        let i = icon_sized(s);
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&i.rgba, s, s, image::ExtendedColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        frames.push(image::codecs::ico::IcoFrame::with_encoded(png, s, s, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())?);
    }
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    image::codecs::ico::IcoEncoder::new(file).encode_images(&frames).map_err(|e| e.to_string())
}

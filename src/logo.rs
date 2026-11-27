//! The ImageViewer mark, drawn from the vector file at the exact pixel size
//! each surface needs so it stays sharp on screen and in the window icon.

use std::sync::OnceLock;

use egui::emath::GuiRounding;
use egui::{Color32, ColorImage, Context, Painter, Pos2, Rect, TextureHandle, TextureOptions, pos2, vec2};

const SVG: &str = include_str!("../assets/ImageViewer.svg");
const FULL_UV: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

/// Window and taskbar icon. Rendered large from the vector so the OS can scale it down crisply.
pub fn icon_data(px: u32) -> egui::IconData {
    let (w, h, rgba) = render_rgba(px).unwrap_or((1, 1, vec![0, 0, 0, 0]));
    egui::IconData { rgba, width: w, height: h }
}

/// Paint the mark inside `rect`, fitted as a square. `alpha` is 0–1.
pub fn paint(ctx: &Context, painter: &Painter, rect: Rect, alpha: f32) {
    if alpha <= 0.01 || rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let ppp = ctx.pixels_per_point().max(1.0);
    let side = rect.width().min(rect.height());
    // Snap to the pixel grid, then draw a texture of that exact size so the GPU does not blur it.
    let fitted = Rect::from_center_size(rect.center(), vec2(side, side)).round_to_pixels(ppp);
    let px = (fitted.width() * ppp).round().max(1.0) as u32;
    let px = px.clamp(16, 1024);
    let tex = texture(ctx, px);
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    painter.image(tex.id(), fitted, FULL_UV, Color32::from_white_alpha(a));
}

fn texture(ctx: &Context, px: u32) -> TextureHandle {
    let id = egui::Id::unique(("imageviewer-logo", px));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return tex;
    }
    let (w, h, rgba) = render_rgba(px).unwrap_or((1, 1, vec![0, 0, 0, 0]));
    let image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
    let tex = ctx.load_texture(format!("imageviewer-logo-{px}"), image, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

/// Rasterise the mark at `px` pixels on the long side. Each size is drawn from the
/// vectors, not scaled from another bitmap.
pub fn render_rgba(px: u32) -> Option<(u32, u32, Vec<u8>)> {
    use resvg::tiny_skia;
    let tree = tree()?;
    let px = px.max(1);
    let size = tree.size();
    let w = size.width().max(1.0);
    let h = size.height().max(1.0);
    let scale = px as f32 / w.max(h);
    let pw = (w * scale).round().max(1.0) as u32;
    let ph = (h * scale).round().max(1.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(pw, ph)?;
    resvg::render(tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let mut rgba = pixmap.take();
    demultiply(&mut rgba);
    Some((pw, ph, rgba))
}

fn tree() -> Option<&'static resvg::usvg::Tree> {
    static TREE: OnceLock<Option<resvg::usvg::Tree>> = OnceLock::new();
    TREE.get_or_init(|| {
        let svg = cleaned_svg();
        resvg::usvg::Tree::from_data(svg.as_bytes(), &resvg::usvg::Options::default()).ok()
    })
    .as_ref()
}

/// Drop the editor metadata and the hidden reference bitmap so only the vectors are drawn.
fn cleaned_svg() -> &'static str {
    static CLEAN: OnceLock<String> = OnceLock::new();
    CLEAN.get_or_init(|| {
        let mut svg = SVG.to_string();
        cut_between(&mut svg, "<metadata", "</metadata>");
        cut_between(&mut svg, "<image", "/>");
        svg
    })
}

fn cut_between(svg: &mut String, start: &str, end: &str) {
    if let Some(a) = svg.find(start) {
        if let Some(rel) = svg[a..].find(end) {
            let b = a + rel + end.len();
            svg.replace_range(a..b, "");
        }
    }
}

fn demultiply(data: &mut [u8]) {
    for px in data.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::render_rgba;

    #[test]
    fn logo_renders_sharp_and_colorful() {
        let (w, h, rgba) = render_rgba(128).expect("svg");
        assert_eq!((w, h), (128, 128));
        assert_eq!(rgba.len(), 128 * 128 * 4);
        let opaque = rgba.chunks(4).filter(|p| p[3] > 200).count();
        assert!(opaque > 1000, "the mark should cover the middle of the tile, got {opaque}");
        let mut colors = std::collections::HashSet::new();
        for p in rgba.chunks(4) {
            if p[3] > 200 {
                colors.insert((p[0], p[1], p[2]));
            }
        }
        assert!(colors.len() > 8, "vector colours should survive the render");
    }
}

//! Markup objects drawn on top of a picture (pen, highlighter, text, shapes),
//! their geometry and hit-testing, and "flattening" them into the pixels on save.

use std::sync::OnceLock;

use egui::{Color32, Pos2, Vec2, pos2, vec2};
use image::{DynamicImage, RgbaImage};
use resvg::tiny_skia;

/// Highlighter ink is see-through.
pub const HIGHLIGHT_ALPHA: u8 = 110;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Pen,
    Highlighter,
    Text,
    Line,
    Arrow,
    Box,
    Ellipse,
    Eraser,
}

impl Tool {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select and move",
            Tool::Pen => "Pen",
            Tool::Highlighter => "Highlighter",
            Tool::Text => "Text",
            Tool::Line => "Line",
            Tool::Arrow => "Arrow",
            Tool::Box => "Box",
            Tool::Ellipse => "Circle",
            Tool::Eraser => "Eraser",
        }
    }
}

/// A box that can be moved, resized and rotated (in image pixels).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BoxT {
    pub center: Pos2,
    pub size: Vec2,
    /// Radians, clockwise.
    pub rot: f32,
}

impl BoxT {
    pub fn local_to_world(&self, p: Vec2) -> Pos2 {
        self.center + rotate(p, self.rot)
    }
    pub fn world_to_local(&self, p: Pos2) -> Vec2 {
        rotate(p - self.center, -self.rot)
    }
    /// Corners: top-left, top-right, bottom-right, bottom-left.
    pub fn corners(&self) -> [Pos2; 4] {
        let h = self.size / 2.0;
        [vec2(-h.x, -h.y), vec2(h.x, -h.y), vec2(h.x, h.y), vec2(-h.x, h.y)].map(|v| self.local_to_world(v))
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Shape {
    Pen(Vec<Pos2>),
    Highlighter(Vec<Pos2>),
    Line(Pos2, Pos2),
    Arrow(Pos2, Pos2),
    Box(BoxT),
    Ellipse(BoxT),
    Text { bx: BoxT, text: String, font: String, size: f32 },
}

#[derive(Clone, PartialEq, Debug)]
pub struct Mark {
    pub shape: Shape,
    pub color: Color32,
    /// Stroke width in image pixels.
    pub width: f32,
}

/// The grab points shown around a selected mark.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Handle {
    /// Line/arrow end points.
    End(usize),
    /// Box corners 0..4 (tl, tr, br, bl).
    Corner(usize),
    Rotate,
}

pub fn rotate(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}

fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 < 1e-6 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

impl Mark {
    pub fn has_handles(&self) -> bool {
        !matches!(self.shape, Shape::Pen(_) | Shape::Highlighter(_))
    }

    pub fn box_mut(&mut self) -> Option<&mut BoxT> {
        match &mut self.shape {
            Shape::Box(b) | Shape::Ellipse(b) => Some(b),
            Shape::Text { bx, .. } => Some(bx),
            _ => None,
        }
    }

    pub fn boxt(&self) -> Option<BoxT> {
        match &self.shape {
            Shape::Box(b) | Shape::Ellipse(b) => Some(*b),
            Shape::Text { bx, .. } => Some(*bx),
            _ => None,
        }
    }

    /// Is image point `p` on this mark? `tol` is extra slack in image pixels.
    pub fn hit(&self, p: Pos2, tol: f32) -> bool {
        let r = self.width / 2.0 + tol;
        match &self.shape {
            Shape::Pen(pts) | Shape::Highlighter(pts) => {
                if pts.len() == 1 {
                    return p.distance(pts[0]) <= r;
                }
                pts.windows(2).any(|w| seg_dist(p, w[0], w[1]) <= r)
            }
            Shape::Line(a, b) | Shape::Arrow(a, b) => seg_dist(p, *a, *b) <= r + tol,
            Shape::Box(b) | Shape::Text { bx: b, .. } => {
                let l = b.world_to_local(p);
                l.x.abs() <= b.size.x / 2.0 + r && l.y.abs() <= b.size.y / 2.0 + r
            }
            Shape::Ellipse(b) => {
                let l = b.world_to_local(p);
                let (rx, ry) = (b.size.x / 2.0 + r, b.size.y / 2.0 + r);
                (l.x / rx).powi(2) + (l.y / ry).powi(2) <= 1.0
            }
        }
    }

    pub fn translate(&mut self, d: Vec2) {
        match &mut self.shape {
            Shape::Pen(pts) | Shape::Highlighter(pts) => pts.iter_mut().for_each(|p| *p += d),
            Shape::Line(a, b) | Shape::Arrow(a, b) => {
                *a += d;
                *b += d;
            }
            Shape::Box(b) | Shape::Ellipse(b) => b.center += d,
            Shape::Text { bx, .. } => bx.center += d,
        }
    }

    /// Handle positions in image coordinates. `rot_offset` is how far above the box the
    /// rotate handle sits (image pixels).
    pub fn handles(&self, rot_offset: f32) -> Vec<(Handle, Pos2)> {
        match &self.shape {
            Shape::Line(a, b) | Shape::Arrow(a, b) => vec![(Handle::End(0), *a), (Handle::End(1), *b)],
            Shape::Box(bx) | Shape::Ellipse(bx) | Shape::Text { bx, .. } => {
                let mut v: Vec<(Handle, Pos2)> = bx.corners().iter().enumerate().map(|(i, c)| (Handle::Corner(i), *c)).collect();
                v.push((Handle::Rotate, bx.local_to_world(vec2(0.0, -bx.size.y / 2.0 - rot_offset))));
                v
            }
            _ => Vec::new(),
        }
    }
}

/// Turn an egui colour into "#rrggbb".
pub fn hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    let s = if s.len() == 3 { s.chars().flat_map(|c| [c, c]).collect::<String>() } else { s.to_string() };
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(&s, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

// ---------------------------------------------------------------------------
// Fonts and text
// ---------------------------------------------------------------------------

/// Generic families always offered, whatever is installed.
pub const GENERIC_FONTS: &[&str] = &["Sans Serif", "Serif", "Monospace", "Handwriting"];

const PREFERRED_FONTS: &[&str] = &[
    "Segoe UI", "Arial", "Calibri", "Verdana", "Tahoma", "Trebuchet MS", "Times New Roman", "Georgia",
    "Garamond", "Cambria", "Courier New", "Consolas", "Comic Sans MS", "Impact", "Segoe Print",
    "Segoe Script", "Ink Free", "DejaVu Sans", "DejaVu Serif", "DejaVu Sans Mono", "Liberation Sans",
    "Liberation Serif", "Liberation Mono", "Noto Sans", "Noto Serif", "Noto Sans Mono", "Ubuntu",
    "Ubuntu Mono", "Cantarell", "Roboto", "Open Sans", "Lato", "Inter", "Source Sans Pro", "Fira Sans",
];

/// The font list for the text tool: well-known installed families, then generic ones.
pub fn font_choices() -> &'static Vec<String> {
    static LIST: OnceLock<Vec<String>> = OnceLock::new();
    LIST.get_or_init(|| {
        let db = crate::loader::fontdb();
        let mut installed = std::collections::HashSet::new();
        for face in db.faces() {
            for (name, _) in &face.families {
                installed.insert(name.to_lowercase());
            }
        }
        let mut v: Vec<String> =
            PREFERRED_FONTS.iter().filter(|f| installed.contains(&f.to_lowercase())).map(|s| s.to_string()).collect();
        v.extend(GENERIC_FONTS.iter().map(|s| s.to_string()));
        v
    })
}

pub fn default_font() -> String {
    let list = font_choices();
    for f in ["Segoe UI", "Arial", "DejaVu Sans", "Liberation Sans", "Noto Sans", "Ubuntu"] {
        if list.iter().any(|x| x == f) {
            return f.to_string();
        }
    }
    "Sans Serif".to_string()
}

fn css_family(name: &str) -> String {
    match name {
        "Sans Serif" => "sans-serif".into(),
        "Serif" => "serif".into(),
        "Monospace" => "monospace".into(),
        "Handwriting" => "'Segoe Print', 'Comic Sans MS', cursive".into(),
        other => format!("'{}', sans-serif", other.replace('\'', "")),
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Render text at `size` image pixels. Returns the picture (straight alpha) and its size.
/// Rendering through the same engine for the screen and for saving keeps them identical.
pub fn render_text(text: &str, font: &str, size: f32, color: Color32) -> Option<RgbaImage> {
    use resvg::usvg;
    let size = size.clamp(4.0, 2000.0);
    let lines: Vec<&str> = if text.is_empty() { vec![" "] } else { text.split('\n').collect() };
    let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f32;
    let line_h = size * 1.25;
    let canvas_w = (longest * size * 1.2 + size * 2.0).min(30000.0);
    let canvas_h = line_h * lines.len() as f32 + size;
    let mut tspans = String::new();
    for (i, l) in lines.iter().enumerate() {
        let content = if l.is_empty() { " ".to_string() } else { xml_escape(l) };
        tspans.push_str(&format!(r#"<tspan x="{}" y="{}">{}</tspan>"#, size * 0.5, size + i as f32 * line_h, content));
    }
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{canvas_w}" height="{canvas_h}"><text font-family="{}" font-size="{size}" fill="{}" xml:space="preserve">{tspans}</text></svg>"#,
        xml_escape(&css_family(font)),
        hex(color)
    );
    let mut opt = usvg::Options::default();
    opt.fontdb = crate::loader::fontdb();
    let tree = usvg::Tree::from_data(svg.as_bytes(), &opt).ok()?;
    // Fixed vertical box (from line metrics) so the handles don't jump while typing.
    let bbox = tree.root().abs_bounding_box();
    let (x0, x1) = match bbox {
        Some(b) if !text.trim().is_empty() => (b.left() - size * 0.12, b.right() + size * 0.12),
        _ => (size * 0.5, size * 1.1),
    };
    let top = size * 0.05;
    let h = line_h * (lines.len() as f32 - 1.0) + size * 1.3;
    let (w, hh) = ((x1 - x0).ceil().max(2.0) as u32, h.ceil().max(2.0) as u32);
    let mut pixmap = tiny_skia::Pixmap::new(w, hh)?;
    resvg::render(&tree, tiny_skia::Transform::from_translate(-x0, -top), &mut pixmap.as_mut());
    let mut data = pixmap.take();
    demultiply(&mut data);
    RgbaImage::from_raw(w, hh, data)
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

fn premultiply(data: &mut [u8]) {
    for px in data.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Flattening into pixels
// ---------------------------------------------------------------------------

fn paint_for(c: Color32, alpha: u8) -> tiny_skia::Paint<'static> {
    let mut p = tiny_skia::Paint::default();
    p.set_color_rgba8(c.r(), c.g(), c.b(), alpha);
    p.anti_alias = true;
    p
}

fn stroke(width: f32, round: bool) -> tiny_skia::Stroke {
    tiny_skia::Stroke {
        width: width.max(0.5),
        line_cap: if round { tiny_skia::LineCap::Round } else { tiny_skia::LineCap::Butt },
        line_join: tiny_skia::LineJoin::Round,
        ..Default::default()
    }
}

fn polyline(pts: &[Pos2]) -> Option<tiny_skia::Path> {
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(pts.first()?.x, pts[0].y);
    if pts.len() == 1 {
        pb.line_to(pts[0].x + 0.01, pts[0].y);
    }
    for p in &pts[1..] {
        pb.line_to(p.x, p.y);
    }
    pb.finish()
}

fn closed(pts: &[Pos2]) -> Option<tiny_skia::Path> {
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(pts.first()?.x, pts[0].y);
    for p in &pts[1..] {
        pb.line_to(p.x, p.y);
    }
    pb.close();
    pb.finish()
}

/// Points of an ellipse outline.
pub fn ellipse_points(b: &BoxT, n: usize) -> Vec<Pos2> {
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            b.local_to_world(vec2(a.cos() * b.size.x / 2.0, a.sin() * b.size.y / 2.0))
        })
        .collect()
}

/// The three points of an arrow head at `b`, pointing away from `a`.
pub fn arrow_head(a: Pos2, b: Pos2, width: f32) -> [Pos2; 3] {
    let dir = (b - a).normalized();
    let dir = if dir.x.is_finite() { dir } else { vec2(1.0, 0.0) };
    let len = width * 3.5 + 8.0;
    let n = vec2(-dir.y, dir.x);
    let base = b - dir * len;
    [b + dir * width * 0.5, base + n * len * 0.55, base - n * len * 0.55]
}

/// Where the arrow's shaft should stop so it doesn't poke through the head.
pub fn arrow_shaft_end(a: Pos2, b: Pos2, width: f32) -> Pos2 {
    let dir = (b - a).normalized();
    if !dir.x.is_finite() {
        return b;
    }
    let len = width * 3.5 + 8.0;
    b - dir * (len * 0.8).min((b - a).length())
}

/// Burn the marks into a copy of the picture.
pub fn flatten(img: &DynamicImage, marks: &[Mark]) -> DynamicImage {
    if marks.is_empty() {
        return img.clone();
    }
    let had_alpha = img.color().has_alpha();
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut data = rgba.into_raw();
    premultiply(&mut data);
    let Some(mut pm) = tiny_skia::Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(w, h).unwrap()) else {
        return img.clone();
    };
    let id = tiny_skia::Transform::identity();
    for m in marks {
        match &m.shape {
            Shape::Pen(pts) => {
                if let Some(p) = polyline(pts) {
                    pm.stroke_path(&p, &paint_for(m.color, 255), &stroke(m.width, true), id, None);
                }
            }
            Shape::Highlighter(pts) => {
                if let Some(p) = polyline(pts) {
                    pm.stroke_path(&p, &paint_for(m.color, HIGHLIGHT_ALPHA), &stroke(m.width, false), id, None);
                }
            }
            Shape::Line(a, b) => {
                if let Some(p) = polyline(&[*a, *b]) {
                    pm.stroke_path(&p, &paint_for(m.color, 255), &stroke(m.width, true), id, None);
                }
            }
            Shape::Arrow(a, b) => {
                let end = arrow_shaft_end(*a, *b, m.width);
                if let Some(p) = polyline(&[*a, end]) {
                    pm.stroke_path(&p, &paint_for(m.color, 255), &stroke(m.width, true), id, None);
                }
                if let Some(p) = closed(&arrow_head(*a, *b, m.width)) {
                    pm.fill_path(&p, &paint_for(m.color, 255), tiny_skia::FillRule::Winding, id, None);
                }
            }
            Shape::Box(b) => {
                if let Some(p) = closed(&b.corners()) {
                    let mut s = stroke(m.width, false);
                    s.line_join = tiny_skia::LineJoin::Miter;
                    pm.stroke_path(&p, &paint_for(m.color, 255), &s, id, None);
                }
            }
            Shape::Ellipse(b) => {
                if let Some(p) = closed(&ellipse_points(b, 128)) {
                    pm.stroke_path(&p, &paint_for(m.color, 255), &stroke(m.width, false), id, None);
                }
            }
            Shape::Text { bx, text, font, size } => {
                if let Some(t) = render_text(text, font, *size, m.color) {
                    let (tw, th) = t.dimensions();
                    let mut td = t.into_raw();
                    premultiply(&mut td);
                    if let Some(tp) = tiny_skia::Pixmap::from_vec(td, tiny_skia::IntSize::from_wh(tw, th).unwrap()) {
                        // Scale the rendered text to the box (they match unless rounding differs).
                        let sx = bx.size.x / tw as f32;
                        let sy = bx.size.y / th as f32;
                        let tf = tiny_skia::Transform::from_translate(bx.center.x, bx.center.y)
                            .pre_rotate(bx.rot.to_degrees())
                            .pre_scale(sx, sy)
                            .pre_translate(-(tw as f32) / 2.0, -(th as f32) / 2.0);
                        let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
                        pm.draw_pixmap(0, 0, tp.as_ref(), &paint, tf, None);
                    }
                }
            }
        }
    }
    let mut out = pm.take();
    demultiply(&mut out);
    let rgba = RgbaImage::from_raw(w, h, out).expect("same size");
    if had_alpha {
        DynamicImage::ImageRgba8(rgba)
    } else {
        DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(rgba).to_rgb8())
    }
}

/// Size of a text mark's box for the given settings.
pub fn measure_text(text: &str, font: &str, size: f32) -> Vec2 {
    render_text(text, font, size, Color32::WHITE)
        .map(|i| vec2(i.width() as f32, i.height() as f32))
        .unwrap_or(vec2(size, size * 1.3))
}

#[allow(dead_code)]
pub fn origin() -> Pos2 {
    pos2(0.0, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatten_draws_marks_and_text() {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(200, 120, image::Rgb([10, 10, 10])));
        let size = 30.0;
        let font = default_font();
        let tsize = measure_text("Hi", &font, size);
        assert!(tsize.x > 10.0 && tsize.y > 10.0);
        let marks = vec![
            Mark { shape: Shape::Line(pos2(10.0, 10.0), pos2(190.0, 10.0)), color: Color32::from_rgb(255, 0, 0), width: 6.0 },
            Mark { shape: Shape::Text { bx: BoxT { center: pos2(100.0, 70.0), size: tsize, rot: 0.3 }, text: "Hi".into(), font, size }, color: Color32::WHITE, width: 1.0 },
        ];
        let out = flatten(&img, &marks).to_rgb8();
        assert_eq!(out.get_pixel(100, 10).0, [255, 0, 0]);
        let bright = out.pixels().filter(|p| p.0[1] > 200).count();
        assert!(bright > 20, "text should be drawn, got {bright} bright pixels");
        assert!(!marks[1].hit(pos2(5.0, 115.0), 1.0));
        assert!(marks[0].hit(pos2(100.0, 12.0), 1.0));
        assert_eq!(parse_hex("#22c55e"), Some(Color32::from_rgb(0x22, 0xC5, 0x5E)));
    }
}

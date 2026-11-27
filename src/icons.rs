//! Small vector icons painted with lines, so they look crisp at any size
//! and don't depend on which symbols a font happens to contain.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum Icon {
    Open,
    Folder,
    RotateLeft,
    RotateRight,
    FlipH,
    Crop,
    ZoomIn,
    ZoomOut,
    Fit,
    Save,
    Undo,
    More,
    Single,
    Filmstrip,
    Grid,
    Fullscreen,
    ChevronLeft,
    ChevronRight,
    Edit,
    Check,
    Close,
    Image,
    Markup,
    Select,
    Pen,
    Highlighter,
    Text,
    Line,
    Arrow,
    BoxShape,
    Circle,
    Eraser,
    Trash,
    Palette,
    Reset,
    Play,
    Pause,
    Info,
    SortAsc,
    SortDesc,
    CropLandscape,
    CropPortrait,
}

fn arc(c: Pos2, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let n = 24;
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            pos2(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect()
}

/// Paint `icon` centred in `rect`.
pub fn paint(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let u = s / 20.0; // design grid: 20 units
    let pt = |x: f32, y: f32| pos2(c.x + (x - 10.0) * u, c.y + (y - 10.0) * u);
    let st = Stroke::new((1.6 * u).max(1.2), color);
    let line = |pts: Vec<Pos2>| p.add(Shape::line(pts, st));
    let closed = |pts: Vec<Pos2>| p.add(Shape::closed_line(pts, st));
    let rr = |r: Rect, rad: f32| {
        p.rect_stroke(r, rad * u, st, egui::StrokeKind::Middle);
    };
    let rf = |r: Rect, rad: f32| {
        p.rect_filled(r, rad * u, color);
    };
    let box_ = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pt(x0, y0), pt(x1, y1));

    match icon {
        Icon::Open | Icon::Folder => {
            closed(vec![pt(2.5, 5.0), pt(7.5, 5.0), pt(9.5, 7.0), pt(17.5, 7.0), pt(17.5, 15.5), pt(2.5, 15.5)]);
            if icon == Icon::Open {
                line(vec![pt(2.5, 9.5), pt(17.5, 9.5)]);
            }
        }
        Icon::RotateLeft | Icon::RotateRight => {
            let left = icon == Icon::RotateLeft;
            let center = pt(10.0, 11.0);
            let r = 6.0 * u;
            let (a0, a1) = if left {
                (-std::f32::consts::FRAC_PI_2 * 1.0, std::f32::consts::PI * 1.05)
            } else {
                (-std::f32::consts::FRAC_PI_2, -std::f32::consts::PI * 2.05)
            };
            let pts = arc(center, r, a0, a1);
            let start = pts[0];
            line(pts);
            // arrow head at the start of the arc (top)
            let dir = if left { 1.0 } else { -1.0 };
            line(vec![start + vec2(-2.6 * u * dir, -2.4 * u), start, start + vec2(-2.6 * u * dir, 2.4 * u)]);
        }
        Icon::FlipH => {
            closed(vec![pt(8.0, 4.0), pt(8.0, 16.0), pt(2.5, 16.0)]);
            closed(vec![pt(12.0, 4.0), pt(12.0, 16.0), pt(17.5, 16.0)]);
        }
        Icon::Crop => {
            line(vec![pt(5.5, 2.0), pt(5.5, 14.5), pt(18.0, 14.5)]);
            line(vec![pt(2.0, 5.5), pt(14.5, 5.5), pt(14.5, 18.0)]);
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            p.circle_stroke(pt(8.5, 8.5), 5.5 * u, st);
            line(vec![pt(12.5, 12.5), pt(17.5, 17.5)]);
            line(vec![pt(6.0, 8.5), pt(11.0, 8.5)]);
            if icon == Icon::ZoomIn {
                line(vec![pt(8.5, 6.0), pt(8.5, 11.0)]);
            }
        }
        Icon::Fit => {
            for (x, y, dx, dy) in [(3.0, 3.0, 1.0, 1.0), (17.0, 3.0, -1.0, 1.0), (3.0, 17.0, 1.0, -1.0), (17.0, 17.0, -1.0, -1.0)] {
                line(vec![pt(x, y + 4.5 * dy), pt(x, y), pt(x + 4.5 * dx, y)]);
            }
            rr(box_(7.0, 7.0, 13.0, 13.0), 1.0);
        }
        Icon::Fullscreen => {
            for (x, y, dx, dy) in [(3.0, 3.0, 1.0, 1.0), (17.0, 3.0, -1.0, 1.0), (3.0, 17.0, 1.0, -1.0), (17.0, 17.0, -1.0, -1.0)] {
                line(vec![pt(x, y + 5.0 * dy), pt(x, y), pt(x + 5.0 * dx, y)]);
            }
        }
        Icon::Save => {
            line(vec![pt(10.0, 2.5), pt(10.0, 12.0)]);
            line(vec![pt(6.0, 8.5), pt(10.0, 12.5), pt(14.0, 8.5)]);
            line(vec![pt(3.0, 12.5), pt(3.0, 17.0), pt(17.0, 17.0), pt(17.0, 12.5)]);
        }
        Icon::Undo => {
            let pts = arc(pt(11.0, 11.5), 5.5 * u, -std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2);
            let mut all = vec![pt(4.0, 6.0)];
            all.extend(pts);
            all.push(pt(7.0, 17.0));
            line(all);
            line(vec![pt(7.0, 3.0), pt(4.0, 6.0), pt(7.0, 9.0)]);
        }
        Icon::More => {
            for x in [4.5, 10.0, 15.5] {
                p.circle_filled(pt(x, 10.0), 1.5 * u, color);
            }
        }
        Icon::Single => {
            rr(box_(2.5, 3.5, 17.5, 16.5), 2.0);
            line(vec![pt(4.5, 14.0), pt(8.5, 9.5), pt(11.0, 12.0), pt(13.0, 10.5), pt(15.5, 14.0)]);
        }
        Icon::Filmstrip => {
            rr(box_(2.5, 2.5, 17.5, 12.0), 1.5);
            rf(box_(2.5, 14.0, 6.5, 17.5), 1.0);
            rf(box_(8.0, 14.0, 12.0, 17.5), 1.0);
            rf(box_(13.5, 14.0, 17.5, 17.5), 1.0);
        }
        Icon::Grid => {
            for (x, y) in [(2.5, 2.5), (11.0, 2.5), (2.5, 11.0), (11.0, 11.0)] {
                rr(box_(x, y, x + 6.5, y + 6.5), 1.5);
            }
        }
        Icon::ChevronLeft => {
            line(vec![pt(13.0, 3.5), pt(6.5, 10.0), pt(13.0, 16.5)]);
        }
        Icon::ChevronRight => {
            line(vec![pt(7.0, 3.5), pt(13.5, 10.0), pt(7.0, 16.5)]);
        }
        Icon::Edit => {
            closed(vec![pt(3.0, 17.0), pt(3.5, 13.5), pt(13.5, 3.5), pt(16.5, 6.5), pt(6.5, 16.5)]);
            line(vec![pt(11.5, 5.5), pt(14.5, 8.5)]);
        }
        Icon::Check => {
            line(vec![pt(3.5, 10.5), pt(8.0, 15.0), pt(16.5, 5.0)]);
        }
        Icon::Close => {
            line(vec![pt(4.5, 4.5), pt(15.5, 15.5)]);
            line(vec![pt(15.5, 4.5), pt(4.5, 15.5)]);
        }
        Icon::Image => {
            rr(box_(2.0, 3.0, 18.0, 17.0), 2.5);
            p.circle_stroke(pt(13.5, 7.5), 1.6 * u, st);
            line(vec![pt(2.5, 15.0), pt(7.5, 9.5), pt(11.0, 13.0), pt(13.0, 11.5), pt(17.5, 15.5)]);
        }
        Icon::Markup => {
            line(vec![pt(10.0, 3.0), pt(3.0, 3.0), pt(3.0, 17.0), pt(17.0, 17.0), pt(17.0, 10.0)]);
            closed(vec![pt(8.0, 12.0), pt(8.5, 9.5), pt(15.0, 3.0), pt(17.0, 5.0), pt(10.5, 11.5)]);
        }
        Icon::Select => {
            closed(vec![pt(5.0, 2.5), pt(5.0, 16.0), pt(8.5, 12.5), pt(11.0, 17.5), pt(13.0, 16.5), pt(10.5, 11.5), pt(15.0, 11.5)]);
        }
        Icon::Pen => {
            closed(vec![pt(3.0, 17.0), pt(4.0, 13.0), pt(14.0, 3.0), pt(17.0, 6.0), pt(7.0, 16.0)]);
            line(vec![pt(4.0, 13.0), pt(7.0, 16.0)]);
        }
        Icon::Highlighter => {
            closed(vec![pt(6.0, 12.0), pt(13.0, 3.0), pt(17.0, 7.0), pt(8.0, 14.0)]);
            closed(vec![pt(6.0, 12.0), pt(8.0, 14.0), pt(6.0, 16.0), pt(4.0, 14.0)]);
            p.line_segment([pt(2.5, 18.0), pt(17.5, 18.0)], Stroke::new(2.4 * u, color));
        }
        Icon::Text => {
            line(vec![pt(4.0, 6.0), pt(4.0, 3.5), pt(16.0, 3.5), pt(16.0, 6.0)]);
            line(vec![pt(10.0, 3.5), pt(10.0, 16.5)]);
            line(vec![pt(7.0, 16.5), pt(13.0, 16.5)]);
        }
        Icon::Line => {
            line(vec![pt(3.5, 16.5), pt(16.5, 3.5)]);
        }
        Icon::Arrow => {
            line(vec![pt(3.5, 16.5), pt(15.5, 4.5)]);
            line(vec![pt(8.5, 4.0), pt(16.0, 4.0), pt(16.0, 11.5)]);
        }
        Icon::BoxShape => {
            rr(box_(3.0, 4.5, 17.0, 15.5), 1.0);
        }
        Icon::Circle => {
            p.circle_stroke(pt(10.0, 10.0), 7.0 * u, st);
        }
        Icon::Eraser => {
            closed(vec![pt(2.5, 12.5), pt(10.5, 4.5), pt(17.0, 11.0), pt(11.0, 17.0), pt(7.0, 17.0)]);
            line(vec![pt(6.5, 8.5), pt(13.0, 15.0)]);
        }
        Icon::Trash => {
            line(vec![pt(3.0, 5.5), pt(17.0, 5.5)]);
            line(vec![pt(8.0, 5.5), pt(8.0, 3.0), pt(12.0, 3.0), pt(12.0, 5.5)]);
            closed(vec![pt(5.0, 5.5), pt(6.0, 17.5), pt(14.0, 17.5), pt(15.0, 5.5)]);
        }
        Icon::Palette => {
            p.circle_stroke(pt(10.0, 10.0), 7.5 * u, st);
            for (x, y) in [(7.0, 7.0), (11.5, 6.0), (14.0, 9.5), (7.0, 12.0)] {
                p.circle_filled(pt(x, y), 1.3 * u, color);
            }
        }
        Icon::Reset => {
            let pts = arc(pt(10.0, 10.5), 6.0 * u, -std::f32::consts::PI * 0.9, std::f32::consts::PI * 0.75);
            let start = pts[0];
            line(pts);
            line(vec![start + vec2(0.0, -3.5 * u), start, start + vec2(3.5 * u, 0.5 * u)]);
        }
        Icon::Play => {
            p.add(Shape::convex_polygon(vec![pt(6.0, 3.5), pt(16.0, 10.0), pt(6.0, 16.5)], color, Stroke::NONE));
        }
        Icon::Pause => {
            rf(box_(5.0, 4.0, 8.5, 16.0), 1.0);
            rf(box_(11.5, 4.0, 15.0, 16.0), 1.0);
        }
        Icon::Info => {
            p.circle_stroke(pt(10.0, 10.0), 7.5 * u, st);
            line(vec![pt(10.0, 9.0), pt(10.0, 14.5)]);
            p.circle_filled(pt(10.0, 6.0), 1.2 * u, color);
        }
        Icon::CropLandscape | Icon::CropPortrait => {
            // The frame shows the current crop shape; the arrow says it can be turned.
            if icon == Icon::CropLandscape {
                rr(box_(2.0, 6.0, 15.0, 15.0), 1.5);
            } else {
                rr(box_(5.0, 2.5, 13.0, 15.5), 1.5);
            }
            let pts = arc(pt(15.0, 5.5), 3.2 * u, std::f32::consts::PI, std::f32::consts::PI * 1.9);
            let end = *pts.last().unwrap();
            line(pts);
            line(vec![end + vec2(-2.4 * u, -0.6 * u), end, end + vec2(-0.4 * u, 2.4 * u)]);
        }
        Icon::SortAsc | Icon::SortDesc => {
            let up = icon == Icon::SortAsc;
            line(vec![pt(6.0, 3.0), pt(6.0, 17.0)]);
            if up {
                line(vec![pt(3.0, 6.0), pt(6.0, 3.0), pt(9.0, 6.0)]);
            } else {
                line(vec![pt(3.0, 14.0), pt(6.0, 17.0), pt(9.0, 14.0)]);
            }
            let (a, b, c) = if up { (8.0, 11.0, 14.0) } else { (14.0, 11.0, 8.0) };
            line(vec![pt(11.0, 5.0), pt(11.0 + a * 0.45, 5.0)]);
            line(vec![pt(11.0, 10.0), pt(11.0 + b * 0.45, 10.0)]);
            line(vec![pt(11.0, 15.0), pt(11.0 + c * 0.45, 15.0)]);
        }
    }
}

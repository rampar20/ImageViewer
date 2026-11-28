//! The Markup bar and drawing on the picture: pen, highlighter, text, shapes, eraser,
//! colours, and the handles that move / resize / rotate a markup.

use std::hash::{Hash, Hasher};

use egui::{Align, Color32, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::draw::{icon_button_sized, pill_button, separator};
use super::{Action, ImageViewer, MARKUP_GREEN, MarkDrag, PALETTE, UndoEntry};
use crate::icons::{self, Icon};
use crate::markup::{self, BoxT, Handle, Mark, Shape, Tool};
use crate::theme;

/// Distance (screen points) between a box's top edge and its rotate handle.
const ROT_OFFSET: f32 = 30.0;
const HANDLE_R: f32 = 6.5;
const BAR_ICON: f32 = 30.0;

/// Width of the tools on the left of the markup pill, so the pill can hug them.
fn markup_tools_width(tool: Tool, selected_text: bool) -> f32 {
    let gap = 2.0;
    let mut w = 9.0 * BAR_ICON + 8.0 * gap;
    w += 9.0 + gap;
    if tool != Tool::Text && tool != Tool::Select {
        w += 32.0 + gap + 72.0 + gap + 24.0 + gap;
    }
    if tool == Tool::Text || selected_text {
        w += 120.0 + gap + 78.0 + gap;
    }
    w += 9.0 + gap;
    w += 9.0 * 20.0 + 8.0 * gap;
    w += 30.0 + gap + 24.0 + gap + BAR_ICON + gap;
    if tool == Tool::Eraser {
        w += 9.0 + gap + 108.0 + gap;
    }
    w
}

const TOOLS: [(Tool, Icon); 9] = [
    (Tool::Select, Icon::Select),
    (Tool::Pen, Icon::Pen),
    (Tool::Highlighter, Icon::Highlighter),
    (Tool::Text, Icon::Text),
    (Tool::Line, Icon::Line),
    (Tool::Arrow, Icon::Arrow),
    (Tool::Box, Icon::BoxShape),
    (Tool::Ellipse, Icon::Circle),
    (Tool::Eraser, Icon::Eraser),
];

fn size_range(tool: Tool) -> std::ops::RangeInclusive<f32> {
    match tool {
        Tool::Highlighter => 6.0..=80.0,
        Tool::Eraser => 4.0..=80.0,
        Tool::Pen => 1.0..=40.0,
        _ => 1.0..=30.0,
    }
}

/// A little colour wheel, used as the "more colours" button.
fn paint_wheel(p: &egui::Painter, c: Pos2, r: f32) {
    let mut mesh = egui::Mesh::default();
    let n = 36;
    mesh.colored_vertex(c, Color32::WHITE);
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let col: Color32 = egui::ecolor::Hsva::new(i as f32 / n as f32, 0.85, 1.0, 1.0).into();
        mesh.colored_vertex(c + vec2(a.cos(), a.sin()) * r, col);
        if i > 0 {
            let k = mesh.vertices.len() as u32;
            mesh.add_triangle(0, k - 2, k - 1);
        }
    }
    p.add(mesh);
    p.circle_stroke(c, r, Stroke::new(1.0, Color32::from_white_alpha(80)));
}

impl ImageViewer {
    fn scale_now(&self) -> f32 {
        self.zoom.unwrap_or(self.last_fit).max(0.01)
    }

    fn tool_size(&self, tool: Tool) -> f32 {
        match tool {
            Tool::Pen => self.mprefs.pen_size,
            Tool::Highlighter => self.mprefs.highlighter_size,
            Tool::Eraser => self.mprefs.eraser_size,
            _ => self.mprefs.shape_size,
        }
    }

    fn set_tool(&mut self, tool: Tool) {
        self.commit_text();
        if let Some(m) = &mut self.markup {
            m.tool = tool;
            m.selected = None; // choosing a tool hides the handles
        }
    }

    /// Pick the colour for new markups (and the selected one, if any).
    fn set_markup_color(&mut self, c: Color32) {
        self.mprefs.color = c;
        self.mprefs.hex = markup::hex(c);
        let sel = self.markup.as_ref().and_then(|m| m.selected);
        if let (Some(i), Some(shown)) = (sel, &mut self.shown) {
            if let Some(mark) = shown.marks.get(i) {
                if mark.color != c {
                    let before = shown.marks.clone();
                    shown.marks[i].color = c;
                    shown.undo.push(UndoEntry::Marks(before));
                    shown.modified = true;
                }
            }
        }
    }

    pub(super) fn delete_selected_mark(&mut self) {
        let sel = self.markup.as_ref().and_then(|m| m.selected);
        if let (Some(i), Some(shown)) = (sel, &mut self.shown) {
            if i < shown.marks.len() {
                let before = shown.marks.clone();
                shown.marks.remove(i);
                shown.undo.push(UndoEntry::Marks(before));
                shown.modified = true;
            }
        }
        if let Some(m) = &mut self.markup {
            m.selected = None;
            m.editing = None;
        }
    }

    /// Finish typing into a text markup. Empty text is removed.
    pub(super) fn commit_text(&mut self) {
        let Some(m) = &mut self.markup else { return };
        let Some(idx) = m.editing.take() else { return };
        let Some(shown) = &mut self.shown else { return };
        let empty = matches!(shown.marks.get(idx), Some(Mark { shape: Shape::Text { text, .. }, .. }) if text.trim().is_empty());
        if empty {
            shown.marks.remove(idx);
            // Drop the undo step that only added the empty text.
            if matches!(shown.undo.last(), Some(UndoEntry::Marks(v)) if *v == shown.marks) {
                shown.undo.pop();
                shown.modified = !shown.undo.is_empty();
            }
            m.selected = None;
        } else if idx < shown.marks.len() {
            m.selected = Some(idx);
        }
    }

    fn text_texture(&mut self, ctx: &egui::Context, mark: &Mark) -> Option<egui::TextureHandle> {
        let Shape::Text { text, font, size, .. } = &mark.shape else { return None };
        let mut h = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut h);
        font.hash(&mut h);
        ((size * 2.0).round() as i64).hash(&mut h);
        mark.color.to_array().hash(&mut h);
        let key = h.finish();
        if let Some(t) = self.text_cache.get(&key) {
            return Some(t.clone());
        }
        let img = markup::render_text(text, font, (size * 2.0).round() / 2.0, mark.color)?;
        let ci = crate::loader::rgba_to_color_image(&img);
        let tex = ctx.load_texture(format!("text{key}"), ci, egui::TextureOptions::LINEAR);
        if self.text_cache.len() > 96 {
            self.text_cache.clear();
        }
        self.text_cache.insert(key, tex.clone());
        Some(tex)
    }

    // ------------------------------------------------------------------
    // The bar (a rounded pill at the bottom, the same shape as the crop bar)
    // ------------------------------------------------------------------

    pub(super) fn markup_bar(&mut self, ui: &mut Ui, area: Rect, actions: &mut Vec<Action>) -> Rect {
        let Some(tool) = self.markup.as_ref().map(|m| m.tool) else {
            return Rect::NOTHING;
        };
        // While a shape is being drawn, ignore bar clicks: on Linux/Wayland the mouse-up
        // often lands on the overlay pill and would change tools / clear selection.
        let dragging = self.markup.as_ref().is_some_and(|m| m.drag.is_some());
        let selected_text = self.selected_mark().filter(|m| matches!(m.shape, Shape::Text { .. })).is_some();
        let has_marks = self.shown.as_ref().is_some_and(|s| !s.marks.is_empty());
        let bar_h = 46.0;
        let right_w = 122.0;
        let left_w = markup_tools_width(tool, selected_text);
        let bar_w = (left_w + right_w + 28.0).min(area.width() - 20.0).max(280.0);
        let bar = Rect::from_center_size(pos2(area.center().x, area.bottom() - 34.0), vec2(bar_w, bar_h));
        ui.painter().rect_filled(bar, bar_h / 2.0, theme::PANEL);
        ui.painter().rect_stroke(bar, bar_h / 2.0, Stroke::new(1.0, theme::BORDER), StrokeKind::Inside);
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(14.0, 6.0))).layout(egui::Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let full = ui.max_rect();
            let left = Rect::from_min_max(full.min, pos2((full.right() - right_w).max(full.left()), full.bottom()));
            ui.scope_builder(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::left_to_right(Align::Center)), |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("markup_tools")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            self.markup_tools(ui, tool, selected_text, has_marks, dragging);
                        });
                    });
            });
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if pill_button(ui, Icon::Check, "Done", false, true).on_hover_text("Close the markup bar (markups stay until you save or discard)").clicked() && !dragging {
                    actions.push(Action::ExitMarkup);
                }
                let can_undo = self.shown.as_ref().is_some_and(|s| !s.undo.is_empty());
                if icon_button_sized(ui, Icon::Undo, "Undo the last markup (Ctrl+Z)", can_undo, false, BAR_ICON).clicked() && !dragging {
                    actions.push(Action::Undo);
                }
            });
        });
        bar
    }

    fn markup_tools(&mut self, ui: &mut Ui, tool: Tool, selected_text: bool, has_marks: bool, dragging: bool) {
        for (t, icon) in TOOLS {
            let tip = match t {
                Tool::Select => "Select: click a markup to move, resize or rotate it",
                Tool::Pen => "Pen: draw freehand",
                Tool::Highlighter => "Highlighter: see-through marker",
                Tool::Text => "Text: click where the text should go",
                Tool::Line => "Line (hold Shift to snap)",
                Tool::Arrow => "Arrow (hold Shift to snap)",
                Tool::Box => "Box (hold Shift for a square)",
                Tool::Ellipse => "Circle (hold Shift for a perfect circle)",
                Tool::Eraser => "Eraser: click or drag over markups to remove them",
            };
            if icon_button_sized(ui, icon, tip, true, tool == t, BAR_ICON).clicked() && !dragging {
                self.set_tool(t);
            }
        }
        separator(ui);

        if tool != Tool::Text && tool != Tool::Select {
            ui.label(egui::RichText::new("Size").size(12.5).color(theme::TEXT_DIM));
            let mut v = self.tool_size(tool);
            ui.spacing_mut().slider_width = 72.0;
            let r = ui.add(egui::Slider::new(&mut v, size_range(tool)).show_value(false));
            let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
            let dot = (v * 0.5).clamp(1.0, 11.0);
            let col = if tool == Tool::Eraser { theme::TEXT_DIM } else { self.mprefs.color };
            ui.painter().circle_filled(rect.center(), dot, col);
            if r.changed() {
                match tool {
                    Tool::Pen => self.mprefs.pen_size = v,
                    Tool::Highlighter => self.mprefs.highlighter_size = v,
                    Tool::Eraser => self.mprefs.eraser_size = v,
                    _ => self.mprefs.shape_size = v,
                }
                self.resize_selected_stroke(v);
            }
        }
        if tool == Tool::Text || selected_text {
            let mut font = if self.mprefs.font.is_empty() { markup::default_font() } else { self.mprefs.font.clone() };
            egui::ComboBox::from_id_salt("font").selected_text(egui::RichText::new(&font).size(12.5)).width(120.0).show_ui(ui, |ui| {
                for f in markup::font_choices() {
                    ui.selectable_value(&mut font, f.clone(), f.as_str());
                }
            });
            let mut fs = self.mprefs.font_size;
            let r = ui.add(egui::DragValue::new(&mut fs).range(8.0..=240.0).speed(0.5).suffix(" pt")).on_hover_text("Font size");
            if font != self.mprefs.font || r.changed() {
                self.mprefs.font = font.clone();
                self.mprefs.font_size = fs;
                self.restyle_selected_text(&font, fs);
            }
        }
        separator(ui);

        for (c, name) in PALETTE {
            let (rect, resp) = ui.allocate_exact_size(vec2(20.0, 30.0), Sense::click());
            let current = self.mprefs.color == c;
            let p = ui.painter();
            let r = if resp.hovered() { 9.0 } else { 8.0 };
            p.circle_filled(rect.center(), r, c);
            p.circle_stroke(rect.center(), r, Stroke::new(1.0, Color32::from_white_alpha(70)));
            if current {
                p.circle_stroke(rect.center(), 11.0, Stroke::new(2.0, Color32::WHITE));
            }
            if resp.on_hover_text(name).clicked() && !dragging {
                self.set_markup_color(c);
            }
        }
        let cfg = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let wheel = egui::containers::menu::MenuButton::from_button(egui::Button::new("").min_size(vec2(30.0, 30.0)).corner_radius(15.0)).config(cfg);
        let (wr, _) = wheel.ui(ui, |ui| self.color_popup(ui));
        paint_wheel(ui.painter(), wr.rect.center(), 9.0);
        let custom = !PALETTE.iter().any(|(c, _)| *c == self.mprefs.color);
        if custom {
            ui.painter().circle_stroke(wr.rect.center(), 12.0, Stroke::new(2.0, Color32::WHITE));
        }
        wr.on_hover_text("More colours (colour wheel and hex code)");
        let (cr, _) = ui.allocate_exact_size(vec2(24.0, 30.0), Sense::hover());
        ui.painter().rect_filled(Rect::from_center_size(cr.center(), vec2(18.0, 18.0)), 5.0, self.mprefs.color);
        ui.painter().rect_stroke(Rect::from_center_size(cr.center(), vec2(18.0, 18.0)), 5.0, Stroke::new(1.0, Color32::from_white_alpha(90)), StrokeKind::Inside);
        if icon_button_sized(ui, Icon::Reset, "Reset colour to green (for new markups; existing ones keep their colour)", self.mprefs.color != MARKUP_GREEN, false, BAR_ICON).clicked() && !dragging {
            self.mprefs.color = MARKUP_GREEN;
            self.mprefs.hex = markup::hex(MARKUP_GREEN);
        }
        if tool == Tool::Eraser {
            separator(ui);
            if ui.add_enabled_ui(has_marks, |ui| pill_button(ui, Icon::Trash, "Erase all", false, false)).inner.on_hover_text("Remove every markup (Undo brings them back)").clicked() && !dragging {
                self.erase_all();
            }
        }
    }

    fn color_popup(&mut self, ui: &mut Ui) {
        // Make the SV square and hue bar fill the menu; egui sizes them from slider_width.
        const PICKER_W: f32 = 220.0;
        ui.set_min_width(PICKER_W + 16.0);
        ui.spacing_mut().slider_width = PICKER_W;
        ui.spacing_mut().interact_size.y = 28.0;

        ui.label(egui::RichText::new("Pick any colour").strong().color(theme::TEXT));

        // Large swatch so the chosen colour is obvious on the dark panel.
        let swatch = Rect::from_min_size(ui.cursor().min, vec2(PICKER_W, 44.0));
        ui.allocate_rect(swatch, Sense::hover());
        ui.painter().rect_filled(swatch, 8.0, self.mprefs.color);
        ui.painter().rect_stroke(swatch, 8.0, Stroke::new(1.0, Color32::from_white_alpha(120)), StrokeKind::Inside);
        ui.painter().text(
            swatch.center(),
            egui::Align2::CENTER_CENTER,
            &self.mprefs.hex,
            egui::FontId::proportional(14.0),
            if self.mprefs.color.r() as u16 + self.mprefs.color.g() as u16 + self.mprefs.color.b() as u16 > 380 {
                Color32::from_black_alpha(200)
            } else {
                Color32::WHITE
            },
        );

        ui.add_space(6.0);
        let mut c = self.mprefs.color;
        if egui::widgets::color_picker::color_picker_color32(ui, &mut c, egui::widgets::color_picker::Alpha::Opaque) {
            self.set_markup_color(c);
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Hex").color(theme::TEXT_DIM));
            let r = ui.add(egui::TextEdit::singleline(&mut self.mprefs.hex).desired_width(110.0).hint_text("#22C55E"));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui.button("Use").clicked() || enter {
                match markup::parse_hex(&self.mprefs.hex) {
                    Some(c) => self.set_markup_color(c),
                    None => self.toast("That isn't a colour code. Try something like #FF8800.", true),
                }
            }
        });
    }

    fn selected_mark(&self) -> Option<&Mark> {
        let i = self.markup.as_ref()?.selected?;
        self.shown.as_ref()?.marks.get(i)
    }

    fn resize_selected_stroke(&mut self, screen_size: f32) {
        let scale = self.scale_now();
        let sel = self.markup.as_ref().and_then(|m| m.selected);
        if let (Some(i), Some(shown)) = (sel, &mut self.shown) {
            if let Some(m) = shown.marks.get_mut(i) {
                if !matches!(m.shape, Shape::Text { .. }) {
                    m.width = screen_size / scale;
                    shown.modified = true;
                }
            }
        }
    }

    fn restyle_selected_text(&mut self, font: &str, screen_size: f32) {
        let scale = self.scale_now();
        let sel = self.markup.as_ref().and_then(|m| m.selected.or(m.editing));
        if let (Some(i), Some(shown)) = (sel, &mut self.shown) {
            if let Some(Mark { shape: Shape::Text { bx, text, font: f, size }, .. }) = shown.marks.get_mut(i) {
                *f = font.to_string();
                *size = screen_size / scale;
                let c = bx.center;
                bx.size = markup::measure_text(text, f, *size);
                bx.center = c;
                shown.modified = true;
            }
        }
    }

    fn erase_all(&mut self) {
        if let Some(shown) = &mut self.shown {
            if !shown.marks.is_empty() {
                let before = std::mem::take(&mut shown.marks);
                shown.undo.push(UndoEntry::Marks(before));
                shown.modified = true;
            }
        }
        if let Some(m) = &mut self.markup {
            m.selected = None;
            m.editing = None;
        }
    }

    // ------------------------------------------------------------------
    // Painting
    // ------------------------------------------------------------------

    pub(super) fn paint_marks(&mut self, ui: &Ui, painter: &egui::Painter, img_rect: Rect, scale: f32) {
        let Some(shown) = &self.shown else { return };
        if shown.marks.is_empty() && self.markup.is_none() {
            return;
        }
        let marks = shown.marks.clone();
        let to_screen = |p: Pos2| img_rect.min + p.to_vec2() * scale;
        for mark in &marks {
            let w = (mark.width * scale).max(1.0);
            match &mark.shape {
                Shape::Pen(pts) => {
                    let s: Vec<Pos2> = pts.iter().map(|p| to_screen(*p)).collect();
                    if s.len() == 1 {
                        painter.circle_filled(s[0], w / 2.0, mark.color);
                    } else {
                        painter.add(egui::Shape::line(s.clone(), Stroke::new(w, mark.color)));
                        painter.circle_filled(s[0], w / 2.0, mark.color);
                        painter.circle_filled(*s.last().unwrap(), w / 2.0, mark.color);
                    }
                }
                Shape::Highlighter(pts) => {
                    let c = Color32::from_rgba_unmultiplied(mark.color.r(), mark.color.g(), mark.color.b(), markup::HIGHLIGHT_ALPHA);
                    let s: Vec<Pos2> = pts.iter().map(|p| to_screen(*p)).collect();
                    if s.len() == 1 {
                        painter.rect_filled(Rect::from_center_size(s[0], vec2(w * 0.3, w)), 0.0, c);
                    } else {
                        painter.add(egui::Shape::line(s, Stroke::new(w, c)));
                    }
                }
                Shape::Line(a, b) => {
                    let (a, b) = (to_screen(*a), to_screen(*b));
                    painter.line_segment([a, b], Stroke::new(w, mark.color));
                    painter.circle_filled(a, w / 2.0, mark.color);
                    painter.circle_filled(b, w / 2.0, mark.color);
                }
                Shape::Arrow(a, b) => {
                    let end = markup::arrow_shaft_end(*a, *b, mark.width);
                    painter.line_segment([to_screen(*a), to_screen(end)], Stroke::new(w, mark.color));
                    painter.circle_filled(to_screen(*a), w / 2.0, mark.color);
                    let head = markup::arrow_head(*a, *b, mark.width).map(to_screen);
                    painter.add(egui::Shape::convex_polygon(head.to_vec(), mark.color, Stroke::NONE));
                }
                Shape::Box(bx) => {
                    let pts: Vec<Pos2> = bx.corners().iter().map(|p| to_screen(*p)).collect();
                    painter.add(egui::Shape::closed_line(pts, Stroke::new(w, mark.color)));
                }
                Shape::Ellipse(bx) => {
                    let pts: Vec<Pos2> = markup::ellipse_points(bx, 72).iter().map(|p| to_screen(*p)).collect();
                    painter.add(egui::Shape::closed_line(pts, Stroke::new(w, mark.color)));
                }
                Shape::Text { bx, .. } => {
                    if let Some(tex) = self.text_texture(ui.ctx(), mark) {
                        let c = to_screen(bx.center);
                        let size = bx.size * scale;
                        let mut mesh = egui::Mesh::with_texture(tex.id());
                        mesh.add_rect_with_uv(Rect::from_center_size(c, size), super::draw::FULL_UV, Color32::WHITE);
                        if bx.rot != 0.0 {
                            for v in &mut mesh.vertices {
                                v.pos = c + markup::rotate(v.pos - c, bx.rot);
                            }
                        }
                        painter.add(mesh);
                    }
                }
            }
        }

        // Handles for the selected markup, and the text being typed.
        let Some(m) = &self.markup else { return };
        let accent = theme::ACCENT;
        if let Some(i) = m.editing.or(m.selected) {
            if let Some(mark) = marks.get(i) {
                if let Some(bx) = mark.boxt() {
                    let pts: Vec<Pos2> = bx.corners().iter().map(|p| to_screen(*p)).collect();
                    painter.add(egui::Shape::dashed_line(&[pts[0], pts[1], pts[2], pts[3], pts[0]], Stroke::new(1.2, Color32::WHITE), 5.0, 4.0));
                }
                if m.editing.is_none() {
                    for (h, pos) in mark.handles(ROT_OFFSET / scale) {
                        let sp = to_screen(pos);
                        if h == Handle::Rotate {
                            if let Some(bx) = mark.boxt() {
                                let top = to_screen(bx.local_to_world(vec2(0.0, -bx.size.y / 2.0)));
                                painter.line_segment([top, sp], Stroke::new(1.2, Color32::WHITE));
                            }
                            painter.circle_filled(sp, HANDLE_R + 1.0, accent);
                            painter.circle_stroke(sp, HANDLE_R + 1.0, Stroke::new(1.5, Color32::WHITE));
                            icons::paint(painter, Rect::from_center_size(sp, vec2(9.0, 9.0)), Icon::RotateRight, Color32::WHITE);
                        } else {
                            painter.circle_filled(sp, HANDLE_R, Color32::WHITE);
                            painter.circle_stroke(sp, HANDLE_R, Stroke::new(2.0, accent));
                        }
                    }
                }
            }
        }
        // Eraser outline follows the pointer.
        if m.tool == Tool::Eraser {
            if let Some(p) = ui.input(|i| i.pointer.hover_pos()).filter(|p| img_rect.expand(20.0).contains(*p)) {
                painter.circle_stroke(p, self.mprefs.eraser_size / 2.0, Stroke::new(1.5, Color32::WHITE));
                painter.circle_stroke(p, self.mprefs.eraser_size / 2.0 + 1.5, Stroke::new(1.0, Color32::from_black_alpha(160)));
            }
        }
    }

    // ------------------------------------------------------------------
    // Pointer interaction
    // ------------------------------------------------------------------

    pub(super) fn markup_interact(&mut self, ui: &mut Ui, resp: &egui::Response, img_rect: Rect, scale: f32, bar: Rect) {
        let to_img = |p: Pos2| pos2((p.x - img_rect.min.x) / scale, (p.y - img_rect.min.y) / scale);
        let to_screen = |p: Pos2| img_rect.min + p.to_vec2() * scale;
        let shift = ui.input(|i| i.modifiers.shift);
        let color = self.mprefs.color;
        let tool_px = self.markup.as_ref().map(|m| self.tool_size(m.tool)).unwrap_or(4.0);
        let font = if self.mprefs.font.is_empty() { markup::default_font() } else { self.mprefs.font.clone() };
        let font_px = self.mprefs.font_size;
        let eraser_r = self.mprefs.eraser_size / 2.0 / scale;
        let tol = 6.0 / scale;

        let (Some(m), Some(shown)) = (&mut self.markup, &mut self.shown) else { return };
        let marks = &mut shown.marks;

        // Which handle of the selected mark is under the pointer?
        let handle_at = |marks: &Vec<Mark>, sel: Option<usize>, p: Pos2| -> Option<(usize, Handle)> {
            let i = sel?;
            let mark = marks.get(i)?;
            mark.handles(ROT_OFFSET / scale).into_iter().find(|(_, hp)| to_screen(*hp).distance(p) <= HANDLE_R + 5.0).map(|(h, _)| (i, h))
        };
        let topmost_hit = |marks: &Vec<Mark>, ip: Pos2| -> Option<usize> { (0..marks.len()).rev().find(|&i| marks[i].hit(ip, tol)) };

        // Cursor feedback.
        if let Some(p) = resp.hover_pos().filter(|p| !bar.contains(*p)) {
            let icon = if let Some((_, h)) = handle_at(marks, m.selected, p) {
                match h {
                    Handle::Rotate => egui::CursorIcon::Alias,
                    Handle::End(_) => egui::CursorIcon::Crosshair,
                    Handle::Corner(k) => {
                        if k % 2 == 0 { egui::CursorIcon::ResizeNwSe } else { egui::CursorIcon::ResizeNeSw }
                    }
                }
            } else if m.selected.is_some_and(|i| marks.get(i).is_some_and(|mk| mk.hit(to_img(p), tol))) {
                egui::CursorIcon::Move
            } else {
                match m.tool {
                    Tool::Select => {
                        if topmost_hit(marks, to_img(p)).is_some() { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default }
                    }
                    Tool::Text => egui::CursorIcon::Text,
                    Tool::Eraser => egui::CursorIcon::None,
                    _ => egui::CursorIcon::Crosshair,
                }
            };
            ui.ctx().set_cursor_icon(icon);
        }

        let erase = |marks: &mut Vec<Mark>, ip: Pos2| -> bool {
            let before = marks.len();
            marks.retain(|mk| !mk.hit(ip, eraser_r));
            marks.len() != before
        };

        // ---- drag start
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(p) = resp.interact_pointer_pos().filter(|p| !bar.contains(*p)) {
                let ip = to_img(p);
                if m.editing.is_some() {
                    // Finish typing first (handled after this block via commit).
                    m.drag = None;
                } else if let Some((idx, handle)) = handle_at(marks, m.selected, p) {
                    m.drag_snapshot = Some(marks.clone());
                    m.drag = Some(MarkDrag::Handle { idx, handle, start: marks[idx].clone(), grab: ip });
                } else if let Some(idx) = m.selected.filter(|&i| marks.get(i).is_some_and(|mk| mk.hit(ip, tol))) {
                    m.drag_snapshot = Some(marks.clone());
                    m.drag = Some(MarkDrag::Move { idx, start: marks[idx].clone(), grab: ip });
                } else {
                    m.selected = None;
                    let width = tool_px / scale;
                    match m.tool {
                        Tool::Select => {
                            if let Some(idx) = topmost_hit(marks, ip) {
                                m.drag_snapshot = Some(marks.clone());
                                m.selected = marks[idx].has_handles().then_some(idx);
                                m.drag = Some(MarkDrag::Move { idx, start: marks[idx].clone(), grab: ip });
                            }
                        }
                        Tool::Pen | Tool::Highlighter => {
                            m.drag_snapshot = Some(marks.clone());
                            let shape = if m.tool == Tool::Pen { Shape::Pen(vec![ip]) } else { Shape::Highlighter(vec![ip]) };
                            marks.push(Mark { shape, color, width });
                            m.drag = Some(MarkDrag::Draw(marks.len() - 1));
                        }
                        Tool::Line | Tool::Arrow | Tool::Box | Tool::Ellipse => {
                            m.drag_snapshot = Some(marks.clone());
                            let bx = BoxT { center: ip, size: Vec2::ZERO, rot: 0.0 };
                            let shape = match m.tool {
                                Tool::Line => Shape::Line(ip, ip),
                                Tool::Arrow => Shape::Arrow(ip, ip),
                                Tool::Box => Shape::Box(bx),
                                _ => Shape::Ellipse(bx),
                            };
                            marks.push(Mark { shape, color, width });
                            m.drag = Some(MarkDrag::Create { idx: marks.len() - 1, anchor: ip });
                        }
                        Tool::Eraser => {
                            m.drag_snapshot = Some(marks.clone());
                            erase(marks, ip);
                            m.drag = Some(MarkDrag::Erase);
                        }
                        Tool::Text => {}
                    }
                }
            }
        }

        // ---- dragging
        if resp.dragged_by(egui::PointerButton::Primary) {
            if let (Some(drag), Some(p)) = (m.drag.clone(), resp.interact_pointer_pos()) {
                let ip = to_img(p);
                match drag {
                    MarkDrag::Draw(idx) => {
                        if let Some(Mark { shape: Shape::Pen(pts) | Shape::Highlighter(pts), .. }) = marks.get_mut(idx) {
                            if pts.last().is_none_or(|l| l.distance(ip) > 1.5 / scale) {
                                pts.push(ip);
                            }
                        }
                    }
                    MarkDrag::Create { idx, anchor } => {
                        if let Some(mark) = marks.get_mut(idx) {
                            match &mut mark.shape {
                                Shape::Line(_, b) | Shape::Arrow(_, b) => {
                                    let mut d = ip - anchor;
                                    if shift {
                                        let a = (d.y.atan2(d.x) / (std::f32::consts::PI / 4.0)).round() * (std::f32::consts::PI / 4.0);
                                        d = vec2(a.cos(), a.sin()) * d.length();
                                    }
                                    *b = anchor + d;
                                }
                                Shape::Box(bx) | Shape::Ellipse(bx) => {
                                    let mut d = ip - anchor;
                                    if shift {
                                        let s = d.x.abs().max(d.y.abs());
                                        d = vec2(s * d.x.signum(), s * d.y.signum());
                                    }
                                    bx.center = anchor + d / 2.0;
                                    bx.size = d.abs();
                                }
                                _ => {}
                            }
                        }
                    }
                    MarkDrag::Move { idx, start, grab } => {
                        if let Some(mark) = marks.get_mut(idx) {
                            *mark = start.clone();
                            mark.translate(ip - grab);
                        }
                    }
                    MarkDrag::Handle { idx, handle, start, grab: _ } => {
                        if let Some(mark) = marks.get_mut(idx) {
                            *mark = start.clone();
                            apply_handle(mark, &start, handle, ip, shift, scale);
                        }
                    }
                    MarkDrag::Erase => {
                        erase(marks, ip);
                    }
                }
            }
        }

        // ---- drag end
        // On Linux/Wayland the viewer often gets both drag_stopped and clicked on the
        // same release (no mouse grab). Finish the drag first, remember a newly placed
        // shape, and only then handle clicks — then re-apply selection so a same-frame
        // click can't clear the handles.
        let primary_released = ui.input(|i| i.pointer.primary_released());
        let drag_ended = resp.drag_stopped() || (primary_released && m.drag.is_some());
        let mut select_after_create: Option<usize> = None;
        if drag_ended {
            if let Some(drag) = m.drag.take() {
                match drag {
                    MarkDrag::Create { idx, .. } => {
                        let tiny = marks.get(idx).is_some_and(|mk| match &mk.shape {
                            Shape::Line(a, b) | Shape::Arrow(a, b) => a.distance(*b) < 3.0 / scale,
                            Shape::Box(bx) | Shape::Ellipse(bx) => bx.size.x < 3.0 / scale || bx.size.y < 3.0 / scale,
                            _ => false,
                        });
                        if tiny {
                            marks.remove(idx);
                        } else {
                            select_after_create = Some(idx);
                        }
                    }
                    MarkDrag::Handle { idx, .. } => {
                        // Re-measure text after resizing, so the box hugs it exactly.
                        if let Some(Mark { shape: Shape::Text { bx, text, font, size }, .. }) = marks.get_mut(idx) {
                            let c = bx.center;
                            bx.size = markup::measure_text(text, font, *size);
                            bx.center = c;
                        }
                    }
                    _ => {}
                }
                if let Some(before) = m.drag_snapshot.take() {
                    if before != *marks {
                        shown.undo.push(UndoEntry::Marks(before));
                        shown.modified = true;
                    }
                }
                if m.selected.is_some_and(|i| i >= marks.len()) {
                    m.selected = None;
                }
            }
        }

        // ---- plain clicks (skip the release that just ended a drag)
        let mut commit = false;
        if resp.clicked() && !drag_ended {
            if let Some(p) = resp.interact_pointer_pos().filter(|p| !bar.contains(*p)) {
                let ip = to_img(p);
                if m.editing.is_some() {
                    commit = true;
                } else {
                    match m.tool {
                        Tool::Text => {
                            let hit_text = topmost_hit(marks, ip).filter(|&i| matches!(marks[i].shape, Shape::Text { .. }));
                            if let Some(i) = hit_text {
                                shown.undo.push(UndoEntry::Marks(marks.clone()));
                                shown.modified = true;
                                if let Shape::Text { text, .. } = &marks[i].shape {
                                    m.text_buf = text.clone();
                                }
                                m.editing = Some(i);
                            } else {
                                shown.undo.push(UndoEntry::Marks(marks.clone()));
                                shown.modified = true;
                                let size = font_px / scale;
                                let bsize = markup::measure_text("", &font, size);
                                let bx = BoxT { center: ip + bsize / 2.0 - vec2(0.0, bsize.y * 0.5), size: bsize, rot: 0.0 };
                                marks.push(Mark { shape: Shape::Text { bx, text: String::new(), font: font.clone(), size }, color, width: 1.0 });
                                m.editing = Some(marks.len() - 1);
                                m.text_buf.clear();
                            }
                            m.selected = None;
                            m.focus_text = true;
                        }
                        Tool::Eraser => {
                            let before = marks.clone();
                            if erase(marks, ip) {
                                shown.undo.push(UndoEntry::Marks(before));
                                shown.modified = true;
                            }
                            m.selected = None;
                        }
                        Tool::Pen | Tool::Highlighter => {
                            shown.undo.push(UndoEntry::Marks(marks.clone()));
                            shown.modified = true;
                            let shape = if m.tool == Tool::Pen { Shape::Pen(vec![ip]) } else { Shape::Highlighter(vec![ip]) };
                            marks.push(Mark { shape, color, width: tool_px / scale });
                            m.selected = None;
                        }
                        _ => {
                            // Select / shape tools: click a markup to show its handles.
                            m.selected = topmost_hit(marks, ip).filter(|&i| marks[i].has_handles());
                        }
                    }
                }
            }
        }
        if let Some(idx) = select_after_create {
            if idx < marks.len() {
                m.selected = Some(idx);
            }
        }
        // Double-click a text markup to type into it again.
        if resp.double_clicked() && m.editing.is_none() {
            if let Some(p) = resp.interact_pointer_pos().filter(|p| !bar.contains(*p)) {
                let ip = to_img(p);
                if let Some(i) = topmost_hit(marks, ip).filter(|&i| matches!(marks[i].shape, Shape::Text { .. })) {
                    shown.undo.push(UndoEntry::Marks(marks.clone()));
                    if let Shape::Text { text, .. } = &marks[i].shape {
                        m.text_buf = text.clone();
                    }
                    m.editing = Some(i);
                    m.selected = None;
                    m.focus_text = true;
                }
            }
        }
        if resp.drag_started() && m.editing.is_some() {
            commit = true;
        }

        // ---- the floating text box
        if let Some(idx) = m.editing {
            if let Some(Mark { shape: Shape::Text { bx, .. }, .. }) = marks.get(idx) {
                let bottom = bx.corners().iter().map(|c| to_screen(*c).y).fold(f32::MIN, f32::max);
                let left = bx.corners().iter().map(|c| to_screen(*c).x).fold(f32::MAX, f32::min);
                let pos = pos2(left, bottom + 8.0);
                let mut buf = m.text_buf.clone();
                let mut done = false;
                let focus = std::mem::take(&mut m.focus_text);
                egui::Area::new(Id::unique("markup_text")).order(egui::Order::Foreground).fixed_pos(pos).show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        let te = egui::TextEdit::multiline(&mut buf)
                            .desired_width(260.0)
                            .desired_rows(2)
                            .hint_text("Type your text…  (Enter to finish, Shift+Enter for a new line)")
                            .return_key(Some(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, Key::Enter)));
                        let r = ui.add(te);
                        if focus {
                            r.request_focus();
                        }
                        if r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift) {
                            done = true;
                        }
                        if ui.input(|i| i.key_pressed(Key::Escape)) {
                            done = true;
                        }
                    });
                });
                if buf != m.text_buf {
                    m.text_buf = buf.clone();
                    if let Some(Mark { shape: Shape::Text { bx, text, font, size }, .. }) = marks.get_mut(idx) {
                        *text = buf;
                        // Keep the top-left corner where it is while the text grows.
                        let tl = bx.local_to_world(-bx.size / 2.0);
                        bx.size = markup::measure_text(text, font, *size);
                        bx.center = tl + markup::rotate(bx.size / 2.0, bx.rot);
                    }
                }
                if done {
                    commit = true;
                }
            }
        }
        if commit {
            self.commit_text();
        }
    }
}

/// Move one handle of `mark` (a copy of `start`) to image point `ip`.
fn apply_handle(mark: &mut Mark, start: &Mark, handle: Handle, ip: Pos2, shift: bool, scale: f32) {
    match handle {
        Handle::End(k) => {
            if let Shape::Line(a, b) | Shape::Arrow(a, b) = &mut mark.shape {
                let (fixed, moving) = if k == 0 { (*b, a) } else { (*a, b) };
                let mut d = ip - fixed;
                if shift {
                    let ang = (d.y.atan2(d.x) / (std::f32::consts::PI / 4.0)).round() * (std::f32::consts::PI / 4.0);
                    d = vec2(ang.cos(), ang.sin()) * d.length();
                }
                *moving = fixed + d;
            }
        }
        Handle::Rotate => {
            let Some(b0) = start.boxt() else { return };
            let d = ip - b0.center;
            let mut a = d.y.atan2(d.x) + std::f32::consts::FRAC_PI_2;
            if shift {
                let step = 15f32.to_radians();
                a = (a / step).round() * step;
            }
            if let Some(b) = mark.box_mut() {
                b.rot = a;
            }
        }
        Handle::Corner(k) => {
            let Some(b0) = start.boxt() else { return };
            let signs = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            let (sx, sy) = signs[k];
            let opp = vec2(-sx * b0.size.x / 2.0, -sy * b0.size.y / 2.0);
            let q = b0.world_to_local(ip);
            let min = 4.0 / scale;
            if let Shape::Text { bx, size, .. } = &mut mark.shape {
                // Text keeps its shape: the handle scales the font.
                let Shape::Text { size: s0, .. } = &start.shape else { return };
                let diag = vec2(sx * b0.size.x, sy * b0.size.y);
                let k = ((q - opp).dot(diag) / diag.length_sq().max(1e-3)).max(0.05);
                *size = (s0 * k).max(2.0);
                let new = b0.size * k;
                bx.size = new;
                let c_local = opp + vec2(sx * new.x / 2.0, sy * new.y / 2.0);
                bx.center = b0.local_to_world(c_local);
            } else if let Some(bx) = mark.box_mut() {
                let mut size = (q - opp).abs();
                if shift {
                    let s = size.x.max(size.y);
                    size = vec2(s, s);
                }
                size = size.max(vec2(min, min));
                let dir = vec2(if q.x >= opp.x { 1.0 } else { -1.0 }, if q.y >= opp.y { 1.0 } else { -1.0 });
                let c_local = opp + vec2(dir.x * size.x / 2.0, dir.y * size.y / 2.0);
                bx.size = size;
                bx.center = b0.local_to_world(c_local);
            }
        }
    }
}

/// Sample markups for the `--view markup` check screen.
pub(super) fn add_demo_marks(app: &mut ImageViewer) {
    let Some(shown) = &mut app.shown else { return };
    let (w, h) = (shown.image.width() as f32, shown.image.height() as f32);
    let font = markup::default_font();
    let pen: Vec<Pos2> = (0..60).map(|i| {
        let t = i as f32 / 59.0;
        pos2(w * (0.08 + 0.3 * t), h * (0.78 + 0.05 * (t * 12.0).sin()))
    }).collect();
    let text = "Golden hour".to_string();
    let size = h * 0.07;
    let tsize = markup::measure_text(&text, &font, size);
    shown.marks = vec![
        Mark { shape: Shape::Highlighter(vec![pos2(w * 0.55, h * 0.2), pos2(w * 0.85, h * 0.2)]), color: PALETTE[3].0, width: h * 0.05 },
        Mark { shape: Shape::Pen(pen), color: MARKUP_GREEN, width: h * 0.008 },
        Mark { shape: Shape::Ellipse(BoxT { center: pos2(w * 0.23, h * 0.3), size: vec2(w * 0.14, w * 0.14), rot: 0.0 }), color: PALETTE[1].0, width: h * 0.006 },
        Mark { shape: Shape::Arrow(pos2(w * 0.5, h * 0.42), pos2(w * 0.31, h * 0.33)), color: PALETTE[1].0, width: h * 0.007 },
        Mark { shape: Shape::Box(BoxT { center: pos2(w * 0.72, h * 0.62), size: vec2(w * 0.2, h * 0.16), rot: 0.12 }), color: PALETTE[4].0, width: h * 0.006 },
        Mark { shape: Shape::Text { bx: BoxT { center: pos2(w * 0.68, h * 0.38), size: tsize, rot: -0.08 }, text, font, size }, color: Color32::WHITE, width: 1.0 },
    ];
    shown.modified = true;
    if let Some(m) = &mut app.markup {
        m.tool = Tool::Text;
        m.selected = Some(5);
    }
}

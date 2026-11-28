//! What ImageViewer paints in normal use: toolbar, status bar, views, crop overlay.

use std::time::Duration;

use egui::{Align, Align2, Color32, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::{Action, CropAspect, CropDrag, FILMSTRIP_BASE, ImageViewer, SortKey, Thumb, ViewMode};
use crate::icons::{self, Icon};
use crate::{loader, theme};

pub(super) const FULL_UV: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

/// A square button with a painted icon and a tooltip.
pub(super) fn icon_button(ui: &mut Ui, icon: Icon, tip: &str, enabled: bool, selected: bool) -> egui::Response {
    icon_button_sized(ui, icon, tip, enabled, selected, 34.0)
}

pub(super) fn icon_button_sized(ui: &mut Ui, icon: Icon, tip: &str, enabled: bool, selected: bool, size: f32) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), sense);
    let resp = resp.on_hover_text(tip);
    let p = ui.painter();
    let hovered = enabled && resp.hovered();
    let bg = if selected {
        theme::ACCENT_SOFT
    } else if hovered && resp.is_pointer_button_down_on() {
        theme::BORDER
    } else if hovered {
        theme::PANEL_HI
    } else {
        Color32::TRANSPARENT
    };
    p.rect_filled(rect, 8.0, bg);
    if selected {
        p.rect_stroke(rect, 8.0, Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.7)), StrokeKind::Inside);
    }
    let fg = if !enabled {
        theme::TEXT_DIM.gamma_multiply(0.45)
    } else if selected || hovered {
        Color32::WHITE
    } else {
        theme::TEXT
    };
    icons::paint(p, rect.shrink(size * 0.235), icon, fg);
    resp
}

/// A rounded pill button with an icon and a label.
pub(super) fn pill_button(ui: &mut Ui, icon: Icon, label: &str, selected: bool, primary: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(13.5), Color32::WHITE);
    let size = if label.is_empty() { vec2(40.0, 32.0) } else { vec2(galley.size().x + 46.0, 32.0) };
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    let bg = if primary {
        if resp.hovered() { Color32::from_rgb(0x66, 0x9c, 0xff) } else { theme::ACCENT }
    } else if selected {
        theme::ACCENT_SOFT
    } else if resp.hovered() {
        theme::PANEL_HI
    } else {
        Color32::TRANSPARENT
    };
    p.rect_filled(rect, 16.0, bg);
    if selected && !primary {
        p.rect_stroke(rect, 16.0, Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.6)), StrokeKind::Inside);
    }
    let fg = if selected || primary || resp.hovered() { Color32::WHITE } else { theme::TEXT };
    let icon_x = if label.is_empty() { rect.center().x } else { rect.left() + 21.0 };
    icons::paint(p, Rect::from_center_size(pos2(icon_x, rect.center().y), vec2(16.0, 16.0)), icon, fg);
    if !label.is_empty() {
        p.galley_with_override_text_color(pos2(rect.left() + 34.0, rect.center().y - galley.size().y / 2.0), galley, fg);
    }
    resp
}

pub(super) fn separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 22.0), Sense::hover());
    ui.painter().vline(rect.center().x, rect.y_range(), Stroke::new(1.0, theme::BORDER));
}

pub(super) fn human_size(bytes: u64) -> String {
    let b = bytes as f64;
    const K: f64 = 1024.0;
    if b >= K * K * K {
        format!("{:.1} GB", b / (K * K * K))
    } else if b >= K * K {
        format!("{:.1} MB", b / (K * K))
    } else if b >= K {
        format!("{:.0} KB", b / K)
    } else {
        format!("{bytes} B")
    }
}

/// Fit `size` inside `area`, keeping its shape.
pub(super) fn fit_rect(area: Rect, size: Vec2) -> Rect {
    let s = (area.width() / size.x).min(area.height() / size.y);
    Rect::from_center_size(area.center(), size * s)
}

fn checkerboard(p: &egui::Painter, rect: Rect) {
    let rect = rect.intersect(p.clip_rect());
    if !rect.is_positive() {
        return;
    }
    p.rect_filled(rect, 0.0, Color32::from_gray(58));
    let cell = 12.0;
    let x0 = (rect.left() / cell).floor() as i64;
    let y0 = (rect.top() / cell).floor() as i64;
    let x1 = (rect.right() / cell).ceil() as i64;
    let y1 = (rect.bottom() / cell).ceil() as i64;
    if (x1 - x0) * (y1 - y0) > 40_000 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    for y in y0..y1 {
        for x in x0..x1 {
            if (x + y) % 2 == 0 {
                let r = Rect::from_min_size(pos2(x as f32 * cell, y as f32 * cell), vec2(cell, cell)).intersect(rect);
                if r.is_positive() {
                    mesh.add_colored_rect(r, Color32::from_gray(82));
                }
            }
        }
    }
    p.add(mesh);
}

/// Keep a crop box at a fixed shape while it is resized from `anchor`.
fn constrain_aspect(r: Rect, anchor: Pos2, ratio: f32, move_x: bool, move_y: bool, bounds: Rect) -> Rect {
    let (mut w, mut h) = (r.width(), r.height());
    if move_x && move_y {
        if w / h.max(1e-3) > ratio {
            h = w / ratio
        } else {
            w = h * ratio
        }
    } else if move_x {
        h = w / ratio;
    } else {
        w = h * ratio;
    }
    let (ax, ay) = if move_x && move_y {
        (anchor.x, anchor.y)
    } else if move_x {
        (anchor.x, r.min.y)
    } else {
        (r.min.x, anchor.y)
    };
    let sx = if move_x && r.min.x < anchor.x - 0.5 { -1.0 } else { 1.0 };
    let sy = if move_y && r.min.y < anchor.y - 0.5 { -1.0 } else { 1.0 };
    let max_w = if sx > 0.0 { bounds.max.x - ax } else { ax - bounds.min.x };
    let max_h = if sy > 0.0 { bounds.max.y - ay } else { ay - bounds.min.y };
    let k = (max_w / w.max(1e-3)).min(max_h / h.max(1e-3)).min(1.0);
    w *= k;
    h *= k;
    Rect::from_two_pos(pos2(ax, ay), pos2(ax + sx * w, ay + sy * h))
}

impl ImageViewer {
    pub(super) fn draw(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::BG);
        if !self.fullscreen {
            self.top_bar(ui, actions);
        }
        if !self.fullscreen {
            self.status_bar(ui, actions);
        }
        match self.view {
            ViewMode::Grid => self.grid_view(ui, actions),
            ViewMode::Filmstrip => {
                if !self.entries.is_empty() && !self.fullscreen {
                    self.filmstrip(ui, actions);
                }
                self.single_view(ui, actions);
            }
            ViewMode::Single => self.single_view(ui, actions),
        }
        self.drop_overlay(&ctx);
    }

    fn top_bar(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let has = !self.entries.is_empty();
        let has_img = self.shown.is_some();
        let modified = self.is_modified();
        let frame = egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(12, 0));
        egui::Panel::top("top").frame(frame).exact_size(54.0).show(ui, |ui| {
            let full = ui.max_rect();
            ui.painter().hline(full.x_range(), full.bottom() - 0.5, Stroke::new(1.0, theme::BORDER));

            const LEFT_W: f32 = 232.0;
            const RIGHT_W: f32 = 640.0;
            let left = Rect::from_min_max(full.min, pos2(full.min.x + LEFT_W, full.max.y));
            ui.scope_builder(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::left_to_right(Align::Center)), |ui| {
                let (mrect, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                crate::logo::paint(ui.ctx(), ui.painter(), mrect, 1.0);
                ui.add_space(2.0);
                ui.label(egui::RichText::new("ImageViewer").strong().size(15.5).color(Color32::WHITE));
                ui.add_space(4.0);
                separator(ui);
                if icon_button(ui, Icon::Open, "Open pictures (Ctrl+O)", true, false).clicked() {
                    actions.push(Action::OpenFiles);
                }
                if icon_button(ui, Icon::Folder, "Open folder (Ctrl+Shift+O)", true, false).clicked() {
                    actions.push(Action::OpenFolder);
                }
            });

            // The view switcher: centred when there's room, labels dropped when tight.
            let labels = full.width() >= LEFT_W + 318.0 + RIGHT_W + 20.0;
            let seg_w = if labels { 318.0 } else { 136.0 };
            let centered_fits = full.center().x - seg_w / 2.0 >= full.min.x + LEFT_W + 8.0
                && full.center().x + seg_w / 2.0 + 8.0 + RIGHT_W <= full.max.x;
            let cx = if centered_fits { full.center().x } else { full.min.x + LEFT_W + seg_w / 2.0 + 6.0 };
            let seg = Rect::from_center_size(pos2(cx, full.center().y), vec2(seg_w, 40.0));
            ui.painter().rect_filled(seg, 20.0, theme::BG);
            ui.scope_builder(egui::UiBuilder::new().max_rect(seg.shrink(4.0)).layout(egui::Layout::left_to_right(Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (mode, icon, label, tip) in [
                    (ViewMode::Single, Icon::Single, "Single", "One picture at a time"),
                    (ViewMode::Filmstrip, Icon::Filmstrip, "Filmstrip", "Picture with thumbnails below (F)"),
                    (ViewMode::Grid, Icon::Grid, "Grid", "All pictures as a grid (G)"),
                ] {
                    let text = if labels { label } else { "" };
                    if pill_button(ui, icon, text, self.view == mode, false).on_hover_text(tip).clicked() {
                        actions.push(Action::SetView(mode));
                    }
                }
            });

            let right = Rect::from_min_max(pos2(seg.max.x + 6.0, full.min.y), full.max);
            ui.scope_builder(egui::UiBuilder::new().max_rect(right).layout(egui::Layout::right_to_left(Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let more = egui::containers::menu::MenuButton::from_button(
                    egui::Button::new(egui::RichText::new(" ••• ").size(13.0)).corner_radius(8.0).min_size(vec2(38.0, 34.0)),
                );
                more.ui(ui, |ui| self.more_menu(ui, actions)).0.on_hover_text("More");
                if icon_button(ui, Icon::Fullscreen, "Full screen (F11)", has, self.fullscreen).clicked() {
                    actions.push(Action::ToggleFullscreen);
                }
                if icon_button(ui, Icon::Play, "Play slideshow (F5)", has, false).clicked() {
                    actions.push(Action::StartSlideshow);
                }
                separator(ui);
                if icon_button(ui, Icon::Trash, "Delete this picture", has, false).clicked() {
                    actions.push(Action::Delete);
                }
                let save_tip = if modified { "Save a copy (name-iv) — Ctrl+S" } else { "Save (no edits yet)" };
                if icon_button(ui, Icon::Save, save_tip, modified, false).clicked() {
                    actions.push(Action::Save);
                }
                let can_undo = self.shown.as_ref().is_some_and(|s| !s.undo.is_empty());
                if icon_button(ui, Icon::Undo, "Undo (Ctrl+Z)", can_undo, false).clicked() {
                    actions.push(Action::Undo);
                }
                separator(ui);
                if icon_button(ui, Icon::Markup, "Markup: draw, highlight, add text and shapes (M)", has_img, self.markup.is_some()).clicked() {
                    actions.push(Action::ToggleMarkup);
                }
                if icon_button(ui, Icon::Crop, "Crop (C)", has_img, self.crop.is_some()).clicked() {
                    actions.push(Action::StartCrop);
                }
                if icon_button(ui, Icon::FlipH, "Flip horizontally (H)", has_img, false).clicked() {
                    actions.push(Action::FlipH);
                }
                if icon_button(ui, Icon::RotateRight, "Rotate right (R)", has_img, false).clicked() {
                    actions.push(Action::RotateRight);
                }
                if icon_button(ui, Icon::RotateLeft, "Rotate left (Shift+R)", has_img, false).clicked() {
                    actions.push(Action::RotateLeft);
                }
                separator(ui);
                let zoom_ok = has_img && self.view != ViewMode::Grid && self.crop.is_none();
                if icon_button(ui, Icon::ZoomIn, "Zoom in (+ or Ctrl+wheel)", zoom_ok, false).clicked() {
                    actions.push(Action::ZoomIn);
                }
                let label = match self.zoom {
                    None => "Fit".to_string(),
                    Some(z) => format!("{:.0}%", z * 100.0),
                };
                let zr = ui
                    .add_enabled(zoom_ok, egui::Button::new(egui::RichText::new(label).size(13.0)).min_size(vec2(54.0, 30.0)).corner_radius(8.0))
                    .on_hover_text("Switch between fit-to-window and actual size (0 / 1)");
                if zr.clicked() {
                    actions.push(if self.zoom.is_none() { Action::ZoomActual } else { Action::ZoomFit });
                }
                if icon_button(ui, Icon::ZoomOut, "Zoom out (−)", zoom_ok, false).clicked() {
                    actions.push(Action::ZoomOut);
                }
            });
        });
    }

    fn more_menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.set_min_width(210.0);
        let has = self.shown.is_some();
        if ui.button("Open pictures…").clicked() {
            actions.push(Action::OpenFiles);
        }
        if ui.button("Open folder…").clicked() {
            actions.push(Action::OpenFolder);
        }
        ui.separator();
        if ui.add_enabled(self.is_modified(), egui::Button::new("Save a copy (-iv)")).clicked() {
            actions.push(Action::Save);
        }
        if ui.add_enabled(has, egui::Button::new("Save as…")).clicked() {
            actions.push(Action::SaveAs);
        }
        if ui.add_enabled(has, egui::Button::new("Delete picture…")).clicked() {
            actions.push(Action::Delete);
        }
        ui.separator();
        ui.add_enabled_ui(has, |ui| {
            ui.menu_button("Edit in", |ui| self.edit_in_menu(ui, actions));
        });
        if ui.add_enabled(has, egui::Button::new("Image details")).clicked() {
            actions.push(Action::ShowDetails);
        }
        if ui.add_enabled(has, egui::Button::new("Flip vertically")).clicked() {
            actions.push(Action::FlipV);
        }
        if ui.add_enabled(!self.entries.is_empty(), egui::Button::new("Play slideshow")).clicked() {
            actions.push(Action::StartSlideshow);
        }
        ui.separator();
        if ui.button("Preferences…").clicked() {
            actions.push(Action::ShowPrefs);
        }
        if ui.button("Keyboard shortcuts").clicked() {
            actions.push(Action::ShowShortcuts);
        }
        if ui.button("About ImageViewer").clicked() {
            actions.push(Action::ShowAbout);
        }
    }

    pub(super) fn edit_in_menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.set_min_width(220.0);
        let editors = self.all_editors();
        if editors.is_empty() {
            ui.label(egui::RichText::new("No editors found yet").color(theme::TEXT_DIM));
        }
        for e in editors {
            let star = self.settings.preferred_editor.as_deref() == Some(e.name.as_str());
            let text = if star { format!("{}   ★", e.name) } else { e.name.clone() };
            if ui.button(text).on_hover_text(&e.command).clicked() {
                actions.push(Action::EditIn(e));
            }
        }
        ui.separator();
        if ui.button("Choose another program…").clicked() {
            actions.push(Action::EditInOther);
        }
        #[cfg(windows)]
        if ui.button("Windows \"Open with\" list…").clicked() {
            actions.push(Action::OpenWithDialog);
        }
    }

    /// Right-click menu for a picture. Opening it closes the markup bar.
    fn context_menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        if self.markup.is_some() {
            actions.push(Action::ExitMarkup);
        }
        ui.set_min_width(230.0);
        ui.menu_button("Edit in", |ui| self.edit_in_menu(ui, actions));
        if ui.button("Image details").clicked() {
            actions.push(Action::ShowDetails);
        }
        if ui.button("Open with default app").clicked() {
            actions.push(Action::OpenDefault);
        }
        ui.separator();
        if ui.button("Markup").clicked() {
            actions.push(Action::StartMarkup);
        }
        if ui.button("Crop…").clicked() {
            actions.push(Action::StartCrop);
        }
        if ui.button("Rotate left").clicked() {
            actions.push(Action::RotateLeft);
        }
        if ui.button("Rotate right").clicked() {
            actions.push(Action::RotateRight);
        }
        if ui.button("Flip horizontally").clicked() {
            actions.push(Action::FlipH);
        }
        if ui.button("Flip vertically").clicked() {
            actions.push(Action::FlipV);
        }
        ui.separator();
        if ui.button("Fit to window").clicked() {
            actions.push(Action::ZoomFit);
        }
        if ui.button("Actual size (100%)").clicked() {
            actions.push(Action::ZoomActual);
        }
        ui.separator();
        if ui.add_enabled(self.is_modified(), egui::Button::new("Save a copy (-iv)")).clicked() {
            actions.push(Action::Save);
        }
        if ui.button("Save as…").clicked() {
            actions.push(Action::SaveAs);
        }
        if ui.button("Delete picture…").clicked() {
            actions.push(Action::Delete);
        }
        ui.separator();
        if ui.button("Play slideshow from here").clicked() {
            actions.push(Action::StartSlideshow);
        }
        if ui.button("Show in folder").clicked() {
            actions.push(Action::ShowInFolder);
        }
        if ui.button("Copy file path").clicked() {
            actions.push(Action::CopyPath);
        }
    }

    fn status_bar(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let frame = egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(14, 0));
        egui::Panel::bottom("status").frame(frame).exact_size(34.0).show(ui, |ui| {
            let full = ui.max_rect();
            ui.painter().hline(full.x_range(), full.top() + 0.5, Stroke::new(1.0, theme::BORDER));
            ui.horizontal_centered(|ui| {
                let dim = |t: String| egui::RichText::new(t).size(12.5).color(theme::TEXT_DIM);
                if let Some(entry) = self.entries.get(self.index) {
                    let name = if self.is_modified() {
                        egui::RichText::new(format!("● {}", entry.name)).size(12.5).color(theme::WARN)
                    } else {
                        egui::RichText::new(&entry.name).size(12.5).color(theme::TEXT)
                    };
                    ui.label(name).on_hover_text(entry.path.display().to_string());
                    if let Some(s) = self.shown.as_ref().filter(|s| s.path == entry.path) {
                        ui.label(dim(format!("{} × {}", s.image.width(), s.image.height())));
                        if let Some(sz) = s.file_size {
                            ui.label(dim(human_size(sz)));
                        }
                        let mut fmt = loader::format_label(&s.path);
                        if !s.frames.is_empty() {
                            fmt.push_str(&format!(" · {} frames", s.frames.len()));
                        }
                        ui.label(dim(fmt));
                    }
                } else {
                    ui.label(dim("No pictures open".into()));
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if self.entries.is_empty() {
                        return;
                    }
                    ui.label(egui::RichText::new(format!("{} / {}", self.index + 1, self.entries.len())).size(12.5).strong());
                    ui.add_space(6.0);
                    // Sort order: which date (or name), then up/down.
                    let dir_icon = if self.settings.sort_desc { Icon::SortDesc } else { Icon::SortAsc };
                    let dir_tip = if self.settings.sort_desc { "Descending (click for ascending)" } else { "Ascending (click for descending)" };
                    if icon_button_sized(ui, dir_icon, dir_tip, true, false, 26.0).clicked() {
                        actions.push(Action::ToggleSortDir);
                    }
                    let mut key = self.settings.sort_key;
                    egui::ComboBox::from_id_salt("sort")
                        .selected_text(egui::RichText::new(key.label()).size(12.5))
                        .width(118.0)
                        .show_ui(ui, |ui| {
                            for k in SortKey::ALL {
                                ui.selectable_value(&mut key, k, k.label());
                            }
                        });
                    if key != self.settings.sort_key {
                        actions.push(Action::SetSort(key));
                    }
                    ui.label(dim("Sort".into()));
                    ui.add_space(8.0);
                    match self.view {
                        ViewMode::Grid => {
                            ui.spacing_mut().slider_width = 110.0;
                            ui.add(egui::Slider::new(&mut self.settings.grid_size, 96.0..=320.0).show_value(false))
                                .on_hover_text("Thumbnail size (Ctrl+wheel, or Ctrl+↑ / Ctrl+↓)");
                            ui.label(dim("Size".into()));
                        }
                        ViewMode::Filmstrip => {
                            ui.spacing_mut().slider_width = 110.0;
                            ui.add(egui::Slider::new(&mut self.settings.strip_scale, 1.0..=2.0).show_value(false))
                                .on_hover_text("Filmstrip size (drag the top edge, Ctrl+wheel over the strip, or Ctrl+↑ / Ctrl+↓)");
                            ui.label(dim("Size".into()));
                        }
                        ViewMode::Single => {}
                    }
                    if self.view != ViewMode::Grid && self.shown.is_some() {
                        ui.add_space(8.0);
                        let z = self.zoom.unwrap_or(self.last_fit);
                        ui.label(dim(format!("{:.0}%", z * 100.0)));
                    }
                });
            });
        });
    }

    fn request_thumb(&mut self, i: usize) {
        if let Some(e) = self.entries.get_mut(i) {
            if matches!(e.thumb, Thumb::None) {
                e.thumb = Thumb::Pending;
                self.loader.request_thumb(e.path.clone());
            }
        }
    }

    /// Draw one thumbnail tile; returns its response.
    fn thumb_tile(&mut self, ui: &mut Ui, i: usize, size: Vec2, label: bool, sense: Sense, actions: &mut Vec<Action>) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(size, sense);
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        self.request_thumb(i);
        let selected = i == self.index;
        let p = ui.painter();
        let img_area = if label { Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - 24.0)) } else { rect };
        let bg = if resp.hovered() { theme::PANEL_HI } else { theme::PANEL };
        p.rect_filled(img_area, 10.0, bg);
        let inner = img_area.shrink(if label { 8.0 } else { 4.0 });
        match &self.entries[i].thumb {
            Thumb::Ready(t) => {
                p.image(t.id(), fit_rect(inner, t.size_vec2()), FULL_UV, Color32::WHITE);
            }
            Thumb::Failed => {
                icons::paint(p, Rect::from_center_size(inner.center(), vec2(26.0, 26.0)), Icon::Image, theme::TEXT_DIM.gamma_multiply(0.6));
            }
            _ => {
                let t = ui.input(|i| i.time) as f32;
                let a = 0.75 + 0.25 * (t * 3.0 + i as f32 * 0.4).sin();
                p.rect_filled(inner, 6.0, theme::PANEL_HI.gamma_multiply(a));
                ui.ctx().request_repaint_after(Duration::from_millis(50));
            }
        }
        if selected {
            p.rect_stroke(img_area, 10.0, Stroke::new(2.5, theme::ACCENT), StrokeKind::Inside);
        } else if !label && !resp.hovered() {
            p.rect_filled(img_area, 10.0, Color32::from_black_alpha(70));
        }
        if label {
            let name = &self.entries[i].name;
            let color = if selected { Color32::WHITE } else { theme::TEXT_DIM };
            let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), FontId::proportional(12.0), color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 8.0);
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            ui.painter().galley(pos2(rect.center().x - galley.size().x / 2.0, rect.max.y - 19.0), galley, color);
        }
        let resp = resp.on_hover_text(self.entries[i].name.clone());
        if resp.secondary_clicked() && i != self.index {
            actions.push(Action::Goto(i));
        }
        resp.context_menu(|ui| self.context_menu(ui, actions));
        resp
    }

    /// Thumbnails under the picture. Scroll with the wheel, the end arrows, or by dragging
    /// the thumbnails sideways. Resize with the top edge, the slider, Ctrl+wheel, or Ctrl+↑ / ↓.
    fn filmstrip(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let height = FILMSTRIP_BASE * self.settings.strip_scale.clamp(1.0, 2.0);
        let frame = egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(6, 8));
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        egui::Panel::bottom("filmstrip").frame(frame).exact_size(height).show(ui, |ui| {
            let full = ui.max_rect();
            let outer = full.expand2(vec2(6.0, 8.0));

            // Resize grip along the top edge.
            let grip = Rect::from_min_max(pos2(outer.left(), outer.top() - 3.0), pos2(outer.right(), outer.top() + 5.0));
            let gr = ui.interact(grip, Id::unique("strip_grip"), Sense::drag());
            if gr.hovered() || gr.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
            if gr.dragged() {
                let s = self.settings.strip_scale - gr.drag_delta().y / FILMSTRIP_BASE;
                self.settings.strip_scale = s.clamp(1.0, 2.0);
            }
            let line_col = if gr.hovered() || gr.dragged() { theme::ACCENT } else { theme::BORDER };
            ui.painter().hline(outer.x_range(), outer.top() + 0.5, Stroke::new(if gr.hovered() || gr.dragged() { 2.0 } else { 1.0 }, line_col));

            let arrow_w = 28.0;
            let strip = Rect::from_min_max(pos2(full.left() + arrow_w + 4.0, full.top()), pos2(full.right() - arrow_w - 4.0, full.bottom()));
            let h = strip.height();
            let cell = vec2((h * 1.35).round(), h);
            let gap = 6.0;
            let n = self.entries.len() as f32;
            let total = n * cell.x + (n - 1.0).max(0.0) * gap;
            let view_w = strip.width();
            // The first thumbnail always starts at the left edge and the last one never
            // scrolls past the right edge, so the scroll range is just the strip's overflow.
            let max_off = (total - view_w).max(0.0);

            // Wheel over the strip scrolls it. Ctrl + wheel resizes it; anywhere else
            // Ctrl + wheel still zooms the picture.
            if self.slideshow.is_none() && ui.rect_contains_pointer(outer) && self.dialog.is_none() {
                let lines = super::wheel_lines(ui.ctx());
                if lines != 0.0 {
                    let base = self.strip_target.unwrap_or(self.strip_offset);
                    self.strip_target = Some((base - lines * (cell.x + gap)).clamp(0.0, max_off));
                }
                let resize = super::ctrl_wheel_lines(ui.ctx());
                if resize != 0.0 {
                    self.settings.strip_scale = (self.settings.strip_scale + resize * 0.1).clamp(1.0, 2.0);
                }
            }
            // Arrow buttons at both ends.
            for (left, icon) in [(true, Icon::ChevronLeft), (false, Icon::ChevronRight)] {
                let x = if left { full.left() } else { full.right() - arrow_w };
                let r = Rect::from_min_size(pos2(x, full.top()), vec2(arrow_w, full.height()));
                let can = if left { self.strip_offset > 0.5 } else { self.strip_offset < max_off - 0.5 };
                let resp = ui.interact(r, Id::unique(("strip_arrow", left)), if can { Sense::click() } else { Sense::hover() });
                let p = ui.painter();
                if can && resp.hovered() {
                    p.rect_filled(r, 8.0, theme::PANEL_HI);
                }
                let col = if can { theme::TEXT } else { theme::TEXT_DIM.gamma_multiply(0.35) };
                icons::paint(p, Rect::from_center_size(r.center(), vec2(18.0, 18.0)), icon, col);
                if resp.on_hover_text(if left { "Scroll left" } else { "Scroll right" }).clicked() {
                    let base = self.strip_target.unwrap_or(self.strip_offset);
                    let step = view_w * 0.8;
                    self.strip_target = Some((base + if left { -step } else { step }).clamp(0.0, max_off));
                }
            }
            // Selecting a picture slides its thumbnail to the middle of the strip, but only as far
            // as the ends allow: near the start the first thumbnail stays at the left edge, near
            // the end the last one stays at the right edge.
            if std::mem::take(&mut self.scroll_strip_to_current) {
                let x0 = self.index as f32 * (cell.x + gap);
                self.strip_target = Some((x0 + cell.x / 2.0 - view_w / 2.0).clamp(0.0, max_off));
            }
            if let Some(t) = self.strip_target {
                let k = (dt * 14.0).min(1.0);
                self.strip_offset += (t - self.strip_offset) * k;
                if (t - self.strip_offset).abs() < 0.5 {
                    self.strip_offset = t;
                    self.strip_target = None;
                }
                ui.ctx().request_repaint();
            }
            self.strip_offset = self.strip_offset.clamp(0.0, max_off);

            let mut dragged_by = 0.0;
            let out = ui
                .scope_builder(egui::UiBuilder::new().max_rect(strip), |ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt("strip")
                        .scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .horizontal_scroll_offset(self.strip_offset)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for i in 0..self.entries.len() {
                                    let resp = self.thumb_tile(ui, i, cell, false, Sense::click_and_drag(), actions);
                                    if resp.dragged() {
                                        dragged_by += resp.drag_delta().x;
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                                    } else if resp.clicked() {
                                        // Re-centre even when this picture is already selected (the strip may have been scrolled away).
                                        self.scroll_strip_to_current = true;
                                        actions.push(Action::Goto(i));
                                    }
                                }
                            });
                        })
                })
                .inner;
            if dragged_by != 0.0 {
                self.strip_target = None;
                self.strip_offset = (self.strip_offset - dragged_by).clamp(0.0, max_off);
            } else if self.strip_target.is_none() {
                self.strip_offset = out.state.clamped_offset().x;
            }
        });
    }

    fn grid_view(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let frame = egui::Frame::new().fill(theme::CANVAS).inner_margin(egui::Margin::same(16));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            self.pointer_over_viewer = false;
            if self.entries.is_empty() {
                self.welcome(ui, actions);
                return;
            }
            let size = self.settings.grid_size.round();
            let gap = 12.0;
            let tile = vec2(size, size + 24.0);
            let width = ui.available_width() - 14.0;
            let cols = (((width + gap) / (size + gap)).floor() as usize).max(1);
            self.grid_cols = cols;
            let rows = self.entries.len().div_ceil(cols);
            let row_h = tile.y + gap;
            let scroll_to = std::mem::take(&mut self.scroll_grid_to_current);
            let mut sa = egui::ScrollArea::vertical().id_salt("grid").auto_shrink([false, false]);
            if scroll_to {
                let row = self.index / cols;
                let offset = ui.ctx().data(|d| d.get_temp::<f32>(Id::unique("grid_offset"))).unwrap_or(0.0);
                let view_h = ui.available_height();
                let top = row as f32 * row_h;
                if top < offset || top + row_h > offset + view_h {
                    sa = sa.vertical_scroll_offset((top - view_h / 2.0 + row_h / 2.0).max(0.0));
                }
            }
            let used = cols as f32 * size + (cols as f32 - 1.0) * gap;
            let pad = ((width - used) / 2.0).max(0.0);
            let out = sa.show_rows(ui, row_h, rows, |ui, range| {
                ui.spacing_mut().item_spacing.y = gap;
                for row in range {
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.spacing_mut().item_spacing.x = gap;
                        for c in 0..cols {
                            let i = row * cols + c;
                            if i >= self.entries.len() {
                                break;
                            }
                            let resp = self.thumb_tile(ui, i, tile, true, Sense::click(), actions);
                            if resp.double_clicked() {
                                actions.push(Action::Goto(i));
                                actions.push(Action::SetView(self.last_view));
                            } else if resp.clicked() {
                                actions.push(Action::Goto(i));
                            }
                        }
                    });
                }
            });
            ui.ctx().data_mut(|d| d.insert_temp(Id::unique("grid_offset"), out.state.clamped_offset().y));
        });
    }

    fn welcome(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let area = ui.max_rect();
        let card = Rect::from_center_size(area.center(), vec2(480.0_f32.min(area.width() - 32.0), 340.0));
        let p = ui.painter();
        p.rect_filled(card, 18.0, theme::PANEL);
        p.rect_stroke(card, 18.0, Stroke::new(1.0, theme::BORDER), StrokeKind::Inside);
        let mark = Rect::from_center_size(pos2(card.center().x, card.top() + 72.0), vec2(80.0, 80.0));
        crate::logo::paint(ui.ctx(), p, mark, 1.0);
        p.text(pos2(card.center().x, card.top() + 136.0), Align2::CENTER_CENTER, "ImageViewer", FontId::proportional(24.0), Color32::WHITE);
        p.text(pos2(card.center().x, card.top() + 168.0), Align2::CENTER_CENTER, "Drop pictures or a folder here, or open them below.", FontId::proportional(14.0), theme::TEXT_DIM);
        let btns = Rect::from_center_size(pos2(card.center().x, card.top() + 210.0), vec2(306.0, 36.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(btns).layout(egui::Layout::left_to_right(Align::Center)), |ui| {
            if pill_button(ui, Icon::Open, "Open pictures", false, true).clicked() {
                actions.push(Action::OpenFiles);
            }
            ui.add_space(6.0);
            if pill_button(ui, Icon::Folder, "Open folder", true, false).clicked() {
                actions.push(Action::OpenFolder);
            }
        });
        let p = ui.painter();
        for (dy, line) in [
            (64.0, "JPEG · PNG · GIF · WebP · TIFF · BMP · SVG · PSD · JPEG XL · HDR · EXR"),
            (44.0, "QOI · TGA · DDS · ICO · PNM · camera RAW (DNG, CR2, NEF, ARW…) · HEIC · AVIF"),
        ] {
            p.text(pos2(card.center().x, card.bottom() - dy), Align2::CENTER_CENTER, line, FontId::proportional(12.0), theme::TEXT_DIM);
        }
    }

    fn single_view(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let frame = egui::Frame::new().fill(theme::CANVAS);
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let area = ui.max_rect();
            self.pointer_over_viewer = ui.rect_contains_pointer(area);
            if self.entries.is_empty() {
                self.welcome(ui, actions);
                return;
            }
            let view_area = if self.crop.is_some() || self.markup.is_some() {
                area.shrink2(vec2(40.0, 76.0)).translate(vec2(0.0, -24.0))
            } else {
                area.shrink(12.0)
            };
            let resp = ui.interact(area, Id::unique("viewer"), Sense::click_and_drag());
            let painter = ui.painter_at(area);

            let current = self.entries[self.index].path.clone();
            let has_shown = self.shown.as_ref().is_some_and(|s| s.path == current);

            if has_shown {
                let shown = self.shown.as_ref().unwrap();
                let img_size = vec2(shown.image.width() as f32, shown.image.height() as f32);
                let mut fit = (view_area.width() / img_size.x).min(view_area.height() / img_size.y);
                if !self.settings.upscale_small && self.crop.is_none() && self.markup.is_none() {
                    fit = fit.min(1.0);
                }
                self.last_fit = fit;
                let mut scale = self.zoom.unwrap_or(fit);

                // Ctrl + wheel / pinch zooms around the pointer, including while the
                // filmstrip is open. Over the strip itself, Ctrl + wheel resizes the strip.
                if self.crop.is_none() && resp.hovered() {
                    let zd = ui.input(|i| i.zoom_delta());
                    if (zd - 1.0).abs() > 1e-4 {
                        let new_scale = (scale * zd).clamp(0.02, 32.0);
                        if let Some(ptr) = ui.input(|i| i.pointer.hover_pos()) {
                            let center = view_area.center() + self.pan;
                            let new_center = ptr - (ptr - center) * (new_scale / scale);
                            self.pan = new_center - view_area.center();
                        }
                        scale = new_scale;
                        self.zoom = Some(scale);
                    }
                }
                let editing = self.crop.is_some() || self.markup.is_some();
                if !editing && resp.dragged_by(egui::PointerButton::Primary) {
                    self.pan += resp.drag_delta();
                }
                // Middle-drag pans in any mode.
                if resp.dragged_by(egui::PointerButton::Middle) {
                    self.pan += resp.drag_delta();
                }
                let size = img_size * scale;
                let max_pan = ((size - view_area.size()) / 2.0).max(Vec2::ZERO);
                self.pan = self.pan.clamp(-max_pan, max_pan);
                let img_rect = Rect::from_center_size(view_area.center() + self.pan, size);

                if shown.image.color().has_alpha() {
                    checkerboard(&painter, img_rect);
                }
                let tex = if shown.frames.is_empty() { shown.texture.id() } else { shown.frames[shown.frame.min(shown.frames.len() - 1)].0.id() };
                painter.image(tex, img_rect, FULL_UV, Color32::WHITE);

                // Markups sit on top of the picture until saved.
                self.paint_marks(ui, &painter, img_rect, scale);

                if !editing && (size.x > view_area.width() + 1.0 || size.y > view_area.height() + 1.0) && resp.hovered() {
                    ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
                }
                if self.crop.is_some() {
                    self.crop_overlay(ui, &resp, img_rect, scale, img_size, actions);
                } else if self.markup.is_some() {
                    let bar = self.markup_bar(ui, area, actions);
                    self.markup_interact(ui, &resp, img_rect, scale, bar);
                } else if resp.double_clicked() {
                    actions.push(if self.zoom.is_none() { Action::ZoomActual } else { Action::ZoomFit });
                }
            } else if let Some((_, err)) = self.error.as_ref().filter(|(p, _)| *p == current) {
                icons::paint(&painter, Rect::from_center_size(area.center() - vec2(0.0, 30.0), vec2(48.0, 48.0)), Icon::Image, theme::TEXT_DIM);
                painter.text(area.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, "This picture can't be shown", FontId::proportional(17.0), Color32::WHITE);
                painter.text(area.center() + vec2(0.0, 42.0), Align2::CENTER_CENTER, err, FontId::proportional(13.0), theme::TEXT_DIM);
            } else {
                if let Thumb::Ready(t) = &self.entries[self.index].thumb {
                    painter.image(t.id(), fit_rect(view_area, t.size_vec2()), FULL_UV, Color32::from_gray(210));
                }
                ui.put(Rect::from_center_size(area.center(), vec2(36.0, 36.0)), egui::Spinner::new().size(32.0).color(theme::ACCENT));
            }

            resp.context_menu(|ui| self.context_menu(ui, actions));

            if self.crop.is_none() && self.markup.is_none() {
                self.nav_buttons(ui, area, actions);
            }
        });
    }

    fn nav_buttons(&mut self, ui: &mut Ui, area: Rect, actions: &mut Vec<Action>) {
        if self.entries.len() < 2 {
            return;
        }
        let ptr = ui.input(|i| i.pointer.hover_pos());
        let n = self.entries.len();
        for (left, icon) in [(true, Icon::ChevronLeft), (false, Icon::ChevronRight)] {
            let cx = if left { area.left() + 40.0 } else { area.right() - 40.0 };
            let rect = Rect::from_center_size(pos2(cx, area.center().y), vec2(52.0, 52.0));
            let enabled = self.settings.wrap_around || if left { self.index > 0 } else { self.index + 1 < n };
            let id = Id::unique(("nav", left));
            let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
            let near = ptr.is_some_and(|p| area.contains(p) && if left { p.x < area.left() + area.width() * 0.3 } else { p.x > area.right() - area.width() * 0.3 });
            let target = if !enabled {
                0.15
            } else if resp.hovered() {
                1.0
            } else if near {
                0.8
            } else {
                0.45
            };
            let a = ui.ctx().animate_value_with_time(id.with("a"), target, 0.15);
            let p = ui.painter();
            p.circle_filled(rect.center(), 24.0, Color32::from_rgba_unmultiplied(20, 22, 28, (190.0 * a) as u8));
            p.circle_stroke(rect.center(), 24.0, Stroke::new(1.0, Color32::from_white_alpha((50.0 * a) as u8)));
            icons::paint(p, rect.shrink(16.0), icon, Color32::from_white_alpha((255.0 * a.max(0.35)) as u8));
            let resp = resp.on_hover_text(if left { "Previous (←, wheel up)" } else { "Next (→, wheel down)" });
            if resp.clicked() {
                actions.push(if left { Action::Prev } else { Action::Next });
            }
        }
    }

    fn crop_overlay(&mut self, ui: &mut Ui, resp: &egui::Response, img_rect: Rect, scale: f32, img_size: Vec2, actions: &mut Vec<Action>) {
        let Some(crop) = &mut self.crop else { return };
        let to_screen = |p: Pos2| img_rect.min + p.to_vec2() * scale;
        let to_img = |p: Pos2| {
            let v = (p - img_rect.min) / scale;
            pos2(v.x.clamp(0.0, img_size.x), v.y.clamp(0.0, img_size.y))
        };
        let ratio = crop.aspect.ratio(img_size, crop.landscape);
        let bounds = Rect::from_min_size(Pos2::ZERO, img_size);
        let sel = Rect::from_min_max(to_screen(crop.rect.min), to_screen(crop.rect.max));
        let tol = 12.0;
        let area = ui.max_rect();
        let bar = Rect::from_center_size(pos2(area.center().x, area.bottom() - 34.0), vec2(660.0_f32.min(area.width() - 20.0), 46.0));
        let over_bar = resp.interact_pointer_pos().is_some_and(|p| bar.contains(p));

        if resp.drag_started_by(egui::PointerButton::Primary) && !over_bar {
            if let Some(p) = resp.interact_pointer_pos() {
                let near_l = (p.x - sel.left()).abs() < tol;
                let near_r = (p.x - sel.right()).abs() < tol;
                let near_t = (p.y - sel.top()).abs() < tol;
                let near_b = (p.y - sel.bottom()).abs() < tol;
                let in_y = p.y > sel.top() - tol && p.y < sel.bottom() + tol;
                let in_x = p.x > sel.left() - tol && p.x < sel.right() + tol;
                let move_x = (near_l || near_r) && in_y;
                let move_y = (near_t || near_b) && in_x;
                let r = crop.rect;
                crop.drag = Some(if move_x || move_y {
                    let ax = if near_l { r.max.x } else { r.min.x };
                    let ay = if near_t { r.max.y } else { r.min.y };
                    CropDrag::Resize { anchor: pos2(ax, ay), move_x, move_y, start: r }
                } else if sel.contains(p) {
                    CropDrag::Move { grab: to_img(p), start: r }
                } else {
                    let a = to_img(p);
                    CropDrag::Resize { anchor: a, move_x: true, move_y: true, start: Rect::from_min_max(a, a) }
                });
            }
        }
        if resp.dragged_by(egui::PointerButton::Primary) {
            if let (Some(drag), Some(p)) = (crop.drag, resp.interact_pointer_pos()) {
                let m = to_img(p);
                match drag {
                    CropDrag::Move { grab, start } => {
                        let mut d = m - grab;
                        d.x = d.x.clamp(-start.min.x, img_size.x - start.max.x);
                        d.y = d.y.clamp(-start.min.y, img_size.y - start.max.y);
                        crop.rect = start.translate(d);
                    }
                    CropDrag::Resize { anchor, move_x, move_y, start } => {
                        let mut r = start;
                        if move_x {
                            r.min.x = anchor.x.min(m.x);
                            r.max.x = anchor.x.max(m.x);
                        }
                        if move_y {
                            r.min.y = anchor.y.min(m.y);
                            r.max.y = anchor.y.max(m.y);
                        }
                        if let Some(ratio) = ratio {
                            r = constrain_aspect(r, anchor, ratio, move_x, move_y, bounds);
                        }
                        crop.rect = r.intersect(bounds);
                    }
                }
            }
        }
        if resp.drag_stopped() {
            crop.drag = None;
            if crop.rect.width() < 4.0 || crop.rect.height() < 4.0 {
                crop.rect = bounds;
            }
        }
        if let Some(p) = resp.hover_pos().filter(|p| !bar.contains(*p)) {
            let l = (p.x - sel.left()).abs() < tol;
            let r = (p.x - sel.right()).abs() < tol;
            let t = (p.y - sel.top()).abs() < tol;
            let b = (p.y - sel.bottom()).abs() < tol;
            let icon = match (l, r, t, b) {
                (true, _, true, _) | (_, true, _, true) => egui::CursorIcon::ResizeNwSe,
                (true, _, _, true) | (_, true, true, _) => egui::CursorIcon::ResizeNeSw,
                (true, _, _, _) | (_, true, _, _) => egui::CursorIcon::ResizeHorizontal,
                (_, _, true, _) | (_, _, _, true) => egui::CursorIcon::ResizeVertical,
                _ if sel.contains(p) => egui::CursorIcon::Move,
                _ => egui::CursorIcon::Crosshair,
            };
            ui.ctx().set_cursor_icon(icon);
        }

        let sel = Rect::from_min_max(to_screen(crop.rect.min), to_screen(crop.rect.max));
        let p = ui.painter();
        let shade = Color32::from_black_alpha(150);
        let o = img_rect;
        p.rect_filled(Rect::from_min_max(o.min, pos2(o.max.x, sel.min.y)), 0.0, shade);
        p.rect_filled(Rect::from_min_max(pos2(o.min.x, sel.max.y), o.max), 0.0, shade);
        p.rect_filled(Rect::from_min_max(pos2(o.min.x, sel.min.y), pos2(sel.min.x, sel.max.y)), 0.0, shade);
        p.rect_filled(Rect::from_min_max(pos2(sel.max.x, sel.min.y), pos2(o.max.x, sel.max.y)), 0.0, shade);
        let thin = Stroke::new(1.0, Color32::from_white_alpha(70));
        for k in 1..3 {
            let x = sel.left() + sel.width() * k as f32 / 3.0;
            let y = sel.top() + sel.height() * k as f32 / 3.0;
            p.vline(x, sel.y_range(), thin);
            p.hline(sel.x_range(), y, thin);
        }
        p.rect_stroke(sel, 0.0, Stroke::new(1.5, Color32::WHITE), StrokeKind::Middle);
        let hl = 18.0f32.min(sel.width() / 2.0).min(sel.height() / 2.0);
        let hs = Stroke::new(4.0, Color32::WHITE);
        for (c, dx, dy) in [(sel.left_top(), 1.0, 1.0), (sel.right_top(), -1.0, 1.0), (sel.left_bottom(), 1.0, -1.0), (sel.right_bottom(), -1.0, -1.0)] {
            p.line_segment([c, c + vec2(hl * dx, 0.0)], hs);
            p.line_segment([c, c + vec2(0.0, hl * dy)], hs);
        }
        let size_text = format!("{} × {}", crop.rect.width().round() as u32, crop.rect.height().round() as u32);
        let g = p.layout_no_wrap(size_text, FontId::proportional(12.0), Color32::WHITE);
        let tag = Rect::from_min_size(sel.left_top() + vec2(8.0, 8.0), g.size() + vec2(14.0, 6.0));
        p.rect_filled(tag, 8.0, Color32::from_black_alpha(180));
        p.galley(tag.center() - g.size() / 2.0, g, Color32::WHITE);

        let mut aspect = crop.aspect;
        let landscape = crop.landscape;
        ui.painter().rect_filled(bar, 23.0, theme::PANEL);
        ui.painter().rect_stroke(bar, 23.0, Stroke::new(1.0, theme::BORDER), StrokeKind::Inside);
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(12.0, 6.0))).layout(egui::Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            // Turn the crop between portrait and landscape (X).
            let turn_tip = if landscape { "Switch the crop to portrait (X)" } else { "Switch the crop to landscape (X)" };
            if icon_button_sized(ui, if landscape { Icon::CropLandscape } else { Icon::CropPortrait }, turn_tip, true, false, 32.0).clicked() {
                actions.push(Action::TurnCrop);
            }
            separator(ui);
            for a in CropAspect::ALL {
                if ui.selectable_label(aspect == a, a.label(landscape)).clicked() {
                    aspect = a;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if pill_button(ui, Icon::Check, "Apply", false, true).on_hover_text("Apply crop (Enter)").clicked() {
                    actions.push(Action::ApplyCrop);
                }
                if pill_button(ui, Icon::Close, "Cancel", false, false).on_hover_text("Cancel (Esc)").clicked() {
                    actions.push(Action::CancelCrop);
                }
            });
        });
        let crop = self.crop.as_mut().unwrap();
        if aspect != crop.aspect {
            crop.aspect = aspect;
            // A preset picks the largest box of that shape that fits, centred on the selection.
            if let Some(r) = aspect.ratio(img_size, crop.landscape) {
                crop.rect = super::fit_crop(bounds, crop.rect.center(), r);
            }
        }
    }

    pub(super) fn draw_toasts(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        for t in &mut self.toasts {
            if t.until.is_nan() {
                t.until = now + if t.warn { 4.5 } else { 2.4 };
            }
        }
        self.toasts.retain(|t| t.until > now);
        if self.toasts.is_empty() {
            return;
        }
        let screen = ctx.content_rect();
        let strip = if self.view == ViewMode::Filmstrip && !self.fullscreen && self.slideshow.is_none() {
            FILMSTRIP_BASE * self.settings.strip_scale
        } else {
            0.0
        };
        let mut y = screen.bottom() - if self.fullscreen || self.slideshow.is_some() { 100.0 } else { 54.0 } - strip;
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("toasts")));
        for t in self.toasts.iter().rev().take(3) {
            let g = painter.layout_no_wrap(t.text.clone(), FontId::proportional(13.5), Color32::WHITE);
            let r = Rect::from_center_size(pos2(screen.center().x, y - 18.0), g.size() + vec2(32.0, 16.0));
            painter.rect_filled(r, 18.0, Color32::from_rgba_unmultiplied(30, 34, 42, 240));
            painter.rect_stroke(r, 18.0, Stroke::new(1.0, if t.warn { theme::WARN } else { theme::BORDER }), StrokeKind::Inside);
            painter.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
            y -= r.height() + 8.0;
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }

    fn drop_overlay(&self, ctx: &egui::Context) {
        if ctx.input(|i| i.raw.hovered_files.is_empty()) {
            return;
        }
        let screen = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("drop")));
        p.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(15, 25, 45, 200));
        let r = screen.shrink(24.0);
        p.rect_stroke(r, 18.0, Stroke::new(2.0, theme::ACCENT), StrokeKind::Inside);
        p.text(r.center(), Align2::CENTER_CENTER, "Drop to open", FontId::proportional(26.0), Color32::WHITE);
    }
}

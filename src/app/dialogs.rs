//! Pop-up windows. Every one opens in the middle of the app, shades what's behind it
//! until it is closed, carries the app logo beside its title, and is only as wide as
//! its own content needs (long text wraps at a comfortable width for that window).

use egui::{Color32, FontId, Id, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::draw::pill_button;
use super::{AfterSave, Dialog, ImageViewer, SaveAsState, SaveChoice};
use crate::icons::Icon;
use crate::{loader, theme};

const TITLE_SIZE: f32 = 18.0;
/// The logo is drawn a little taller than the title's capital letters, like an app badge.
const LOGO_SIZE: f32 = 26.0;
const BUTTON_FONT: f32 = 13.5;
const BUTTON_GAP: f32 = 8.0;

/// Logo + title on one line. Returns where the divider under it goes.
fn header(ui: &mut Ui, text: &str) -> f32 {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (rect, _) = ui.allocate_exact_size(vec2(LOGO_SIZE, LOGO_SIZE), Sense::hover());
        crate::logo::paint(ui.ctx(), ui.painter(), rect, 1.0);
        ui.label(RichText::new(text).size(TITLE_SIZE).strong().color(Color32::WHITE));
    });
    let y = ui.cursor().top() + 4.0;
    ui.add_space(14.0);
    y
}

fn dim(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(theme::TEXT_DIM)
}

fn section(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).strong().color(theme::TEXT));
}

fn key_value_grid(ui: &mut Ui, id: &str, rows: &[(String, String)]) {
    egui::Grid::new(id).num_columns(2).spacing(vec2(18.0, 5.0)).striped(true).show(ui, |ui| {
        for (k, v) in rows {
            if crate::meta::blank_detail(v) {
                continue;
            }
            ui.label(dim(k.as_str()));
            ui.add(egui::Label::new(RichText::new(v.as_str()).color(theme::TEXT)).wrap());
            ui.end_row();
        }
    });
}

/// A button in a dialog's bottom row.
struct Btn<'a> {
    icon: Option<Icon>,
    label: &'a str,
    primary: bool,
    tip: Option<&'a str>,
}

impl<'a> Btn<'a> {
    fn primary(icon: Icon, label: &'a str) -> Self {
        Self { icon: Some(icon), label, primary: true, tip: None }
    }
    fn secondary(icon: Icon, label: &'a str) -> Self {
        Self { icon: Some(icon), label, primary: false, tip: None }
    }
    fn plain(label: &'a str) -> Self {
        Self { icon: None, label, primary: false, tip: None }
    }
    fn tip(mut self, tip: &'a str) -> Self {
        self.tip = Some(tip);
        self
    }
}

fn text_width(ui: &Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(BUTTON_FONT), Color32::WHITE).size().x
}

fn btn_width(ui: &Ui, b: &Btn) -> f32 {
    text_width(ui, b.label) + if b.icon.is_some() { 46.0 } else { 32.0 }
}

/// A text-only pill (e.g. "Cancel"), matching the look of the icon pills.
fn text_button(ui: &mut Ui, label: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(BUTTON_FONT), Color32::WHITE);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 32.0, 32.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 16.0, theme::PANEL_HI);
    }
    p.rect_stroke(rect, 16.0, Stroke::new(1.0, theme::BORDER), StrokeKind::Inside);
    let fg = if resp.hovered() { Color32::WHITE } else { theme::TEXT };
    p.galley_with_override_text_color(rect.center() - galley.size() / 2.0, galley, fg);
    resp
}

fn draw_btn(ui: &mut Ui, b: &Btn) -> bool {
    let resp = match b.icon {
        Some(icon) => pill_button(ui, icon, b.label, false, b.primary),
        None => text_button(ui, b.label),
    };
    let resp = match b.tip {
        Some(t) => resp.on_hover_text(t),
        None => resp,
    };
    resp.clicked()
}

/// Which bottom-row button was clicked.
#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Left(usize),
    Right(usize),
}

/// The bottom row: action buttons on the left, Cancel / Close on the right. The row is
/// exactly as wide as the dialog's content (or its own buttons, if those are wider), so
/// it never stretches a window.
fn button_row(ui: &mut Ui, left: &[Btn], right: &[Btn]) -> Option<Pick> {
    ui.add_space(16.0);
    let group = |bs: &[Btn]| -> f32 {
        let w: f32 = bs.iter().map(|b| btn_width(ui, b)).sum();
        w + BUTTON_GAP * (bs.len().saturating_sub(1)) as f32
    };
    let lw = group(left);
    let rw = group(right);
    let min_gap = if !left.is_empty() && !right.is_empty() { 28.0 } else { 0.0 };
    let row_w = (lw + rw + min_gap).max(ui.min_rect().width());
    let mut pick = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = BUTTON_GAP;
        for (i, b) in left.iter().enumerate() {
            if draw_btn(ui, b) {
                pick = Some(Pick::Left(i));
            }
        }
        let used = if left.is_empty() { 0.0 } else { lw + BUTTON_GAP };
        let gap = (row_w - used - rw).max(0.0);
        ui.add_space(gap);
        for (i, b) in right.iter().enumerate() {
            if draw_btn(ui, b) {
                pick = Some(Pick::Right(i));
            }
        }
    });
    pick
}

/// What the person chose in a dialog; applied after it is drawn.
enum Outcome {
    None,
    Close,
    SaveDefault(Option<AfterSave>),
    OpenSaveAs(Option<AfterSave>),
    Discard(AfterSave),
    SaveTo(std::path::PathBuf, Option<AfterSave>, bool),
    KeepBoth(std::path::PathBuf, Option<AfterSave>),
    PickFolder(String, Option<AfterSave>),
    SaveYes,
    DeleteYes(std::path::PathBuf),
}

impl ImageViewer {
    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.take() else { return };
        let mut keep = true;
        let mut outcome = Outcome::None;
        let file_name = self.shown.as_ref().map(|s| loader::file_name(&s.path)).unwrap_or_default();
        let working_dir = self.working_dir();
        let original = self.shown.as_ref().map(|s| s.path.clone());
        let mut dialog = dialog;

        // Each kind of window remembers its own size, so opening one never briefly takes
        // the size of another.
        let kind = match &dialog {
            Dialog::Unsaved(_) => "unsaved",
            Dialog::SaveAs(_) => "saveas",
            Dialog::ConfirmOverwrite { .. } => "overwrite",
            Dialog::ConfirmSave => "confirmsave",
            Dialog::ConfirmDelete { .. } => "confirmdelete",
            Dialog::Details(_) => "details",
            Dialog::Prefs => "prefs",
            Dialog::About => "about",
            Dialog::Shortcuts => "shortcuts",
        };
        let max_h = ctx.content_rect().height() * 0.62;

        let frame = egui::Frame::new()
            .fill(theme::PANEL)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(14)
            .inner_margin(egui::Margin::symmetric(22, 18))
            .shadow(ctx.global_style().visuals.popup_shadow);
        let modal = egui::Modal::new(Id::unique(("dialog", kind))).frame(frame).backdrop_color(Color32::from_black_alpha(150)).show(ctx, |ui| {
            let rule_y: Option<f32>;
            match &mut dialog {
                Dialog::Unsaved(after) => {
                    ui.set_max_width(400.0);
                    rule_y = Some(header(ui, "Save your edits first?"));
                    ui.add(egui::Label::new(dim(format!("\"{file_name}\" has edits that haven't been saved. Save them or discard them before moving on."))).wrap());
                    let left = [
                        Btn::primary(Icon::Save, "Save copy").tip("Saves as a new file ending in -iv; your original stays untouched"),
                        Btn::secondary(Icon::Save, "Save as…"),
                        Btn::secondary(Icon::Trash, "Discard").tip("Throw the edits away"),
                    ];
                    match button_row(ui, &left, &[Btn::plain("Cancel")]) {
                        Some(Pick::Left(0)) => outcome = Outcome::SaveDefault(Some(after.clone())),
                        Some(Pick::Left(1)) => outcome = Outcome::OpenSaveAs(Some(after.clone())),
                        Some(Pick::Left(_)) => outcome = Outcome::Discard(after.clone()),
                        Some(Pick::Right(_)) => outcome = Outcome::Close,
                        None => {}
                    }
                }
                Dialog::SaveAs(state) => {
                    ui.set_max_width(460.0);
                    rule_y = Some(header(ui, "Save as"));
                    let dir = working_dir.clone().map(|d| d.display().to_string()).unwrap_or_default();
                    let SaveAsState { name, choice, after, error } = state;
                    ui.radio_value(choice, SaveChoice::Here, RichText::new("Save a copy in the same folder").strong());
                    ui.indent("here", |ui| {
                        ui.add_enabled_ui(*choice == SaveChoice::Here, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(dim("File name"));
                                ui.add(egui::TextEdit::singleline(name).desired_width(280.0));
                            });
                            ui.add(egui::Label::new(RichText::new(dir.clone()).size(11.5).color(theme::TEXT_DIM)).wrap());
                        });
                    });
                    ui.add_space(6.0);
                    let can_overwrite = original.as_ref().is_some_and(|p| loader::can_save_as_is(p));
                    ui.add_enabled_ui(can_overwrite, |ui| {
                        ui.radio_value(choice, SaveChoice::Original, RichText::new(format!("Overwrite the original \"{file_name}\"")).strong());
                    });
                    if !can_overwrite {
                        ui.indent("orig", |ui| {
                            ui.add(egui::Label::new(RichText::new("This file type can't be written, so the original can't be overwritten.").size(11.5).color(theme::TEXT_DIM)).wrap())
                        });
                    }
                    ui.add_space(6.0);
                    ui.radio_value(choice, SaveChoice::Elsewhere, RichText::new("Choose another folder and name…").strong());
                    if let Some(e) = error {
                        ui.add_space(6.0);
                        ui.add(egui::Label::new(RichText::new(e.as_str()).color(theme::WARN)).wrap());
                    }
                    let label = if *choice == SaveChoice::Elsewhere { "Choose…" } else { "Save" };
                    match button_row(ui, &[Btn::primary(Icon::Save, label)], &[Btn::plain("Cancel")]) {
                        Some(Pick::Left(_)) => match *choice {
                            SaveChoice::Here => {
                                let n = name.trim().to_string();
                                let ok_ext = std::path::Path::new(&n).extension().is_some_and(|_| loader::can_save_as_is(std::path::Path::new(&n)));
                                if n.is_empty() || n.contains(['/', '\\']) {
                                    *error = Some("Please type a file name.".into());
                                } else if !ok_ext {
                                    *error = Some("End the name with .png, .jpg, .webp, .bmp, .tif, .gif, .tga or .qoi".into());
                                } else if let Some(d) = &working_dir {
                                    outcome = Outcome::SaveTo(d.join(n), after.clone(), false);
                                }
                            }
                            SaveChoice::Original => {
                                if let Some(p) = &original {
                                    outcome = Outcome::SaveTo(p.clone(), after.clone(), false);
                                }
                            }
                            SaveChoice::Elsewhere => outcome = Outcome::PickFolder(name.clone(), after.clone()),
                        },
                        Some(Pick::Right(_)) => outcome = Outcome::Close,
                        None => {}
                    }
                }
                Dialog::ConfirmOverwrite { target, after } => {
                    ui.set_max_width(380.0);
                    let is_original = original.as_ref() == Some(target);
                    rule_y = Some(header(ui, if is_original { "Overwrite the original?" } else { "Replace the existing file?" }));
                    let name = loader::file_name(target);
                    let text = if is_original {
                        format!("\"{name}\" will be replaced by the edited picture. This can't be undone.")
                    } else {
                        format!("A file named \"{name}\" already exists in this folder. Replace it, or keep both by saving under a new name?")
                    };
                    ui.add(egui::Label::new(dim(text)).wrap());
                    let mut left = vec![Btn::primary(Icon::Check, if is_original { "Overwrite" } else { "Replace" })];
                    if !is_original {
                        left.push(Btn::secondary(Icon::Save, "Keep both"));
                    }
                    match button_row(ui, &left, &[Btn::plain("Cancel")]) {
                        Some(Pick::Left(0)) => outcome = Outcome::SaveTo(target.clone(), after.clone(), true),
                        Some(Pick::Left(_)) => outcome = Outcome::KeepBoth(target.clone(), after.clone()),
                        Some(Pick::Right(_)) => outcome = Outcome::Close,
                        None => {}
                    }
                }
                Dialog::ConfirmSave => {
                    ui.set_max_width(400.0);
                    rule_y = Some(header(ui, "Save the edited image?"));
                    let copy = self.default_save_path().map(|p| loader::file_name(&p)).unwrap_or_else(|| "a new file".into());
                    ui.add(egui::Label::new(dim(format!("A copy will be saved as \"{copy}\" in the same folder. The original is left as it is."))).wrap());
                    match button_row(ui, &[Btn::primary(Icon::Check, "Yes")], &[Btn::plain("No")]) {
                        Some(Pick::Left(_)) => outcome = Outcome::SaveYes,
                        Some(Pick::Right(_)) => outcome = Outcome::Close,
                        None => {}
                    }
                }
                Dialog::ConfirmDelete { path } => {
                    ui.set_max_width(400.0);
                    rule_y = Some(header(ui, "Delete this picture?"));
                    let name = loader::file_name(path);
                    let edits = self.is_modified() && self.shown.as_ref().is_some_and(|s| s.path == *path);
                    let text = if edits {
                        format!("\"{name}\" will be removed from its folder, and the edits on screen will be lost. This can't be undone.")
                    } else {
                        format!("\"{name}\" will be removed from its folder. This can't be undone.")
                    };
                    ui.add(egui::Label::new(dim(text)).wrap());
                    match button_row(ui, &[Btn::primary(Icon::Trash, "Yes")], &[Btn::plain("No")]) {
                        Some(Pick::Left(_)) => outcome = Outcome::DeleteYes(path.clone()),
                        Some(Pick::Right(_)) => outcome = Outcome::Close,
                        None => {}
                    }
                }
                Dialog::Details(d) => {
                    ui.set_max_width(560.0);
                    rule_y = Some(header(ui, "Image details"));
                    egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                        key_value_grid(ui, "summary", &d.summary);
                        ui.add_space(12.0);
                        section(ui, "Camera (EXIF)");
                        ui.add_space(2.0);
                        if d.camera.is_empty() {
                            ui.label(dim("No camera information is stored in this file."));
                        } else {
                            key_value_grid(ui, "camera", &d.camera);
                        }
                        if !d.all_exif.is_empty() {
                            ui.add_space(8.0);
                            egui::CollapsingHeader::new(format!("All EXIF fields ({})", d.all_exif.len())).show(ui, |ui| {
                                key_value_grid(ui, "allexif", &d.all_exif);
                            });
                        }
                    });
                    if button_row(ui, &[], &[Btn::primary(Icon::Close, "Close")]).is_some() {
                        outcome = Outcome::Close;
                    }
                }
                Dialog::Prefs => {
                    ui.set_max_width(460.0);
                    rule_y = Some(header(ui, "Preferences"));
                    section(ui, "Viewing");
                    ui.checkbox(&mut self.settings.upscale_small, "Enlarge small pictures to fill the window");
                    ui.checkbox(&mut self.settings.wrap_around, "After the last picture, start again from the first");
                    ui.add_space(12.0);
                    section(ui, "Edit in");
                    ui.label(dim("The editor used by the E key (★ in the Edit in menu).").size(12.5));
                    let all = self.all_editors();
                    let mut pref = self.settings.preferred_editor.clone();
                    let mut remove = None;
                    for e in &all {
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut pref, Some(e.name.clone()), e.name.as_str()).on_hover_text(&e.command);
                            if let Some(ci) = self.settings.custom_editors.iter().position(|c| c == e) {
                                if ui.small_button("Remove").clicked() {
                                    remove = Some(ci);
                                }
                            }
                        });
                    }
                    self.settings.preferred_editor = pref;
                    if let Some(i) = remove {
                        self.settings.custom_editors.remove(i);
                    }
                    ui.add_space(4.0);
                    if ui.button("Add a program…").clicked() {
                        if let Some(e) = self.pick_editor_program() {
                            self.settings.preferred_editor = Some(e.name);
                        }
                    }
                    if button_row(ui, &[], &[Btn::primary(Icon::Check, "Done")]).is_some() {
                        outcome = Outcome::Close;
                    }
                }
                Dialog::About => {
                    ui.set_max_width(420.0);
                    rule_y = Some(header(ui, "About ImageViewer"));
                    ui.label(RichText::new(format!("Version {} (alpha)", env!("CARGO_PKG_VERSION"))).strong());
                    ui.label("A fast, simple picture viewer for Windows and Linux.");
                    ui.add_space(8.0);
                    ui.label(dim("Opens these file types:"));
                    let exts = loader::all_extensions().iter().map(|e| e.to_uppercase()).collect::<Vec<_>>().join(", ");
                    ui.add(egui::Label::new(RichText::new(exts).size(12.0).color(theme::TEXT_DIM)).wrap());
                    if button_row(ui, &[], &[Btn::primary(Icon::Close, "Close")]).is_some() {
                        outcome = Outcome::Close;
                    }
                }
                Dialog::Shortcuts => {
                    ui.set_max_width(520.0);
                    rule_y = Some(header(ui, "Keyboard shortcuts"));
                    egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                        egui::Grid::new("keys").num_columns(2).spacing(vec2(24.0, 6.0)).striped(true).show(ui, |ui| {
                            for (k, d) in [
                                ("← / →, mouse wheel", "Previous / next picture"),
                                ("Home / End", "First / last picture"),
                                ("Ctrl + wheel, + / −", "Zoom the picture"),
                                ("Ctrl+wheel over the filmstrip", "Resize the filmstrip"),
                                ("Ctrl+↑ / ↓", "Resize grid or filmstrip thumbnails"),
                                ("0 / 1, double-click", "Fit to window / actual size"),
                                ("R / Shift+R, H", "Rotate right / left, flip"),
                                ("C, Enter, Esc", "Crop, apply, cancel"),
                                ("X (while cropping)", "Switch the crop between portrait and landscape"),
                                ("M", "Markup bar"),
                                ("Enter / Delete (markup)", "Hide handles / remove selected markup"),
                                ("Ctrl+Z", "Undo"),
                                ("Ctrl+S / Ctrl+Shift+S", "Save a copy (asks first) / save as"),
                                ("I", "Image details"),
                                ("E, right-click", "Edit in your photo editor"),
                                ("G / F", "Grid view / filmstrip view"),
                                ("F5", "Slideshow (Esc or right-click to leave)"),
                                ("F11", "Full screen"),
                                ("Ctrl+O / Ctrl+Shift+O", "Open pictures / folder"),
                            ] {
                                ui.label(RichText::new(k).strong());
                                ui.label(dim(d));
                                ui.end_row();
                            }
                        });
                    });
                    if button_row(ui, &[], &[Btn::primary(Icon::Close, "Close")]).is_some() {
                        outcome = Outcome::Close;
                    }
                }
            }
            // A thin divider under the title, exactly as wide as the window's content.
            if let Some(y) = rule_y {
                let r = ui.min_rect();
                ui.painter().line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(1.0, theme::BORDER));
            }
        });
        // Esc or a click on the shade closes informational windows; questions need an answer.
        if modal.should_close() && matches!(outcome, Outcome::None) {
            outcome = Outcome::Close;
        }

        match outcome {
            Outcome::None => {}
            Outcome::Close => keep = false,
            Outcome::SaveDefault(after) => {
                keep = false;
                self.save_default(after);
            }
            Outcome::OpenSaveAs(after) => {
                keep = false;
                self.open_save_as(after);
            }
            Outcome::Discard(after) => {
                keep = false;
                self.discard_edits();
                self.run_after(after);
            }
            Outcome::SaveTo(target, after, confirmed) => {
                keep = false;
                self.save_to(target, after, confirmed);
            }
            Outcome::KeepBoth(target, after) => {
                keep = false;
                let p = Self::keep_both_path(&target);
                self.save_to(p, after, false);
            }
            Outcome::SaveYes => {
                keep = false;
                self.save_default(None);
            }
            Outcome::DeleteYes(path) => {
                keep = false;
                self.delete_file(path);
            }
            Outcome::PickFolder(name, after) => {
                let mut d = rfd::FileDialog::new().set_title("Save picture as").set_file_name(&name);
                if let Some(dir) = &working_dir {
                    d = d.set_directory(dir);
                }
                for (label, exts) in loader::SAVE_FORMATS {
                    d = d.add_filter(*label, exts);
                }
                if let Some(mut target) = d.save_file() {
                    if target.extension().is_none() {
                        target.set_extension("png");
                    }
                    if loader::can_save_as_is(&target) {
                        keep = false;
                        self.save_to(target, after, false);
                    } else if let Dialog::SaveAs(s) = &mut dialog {
                        s.error = Some("That file type can't be written. Pick PNG, JPEG, WebP, BMP, TIFF, GIF, TGA or QOI.".into());
                    }
                }
            }
        }
        // Keep the dialog unless something closed it or opened another one.
        if keep && self.dialog.is_none() {
            self.dialog = Some(dialog);
        }
    }
}

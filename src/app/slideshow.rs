//! Full-screen slideshow with transitions, optional slow zoom, and controls that
//! appear when the mouse moves and hide (with the cursor) when it rests.
//!
//! The window resizes when fullscreen starts and stops. A splash covers that
//! resize, then the first picture fades in; leaving fades back to the viewer.

use egui::{Align, Align2, Color32, FontId, Id, Key, LayerId, Order, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::draw::{FULL_UV, icon_button};
use super::{Action, ImageViewer, Slideshow, Transition};
use crate::icons::Icon;
use crate::theme;

const TRANSITION_SECS: f64 = 0.8;
const HIDE_AFTER: f64 = 2.5;
const SPEEDS: [f32; 7] = [2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 20.0];

/// How long the viewer takes to fade into the splash.
const SPLASH_FADE_IN: f64 = 0.45;
/// How long the "Starting slideshow…" message stays up after that fade, before the picture
/// may appear. The window switches to full screen behind it during this time.
const SPLASH_HOLD: f64 = 1.15;
const REVEAL_SECS: f64 = 0.6;
const FADE_OUT_SECS: f64 = 0.45;
const COVER_HOLD: f64 = 0.30;
const COVER_FADE: f64 = 0.45;
/// Frames the window size must stay still before we treat fullscreen as finished.
const STABLE_FRAMES: u8 = 5;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ShowPhase {
    /// Dim the viewer, then hold a steady message while fullscreen settles.
    Splash { since: Option<f64> },
    /// Lift the cover and show the first picture.
    Reveal { since: f64 },
    Playing,
    /// Fade the picture away before the window returns to the viewer.
    FadeOut { since: f64 },
    /// Solid cover while the window size settles, then fade it to reveal the viewer.
    Cover { since: f64, fade: Option<f64> },
}

impl ImageViewer {
    pub(super) fn start_slideshow_now(&mut self) {
        if self.entries.is_empty() {
            return;
        }
        self.markup = None;
        self.crop = None;
        self.dialog = None;
        // Screenshot runs capture the picture itself, not the splash.
        let testing = self.screenshot.is_some();
        self.slideshow = Some(Slideshow {
            prev_fullscreen: self.fullscreen,
            playing: true,
            shown_at: 0.0,
            trans_start: -10.0,
            prev: None,
            current: None,
            last_motion: f64::NAN,
            last_ptr: None,
            phase: if testing { ShowPhase::Playing } else { ShowPhase::Splash { since: None } },
            went_fullscreen: false,
            restore_sent: false,
            last_screen: Vec2::ZERO,
            stable_frames: 0,
            hold_splash: false,
        });
    }

    /// The viewer is still drawn, with a cover on top, while the splash fades in and while we return.
    pub(super) fn slideshow_viewer_under(&self, now: f64) -> bool {
        match self.slideshow.as_ref().map(|s| s.phase) {
            Some(ShowPhase::Splash { since: None }) => true,
            Some(ShowPhase::Splash { since: Some(t) }) => now - t < SPLASH_FADE_IN,
            Some(ShowPhase::Cover { .. }) => true,
            _ => false,
        }
    }

    pub(super) fn stop_slideshow(&mut self, ctx: &egui::Context) {
        if self.screenshot.is_some() {
            self.finish_slideshow(ctx);
            return;
        }
        let now = ctx.input(|i| i.time);
        let Some(ss) = &mut self.slideshow else { return };
        match ss.phase {
            ShowPhase::FadeOut { .. } | ShowPhase::Cover { .. } => {}
            ShowPhase::Splash { .. } => ss.phase = ShowPhase::Cover { since: now, fade: None },
            ShowPhase::Reveal { .. } | ShowPhase::Playing => ss.phase = ShowPhase::FadeOut { since: now },
        }
    }

    fn finish_slideshow(&mut self, ctx: &egui::Context) {
        if let Some(ss) = self.slideshow.take() {
            if !ss.restore_sent {
                self.fill_screen(ctx, ss.prev_fullscreen);
            }
            ctx.set_cursor_icon(egui::CursorIcon::Default);
            self.scroll_strip_to_current = true;
            self.scroll_grid_to_current = true;
        }
    }

    /// Move to the next picture, keeping the current one for the transition.
    fn slide_step(&mut self, delta: i64) {
        let n = self.entries.len() as i64;
        if n < 2 {
            return;
        }
        let prev = self.shown.as_ref().map(|s| (s.texture.clone(), vec2(s.image.width() as f32, s.image.height() as f32)));
        if let Some(ss) = &mut self.slideshow {
            if prev.is_some() {
                ss.prev = prev;
            }
        }
        let i = (self.index as i64 + delta).rem_euclid(n) as usize;
        self.select(i);
    }

    fn current_slide(&self) -> Option<(egui::TextureId, Vec2)> {
        let shown = self.shown.as_ref()?;
        if Some(shown.path.as_path()) != self.current_path() {
            return None;
        }
        let size = vec2(shown.image.width() as f32, shown.image.height() as f32);
        let tex = if shown.frames.is_empty() {
            shown.texture.id()
        } else {
            shown.frames[shown.frame.min(shown.frames.len() - 1)].0.id()
        };
        Some((tex, size))
    }

    fn slide_failed(&self) -> bool {
        match (&self.error, self.current_path()) {
            (Some((path, _)), Some(current)) => path.as_path() == current,
            _ => false,
        }
    }

    pub(super) fn slideshow_ui(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let screen = ctx.viewport_rect();
        ctx.set_cursor_icon(egui::CursorIcon::Default);

        let go_full_now = {
            let testing = self.screenshot.is_some();
            let ss = self.slideshow.as_mut().unwrap();
            let go = testing && !ss.went_fullscreen;
            if go {
                ss.went_fullscreen = true;
            }
            go
        };
        if go_full_now {
            self.fill_screen(&ctx, true);
        }
        {
            let ss = self.slideshow.as_mut().unwrap();
            note_screen(ss, screen.size());
            if let ShowPhase::Splash { since: None } = ss.phase {
                ss.phase = ShowPhase::Splash { since: Some(now) };
            }
        }

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            actions.push(Action::StopSlideshow);
        }

        let phase = self.slideshow.as_ref().unwrap().phase;
        if !matches!(phase, ShowPhase::Playing) {
            ctx.request_repaint();
            // Right-click leaves during the splash and the fades, same as during playback.
            if ctx.input(|i| i.pointer.secondary_clicked()) {
                actions.push(Action::StopSlideshow);
            }
        }
        match phase {
            ShowPhase::Splash { since } => self.paint_splash(&ctx, ui, screen, now, since.unwrap_or(now), actions),
            ShowPhase::Reveal { since } => self.paint_reveal(&ctx, ui, screen, now, since),
            ShowPhase::FadeOut { since } => self.paint_fade_out(&ctx, ui, screen, now, since),
            ShowPhase::Cover { since, fade } => self.paint_cover(&ctx, screen, now, since, fade),
            ShowPhase::Playing => self.paint_playing(ui, &ctx, screen, now, actions),
        }
    }

    fn paint_splash(&mut self, ctx: &egui::Context, ui: &Ui, screen: Rect, now: f64, since: f64, actions: &mut Vec<Action>) {
        let elapsed = now - since;
        let cover = (elapsed / SPLASH_FADE_IN).clamp(0.0, 1.0) as f32;
        let overlay = cover < 1.0;
        let arrived = self.current_slide().is_some();
        let failed = self.slide_failed();

        let begin_fullscreen = {
            let ss = self.slideshow.as_mut().unwrap();
            if cover >= 1.0 && !ss.went_fullscreen {
                ss.went_fullscreen = true;
                ss.stable_frames = 0;
                ss.last_screen = Vec2::splat(-1.0);
                true
            } else {
                false
            }
        };
        if begin_fullscreen {
            self.fill_screen(ctx, true);
        }

        let (settled, hold_done) = {
            let ss = self.slideshow.as_ref().unwrap();
            let settled = ss.went_fullscreen && (ss.stable_frames >= STABLE_FRAMES || elapsed > 4.0);
            (settled, elapsed >= SPLASH_FADE_IN + SPLASH_HOLD)
        };
        let held = self.slideshow.as_ref().is_some_and(|s| s.hold_splash);
        if !held && hold_done && settled && (arrived || failed || elapsed > 8.0) {
            if let Some(ss) = &mut self.slideshow {
                ss.phase = ShowPhase::Reveal { since: now };
            }
        }

        // The message fades in once and then stays still (no pulsing); a thin bar fills
        // smoothly while the window settles into full screen.
        let progress = (elapsed / (SPLASH_FADE_IN + SPLASH_HOLD)).clamp(0.0, 1.0) as f32;
        let alpha = if overlay { cover } else { 1.0 };
        paint_on(ctx, ui, screen, overlay, |p| {
            if overlay {
                p.rect_filled(screen, 0.0, Color32::from_black_alpha((cover * 255.0) as u8));
            } else {
                p.rect_filled(screen, 0.0, Color32::BLACK);
            }
            starting_message(ctx, p, screen, alpha, alpha, progress);
        });
        if overlay {
            // Block clicks from reaching the viewer underneath. Right-click is already
            // handled for every non-playing phase in `slideshow_ui`.
            let _ = eat_pointer(ctx, screen);
        }
        let _ = actions;
    }

    fn paint_reveal(&mut self, ctx: &egui::Context, ui: &Ui, screen: Rect, now: f64, since: f64) {
        let ease = smooth(((now - since) / REVEAL_SECS) as f32);
        let slide = self.current_slide();
        paint_on(ctx, ui, screen, false, |p| {
            p.rect_filled(screen, 0.0, Color32::BLACK);
            if let Some((tex, size)) = slide {
                p.image(tex, fit_rect(screen, size), FULL_UV, tint(1.0));
            }
            p.rect_filled(screen, 0.0, Color32::from_black_alpha(((1.0 - ease) * 255.0) as u8));
            starting_message(ctx, p, screen, 1.0 - ease, 1.0 - ease, 1.0);
        });
        if ease >= 1.0 {
            let path = self.current_path().map(|p| p.to_path_buf());
            if let Some(ss) = &mut self.slideshow {
                ss.phase = ShowPhase::Playing;
                ss.shown_at = now;
                ss.trans_start = -10.0;
                ss.prev = None;
                ss.current = path;
            }
        }
    }

    fn paint_fade_out(&mut self, ctx: &egui::Context, ui: &Ui, screen: Rect, now: f64, since: f64) {
        let ease = smooth(((now - since) / FADE_OUT_SECS) as f32);
        let slide = self.current_slide().or_else(|| {
            self.slideshow.as_ref().and_then(|ss| ss.prev.as_ref().map(|(tex, size)| (tex.id(), *size)))
        });
        paint_on(ctx, ui, screen, false, |p| {
            p.rect_filled(screen, 0.0, Color32::BLACK);
            if let Some((tex, size)) = slide {
                p.image(tex, fit_rect(screen, size), FULL_UV, tint(1.0));
            }
            p.rect_filled(screen, 0.0, with_alpha(theme::BG, ease));
        });
        if ease >= 1.0 {
            if let Some(ss) = &mut self.slideshow {
                ss.phase = ShowPhase::Cover { since: now, fade: None };
            }
        }
    }

    fn paint_cover(&mut self, ctx: &egui::Context, screen: Rect, now: f64, since: f64, mut fade: Option<f64>) {
        let restore = {
            let ss = self.slideshow.as_mut().unwrap();
            if !ss.restore_sent {
                ss.restore_sent = true;
                ss.stable_frames = 0;
                ss.last_screen = Vec2::splat(-1.0);
                Some(ss.prev_fullscreen)
            } else {
                None
            }
        };
        if let Some(prev) = restore {
            self.fill_screen(ctx, prev);
        }

        let start_fade = {
            let ss = self.slideshow.as_ref().unwrap();
            fade.is_none() && (ss.stable_frames >= STABLE_FRAMES || now - since > 4.0) && now - since >= COVER_HOLD
        };
        if start_fade {
            fade = Some(now);
        }
        if let Some(ss) = &mut self.slideshow {
            ss.phase = ShowPhase::Cover { since, fade };
        }

        let alpha = match fade {
            None => 1.0,
            Some(t) => 1.0 - ((now - t) / COVER_FADE).clamp(0.0, 1.0) as f32,
        };
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("slideshow-cover")));
        painter.rect_filled(screen, 0.0, with_alpha(theme::BG, alpha));
        let _ = eat_pointer(ctx, screen);
        if alpha <= 0.02 {
            self.finish_slideshow(ctx);
        }
    }

    fn paint_playing(&mut self, ui: &mut Ui, ctx: &egui::Context, screen: Rect, now: f64, actions: &mut Vec<Action>) {
        // Keyboard: Space pauses, arrows step. Esc is handled for every phase.
        let (space, left, right) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::Space),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowRight),
            )
        });

        // Pointer activity shows the controls.
        let ptr = ctx.input(|i| i.pointer.hover_pos());
        let any_press = ctx.input(|i| i.pointer.any_pressed() || i.raw_scroll_delta_nonzero());
        {
            let ss = self.slideshow.as_mut().unwrap();
            if ss.last_motion.is_nan() {
                ss.last_motion = now;
            }
            if ptr != ss.last_ptr || any_press {
                if ss.last_ptr.is_some() || any_press {
                    ss.last_motion = now;
                }
                ss.last_ptr = ptr;
            }
            if space {
                ss.playing = !ss.playing;
                ss.shown_at = now;
            }
        }
        if left {
            self.slide_step(-1);
        }
        if right {
            self.slide_step(1);
        }

        // A new picture has arrived: start its transition and its timer.
        let current = self.current_path().map(|p| p.to_path_buf());
        let arrived = self.shown.as_ref().is_some_and(|s| Some(&s.path) == current.as_ref());
        // A picture that can't be opened still gets its turn, so playback never stalls on it.
        let failed = !arrived && self.slide_failed();
        {
            let ss = self.slideshow.as_mut().unwrap();
            if (arrived || failed) && ss.current != current {
                ss.current = current.clone();
                ss.shown_at = now;
                ss.trans_start = if arrived && ss.prev.is_some() { now } else { -10.0 };
                if failed {
                    ss.prev = None;
                }
            }
        }
        // Time to move on?
        let (playing, shown_at) = {
            let ss = self.slideshow.as_ref().unwrap();
            (ss.playing, ss.shown_at)
        };
        if playing && (arrived || failed) && now - shown_at >= self.settings.slide_secs as f64 {
            self.slide_step(1);
        }

        let ss = self.slideshow.as_ref().unwrap();
        let painter = ui.painter_at(screen);
        painter.rect_filled(screen, 0.0, Color32::BLACK);
        let fit = |size: Vec2| -> Rect { fit_rect(screen, size) };
        let t = ((now - ss.trans_start) / TRANSITION_SECS).clamp(0.0, 1.0) as f32;
        let ease = smooth(t);
        let transition = if arrived { self.settings.transition } else { Transition::None };
        let in_transition = arrived && t < 1.0 && ss.prev.is_some() && transition != Transition::None;
        let zoom_of = |since: f64| -> f32 {
            if self.settings.slide_zoom {
                1.0 + 0.10 * ((now - since) / (self.settings.slide_secs as f64 + TRANSITION_SECS)).clamp(0.0, 1.2) as f32
            } else {
                1.0
            }
        };
        let scaled = |r: Rect, k: f32| Rect::from_center_size(r.center(), r.size() * k);

        ctx.request_repaint();

        // Outgoing picture.
        if let Some((tex, size)) = &ss.prev {
            if in_transition || !arrived {
                let r = scaled(fit(*size), zoom_of(ss.shown_at - self.settings.slide_secs as f64));
                let (r, a) = match transition {
                    _ if !arrived => (r, 1.0),
                    Transition::Fade => (r, 1.0 - ease),
                    Transition::Slide => (r.translate(vec2(-screen.width() * ease, 0.0)), 1.0),
                    Transition::Zoom => (scaled(r, 1.0 + 0.15 * ease), 1.0 - ease),
                    Transition::None => (r, 0.0),
                };
                painter.image(tex.id(), r, FULL_UV, tint(a));
            }
        }
        // Incoming / current picture.
        if arrived {
            let s = self.shown.as_ref().unwrap();
            let size = vec2(s.image.width() as f32, s.image.height() as f32);
            let tex = if s.frames.is_empty() { s.texture.id() } else { s.frames[s.frame.min(s.frames.len() - 1)].0.id() };
            let r = scaled(fit(size), zoom_of(ss.shown_at));
            let (r, a) = if in_transition {
                match transition {
                    Transition::Fade => (r, ease),
                    Transition::Slide => (r.translate(vec2(screen.width() * (1.0 - ease), 0.0)), 1.0),
                    Transition::Zoom => (scaled(r, 0.92 + 0.08 * ease), ease),
                    Transition::None => (r, 1.0),
                }
            } else {
                (r, 1.0)
            };
            painter.image(tex, r, FULL_UV, tint(a));
        } else if failed {
            painter.text(screen.center(), Align2::CENTER_CENTER, "This picture can't be shown", FontId::proportional(20.0), theme::TEXT_DIM);
        } else if ss.prev.is_none() {
            ui.put(Rect::from_center_size(screen.center(), vec2(40.0, 40.0)), egui::Spinner::new().size(36.0).color(theme::ACCENT));
        }

        // Right-click anywhere goes back.
        let bg = ui.interact(screen, Id::unique("slideshow_bg"), Sense::click());
        if bg.secondary_clicked() {
            actions.push(Action::StopSlideshow);
        }

        // Controls at the bottom, shown on mouse movement.
        // Keep the controls clear of the Windows taskbar, whatever happens with window stacking.
        let lift = crate::screen::bottom_inset(ctx, &self.screen_saved);
        let bar = Rect::from_center_size(pos2(screen.center().x, screen.bottom() - 54.0 - lift), vec2(700.0_f32.min(screen.width() - 20.0), 56.0));
        let hovering_bar = ptr.is_some_and(|p| bar.expand(20.0).contains(p));
        let popup = ctx.any_popup_open();
        let visible = hovering_bar || popup || now - ss.last_motion < HIDE_AFTER || !ss.playing;
        let alpha = ctx.animate_bool_with_time(Id::unique("ss_controls"), visible, 0.25);
        if !visible && alpha < 0.01 {
            ctx.set_cursor_icon(egui::CursorIcon::None);
            return;
        }
        let n = self.entries.len();
        let idx = self.index;
        let playing = ss.playing;
        ui.scope(|ui| {
            ui.set_opacity(alpha);
            let p = ui.painter();
            p.rect_filled(bar, 28.0, Color32::from_rgba_unmultiplied(22, 25, 31, 235));
            p.rect_stroke(bar, 28.0, Stroke::new(1.0, theme::BORDER), StrokeKind::Inside);
            ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(16.0, 8.0))).layout(egui::Layout::left_to_right(Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icon_button(ui, Icon::ChevronLeft, "Previous (←)", true, false).clicked() {
                    self.slide_step(-1);
                }
                let (icon, tip) = if playing { (Icon::Pause, "Pause (Space)") } else { (Icon::Play, "Play (Space)") };
                if icon_button(ui, icon, tip, true, true).clicked() {
                    if let Some(ss) = &mut self.slideshow {
                        ss.playing = !ss.playing;
                        ss.shown_at = now;
                    }
                }
                if icon_button(ui, Icon::ChevronRight, "Next (→)", true, false).clicked() {
                    self.slide_step(1);
                }
                ui.add_space(6.0);
                let mut secs = self.settings.slide_secs;
                egui::ComboBox::from_id_salt("ss_speed")
                    .selected_text(format!("{} s per picture", secs))
                    .width(140.0)
                    .show_ui(ui, |ui| {
                        for s in SPEEDS {
                            ui.selectable_value(&mut secs, s, format!("{s} seconds"));
                        }
                    });
                self.settings.slide_secs = secs;
                let mut tr = self.settings.transition;
                egui::ComboBox::from_id_salt("ss_transition").selected_text(tr.label()).width(120.0).show_ui(ui, |ui| {
                    for t in Transition::ALL {
                        ui.selectable_value(&mut tr, t, t.label());
                    }
                });
                self.settings.transition = tr;
                ui.toggle_value(&mut self.settings.slide_zoom, "Slow zoom").on_hover_text("Gently zoom into each picture while it shows");
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, "Exit slideshow (Esc or right-click)", true, false).clicked() {
                        actions.push(Action::StopSlideshow);
                    }
                    ui.label(egui::RichText::new(format!("{} / {}", idx + 1, n)).size(13.0).color(theme::TEXT_DIM));
                });
            });
            // File name above the bar.
            if let Some(e) = self.entries.get(idx) {
                let p = ui.painter();
                let g = p.layout_no_wrap(e.name.clone(), FontId::proportional(13.0), Color32::WHITE);
                let r = Rect::from_center_size(pos2(bar.center().x, bar.top() - 22.0), g.size() + vec2(20.0, 8.0));
                p.rect_filled(r, 12.0, Color32::from_black_alpha(150));
                p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
            }
        });
    }
}

fn note_screen(ss: &mut Slideshow, size: Vec2) {
    if (ss.last_screen - size).length_sq() > 4.0 {
        ss.stable_frames = 0;
    } else {
        ss.stable_frames = ss.stable_frames.saturating_add(1);
    }
    ss.last_screen = size;
}

fn fit_rect(screen: Rect, size: Vec2) -> Rect {
    let sx = if size.x <= 0.0 { 1.0 } else { screen.width() / size.x };
    let sy = if size.y <= 0.0 { 1.0 } else { screen.height() / size.y };
    Rect::from_center_size(screen.center(), size * sx.min(sy))
}

fn smooth(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    let [r, g, b, _] = c.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn tint(a: f32) -> Color32 {
    Color32::from_white_alpha((a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// The splash: logo, a steady "Starting slideshow…" line and a thin progress bar.
fn starting_message(ctx: &egui::Context, painter: &egui::Painter, screen: Rect, text_alpha: f32, logo_alpha: f32, progress: f32) {
    if text_alpha <= 0.02 && logo_alpha <= 0.02 {
        return;
    }
    let logo = 128.0;
    let top = screen.center().y - (logo + 28.0) / 2.0;
    let mark = Rect::from_center_size(pos2(screen.center().x, top), vec2(logo, logo));
    crate::logo::paint(ctx, painter, mark, logo_alpha);
    if text_alpha <= 0.02 {
        return;
    }
    let text_y = top + logo / 2.0 + 28.0;
    painter.text(
        pos2(screen.center().x, text_y),
        Align2::CENTER_CENTER,
        "Starting slideshow…",
        FontId::proportional(30.0),
        with_alpha(Color32::WHITE, text_alpha),
    );
    let track = Rect::from_center_size(pos2(screen.center().x, text_y + 36.0), vec2(220.0, 4.0));
    painter.rect_filled(track, 2.0, with_alpha(Color32::WHITE, 0.15 * text_alpha));
    let fill = Rect::from_min_size(track.min, vec2(track.width() * progress.clamp(0.0, 1.0), track.height()));
    painter.rect_filled(fill, 2.0, with_alpha(theme::ACCENT, text_alpha));
}

fn paint_on(ctx: &egui::Context, ui: &Ui, screen: Rect, overlay: bool, draw: impl FnOnce(&egui::Painter)) {
    if overlay {
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("slideshow-cover")));
        draw(&painter);
    } else {
        draw(&ui.painter_at(screen));
    }
}

/// Covers the window so clicks reach the slideshow instead of the viewer underneath. True on right-click.
fn eat_pointer(ctx: &egui::Context, screen: Rect) -> bool {
    egui::Area::new(Id::unique("slideshow-block"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .default_size(screen.size())
        .constrain(false)
        .sense(Sense::click())
        .show(ctx, |ui| ui.allocate_exact_size(screen.size(), Sense::click()).1)
        .inner
        .secondary_clicked()
}

trait ScrollCheck {
    fn raw_scroll_delta_nonzero(&self) -> bool;
}

impl ScrollCheck for egui::InputState {
    fn raw_scroll_delta_nonzero(&self) -> bool {
        self.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. }))
    }
}

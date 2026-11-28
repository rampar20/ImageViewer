//! Filling the whole screen (slideshow and F11) without the screen "blinking".
//!
//! On Windows, an OpenGL window that switches to full screen and exactly covers the
//! monitor makes many graphics drivers change display mode, which flashes the screen
//! black a few times. Instead we turn the window into a borderless window placed over
//! the monitor and one pixel taller than it, which looks identical but doesn't trigger
//! the mode change. Because Windows doesn't treat that window as "full screen", we also
//! keep it above the taskbar while it is the active window, and keep re-applying the
//! size until Windows has settled (restoring a maximised window can undo it otherwise).
//! Other systems use the normal full-screen switch, which is smooth.

use egui::{Context, Pos2, Rect, Vec2, ViewportCommand, WindowLevel, pos2, vec2};

/// The monitor the window is on, in physical pixels: the whole screen and the part
/// not covered by the taskbar.
#[derive(Clone, Copy)]
pub struct Monitor {
    rect: [i32; 4],
    work: [i32; 4],
}

/// Where the window was before it filled the screen, and where it should be now.
#[derive(Clone, Copy)]
pub struct Saved {
    outer_min: Pos2,
    inner_size: Vec2,
    maximized: bool,
    /// Present only for the borderless Windows method.
    fill: Option<Fill>,
}

#[derive(Clone, Copy)]
struct Fill {
    monitor: Monitor,
    target: Rect,
    /// Frames left in which to re-apply the position and size if Windows moved it.
    retries: u16,
    on_top: bool,
}

#[cfg(windows)]
pub fn monitor(frame: &eframe::Frame) -> Option<Monitor> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    let handle = frame.window_handle().ok()?;
    let RawWindowHandle::Win32(w) = handle.as_raw() else { return None };
    let hwnd = w.hwnd.get() as *mut core::ffi::c_void;
    // SAFETY: plain read-only Win32 queries on our own live window handle.
    unsafe {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if mon.is_null() {
            return None;
        }
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut mi) == 0 {
            return None;
        }
        let (r, w) = (mi.rcMonitor, mi.rcWork);
        Some(Monitor { rect: [r.left, r.top, r.right, r.bottom], work: [w.left, w.top, w.right, w.bottom] })
    }
}

#[cfg(not(windows))]
pub fn monitor(_frame: &eframe::Frame) -> Option<Monitor> {
    None
}

fn ppp(ctx: &Context) -> f32 {
    ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or_else(|| ctx.pixels_per_point()).max(0.1)
}

fn apply_fill(ctx: &Context, target: Rect) {
    ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(target.min));
    ctx.send_viewport_cmd(ViewportCommand::InnerSize(target.size()));
}

/// Make the window fill the screen (`on`) or go back to how it was.
pub fn set_filled(ctx: &Context, on: bool, monitor: Option<Monitor>, saved: &mut Option<Saved>) {
    if on {
        if saved.is_some() {
            return; // already filling the screen
        }
        let vp = ctx.input(|i| i.viewport().clone());
        let mut s = Saved {
            outer_min: vp.outer_rect.map(|r| r.min).unwrap_or(pos2(80.0, 80.0)),
            inner_size: vp.inner_rect.map(|r| r.size()).unwrap_or(vec2(1280.0, 820.0)),
            maximized: vp.maximized.unwrap_or(false),
            fill: None,
        };
        let Some(m) = monitor else {
            *saved = Some(s);
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
            return;
        };
        let k = ppp(ctx);
        let r = m.rect;
        // One pixel taller than the monitor (see the note at the top of this file).
        let target = Rect::from_min_size(
            pos2(r[0] as f32 / k, r[1] as f32 / k),
            vec2((r[2] - r[0]) as f32 / k, (r[3] - r[1] + 1) as f32 / k),
        );
        s.fill = Some(Fill { monitor: m, target, retries: 90, on_top: true });
        *saved = Some(s);
        if s.maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        }
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
        apply_fill(ctx, target);
    } else {
        let Some(s) = saved.take() else { return };
        if s.fill.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
        ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
        if s.maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        } else {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(s.inner_size));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(s.outer_min));
        }
    }
}

/// Call every frame. Keeps the borderless window covering the screen until Windows has
/// settled, and above the taskbar only while ImageViewer is the active window (so
/// switching to another program still brings that program to the front).
pub fn maintain(ctx: &Context, saved: &mut Option<Saved>) {
    let Some(Saved { fill: Some(fill), .. }) = saved else { return };
    let vp = ctx.input(|i| i.viewport().clone());
    if fill.retries > 0 {
        fill.retries -= 1;
        let off = match (vp.outer_rect, vp.inner_rect) {
            (Some(o), Some(i)) => (o.min - fill.target.min).length() > 2.0 || (i.size() - fill.target.size()).length() > 2.0,
            _ => false,
        };
        if off && fill.retries % 6 == 0 {
            apply_fill(ctx, fill.target);
        }
        if !off && fill.retries < 60 {
            fill.retries = 0; // in place and stable
        }
    }
    let focused = vp.focused.unwrap_or(true);
    if focused != fill.on_top {
        fill.on_top = focused;
        let level = if focused { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal };
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
    }
}

/// Make the Windows title-bar buttons (minimize, maximize, close) light on the dark caption.
/// Linux leaves this to the desktop: its frame already draws those icons in a light colour.
pub fn style_caption(frame: &eframe::Frame) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE};
        let Ok(handle) = frame.window_handle() else { return };
        let RawWindowHandle::Win32(w) = handle.as_raw() else { return };
        let hwnd = w.hwnd.get() as *mut core::ffi::c_void;
        // COLORREF is 0x00BBGGRR. Caption matches the app panel; glyphs stay white.
        let caption: u32 = 0x0026_1F_1C;
        let text: u32 = 0x00FF_FFFF;
        let border: u32 = 0x003B_31_2C;
        let dark: i32 = 1;
        unsafe {
            DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &dark as *const i32 as *const _, 4);
            DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR as u32, &caption as *const u32 as *const _, 4);
            DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR as u32, &text as *const u32 as *const _, 4);
            DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, &border as *const u32 as *const _, 4);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = frame;
    }
}

/// How far (in points) the taskbar reaches up from the bottom of the screen, so
/// controls drawn at the bottom can stay clear of it. Zero when not filling the screen.
pub fn bottom_inset(ctx: &Context, saved: &Option<Saved>) -> f32 {
    let Some(Saved { fill: Some(f), .. }) = saved else { return 0.0 };
    let px = (f.monitor.rect[3] - f.monitor.work[3]).max(0) as f32;
    px / ppp(ctx)
}

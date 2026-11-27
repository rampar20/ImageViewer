#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod editors;
mod icons;
mod loader;
mod logo;
mod markup;
mod meta;
mod samples;
mod screen;
mod theme;

use std::path::PathBuf;

#[derive(Default)]
pub struct Args {
    pub files: Vec<PathBuf>,
    pub screenshot: Option<PathBuf>,
    pub view: Option<String>,
}

fn parse_args() -> Args {
    let mut args = Args::default();
    let mut it = std::env::args_os().skip(1);
    while let Some(a) = it.next() {
        match a.to_str() {
            Some("--screenshot") => args.screenshot = it.next().map(PathBuf::from),
            Some("--view") => args.view = it.next().and_then(|v| v.into_string().ok()),
            Some("--help") | Some("-h") => {
                println!("ImageViewer [files or folders...] [--view single|filmstrip|grid] [--screenshot out.png] [--export-icon icon.png|icon.ico]");
                std::process::exit(0);
            }
            // Used by the packaging scripts: write the app icon and exit.
            Some("--export-icon") => {
                let path = it.next().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("imageviewer.png"));
                let code = match samples::export_icon(&path) {
                    Ok(()) => 0,
                    Err(e) => {
                        eprintln!("Couldn't write icon: {e}");
                        1
                    }
                };
                std::process::exit(code);
            }
            _ => args.files.push(PathBuf::from(a)),
        }
    }
    args
}

fn main() -> eframe::Result<()> {
    let args = parse_args();
    let shot = args.screenshot.is_some();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("ImageViewer")
        .with_app_id("imageviewer")
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([640.0, 420.0])
        .with_drag_and_drop(true)
        .with_icon(samples::icon());
    if shot {
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }

    let options = eframe::NativeOptions {
        viewport,
        // A screenshot run shouldn't touch the person's saved settings.
        persist_window: !shot,
        ..Default::default()
    };

    eframe::run_native("ImageViewer", options, Box::new(move |cc| Ok(Box::new(app::ImageViewer::new(cc, args)))))
}

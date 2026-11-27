//! Finding photo editors on this computer and opening pictures in them.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Editor {
    pub name: String,
    /// Full path to the program, or a bare command found on PATH.
    pub command: String,
}

/// Look for well-known editors that are installed.
pub fn detect() -> Vec<Editor> {
    let mut found = Vec::new();
    #[cfg(windows)]
    detect_windows(&mut found);
    #[cfg(not(windows))]
    detect_unix(&mut found);
    found
}

#[cfg(windows)]
fn detect_windows(found: &mut Vec<Editor>) {
    let mut roots: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Ok(v) = std::env::var(var) {
            let p = PathBuf::from(v);
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join("Programs"));
    }

    let mut push = |name: &str, path: PathBuf| {
        if path.is_file() && !found.iter().any(|e: &Editor| e.name == name) {
            found.push(Editor { name: name.into(), command: path.to_string_lossy().into_owned() });
        }
    };

    for root in &roots {
        // GIMP installs into "GIMP 2" / "GIMP 3" with a versioned exe name.
        for dir in subdirs_starting_with(root, "GIMP") {
            let bin = dir.join("bin");
            if let Some(exe) = files_matching(&bin, |n| {
                n.starts_with("gimp") && n.ends_with(".exe") && !n.contains("console") && !n.contains("debug")
            })
            .into_iter()
            .next()
            {
                push("GIMP", exe);
            }
        }
        push("Krita", root.join("Krita (x64)").join("bin").join("krita.exe"));
        push("Krita", root.join("Krita").join("bin").join("krita.exe"));
        push("Paint.NET", root.join("paint.net").join("paintdotnet.exe"));
        for dir in subdirs_starting_with(&root.join("Adobe"), "Adobe Photoshop") {
            push("Adobe Photoshop", dir.join("Photoshop.exe"));
        }
        for dir in subdirs_starting_with(&root.join("Adobe"), "Adobe Lightroom") {
            push("Adobe Lightroom", dir.join("Lightroom.exe"));
        }
        push("Affinity Photo 2", root.join("Affinity").join("Photo 2").join("Photo.exe"));
        push("Affinity Photo", root.join("Affinity").join("Photo").join("Photo.exe"));
        push("darktable", root.join("darktable").join("bin").join("darktable.exe"));
        for dir in subdirs_starting_with(root, "RawTherapee") {
            if let Some(exe) = files_matching(&dir, |n| n == "rawtherapee.exe").into_iter().next() {
                push("RawTherapee", exe);
            }
            for sub in subdirs_starting_with(&dir, "") {
                push("RawTherapee", sub.join("rawtherapee.exe"));
            }
        }
        push("Inkscape (SVG)", root.join("Inkscape").join("bin").join("inkscape.exe"));
        push("IrfanView", root.join("IrfanView").join("i_view64.exe"));
        push("Pinta", root.join("Pinta").join("Pinta.exe"));
    }
    // Microsoft Paint is always available as an app alias on Windows 10/11.
    found.push(Editor { name: "Microsoft Paint".into(), command: "mspaint".into() });
}

#[cfg(not(windows))]
fn detect_unix(found: &mut Vec<Editor>) {
    let known = [
        ("GIMP", "gimp"),
        ("Krita", "krita"),
        ("Pinta", "pinta"),
        ("darktable", "darktable"),
        ("RawTherapee", "rawtherapee"),
        ("Inkscape (SVG)", "inkscape"),
        ("KolourPaint", "kolourpaint"),
        ("Photoflare", "photoflare"),
        ("digiKam Showfoto", "showfoto"),
        ("Drawing", "drawing"),
    ];
    for (name, cmd) in known {
        if let Some(p) = which(cmd) {
            found.push(Editor { name: name.into(), command: p.to_string_lossy().into_owned() });
        }
    }
    // Flatpak installs (common on modern Linux desktops).
    let flatpaks = [
        ("GIMP (Flatpak)", "org.gimp.GIMP"),
        ("Krita (Flatpak)", "org.kde.krita"),
        ("Pinta (Flatpak)", "com.github.PintaProject.Pinta"),
        ("darktable (Flatpak)", "org.darktable.Darktable"),
    ];
    for (name, id) in flatpaks {
        let dirs = [
            PathBuf::from("/var/lib/flatpak/app").join(id),
            std::env::var("HOME").map(|h| PathBuf::from(h).join(".local/share/flatpak/app").join(id)).unwrap_or_default(),
        ];
        if dirs.iter().any(|d| d.is_dir()) && !found.iter().any(|e| name.starts_with(&e.name)) {
            found.push(Editor { name: name.into(), command: format!("flatpak run {id}") });
        }
    }
}

#[cfg(not(windows))]
fn which(cmd: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(cmd)).find(|p| p.is_file())
}

#[allow(dead_code)]
fn subdirs_starting_with(root: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(root) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .map(|e| e.path())
        .collect();
    v.sort();
    v.reverse(); // newest version first
    v
}

#[allow(dead_code)]
fn files_matching(dir: &Path, pred: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .filter(|e| pred(&e.file_name().to_string_lossy().to_ascii_lowercase()))
        .map(|e| e.path())
        .collect();
    v.sort_by_key(|p| p.as_os_str().len());
    v
}

/// Friendly name for a program the person picked by hand.
pub fn name_from_path(path: &Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut chars = stem.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => "Editor".into(),
    }
}

/// Start the editor with the picture. Doesn't wait for it to close.
pub fn open_in(editor: &Editor, file: &Path) -> Result<(), String> {
    let mut parts = editor.command.split(' ');
    // Inside a Flatpak sandbox, editors live on the host system.
    if std::env::var_os("FLATPAK_ID").is_some() {
        let mut c = Command::new("flatpak-spawn");
        c.arg("--host");
        c.args(editor.command.split(' '));
        c.arg(file);
        return c.spawn().map(|_| ()).map_err(|e| format!("Couldn't start {}: {e}", editor.name));
    }
    let mut cmd = if editor.command.starts_with("flatpak run ") {
        let mut c = Command::new(parts.next().unwrap_or("flatpak"));
        c.args(parts);
        c
    } else {
        Command::new(&editor.command)
    };
    cmd.arg(file);
    if let Some(dir) = file.parent() {
        cmd.current_dir(dir);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("Couldn't start {}: {e}", editor.name))
}

/// Ask the operating system to show its own "Open with" chooser.
pub fn open_with_dialog(file: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("rundll32.exe")
            .arg("shell32.dll,OpenAs_RunDLL")
            .arg(file)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        // Most Linux desktops have no generic chooser; the default app is the closest match.
        open_default(file)
    }
}

/// Open with whatever program the system uses for this file type.
pub fn open_default(file: &Path) -> Result<(), String> {
    #[cfg(windows)]
    let r = Command::new("explorer.exe").arg(file).spawn();
    #[cfg(not(windows))]
    let r = Command::new("xdg-open").arg(file).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

/// Show the file in the system file manager.
pub fn show_in_folder(file: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(file.as_os_str());
        Command::new("explorer.exe").arg(arg).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let dir = file.parent().unwrap_or(Path::new("."));
        Command::new("xdg-open").arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

//! The ImageViewer window: state, navigation, editing, saving and actions.
//! Painting lives in the submodules.

mod dialogs;
mod draw;
mod markup_ui;
mod slideshow;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use egui::{Color32, Id, Key, Pos2, Rect, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use image::DynamicImage;
use serde::{Deserialize, Serialize};

use crate::editors::{self, Editor};
use crate::loader::{self, JobResult, Loader};
use crate::markup::{self, Handle, Mark, Tool};
use crate::{meta, theme};

const SETTINGS_KEY: &str = "imageviewer-settings";
const MAX_UNDO: usize = 40;
const CACHE_LIMIT: usize = 4;
/// Filmstrip height at the smallest thumbnail size; the slider goes up to double.
pub(crate) const FILMSTRIP_BASE: f32 = 96.0;
/// The markup colour the app starts with (and "reset" returns to).
pub(crate) const MARKUP_GREEN: Color32 = Color32::from_rgb(0x22, 0xC5, 0x5E);
/// The nine quick colours of the markup palette.
pub(crate) const PALETTE: [(Color32, &str); 9] = [
    (MARKUP_GREEN, "Green"),
    (Color32::from_rgb(0xEF, 0x44, 0x44), "Red"),
    (Color32::from_rgb(0xF9, 0x73, 0x16), "Orange"),
    (Color32::from_rgb(0xFA, 0xCC, 0x15), "Yellow"),
    (Color32::from_rgb(0x3B, 0x82, 0xF6), "Blue"),
    (Color32::from_rgb(0xA8, 0x55, 0xF7), "Purple"),
    (Color32::from_rgb(0xEC, 0x48, 0x99), "Pink"),
    (Color32::from_rgb(0x11, 0x11, 0x11), "Black"),
    (Color32::from_rgb(0xFF, 0xFF, 0xFF), "White"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ViewMode {
    Single,
    Filmstrip,
    Grid,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SortKey {
    Name,
    Taken,
    Created,
    Modified,
}

impl SortKey {
    pub const ALL: [SortKey; 4] = [SortKey::Taken, SortKey::Created, SortKey::Modified, SortKey::Name];
    pub fn label(self) -> &'static str {
        match self {
            SortKey::Name => "Name",
            SortKey::Taken => "Date taken",
            SortKey::Created => "Date created",
            SortKey::Modified => "Date modified",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Transition {
    None,
    Fade,
    Slide,
    Zoom,
}

impl Transition {
    pub const ALL: [Transition; 4] = [Transition::Fade, Transition::Slide, Transition::Zoom, Transition::None];
    pub fn label(self) -> &'static str {
        match self {
            Transition::None => "No transition",
            Transition::Fade => "Fade",
            Transition::Slide => "Slide",
            Transition::Zoom => "Zoom fade",
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    grid_size: f32,
    /// Filmstrip thumbnail scale, 1.0 ..= 2.0.
    strip_scale: f32,
    custom_editors: Vec<Editor>,
    preferred_editor: Option<String>,
    last_dir: Option<PathBuf>,
    upscale_small: bool,
    wrap_around: bool,
    sort_key: SortKey,
    sort_desc: bool,
    slide_secs: f32,
    transition: Transition,
    slide_zoom: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            grid_size: 168.0,
            strip_scale: 1.0,
            custom_editors: Vec::new(),
            preferred_editor: None,
            last_dir: None,
            upscale_small: false,
            wrap_around: true,
            sort_key: SortKey::Name,
            sort_desc: false,
            slide_secs: 4.0,
            transition: Transition::Fade,
            slide_zoom: false,
        }
    }
}

enum Thumb {
    None,
    Pending,
    Ready(TextureHandle),
    Failed,
}

struct Entry {
    path: PathBuf,
    name: String,
    thumb: Thumb,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    /// Filled in the first time we sort by date taken.
    taken: Option<Option<chrono::NaiveDateTime>>,
}

impl Entry {
    fn new(path: PathBuf) -> Self {
        let md = std::fs::metadata(&path).ok();
        Entry {
            name: loader::file_name(&path),
            modified: md.as_ref().and_then(|m| m.modified().ok()),
            created: md.as_ref().and_then(|m| m.created().ok()),
            taken: None,
            thumb: Thumb::None,
            path,
        }
    }
}

enum UndoEntry {
    /// A pixel edit (rotate, crop...): the picture and markups before it.
    Pixels { image: DynamicImage, marks: Vec<Mark> },
    /// A markup change: the markups before it.
    Marks(Vec<Mark>),
}

/// The picture currently on screen.
struct Shown {
    path: PathBuf,
    image: DynamicImage,
    texture: TextureHandle,
    frames: Vec<(TextureHandle, Duration)>,
    frame: usize,
    frame_started: f64,
    modified: bool,
    undo: Vec<UndoEntry>,
    marks: Vec<Mark>,
    mtime: Option<SystemTime>,
    file_size: Option<u64>,
}

#[derive(Clone, Copy, PartialEq)]
enum CropAspect {
    Free,
    Original,
    Square,
    R4x3,
    R3x2,
    R16x9,
}

impl CropAspect {
    const ALL: [CropAspect; 6] =
        [CropAspect::Free, CropAspect::Original, CropAspect::Square, CropAspect::R4x3, CropAspect::R3x2, CropAspect::R16x9];
    /// The preset's name, written the way round it will crop (e.g. "4:3" or "3:4").
    fn label(self, landscape: bool) -> &'static str {
        match (self, landscape) {
            (CropAspect::Free, _) => "Free",
            (CropAspect::Original, _) => "Original",
            (CropAspect::Square, _) => "1:1",
            (CropAspect::R4x3, true) => "4:3",
            (CropAspect::R4x3, false) => "3:4",
            (CropAspect::R3x2, true) => "3:2",
            (CropAspect::R3x2, false) => "2:3",
            (CropAspect::R16x9, true) => "16:9",
            (CropAspect::R16x9, false) => "9:16",
        }
    }
    /// Width ÷ height for this preset, in the chosen orientation. "Original" is the
    /// picture's own shape, turned when the crop orientation is turned.
    fn ratio(self, img: Vec2, landscape: bool) -> Option<f32> {
        let r = match self {
            CropAspect::Free => return None,
            CropAspect::Original => (img.x / img.y).max(img.y / img.x),
            CropAspect::Square => 1.0,
            CropAspect::R4x3 => 4.0 / 3.0,
            CropAspect::R3x2 => 3.0 / 2.0,
            CropAspect::R16x9 => 16.0 / 9.0,
        };
        Some(if landscape { r } else { 1.0 / r })
    }
}

/// The largest box of shape `ratio` (width ÷ height) centred on `center` inside `bounds`.
fn fit_crop(bounds: Rect, center: Pos2, ratio: f32) -> Rect {
    let (mut w, mut h) = (bounds.width(), bounds.width() / ratio);
    if h > bounds.height() {
        h = bounds.height();
        w = h * ratio;
    }
    let half = vec2(w, h) / 2.0;
    let c = pos2(center.x.clamp(bounds.min.x + half.x, bounds.max.x - half.x), center.y.clamp(bounds.min.y + half.y, bounds.max.y - half.y));
    Rect::from_center_size(c, vec2(w, h))
}

#[derive(Clone, Copy)]
enum CropDrag {
    Move { grab: Pos2, start: Rect },
    Resize { anchor: Pos2, move_x: bool, move_y: bool, start: Rect },
}

struct CropState {
    rect: Rect,
    aspect: CropAspect,
    /// Which way round the presets crop. Starts the same as the picture; X turns it.
    landscape: bool,
    drag: Option<CropDrag>,
}

/// What a drag in markup mode is doing.
#[derive(Clone)]
#[allow(dead_code)]
enum MarkDrag {
    Draw(usize),
    Create { idx: usize, anchor: Pos2 },
    Move { idx: usize, start: Mark, grab: Pos2 },
    Handle { idx: usize, handle: Handle, start: Mark, grab: Pos2 },
    Erase,
}

struct MarkupState {
    tool: Tool,
    /// The mark showing edit handles.
    selected: Option<usize>,
    drag: Option<MarkDrag>,
    /// Markups before the current drag, pushed to undo if the drag changes anything.
    drag_snapshot: Option<Vec<Mark>>,
    /// Text mark being typed into.
    editing: Option<usize>,
    text_buf: String,
    focus_text: bool,
}

impl MarkupState {
    fn new(tool: Tool) -> Self {
        Self { tool, selected: None, drag: None, drag_snapshot: None, editing: None, text_buf: String::new(), focus_text: false }
    }
}

/// Markup tool settings that carry over between pictures.
struct MarkupPrefs {
    color: Color32,
    pen_size: f32,
    highlighter_size: f32,
    shape_size: f32,
    eraser_size: f32,
    font: String,
    font_size: f32,
    hex: String,
}

#[derive(Clone, Copy, PartialEq)]
enum SaveChoice {
    Here,
    Original,
    Elsewhere,
}

struct SaveAsState {
    name: String,
    choice: SaveChoice,
    after: Option<AfterSave>,
    error: Option<String>,
}

enum Dialog {
    Unsaved(AfterSave),
    SaveAs(SaveAsState),
    ConfirmOverwrite { target: PathBuf, after: Option<AfterSave> },
    /// Yes / no before writing the edited picture.
    ConfirmSave,
    /// Yes / no before deleting the file at `path`.
    ConfirmDelete { path: PathBuf },
    Details(meta::Details),
    Prefs,
    About,
    Shortcuts,
}

/// Things the UI asks for; applied after drawing to keep borrowing simple.
#[derive(Clone)]
enum Action {
    OpenFiles,
    OpenFolder,
    OpenPaths(Vec<PathBuf>),
    Goto(usize),
    Next,
    Prev,
    First,
    Last,
    SetView(ViewMode),
    RotateLeft,
    RotateRight,
    FlipH,
    FlipV,
    StartCrop,
    ApplyCrop,
    TurnCrop,
    CancelCrop,
    ToggleMarkup,
    StartMarkup,
    ExitMarkup,
    Undo,
    Save,
    SaveAs,
    Delete,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    ZoomActual,
    ToggleFullscreen,
    StartSlideshow,
    StopSlideshow,
    SetSort(SortKey),
    ToggleSortDir,
    EditIn(Editor),
    EditInPreferred,
    EditInOther,
    OpenWithDialog,
    OpenDefault,
    ShowInFolder,
    CopyPath,
    ShowDetails,
    ShowPrefs,
    ShowAbout,
    ShowShortcuts,
}

/// What to do once unsaved edits are saved or thrown away.
#[derive(Clone)]
enum AfterSave {
    GotoPath(PathBuf),
    Open(Vec<PathBuf>),
    Slideshow,
    Quit,
}

struct Toast {
    text: String,
    until: f64,
    warn: bool,
}

struct Slideshow {
    prev_fullscreen: bool,
    playing: bool,
    shown_at: f64,
    trans_start: f64,
    /// The picture we're moving away from, for the transition.
    prev: Option<(TextureHandle, Vec2)>,
    current: Option<PathBuf>,
    last_motion: f64,
    last_ptr: Option<Pos2>,
    phase: slideshow::ShowPhase,
    went_fullscreen: bool,
    restore_sent: bool,
    last_screen: Vec2,
    stable_frames: u8,
    /// Test hook only (`--view splash`): stay on the splash so it can be checked.
    hold_splash: bool,
}

pub struct ImageViewer {
    settings: Settings,
    loader: Loader,
    entries: Vec<Entry>,
    by_path: HashMap<PathBuf, usize>,
    index: usize,
    view: ViewMode,
    last_view: ViewMode,
    shown: Option<Shown>,
    pending_show: Option<(PathBuf, loader::Decoded, egui::ColorImage)>,
    error: Option<(PathBuf, String)>,
    cache: HashMap<PathBuf, (loader::Decoded, egui::ColorImage)>,
    inflight: HashSet<PathBuf>,
    generation: u64,
    max_tex: u32,

    zoom: Option<f32>,
    last_fit: f32,
    pan: Vec2,
    crop: Option<CropState>,
    markup: Option<MarkupState>,
    mprefs: MarkupPrefs,
    text_cache: HashMap<u64, TextureHandle>,
    wheel_acc: f32,
    last_wheel_nav: f64,
    pointer_over_viewer: bool,
    grid_cols: usize,
    scroll_strip_to_current: bool,
    scroll_grid_to_current: bool,
    strip_offset: f32,
    strip_target: Option<f32>,

    slideshow: Option<Slideshow>,
    detected_editors: Vec<Editor>,
    dialog: Option<Dialog>,
    fullscreen: bool,
    toasts: Vec<Toast>,
    last_mtime_check: f64,
    allow_close: bool,

    screenshot: Option<PathBuf>,
    frames_drawn: u64,
    shot_requested: bool,
    shot_done: Arc<AtomicBool>,
    /// Test hooks: `--view crop|markup|slideshow|details|saveas` opens straight into that screen.
    start_mode: Option<String>,
    pending_close: bool,
    /// The monitor the window is on (Windows only), for filling the screen without a blink.
    monitor: Option<crate::screen::Monitor>,
    /// The window placement to return to after filling the screen.
    screen_saved: Option<crate::screen::Saved>,
}

fn tex_options() -> TextureOptions {
    TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canon(a) == canon(b)
}

impl ImageViewer {
    pub fn new(cc: &eframe::CreationContext<'_>, args: crate::Args) -> Self {
        theme::apply(&cc.egui_ctx);
        // Load the font list in the background so the text tool opens instantly.
        std::thread::spawn(|| {
            let _ = markup::font_choices();
        });
        let shot = args.screenshot.is_some();
        let settings: Settings = if shot {
            Settings::default()
        } else {
            cc.storage.and_then(|s| eframe::get_value(s, SETTINGS_KEY)).unwrap_or_default()
        };
        let view = match args.view.as_deref() {
            Some("grid") => ViewMode::Grid,
            Some("filmstrip") | Some("strip") => ViewMode::Filmstrip,
            _ => ViewMode::Single,
        };

        let mut app = Self {
            settings,
            loader: Loader::new(cc.egui_ctx.clone()),
            entries: Vec::new(),
            by_path: HashMap::new(),
            index: 0,
            view,
            last_view: if view == ViewMode::Grid { ViewMode::Single } else { view },
            shown: None,
            pending_show: None,
            error: None,
            cache: HashMap::new(),
            inflight: HashSet::new(),
            generation: 0,
            max_tex: 8192,
            zoom: None,
            last_fit: 1.0,
            pan: Vec2::ZERO,
            crop: None,
            markup: None,
            mprefs: MarkupPrefs {
                color: MARKUP_GREEN,
                pen_size: 4.0,
                highlighter_size: 20.0,
                shape_size: 4.0,
                eraser_size: 18.0,
                font: String::new(),
                font_size: 36.0,
                hex: markup::hex(MARKUP_GREEN),
            },
            text_cache: HashMap::new(),
            wheel_acc: 0.0,
            last_wheel_nav: 0.0,
            pointer_over_viewer: false,
            grid_cols: 1,
            scroll_strip_to_current: true,
            scroll_grid_to_current: true,
            strip_offset: 0.0,
            strip_target: None,
            slideshow: None,
            detected_editors: editors::detect(),
            dialog: None,
            fullscreen: false,
            toasts: Vec::new(),
            last_mtime_check: 0.0,
            allow_close: false,
            screenshot: args.screenshot.clone(),
            frames_drawn: 0,
            shot_requested: false,
            shot_done: Arc::new(AtomicBool::new(false)),
            start_mode: args.view.clone(),
            pending_close: false,
            monitor: None,
            screen_saved: None,
        };

        let mut files = args.files.clone();
        if files.is_empty() && shot {
            if let Some(dir) = crate::samples::write_samples() {
                files.push(dir);
            }
        }
        if !files.is_empty() {
            app.open_paths(files);
        }
        app
    }

    // ------------------------------------------------------------------
    // Opening, sorting and navigating
    // ------------------------------------------------------------------

    fn open_paths(&mut self, paths: Vec<PathBuf>) {
        let mut list: Vec<PathBuf> = Vec::new();
        let mut start: Option<PathBuf> = None;
        if paths.len() == 1 {
            let p = &paths[0];
            if p.is_dir() {
                list = loader::scan_folder(p);
                self.settings.last_dir = Some(p.clone());
            } else if p.is_file() {
                // One picture: browse its whole folder, starting at it.
                let dir = p.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
                list = loader::scan_folder(dir);
                self.settings.last_dir = Some(dir.to_path_buf());
                let canon = |x: &Path| std::fs::canonicalize(x).unwrap_or_else(|_| x.to_path_buf());
                let target = canon(p);
                if let Some(found) = list.iter().find(|x| canon(x) == target) {
                    start = Some(found.clone());
                } else {
                    list.insert(0, p.clone());
                    start = Some(p.clone());
                }
            }
        } else {
            for p in &paths {
                if p.is_dir() {
                    list.extend(loader::scan_folder(p));
                } else if p.is_file() {
                    list.push(p.clone());
                }
            }
            if let Some(dir) = paths.first().and_then(|p| p.parent()) {
                self.settings.last_dir = Some(dir.to_path_buf());
            }
        }

        if list.is_empty() {
            self.toast("No supported pictures were found there.", true);
            return;
        }

        self.loader.clear_thumbs();
        self.cache.clear();
        self.inflight.clear();
        self.text_cache.clear();
        self.shown = None;
        self.pending_show = None;
        self.error = None;
        self.crop = None;
        self.markup = None;
        self.entries = list.into_iter().map(Entry::new).collect();
        self.index = 0;
        self.strip_offset = 0.0;
        self.sort_entries();
        let idx = start.and_then(|s| self.by_path.get(&s).copied()).unwrap_or(0);
        self.select(idx);
    }

    /// Re-order the list by the chosen sort, keeping the current picture selected.
    fn sort_entries(&mut self) {
        let current = self.entries.get(self.index).map(|e| e.path.clone());
        let key = self.settings.sort_key;
        if key == SortKey::Taken {
            for e in &mut self.entries {
                if e.taken.is_none() {
                    e.taken = Some(meta::date_taken(&e.path));
                }
            }
        }
        let time_of = |e: &Entry| -> Option<chrono::NaiveDateTime> {
            let sys = |t: Option<SystemTime>| t.map(|t| chrono::DateTime::<chrono::Local>::from(t).naive_local());
            match key {
                SortKey::Name => None,
                // Pictures without a recorded date fall back to their file date.
                SortKey::Taken => e.taken.flatten().or_else(|| sys(e.modified)),
                SortKey::Created => sys(e.created.or(e.modified)),
                SortKey::Modified => sys(e.modified),
            }
        };
        self.entries.sort_by(|a, b| {
            time_of(a).cmp(&time_of(b)).then_with(|| loader::natural_cmp(&a.name, &b.name))
        });
        if self.settings.sort_desc {
            self.entries.reverse();
        }
        self.by_path = self.entries.iter().enumerate().map(|(i, e)| (e.path.clone(), i)).collect();
        if let Some(p) = current {
            if let Some(&i) = self.by_path.get(&p) {
                self.index = i;
            }
        }
        self.scroll_strip_to_current = true;
        self.scroll_grid_to_current = true;
    }

    fn current_path(&self) -> Option<&Path> {
        self.entries.get(self.index).map(|e| e.path.as_path())
    }

    /// The folder of the picture being viewed: where "Save" puts copies.
    fn working_dir(&self) -> Option<PathBuf> {
        self.current_path().and_then(|p| p.parent()).map(|p| p.to_path_buf())
    }

    fn is_modified(&self) -> bool {
        self.shown.as_ref().is_some_and(|s| s.modified)
    }

    /// Move to another picture. With unsaved edits, ask first; nothing else can be viewed
    /// until the edits are saved or thrown away.
    fn go_to(&mut self, idx: usize) {
        if idx == self.index || idx >= self.entries.len() {
            return;
        }
        if self.is_modified() {
            self.dialog = Some(Dialog::Unsaved(AfterSave::GotoPath(self.entries[idx].path.clone())));
        } else {
            self.select(idx);
        }
    }

    fn step(&mut self, delta: i64) {
        let n = self.entries.len() as i64;
        if n == 0 {
            return;
        }
        let mut i = self.index as i64 + delta;
        if self.settings.wrap_around || self.slideshow.is_some() {
            i = i.rem_euclid(n);
        } else {
            i = i.clamp(0, n - 1);
        }
        self.go_to(i as usize);
    }

    fn select(&mut self, idx: usize) {
        if self.entries.is_empty() {
            return;
        }
        let idx = idx.min(self.entries.len() - 1);
        self.index = idx;
        self.zoom = None;
        self.pan = Vec2::ZERO;
        self.crop = None;
        self.markup = None;
        self.error = None;
        self.generation += 1;
        self.scroll_strip_to_current = true;
        self.scroll_grid_to_current = true;

        let path = self.entries[idx].path.clone();
        if self.shown.as_ref().is_some_and(|s| s.path == path) {
            return;
        }
        if let Some((decoded, disp)) = self.cache.remove(&path) {
            self.pending_show = Some((path.clone(), decoded, disp));
        } else if !self.inflight.contains(&path) {
            self.inflight.insert(path.clone());
            self.loader.request_full(path.clone(), self.generation, self.max_tex, true);
        }
        if matches!(self.entries[idx].thumb, Thumb::None) {
            self.entries[idx].thumb = Thumb::Pending;
            self.loader.request_thumb(path);
        }
    }

    fn prefetch_neighbours(&mut self) {
        let n = self.entries.len();
        if n < 2 {
            return;
        }
        let keep: Vec<PathBuf> = [1i64, -1, 2]
            .iter()
            .map(|d| self.entries[(self.index as i64 + d).rem_euclid(n as i64) as usize].path.clone())
            .collect();
        self.cache.retain(|p, _| keep.contains(p));
        for p in keep.into_iter().take(2) {
            let is_current = self.shown.as_ref().is_some_and(|s| s.path == p);
            if !is_current && !self.cache.contains_key(&p) && !self.inflight.contains(&p) {
                self.inflight.insert(p.clone());
                self.loader.request_full(p, self.generation, self.max_tex, false);
            }
        }
    }

    fn show_decoded(&mut self, ctx: &egui::Context, path: PathBuf, decoded: loader::Decoded, disp: egui::ColorImage) {
        let opts = tex_options();
        let texture = ctx.load_texture(format!("shown:{}", path.display()), disp, opts);
        let frames = decoded
            .frames
            .into_iter()
            .enumerate()
            .map(|(i, f)| (ctx.load_texture(format!("frame{i}:{}", path.display()), f.image, opts), f.delay))
            .collect();
        self.shown = Some(Shown {
            mtime: loader::modified_time(&path),
            file_size: loader::file_size(&path),
            path,
            image: decoded.image,
            texture,
            frames,
            frame: 0,
            frame_started: ctx.input(|i| i.time),
            modified: false,
            undo: Vec::new(),
            marks: Vec::new(),
        });
        self.text_cache.clear();
        self.error = None;
        self.prefetch_neighbours();
    }

    fn poll_loader(&mut self, ctx: &egui::Context) {
        if let Some((path, decoded, disp)) = self.pending_show.take() {
            if self.current_path() == Some(path.as_path()) {
                self.show_decoded(ctx, path, decoded, disp);
            }
        }
        while let Ok(msg) = self.loader.results.try_recv() {
            match msg {
                JobResult::Full { path, result, .. } => {
                    self.inflight.remove(&path);
                    let is_current = self.current_path() == Some(path.as_path());
                    match result {
                        Ok((decoded, disp)) => {
                            if is_current {
                                if !self.is_modified() {
                                    self.show_decoded(ctx, path, decoded, disp);
                                }
                            } else if self.cache.len() < CACHE_LIMIT && self.by_path.contains_key(&path) {
                                self.cache.insert(path, (decoded, disp));
                            }
                        }
                        Err(e) => {
                            if is_current {
                                self.error = Some((path, e));
                            }
                        }
                    }
                }
                JobResult::Thumb { path, result } => {
                    if let Some(&i) = self.by_path.get(&path) {
                        self.entries[i].thumb = match result {
                            Ok(img) => Thumb::Ready(ctx.load_texture(format!("thumb:{}", path.display()), img, TextureOptions::LINEAR)),
                            Err(_) => Thumb::Failed,
                        };
                    }
                }
            }
        }
    }

    fn reload_current(&mut self) {
        if let Some(path) = self.current_path().map(|p| p.to_path_buf()) {
            self.shown = None;
            self.markup = None;
            self.crop = None;
            self.cache.remove(&path);
            self.generation += 1;
            self.inflight.insert(path.clone());
            self.loader.request_full(path.clone(), self.generation, self.max_tex, true);
            self.refresh_thumb(&path);
        }
    }

    fn refresh_thumb(&mut self, path: &Path) {
        if let Some(&i) = self.by_path.get(path) {
            self.entries[i].thumb = Thumb::Pending;
            self.loader.request_thumb(path.to_path_buf());
        }
    }

    fn check_external_changes(&mut self, now: f64) {
        if now - self.last_mtime_check < 1.0 {
            return;
        }
        self.last_mtime_check = now;
        let Some(shown) = &mut self.shown else { return };
        let mtime = loader::modified_time(&shown.path);
        if mtime.is_some() && mtime != shown.mtime {
            shown.mtime = mtime;
            if shown.modified {
                self.toast("This file was changed by another program. Your unsaved edits are kept.", true);
            } else {
                self.reload_current();
                self.toast("Picture updated from disk", false);
            }
        }
    }

    // ------------------------------------------------------------------
    // Editing
    // ------------------------------------------------------------------

    fn retexture(&mut self) {
        let max_tex = self.max_tex;
        if let Some(shown) = &mut self.shown {
            let disp = loader::to_display(&shown.image, max_tex);
            shown.texture.set(disp, tex_options());
        }
    }

    /// A pixel edit. Markups are burned in first, so they turn with the picture.
    fn edit(&mut self, f: impl FnOnce(&DynamicImage) -> DynamicImage) {
        let current = self.current_path().map(|p| p.to_path_buf());
        let Some(shown) = &mut self.shown else { return };
        if current.as_ref() != Some(&shown.path) {
            return;
        }
        let base = markup::flatten(&shown.image, &shown.marks);
        let new = f(&base);
        let old_image = std::mem::replace(&mut shown.image, new);
        let old_marks = std::mem::take(&mut shown.marks);
        shown.undo.push(UndoEntry::Pixels { image: old_image, marks: old_marks });
        if shown.undo.len() > MAX_UNDO {
            shown.undo.remove(0);
        }
        shown.modified = true;
        if !shown.frames.is_empty() {
            shown.frames.clear();
            self.toasts.push(Toast { text: "Editing keeps only the first frame of the animation.".into(), until: f64::NAN, warn: true });
        }
        self.retexture();
        self.zoom = None;
        self.pan = Vec2::ZERO;
    }

    /// Remember the markups before a change, so Undo can step back.
    #[allow(dead_code)]
    fn push_marks_undo(&mut self, before: Vec<Mark>) {
        if let Some(shown) = &mut self.shown {
            shown.undo.push(UndoEntry::Marks(before));
            if shown.undo.len() > MAX_UNDO {
                shown.undo.remove(0);
            }
            shown.modified = true;
        }
    }

    fn undo(&mut self) {
        if let Some(m) = &mut self.markup {
            m.selected = None;
            m.editing = None;
            m.drag = None;
        }
        let Some(shown) = &mut self.shown else { return };
        let Some(entry) = shown.undo.pop() else { return };
        let pixels = match entry {
            UndoEntry::Pixels { image, marks } => {
                shown.image = image;
                shown.marks = marks;
                true
            }
            UndoEntry::Marks(marks) => {
                shown.marks = marks;
                false
            }
        };
        shown.modified = !shown.undo.is_empty();
        if pixels {
            self.retexture();
            self.zoom = None;
            self.pan = Vec2::ZERO;
        }
    }

    fn discard_edits(&mut self) {
        self.markup = None;
        self.crop = None;
        if self.is_modified() {
            self.shown = None;
        }
    }

    fn start_crop(&mut self) {
        if self.markup.is_some() {
            self.exit_markup();
        }
        let Some(shown) = &self.shown else { return };
        if self.current_path() != Some(shown.path.as_path()) {
            return;
        }
        let (w, h) = (shown.image.width() as f32, shown.image.height() as f32);
        self.zoom = None;
        self.pan = Vec2::ZERO;
        // Start with the whole picture selected.
        self.crop = Some(CropState { rect: Rect::from_min_size(Pos2::ZERO, vec2(w, h)), aspect: CropAspect::Free, landscape: w >= h, drag: None });
        if self.view == ViewMode::Grid {
            self.view = self.last_view;
        }
    }

    /// X in crop mode: turn the crop box between portrait and landscape and turn the
    /// presets with it. The box keeps its current size with width and height swapped
    /// (a 600 × 400 box becomes 400 × 600), centred where it was; it only shrinks, keeping
    /// that shape, if the turned box wouldn't fit inside the picture (e.g. the full image).
    fn turn_crop(&mut self) {
        let Some(shown) = &self.shown else { return };
        let img = vec2(shown.image.width() as f32, shown.image.height() as f32);
        let Some(crop) = &mut self.crop else { return };
        crop.landscape = !crop.landscape;
        crop.drag = None;
        let turned = vec2(crop.rect.height(), crop.rect.width()).max(vec2(1.0, 1.0));
        let k = (img.x / turned.x).min(img.y / turned.y).min(1.0);
        let size = turned * k;
        let half = size / 2.0;
        let c = crop.rect.center();
        let center = pos2(c.x.clamp(half.x, img.x - half.x), c.y.clamp(half.y, img.y - half.y));
        crop.rect = Rect::from_center_size(center, size);
    }

    fn apply_crop(&mut self) {
        let Some(crop) = self.crop.take() else { return };
        let r = crop.rect;
        let (x, y) = (r.min.x.round().max(0.0) as u32, r.min.y.round().max(0.0) as u32);
        let (w, h) = (r.width().round().max(1.0) as u32, r.height().round().max(1.0) as u32);
        self.edit(|img| {
            let x = x.min(img.width() - 1);
            let y = y.min(img.height() - 1);
            img.crop_imm(x, y, w.min(img.width() - x), h.min(img.height() - y))
        });
    }

    fn start_markup(&mut self) {
        let Some(shown) = &self.shown else { return };
        if self.current_path() != Some(shown.path.as_path()) {
            return;
        }
        self.crop = None;
        if self.view == ViewMode::Grid {
            self.view = self.last_view;
        }
        if self.mprefs.font.is_empty() {
            self.mprefs.font = markup::default_font();
        }
        if self.markup.is_none() {
            self.markup = Some(MarkupState::new(Tool::Pen));
        }
    }

    /// Leave markup mode, keeping the markups as unsaved edits.
    fn exit_markup(&mut self) {
        self.commit_text();
        self.markup = None;
    }

    // ------------------------------------------------------------------
    // Saving (never touches the original unless the person chooses to)
    // ------------------------------------------------------------------

    /// "name.jpg" -> "name-iv.jpg" in the working folder (PNG when the type can't be written).
    fn default_save_path(&self) -> Option<PathBuf> {
        let shown = self.shown.as_ref()?;
        let dir = shown.path.parent()?.to_path_buf();
        let stem = shown.path.file_stem()?.to_string_lossy().into_owned();
        let ext = if loader::can_save_as_is(&shown.path) {
            shown.path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or("png".into())
        } else {
            "png".into()
        };
        Some(dir.join(format!("{stem}-iv.{ext}")))
    }

    /// The next free "name-iv-2.ext" style name.
    fn keep_both_path(target: &Path) -> PathBuf {
        let dir = target.parent().unwrap_or(Path::new("."));
        let stem = target.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = target.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or("png".into());
        (2..10_000).map(|n| dir.join(format!("{stem}-{n}.{ext}"))).find(|p| !p.exists()).unwrap_or_else(|| target.to_path_buf())
    }

    /// Remove the picture from disk and from the list. The next picture is shown.
    fn delete_file(&mut self, path: PathBuf) {
        if let Err(e) = std::fs::remove_file(&path) {
            self.toast(format!("Couldn't delete: {e}"), true);
            return;
        }
        let name = loader::file_name(&path);
        let idx = self.by_path.get(&path).copied();
        self.cache.remove(&path);
        self.inflight.remove(&path);
        if self.pending_show.as_ref().is_some_and(|(p, _, _)| p == &path) {
            self.pending_show = None;
        }
        if self.shown.as_ref().is_some_and(|s| s.path == path) {
            self.shown = None;
        }
        if self.error.as_ref().is_some_and(|(p, _)| p == &path) {
            self.error = None;
        }
        self.markup = None;
        self.crop = None;
        if let Some(i) = idx {
            if self.entries.get(i).is_some_and(|e| e.path == path) {
                self.entries.remove(i);
            }
        } else if let Some(i) = self.entries.iter().position(|e| e.path == path) {
            self.entries.remove(i);
        }
        self.by_path = self.entries.iter().enumerate().map(|(i, e)| (e.path.clone(), i)).collect();
        self.toast(format!("Deleted {name}"), false);
        if self.entries.is_empty() {
            self.index = 0;
            return;
        }
        let next = idx.unwrap_or(self.index).min(self.entries.len() - 1);
        self.select(next);
    }

    fn save_default(&mut self, after: Option<AfterSave>) {
        if let Some(target) = self.default_save_path() {
            self.save_to(target, after, false);
        }
    }

    fn open_save_as(&mut self, after: Option<AfterSave>) {
        let Some(target) = self.default_save_path() else { return };
        self.commit_text();
        self.dialog = Some(Dialog::SaveAs(SaveAsState { name: loader::file_name(&target), choice: SaveChoice::Here, after, error: None }));
    }

    /// Write the edited picture to `target`. Asks before replacing any existing file.
    fn save_to(&mut self, target: PathBuf, after: Option<AfterSave>, confirmed: bool) -> bool {
        self.commit_text();
        if target.exists() && !confirmed {
            self.dialog = Some(Dialog::ConfirmOverwrite { target, after });
            return false;
        }
        let Some(shown) = &self.shown else { return false };
        let picture = markup::flatten(&shown.image, &shown.marks);
        if let Err(e) = loader::save(&picture, &target) {
            self.toast(format!("Couldn't save: {e}"), true);
            return false;
        }
        let original = shown.path.clone();
        let in_working_dir = match (target.parent(), original.parent()) {
            (Some(a), Some(b)) => same_dir(a, b),
            _ => false,
        };
        self.markup = None;
        self.crop = None;
        if same_dir(&target, &original) {
            // Replaced the original: show it fresh from disk.
            self.reload_current();
            self.toast(format!("Saved over {}", loader::file_name(&target)), false);
        } else if in_working_dir {
            // A new copy next to the original joins the list, in sort order, and is shown.
            self.shown = None;
            if !self.by_path.contains_key(&target) {
                self.entries.push(Entry::new(target.clone()));
            } else if let Some(&i) = self.by_path.get(&target) {
                let fresh = Entry::new(target.clone());
                self.entries[i].modified = fresh.modified;
                self.entries[i].created = fresh.created;
                self.entries[i].taken = None;
            }
            self.cache.remove(&target);
            self.sort_entries();
            self.refresh_thumb(&target);
            if let Some(&i) = self.by_path.get(&target) {
                self.select(i);
            }
            self.toast(format!("Saved {}", loader::file_name(&target)), false);
        } else {
            // Saved elsewhere: the list stays as it is and the original is shown unedited.
            self.reload_current();
            self.toast(format!("Saved to {}", target.display()), false);
        }
        if let Some(a) = after {
            self.run_after(a);
        }
        true
    }

    fn run_after(&mut self, after: AfterSave) {
        match after {
            AfterSave::GotoPath(p) => {
                if let Some(&i) = self.by_path.get(&p) {
                    self.select(i);
                }
            }
            AfterSave::Open(p) => self.open_paths(p),
            AfterSave::Slideshow => self.start_slideshow_now(),
            AfterSave::Quit => {
                self.allow_close = true;
                self.dialog = None;
                self.pending_close = true;
            }
        }
    }

    fn toast(&mut self, text: impl Into<String>, warn: bool) {
        self.toasts.push(Toast { text: text.into(), until: f64::NAN, warn });
    }

    fn all_editors(&self) -> Vec<Editor> {
        let mut v = self.detected_editors.clone();
        for e in &self.settings.custom_editors {
            if !v.contains(e) {
                v.push(e.clone());
            }
        }
        v
    }

    fn pick_editor_program(&mut self) -> Option<Editor> {
        #[allow(unused_mut)]
        let mut d = rfd::FileDialog::new().set_title("Choose a photo editor");
        #[cfg(windows)]
        {
            d = d.add_filter("Programs", &["exe"]);
            if let Ok(pf) = std::env::var("ProgramFiles") {
                d = d.set_directory(pf);
            }
        }
        #[cfg(not(windows))]
        {
            d = d.set_directory("/usr/bin");
        }
        let path = d.pick_file()?;
        let editor = Editor { name: editors::name_from_path(&path), command: path.to_string_lossy().into_owned() };
        if !self.settings.custom_editors.contains(&editor) && !self.detected_editors.contains(&editor) {
            self.settings.custom_editors.push(editor.clone());
        }
        Some(editor)
    }

    fn launch_editor(&mut self, editor: Editor) {
        let Some(path) = self.current_path().map(|p| p.to_path_buf()) else { return };
        if self.is_modified() {
            self.toast("Opening the saved file — your unsaved edits here aren't included.", true);
        }
        match editors::open_in(&editor, &path) {
            Ok(()) => {
                self.toast(format!("Opened in {}", editor.name), false);
                self.settings.preferred_editor = Some(editor.name.clone());
            }
            Err(e) => self.toast(e, true),
        }
    }

    fn request_open(&mut self, paths: Vec<PathBuf>) {
        if self.is_modified() {
            self.dialog = Some(Dialog::Unsaved(AfterSave::Open(paths)));
        } else {
            self.open_paths(paths);
        }
    }

    /// Fill the screen (slideshow, F11) or return to the normal window, without a blink.
    fn fill_screen(&mut self, ctx: &egui::Context, on: bool) {
        crate::screen::set_filled(ctx, on, self.monitor, &mut self.screen_saved);
    }

    fn zoom_by(&mut self, factor: f32) {
        let current = self.zoom.unwrap_or(self.last_fit);
        self.zoom = Some((current * factor).clamp(0.02, 32.0));
    }

    fn show_details(&mut self) {
        let Some(path) = self.current_path().map(|p| p.to_path_buf()) else { return };
        let (w, h) = match self.shown.as_ref().filter(|s| s.path == path) {
            Some(s) => (Some(s.image.width()), Some(s.image.height())),
            None => match image::image_dimensions(&path) {
                Ok((w, h)) => (Some(w), Some(h)),
                Err(_) => (None, None),
            },
        };
        let d = meta::details(&path, w, h, &loader::format_label(&path));
        self.dialog = Some(Dialog::Details(d));
    }

    // ------------------------------------------------------------------
    // Applying actions
    // ------------------------------------------------------------------

    fn apply(&mut self, ctx: &egui::Context, action: Action) {
        // Choosing another tool or menu option closes the markup bar.
        let keeps_markup = matches!(
            action,
            Action::ToggleMarkup
                | Action::StartMarkup
                | Action::Undo
                | Action::ZoomIn
                | Action::ZoomOut
                | Action::ZoomFit
                | Action::ZoomActual
                | Action::Next
                | Action::Prev
                | Action::Goto(_)
                | Action::First
                | Action::Last
                | Action::CopyPath
                | Action::ToggleFullscreen
        );
        if !keeps_markup && self.markup.is_some() {
            self.exit_markup();
        }
        match action {
            Action::OpenFiles => {
                let exts = loader::all_extensions();
                let mut d = rfd::FileDialog::new().set_title("Open pictures").add_filter("All pictures", &exts).add_filter("All files", &["*"]);
                if let Some(dir) = &self.settings.last_dir {
                    d = d.set_directory(dir);
                }
                if let Some(files) = d.pick_files() {
                    self.request_open(files);
                }
            }
            Action::OpenFolder => {
                let mut d = rfd::FileDialog::new().set_title("Open a folder of pictures");
                if let Some(dir) = &self.settings.last_dir {
                    d = d.set_directory(dir);
                }
                if let Some(dir) = d.pick_folder() {
                    self.request_open(vec![dir]);
                }
            }
            Action::OpenPaths(p) => self.request_open(p),
            Action::Goto(i) => self.go_to(i),
            Action::Next => self.step(1),
            Action::Prev => self.step(-1),
            Action::First => self.go_to(0),
            Action::Last => self.go_to(self.entries.len().saturating_sub(1)),
            Action::SetView(v) => {
                if v != ViewMode::Grid {
                    self.last_view = v;
                } else {
                    self.crop = None;
                }
                self.view = v;
                self.scroll_strip_to_current = true;
                self.scroll_grid_to_current = true;
            }
            Action::RotateLeft => self.edit(|i| i.rotate270()),
            Action::RotateRight => self.edit(|i| i.rotate90()),
            Action::FlipH => self.edit(|i| i.fliph()),
            Action::FlipV => self.edit(|i| i.flipv()),
            Action::StartCrop => {
                if self.crop.is_some() {
                    self.crop = None;
                } else {
                    self.start_crop();
                }
            }
            Action::ApplyCrop => self.apply_crop(),
            Action::CancelCrop => self.crop = None,
            Action::TurnCrop => self.turn_crop(),
            Action::ToggleMarkup => {
                if self.markup.is_some() {
                    self.exit_markup();
                } else {
                    self.start_markup();
                }
            }
            Action::StartMarkup => self.start_markup(),
            Action::ExitMarkup => self.exit_markup(),
            Action::Undo => self.undo(),
            Action::Save => {
                if self.is_modified() {
                    self.dialog = Some(Dialog::ConfirmSave);
                } else {
                    self.toast("There are no edits to save yet.", false);
                }
            }
            Action::SaveAs => self.open_save_as(None),
            Action::Delete => {
                if let Some(path) = self.current_path().map(|p| p.to_path_buf()) {
                    self.dialog = Some(Dialog::ConfirmDelete { path });
                }
            }
            Action::ZoomIn => self.zoom_by(1.25),
            Action::ZoomOut => self.zoom_by(1.0 / 1.25),
            Action::ZoomFit => {
                self.zoom = None;
                self.pan = Vec2::ZERO;
            }
            Action::ZoomActual => {
                self.zoom = Some(1.0);
                self.pan = Vec2::ZERO;
            }
            Action::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                self.fill_screen(ctx, self.fullscreen);
            }
            Action::StartSlideshow => {
                if self.entries.is_empty() {
                    return;
                }
                if self.is_modified() {
                    self.dialog = Some(Dialog::Unsaved(AfterSave::Slideshow));
                } else {
                    self.start_slideshow_now();
                }
            }
            Action::StopSlideshow => self.stop_slideshow(ctx),
            Action::SetSort(k) => {
                self.settings.sort_key = k;
                self.sort_entries();
            }
            Action::ToggleSortDir => {
                self.settings.sort_desc = !self.settings.sort_desc;
                self.sort_entries();
            }
            Action::EditIn(e) => self.launch_editor(e),
            Action::EditInPreferred => {
                let all = self.all_editors();
                let pick = self
                    .settings
                    .preferred_editor
                    .as_ref()
                    .and_then(|n| all.iter().find(|e| &e.name == n).cloned())
                    .or_else(|| all.first().cloned());
                match pick {
                    Some(e) => self.launch_editor(e),
                    None => {
                        if let Some(e) = self.pick_editor_program() {
                            self.launch_editor(e);
                        }
                    }
                }
            }
            Action::EditInOther => {
                if let Some(e) = self.pick_editor_program() {
                    self.launch_editor(e);
                }
            }
            Action::OpenWithDialog | Action::OpenDefault | Action::ShowInFolder => {
                if let Some(p) = self.current_path().map(|p| p.to_path_buf()) {
                    let r = match action {
                        Action::OpenWithDialog => editors::open_with_dialog(&p),
                        Action::OpenDefault => editors::open_default(&p),
                        _ => editors::show_in_folder(&p),
                    };
                    if let Err(e) = r {
                        self.toast(e, true);
                    }
                }
            }
            Action::CopyPath => {
                if let Some(p) = self.current_path() {
                    ctx.copy_text(p.display().to_string());
                    self.toast("File path copied", false);
                }
            }
            Action::ShowDetails => self.show_details(),
            Action::ShowPrefs => self.dialog = Some(Dialog::Prefs),
            Action::ShowAbout => self.dialog = Some(Dialog::About),
            Action::ShowShortcuts => self.dialog = Some(Dialog::Shortcuts),
        }
    }

    // ------------------------------------------------------------------
    // Input
    // ------------------------------------------------------------------

    fn handle_keys(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if ctx.egui_wants_keyboard_input() || self.dialog.is_some() {
            return;
        }
        let grid = self.view == ViewMode::Grid;
        let cropping = self.crop.is_some();
        let marking = self.markup.is_some();
        let has_selection = self.markup.as_ref().is_some_and(|m| m.selected.is_some());
        let cols = self.grid_cols.max(1) as i64;
        let n = self.entries.len() as i64;
        let index = self.index as i64;
        let last_view = self.last_view;
        let view = self.view;
        let fullscreen = self.fullscreen;
        let mut delete_selected = false;
        let mut deselect = false;
        let mut thumb_steps = 0.0f32;
        ctx.input_mut(|i| {
            let cmd = egui::Modifiers::COMMAND;
            let shift_cmd = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
            let none = egui::Modifiers::NONE;
            let shift = egui::Modifiers::SHIFT;
            let mut key = |m: egui::Modifiers, k: Key| i.consume_key(m, k);
            if key(shift_cmd, Key::O) {
                actions.push(Action::OpenFolder);
            }
            if key(cmd, Key::O) {
                actions.push(Action::OpenFiles);
            }
            if key(shift_cmd, Key::S) {
                actions.push(Action::SaveAs);
            }
            if key(cmd, Key::S) {
                actions.push(Action::Save);
            }
            if key(cmd, Key::Z) {
                actions.push(Action::Undo);
            }
            if marking {
                if key(none, Key::Enter) {
                    deselect = true;
                }
                if has_selection && (key(none, Key::Delete) || key(none, Key::Backspace)) {
                    delete_selected = true;
                }
                if key(none, Key::Escape) {
                    if has_selection {
                        deselect = true;
                    } else {
                        actions.push(Action::ExitMarkup);
                    }
                }
            }
            if !grid && !cropping {
                for k in [Key::ArrowRight, Key::PageDown] {
                    if key(none, k) {
                        actions.push(Action::Next);
                    }
                }
                for k in [Key::ArrowLeft, Key::PageUp] {
                    if key(none, k) {
                        actions.push(Action::Prev);
                    }
                }
                if !marking {
                    if key(none, Key::Space) {
                        actions.push(Action::Next);
                    }
                    if key(none, Key::Backspace) {
                        actions.push(Action::Prev);
                    }
                }
            }
            if key(none, Key::Home) {
                actions.push(Action::First);
            }
            if key(none, Key::End) {
                actions.push(Action::Last);
            }
            if key(none, Key::Plus) || key(none, Key::Equals) || key(cmd, Key::Plus) || key(cmd, Key::Equals) {
                actions.push(Action::ZoomIn);
            }
            if key(none, Key::Minus) || key(cmd, Key::Minus) {
                actions.push(Action::ZoomOut);
            }
            if key(none, Key::Num0) || key(cmd, Key::Num0) {
                actions.push(Action::ZoomFit);
            }
            if key(none, Key::Num1) {
                actions.push(Action::ZoomActual);
            }
            if key(shift, Key::R) || key(none, Key::L) {
                actions.push(Action::RotateLeft);
            }
            if key(none, Key::R) {
                actions.push(Action::RotateRight);
            }
            if key(none, Key::H) {
                actions.push(Action::FlipH);
            }
            if key(none, Key::C) {
                actions.push(Action::StartCrop);
            }
            if key(none, Key::M) {
                actions.push(Action::ToggleMarkup);
            }
            if key(none, Key::I) {
                actions.push(Action::ShowDetails);
            }
            if key(none, Key::E) {
                actions.push(Action::EditInPreferred);
            }
            if !cropping && !marking && (grid || view == ViewMode::Filmstrip) {
                if key(cmd, Key::ArrowUp) {
                    thumb_steps += 1.0;
                }
                if key(cmd, Key::ArrowDown) {
                    thumb_steps -= 1.0;
                }
            }
            if key(none, Key::G) {
                actions.push(Action::SetView(if grid { last_view } else { ViewMode::Grid }));
            }
            if key(none, Key::F) {
                actions.push(Action::SetView(if view == ViewMode::Filmstrip { ViewMode::Single } else { ViewMode::Filmstrip }));
            }
            if key(none, Key::F5) {
                actions.push(Action::StartSlideshow);
            }
            if key(none, Key::F11) {
                actions.push(Action::ToggleFullscreen);
            }
            if key(shift, Key::Slash) || key(none, Key::F1) {
                actions.push(Action::ShowShortcuts);
            }
            if cropping {
                if key(none, Key::Enter) {
                    actions.push(Action::ApplyCrop);
                }
                if key(none, Key::Escape) {
                    actions.push(Action::CancelCrop);
                }
                if key(none, Key::X) {
                    actions.push(Action::TurnCrop);
                }
            } else if grid {
                let mut d = 0i64;
                if key(none, Key::ArrowRight) {
                    d = 1;
                }
                if key(none, Key::ArrowLeft) {
                    d = -1;
                }
                if key(none, Key::ArrowDown) {
                    d = cols;
                }
                if key(none, Key::ArrowUp) {
                    d = -cols;
                }
                if d != 0 && n > 0 {
                    actions.push(Action::Goto((index + d).clamp(0, n - 1) as usize));
                }
                if key(none, Key::Enter) || key(none, Key::Escape) {
                    actions.push(Action::SetView(last_view));
                }
            } else if !marking && fullscreen && key(none, Key::Escape) {
                actions.push(Action::ToggleFullscreen);
            }
        });
        if deselect {
            self.commit_text();
            if let Some(m) = &mut self.markup {
                m.selected = None;
            }
        }
        if delete_selected {
            self.delete_selected_mark();
        }
        if thumb_steps != 0.0 {
            self.nudge_thumb_size(thumb_steps);
        }
    }

    /// Grow or shrink the grid tiles or the filmstrip. `steps` > 0 makes them larger.
    fn nudge_thumb_size(&mut self, steps: f32) {
        match self.view {
            ViewMode::Grid => {
                self.settings.grid_size = (self.settings.grid_size + steps * 18.0).clamp(96.0, 320.0);
            }
            ViewMode::Filmstrip => {
                self.settings.strip_scale = (self.settings.strip_scale + steps * 0.1).clamp(1.0, 2.0);
            }
            ViewMode::Single => {}
        }
    }

    /// The mouse wheel moves between pictures. Ctrl + wheel zooms the picture,
    /// except over the filmstrip (that resizes the strip) and in the grid (that resizes tiles).
    fn handle_wheel(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if self.crop.is_some() || self.markup.is_some() || self.dialog.is_some() || ctx.any_popup_open() {
            return;
        }
        if self.view == ViewMode::Grid {
            let lines = ctrl_wheel_lines(ctx);
            if lines != 0.0 {
                self.nudge_thumb_size(lines);
            }
        }
        if self.view == ViewMode::Grid {
            return;
        }
        if !self.pointer_over_viewer {
            return;
        }
        let now = ctx.input(|i| i.time);
        let delta = wheel_lines(ctx);
        if delta == 0.0 {
            return;
        }
        if (self.wheel_acc > 0.0) != (delta > 0.0) {
            self.wheel_acc = 0.0;
        }
        self.wheel_acc += delta;
        if self.wheel_acc.abs() >= 0.9 && now - self.last_wheel_nav > 0.06 {
            actions.push(if self.wheel_acc < 0.0 { Action::Next } else { Action::Prev });
            self.wheel_acc = 0.0;
            self.last_wheel_nav = now;
        }
    }

    fn handle_drops(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            actions.push(Action::OpenPaths(dropped));
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        ctx.request_repaint();
        self.frames_drawn += 1;
        if self.shot_done.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let thumbs_ready = self.view == ViewMode::Single || self.entries.iter().all(|e| !matches!(e.thumb, Thumb::Pending | Thumb::None));
        let ready = (self.shown.is_some() && thumbs_ready) || self.entries.is_empty() || self.error.is_some();
        if !self.shot_requested && self.frames_drawn >= 120 && (ready || self.frames_drawn > 900) {
            self.shot_requested = true;
            let done = self.shot_done.clone();
            let ctx2 = ctx.clone();
            ctx.request_screenshot(move |img| {
                let [w, h] = img.size;
                let mut rgba = Vec::with_capacity(w * h * 4);
                for c in &img.pixels {
                    let [r, g, b, _] = c.to_array();
                    rgba.extend_from_slice(&[r, g, b, 255]);
                }
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
                    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    if let Err(e) = buf.save(&path) {
                        eprintln!("Couldn't save screenshot: {e}");
                    }
                }
                done.store(true, Ordering::SeqCst);
                ctx2.request_repaint();
            });
        }
    }

    /// Test hooks for checking screens without clicking (`--view ...`).
    fn run_start_mode(&mut self, ctx: &egui::Context) {
        if self.start_mode.is_none() || self.shown.is_none() {
            return;
        }
        let mode = self.start_mode.take().unwrap_or_default();
        match mode.as_str() {
            "crop" => self.start_crop(),
            "crop-resized-turned" => {
                self.start_crop();
                if let Some(c) = &mut self.crop {
                    c.rect = Rect::from_min_size(pos2(300.0, 200.0), vec2(500.0, 300.0));
                }
                self.turn_crop();
            }
            "crop-turned" => {
                self.start_crop();
                self.turn_crop();
            }
            "markup" => {
                self.start_markup();
                markup_ui::add_demo_marks(self);
            }
            "slideshow" => self.start_slideshow_now(),
            "splash" => {
                self.start_slideshow_now();
                if let Some(s) = &mut self.slideshow {
                    s.phase = slideshow::ShowPhase::Splash { since: None };
                    s.hold_splash = true;
                }
            }
            "slideshow-paused" => {
                self.start_slideshow_now();
                if let Some(s) = &mut self.slideshow {
                    s.playing = false;
                }
            }
            "details" => self.show_details(),
            "about" => self.dialog = Some(Dialog::About),
            "shortcuts" => self.dialog = Some(Dialog::Shortcuts),
            "prefs" => self.dialog = Some(Dialog::Prefs),
            "unsaved" | "replace" => {
                self.edit(|i| i.rotate90());
                let next = self.entries.get(1).map(|e| e.path.clone()).unwrap_or_default();
                self.dialog = Some(if mode == "unsaved" {
                    Dialog::Unsaved(AfterSave::GotoPath(next))
                } else {
                    Dialog::ConfirmOverwrite { target: next, after: None }
                });
            }
            "saveas" => {
                self.edit(|i| i.rotate90());
                self.open_save_as(None);
            }
            "confirm-save" => {
                self.edit(|i| i.rotate90());
                self.dialog = Some(Dialog::ConfirmSave);
            }
            "confirm-delete" => {
                if let Some(path) = self.current_path().map(|p| p.to_path_buf()) {
                    self.dialog = Some(Dialog::ConfirmDelete { path });
                }
            }
            _ => {}
        }
        let _ = ctx;
    }

    fn animate(&mut self, ctx: &egui::Context) {
        let Some(s) = &mut self.shown else { return };
        if s.frames.is_empty() || self.crop.is_some() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let delay = s.frames[s.frame].1.as_secs_f64();
        if now - s.frame_started >= delay {
            s.frame = (s.frame + 1) % s.frames.len();
            s.frame_started = now;
        }
        let left = (s.frame_started + s.frames[s.frame].1.as_secs_f64() - now).max(0.005);
        ctx.request_repaint_after(Duration::from_secs_f64(left));
    }

    fn update_title(&self, ctx: &egui::Context) {
        let title = match self.entries.get(self.index) {
            Some(e) => format!("{}{} — ImageViewer", if self.is_modified() { "● " } else { "" }, e.name),
            None => "ImageViewer".to_string(),
        };
        if ctx.data(|d| d.get_temp::<String>(Id::unique("title"))) != Some(title.clone()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            ctx.data_mut(|d| d.insert_temp(Id::unique("title"), title));
        }
    }
}

/// Wheel movement this frame in "notches" (positive = up / left), ignoring Ctrl + wheel.
fn wheel_lines(ctx: &egui::Context) -> f32 {
    wheel_lines_filtered(ctx, false)
}

/// Ctrl + wheel in "notches" (positive = up / left). Used to resize the grid and filmstrip.
fn ctrl_wheel_lines(ctx: &egui::Context) -> f32 {
    wheel_lines_filtered(ctx, true)
}

fn wheel_lines_filtered(ctx: &egui::Context, ctrl: bool) -> f32 {
    let mut delta = 0.0f32;
    ctx.input(|i| {
        for ev in &i.events {
            if let egui::Event::MouseWheel { unit, delta: d, modifiers, .. } = ev {
                let held = modifiers.command || modifiers.ctrl;
                if held != ctrl {
                    continue;
                }
                let v = if d.y.abs() >= d.x.abs() { d.y } else { d.x };
                delta += match unit {
                    egui::MouseWheelUnit::Line => v,
                    egui::MouseWheelUnit::Page => v * 3.0,
                    egui::MouseWheelUnit::Point => v / 50.0,
                };
            }
        }
    });
    delta
}

impl eframe::App for ImageViewer {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.max_tex = ctx.input(|i| i.max_texture_side) as u32;
        // Only needed while not filling the screen (afterwards the window *is* the monitor).
        if self.screen_saved.is_none() {
            self.monitor = crate::screen::monitor(frame);
        }
        crate::screen::maintain(&ctx, &mut self.screen_saved);
        crate::screen::style_caption(frame);
        self.poll_loader(&ctx);
        let now = ctx.input(|i| i.time);
        self.check_external_changes(now);
        self.animate(&ctx);
        self.run_start_mode(&ctx);

        if self.pending_close {
            self.pending_close = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.is_modified() && !self.allow_close && self.screenshot.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::Unsaved(AfterSave::Quit));
        }
        // Clicking outside the app hides markup handles.
        if self.screenshot.is_none() && ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(false)))) {
            self.commit_text();
            if let Some(m) = &mut self.markup {
                m.selected = None;
            }
        }

        let mut actions = Vec::new();
        // Keep the viewer painted under the opening and closing fades, so the
        // fullscreen resize happens behind a cover instead of blinking the picture.
        let viewer_under_slideshow = self.slideshow_viewer_under(now);
        if viewer_under_slideshow {
            self.draw(ui, &mut actions);
            actions.clear();
        }
        if self.slideshow.is_some() {
            self.slideshow_ui(ui, &mut actions);
        } else {
            self.handle_keys(&ctx, &mut actions);
            self.handle_wheel(&ctx, &mut actions);
            self.handle_drops(&ctx, &mut actions);
            self.draw(ui, &mut actions);
        }
        self.dialogs(&ctx);
        self.draw_toasts(&ctx);

        for a in actions {
            self.apply(&ctx, a);
        }
        self.update_title(&ctx);
        self.handle_screenshot(&ctx);
    }

    /// The colour behind everything. While the window grows to full screen (or shrinks
    /// back) the system can show a frame or two before the app repaints; making that
    /// colour match the splash (black) or the app (dark) keeps it from flashing.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = match self.slideshow.as_ref().map(|s| s.phase) {
            Some(slideshow::ShowPhase::Cover { .. }) | Some(slideshow::ShowPhase::FadeOut { .. }) => theme::BG,
            Some(_) => Color32::BLACK,
            None => theme::BG,
        };
        c.to_normalized_gamma_f32()
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.screenshot.is_none() {
            eframe::set_value(storage, SETTINGS_KEY, &self.settings);
        }
    }
}

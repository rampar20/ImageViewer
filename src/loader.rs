//! Decoding of every supported image format, plus a small pool of background
//! workers that decode full images and thumbnails without freezing the UI.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, RgbaImage};

/// File extensions handled by the plain `image` crate.
const RASTER_EXTS: &[&str] = &[
    "png", "apng", "jpg", "jpeg", "jpe", "jfif", "pjpeg", "pjp", "gif", "webp", "bmp", "dib",
    "ico", "tif", "tiff", "tga", "icb", "vda", "vst", "dds", "hdr", "rgbe", "exr", "pbm", "pgm",
    "ppm", "pnm", "pam", "ff", "farbfeld", "qoi",
];
const VECTOR_EXTS: &[&str] = &["svg", "svgz"];
const LAYERED_EXTS: &[&str] = &["psd"];
const JXL_EXTS: &[&str] = &["jxl"];
/// Camera RAW formats decoded through rawloader/imagepipe.
const RAW_EXTS: &[&str] = &[
    "dng", "cr2", "crw", "nef", "nrw", "arw", "srf", "sr2", "orf", "rw2", "raf", "pef", "srw",
    "kdc", "dcs", "dcr", "mrw", "3fr", "erf", "mef", "mos", "iiq", "rwl", "ari",
];

/// Formats opened through a converter already installed on the computer
/// (libheif, ImageMagick or ffmpeg), since no pure-Rust decoder exists yet.
const EXTERNAL_EXTS: &[&str] = &["heic", "heif", "hif", "avif"];

pub fn all_extensions() -> Vec<&'static str> {
    let mut v = Vec::new();
    for list in [RASTER_EXTS, VECTOR_EXTS, LAYERED_EXTS, JXL_EXTS, RAW_EXTS, EXTERNAL_EXTS] {
        v.extend_from_slice(list);
    }
    v
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn is_supported(path: &Path) -> bool {
    let e = ext_of(path);
    !e.is_empty() && all_extensions().contains(&e.as_str())
}

pub fn format_label(path: &Path) -> String {
    let e = ext_of(path);
    if RAW_EXTS.contains(&e.as_str()) {
        format!("{} (RAW)", e.to_uppercase())
    } else {
        e.to_uppercase()
    }
}

/// One frame of an animation, ready for the screen.
pub struct Frame {
    pub image: egui::ColorImage,
    pub delay: Duration,
}

/// A fully decoded picture.
pub struct Decoded {
    pub image: DynamicImage,
    /// Present only for animated images with more than one frame.
    pub frames: Vec<Frame>,
}

/// Decode a picture at full size, applying EXIF orientation.
pub fn decode(path: &Path) -> Result<Decoded, String> {
    let e = ext_of(path);
    let still = |image| Ok(Decoded { image, frames: Vec::new() });
    if VECTOR_EXTS.contains(&e.as_str()) {
        return still(decode_svg(path, 2048)?);
    }
    if LAYERED_EXTS.contains(&e.as_str()) {
        return still(decode_psd(path)?);
    }
    if JXL_EXTS.contains(&e.as_str()) {
        return still(decode_jxl(path)?);
    }
    if EXTERNAL_EXTS.contains(&e.as_str()) {
        // Some AVIF files carry no animation and the image crate may learn them later; try it first.
        return match decode_raster(path, false) {
            Ok(d) => Ok(d),
            Err(_) => still(decode_external(path)?),
        };
    }
    if RAW_EXTS.contains(&e.as_str()) {
        // Some "raw" files (e.g. DNG/TIFF based) are readable by the image crate as a fallback.
        return match decode_raw(path, 0) {
            Ok(img) => still(img),
            Err(err) => decode_raster(path, true).map_err(|_| err),
        };
    }
    decode_raster(path, true)
}

/// Decode a small preview (at most `max` pixels on the long side).
pub fn decode_thumbnail(path: &Path, max: u32) -> Result<DynamicImage, String> {
    let e = ext_of(path);
    let img = if VECTOR_EXTS.contains(&e.as_str()) {
        decode_svg(path, max)?
    } else if RAW_EXTS.contains(&e.as_str()) {
        match decode_raw(path, max as usize) {
            Ok(i) => i,
            Err(err) => decode_raster(path, false).map_err(|_| err)?.image,
        }
    } else {
        decode(path).map(|d| d.image).or_else(|err| {
            if JXL_EXTS.contains(&e.as_str()) || LAYERED_EXTS.contains(&e.as_str()) {
                Err(err)
            } else {
                decode_raster(path, false).map(|d| d.image)
            }
        })?
    };
    Ok(img.thumbnail(max, max))
}

fn decode_raster(path: &Path, animations: bool) -> Result<Decoded, String> {
    let mut reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    reader.no_limits();
    let format = reader.format();

    if animations {
        if let Some(fmt) = format {
            if let Some(decoded) = try_animation(path, fmt) {
                return Ok(decoded);
            }
        }
    }

    let mut decoder = reader.into_decoder().map_err(|e| friendly(e, path))?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| friendly(e, path))?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    Ok(Decoded { image: img, frames: Vec::new() })
}

fn friendly(e: image::ImageError, path: &Path) -> String {
    match e {
        image::ImageError::Unsupported(_) => {
            format!("{} files can't be opened yet.", format_label(path))
        }
        other => other.to_string(),
    }
}

const MAX_FRAMES: usize = 400;

fn try_animation(path: &Path, fmt: ImageFormat) -> Option<Decoded> {
    let open = || File::open(path).ok().map(BufReader::new);
    let frames: Vec<image::Frame> = match fmt {
        ImageFormat::Gif => {
            let dec = image::codecs::gif::GifDecoder::new(open()?).ok()?;
            dec.into_frames().take(MAX_FRAMES).collect::<Result<_, _>>().ok()?
        }
        ImageFormat::WebP => {
            let dec = image::codecs::webp::WebPDecoder::new(open()?).ok()?;
            if !dec.has_animation() {
                return None;
            }
            dec.into_frames().take(MAX_FRAMES).collect::<Result<_, _>>().ok()?
        }
        ImageFormat::Png => {
            let dec = image::codecs::png::PngDecoder::new(open()?).ok()?;
            if !dec.is_apng().ok()? {
                return None;
            }
            dec.apng().ok()?.into_frames().take(MAX_FRAMES).collect::<Result<_, _>>().ok()?
        }
        _ => return None,
    };
    if frames.len() < 2 {
        return None;
    }
    let first = DynamicImage::ImageRgba8(frames[0].buffer().clone());
    let frames = frames
        .into_iter()
        .map(|f| {
            let (num, den) = f.delay().numer_denom_ms();
            let ms = if den == 0 { 100 } else { (num / den).max(20) };
            let buf = f.into_buffer();
            Frame { image: rgba_to_color_image(&buf), delay: Duration::from_millis(ms as u64) }
        })
        .collect();
    Some(Decoded { image: first, frames })
}

pub fn fontdb() -> Arc<resvg::usvg::fontdb::Database> {
    static DB: OnceLock<Arc<resvg::usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = resvg::usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
    .clone()
}

fn decode_svg(path: &Path, long_side: u32) -> Result<DynamicImage, String> {
    use resvg::{tiny_skia, usvg};
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut opt = usvg::Options::default();
    opt.resources_dir = path.parent().map(|p| p.to_path_buf());
    opt.fontdb = fontdb();
    let tree = usvg::Tree::from_data(&data, &opt).map_err(|e| format!("SVG error: {e}"))?;
    let size = tree.size();
    let (w, h) = (size.width().max(1.0), size.height().max(1.0));
    // Render vectors crisply: scale so the long side is at least `long_side` pixels.
    let scale = (long_side as f32 / w.max(h)).max(1.0).min(16.0);
    let (pw, ph) = ((w * scale).ceil() as u32, (h * scale).ceil() as u32);
    let mut pixmap = tiny_skia::Pixmap::new(pw, ph).ok_or("SVG is empty")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let mut rgba = pixmap.take();
    // tiny-skia stores premultiplied alpha.
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let img = RgbaImage::from_raw(pw, ph, rgba).ok_or("SVG buffer error")?;
    Ok(DynamicImage::ImageRgba8(img))
}

fn decode_psd(path: &Path) -> Result<DynamicImage, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let psd = psd::Psd::from_bytes(&bytes).map_err(|e| format!("PSD error: {e}"))?;
    let img = RgbaImage::from_raw(psd.width(), psd.height(), psd.rgba()).ok_or("PSD buffer error")?;
    Ok(DynamicImage::ImageRgba8(img))
}

fn decode_jxl(path: &Path) -> Result<DynamicImage, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut dec = jxl_oxide::integration::JxlDecoder::new(BufReader::new(file))
        .map_err(|e| format!("JPEG XL error: {e}"))?;
    let orientation = dec.orientation().ok();
    let mut img = DynamicImage::from_decoder(dec).map_err(|e| format!("JPEG XL error: {e}"))?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    Ok(img)
}

fn find_tool(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    std::env::split_paths(&path).map(|d| d.join(&exe)).find(|p| p.is_file())
}

/// Convert HEIC/AVIF to a temporary PNG with a tool the person already has.
fn decode_external(path: &Path) -> Result<DynamicImage, String> {
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let out = std::env::temp_dir().join(format!(
        "imageviewer-{}-{}.png",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let input = path.as_os_str();
    let mut first_input = input.to_os_string();
    first_input.push("[0]");
    let candidates: Vec<(&str, Vec<&std::ffi::OsStr>)> = vec![
        ("heif-dec", vec![input, out.as_os_str()]),
        ("heif-convert", vec![input, out.as_os_str()]),
        ("avifdec", vec![input, out.as_os_str()]),
        ("magick", vec![first_input.as_os_str(), out.as_os_str()]),
        ("ffmpeg", vec!["-y".as_ref(), "-loglevel".as_ref(), "error".as_ref(), "-i".as_ref(), input, "-frames:v".as_ref(), "1".as_ref(), out.as_os_str()]),
    ];
    for (tool, args) in candidates {
        let Some(exe) = find_tool(tool) else { continue };
        let mut cmd = Command::new(exe);
        cmd.args(&args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // no console window flash
        }
        if cmd.status().is_ok_and(|s| s.success()) && out.is_file() {
            let img = image::open(&out).map_err(|e| e.to_string());
            let _ = std::fs::remove_file(&out);
            if let Ok(img) = img {
                return Ok(img);
            }
        }
        let _ = std::fs::remove_file(&out);
    }
    Err(format!(
        "{} pictures need a free helper: install libheif, ImageMagick or ffmpeg, then reopen.",
        format_label(path)
    ))
}

fn decode_raw(path: &Path, max: usize) -> Result<DynamicImage, String> {
    // imagepipe can panic on unusual files; keep that from taking the app down.
    let p = path.to_path_buf();
    let result = std::panic::catch_unwind(move || imagepipe::simple_decode_8bit(&p, max, max));
    let srgb = match result {
        Ok(Ok(img)) => img,
        Ok(Err(e)) => return Err(format!("RAW error: {e}")),
        Err(_) => return Err("This RAW file could not be decoded.".into()),
    };
    let img = image::RgbImage::from_raw(srgb.width as u32, srgb.height as u32, srgb.data)
        .ok_or("RAW buffer error")?;
    Ok(DynamicImage::ImageRgb8(img))
}

pub fn rgba_to_color_image(img: &RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    )
}

/// Make a screen-ready image, shrinking it if it exceeds the GPU texture limit.
pub fn to_display(img: &DynamicImage, max_side: u32) -> egui::ColorImage {
    let max_side = max_side.max(512);
    if img.width() > max_side || img.height() > max_side {
        let small = img.resize(max_side, max_side, image::imageops::FilterType::Triangle);
        rgba_to_color_image(&small.to_rgba8())
    } else {
        rgba_to_color_image(&img.to_rgba8())
    }
}

/// Quick look at the file to learn whether it changed on disk.
pub fn modified_time(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

pub fn file_size(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|m| m.len())
}

/// Is the file at least readable? (used for a friendly error before decoding)
#[allow(dead_code)]
pub fn readable(path: &Path) -> bool {
    File::open(path).and_then(|mut f| f.read(&mut [0u8; 1])).is_ok()
}

// ---------------------------------------------------------------------------
// Background workers
// ---------------------------------------------------------------------------

pub const THUMB_SIZE: u32 = 320;

pub enum Job {
    Full { path: PathBuf, generation: u64, max_side: u32 },
    Thumb { path: PathBuf },
}

#[allow(dead_code)]
pub enum JobResult {
    Full {
        path: PathBuf,
        generation: u64,
        result: Result<(Decoded, egui::ColorImage), String>,
    },
    Thumb {
        path: PathBuf,
        result: Result<egui::ColorImage, String>,
    },
}

#[derive(Default)]
struct Queues {
    high: VecDeque<Job>,
    low: VecDeque<Job>,
}

pub struct Loader {
    shared: Arc<(Mutex<Queues>, Condvar)>,
    pub results: Receiver<JobResult>,
}

impl Loader {
    pub fn new(ctx: egui::Context) -> Self {
        let shared = Arc::new((Mutex::new(Queues::default()), Condvar::new()));
        let (tx, rx) = channel();
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 6);
        for i in 0..workers {
            let shared = shared.clone();
            let tx: Sender<JobResult> = tx.clone();
            let ctx = ctx.clone();
            std::thread::Builder::new()
                .name(format!("imageviewer-loader-{i}"))
                .spawn(move || worker(shared, tx, ctx))
                .expect("spawn loader thread");
        }
        Self { shared, results: rx }
    }

    /// Full images jump the queue so the picture you're looking at comes first.
    pub fn request_full(&self, path: PathBuf, generation: u64, max_side: u32, urgent: bool) {
        let (lock, cv) = &*self.shared;
        let mut q = lock.lock().unwrap();
        // Drop stale full-image requests for older generations.
        q.high.retain(|j| !matches!(j, Job::Full { generation: g, .. } if *g < generation && urgent));
        let job = Job::Full { path, generation, max_side };
        if urgent {
            q.high.push_front(job);
        } else {
            q.high.push_back(job);
        }
        cv.notify_one();
    }

    pub fn request_thumb(&self, path: PathBuf) {
        let (lock, cv) = &*self.shared;
        lock.lock().unwrap().low.push_back(Job::Thumb { path });
        cv.notify_one();
    }

    /// Forget queued thumbnails (e.g. when a new folder is opened).
    pub fn clear_thumbs(&self) {
        self.shared.0.lock().unwrap().low.clear();
    }
}

fn worker(shared: Arc<(Mutex<Queues>, Condvar)>, tx: Sender<JobResult>, ctx: egui::Context) {
    loop {
        let job = {
            let (lock, cv) = &*shared;
            let mut q = lock.lock().unwrap();
            loop {
                if let Some(j) = q.high.pop_front().or_else(|| q.low.pop_front()) {
                    break j;
                }
                q = cv.wait(q).unwrap();
            }
        };
        let msg = match job {
            Job::Full { path, generation, max_side } => {
                let result = std::panic::catch_unwind(|| {
                    decode(&path).map(|d| {
                        let disp = to_display(&d.image, max_side);
                        (d, disp)
                    })
                })
                .unwrap_or_else(|_| Err("The decoder crashed on this file.".into()));
                JobResult::Full { path, generation, result }
            }
            Job::Thumb { path } => {
                let result = std::panic::catch_unwind(|| {
                    decode_thumbnail(&path, THUMB_SIZE).map(|t| rgba_to_color_image(&t.to_rgba8()))
                })
                .unwrap_or_else(|_| Err("crashed".into()));
                JobResult::Thumb { path, result }
            }
        };
        if tx.send(msg).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

/// List the supported pictures in a folder, sorted naturally by name.
pub fn scan_folder(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_file() && is_supported(p))
                .collect()
        })
        .unwrap_or_default();
    files.sort_by(|a, b| natural_cmp(&file_name(a), &file_name(b)));
    files
}

pub fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Compare names so that "img2" sorts before "img10".
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = ai.peek().copied().filter(|c| c.is_ascii_digit()) {
                    na.push(c);
                    ai.next();
                }
                let mut nb = String::new();
                while let Some(c) = bi.peek().copied().filter(|c| c.is_ascii_digit()) {
                    nb.push(c);
                    bi.next();
                }
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
                ai.next();
                bi.next();
            }
        }
    }
}

/// Save an edited picture, picking the encoder from the file extension.
pub fn save(img: &DynamicImage, path: &Path) -> Result<(), String> {
    let e = ext_of(path);
    let fmt = ImageFormat::from_extension(&e).ok_or_else(|| {
        format!("Saving as .{e} isn't supported. Use Save As and pick PNG, JPEG, WebP, BMP or TIFF.")
    })?;
    let tmp = path.with_extension(format!("{e}.imageviewer-tmp"));
    let result = (|| -> Result<(), String> {
        let file = File::create(&tmp).map_err(|e| e.to_string())?;
        let mut w = std::io::BufWriter::new(file);
        match fmt {
            ImageFormat::Jpeg => {
                let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, 92);
                img.to_rgb8().write_with_encoder(enc).map_err(|e| e.to_string())?;
            }
            ImageFormat::Gif | ImageFormat::Ico | ImageFormat::WebP | ImageFormat::Qoi => {
                img.to_rgba8().write_to(&mut w, fmt).map_err(|e| e.to_string())?;
            }
            _ => {
                img.write_to(&mut w, fmt).or_else(|_| img.to_rgba8().write_to(&mut w, fmt)).map_err(|e| e.to_string())?;
            }
        }
        use std::io::Write;
        w.flush().map_err(|e| e.to_string())?;
        Ok(())
    })();
    match result {
        Ok(()) => std::fs::rename(&tmp, path).map_err(|e| e.to_string()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Extensions the Save As dialog offers.
pub const SAVE_FORMATS: &[(&str, &[&str])] = &[
    ("PNG", &["png"]),
    ("JPEG", &["jpg", "jpeg"]),
    ("WebP (lossless)", &["webp"]),
    ("BMP", &["bmp"]),
    ("TIFF", &["tif", "tiff"]),
    ("GIF", &["gif"]),
    ("TGA", &["tga"]),
    ("QOI", &["qoi"]),
];

pub fn can_save_as_is(path: &Path) -> bool {
    let e = ext_of(path);
    SAVE_FORMATS.iter().any(|(_, exts)| exts.contains(&e.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_and_saves_common_formats() {
        let dir = std::env::temp_dir().join("imageviewer-format-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = DynamicImage::ImageRgba8(RgbaImage::from_fn(64, 40, |x, y| image::Rgba([x as u8 * 4, y as u8 * 6, 128, 255])));
        for ext in ["png", "jpg", "bmp", "gif", "webp", "tiff", "tga", "qoi", "ico", "ppm", "ff"] {
            let p = dir.join(format!("sample.{ext}"));
            let to_save = if ext == "ppm" || ext == "jpg" { DynamicImage::ImageRgb8(img.to_rgb8()) } else if ext == "ff" { DynamicImage::ImageRgba16(img.to_rgba16()) } else { img.clone() };
            if ext == "ppm" || ext == "ff" {
                to_save.save(&p).unwrap();
            } else {
                save(&to_save, &p).unwrap_or_else(|e| panic!("save {ext}: {e}"));
            }
            let d = decode(&p).unwrap_or_else(|e| panic!("decode {ext}: {e}"));
            assert_eq!((d.image.width(), d.image.height()), (64, 40), "{ext}");
            assert!(is_supported(&p), "{ext}");
            decode_thumbnail(&p, 32).unwrap();
        }
        let svg = dir.join("shape.svg");
        std::fs::write(&svg, r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><rect width="100" height="50" fill="#4f8cff"/><circle cx="25" cy="25" r="20" fill="white"/></svg>"##).unwrap();
        let d = decode(&svg).unwrap();
        assert!(d.image.width() >= 100 && d.image.width() * 50 == d.image.height() * 100);
        let names = scan_folder(&dir);
        assert_eq!(names.len(), 12);
    }

    #[test]
    fn natural_sort() {
        let mut v = vec!["img10.png", "img2.png", "Img1.png"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["Img1.png", "img2.png", "img10.png"]);
    }
}

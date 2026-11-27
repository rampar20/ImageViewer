//! File dates and EXIF details, for sorting and the "Image details" window.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::time::SystemTime;

use chrono::{DateTime, Local, NaiveDateTime};

pub fn format_time(t: SystemTime) -> String {
    let dt: DateTime<Local> = t.into();
    dt.format("%Y-%m-%d  %H:%M:%S").to_string()
}

fn read_exif(path: &Path) -> Option<exif::Exif> {
    let file = File::open(path).ok()?;
    let mut r = BufReader::new(file);
    exif::Reader::new().read_from_container(&mut r).ok()
}

fn field_str(ex: &exif::Exif, tag: exif::Tag) -> Option<String> {
    let f = ex.get_field(tag, exif::In::PRIMARY)?;
    let raw = f.display_value().with_unit(ex).to_string();
    let s = raw.trim().trim_matches(|c| matches!(c, '"' | '\'')).trim().to_string();
    if blank_detail(&raw) || blank_detail(&s) { None } else { Some(s) }
}

/// True when a details value has nothing to show: blank, or only quotes, commas and
/// spaces (the `"", "", ""` placeholders some EXIF tags are stored as).
pub(crate) fn blank_detail(s: &str) -> bool {
    !s.chars().any(|c| {
        !c.is_whitespace()
            && !c.is_control()
            && !matches!(c, '"' | '\'' | ',' | ';' | '`' | '\u{2018}' | '\u{2019}' | '\u{201C}' | '\u{201D}')
    })
}

fn push_detail(rows: &mut Vec<(String, String)>, label: &str, value: String) {
    if !blank_detail(&value) {
        rows.push((label.to_string(), value));
    }
}

/// When the photo was taken, from EXIF, if recorded.
pub fn date_taken(path: &Path) -> Option<NaiveDateTime> {
    let ex = read_exif(path)?;
    for tag in [exif::Tag::DateTimeOriginal, exif::Tag::DateTimeDigitized, exif::Tag::DateTime] {
        if let Some(f) = ex.get_field(tag, exif::In::PRIMARY) {
            if let exif::Value::Ascii(v) = &f.value {
                if let Some(bytes) = v.first() {
                    let s = String::from_utf8_lossy(bytes);
                    if let Ok(dt) = NaiveDateTime::parse_from_str(s.trim(), "%Y:%m:%d %H:%M:%S") {
                        return Some(dt);
                    }
                }
            }
        }
    }
    None
}

pub struct Details {
    pub summary: Vec<(String, String)>,
    pub camera: Vec<(String, String)>,
    pub all_exif: Vec<(String, String)>,
}

fn gps(ex: &exif::Exif) -> Option<String> {
    let coord = |tag, reftag| -> Option<f64> {
        let f = ex.get_field(tag, exif::In::PRIMARY)?;
        let exif::Value::Rational(v) = &f.value else { return None };
        if v.len() < 3 {
            return None;
        }
        let d = v[0].to_f64() + v[1].to_f64() / 60.0 + v[2].to_f64() / 3600.0;
        let r = field_str(ex, reftag).unwrap_or_default();
        Some(if r.starts_with('S') || r.starts_with('W') { -d } else { d })
    };
    let lat = coord(exif::Tag::GPSLatitude, exif::Tag::GPSLatitudeRef)?;
    let lon = coord(exif::Tag::GPSLongitude, exif::Tag::GPSLongitudeRef)?;
    Some(format!("{lat:.6}, {lon:.6}"))
}

/// Everything we know about a picture file.
pub fn details(path: &Path, width: Option<u32>, height: Option<u32>, format: &str) -> Details {
    let mut summary = Vec::new();
    push_detail(&mut summary, "Name", crate::loader::file_name(path));
    push_detail(&mut summary, "Folder", path.parent().map(|p| p.display().to_string()).unwrap_or_default());
    push_detail(&mut summary, "Format", format.to_string());
    if let (Some(w), Some(h)) = (width, height) {
        push_detail(&mut summary, "Dimensions", format!("{w} × {h} pixels  ({:.1} MP)", (w as f64 * h as f64) / 1_000_000.0));
    }
    if let Ok(md) = std::fs::metadata(path) {
        push_detail(&mut summary, "File size", format!("{} ({} bytes)", human(md.len()), md.len()));
        if let Ok(t) = md.created() {
            push_detail(&mut summary, "Date created", format_time(t));
        }
        if let Ok(t) = md.modified() {
            push_detail(&mut summary, "Date modified", format_time(t));
        }
    }

    let mut camera = Vec::new();
    let mut all_exif = Vec::new();
    if let Some(ex) = read_exif(path) {
        if let Some(dt) = date_taken(path) {
            push_detail(&mut summary, "Date taken", dt.format("%Y-%m-%d  %H:%M:%S").to_string());
        }
        let wanted = [
            ("Camera maker", exif::Tag::Make),
            ("Camera model", exif::Tag::Model),
            ("Lens", exif::Tag::LensModel),
            ("Exposure time", exif::Tag::ExposureTime),
            ("Aperture", exif::Tag::FNumber),
            ("ISO", exif::Tag::PhotographicSensitivity),
            ("Focal length", exif::Tag::FocalLength),
            ("35mm focal length", exif::Tag::FocalLengthIn35mmFilm),
            ("Exposure bias", exif::Tag::ExposureBiasValue),
            ("Flash", exif::Tag::Flash),
            ("White balance", exif::Tag::WhiteBalance),
            ("Metering", exif::Tag::MeteringMode),
            ("Orientation", exif::Tag::Orientation),
            ("Software", exif::Tag::Software),
            ("Artist", exif::Tag::Artist),
            ("Copyright", exif::Tag::Copyright),
        ];
        for (label, tag) in wanted {
            if let Some(v) = field_str(&ex, tag) {
                camera.push((label.to_string(), v));
            }
        }
        if let Some(g) = gps(&ex) {
            camera.push(("GPS location".into(), g));
        }
        for f in ex.fields() {
            let v = f.display_value().with_unit(&ex).to_string();
            if v.len() > 200 || blank_detail(&v) {
                continue; // skip long binary blobs and empty placeholders
            }
            let ifd = if f.ifd_num == exif::In::THUMBNAIL { " (thumbnail)" } else { "" };
            all_exif.push((format!("{}{}", f.tag, ifd), v));
        }
    }
    Details { summary, camera, all_exif }
}

#[cfg(test)]
mod tests {
    use super::blank_detail;

    #[test]
    fn blank_detail_hides_empty_placeholders() {
        assert!(blank_detail(""));
        assert!(blank_detail("   "));
        assert!(blank_detail("\"\""));
        assert!(blank_detail("\"\", \"\", \"\""));
        assert!(blank_detail("'', '', ''"));
        assert!(blank_detail(", , ;"));
        assert!(!blank_detail("Canon"));
        assert!(!blank_detail("1/125"));
        assert!(!blank_detail("0"));
        assert!(!blank_detail("\"Canon, Inc.\""));
    }
}

fn human(bytes: u64) -> String {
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

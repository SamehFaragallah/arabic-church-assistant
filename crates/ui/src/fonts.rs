//! The fonts in `<root>/assets/fonts`, loaded once into iced's font system, and the old settings' names for them
//! (public/fonts.js). There is no Amiri: where the old app offers it, Noto Naskh Arabic stands in (21 Dec 2026).
use iced::Font;
use iced::font::{Family, Stretch, Style, Weight};
use iced_graphics::text as gtext;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// An Arabic font of the display, as the old settings name it (`settings.font`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArabicFont {
    /// the name in settings.json
    pub key: &'static str,
    pub family: &'static str,
    /// its letters' size next to Noto Naskh's (the display's text size is times this)
    pub scale: f32,
    /// the line height on the display (1 Dec 2026: lowered by about a seventh, so the verse can be larger;
    /// Settings → Display → Line spacing changes it)
    pub lh: f32,
    /// how much thicker the strokes of its bold are than its own, in em (measured: the alef's and the kashida's)
    pub bolder: f32,
    /// it comes in a bold of its own
    pub bold: bool,
    pub label: &'static str,
    pub note: &'static str,
}

const fn af(key: &'static str, family: &'static str, (scale, lh, bolder): (f32, f32, f32), label: &'static str, note: &'static str) -> ArabicFont {
    ArabicFont { key, family, scale, lh, bolder, bold: true, label, note }
}
impl ArabicFont {
    /// Its letters at a boldness (Settings -> Display -> Boldness: 0 as the font is, 1 its bold, more: heavier still): the
    /// weight, and how much thicker the strokes are drawn, in em.
    pub fn at(&self, boldness: f32) -> (u16, f32) {
        if boldness < 0.995 || !self.bold { (400, boldness.max(0.0) * self.bolder) } else { (700, (boldness - 1.0) * self.bolder) }
    }
    /// Its bold; the font itself when it has none. (Asked for a bold that is not there, each system puts in another font: a
    /// typewriter's on a Mac, 26 Dec 2026.)
    pub fn strong(&self) -> iced::Font {
        font(self.family, if self.bold { 700 } else { 400 })
    }
}

pub const NASKH: &str = "Noto Naskh Arabic";
pub const SCHEHERAZADE: &str = "Scheherazade New";
pub const CAIRO: &str = "Cairo";
pub const TAJAWAL: &str = "Tajawal";
pub const READEX: &str = "Readex Pro";
pub const KUFI: &str = "Noto Kufi Arabic";
pub const JOMHURIA: &str = "Jomhuria";
/// the English of the display
pub const GARAMOND: &str = "EB Garamond";
/// the console's letters (English first, Arabic after it)
pub const PLEX: &str = "IBM Plex Sans";
pub const PLEX_ARABIC: &str = "IBM Plex Sans Arabic";

/// fonts.js FONTS, in its order; `amiri` draws in Noto Naskh Arabic with Naskh's sizes.
pub const ARABIC_FONTS: [ArabicFont; 8] = [
    af("naskh", NASKH, (1.0, 1.55, 0.030), "Noto Naskh", "Classic Naskh, very readable (default)"),
    af("amiri", NASKH, (1.0, 1.55, 0.030), "Noto Naskh", "Classic Naskh, very readable (Amiri is not in this version)"),
    af("scheherazade", SCHEHERAZADE, (1.12, 1.5, 0.034), "Scheherazade", "Traditional, large letters"),
    af("cairo", CAIRO, (0.92, 1.5, 0.050), "Cairo", "Modern, clean"),
    af("tajawal", TAJAWAL, (1.0, 1.45, 0.059), "Tajawal", "Modern, light"),
    af("readex", READEX, (0.9, 1.5, 0.038), "Readex Pro", "Modern, wide"),
    af("kufi", KUFI, (0.88, 1.6, 0.050), "Noto Kufi", "Geometric Kufi"),
    // (its letters are small for their size, and heavy)
    ArabicFont { bold: false, ..af("jomhuria", JOMHURIA, (1.35, 1.15, 0.030), "Jomhuria", "Heavy; Tasbe7na’s slides") },
];

/// The fonts a church can choose (Amiri left out).
pub const DISPLAY_FONT_KEYS: [&str; 7] = ["naskh", "scheherazade", "cairo", "tajawal", "readex", "kufi", "jomhuria"];

/// The font a setting names; Noto Naskh for a name it does not know (as fonts.js loadFont).
pub fn arabic_font(key: &str) -> &'static ArabicFont {
    ARABIC_FONTS.iter().find(|f| f.key == key).unwrap_or(&ARABIC_FONTS[0])
}

/// A family at a weight (400 normal, 700 bold).
pub fn font(family: &'static str, weight: u16) -> Font {
    Font { family: Family::Name(family), weight: weight_of(weight), stretch: Stretch::Normal, style: Style::Normal }
}

pub fn weight_of(w: u16) -> Weight {
    match w {
        0..=149 => Weight::Thin,
        150..=249 => Weight::ExtraLight,
        250..=349 => Weight::Light,
        350..=449 => Weight::Normal,
        450..=549 => Weight::Medium,
        550..=649 => Weight::Semibold,
        650..=749 => Weight::Bold,
        750..=849 => Weight::ExtraBold,
        _ => Weight::Black,
    }
}

/// The app's folder: `ACA_ROOT` if set, else the first folder holding `assets/fonts` from the program's own folder up,
/// else this source tree's (tests and `cargo run`).
pub fn root() -> PathBuf {
    if let Some(r) = std::env::var_os("ACA_ROOT") {
        return PathBuf::from(r);
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut d = exe.parent().map(Path::to_path_buf);
        while let Some(dir) = d {
            if dir.join("assets").join("fonts").is_dir() {
                return dir;
            }
            d = dir.parent().map(Path::to_path_buf);
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

pub fn fonts_dir() -> PathBuf {
    root().join("assets").join("fonts")
}

/// Every .ttf in `dir`, sorted by name.
pub fn font_files(dir: &Path) -> std::io::Result<Vec<(PathBuf, Vec<u8>)>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir)?.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ttf")) {
            out.push((p.clone(), std::fs::read(&p)?));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

static LOADED: OnceLock<Result<usize, String>> = OnceLock::new();

/// Loads the fonts of `<root>/assets/fonts` into iced's font system, once (the windows and the measuring without a
/// window both use it). Says how many files came in. Do not also hand them to `iced::application(..).font(..)`.
pub fn load() -> Result<usize, String> {
    LOADED
        .get_or_init(|| {
            let dir = fonts_dir();
            let files = font_files(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            if files.is_empty() {
                return Err(format!("no fonts in {}", dir.display()));
            }
            let mut fs = gtext::font_system().write().map_err(|_| "font system".to_string())?;
            let n = files.len();
            for (_, bytes) in files {
                fs.load_font(std::borrow::Cow::Owned(bytes));
            }
            Ok(n)
        })
        .clone()
}

/// The families and weights the font system has under a name (to check the files are what the tables say).
pub fn weights_of(family: &str) -> Vec<u16> {
    let Ok(mut fs) = gtext::font_system().write() else { return Vec::new() };
    let mut w: Vec<u16> = fs
        .raw()
        .db()
        .faces()
        .filter(|f| f.families.iter().any(|(n, _)| n == family))
        .map(|f| f.weight.0)
        .collect();
    w.sort_unstable();
    w.dedup();
    w
}

/// CSS `line-height: normal` for a font, as a share of its size: the font's ascender, descender and line gap.
pub fn normal_line_height(f: Font) -> f32 {
    static CACHE: OnceLock<Mutex<HashMap<Font, f32>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(v) = cache.lock().ok().and_then(|c| c.get(&f).copied()) {
        return v;
    }
    let v = (|| {
        let mut fs = gtext::font_system().write().ok()?;
        let db = fs.raw().db();
        let Family::Name(name) = f.family else { return None };
        let id = db.query(&iced_graphics::text::cosmic_text::fontdb::Query {
            families: &[iced_graphics::text::cosmic_text::fontdb::Family::Name(name)],
            weight: iced_graphics::text::cosmic_text::fontdb::Weight(f.weight_number()),
            ..Default::default()
        })?;
        db.with_face_data(id, |data, index| {
            let face = ttf_parser::Face::parse(data, index).ok()?;
            let upem = f32::from(face.units_per_em());
            Some((f32::from(face.ascender()) - f32::from(face.descender()) + f32::from(face.line_gap())) / upem)
        })?
    })()
    .unwrap_or(1.2);
    if let Ok(mut c) = cache.lock() {
        c.insert(f, v);
    }
    v
}

/// The weight as a number (400, 700 …).
trait WeightNumber {
    fn weight_number(&self) -> u16;
}

impl WeightNumber for Font {
    fn weight_number(&self) -> u16 {
        match self.weight {
            Weight::Thin => 100,
            Weight::ExtraLight => 200,
            Weight::Light => 300,
            Weight::Normal => 400,
            Weight::Medium => 500,
            Weight::Semibold => 600,
            Weight::Bold => 700,
            Weight::ExtraBold => 800,
            Weight::Black => 900,
        }
    }
}

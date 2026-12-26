//! The computer's fonts by their names. On Windows from the list Windows itself keeps (one read of the registry, about a
//! millisecond; going through the files takes a quarter of a second here and a second on an old laptop), Office's own
//! beside it; on a Mac from the files. A font's file is mapped when a slide first uses it and stays so: it is the
//! computer's file, not memory of ours.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use harfrust::{FontRef, ShaperData, ShaperInstance};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider;
use skrifa::{GlyphId, MetadataProvider};
use zeno::{Command, Vector};

/// A font that is open.
pub struct Font {
    pub upm: f32,
    /// the part of a line above the letters' feet: a line of PowerPoint's is 1.2 times the letters' size whatever the font,
    /// and the font says only where in it the letters stand (measured, 26 Dec 2026, 24 fonts)
    pub above: f32,
    /// the line under the words: how far under their feet, how thick (parts of the letters' size)
    pub under: (f32, f32),
    pub through: f32,
    /// letters it lacks a form for are made from the usual one: slanted, thicker
    pub slant: bool,
    pub thick: bool,
    /// its letters are numbered as symbols (Wingdings)
    pub symbol: bool,
    font: FontRef<'static>,
    data: ShaperData,
    instance: Option<ShaperInstance>,
    shapes: RwLock<HashMap<u32, Arc<[Command]>>>,
}

#[derive(Clone)]
enum Where {
    File(PathBuf, u32),
    Here(&'static [u8], u32),
}
#[derive(Clone)]
struct Face {
    at: Where,
    bold: bool,
    italic: bool,
}
type Families = HashMap<String, Vec<Face>>;
/// family, bold, italic, and which of the family's files
type Asked = (String, bool, bool, usize);

struct Fonts {
    families: Families,
    open: Mutex<HashMap<Asked, Option<&'static Font>>>,
}

/// The program's own fonts (their files' bytes), for those a computer does not have.
static OWN: Mutex<Vec<&'static [u8]>> = Mutex::new(Vec::new());
pub fn own_fonts(files: &[&'static [u8]]) {
    OWN.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(files);
}

fn all() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut families = os::families();
        for &b in OWN.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            for (name, bold, italic, _) in names_in(b, 0) {
                // (one that is installed goes before)
                let f = families.entry(name).or_default();
                if !f.iter().any(|f| matches!(f.at, Where::File(..))) {
                    f.push(Face { at: Where::Here(b, 0), bold, italic });
                }
            }
        }
        Fonts { families, open: Mutex::default() }
    })
}

/// What a font's file calls itself: each family name it has, small letters, its style, and whether the name is this font's own
/// or that of the wider family it belongs to.
fn names_in(b: &[u8], index: u32) -> Vec<(String, bool, bool, bool)> {
    let Ok(f) = FontRef::from_index(b, index) else { return Vec::new() };
    let a = f.attributes();
    let (bold, italic) = (a.weight.value() >= 600.0, a.style != skrifa::attribute::Style::Normal);
    let mut out: Vec<(String, bool, bool, bool)> = Vec::new();
    for (id, own) in [(skrifa::string::StringId::FAMILY_NAME, true), (skrifa::string::StringId::TYPOGRAPHIC_FAMILY_NAME, false)] {
        for s in f.localized_strings(id) {
            let n = s.chars().collect::<String>().to_lowercase();
            if !out.iter().any(|o| o.0 == n) {
                out.push((n, bold, italic, own));
            }
        }
    }
    out
}

/// The font a name leads to: itself when this computer has it, else what PowerPoint takes in its place: Arial for one that
/// says it is for Arabic letters (178) or Hebrew ones, Calibri for any other, and Calibri has Arabic letters of its own,
/// a good deal narrower than Tahoma's (a church's newest songs are in a font nobody has any more: with another in its
/// place their lines broke where PowerPoint's do not).
pub fn named(name: &str, letters: Option<u8>) -> Arc<str> {
    let f = &all().families;
    let known = |n: &str| f.contains_key(n.trim().to_lowercase().as_str());
    // ("Times New Roman (Arabic)": as Windows 95 called it)
    let short = name.split(" (").next().unwrap_or(name);
    if name.is_empty() || known(name) {
        name.into()
    } else if known(short) {
        short.into()
    } else if matches!(letters, Some(177 | 178)) {
        "Arial".into()
    } else {
        "Calibri".into()
    }
}

/// A font by its family's name, open; none when there is none of that name. `letter`: one that has it, when any of the
/// family has: the slanted Arial and Calibri have no Arabic letters, and are not slanted versions of the upright ones,
/// which are taken and slanted here, as PowerPoint does it.
pub fn get(family: &str, bold: bool, italic: bool, letter: Option<char>) -> Option<&'static Font> {
    let f = all();
    let name = family.trim().to_lowercase();
    let faces = f.families.get(&name)?;
    // (its bold slanted form first, else the bold one, else the slanted one, else any: what it lacks is made)
    let far = |x: &Face| if x.bold != bold { 2 } else { 0 } + if x.italic != italic { 1 } else { 0 };
    let mut order: Vec<usize> = (0..faces.len()).collect();
    order.sort_by_key(|&i| far(&faces[i]));
    let mut first = None;
    for i in order {
        let key = (name.clone(), bold, italic, i);
        let known = f.open.lock().unwrap_or_else(|e| e.into_inner()).get(&key).copied();
        let font = known.unwrap_or_else(|| {
            let face = &faces[i];
            let new = open(face, bold && !face.bold, italic && !face.italic, bold).map(|f| &*Box::leak(Box::new(f)));
            *f.open.lock().unwrap_or_else(|e| e.into_inner()).entry(key).or_insert(new)
        });
        let Some(font) = font else { continue };
        if letter.is_none_or(|c| font.has(c)) {
            return Some(font);
        }
        first = first.or(Some(font));
    }
    first
}

fn open(face: &Face, thick: bool, slant: bool, bold: bool) -> Option<Font> {
    let (data, index): (&'static [u8], u32) = match &face.at {
        Where::Here(b, i) => (b, *i),
        Where::File(p, i) => {
            let f = std::fs::File::open(p).ok()?;
            // (a font's file in use is not changed under its users: Windows refuses that, a Mac puts a new one beside it)
            let m = unsafe { memmap2::Mmap::map(&f) }.ok()?;
            (Box::leak(Box::new(m)), *i)
        }
    };
    let font = FontRef::from_index(data, index).ok()?;
    let upm = font.head().ok()?.units_per_em() as f32;
    let hhea = font.hhea().ok()?;
    let os2 = font.os2().ok();
    let (mut a, mut d) = (hhea.ascender().to_i16() as f32 + hhea.line_gap().to_i16().max(0) as f32, -hhea.descender().to_i16() as f32);
    if let Some(o) = &os2 {
        // (bit 7: the font asks for its other numbers)
        if o.fs_selection().bits() & 128 != 0 {
            (a, d) = (o.s_typo_ascender() as f32 + o.s_typo_line_gap().max(0) as f32, -o.s_typo_descender() as f32);
        } else if o.us_win_ascent() > 0 {
            (a, d) = (o.us_win_ascent() as f32, o.us_win_descent() as f32);
        }
    }
    let above = if a + d > 0.0 { (a / (a + d)).clamp(0.3, 1.0) } else { 0.8 };
    let post = font.post().ok();
    let under = post.as_ref().map_or((0.1, 0.05), |p| (-p.underline_position().to_i16() as f32 / upm, p.underline_thickness().to_i16() as f32 / upm));
    let through = os2.as_ref().map_or(0.26, |o| o.y_strikeout_position() as f32 / upm);
    let charmap = font.charmap();
    // (one file with every weight in it)
    let weight = font.fvar().is_ok().then(|| ShaperInstance::from_variations(&font, [("wght", if bold { 700.0 } else { 400.0 })]));
    let varies = weight.is_some() && font.axes().iter().any(|x| x.tag() == skrifa::Tag::new(b"wght"));
    Some(Font {
        upm,
        above,
        under: (under.0.clamp(0.0, 0.4), under.1.clamp(0.01, 0.2)),
        through,
        slant,
        thick: thick && !varies,
        symbol: charmap.is_symbol(),
        data: ShaperData::new(&font),
        instance: weight,
        font,
        shapes: RwLock::default(),
    })
}

impl Font {
    /// The number of a letter's form, when it has one.
    pub fn glyph(&self, c: char) -> Option<u32> {
        let m = self.font.charmap();
        let g = m.map(c).or_else(|| if self.symbol && (c as u32) < 256 { m.map(0xF000 + c as u32) } else { None })?;
        (g.to_u32() != 0).then(|| g.to_u32())
    }
    pub fn has(&self, c: char) -> bool {
        self.glyph(c).is_some()
    }
    pub fn shaper(&self) -> harfrust::Shaper<'_> {
        self.data.shaper(&self.font).instance(self.instance.as_ref()).build()
    }
    /// Its width, a part of the letters' size.
    pub fn width(&self, glyph: u32) -> f32 {
        self.font.glyph_metrics(Size::unscaled(), self.location()).advance_width(GlyphId::new(glyph)).unwrap_or(0.0) / self.upm
    }
    /// It has pairs of letters that stand closer in the table older programs read. PowerPoint goes by that one for Latin
    /// letters (seen with Univers, which has only the newer kind: no pair of it stands closer there).
    pub fn pairs(&self) -> bool {
        self.font.table_data(skrifa::Tag::new(b"kern")).is_some()
    }
    /// The least by which an Arabic letter is made longer, a part of the letters' size: some fonts have forms for it in a
    /// table of their own (JSTF: a script's name and place, there the place of its forms), in the others it is as wide as
    /// their \u{640}.
    pub fn least(&self) -> Option<f32> {
        let t = self.font.table_data(skrifa::Tag::new(b"JSTF"));
        let t = t.as_ref().map_or(&[][..], |t| t.as_bytes());
        let at = |i: usize| t.get(i..i + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize);
        let own = (0..at(4).unwrap_or(0)).find(|i| t.get(6 + 6 * i..10 + 6 * i) == Some(b"arab")).and_then(|i| {
            let script = at(10 + 6 * i)?;
            let list = script + at(script).filter(|o| *o > 0)?;
            (0..at(list)?.min(64)).filter_map(|k| at(list + 2 + 2 * k)).map(|g| self.width(g as u32)).filter(|w| *w > 0.0).min_by(f32::total_cmp)
        });
        own.or_else(|| self.glyph('\u{640}').map(|g| self.width(g))).filter(|w| *w > 0.0)
    }
    fn location(&self) -> LocationRef<'_> {
        LocationRef::new(self.instance.as_ref().map_or(&[], |i| i.coords()))
    }
    /// A letter's outline in the font's own units, upwards.
    pub fn shape(&self, glyph: u32) -> Arc<[Command]> {
        if let Some(s) = self.shapes.read().unwrap_or_else(|e| e.into_inner()).get(&glyph) {
            return s.clone();
        }
        let mut pen = Pen(Vec::new());
        if let Some(o) = self.font.outline_glyphs().get(GlyphId::new(glyph)) {
            let _ = o.draw(DrawSettings::unhinted(Size::unscaled(), self.location()), &mut pen);
        }
        let s: Arc<[Command]> = pen.0.into();
        self.shapes.write().unwrap_or_else(|e| e.into_inner()).insert(glyph, s.clone());
        s
    }
}
struct Pen(Vec<Command>);
impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::MoveTo(Vector::new(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::LineTo(Vector::new(x, y)));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.push(Command::QuadTo(Vector::new(a, b), Vector::new(x, y)));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.push(Command::CurveTo(Vector::new(a, b), Vector::new(c, d), Vector::new(x, y)));
    }
    fn close(&mut self) {
        self.0.push(Command::Close);
    }
}

#[cfg(windows)]
mod os {
    use super::{Face, Families, Where};
    use std::path::{Path, PathBuf};
    use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, RegCloseKey, RegEnumValueW, RegOpenKeyExW};

    /// The fonts by Windows' own list: "Arial Bold Italic (TrueType)" = "arialbi.ttf"; several in one file are written
    /// "Cambria & Cambria Math (TrueType)".
    pub fn families() -> Families {
        let mut out = Families::new();
        let dir = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join("Fonts");
        for (name, file) in list(HKEY_LOCAL_MACHINE, "Fonts").into_iter().chain(list(HKEY_CURRENT_USER, "Fonts")) {
            // (bitmaps and pen strokes of Windows 3)
            if !["ttf", "ttc", "otf", "otc"].iter().any(|e| Path::new(&file).extension().is_some_and(|x| x.eq_ignore_ascii_case(e))) {
                continue;
            }
            let name = name.rfind(" (").map_or(name.as_str(), |i| &name[..i]);
            let at = dir.join(&file);
            for (i, one) in name.split(" & ").enumerate() {
                let (family, bold, italic) = styled(one);
                add(&mut out, family, Face { at: Where::File(at.clone(), i as u32), bold, italic });
            }
        }
        office(&mut out);
        // names that stand for others: "Arabic Transparent" is Arial, "Helvetica" too (some with ",178" after them: for
        // Arabic letters)
        for (name, other) in list(HKEY_LOCAL_MACHINE, "FontSubstitutes") {
            let plain = |n: &str| n.split(',').next().unwrap_or(n).trim().to_lowercase();
            let (name, other) = (plain(&name), plain(&other));
            if let Some(f) = out.get(&other).cloned().filter(|_| !out.contains_key(&name)) {
                out.insert(name, f);
            }
        }
        out
    }
    fn add(out: &mut Families, family: &str, f: Face) {
        let l = out.entry(family.to_lowercase()).or_default();
        if !l.iter().any(|x| x.bold == f.bold && x.italic == f.italic) {
            l.push(f);
        }
    }
    /// "Arial Bold Italic": Arial, bold, italic. ("Arial Black" and "Segoe UI Semibold" are families of their own.)
    fn styled(name: &str) -> (&str, bool, bool) {
        let (mut n, mut bold, mut italic) = (name.trim(), false, false);
        loop {
            let Some((rest, last)) = n.rsplit_once(' ') else { break };
            match last {
                "Bold" => bold = true,
                "Italic" | "Oblique" => italic = true,
                "Regular" => {}
                _ => break,
            }
            n = rest.trim_end();
        }
        (n, bold, italic)
    }
    /// Those Office has for itself: with its own files, and those it fetched when a presentation asked for them (a folder
    /// for each family; Aptos, the letters of its new presentations, is one).
    fn office(out: &mut Families) {
        let mut dirs: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(std::env::var_os).map(|p| Path::new(&p).join(r"Microsoft Office\root\VFS\Fonts\private")).collect();
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            let cloud = Path::new(&l).join(r"Microsoft\FontCache\4\CloudFonts");
            dirs.extend(std::fs::read_dir(cloud).into_iter().flatten().flatten().map(|d| d.path()));
        }
        let mut wider: Vec<(String, Face)> = Vec::new();
        for f in dirs.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()) {
            let p = f.path();
            // (about a hundred small files: only their names are read)
            let Ok(file) = std::fs::File::open(&p) else { continue };
            let Ok(m) = (unsafe { memmap2::Mmap::map(&file) }) else { continue };
            for i in 0..if m.starts_with(b"ttcf") { 4 } else { 1 } {
                for (name, bold, italic, own) in super::names_in(&m, i) {
                    let face = Face { at: Where::File(p.clone(), i), bold, italic };
                    if own { add(out, &name, face) } else { wider.push((name, face)) }
                }
            }
        }
        // (last, the families they belong to in a wider sense: "Univers Light" is no Univers while there is one itself)
        wider.into_iter().for_each(|(n, f)| add(out, &n, f));
    }

    fn list(root: HKEY, key: &str) -> Vec<(String, String)> {
        let path: Vec<u16> = format!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\{key}\0").encode_utf16().collect();
        let mut key: HKEY = std::ptr::null_mut();
        let mut out = Vec::new();
        unsafe {
            if RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ, &mut key) != 0 {
                return out;
            }
            let (mut name, mut data) = ([0u16; 512], [0u16; 1024]);
            for i in 0.. {
                let (mut n, mut d, mut kind) = (name.len() as u32, (data.len() * 2) as u32, 0u32);
                let e = RegEnumValueW(key, i, name.as_mut_ptr(), &mut n, std::ptr::null(), &mut kind, data.as_mut_ptr() as *mut u8, &mut d);
                // (234: longer than any font's)
                if e != 0 && e != 234 {
                    break;
                }
                if e == 0 && kind == REG_SZ {
                    let v = String::from_utf16_lossy(&data[..(d / 2) as usize]);
                    out.push((String::from_utf16_lossy(&name[..n as usize]), v.trim_end_matches('\0').to_string()));
                }
            }
            RegCloseKey(key);
        }
        out
    }
}

#[cfg(not(windows))]
mod os {
    use super::{Face, Families, Where};

    pub fn families() -> Families {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        // (Office keeps its own inside its programs)
        #[cfg(target_os = "macos")]
        for app in ["PowerPoint", "Word", "Excel"] {
            db.load_fonts_dir(format!("/Applications/Microsoft {app}.app/Contents/Resources/DFonts"));
        }
        let mut out = Families::new();
        for f in db.faces() {
            let at = match &f.source {
                fontdb::Source::File(p) | fontdb::Source::SharedFile(p, _) => Where::File(p.clone(), f.index),
                _ => continue,
            };
            let (bold, italic) = (f.weight.0 >= 600, f.style != fontdb::Style::Normal);
            // (other widths and weights have families of their own by their full names)
            for (name, _) in &f.families {
                let l = out.entry(name.to_lowercase()).or_default();
                let face = Face { at: at.clone(), bold, italic };
                if !l.iter().any(|x| x.bold == bold && x.italic == italic) {
                    if f.weight.0 == 400 || f.weight.0 == 700 { l.insert(0, face) } else { l.push(face) }
                } else if f.weight.0 == 400 || f.weight.0 == 700 {
                    l.retain(|x| x.bold != bold || x.italic != italic);
                    l.push(face);
                }
            }
        }
        out
    }
}

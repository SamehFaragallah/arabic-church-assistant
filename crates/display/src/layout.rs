//! Where things go on the display and how large (display.html's CSS and its fit()). Sizes are in logical pixels of a
//! window `w` x `h` (1vh = h/100, 1vw = w/100).
use crate::state::{DisplayState, Screen, VerseText};
use crate::tasbe7na as tas;
use aca_ui::fonts::{self, font};
use aca_ui::{Align, Dir, Para, Span};
use iced::Color;
use std::path::PathBuf;

/// --text, --label, --en (body.bg-light has its own)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    pub text: Color,
    pub label: Color,
    pub en: Color,
}
pub const DARK: Colors = Colors { text: rgb(0xf4f1ea), label: rgb(0xd9b26a), en: rgb(0xb9b4a8) };
pub const LIGHT: Colors = Colors { text: rgb(0x1d1a14), label: rgb(0x8a6420), en: rgb(0x5d574c) };
pub const fn rgb(h: u32) -> Color {
    Color { r: ((h >> 16) & 255) as f32 / 255.0, g: ((h >> 8) & 255) as f32 / 255.0, b: (h & 255) as f32 / 255.0, a: 1.0 }
}
pub fn colors(st: &DisplayState) -> Colors {
    if st.settings.tasbe7na() && !st.settings.lower() {
        let i = tas::ink(&st.settings);
        return Colors { text: i.text, label: if i.edge { i.text } else { rgb(0x9e9e9e) }, en: i.en };
    }
    if st.settings.background() == "light" { LIGHT } else { DARK }
}

/// One block of the slide (the message's title, the verse or the song's lines, the English, the song's name).
#[derive(Debug, Clone)]
pub struct Block {
    pub para: Para,
    /// room above it (the CSS margins between blocks)
    pub top: f32,
    /// the width its lines break in
    pub width: f32,
    pub height: f32,
    pub lines: usize,
    /// its parts in a weight the font has not got (the English reference is 600, EB Garamond comes in 400): the same words
    /// with the rest clear, drawn again this much to the right, as heavy as a browser makes them
    pub over: Option<(Para, f32)>,
}
impl Block {
    pub fn measure(&mut self) {
        let m = self.para.measure(Some(self.width));
        (self.height, self.lines) = (m.height, m.lines);
    }
}

/// What fit() chose: `fs` in vh (the page's --fs), the text's size in px, its lines, the English's under it, the slide's
/// height and limit.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Fit {
    pub fs_vh: f32,
    pub font_px: f32,
    pub lines: usize,
    pub en_px: f32,
    pub en_lines: usize,
    pub height: f32,
    pub limit: f32,
    /// true when the largest size (12vh, 5.2vh as a lower third) fitted at once
    pub at_most: bool,
}

#[derive(Debug, Clone)]
pub enum Plan {
    /// the background only (nothing up, or a lower third's video or picture)
    Nothing,
    /// a video: black, a web view plays over it
    Black,
    /// `corner`: a small text in the top left corner, this far from the left (Tasbe7na's look: the chapter)
    Slide { blocks: Vec<Block>, fit: Fit, lower: bool, width: f32, corner: Option<(Block, f32)> },
    Picture { path: Option<PathBuf>, zoom: f32, x: f32, y: f32, turn: u8 },
    Link { kind: String, url: String, lower: bool },
}

// remove harakat but keep letters and hamza forms; alef wasla -> alef
pub fn plain(s: &str) -> String {
    s.chars()
        .filter(|&c| !matches!(c as u32, 0x610..=0x61a | 0x64b..=0x65f | 0x670 | 0x6d6..=0x6dc | 0x6df..=0x6e8 | 0x6ea..=0x6ed))
        .map(|c| if c == 'ٱ' { 'ا' } else { c })
        .collect()
}

/// The verses one after another; each verse's number raised before it when there are several (fill()).
fn fill(verses: &[VerseText], ar: bool, tashkeel: bool, num: Color, num_scale: f32, raise: f32) -> Vec<Span> {
    let multi = verses.len() > 1;
    let mut out = Vec::new();
    for (i, v) in verses.iter().enumerate() {
        if multi {
            let n = if ar { aca_ui::i18n::arabic_digits(&v.n) } else { v.n.clone() };
            out.push(Span::new(format!("\u{a0}{n}\u{a0}")).color(num).scale(num_scale).raise(raise));
        }
        let t = if ar && !tashkeel { plain(&v.text) } else { v.text.clone() };
        out.push(Span::new(if i + 1 < verses.len() { format!("{t} ") } else { t }));
    }
    out
}

/// A song line's « ×2» at its end (/ ×(\d+)$/): the words and the number.
pub fn repeat_mark(line: &str) -> (&str, Option<&str>) {
    let digits = line.trim_end_matches(|c: char| c.is_ascii_digit());
    if digits.len() < line.len() {
        if let Some(words) = digits.strip_suffix(" ×") {
            return (words, Some(&line[digits.len()..]));
        }
    }
    (line, None)
}

/// pre-line: spaces run together, each line's own spaces at its ends dropped, its line breaks kept
fn pre_line(s: &str) -> String {
    s.split('\n').map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n")
}

/// The blocks of a verse, song or message slide with the text at `fs` vh (a verse's English: `english`).
fn blocks(st: &DisplayState, sc: &Screen, fs: f32, w: f32, h: f32) -> Vec<Block> {
    let s = &st.settings;
    let (vh, vw) = (h / 100.0, w / 100.0);
    let lower = s.lower();
    let c = colors(st);
    let f = s.font();
    let scale = s.text_size();
    let ls = s.line_spacing();
    let r3 = |x: f32| (x * 1000.0).round() / 1000.0;
    let lh = r3(f.lh * ls) - if lower { 0.15 } else { 0.0 };
    let lyr = if lower { lh } else { r3(1.75 * ls) };
    let (weight, heavier) = f.at(s.boldness());
    let ar = font(f.family, weight);
    let ar_bold = font(f.family, 700);
    let text_w = if lower { w - 14.0 * vw } else { w - 10.0 * vw };
    let text_px = fs * vh * scale * f.scale;
    let align = if lower { Align::Right } else { Align::Center };
    let mut out = Vec::new();
    // Tasbe7na's look (as a lower third too: its font and its signs, in our own box)
    let ink = s.tasbe7na().then(|| tas::ink(&if lower { let mut d = s.clone(); d.merge(&serde_json::json!({ "background": if s.background() == "light" { "light" } else { "dark" } })); d } else { s.clone() }));
    if let (Some(ink), false) = (&ink, lower) {
        let (size, width) = (fs * vh * scale, w - 2.0 * tas::SIDE * w / 1920.0);
        let line = |h_: f32| 1.0 + (tas::LINE - 1.0) * h_;
        let _ = line;
        let put = |spans: Vec<Span>, c: Color| tas::block(spans, c, ink.edge, heavier, size, h, width, Align::Center);
        match sc {
            Screen::Lyrics { lines, lead, chorus, marks, .. } => out.push(put(tas::song(lines, lead, *chorus, marks, ink), if *chorus { ink.chorus } else { ink.text })),
            Screen::Show { verses, .. } => out.push(put(tas::verses(verses, s.tashkeel(), s.show_reference() || verses.len() > 1, ink), ink.text)),
            Screen::Message { title, text } => {
                if !title.is_empty() {
                    out.push(tas::block(vec![Span::new(title.clone())], ink.chorus, ink.edge, heavier, 6.0 * vh * scale, h, width, Align::Center));
                }
                out.push(put(vec![Span::new(pre_line(text))], ink.text));
            }
            _ => {}
        }
        // (Settings -> Line spacing: 100 % is theirs)
        for b in &mut out {
            b.para = b.para.clone().line_height(r3(tas::LINE * ls));
            if let Some((o, _)) = &mut b.over {
                *o = o.clone().line_height(r3(tas::LINE * ls));
            }
        }
        out.iter_mut().for_each(Block::measure);
        return out;
    }
    let block = |para: Para, top: f32, width: f32| Block { para, top, width, height: 0.0, lines: 0, over: None };
    match sc {
        Screen::Lyrics { lines, lead, chorus, marks, .. } if ink.is_some() => {
            let ink = ink.as_ref().expect("the look");
            out.push(block(Para::rich(tas::song(lines, lead, *chorus, marks, ink)).font(ar).heavier(heavier).size(text_px).line_height(lyr).color(c.text).align(align).dir(Dir::Rtl), 0.0, text_w));
        }
        Screen::Lyrics { title, tag, lines, .. } => {
            let mut spans = Vec::new();
            for ln in lines.iter().filter(|l| !l.is_empty()) {
                let (words, rep) = repeat_mark(ln);
                let nl = if spans.is_empty() { "" } else { "\n" };
                spans.push(Span::new(format!("{nl}{words}")));
                if let Some(n) = rep {
                    spans.push(Span::new(format!("\u{a0}\u{a0}×{n}")).color(c.label).font(ar_bold).scale(0.42).raise(0.168));
                }
            }
            out.push(block(Para::rich(spans).font(ar).heavier(heavier).size(text_px).line_height(lyr).color(c.text).align(align).dir(Dir::Rtl), 0.0, text_w));
            let foot = [title.as_str(), tag.as_str()].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" · ");
            if !foot.is_empty() && s.show_song_name() {
                let p = Para::rich(vec![Span::new(foot)]).font(ar_bold).size(fs * 0.34 * scale * vh);
                out.push(block(p.line_height(fonts::normal_line_height(ar_bold)).color(c.label).align(align).dir(Dir::Rtl), 2.2 * vh, text_w));
            }
        }
        Screen::Message { title, text } => {
            if !title.is_empty() {
                let size = if lower { 3.0 } else { 4.2 } * vh * scale;
                let p = Para::rich(vec![Span::new(title.clone()).letter_spacing(0.3 / size)]).font(ar_bold).size(size);
                out.push(block(p.line_height(fonts::normal_line_height(ar_bold)).color(c.label).align(align).dir(Dir::Auto), 0.0, text_w));
            }
            let top = if title.is_empty() { 0.0 } else if lower { vh } else { 2.4 * vh };
            let p = Para::rich(vec![Span::new(pre_line(text))]).font(ar).heavier(heavier).size(text_px).line_height(lh).color(c.text);
            out.push(block(p.align(align).dir(Dir::Auto), top, text_w));
        }
        Screen::Show { label, verses, .. } => {
            let mut spans = fill(verses, true, s.tashkeel(), c.label, 0.45, 0.405);
            if s.show_reference() && !label.is_empty() {
                spans.push(Span::new(format!("\u{a0}\u{a0}{label}")).nowrap().color(c.label).font(ar_bold).scale(0.52).apart());
            }
            out.push(block(Para::rich(spans).font(ar).heavier(heavier).size(text_px).line_height(lh).color(c.text).align(align).dir(Dir::Rtl), 0.0, text_w));
        }
        _ => {}
    }
    out.iter_mut().for_each(Block::measure);
    out
}

/// How the English stands under a verse: its size in px, its lines' height, the room above it and its width
struct English {
    size: f32,
    line: f32,
    top: f32,
    width: f32,
}
/// The English under a verse: when chosen in Settings, or always for a verse the speaker said in English
fn english(st: &DisplayState, sc: &Screen, e: English) -> Option<Block> {
    let Screen::Show { label_en, en, en_version, force_english, .. } = sc else { return None };
    let (s, c) = (&st.settings, colors(st));
    if !(s.show_english() || *force_english) || en.is_empty() {
        return None;
    }
    let mut spans = fill(en, false, true, c.en, 0.6, 0.33);
    let mut bold = None;
    if s.show_reference() && !label_en.is_empty() {
        bold = Some(spans.len());
        spans.push(Span::new(format!("\u{a0}\u{a0}{label_en}")).nowrap().color(c.label).scale(0.78).letter_spacing(0.02));
    }
    if !en_version.is_empty() {
        let v = Color { a: 0.75, ..c.en };
        spans.push(Span::new(format!("\u{a0}\u{a0}{en_version}")).nowrap().color(v).scale(0.62).letter_spacing(0.08));
    }
    let align = if s.lower() { Align::Left } else { Align::Center };
    let p = |spans| Para::rich(spans).font(font(fonts::GARAMOND, 400)).size(e.size).line_height(e.line).color(c.en).align(align).dir(Dir::Ltr);
    let over = bold.map(|b| {
        let only: Vec<Span> = spans.iter().cloned().enumerate().map(|(i, s)| if i == b { s } else { s.color(Color::TRANSPARENT) }).collect();
        (p(only), e.size * 0.78 / 32.0)
    });
    let mut b = Block { para: p(spans), top: e.top, width: e.width, height: 0.0, lines: 0, over };
    b.measure();
    Some(b)
}

/// What goes on the display for this state in a window `w` x `h`.
pub fn plan(st: &DisplayState, w: f32, h: f32) -> Plan {
    let lower = st.settings.lower();
    let Some(sc) = &st.screen else { return Plan::Nothing };
    match sc {
        Screen::Clear => Plan::Nothing,
        // (overlays stay empty, as for videos)
        Screen::Video { .. } | Screen::Image { .. } if lower => Plan::Nothing,
        Screen::Video { .. } => Plan::Black,
        Screen::Image { zoom, x, y, turn, .. } => Plan::Picture { path: st.picture_path(), zoom: *zoom as f32, x: *x as f32, y: *y as f32, turn: *turn },
        Screen::Link { kind, url } => Plan::Link { kind: kind.clone(), url: url.clone(), lower },
        _ => {
            let (blocks, fit) = fit(st, sc, w, h);
            let s = &st.settings;
            let corner = match sc {
                Screen::Show { label, .. } if s.tasbe7na() && !lower && s.show_reference() && !label.is_empty() => {
                    let (mut b, left) = tas::corner(label, &tas::ink(s), s.font().at(s.boldness()).1, h);
                    b.measure();
                    Some((b, left))
                }
                _ => None,
            };
            Plan::Slide { blocks, fit, lower, width: if lower { w - 14.0 * w / 100.0 } else { w - 10.0 * w / 100.0 }, corner }
        }
    }
}

/// The largest size from `lo` to `hi` that fits, found by halving the gap (steps of 7% left up to a fifth of the screen
/// empty when one step less put a word on a line of its own)
fn largest(mut lo: f32, mut hi: f32, fits: impl Fn(f32) -> bool) -> f32 {
    if fits(hi) {
        return hi;
    }
    for _ in 0..12 {
        let mid = (lo + hi) / 2.0;
        if fits(mid) { lo = mid } else { hi = mid }
    }
    lo
}

/// The English under a verse: this much of the verse's size when there is room for it, half of it at the least
const EN_MOST: f32 = 0.7;
const EN_LEAST: f32 = 0.5;
/// What stays free (in 100 of the screen) around a verse with its English: a projector a little out of place, or a TV, cuts
/// the picture's edges. Over it more: the marks over the first line's letters stand above the line. (Under it 3, and the
/// tails of the last line's letters.)
pub const FREE_SIDE: f32 = 3.0;
pub const FREE_UNDER: f32 = 3.3;
pub const FREE_OVER: f32 = 4.5;

/// As large as the screen holds (a short verse fills the screen too). A verse with its English under it (23 Dec 2026, the
/// user: «make the English text have less margin to the screen so it can have its font larger»): first the verse, as large
/// as it is with a small English under it (what it was until then: half its size, in shorter and looser lines); then the
/// English, in nearly the whole width and height that are left, so it grows and the verse does not shrink for it.
pub fn fit(st: &DisplayState, sc: &Screen, w: f32, h: f32) -> (Vec<Block>, Fit) {
    let lower = st.settings.lower();
    let (vh, vw, scale) = (h / 100.0, w / 100.0, st.settings.text_size());
    // (Tasbe7na's look: nearly the whole screen, its letters larger for their size)
    let look = st.settings.tasbe7na() && !lower;
    let limit = if look { h - 2.0 * tas::TALL * h / 1080.0 } else { h * if lower { 0.38 } else { 0.91 } };
    let most = if lower { 5.2 } else if look { if matches!(sc, Screen::Lyrics { .. }) { tas::SONG } else { tas::VERSE } } else { 12.0 };
    let en = if look { 0.7 } else { 1.0 };
    // (the slide's scrollHeight: its blocks and the room between them, and as a lower third its padding of 2.6vh)
    let pad = if lower { 2.0 * 2.6 * vh } else { 0.0 };
    let tall = |b: &[Block]| b.iter().map(|x| x.top + x.height).sum::<f32>();
    // (small: 1600 px wide on a 1080p projector, the same part of any other screen)
    let small = |fs: f32| English { size: fs * vh * EN_LEAST * scale * en, line: 1.5, top: if lower { 1.2 } else { 3.0 } * vh, width: if lower { 86.0 * vw } else { (90.0 * vw).min(h * 1600.0 / 1080.0) } };
    let large = |fs: f32, k: f32| English { size: fs * vh * k * scale * en, line: if lower { 1.3 } else { 1.25 }, top: if lower { 1.2 } else { 2.0 } * vh, width: if lower { 86.0 } else { 100.0 - 2.0 * FREE_SIDE } * vw };
    let fs = largest(1.5, most, |fs| tall(&blocks(st, sc, fs, w, h)) + english(st, sc, small(fs)).map_or(0.0, |e| e.top + e.height) + pad <= limit);
    let mut b = blocks(st, sc, fs, w, h);
    // (the text's own block: after a message's title)
    let main = usize::from(matches!(sc, Screen::Message { title, .. } if !title.is_empty()));
    let f = st.settings.font();
    let mut fit = Fit { fs_vh: fs, font_px: fs * vh * scale * if look { 1.0 } else { f.scale }, lines: b.get(main).map_or(0, |x| x.lines), limit, at_most: fs == most, ..Fit::default() };
    let en_limit = if lower { limit } else { h - (FREE_OVER + FREE_UNDER) * vh };
    let room = en_limit - pad - tall(&b);
    let k = largest(EN_LEAST, EN_MOST, |k| english(st, sc, large(fs, k)).is_none_or(|e| e.top + e.height <= room));
    if let Some(e) = english(st, sc, large(fs, k)) {
        (fit.en_px, fit.en_lines, fit.limit) = (large(fs, k).size, e.lines, en_limit);
        b.push(e);
    }
    fit.height = tall(&b) + pad;
    (b, fit)
}

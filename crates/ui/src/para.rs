//! A paragraph of text laid out with cosmic-text directly: Arabic and English, one or more lines, aligned as asked.
//! (iced's own Text widget draws a right-to-left paragraph that fits on one line off its place when it is centred or
//! right-aligned, and leaves the lines of a longer one ragged with the default alignment.)
//! Parts of the text can have their own colour, size or font (a verse's reference after its last word), can be kept on
//! one line (a reference never splits: its spaces become no-break spaces), and can be raised above the line (a verse
//! number, the «×2» of a song line sung twice: drawn where the text left room for them).
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree, Widget};
use iced::{Color, Element, Font, Length, Rectangle, Size, mouse};
use iced_graphics::text::cosmic_text::{self, Attrs, Buffer, Metrics, Shaping, Wrap};
use iced_graphics::text::{self as gtext, Raw};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    /// Each line by its own direction: Arabic lines to the right, English lines to the left.
    Natural,
    Left,
    Center,
    Right,
}

/// The direction of each line, as CSS `direction` (Auto: by its first strong letter, as `unicode-bidi: plaintext`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dir {
    Auto,
    Rtl,
    Ltr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub color: Option<Color>,
    pub font: Option<Font>,
    /// Size of this part as a share of the paragraph's size.
    pub scale: f32,
    /// Raised above the line by this share of the paragraph's size (CSS `vertical-align` of a `sup`).
    pub raise: f32,
    /// Extra room between its letters, in em of its own size (CSS `letter-spacing`).
    pub letter_spacing: f32,
    /// Laid out on its own and drawn over room left for it in the line (as a raised part is): for a part in the other
    /// direction, the digits of a reference in Arabic (see `shape`).
    pub apart: bool,
    /// Its strokes thicker by this much, in em of its own size (0: as `Para::heavier`, when it is in the paragraph's font).
    pub heavier: f32,
}

impl Span {
    pub fn new(text: impl Into<String>) -> Self {
        Span { text: text.into(), color: None, font: None, scale: 1.0, raise: 0.0, letter_spacing: 0.0, apart: false, heavier: 0.0 }
    }
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    pub fn font(mut self, f: Font) -> Self {
        self.font = Some(f);
        self
    }
    pub fn scale(mut self, s: f32) -> Self {
        self.scale = s;
        self
    }
    pub fn raise(mut self, r: f32) -> Self {
        self.raise = r;
        self
    }
    pub fn letter_spacing(mut self, em: f32) -> Self {
        self.letter_spacing = em;
        self
    }
    pub fn heavier(mut self, em: f32) -> Self {
        self.heavier = em;
        self
    }
    /// Laid out on its own and drawn over the room left for it (see the field).
    pub fn apart(mut self) -> Self {
        self.apart = true;
        self
    }
    /// Kept on one line (CSS `white-space: nowrap`): its spaces become no-break spaces.
    pub fn nowrap(mut self) -> Self {
        self.text = nowrap(&self.text);
        self
    }
}

/// The same text with its spaces made no-break, so a line never breaks inside it ("John 3:16", «يوحنا ٣: ١٦»).
pub fn nowrap(s: &str) -> String {
    s.chars().map(|c| if c == ' ' || c == '\t' { '\u{a0}' } else { c }).collect()
}

#[derive(Debug, Clone)]
pub struct Para {
    spans: Vec<Span>,
    font: Font,
    size: f32,
    line_height: f32,
    color: Color,
    align: Align,
    dir: Dir,
    width: Length,
    max_width: Option<f32>,
    wrap: bool,
    opacity: f32,
    heavier: f32,
}

pub fn para(text: impl Into<String>) -> Para {
    Para::rich(vec![Span::new(text)])
}

/// How a paragraph comes out in a given width.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Measure {
    /// lines on the screen (a long line that wraps counts each of its parts)
    pub lines: usize,
    /// height of all the lines (line height times their number when no part is taller)
    pub height: f32,
    /// where the ink starts across, from the left of the box, and how wide it is
    pub ink_x0: f32,
    pub ink_w: f32,
}

impl Para {
    pub fn rich(spans: Vec<Span>) -> Self {
        Para {
            spans,
            font: Font::DEFAULT,
            size: 16.0,
            line_height: 1.4,
            color: Color::WHITE,
            align: Align::Natural,
            dir: Dir::Auto,
            width: Length::Fill,
            max_width: None,
            wrap: true,
            opacity: 1.0,
            heavier: 0.0,
        }
    }
    pub fn font(mut self, f: Font) -> Self {
        self.font = f;
        self
    }
    pub fn size(mut self, s: f32) -> Self {
        self.size = s;
        self
    }
    /// Line height as a share of the size (CSS `line-height: 1.55`).
    pub fn line_height(mut self, l: f32) -> Self {
        self.line_height = l;
        self
    }
    pub fn color(mut self, c: Color) -> Self {
        self.color = c;
        self
    }
    pub fn align(mut self, a: Align) -> Self {
        self.align = a;
        self
    }
    pub fn dir(mut self, d: Dir) -> Self {
        self.dir = d;
        self
    }
    pub fn width(mut self, w: impl Into<Length>) -> Self {
        self.width = w.into();
        self
    }
    pub fn max_width(mut self, w: f32) -> Self {
        self.max_width = Some(w);
        self
    }
    /// One line only, however long (no wrapping).
    pub fn no_wrap(mut self) -> Self {
        self.wrap = false;
        self
    }
    /// Every colour's alpha times this (a fade).
    pub fn opacity(mut self, o: f32) -> Self {
        self.opacity = o.clamp(0.0, 1.0);
        self
    }
    /// Its letters' strokes thicker by this much, in em; the letters stay where they are (the crate aca-heavy).
    pub fn heavier(mut self, em: f32) -> Self {
        self.heavier = em.max(0.0);
        self
    }
    pub fn get_size(&self) -> f32 {
        self.size
    }
    pub fn get_line_height(&self) -> f32 {
        self.line_height
    }

    /// Lays the paragraph out in `max_w` (None: as wide as it wants) and says how it came out, without a window
    /// (the fonts must be loaded: `fonts::load`).
    pub fn measure(&self, max_w: Option<f32>) -> Measure {
        let s = shape(self, max_w.map(|w| self.max_width.map_or(w, |m| w.min(m))).or(self.max_width));
        Measure { lines: s.lines, height: s.h, ink_x0: s.x0, ink_w: s.w }
    }

    /// The text of each line as it comes out in `max_w`, and where its ink starts and ends across (for tests: a
    /// reference must stay on one line, no line may reach past the box).
    pub fn lines(&self, max_w: Option<f32>) -> Vec<(String, f32, f32)> {
        let s = shape(self, max_w);
        let mut out = Vec::new();
        for run in s.buffer.layout_runs() {
            let (mut a, mut b, mut x0, mut x1) = (usize::MAX, 0usize, f32::MAX, f32::MIN);
            for g in run.glyphs {
                a = a.min(g.start);
                b = b.max(g.end);
                x0 = x0.min(g.x);
                x1 = x1.max(g.x + g.w);
            }
            let t = if a < b { run.text.get(a..b).unwrap_or("").to_string() } else { String::new() };
            out.push((t, if x0 == f32::MAX { 0.0 } else { x0 }, if x1 == f32::MIN { 0.0 } else { x1 }));
        }
        out
    }

    /// Each line's clusters from left to right as they are drawn: (text, x) (for tests of the order of words).
    pub fn clusters(&self, max_w: Option<f32>) -> Vec<Vec<(String, f32)>> {
        let s = shape(self, max_w);
        s.buffer
            .layout_runs()
            .map(|run| {
                let mut v: Vec<(String, f32)> =
                    run.glyphs.iter().map(|g| (run.text.get(g.start..g.end).unwrap_or("").to_string(), g.x)).collect();
                v.sort_by(|a, b| a.1.total_cmp(&b.1));
                v.dedup_by(|a, b| a.0 == b.0 && (a.1 - b.1).abs() < 1e-3);
                v
            })
            .collect()
    }

    fn key(&self, max_w: f32) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for s in &self.spans {
            s.text.hash(&mut h);
            s.color.map(|c| c.into_rgba8()).hash(&mut h);
            s.font.hash(&mut h);
            s.scale.to_bits().hash(&mut h);
            s.raise.to_bits().hash(&mut h);
            s.letter_spacing.to_bits().hash(&mut h);
            s.apart.hash(&mut h);
            s.heavier.to_bits().hash(&mut h);
        }
        self.font.hash(&mut h);
        self.size.to_bits().hash(&mut h);
        self.line_height.to_bits().hash(&mut h);
        self.color.into_rgba8().hash(&mut h);
        self.align.hash(&mut h);
        self.dir.hash(&mut h);
        self.wrap.hash(&mut h);
        self.opacity.to_bits().hash(&mut h);
        self.heavier.to_bits().hash(&mut h);
        max_w.to_bits().hash(&mut h);
        h.finish()
    }
}

/// A paragraph laid out: the buffer, the raised parts drawn over the room left for them, and where its ink is.
struct Shaped {
    buffer: Buffer,
    /// (buffer, x, y): drawn at that place from the paragraph's top left
    overlays: Vec<(Buffer, f32, f32)>,
    x0: f32,
    w: f32,
    h: f32,
    lines: usize,
}

fn ccolor(c: Color, opacity: f32) -> cosmic_text::Color {
    let [r, g, b, a] = Color { a: c.a * opacity, ..c }.into_rgba8();
    cosmic_text::Color::rgba(r, g, b, a)
}

/// The text of each span with the line's direction marked at the start of every line (a right-to-left mark makes
/// cosmic-text lay the line out right to left, as CSS `direction: rtl` does).
fn span_texts(p: &Para) -> Vec<String> {
    let mark = match p.dir {
        Dir::Auto => None,
        Dir::Rtl => Some('\u{200f}'),
        Dir::Ltr => Some('\u{200e}'),
    };
    let Some(m) = mark else { return p.spans.iter().map(|s| s.text.clone()).collect() };
    let nl = format!("\n{m}");
    p.spans
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let t = s.text.replace('\n', &nl);
            if i == 0 { format!("{m}{t}") } else { t }
        })
        .collect()
}

fn drawn_apart(s: &Span) -> bool {
    s.raise != 0.0 || s.apart
}

/// A part drawn apart, split: the spaces it starts with (left in the line) and the rest (drawn over the room).
fn split_lead(t: &str) -> (&str, &str) {
    let rest = t.trim_start_matches(|c: char| c.is_whitespace());
    (&t[..t.len() - rest.len()], rest)
}

/// The width of a text alone on one line in a span's look.
fn width_alone(fs: &mut cosmic_text::FontSystem, p: &Para, i: usize, s: &Span, text: &str) -> f32 {
    let lh = p.size * p.line_height;
    let mut o = Buffer::new(fs, Metrics::new(p.size * s.scale, lh));
    o.set_wrap(fs, Wrap::None);
    o.set_size(fs, None, None);
    let a = span_attrs(p, i, s, false, 0.0);
    o.set_rich_text(fs, [(text, a.clone())], &a, Shaping::Advanced, None);
    o.shape_until_scroll(fs, false);
    let (mut x0, mut x1) = (f32::MAX, f32::MIN);
    for run in o.layout_runs() {
        for g in run.glyphs {
            x0 = x0.min(g.x);
            x1 = x1.max(g.x + g.w);
        }
    }
    if x0 == f32::MAX { 0.0 } else { x1 - x0 }
}

/// The room a part drawn apart leaves in the line: its leading spaces, then letters of the line's own direction (in Arabic
/// the hamza, which joins no letter beside it, "n" otherwise), spaced to the part's width. (21 Dec 2026: cosmic-text 0.15 put the words of a
/// wrapped right-to-left line out of order when the line held digits or Latin, «يوحنا» before the verse's last word;
/// with the room in the line's own direction the words stay in order, and the part itself is drawn alone.)
fn room_text(fs: &mut cosmic_text::FontSystem, p: &Para, i: usize, s: &Span, text: &str) -> (String, f32) {
    let (lead, rest) = split_lead(text);
    let w = width_alone(fs, p, i, s, rest);
    let ch = if p.dir == Dir::Rtl { "\u{621}" } else { "n" };
    let in_line = Span { font: None, ..s.clone() };
    let t = width_alone(fs, p, i, &in_line, ch).max(0.5);
    let n = ((w / t).floor() as usize).max(1);
    let px = p.size * s.scale;
    let ls = if px > 0.0 { (w - n as f32 * t) / (n as f32 * px) } else { 0.0 };
    (format!("{lead}{}", ch.repeat(n)), ls)
}

fn span_attrs(p: &Para, i: usize, s: &Span, placeholder: bool, room_ls: f32) -> Attrs<'static> {
    let lh = p.size * p.line_height;
    // (the room in the line is in the paragraph's own font: cosmic-text 0.15 also put a wrapped right-to-left line's
    // last words out of order when the part after them was in another font, the bold of a reference)
    let mut a = gtext::to_attributes(if placeholder { p.font } else { s.font.unwrap_or(p.font) });
    let heavier = if s.heavier > 0.0 { s.heavier } else if s.font.is_none() { p.heavier } else { 0.0 };
    if heavier > 0.0 {
        a = a.cache_key_flags(aca_heavy::flags(heavier));
    }
    let c = s.color.unwrap_or(p.color);
    a = a.color(if placeholder { cosmic_text::Color::rgba(0, 0, 0, 0) } else { ccolor(c, p.opacity) });
    if (s.scale - 1.0).abs() > 1e-3 {
        a = a.metrics(Metrics::new(p.size * s.scale, lh));
    }
    if placeholder {
        a = a.metadata(i + 1);
        if room_ls != 0.0 {
            a = a.letter_spacing(room_ls);
        }
    } else if s.letter_spacing != 0.0 {
        a = a.letter_spacing(s.letter_spacing);
    }
    a
}

fn lay_out(fs: &mut cosmic_text::FontSystem, p: &Para, texts: &[String], rooms: &[f32], max_w: Option<f32>) -> Buffer {
    let lh = p.size * p.line_height;
    let mut b = Buffer::new(fs, Metrics::new(p.size, lh));
    b.set_wrap(fs, if p.wrap { Wrap::WordOrGlyph } else { Wrap::None });
    b.set_size(fs, max_w, None);
    let base = gtext::to_attributes(p.font).color(ccolor(p.color, p.opacity));
    let spans: Vec<(&str, Attrs)> =
        p.spans.iter().enumerate().map(|(i, s)| (texts[i].as_str(), span_attrs(p, i, s, drawn_apart(s), rooms[i]))).collect();
    let align = match p.align {
        Align::Natural => None,
        Align::Left => Some(cosmic_text::Align::Left),
        Align::Center => Some(cosmic_text::Align::Center),
        Align::Right => Some(cosmic_text::Align::Right),
    };
    b.set_rich_text(fs, spans, &base, Shaping::Advanced, align);
    // (natural: each line by its own direction, which cosmic-text does when a width is given and no alignment)
    b.shape_until_scroll(fs, false);
    b
}

/// A line wider than the box, and the last place in it where a line may break: (line, byte in that line, right to
/// left). (21 Dec 2026: cosmic-text 0.15 lets a line grow past its width when a part of it in the other direction,
/// the digits of «يوحنا ٣: ١٦» or "John" in Arabic, is in a smaller size: the last line of John 3:16 at 80 px came out
/// 821 px wide in 777. Such a line is broken by hand before its last word, as the browser broke it.)
fn too_wide(b: &Buffer, w: f32) -> Option<(usize, usize, bool)> {
    for run in b.layout_runs() {
        let (mut x0, mut x1, mut a, mut e) = (f32::MAX, f32::MIN, usize::MAX, 0usize);
        for g in run.glyphs {
            x0 = x0.min(g.x);
            x1 = x1.max(g.x + g.w);
            a = a.min(g.start);
            e = e.max(g.end);
        }
        if x1 - x0 <= w + 0.5 || a >= e {
            continue;
        }
        let at = unicode_linebreak::linebreaks(run.text)
            .filter(|&(i, o)| i > a && i < e && o == unicode_linebreak::BreakOpportunity::Allowed)
            .map(|(i, _)| i)
            .max();
        if let Some(i) = at {
            return Some((run.line_i, i, run.rtl));
        }
    }
    None
}

/// Where each line of a text starts, where its words end and where the next line starts (cosmic-text's lines end at
/// "\r\n", "\n\r", "\n" or "\r").
fn line_bounds(s: &str) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0usize;
    while let Some(i) = s[start..].find(['\r', '\n']) {
        let end = start + i;
        let after = &s[end..];
        let len = if after.starts_with("\r\n") || after.starts_with("\n\r") { 2 } else { 1 };
        out.push((start, end, end + len));
        start = end + len;
    }
    out.push((start, s.len(), s.len()));
    out
}

/// Replaces `len` bytes at byte `at` of the spans' text (all in one span) with `with`.
fn splice(texts: &mut [String], at: usize, len: usize, with: &str) -> bool {
    let mut pos = 0usize;
    for t in texts.iter_mut() {
        let end = pos + t.len();
        // (an insertion at a span's end goes in that span, as one at its start would go in the next)
        if at >= pos && at + len <= end && (at < end || len == 0) {
            let o = at - pos;
            if !t.is_char_boundary(o) || !t.is_char_boundary(o + len) {
                return false;
            }
            t.replace_range(o..o + len, with);
            return true;
        }
        pos = end;
    }
    false
}

/// Puts a line break at byte `at` of line `line` of the spans' text (the spaces before it dropped, the line after it
/// marked with the direction of the line it came from). The breaks put in by hand are "\r" (a person's own are "\n"):
/// when the line already ends in one, that break moves up to the new place, so the words after it join the next line
/// (21 Dec 2026: a line too wide twice running had lost a word each time to a line of its own: «٨٠» and «ساعة.» each
/// alone under a Soniox step).
fn break_at(texts: &mut [String], line: usize, at: usize, rtl: bool) -> bool {
    let joined = texts.concat();
    let lines = line_bounds(&joined);
    let Some(&(start, end, next)) = lines.get(line) else { return false };
    let g = start + at;
    if g > end || !joined.is_char_boundary(g) {
        return false;
    }
    let mut o = g;
    while o > start && joined[..o].ends_with(' ') {
        o -= 1;
    }
    if &joined[end..next] == "\r" {
        let mark = joined[next..].chars().next().filter(|c| matches!(c, '\u{200f}' | '\u{200e}')).map_or(0, char::len_utf8);
        if !splice(texts, end, next - end + mark, " ") {
            return false;
        }
    }
    let brk = if rtl { "\r\u{200f}" } else { "\r\u{200e}" };
    // (the spaces before it in another part: they stay)
    splice(texts, o, g - o, brk) || splice(texts, g, 0, brk)
}

/// The buffer told its own size once its lines are known (their places stay). iced's drawing on the
/// processor (iced_tiny_skia 0.14 `engine.rs`, `Text::Raw`) redraws only what changed and leaves out a text whose box
/// does not reach that part; for a buffer with no height it took the changed part's own height, so the lower lines of a
/// paragraph, wiped for a change beside them, were not drawn again (21 Dec 2026: "pictures drawn with tiny-skia can miss
/// text"; found 22 Dec on the way to an old laptop that cannot use its graphics card).
fn told_its_size(fs: &mut cosmic_text::FontSystem, b: &mut Buffer, max_w: Option<f32>) {
    let (w, h) = b.layout_runs().fold((0.0f32, 0.0f32), |(w, h), run| (w.max(run.line_w), h + run.line_height));
    b.set_size(fs, Some(max_w.unwrap_or(w)), Some(h));
}

fn shape(p: &Para, max_w: Option<f32>) -> Shaped {
    let mut guard = gtext::font_system().write().expect("font system");
    let fs = guard.raw();
    let lh = p.size * p.line_height;
    let drawn = span_texts(p);
    let mut texts = drawn.clone();
    let mut rooms = vec![0.0f32; texts.len()];
    for (i, s) in p.spans.iter().enumerate() {
        if drawn_apart(s) {
            let (t, ls) = room_text(fs, p, i, s, &drawn[i]);
            texts[i] = t;
            rooms[i] = ls;
        }
    }
    let mut b = lay_out(fs, p, &texts, &rooms, max_w);
    if let (Some(w), true) = (max_w, p.wrap) {
        for _ in 0..8 {
            let Some((line, at, rtl)) = too_wide(&b, w) else { break };
            if !break_at(&mut texts, line, at, rtl) {
                break;
            }
            b = lay_out(fs, p, &texts, &rooms, max_w);
        }
    }
    told_its_size(fs, &mut b, max_w);
    let (mut x0, mut x1, mut h, mut lines) = (f32::MAX, 0.0f32, 0.0f32, 0usize);
    // the raised parts: where the text left room for each (span, line) and that line's baseline
    let mut rooms: Vec<(usize, f32, f32, f32)> = Vec::new();
    for run in b.layout_runs() {
        h += run.line_height;
        lines += 1;
        for g in run.glyphs {
            x0 = x0.min(g.x);
            x1 = x1.max(g.x + g.w);
            if g.metadata != 0 && !run.text.get(g.start..g.end).unwrap_or(" ").trim().is_empty() {
                match rooms.iter_mut().find(|r| r.0 == g.metadata && r.3 == run.line_y) {
                    Some(r) => {
                        r.1 = r.1.min(g.x);
                        r.2 = r.2.max(g.x + g.w);
                    }
                    None => rooms.push((g.metadata, g.x, g.x + g.w, run.line_y)),
                }
            }
        }
    }
    if x0 == f32::MAX {
        x0 = 0.0;
    }
    let mut overlays = Vec::new();
    for (meta, rx0, _rx1, baseline) in rooms {
        let i = meta - 1;
        let Some(s) = p.spans.get(i) else { continue };
        let mut o = Buffer::new(fs, Metrics::new(p.size * s.scale, lh));
        o.set_wrap(fs, Wrap::None);
        o.set_size(fs, None, None);
        let a = span_attrs(p, i, s, false, 0.0);
        let mark = match p.dir {
            Dir::Rtl => "\u{200f}",
            Dir::Ltr => "\u{200e}",
            Dir::Auto => "",
        };
        let alone = format!("{mark}{}", split_lead(&drawn[i]).1);
        o.set_rich_text(fs, [(alone.as_str(), a.clone())], &a, Shaping::Advanced, None);
        o.shape_until_scroll(fs, false);
        told_its_size(fs, &mut o, None);
        let (mut ox0, mut oy) = (f32::MAX, 0.0f32);
        if let Some(run) = o.layout_runs().next() {
            oy = run.line_y;
            for g in run.glyphs {
                if !run.text.get(g.start..g.end).unwrap_or(" ").trim().is_empty() {
                    ox0 = ox0.min(g.x);
                }
            }
        }
        if ox0 == f32::MAX {
            continue;
        }
        overlays.push((o, rx0 - ox0, baseline - s.raise * p.size - oy));
    }
    Shaped { buffer: b, overlays, x0, w: (x1 - x0).max(0.0), h: h.max(lh), lines }
}

struct State {
    buffer: Arc<Buffer>,
    overlays: Vec<(Arc<Buffer>, f32, f32)>,
    key: u64,
    version: gtext::Version,
    /// where the laid-out lines start and end across, and how tall they are
    x0: f32,
    w: f32,
    h: f32,
}

impl<Message, Theme> Widget<Message, Theme, iced::Renderer> for Para {
    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Shrink)
    }

    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<Option<State>>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(Option::<State>::None)
    }

    fn layout(&mut self, tree: &mut Tree, _renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let limits = limits.width(self.width);
        let mut max = limits.max().width;
        if let Some(m) = self.max_width {
            max = max.min(m);
        }
        let max_w = if max.is_finite() { Some(max) } else { None };
        let st = tree.state.downcast_mut::<Option<State>>();
        let key = self.key(max_w.unwrap_or(-1.0));
        let version = gtext::font_system().read().expect("font system").version();
        let fresh = match st.as_ref() {
            Some(s) => s.key != key || s.version != version,
            None => true,
        };
        if fresh {
            let s = shape(self, max_w);
            *st = Some(State {
                buffer: Arc::new(s.buffer),
                overlays: s.overlays.into_iter().map(|(b, x, y)| (Arc::new(b), x, y)).collect(),
                key,
                version,
                x0: s.x0,
                w: s.w,
                h: s.h,
            });
        }
        let (sw, sh) = st.as_ref().map_or((0.0, 0.0), |s| (s.w, s.h));
        let w = match self.width {
            Length::Shrink => sw.ceil(),
            _ => max_w.unwrap_or(sw.ceil()),
        };
        layout::Node::new(limits.resolve(self.width, Length::Shrink, Size::new(w, sh.ceil())))
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced_graphics::text::Renderer as _;
        let Some(s) = tree.state.downcast_ref::<Option<State>>() else { return };
        let b = layout.bounds();
        // (the ink of a letter can reach past its box, as it may in a browser: clipped only a little way out of it,
        // not at its edge; 21 Dec 2026: a line in Readex Pro lost its right edge when clipped at the box)
        let pad = self.size;
        let room = Rectangle { x: b.x - pad, y: b.y - pad, width: b.width + 2.0 * pad, height: b.height + 2.0 * pad };
        let Some(clip) = room.intersection(viewport) else { return };
        // (shrunk to its ink: the lines were laid out in the widest space, so they are moved back by where the ink starts)
        let dx = if matches!(self.width, Length::Shrink) { -s.x0 } else { 0.0 };
        let color = Color { a: self.color.a * self.opacity, ..self.color };
        renderer.fill_raw(Raw { buffer: Arc::downgrade(&s.buffer), position: iced::Point::new(b.x + dx, b.y), color, clip_bounds: clip });
        for (o, x, y) in &s.overlays {
            renderer.fill_raw(Raw { buffer: Arc::downgrade(o), position: iced::Point::new(b.x + dx + x, b.y + y), color, clip_bounds: clip });
        }
    }
}

impl<'a, Message: 'a, Theme: 'a> From<Para> for Element<'a, Message, Theme, iced::Renderer> {
    fn from(p: Para) -> Self {
        Element::new(p)
    }
}

// ------------------------------------------------------------------ words chosen with the mouse
/// What the mouse did over a paragraph whose words can be chosen; a word is its place among them, from 0
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picking {
    /// pressed on `word` of `words`: once, twice (the word itself) or three times (all of them)
    From { word: usize, words: usize, clicks: u8 },
    /// held, it came to this word
    To { word: usize },
    LetGo,
}
/// Where the button is held down for a choice: it began in this paragraph, or in another one
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    No,
    Here,
    Elsewhere,
}

/// A paragraph whose words can be chosen with the mouse, as on a page (24 Dec 2026, the user: "I can't select the
/// transcript. Allow me to select it"): whole words, from the one pressed to the one the mouse is over. It keeps nothing of
/// the choice: it tells what was done (`on`) and is given its chosen words each time, so a choice can run over several.
pub struct Pick<'a, Message> {
    para: Para,
    /// the first and the last of its chosen words
    chosen: Option<(usize, usize)>,
    held: Held,
    ink: Color,
    on: Box<dyn Fn(Picking) -> Message + 'a>,
}
pub fn pick<'a, Message>(para: Para, chosen: Option<(usize, usize)>, held: Held, ink: Color, on: impl Fn(Picking) -> Message + 'a) -> Pick<'a, Message> {
    Pick { para, chosen, held, ink, on: Box::new(on) }
}
#[derive(Default)]
struct PickState {
    click: Option<iced::advanced::mouse::Click>,
    /// where it was pressed, until the mouse has moved from there; the word told last
    from: Option<iced::Point>,
    last: Option<usize>,
    /// it was pressed here and is not let go yet (`held` comes with the next drawing: a quick click is over before that)
    down: bool,
}

/// Where each word is: (its place among the words, its box from the paragraph's top left), a line after another, and how many
/// words there are. (Lines broken by hand end between two words: see `break_at`.)
fn word_boxes(b: &Buffer) -> (Vec<(usize, Rectangle)>, usize) {
    let mut before = Vec::with_capacity(b.lines.len());
    let mut n = 0;
    for l in &b.lines {
        before.push(n);
        n += l.text().split_whitespace().count();
    }
    let mut out: Vec<(usize, Rectangle)> = Vec::new();
    for run in b.layout_runs() {
        let start = out.len();
        for g in run.glyphs {
            if run.text.get(g.start..g.end).is_none_or(|t| t.trim().is_empty()) {
                continue;
            }
            let head = &run.text[..g.start];
            let inside = head.chars().next_back().is_some_and(|c| !c.is_whitespace());
            let w = before.get(run.line_i).copied().unwrap_or(0) + head.split_whitespace().count() - usize::from(inside);
            let (x0, x1) = (g.x, g.x + g.w);
            match out[start..].iter_mut().find(|x| x.0 == w) {
                Some((_, r)) => {
                    let right = (r.x + r.width).max(x1);
                    r.x = r.x.min(x0);
                    r.width = right - r.x;
                }
                None => out.push((w, Rectangle { x: x0, y: run.line_top, width: x1 - x0, height: run.line_height })),
            }
        }
    }
    (out, n)
}
/// The word nearest to a place in the paragraph: in the line at that height, the nearest across
fn word_at(boxes: &[(usize, Rectangle)], p: iced::Point) -> Option<usize> {
    let far = |lo: f32, len: f32, v: f32| if v < lo { lo - v } else { (v - lo - len).max(0.0) };
    boxes.iter().min_by(|a, b| (far(a.1.y, a.1.height, p.y), far(a.1.x, a.1.width, p.x)).partial_cmp(&(far(b.1.y, b.1.height, p.y), far(b.1.x, b.1.width, p.x))).unwrap_or(std::cmp::Ordering::Equal)).map(|x| x.0)
}

impl<Message> Pick<'_, Message> {
    fn boxes(&self, tree: &Tree) -> (Vec<(usize, Rectangle)>, usize) {
        let Some(Some(s)) = tree.children.first().map(|t| t.state.downcast_ref::<Option<State>>().as_ref()) else { return (Vec::new(), 0) };
        let (mut v, n) = word_boxes(&s.buffer);
        if matches!(self.para.width, Length::Shrink) {
            v.iter_mut().for_each(|x| x.1.x -= s.x0);
        }
        (v, n)
    }
}
impl<Message, Theme> Widget<Message, Theme, iced::Renderer> for Pick<'_, Message> {
    fn size(&self) -> Size<Length> {
        Widget::<Message, Theme, iced::Renderer>::size(&self.para)
    }
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<PickState>()
    }
    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(PickState::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.para as &dyn Widget<Message, Theme, iced::Renderer>)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.para as &dyn Widget<Message, Theme, iced::Renderer>]);
    }
    fn layout(&mut self, tree: &mut Tree, r: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        Widget::<Message, Theme, iced::Renderer>::layout(&mut self.para, &mut tree.children[0], r, limits)
    }
    fn update(&mut self, tree: &mut Tree, event: &iced::Event, layout: Layout<'_>, cursor: mouse::Cursor, _r: &iced::Renderer, _cb: &mut dyn iced::advanced::Clipboard, shell: &mut iced::advanced::Shell<'_, Message>, _vp: &Rectangle) {
        let b = layout.bounds();
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(p) = cursor.position_over(b) else { return };
                let (boxes, words) = self.boxes(tree);
                let Some(word) = word_at(&boxes, iced::Point::new(p.x - b.x, p.y - b.y)) else { return };
                let st = tree.state.downcast_mut::<PickState>();
                let click = iced::advanced::mouse::Click::new(p, mouse::Button::Left, st.click);
                let clicks = match click.kind() {
                    iced::advanced::mouse::click::Kind::Single => 1,
                    iced::advanced::mouse::click::Kind::Double => 2,
                    iced::advanced::mouse::click::Kind::Triple => 3,
                };
                (st.click, st.from, st.last, st.down) = (Some(click), Some(p), Some(word), true);
                shell.publish((self.on)(Picking::From { word, words, clicks }));
                shell.capture_event();
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) if self.held != Held::No => {
                let Some(p) = cursor.position().filter(|p| p.y >= b.y && p.y < b.y + b.height) else { return };
                let st = tree.state.downcast_ref::<PickState>();
                // (a hand that shakes while it clicks chooses nothing)
                let still = self.held == Held::Here && st.from.is_some_and(|f| f.distance(p) < 5.0);
                if still {
                    return;
                }
                let first = self.held == Held::Here && st.from.is_some();
                let word = word_at(&self.boxes(tree).0, iced::Point::new(p.x - b.x, p.y - b.y));
                let st = tree.state.downcast_mut::<PickState>();
                st.from = None;
                if let Some(w) = word.filter(|_| first || word != st.last || self.chosen.is_none()) {
                    st.last = word;
                    shell.publish((self.on)(Picking::To { word: w }));
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if std::mem::take(&mut tree.state.downcast_mut::<PickState>().down) || self.held == Held::Here => {
                shell.publish((self.on)(Picking::LetGo));
            }
            _ => {}
        }
    }
    fn mouse_interaction(&self, _tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, _vp: &Rectangle, _r: &iced::Renderer) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) || self.held != Held::No { mouse::Interaction::Text } else { mouse::Interaction::None }
    }
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, th: &Theme, st: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        if let Some((a, z)) = self.chosen {
            use iced::advanced::Renderer as _;
            let b = layout.bounds();
            let mut v = self.boxes(tree).0;
            v.sort_by(|p, q| (p.1.y, p.1.x).partial_cmp(&(q.1.y, q.1.x)).unwrap_or(std::cmp::Ordering::Equal));
            // (chosen words beside each other in a line: one box, the space between them in it)
            let mut one: Option<Rectangle> = None;
            let mut fill = |x: Rectangle| {
                let bounds = Rectangle { x: b.x + x.x - 2.0, y: b.y + x.y + 2.0, width: x.width + 4.0, height: x.height - 4.0 };
                r.fill_quad(renderer::Quad { bounds, border: iced::Border { radius: 3.0.into(), ..Default::default() }, ..Default::default() }, self.ink);
            };
            for (w, x) in v {
                let on = w >= a && w <= z;
                one = match one {
                    Some(o) if on && o.y == x.y => Some(Rectangle { width: x.x + x.width - o.x, ..o }),
                    was => {
                        if let Some(o) = was {
                            fill(o);
                        }
                        on.then_some(x)
                    }
                };
            }
            if let Some(o) = one {
                fill(o);
            }
        }
        Widget::<Message, Theme, iced::Renderer>::draw(&self.para, &tree.children[0], r, th, st, layout, cursor, vp);
    }
}
impl<'a, Message: 'a, Theme: 'a> From<Pick<'a, Message>> for Element<'a, Message, Theme, iced::Renderer> {
    fn from(p: Pick<'a, Message>) -> Self {
        Element::new(p)
    }
}

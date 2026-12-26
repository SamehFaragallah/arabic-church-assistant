//! Words laid out as PowerPoint does it: the letters joined and in their order (Arabic from the right, a number or an English
//! word inside it from the left), broken into lines, the lines where PowerPoint puts them. What is said here of PowerPoint
//! was measured on its own pictures, 26 Dec 2026.
use std::sync::Arc;

use harfrust::{Direction, Feature, Script, UnicodeBuffer};
use unicode_script::{Script as Kind, UnicodeScript};

use crate::fonts::{self, Font};
use crate::scene::{Align, Anchor, Bullet, Caps, Paint, Para, Run, Space, Style, Text, Underline};

/// A letter where it goes: its feet's left end, in points from the top left corner of the box.
pub struct Glyph {
    pub font: &'static Font,
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    /// made wider by this much (a kashida)
    pub wide: f32,
    /// which of `Laid::styles`
    pub style: u32,
}
/// A line under words, through them, or a band behind them.
pub struct Bar {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub paint: Paint,
    pub behind: bool,
    pub kind: Underline,
}
#[derive(Default)]
pub struct Laid {
    pub glyphs: Vec<Glyph>,
    pub bars: Vec<Bar>,
    pub styles: Vec<Arc<Style>>,
    /// pictures as bullets: which, and where (x, y, side)
    pub pictures: Vec<(usize, f32, f32, f32)>,
    /// how much room the lines took: the widest one, and all of them from top to bottom
    pub width: f32,
    pub height: f32,
}

/// A line is this many times its letters' size high, whatever the font.
pub const LINE: f32 = 1.2;

/// Which of a style's three fonts a letter is in.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Class {
    Latin,
    East,
    Complex,
}

/// How deep a letter's direction is: an odd number is from the right. A number among letters from the right has its place
/// among them like any word, and is read from the left itself: `NUMBER` is added to theirs.
type Level = u8;
const NUMBER: Level = 0x80;
fn rtl(l: Level) -> bool {
    l & 1 == 1 && l < NUMBER
}
fn deep(l: Level) -> Level {
    l & !NUMBER
}
/// Which way a letter goes: from the left, from the right, or a number among those from the right.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    Left,
    Right,
    Number,
}

/// Each letter's direction and font. PowerPoint does not do it as the rest of the world does (the Unicode rules): it asks
/// what language the words are marked with (measured with 68 lines, 26 Dec 2026). In Arabic everything that is not a Latin
/// letter goes from the right, in whatever paragraph; in English spaces after Arabic letters do, and every other sign and
/// number goes from the left, and is in the Latin font. Where the language changes it begins anew: an English space between
/// two Arabic words goes from the left.
fn ways(text: &str, right: &dyn Fn(usize) -> bool, base: Level) -> (Vec<Level>, Vec<Class>) {
    let all: Vec<(usize, char)> = text.char_indices().collect();
    let digit = |c: char| c.is_ascii_digit();
    let eastern = |c: char| matches!(c as u32, 0x0660..=0x0669 | 0x06F0..=0x06F9);
    // (letters only: none for what has no direction of its own)
    let strong = |c: char| match c as u32 {
        0x200E => Some(Way::Left),
        0x200F => Some(Way::Right),
        _ if eastern(c) => Some(Way::Number),
        0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFC => Some(Way::Right),
        _ => class(c).map(|_| Way::Left),
    };
    let mark = |c: char| matches!(c.script(), Kind::Inherited);
    let mut out: Vec<Way> = Vec::with_capacity(all.len());
    let mut fonts: Vec<Class> = Vec::with_capacity(all.len());
    let arabic: Vec<bool> = all.iter().map(|a| right(a.0)).collect();
    for (n, &(_, c)) in all.iter().enumerate() {
        let before = out.last().copied().filter(|_| arabic[n] == arabic[n - 1]);
        let next = || all[n + 1..].iter().zip(&arabic[n + 1..]).take_while(|a| *a.1 == arabic[n]).find_map(|(&(_, c), _)| if digit(c) { Some(Way::Number) } else { strong(c) });
        let (way, font) = if mark(c) && n > 0 {
            (out[n - 1], fonts[n - 1])
        } else if let Some(w) = strong(c) {
            (w, class(c).unwrap_or(Class::Complex))
        } else if !arabic[n] {
            let w = if c.is_whitespace() && (matches!(before, Some(Way::Right | Way::Number)) || (before.is_none() && next() == Some(Way::Right))) { Way::Right } else { Way::Left };
            (w, Class::Latin)
        } else if digit(c) {
            (Way::Number, Class::Complex)
        } else {
            // 3:16 stays as it is, 16-18 is read from the right
            let pair = matches!(c, ':' | ',' | '.' | '/' | '\u{a0}' | '\u{60c}') && before == Some(Way::Number) && all.get(n + 1).is_some_and(|&(_, c)| arabic[n + 1] == arabic[n] && (digit(c) || eastern(c)));
            let after = next();
            if pair {
                (Way::Number, Class::Complex)
            } else if before == Some(Way::Left) && !matches!(after, Some(Way::Right) | None) {
                (Way::Left, Class::Latin)
            } else {
                (Way::Right, if after == Some(Way::Left) { Class::Latin } else { Class::Complex })
            }
        };
        out.push(way);
        fonts.push(font);
    }
    let (mut levels, mut classes) = (vec![base; text.len()], vec![Class::Latin; text.len()]);
    for (n, &(i, c)) in all.iter().enumerate() {
        let l = match out[n] {
            Way::Left => base + (base & 1),
            Way::Right => base | 1,
            Way::Number => (base | 1) | NUMBER,
        };
        levels[i..i + c.len_utf8()].fill(l);
        classes[i..i + c.len_utf8()].fill(fonts[n]);
    }
    (levels, classes)
}

/// A piece of a line in one font, style and direction, its letters' forms found.
struct Seg {
    font: &'static Font,
    style: u32,
    size: f32,
    level: Level,
    /// in the order they are drawn, from the left
    glyphs: Vec<G>,
    /// above and below the letters' feet
    above: f32,
    below: f32,
    raise: f32,
    from: usize,
    to: usize,
}
#[derive(Clone, Copy)]
struct G {
    id: u32,
    /// where in the text (bytes)
    at: usize,
    adv: f32,
    dx: f32,
    dy: f32,
    tab: bool,
}

struct Line {
    segs: Vec<Seg>,
    above: f32,
    below: f32,
    width: f32,
    /// a mark that is a picture: which one, and how large
    picture: Option<(usize, f32)>,
}

/// The style's number in the list.
fn number(styles: &mut Vec<Arc<Style>>, s: &Arc<Style>) -> u32 {
    if let Some(i) = styles.iter().rposition(|x| Arc::ptr_eq(x, s)) {
        return i as u32;
    }
    styles.push(s.clone());
    styles.len() as u32 - 1
}

fn class(c: char) -> Option<Class> {
    let n = c as u32;
    match n {
        0..=0x40 | 0x5B..=0x60 | 0x7B..=0xA9 | 0xAB..=0xB4 | 0xB6..=0xB9 | 0xBB..=0xBF | 0xD7 | 0xF7 | 0x2000..=0x206F | 0x20A0..=0x2BFF => None,
        0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFC | 0x0900..=0x0DFF | 0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF => Some(Class::Complex),
        0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF => Some(Class::East),
        _ => Some(Class::Latin),
    }
}

/// Fonts asked for when a font has not got a letter. PowerPoint takes Arial for Arabic, whatever the font was.
fn others(c: char) -> &'static [&'static str] {
    match c as u32 {
        0x0600..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFC => &["Arial", "Segoe UI", "Times New Roman", "Tahoma", "Geeza Pro", "Noto Naskh Arabic", "DejaVu Sans"],
        0x0590..=0x05FF | 0xFB1D..=0xFB4F => &["Arial", "Times New Roman", "Segoe UI", "Arial Hebrew"],
        // (Coptic, among Greek and by itself; Ethiopic)
        0x03E2..=0x03EF | 0x2C80..=0x2CFF => &["Segoe UI Historic", "Segoe UI Symbol", "Noto Sans Coptic", "New Athena Unicode"],
        0x1200..=0x139F | 0x2D80..=0x2DDF | 0xAB00..=0xAB2F => &["Ebrima", "Nyala", "Kefa"],
        0x0900..=0x0DFF => &["Nirmala UI", "Mangal", "Kohinoor Devanagari"],
        0x0E00..=0x0E7F => &["Leelawadee UI", "Tahoma", "Thonburi"],
        0x3040..=0x30FF => &["Yu Gothic", "MS Gothic", "MS Mincho", "Hiragino Sans"],
        0xAC00..=0xD7FF | 0x1100..=0x11FF => &["Malgun Gothic", "Apple SD Gothic Neo"],
        0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF => &["Microsoft YaHei", "SimSun", "MS Gothic", "PingFang SC", "Hiragino Sans"],
        0x1F000..=0x1FAFF | 0x2600..=0x27BF => &["Segoe UI Symbol", "Segoe UI Emoji", "Apple Symbols"],
        _ => &["Calibri", "Arial", "Segoe UI", "Segoe UI Symbol", "Cambria Math", "Times New Roman", "Arial Unicode MS", "Helvetica", "DejaVu Sans"],
    }
}

/// Fonts by the letters they are for, each asked for once for a whole box of words.
#[derive(Default)]
struct Picker {
    known: Vec<(Arc<str>, bool, bool, Option<char>, Option<&'static Font>)>,
}
impl Picker {
    fn get(&mut self, name: &Arc<str>, s: &Style, letter: Option<char>) -> Option<&'static Font> {
        if let Some(k) = self.known.iter().find(|k| k.0 == *name && k.1 == s.bold && k.2 == s.italic && k.3 == letter) {
            return k.4;
        }
        let f = fonts::get(name, s.bold, s.italic, letter);
        self.known.push((name.clone(), s.bold, s.italic, letter, f));
        f
    }
    /// The font of a style for one of its three kinds of letters.
    fn family(&mut self, class: Class, s: &Style) -> Option<&'static Font> {
        let (name, like) = match class {
            // (an Arabic one for Arabic: a family can have both slanted Latin letters and only upright Arabic ones)
            Class::Complex if !s.complex.is_empty() => (&s.complex, Some('\u{627}')),
            Class::Complex => (&s.latin, Some('\u{627}')),
            Class::East if !s.east.is_empty() => (&s.east, None),
            _ => (&s.latin, None),
        };
        self.get(name, s, like).or_else(|| ["Calibri", "Arial", "Helvetica", "IBM Plex Sans", "Geeza Pro"].iter().find_map(|n| fonts::get(n, s.bold, s.italic, like)))
    }
    fn letter(&mut self, c: char, class: Class, s: &Style) -> Option<&'static Font> {
        let own = self.family(class, s);
        // (marks that are not seen need no font of their own)
        if c.is_control() || matches!(c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2069 | 0xFE00..=0xFE0F | 0xFEFF) || own.is_some_and(|f| f.has(c)) {
            return own;
        }
        others(c).iter().filter_map(|n| fonts::get(n, s.bold, s.italic, Some(c))).find(|f| f.has(c)).or(own)
    }
}

struct Lay {
    out: Laid,
    pick: Picker,
    /// the letters' size and the line spacing as PowerPoint shrank them to fit
    scale: f32,
    tighter: f32,
    /// where the last line's letters end, down to what hangs below their feet
    bottom: f32,
    /// the words of each line, when somebody asks where they were broken
    lines: Option<Vec<String>>,
}

/// The words of a box line by line, as `lay` breaks them.
pub fn lines(t: &Text, w: f32, h: f32) -> Vec<String> {
    let w = if t.quarter % 2 == 1 { h } else { w };
    let mut l = Lay { out: Laid::default(), pick: Picker::default(), scale: t.scale, tighter: t.tighter, bottom: 0.0, lines: Some(Vec::new()) };
    let room = room(t, w);
    for p in &t.paras {
        l.para(p, room, t.wrap, 0.0);
    }
    l.lines.unwrap_or_default()
}
/// How wide a line of a box may be.
fn room(t: &Text, w: f32) -> f32 {
    let columns = t.columns.max(1) as f32;
    ((w - t.inset[0] - t.inset[2] - t.gap * (columns - 1.0)) / columns).max(1.0)
}

/// The words of a box of this size.
pub fn lay(t: &Text, w: f32, h: f32) -> Laid {
    let (w, h) = if t.quarter % 2 == 1 { (h, w) } else { (w, h) };
    let mut l = Lay { out: Laid::default(), pick: Picker::default(), scale: t.scale, tighter: t.tighter, bottom: 0.0, lines: None };
    let columns = t.columns.max(1) as f32;
    let room = room(t, w);
    let tall = h - t.inset[1] - t.inset[3];
    // the lines first, as if the box began at 0
    let mut y = 0.0;
    let mut widest = 0f32;
    let last = t.paras.len().saturating_sub(1);
    for (n, p) in t.paras.iter().enumerate() {
        let size = sized(p.runs.iter().map(|r| r.style.size).fold(0.0, f32::max).max(if p.runs.is_empty() { p.mark.size } else { 0.0 }), t.scale);
        let space = |s: Space| match s {
            Space::Part(v) => v * LINE * size,
            Space::Points(v) => v,
        };
        if n > 0 {
            y += space(p.before);
        }
        let (width, height) = l.para(p, room, t.wrap, y);
        y += height;
        widest = widest.max(width);
        if n < last {
            y += space(p.after);
        }
    }
    let mut out = l.out;
    out.width = widest;
    // (the room wide lines have below them is not there after the last one)
    out.height = l.bottom;
    // columns: the paragraphs' lines flow into the next when the box is full
    // (lines are moved whole; the letters of a line share its height)
    if t.columns > 1 && out.height > tall {
        let part = tall.max(1.0);
        for g in &mut out.glyphs {
            let c = ((g.y - g.size * 0.8) / part).floor().clamp(0.0, columns - 1.0);
            g.x += c * (room + t.gap);
            g.y -= c * part;
        }
        out.height = tall;
    }
    let dy = t.inset[1]
        + match t.anchor {
            Anchor::Top => 0.0,
            Anchor::Middle => (tall - out.height) / 2.0,
            Anchor::Bottom => tall - out.height,
        };
    let mut dx = t.inset[0];
    if t.centered {
        let left = out.glyphs.iter().map(|g| g.x).fold(f32::INFINITY, f32::min);
        if left.is_finite() {
            dx += (room - out.width) / 2.0 - left;
        }
    }
    for g in &mut out.glyphs {
        g.x += dx;
        g.y += dy;
    }
    for b in &mut out.bars {
        b.x += dx;
        b.y += dy;
    }
    for p in &mut out.pictures {
        p.1 += dx;
        p.2 += dy;
    }
    out
}

impl Lay {
    /// One paragraph from `y` down: how wide its widest line is, and how high it is.
    fn para(&mut self, p: &Para, room: f32, wrap: bool, y: f32) -> (f32, f32) {
        let bullet = p.bullet.as_ref().filter(|_| p.runs.iter().any(|r| !r.text.trim_matches('\n').is_empty()));
        let (mut top, mut widest) = (y, 0f32);
        // each part between new lines asked for by the person who wrote it
        let mut parts: Vec<Vec<Run>> = vec![Vec::new()];
        for r in p.runs.iter().flat_map(caps) {
            for (i, piece) in r.text.split('\n').enumerate() {
                if i > 0 {
                    // (an empty line is as high as the new line that ends it, or the paragraph's end)
                    if let Some(l) = parts.last_mut().filter(|l| l.is_empty()) {
                        l.push(Run { text: String::new(), style: r.style.clone() });
                    }
                    parts.push(Vec::new());
                }
                if let Some(l) = parts.last_mut().filter(|_| !piece.is_empty()) {
                    l.push(Run { text: piece.to_string(), style: r.style.clone() });
                }
            }
        }
        let n = parts.len();
        for (i, part) in parts.iter().enumerate() {
            let (w, bottom) = self.lines(p, part, (room, wrap), top, (i == 0, i + 1 == n), bullet.filter(|_| i == 0));
            widest = widest.max(w);
            top = bottom;
        }
        (widest, top - y)
    }

    fn lines(&mut self, p: &Para, runs: &[Run], (room, wrap): (f32, bool), mut top: f32, (first, last): (bool, bool), bullet: Option<&Bullet>) -> (f32, f32) {
        let mut text = String::new();
        let mut spans: Vec<(usize, u32)> = Vec::new();
        for r in runs {
            spans.push((text.len(), number(&mut self.out.styles, &r.style)));
            text.push_str(&r.text);
        }
        let base = p.rtl as Level;
        if text.is_empty() {
            // nothing but its height
            let s = runs.last().map_or(&p.mark, |r| &r.style).clone();
            let size = sized(s.size, self.scale);
            let above = self.pick.family(Class::Latin, &s).map_or(0.8, |f| f.above);
            let (feet, high) = self.high(p, LINE * size * above, LINE * size * (1.0 - above));
            self.bottom = top + feet + LINE * size * (1.0 - above);
            if let Some(l) = &mut self.lines {
                l.push(String::new());
            }
            return (0.0, top + high);
        }
        let (levels, classes) = self.ways(&text, &spans, base);
        let segs = self.shape(&text, &spans, &levels, &classes);
        // how far along the text each byte is, in points, whatever direction it is written in
        let mut along = vec![0f32; text.len() + 1];
        for g in segs.iter().flat_map(|s| &s.glyphs) {
            along[g.at] += g.adv;
        }
        let mut sum = 0.0;
        for a in &mut along {
            let v = *a;
            *a = sum;
            sum += v;
        }
        let breaks: Vec<(usize, bool)> = unicode_linebreak::linebreaks(&text).map(|(i, b)| (i, b == unicode_linebreak::BreakOpportunity::Mandatory)).collect();
        let (mut from, mut widest, mut head) = (0, 0f32, first);
        while from < text.len() {
            // (a mark stands where the outer of the two indents is, never outside the box; the words begin after the hang, or
            // after the mark when it needs more)
            let mark = bullet.filter(|_| head).map(|b| self.mark(p, b));
            let hang = mark.as_ref().map_or(0.0, |m| m.1.max(p.indent.abs()));
            let indent = match &mark {
                Some(_) => (p.start + p.indent.min(0.0)).max(0.0) + hang,
                None => p.start + if head { p.indent } else { 0.0 },
            };
            let wide = (room - indent - p.end).max(1.0);
            // as many words as fit; a word that is longer than the line is cut where it must be
            // (the spaces where a line is broken need no room. Those a person wrote at the very end hang out of it too, unless
            // they go the other way than the paragraph: then they lie on its other side, and need theirs)
            let ends = |to: usize| {
                let mut e = to;
                while text[from..e].ends_with([' ', '\u{3000}']) && (to < text.len() || (levels[e - 1] ^ base) & 1 == 0) {
                    e -= if text[from..e].ends_with(' ') { 1 } else { 3 };
                }
                e
            };
            let shown = |to: usize| along[ends(to)] - along[from];
            let mut to = text.len();
            if wrap && (shown(to) > wide + 0.01 || text[from..].contains('\t')) {
                let mut best = None;
                for &(b, _) in breaks.iter().filter(|b| b.0 > from) {
                    if shown(b) + self.tabs(p, &text[from..b], indent, &along[from..=b]) > wide + 0.01 {
                        break;
                    }
                    best = Some(b);
                }
                to = best.unwrap_or_else(|| {
                    let mut end = from;
                    for (i, c) in text[from..].char_indices() {
                        let e = from + i + c.len_utf8();
                        if along[e] - along[from] > wide && end > from {
                            break;
                        }
                        end = e;
                    }
                    end
                });
            }
            let end = to >= text.len();
            if let Some(l) = &mut self.lines {
                l.push(text[from..to].to_string());
            }
            let line = self.line(&segs, &levels, from, to);
            let (above, high) = self.high(p, line.above, line.below);
            self.bottom = top + above + line.below;
            // (in a box that is as wide as its words all of them have their room)
            let kept = if wrap { ends(to) } else { to };
            let w = self.place(p, line, &text, kept, room, indent, top + above, last && end, mark.map(|m| (m.0, hang)));
            widest = widest.max(w);
            top += high;
            (from, head) = (to, false);
        }
        (widest, top)
    }

    /// From the top of a line to the letters' feet, and to the next line. (Measured on five fonts with spacings from half to
    /// double and from 20 to 100 points. What is under the feet stays as the font has it while it is on the right side of a
    /// quarter of the line; else it takes a quarter of what the line grew or shrank by, and is never less than a quarter.)
    fn high(&self, p: &Para, above: f32, below: f32) -> (f32, f32) {
        let own = above + below;
        let high = match p.line {
            Space::Part(v) => own * (v - self.tighter).max(0.1),
            Space::Points(v) => v.max(0.1),
        };
        let (more, quarter) = (high - own, high / 4.0);
        let under = if (more > 0.0 && below < quarter) || (more < 0.0 && below > quarter) { quarter.max(below + more / 4.0) } else { below };
        (high - under, high)
    }

    /// How much the tabs in a piece of text add to its width.
    fn tabs(&self, p: &Para, text: &str, indent: f32, along: &[f32]) -> f32 {
        let (mut more, start) = (0.0, along.first().copied().unwrap_or(0.0));
        for (i, _) in text.match_indices('\t') {
            let x = indent + along[i] - start + more;
            more += self.stop(p, x).0 - x;
        }
        more
    }
    /// The next tab stop after `x`.
    fn stop(&self, p: &Para, x: f32) -> (f32, Align) {
        let tab = p.tab.max(4.0);
        // (the text's own beginning is a stop too)
        let hang = (p.start > x + 0.1).then_some((p.start, Align::Left));
        let own = p.tabs.iter().filter(|t| t.0 > x + 0.1).fold(None, |a: Option<(f32, Align)>, t| if a.is_some_and(|a| a.0 <= t.0) { a } else { Some(*t) });
        match (own, hang) {
            (Some(o), Some(h)) => if o.0 <= h.0 { o } else { h },
            (Some(o), None) => o,
            (None, Some(h)) => h,
            _ => (((x + 0.1) / tab).floor() * tab + tab, Align::Left),
        }
    }

    /// Each letter's direction and font, by the language its style says.
    fn ways(&self, text: &str, spans: &[(usize, u32)], base: Level) -> (Vec<Level>, Vec<Class>) {
        let right = |i: usize| spans.iter().rev().find(|s| s.0 <= i).is_some_and(|s| self.out.styles[s.1 as usize].right);
        ways(text, &right, base)
    }

    /// The text cut into pieces of one font, style and direction, and each letter's form.
    fn shape(&mut self, text: &str, spans: &[(usize, u32)], levels: &[Level], classes: &[Class]) -> Vec<Seg> {
        struct Cut {
            from: usize,
            font: Option<&'static Font>,
            style: u32,
            level: Level,
            script: Kind,
            tab: bool,
            /// where another colour or line begins in it
            looks: Vec<(usize, u32)>,
        }
        // (letters join over a change of colour, never over one of size or weight)
        let alike = |a: &Style, b: &Style| (a.size, a.bold, a.italic, a.spread, a.raise, a.kern) == (b.size, b.bold, b.italic, b.spread, b.raise, b.kern);
        let mut cuts: Vec<Cut> = Vec::new();
        let mut span = 0;
        for (i, c) in text.char_indices() {
            while spans.get(span + 1).is_some_and(|s| s.0 <= i) {
                span += 1;
            }
            let style = spans[span].1;
            let s = self.out.styles[style as usize].clone();
            let mark = matches!(c.script(), Kind::Inherited);
            let font = match cuts.last() {
                // (a mark stays with its letter)
                Some(l) if mark && l.font.is_some_and(|f| f.has(c)) => l.font,
                _ => self.pick.letter(c, classes[i], &s),
            };
            let script = c.script();
            let tab = c == '\t';
            if let Some(l) = cuts.last_mut() {
                let common = matches!(script, Kind::Common | Kind::Inherited);
                if l.font.map(std::ptr::from_ref) == font.map(std::ptr::from_ref) && (l.style == style || alike(&self.out.styles[l.style as usize], &s)) && l.level == levels[i] && !tab && !l.tab && (common || l.script == script || matches!(l.script, Kind::Common | Kind::Inherited)) {
                    if matches!(l.script, Kind::Common | Kind::Inherited) {
                        l.script = script;
                    }
                    if l.looks.last().map_or(l.style, |k| k.1) != style {
                        l.looks.push((i, style));
                    }
                    continue;
                }
            }
            cuts.push(Cut { from: i, font, style, level: levels[i], script, tab, looks: Vec::new() });
        }
        let ends: Vec<usize> = cuts.iter().skip(1).map(|c| c.from).chain([text.len()]).collect();
        let mut out = Vec::with_capacity(cuts.len());
        for (c, to) in cuts.iter().zip(ends) {
            let Some(font) = c.font else { continue };
            let s = &self.out.styles[c.style as usize];
            let mut size = sized(s.size, self.scale);
            let whole = size;
            // (above or below the line: two thirds as large)
            if s.raise != 0.0 {
                size *= 2.0 / 3.0;
            }
            let glyphs = if c.tab {
                vec![G { id: 0, at: c.from, adv: 0.0, dx: 0.0, dy: 0.0, tab: true }]
            } else {
                glyphs(font, &text[c.from..to], c.from, c.level, c.script, s, size)
            };
            let all = Seg { font, style: c.style, size, level: c.level, glyphs, above: LINE * whole * font.above, below: LINE * whole * (1.0 - font.above), raise: s.raise * whole, from: c.from, to };
            if c.looks.is_empty() {
                out.push(all);
                continue;
            }
            // (each look its own letters; two that became one have the first one's)
            let begins = std::iter::once((c.from, c.style)).chain(c.looks.iter().copied());
            for (i, (a, style)) in begins.enumerate() {
                let b = c.looks.get(i).map_or(to, |l| l.0);
                out.push(Seg { style, glyphs: all.glyphs.iter().filter(|g| g.at >= a && g.at < b).copied().collect(), from: a, to: b, ..all });
            }
        }
        out
    }

    /// The pieces of one line in the order they are seen from the left.
    fn line(&self, segs: &[Seg], levels: &[Level], from: usize, to: usize) -> Line {
        let mut own: Vec<Seg> = Vec::new();
        for s in segs.iter().filter(|s| s.from < to && s.to > from) {
            let (a, b) = (s.from.max(from), s.to.min(to));
            own.push(Seg { glyphs: s.glyphs.iter().filter(|g| g.at >= a && g.at < b).copied().collect(), level: levels[a], from: a, to: b, ..*s });
        }
        // (as high as its largest letters ask for, whatever fonts are in it; each font wants its own room above and below the
        // feet, and the line is shared out by the most of both)
        let most = |f: &dyn Fn(&Seg) -> f32| own.iter().map(f).fold(0.0, f32::max);
        let (a, b, high) = (most(&|s| s.above), most(&|s| s.below), most(&|s| s.above + s.below));
        let above = if a + b > 0.0 { high * a / (a + b) } else { 0.0 };
        let below = high - above;
        // from the deepest level up, what is written the other way is turned round
        let (max, min) = (own.iter().map(|s| deep(s.level)).max().unwrap_or(0), own.iter().map(|s| deep(s.level)).filter(|l| l & 1 == 1).min().unwrap_or(u8::MAX));
        for l in (min..=max).rev() {
            let mut i = 0;
            while i < own.len() {
                if deep(own[i].level) < l {
                    i += 1;
                    continue;
                }
                let e = (i..own.len()).find(|&j| deep(own[j].level) < l).unwrap_or(own.len());
                own[i..e].reverse();
                i = e;
            }
        }
        Line { segs: own, above, below, width: 0.0, picture: None }
    }

    /// A line's letters put where they go. Gives how far the line reaches.
    #[allow(clippy::too_many_arguments)]
    fn place(&mut self, p: &Para, mut line: Line, text: &str, kept: usize, room: f32, indent: f32, feet: f32, last: bool, mark: Option<(Line, f32)>) -> f32 {
        // (nothing is left of the spaces that are not seen)
        for s in &mut line.segs {
            s.glyphs.retain(|g| g.at < kept);
        }
        let space = |g: &G| text.as_bytes().get(g.at) == Some(&b' ');
        // tabs, from the side the paragraph begins at
        if line.segs.iter().any(|s| s.glyphs.iter().any(|g| g.tab)) {
            let mut order: Vec<(usize, usize, usize)> = line.segs.iter().enumerate().flat_map(|(i, s)| s.glyphs.iter().enumerate().map(move |(j, g)| (g.at, i, j))).collect();
            order.sort_unstable();
            let mut x = indent;
            for k in 0..order.len() {
                let (_, i, j) = order[k];
                if line.segs[i].glyphs[j].tab {
                    let (stop, how) = self.stop(p, x);
                    let after: f32 = order[k + 1..].iter().map(|o| &line.segs[o.1].glyphs[o.2]).take_while(|g| !g.tab).map(|g| g.adv).sum();
                    let to = match how {
                        Align::Center => stop - after / 2.0,
                        Align::Right => stop - after,
                        _ => stop,
                    };
                    line.segs[i].glyphs[j].adv = (to - x).max(0.0);
                }
                x += line.segs[i].glyphs[j].adv;
            }
        }
        line.width = line.segs.iter().flat_map(|s| &s.glyphs).map(|g| g.adv).sum();
        let wide = room - indent - p.end;
        let left = wide - line.width;
        // (the last line of a paragraph is not stretched)
        let full = left > 0.0 && (p.align == Align::Spread || (!last && matches!(p.align, Align::Both | Align::Stretched)));
        let mut longer: Vec<(usize, usize, f32)> = Vec::new();
        let mut filled = false;
        if full {
            let mut rest = left;
            if p.align == Align::Stretched {
                (longer, rest) = kashidas(&line, &self.out.styles, text, left);
            }
            let n = line.segs.iter().flat_map(|s| &s.glyphs).filter(|g| space(g)).count();
            filled = n > 0 || !longer.is_empty();
            if n > 0 {
                line.segs.iter_mut().flat_map(|s| &mut s.glyphs).filter(|g| space(g)).for_each(|g| g.adv += rest / n as f32);
            }
        }
        // from the paragraph's own side: its indent is at the right when it is written from the right
        let (l, r) = if p.rtl { (p.end, indent) } else { (indent, p.end) };
        let free = room - l - r - line.width;
        let mut x = l + if filled {
            0.0
        } else {
            match p.align {
                Align::Left => 0.0,
                Align::Center => free / 2.0,
                Align::Right => free,
                _ => if p.rtl { free } else { 0.0 },
            }
        };
        // (the mark goes with the words, wherever the line is put)
        if let Some((m, hang)) = mark {
            let words = if filled { wide } else { line.width };
            self.bullet(p, &m, if p.rtl { x + words + hang } else { x - hang }, feet);
        }
        for (i, s) in line.segs.iter().enumerate() {
            let begin = x;
            let y = feet - s.raise;
            for (j, g) in s.glyphs.iter().enumerate() {
                if let Some(k) = longer.iter().find(|k| k.0 == i && k.1 == j) {
                    // (at the left of the letter's own form: Arabic goes on there)
                    self.kashida(s, x, y, k.2);
                    x += k.2;
                }
                if !g.tab {
                    self.out.glyphs.push(Glyph { font: s.font, id: g.id, x: x + g.dx, y: y - g.dy, size: s.size, wide: 0.0, style: s.style });
                }
                x += g.adv;
            }
            self.bars(s, begin, x, feet);
        }
        l + line.width.max(if filled { wide } else { 0.0 }) + r
    }

    fn kashida(&mut self, s: &Seg, x: f32, y: f32, wide: f32) {
        let Some(id) = s.font.glyph('\u{640}') else { return };
        let own = s.font.width(id) * s.size;
        if own <= 0.0 {
            return;
        }
        let n = (wide / own).ceil().max(1.0) as usize;
        let each = wide / n as f32;
        for k in 0..n.min(400) {
            self.out.glyphs.push(Glyph { font: s.font, id, x: x + k as f32 * each, y, size: s.size, wide: each / own, style: s.style });
        }
    }

    /// The lines under and through a piece, and the colour behind it.
    fn bars(&mut self, s: &Seg, from: f32, to: f32, feet: f32) {
        let st = self.out.styles[s.style as usize].clone();
        let (w, size) = (to - from, s.size);
        if w <= 0.0 {
            return;
        }
        if let Some(c) = st.behind {
            self.out.bars.push(Bar { x: from, y: feet - s.above, w, h: s.above + s.below, paint: Paint::Color(c), behind: true, kind: Underline::Single });
        }
        let thick = s.font.under.1 * size;
        if st.underline != Underline::None {
            let y = feet - s.raise + s.font.under.0 * size - thick / 2.0;
            let h = if st.underline == Underline::Heavy { thick * 2.0 } else { thick };
            self.out.bars.push(Bar { x: from, y, w, h, paint: st.fill.clone(), behind: false, kind: st.underline });
            if st.underline == Underline::Double {
                self.out.bars.push(Bar { x: from, y: y + thick * 2.0, w, h: thick, paint: st.fill.clone(), behind: false, kind: Underline::Single });
            }
        }
        let y = feet - s.raise - s.font.through * size - thick / 2.0;
        match st.strike {
            0 => {}
            1 => self.out.bars.push(Bar { x: from, y, w, h: thick, paint: st.fill.clone(), behind: false, kind: Underline::Single }),
            _ => {
                for d in [-thick, thick] {
                    self.out.bars.push(Bar { x: from, y: y + d, w, h: thick, paint: st.fill.clone(), behind: false, kind: Underline::Single });
                }
            }
        }
    }

    /// The mark before a paragraph, and how wide it is.
    fn mark(&mut self, p: &Para, b: &Bullet) -> (Line, f32) {
        let size = sized(b.style.size, self.scale);
        if let Some(id) = b.picture {
            return (Line { segs: Vec::new(), above: 0.0, below: 0.0, width: size * 0.8, picture: Some((id, size)) }, size * 0.8);
        }
        let n = number(&mut self.out.styles, &b.style);
        let (levels, classes) = self.ways(&b.text, &[(0, n)], p.rtl as Level);
        let segs = self.shape(&b.text, &[(0, n)], &levels, &classes);
        let mut line = self.line(&segs, &levels, 0, b.text.len());
        line.width = line.segs.iter().flat_map(|s| &s.glyphs).map(|g| g.adv).sum();
        let w = line.width;
        (line, w)
    }

    /// The mark put where it goes: from `x` on, or up to `x` when the paragraph is written from the right.
    fn bullet(&mut self, p: &Para, mark: &Line, x: f32, feet: f32) {
        let mut x = if p.rtl { x - mark.width } else { x };
        if let Some((id, size)) = mark.picture {
            self.out.pictures.push((id, x, feet - size * 0.72, size * 0.8));
        }
        for s in &mark.segs {
            for g in &s.glyphs {
                self.out.glyphs.push(Glyph { font: s.font, id: g.id, x: x + g.dx, y: feet - g.dy, size: s.size, wide: 0.0, style: s.style });
                x += g.adv;
            }
        }
    }
}

/// How large letters are in a box whose text was shrunk to fit: whole points then.
fn sized(size: f32, scale: f32) -> f32 {
    if scale == 1.0 { size } else { (size * scale).round().max(1.0) }
}

/// PowerPoint measures in eighths of a point.
fn eighths(v: f32) -> f32 {
    (v * 8.0).round() / 8.0
}

/// The forms of a piece's letters, from the left as they are seen.
fn glyphs(font: &'static Font, text: &str, from: usize, level: Level, script: Kind, s: &Style, size: f32) -> Vec<G> {
    let mut b = UnicodeBuffer::new();
    for (i, c) in text.char_indices() {
        // (a font of symbols has its own numbers for them)
        let c = if font.symbol && (c as u32) < 256 && !c.is_control() { char::from_u32(0xF000 + c as u32).unwrap_or(c) } else { c };
        b.add(c, i as u32);
    }
    b.set_direction(if rtl(level) { Direction::RightToLeft } else { Direction::LeftToRight });
    let tag = script.short_name().as_bytes();
    let tag = <[u8; 4]>::try_from(tag).ok().map(|t| harfrust::Tag::new(&t));
    b.set_script(tag.and_then(Script::from_iso15924_tag).filter(|_| !matches!(script, Kind::Common | Kind::Inherited)).unwrap_or(harfrust::script::LATIN));
    let off = |t: &[u8; 4]| Feature::new(harfrust::Tag::new(t), 0, ..);
    let latin = !matches!(script, Kind::Arabic | Kind::Syriac | Kind::Hebrew);
    let mut f: Vec<Feature> = Vec::new();
    if latin {
        f.extend([off(b"liga"), off(b"clig")]);
        // (numbers and signs among Arabic words are set with them, and those are always kerned: the two ones of 11 stand closer)
        if !(s.kern && font.pairs() || s.right && matches!(script, Kind::Common | Kind::Inherited)) {
            f.push(off(b"kern"));
        }
    }
    let shaped = font.shaper().shape(b, &f);
    let k = size / font.upm;
    let mut out: Vec<G> = shaped
        .glyph_infos()
        .iter()
        .zip(shaped.glyph_positions())
        .map(|(i, p)| G { id: i.glyph_id, at: from + i.cluster as usize, adv: eighths(p.x_advance as f32 * k), dx: p.x_offset as f32 * k, dy: p.y_offset as f32 * k, tab: false })
        .collect();
    if s.spread != 0.0 {
        // (after each letter. PowerPoint does not bring a letter with marks closer to the next)
        for i in 0..out.len() {
            let ends = if rtl(level) { i == 0 || out[i - 1].at != out[i].at } else { i + 1 == out.len() || out[i + 1].at != out[i].at };
            if out[i].adv > 0.0 && (s.spread > 0.0 || ends) {
                out[i].adv += s.spread;
            }
        }
    }
    out
}

/// Capitals: the run with its letters made large, or cut into large and small ones.
fn caps(r: &Run) -> Vec<Run> {
    match r.style.caps {
        Caps::No => vec![r.clone()],
        Caps::All => vec![Run { text: r.text.to_uppercase(), style: r.style.clone() }],
        Caps::Small => {
            let small = Arc::new(Style { size: r.style.size * 0.8, caps: Caps::No, ..(*r.style).clone() });
            let mut out: Vec<Run> = Vec::new();
            let mut was = None;
            for c in r.text.chars() {
                let low = c.is_lowercase();
                if was != Some(low) {
                    out.push(Run { text: String::new(), style: if low { small.clone() } else { r.style.clone() } });
                    was = Some(low);
                }
                if let Some(o) = out.last_mut() {
                    o.text.extend(c.to_uppercase());
                }
            }
            out
        }
    }
}

/// Whether an Arabic letter goes on from the one before it, and on to the next.
fn joins(c: char) -> (bool, bool) {
    match c as u32 {
        0x622..=0x625 | 0x627 | 0x629 | 0x62F..=0x632 | 0x648 | 0x671..=0x673 | 0x675..=0x677 | 0x688..=0x699 | 0x6C0 | 0x6C3..=0x6CB | 0x6CD | 0x6CF | 0x6D2 | 0x6D3 | 0x6D5 | 0x6EE | 0x6EF => (true, false),
        0x626 | 0x628 | 0x62A..=0x62E | 0x633..=0x647 | 0x649 | 0x64A | 0x66E | 0x66F | 0x678..=0x687 | 0x69A..=0x6BF | 0x6C1 | 0x6C2 | 0x6CC | 0x6CE | 0x6D0 | 0x6D1 | 0x6FA..=0x6FC | 0x6FF => (true, true),
        _ => (false, false),
    }
}

/// Where a line that reaches both edges has its Arabic letters made longer, (piece, letter, points), and what is left over
/// for its spaces. PowerPoint's rule, read letter by letter from its own lines (26 Dec 2026: the user's song files and 360
/// made-up words). Each word is made longer in one place, and all of them by as much. There is a least
/// (`Font::least`): when there is not enough for all, the last words of the line get that much, and the spaces the rest.
fn kashidas(line: &Line, styles: &[Arc<Style>], text: &str, left: f32) -> (Vec<(usize, usize, f32)>, f32) {
    // the letters' forms in the order they are read: where they begin in the text, and where they are drawn
    let mut forms: Vec<(usize, usize, usize)> = Vec::new();
    for (i, s) in line.segs.iter().enumerate().filter(|(_, s)| rtl(s.level)) {
        forms.extend(s.glyphs.iter().enumerate().filter(|(j, g)| *j == 0 || s.glyphs[j - 1].at != g.at).map(|(j, g)| (g.at, i, j)));
    }
    forms.sort_unstable();
    let end = |k: usize| forms.get(k + 1).map_or(usize::MAX, |n| n.0).min(line.segs[forms[k].1].to);
    // (without their marks; two letters can be one form)
    let letters = |k: usize| text[forms[k].0..end(k)].chars().filter(|c| !matches!(c.script(), Kind::Inherited));
    let same = |a: &Seg, b: &Seg| {
        let (x, y) = (&styles[a.style as usize], &styles[b.style as usize]);
        std::ptr::eq(a.font, b.font) && (a.size, x.bold, x.italic) == (b.size, y.bold, y.italic)
    };
    let joined = |k: usize| k + 1 < forms.len() && end(k) == forms[k + 1].0 && same(&line.segs[forms[k].1], &line.segs[forms[k + 1].1]) && letters(k).last().is_some_and(|c| joins(c).1) && letters(k + 1).next().is_some_and(|c| joins(c).0);
    // the better a place, the lower its number; of two that are as good the later one is taken
    let place = |k: usize| {
        let (a, b) = (letters(k).last().unwrap_or(' '), letters(k + 1).next().unwrap_or(' '));
        let last = !joined(k + 1);
        match b {
            // (where somebody has made it longer already)
            '\u{640}' => 1,
            _ if matches!(a, 'س' | 'ش' | 'ص' | 'ض') => 2,
            _ if letters(k + 1).count() > 1 => 8,
            'ه' | 'ة' | 'د' | 'ذ' if last => 3,
            'ا' | 'أ' | 'إ' | 'آ' | 'ٱ' | 'ل' | 'ك' | 'ک' | 'گ' | 'ب' | 'ت' | 'ث' | 'پ' if last => 4,
            'و' | 'ؤ' | 'ع' | 'غ' | 'ف' | 'ق' | 'ڤ' if last => 5,
            'ر' | 'ز' | 'ي' | 'ى' | 'ئ' | 'ی' if last => 6,
            'ب' | 'ت' | 'ث' | 'پ' | 'ن' | 'ي' | 'ئ' | 'ی' if !last => 7,
            _ => 8,
        }
    };
    let mut spots: Vec<(usize, usize, f32)> = Vec::new();
    let mut best: Option<(u8, usize)> = None;
    for k in 0..forms.len() {
        if joined(k) {
            let n = place(k);
            if best.is_none_or(|b| n <= b.0) {
                best = Some((n, k));
            }
        } else if k + 1 == forms.len() || end(k) != forms[k + 1].0 || text[forms[k + 1].0..].starts_with(char::is_whitespace) {
            // (the word ends here)
            if let Some((_, k)) = best.take() {
                let s = &line.segs[forms[k].1];
                if let Some(w) = s.font.least() {
                    spots.push((forms[k].1, forms[k].2, eighths(w * s.size)));
                }
            }
        }
    }
    let each = left / spots.len().max(1) as f32;
    if !spots.is_empty() && spots.iter().all(|s| each >= s.2) {
        return (spots.iter().map(|s| (s.0, s.1, each)).collect(), 0.0);
    }
    let mut rest = left;
    let given: Vec<_> = spots.into_iter().rev().take_while(|s| { rest -= s.2; rest > -0.01 }).collect();
    (given.clone(), left - given.iter().map(|s| s.2).sum::<f32>())
}

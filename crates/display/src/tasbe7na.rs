//! The slides as the Tasbe7na app shows them (Settings -> Display -> Slide style; 26 Dec 2026, the user: "see how it does its
//! font and how it shows things on slides like for repeating 2x. Give me this exact font and look in the app as an option";
//! "and check how it does Bible verses too, especially long ones"). Taken from tasbe7na.com/web, its second screen at 1280 x
//! 720: the font Jomhuria, white on black (or black on white, or white with a black edge over green and nothing), as large as
//! the screen holds in nearly all its width; the part of a song sung again in small grey brackets, the times after them; its
//! verse's number, or the chorus's sign, before a part's first slide; the chorus in a pale red. A Bible verse is one slide
//! however long, its number in brackets before it and the chapter small in the corner.
use crate::layout::{Block, rgb};
use crate::state::{DisplaySettings, VerseText};
use aca_ui::{Align, Dir, Para, Span};
use iced::Color;

/// Sizes in 100 of the height: a song's words and a verse's at the most, the chapter in the corner.
pub const SONG: f32 = 20.0;
pub const VERSE: f32 = 16.0;
const CHAPTER: f32 = 6.0;
/// Its lines' height, times the size of the letters; the small signs', next to the words.
pub const LINE: f32 = 1.43;
const SMALL: f32 = 0.55;
/// What stays free, in points of a 1080p screen: beside the words, over and under them, beside the chapter.
pub const SIDE: f32 = 12.0;
pub const TALL: f32 = 4.0;
const CORNER: f32 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    pub text: Color,
    pub chorus: Color,
    /// (ق)
    pub sign: Color,
    /// (1), and a verse's number
    pub number: Color,
    /// the brackets of what is sung again
    pub mark: Color,
    pub chapter: Color,
    pub en: Color,
    /// a black edge around every letter
    pub edge: bool,
}
pub fn ink(s: &DisplaySettings) -> Ink {
    let pale = rgb(0xd8c2be);
    let a = |c: Color, a: f32| Color { a, ..c };
    let on = |text: Color, chorus: Color, en: Color| Ink { text, chorus, sign: rgb(0x904a43), number: a(pale, 0.7), mark: rgb(0x9e9e9e), chapter: a(pale, 0.5), en, edge: false };
    let w = Color::WHITE;
    match s.background() {
        "light" => on(Color::BLACK, Color::BLACK, rgb(0x534341)),
        "transparent" | "green" => Ink { text: w, chorus: w, sign: w, number: w, mark: w, chapter: w, en: w, edge: true },
        _ => on(w, pale, pale),
    }
}

/// A line cut where what is sung again begins and ends; `marks`: (at this letter, the times; 0: it begins).
fn line(words: &str, marks: &[(usize, u32)], c: Color, out: &mut Vec<Span>) {
    let letters: Vec<char> = words.chars().collect();
    let mut at = 0;
    for &(to, times) in marks {
        let to = to.clamp(at, letters.len());
        if to > at {
            out.push(Span::new(letters[at..to].iter().collect::<String>()));
            at = to;
        }
        out.push(small(&if times == 0 { "(".to_string() } else { format!("){times}") }, c));
    }
    if at < letters.len() {
        out.push(Span::new(letters[at..].iter().collect::<String>()));
    }
}
fn small(t: &str, c: Color) -> Span {
    Span::new(t).scale(SMALL).color(c).apart()
}
/// (the space after a number: as small as it, and no line ends there)
fn gap() -> Span {
    Span::new("\u{a0}").scale(SMALL)
}

/// A song's slide. `lead`: "1" before a verse's first slide, "ق" or "ق2" before the chorus's; `marks`: (line, letter, times).
pub fn song(lines: &[String], lead: &str, chorus: bool, marks: &[(usize, usize, u32)], ink: &Ink) -> Vec<Span> {
    let mut out = vec![Span::new("")];
    if !lead.is_empty() {
        out.push(small(&format!("({lead})"), if chorus { ink.sign } else { ink.number }));
        out.push(gap());
    }
    let mut first = true;
    for (i, l) in lines.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
        if !std::mem::take(&mut first) {
            out.push(Span::new("\n"));
        }
        let (words, again) = crate::layout::repeat_mark(l);
        let mut here: Vec<(usize, u32)> = marks.iter().filter(|m| m.0 == i).map(|m| (m.1, m.2)).collect();
        // (a song whose places are not known: the whole line)
        if let (Some(n), true) = (again.and_then(|n| n.parse().ok()), marks.is_empty()) {
            here = vec![(0, 0), (usize::MAX, n)];
        }
        // (where one ends and the next begins: its end first)
        here.sort_by_key(|&(at, times)| (at, times == 0));
        line(words, &here, ink.mark, &mut out);
    }
    out
}

/// A verse, or several, each with its number before it.
pub fn verses(v: &[VerseText], tashkeel: bool, numbers: bool, ink: &Ink) -> Vec<Span> {
    let mut out = vec![Span::new("")];
    for (i, v) in v.iter().enumerate() {
        if i > 0 {
            out.push(Span::new(" "));
        }
        if numbers && !v.n.is_empty() {
            out.push(small(&format!("({})", v.n), ink.number));
            out.push(gap());
        }
        out.push(Span::new(if tashkeel { v.text.clone() } else { crate::layout::plain(&v.text) }));
    }
    out
}

/// "يوحنا 3" of «يوحنا ٣: ١٦»
fn chapter(label: &str) -> String {
    let head = label.rsplit_once(':').map_or(label, |x| x.0);
    head.trim().chars().map(|c| ('٠'..='٩').contains(&c).then(|| char::from_digit(c as u32 - '٠' as u32, 10)).flatten().unwrap_or(c)).collect()
}
/// The chapter in the corner: its block (as wide as it is), and how far it stands from the left.
pub fn corner(label: &str, ink: &Ink, heavier: f32, h: f32) -> (Block, f32) {
    let b = block(vec![Span::new(chapter(label))], ink.chapter, ink.edge, heavier, CHAPTER * h / 100.0, h, f32::INFINITY, Align::Left);
    let w = b.para.measure(None).ink_w.ceil() + 2.0;
    (Block { width: w, ..b }, CORNER * h / 1080.0)
}

/// Words in this look, `size` large. Over green or nothing their black edge is drawn first, the words over it.
#[allow(clippy::too_many_arguments)]
pub fn block(spans: Vec<Span>, color: Color, edge: bool, heavier: f32, size: f32, h: f32, width: f32, align: Align) -> Block {
    let f = aca_ui::fonts::arabic_font("jomhuria");
    let para = |spans: Vec<Span>, c: Color| Para::rich(spans).font(aca_ui::fonts::font(f.family, 400)).size(size).line_height(LINE).color(c).align(align).dir(Dir::Rtl);
    let words = para(spans.clone(), color).heavier(heavier);
    let (para, over) = if edge {
        // (0.045 of the letters, 1.5 to 6 points of a 1080p screen, in the middle of their edge)
        let k = h / 1080.0;
        let line = (0.045 * size).clamp(1.5 * k, 6.0 * k) / size.max(1.0);
        let black = spans.into_iter().map(|s| { let thick = heavier + line / s.scale; s.color(Color::BLACK).heavier(thick) }).collect();
        (para(black, Color::BLACK).heavier(heavier + line), Some((words, 0.0)))
    } else {
        (words, None)
    };
    Block { para, top: 0.0, width, height: 0.0, lines: 0, over }
}

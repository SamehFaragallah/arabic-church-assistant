//! The welcome's part of styles.css (`.welcome`, `.wc-*`, `.wm-*`, `.callout`) on the console's colours, and the
//! builders the pages share. Every measure is the page's own (22 Dec 2026, side by side with it: docs/look): a border is
//! whole points of the screen and takes its own room, and the letters stand where the browser had them (snap.rs, one file
//! with crates/settings).
use crate::icons;
use crate::snap::{T, faces, ico, in_order, line};
use crate::widgets::{Corner, mark};
use aca_ui::fonts::{NASKH, PLEX, PLEX_ARABIC, font};
use aca_ui::{Dir, Span};
use iced::border::Radius;
use iced::widget::{Space, container, row};
use iced::{Background, Border, Color, Element, Font, Length, Padding, Shadow, Theme, Vector};

pub use aca_ui::theme::{BAR, BG, FIELD, GOLD, GOLD_LINE, GOLD_SOFT, GREEN, HOVER, LINE, LINE_2, MUTED, ON_GOLD, PANEL, PANEL_2, RED, SOFT, TEXT, TEAL};

const fn gold(a: f32) -> Color {
    Color { a, ..GOLD }
}
pub const GOLD_05: Color = gold(0.05);
pub const GOLD_08: Color = gold(0.08);
pub const GOLD_09: Color = gold(0.09);
pub const GOLD_12: Color = gold(0.12);
pub const GOLD_16: Color = gold(0.16);
pub const GOLD_20: Color = gold(0.2);
pub const GOLD_25: Color = gold(0.25);
pub const GOLD_40: Color = gold(0.4);
/// `.welcome`: the page behind, darkened
pub const SHADE: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.62 };
pub const STAGE: Color = Color::from_rgb8(0x0b, 0x0c, 0x0e);
pub const PHONE: Color = Color::from_rgb8(0x08, 0x09, 0x0a);
/// a translation's words on the phone (`.wm-line b`)
pub const SAID: Color = Color::from_rgb8(0xe8, 0xc9, 0x8a);
/// --radius, --r
pub const RADIUS: f32 = 6.0;
pub const R: f32 = 4.0;

pub fn hex(c: u32) -> Color {
    Color::from_rgb8(((c >> 16) & 0xff) as u8, ((c >> 8) & 0xff) as u8, (c & 0xff) as u8)
}
/// `c` laid over `on`, as one plain colour
pub fn over(c: Color, on: Color) -> Color {
    let m = |c_: f32, o: f32| c_ * c.a + o * (1.0 - c.a);
    Color { r: m(c.r, on.r), g: m(c.g, on.g), b: m(c.b, on.b), a: 1.0 }
}

// ---- boxes ----

/// A border of `px`, in whole points of the screen
pub fn bd(color: Color, px: f32, radius: f32) -> Border {
    Border { color, width: if px > 0.0 { line(px) } else { 0.0 }, radius: radius.into() }
}
/// A box's room inside with its border of 1 px round it (the page's borders take their own room)
pub fn pad(top: f32, right: f32, bottom: f32, left: f32) -> Padding {
    let b = line(1.0);
    Padding { top: top + b, right: right + b, bottom: bottom + b, left: left + b }
}
/// A box's look: background, a border of 1 px, corners
pub fn boxed(bg: Color, edge: Color, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(Background::Color(bg)), border: bd(edge, if edge.a > 0.0 { 1.0 } else { 0.0 }, radius), ..Default::default() }
}
pub fn fill(bg: Color, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(Background::Color(bg)), border: bd(Color::TRANSPARENT, 0.0, radius), ..Default::default() }
}
/// A part that fills corners of the picture it is in (`overflow: hidden` in a box with a border and corners of --radius):
/// they are as round as that box's inside. In the order top left, top right, bottom right, bottom left.
pub fn fill_in(bg: Color, corners: [bool; 4]) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let r = corners.map(|on| if on { RADIUS - line(1.0) } else { 0.0 });
        let radius = Radius { top_left: r[0], top_right: r[1], bottom_right: r[2], bottom_left: r[3] };
        container::Style { background: Some(Background::Color(bg)), border: Border { color: Color::TRANSPARENT, width: 0.0, radius }, ..Default::default() }
    }
}
pub fn shadowed(bg: Color, edge: Color, radius: f32, y: f32, blur: f32, a: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(bg)),
        border: bd(edge, 1.0, radius),
        shadow: Shadow { color: Color { a, ..Color::BLACK }, offset: Vector::new(0.0, y), blur_radius: blur },
        ..Default::default()
    }
}

/// a line one point across (a border on one side only)
pub fn hline<'a, M: 'a>(c: Color) -> Element<'a, M> {
    container(Space::new()).width(Length::Fill).height(line(1.0)).style(fill(c, 0.0)).into()
}
pub fn vline<'a, M: 'a>(c: Color) -> Element<'a, M> {
    container(Space::new()).width(line(1.0)).height(Length::Fill).style(fill(c, 0.0)).into()
}
/// A small shape in one colour (`<i>`: a dot, a square, a bar)
pub fn shape<'a, M: 'a>(w: impl Into<Length>, h: f32, c: Color, radius: f32) -> Element<'a, M> {
    container(Space::new()).width(w).height(h).style(fill(c, radius)).into()
}

// ---- letters ----

/// Arabic letters in it
pub fn has_arabic(s: &str) -> bool {
    s.chars().any(|c| matches!(c as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF))
}

/// The interface's letters: IBM Plex Sans, or Plex Sans Arabic in an Arabic box and all over an Arabic page (`--ui`, `--uiar`;
/// i18n.js made the first the second)
pub fn ui(ar: bool, weight: u16) -> Font {
    if ar { font(PLEX_ARABIC, weight) } else { font(PLEX, weight) }
}

/// 0-9 as Arabic-Indic digits in Arabic (`digits` of the page)
pub fn digits(ar: bool, n: impl ToString) -> String {
    let s = n.to_string();
    if ar { aca_ui::i18n::arabic_digits(&s) } else { s }
}

/// The text's direction in a box: right to left in an Arabic one
pub fn dir_of(ar: bool) -> Dir {
    if ar { Dir::Rtl } else { Dir::Ltr }
}

/// Words in the letters of a box (`ar`: an Arabic one), read by `dir`
pub fn tx(s: &str, size: f32, color: Color, weight: u16, ar: bool, dir: Dir) -> T {
    T::rich(faces(s, weight, ar), ui(ar, weight), size, 1.45, color).dir(dir)
}
/// The page's own words: its letters, its direction
pub fn words(s: &str, size: f32, color: Color, weight: u16, ar: bool) -> T {
    tx(s, size, color, weight, ar, dir_of(ar))
}
/// The Bible's and the songs' letters (`--ar`: Noto Naskh Arabic)
pub fn naskh(s: &str, size: f32, color: Color, line_height: f32) -> T {
    T::new(s, font(NASKH, 400), size, line_height, color).dir(Dir::Rtl)
}

/// The page's words with `<b>…</b>` (bold, in `bold` when given) and `<ar>…</ar>` (an Arabic word) in them.
pub fn marked(s: &str, size: f32, color: Color, bold: Option<Color>, ar: bool) -> T {
    let mut spans: Vec<Span> = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        let (tag, close) = if rest.starts_with("<b>") {
            ("<b>", "</b>")
        } else if rest.starts_with("<ar>") {
            ("<ar>", "</ar>")
        } else {
            let at = [rest.find("<b>"), rest.find("<ar>")].into_iter().flatten().min().unwrap_or(rest.len());
            spans.extend(faces(&rest[..at], 400, ar));
            rest = &rest[at..];
            continue;
        };
        let body = &rest[tag.len()..];
        let end = body.find(close).unwrap_or(body.len());
        let inner = &body[..end];
        if tag == "<b>" {
            spans.extend(faces(inner, 600, ar).into_iter().map(|p| {
                let f = p.font.unwrap_or(ui(ar, 600));
                let p = p.font(f);
                match bold {
                    Some(c) => p.color(c),
                    None => p,
                }
            }));
        } else {
            spans.extend(faces(inner, 400, ar));
        }
        rest = body.get(end + close.len()..).unwrap_or("");
    }
    T::rich(in_order(spans, ar), ui(ar, 400), size, 1.45, color).dir(dir_of(ar))
}

// ---- the parts the pages share ----

/// A line icon in a colour (`.wc-ic`, `.wm-ic`)
pub fn icon<'a, M: 'a>(k: &str, size: f32, color: Color, width: f32) -> Element<'a, M> {
    ico(icons::handle(k, width), size, color, None)
}

/// `.wc-tile`: the gold square with an icon (36 px; `.sm` 28 px)
pub fn tile<'a, M: 'a>(k: &str, side: f32, ic: f32) -> Element<'a, M> {
    container(icon(k, ic, GOLD, 1.8)).center(side).style(fill(GOLD_SOFT, RADIUS)).into()
}

/// A gold disc with a number: in the letters of the box it is in
fn disc<'a, M: 'a>(p: T) -> Element<'a, M> {
    container(p.shrink()).center(20).style(fill(GOLD, 10.0)).into()
}
/// `.wm-n`: the disc over a corner of what the step under the picture speaks of
pub fn badge<'a, M: 'a>(ar: bool, n: u32) -> Element<'a, M> {
    disc(tx(&digits(ar, n), 12.0, ON_GOLD, 600, ar, Dir::Auto).line_height(20.0 / 12.0))
}
/// `.wc-num`: a step's number
pub fn num<'a, M: 'a>(ar: bool, n: u32) -> Element<'a, M> {
    disc(tx(&digits(ar, n), 12.0, ON_GOLD, 600, ar, Dir::Auto).line_height(1.5))
}

/// `.wm-ring`: a gold edge and a soft gold glow around it
pub const WM_RING: [(f32, Color); 2] = [(2.0, GOLD), (6.0, GOLD_25)];
/// `.wc-ring`: (its own edge is 2 px gold) a soft glow around it
pub const WC_RING: [(f32, Color); 1] = [(4.0, GOLD_25)];
/// `:focus-visible { outline: 2px solid; outline-offset: … }` (`off` px from the box)
pub fn outline(off: f32) -> [(f32, Color); 2] {
    [(line(off), Color::TRANSPARENT), (line(off) + line(2.0), GOLD)]
}

/// A picture's part with a ring and a numbered badge over its top right corner. `edge`: it has a border of 1 px (the
/// badge's place is counted from inside it).
pub fn ringed<'a, M: 'a>(el: impl Into<Element<'a, M>>, radius: f32, edge: bool, ar: bool, n: Option<u32>) -> Element<'a, M> {
    let m = mark(el).rings(&WM_RING, radius);
    match n {
        Some(n) => m.badge(badge(ar, n), Corner::TopRight, edge),
        None => m,
    }
    .into()
}
/// A badge alone over the top right corner of a box with a border
pub fn badged<'a, M: 'a>(el: impl Into<Element<'a, M>>, ar: bool, n: u32) -> Element<'a, M> {
    mark(el).badge(badge(ar, n), Corner::TopRight, true).into()
}

/// A row read in the box's direction: right to left in Arabic (a flex row under `dir="rtl"`)
pub fn hrow<'a, M: 'a>(ar: bool, mut items: Vec<Element<'a, M>>) -> iced::widget::Row<'a, M> {
    if ar {
        items.reverse();
    }
    row(items)
}

/// A gap that takes the room left in a row (`.sp { flex: 1 }`)
pub fn sp<'a, M: 'a>() -> Element<'a, M> {
    Space::new().width(Length::Fill).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The letters in the order they are read (each line from its start: the right in Arabic), line after line, as one
    /// string without spaces (bold words are wider, so a line may end a word earlier)
    fn drawn(p: &T, rtl: bool) -> String {
        let mut out = String::new();
        for mut line in p.para().clusters(Some(640.0)) {
            if rtl {
                line.reverse();
            }
            for (t, _) in line {
                out.extend(t.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\u{200b}' | '\u{2060}' | '\u{200f}' | '\u{200e}')));
            }
        }
        out
    }

    /// Bold parts change the letters, never the order: each Arabic line with markup is drawn in the order the same line
    /// is drawn without it.
    #[test]
    fn bold_keeps_the_order_of_the_words() {
        aca_ui::fonts::load().expect("fonts");
        let ar = crate::text::of(aca_ui::i18n::Lang::Ar);
        let mut lines: Vec<&str> = vec![ar.nano_have, ar.soniox];
        lines.extend(ar.search_steps);
        lines.extend(ar.images_steps);
        for s in lines {
            let plain = s.replace("<b>", "").replace("</b>", "");
            let with = marked(s, 13.0, TEXT, Some(GOLD), true);
            let without = words(&plain, 13.0, TEXT, 400, true);
            assert_eq!(drawn(&with, true), drawn(&without, true), "{plain}");
        }
        // and the English, with an Arabic word in it
        let en = crate::text::of(aca_ui::i18n::Lang::En);
        let s = en.items[1].text;
        let plain = s.replace("<ar>", "").replace("</ar>", "");
        assert_eq!(drawn(&marked(s, 15.0, TEXT, None, false), false), drawn(&words(&plain, 15.0, TEXT, 400, false), false));
    }
}

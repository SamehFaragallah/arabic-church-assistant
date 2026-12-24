//! Drawn as the browser drew the page (22 Dec 2026, the user: "some things look different like button outlines").
//! - The browser rounds a border down to whole points of the screen: at 150 % `border: 1px` is one point, sharp. iced
//!   drew it a point and a half wide, so every outline was heavier and soft. `line(1.0)` is that border's width.
//! - The browser keeps parts of a px while it lays the page out, and puts each box and each line of letters on whole
//!   points when it draws them. `snap` does that to a whole screen: its boxes keep sharp edges, also when the
//!   processor draws them, and its letters stand on whole points.
//! - `T`: a paragraph as tall as its lines (`Para` rounds its height up), cut with "…" where the page cut it, a link in
//!   it underlined.
//! - `flow`: the page's flex rows that wrap: a control goes under its words when it has no room beside them. `grid`: its
//!   cards side by side, all of a line as tall as its tallest.
//!
//! (crates/welcome draws with this same file: `#[path]` in its lib.rs.)
#![allow(dead_code)]
use aca_ui::{Align, Dir, Para, Span, para};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Layout, Shell, layout, overlay, renderer, svg};
use iced::{Alignment, Color, Element, Event, Font, Length, Point, Rectangle, Size, Vector, mouse, window};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

// ------------------------------------------------------------------------------------- the points of the screen

static SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// The scale of the screen the window is on (1.5 at 150 %).
pub fn scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}
/// Says whether it is another one than before.
pub fn set_scale(s: f32) -> bool {
    s.is_finite() && s > 0.1 && SCALE.swap(s.to_bits(), Ordering::Relaxed) != s.to_bits()
}
/// How wide a border of `px` comes out: whole points of the screen, rounded down, at least one.
pub fn line(px: f32) -> f32 {
    let s = scale();
    (px * s + 0.001).floor().max(1.0) / s
}

/// What a screen learns from its window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seen {
    /// the window's first event: its scale can be asked for now
    First,
    /// the scale of the screen it is on: at the start, and when it comes onto another screen or that is changed
    Scale(f32),
    /// how large it is inside, in px: at the start and when that changes
    Size(Size),
}

/// A whole screen with every box on whole points.
pub struct Snap<'a, M> {
    inner: Element<'a, M>,
    on: fn(Seen) -> M,
    scale: Option<f32>,
}
/// `scale`: its own window's, once it is known. (22 Dec 2026: two windows can be up at once on two screens, and the lines and
/// boxes of each go by its own scale: whatever asks for `scale()` while one of them is laid out or drawn gets that one's.)
pub fn snap<'a, M: 'a>(inner: impl Into<Element<'a, M>>, on: fn(Seen) -> M, scale: Option<f32>) -> Snap<'a, M> {
    Snap { inner: inner.into(), on, scale }
}
impl<M> Snap<'_, M> {
    fn here(&self) {
        if let Some(s) = self.scale {
            set_scale(s);
        }
    }
}
/// What `Snap` keeps: whether its first event came, and the size it last told.
#[derive(Default)]
struct Told {
    first: bool,
    size: Size,
}

/// `at`: where the box round it is before, `to`: after.
fn on_points(n: &layout::Node, at: Point, to: Point, s: f32) -> layout::Node {
    let b = n.bounds();
    let round = |v: f32| (v * s + 0.001).round() / s;
    let a = Point::new(at.x + b.x, at.y + b.y);
    let p = Point::new(round(a.x), round(a.y));
    let size = Size::new(round(a.x + b.width) - p.x, round(a.y + b.height) - p.y);
    let kids = n.children().iter().map(|c| on_points(c, a, p, s)).collect();
    layout::Node::with_children(size, kids).move_to(Point::new(p.x - to.x, p.y - to.y))
}

type R = iced::Renderer;
type Th = iced::Theme;

impl<M> Widget<M, Th, R> for Snap<'_, M> {
    fn size(&self) -> Size<Length> {
        self.inner.as_widget().size()
    }
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Told>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Told::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner)]
    }
    fn diff(&self, t: &mut Tree) {
        t.diff_children(std::slice::from_ref(&self.inner));
    }
    fn layout(&mut self, t: &mut Tree, r: &R, l: &layout::Limits) -> layout::Node {
        self.here();
        let n = self.inner.as_widget_mut().layout(&mut t.children[0], r, l);
        layout::Node::with_children(n.size(), vec![on_points(&n, Point::ORIGIN, Point::ORIGIN, scale())])
    }
    fn operate(&mut self, t: &mut Tree, l: Layout<'_>, r: &R, o: &mut dyn Operation) {
        self.here();
        self.inner.as_widget_mut().operate(&mut t.children[0], l.child(0), r, o);
    }
    fn update(&mut self, t: &mut Tree, e: &Event, l: Layout<'_>, c: mouse::Cursor, r: &R, cb: &mut dyn Clipboard, sh: &mut Shell<'_, M>, v: &Rectangle) {
        self.here();
        if let Event::Window(window::Event::Rescaled(s)) = e {
            sh.publish((self.on)(Seen::Scale(*s)));
        }
        let told = t.state.downcast_mut::<Told>();
        if !told.first {
            told.first = true;
            sh.publish((self.on)(Seen::First));
        }
        let size = l.bounds().size();
        if told.size != size {
            told.size = size;
            sh.publish((self.on)(Seen::Size(size)));
        }
        self.inner.as_widget_mut().update(&mut t.children[0], e, l.child(0), c, r, cb, sh, v);
    }
    fn mouse_interaction(&self, t: &Tree, l: Layout<'_>, c: mouse::Cursor, v: &Rectangle, r: &R) -> mouse::Interaction {
        self.inner.as_widget().mouse_interaction(&t.children[0], l.child(0), c, v, r)
    }
    fn draw(&self, t: &Tree, r: &mut R, th: &Th, st: &renderer::Style, l: Layout<'_>, c: mouse::Cursor, v: &Rectangle) {
        self.here();
        self.inner.as_widget().draw(&t.children[0], r, th, st, l.child(0), c, v);
    }
    fn overlay<'b>(&'b mut self, t: &'b mut Tree, l: Layout<'b>, r: &R, v: &Rectangle, tr: Vector) -> Option<overlay::Element<'b, M, Th, R>> {
        self.here();
        self.inner.as_widget_mut().overlay(&mut t.children[0], l.child(0), r, v, tr)
    }
}
impl<'a, M: 'a> From<Snap<'a, M>> for Element<'a, M> {
    fn from(s: Snap<'a, M>) -> Self {
        Element::new(s)
    }
}

// --------------------------------------------------------------------------------------------------- letters

/// A paragraph as the page had it (see the top of the file).
#[derive(Debug, Clone)]
pub struct T {
    spans: Vec<Span>,
    font: Font,
    size: f32,
    lh: f32,
    color: Color,
    width: Length,
    align: Align,
    dir: Dir,
    wrap: bool,
    cut: bool,
    link: Option<usize>,
    /// how far under its letters the link's line is, in px (none: right under them)
    under: Option<f32>,
    hover: Option<Color>,
}
impl T {
    pub fn new(s: impl Into<String>, font: Font, size: f32, lh: f32, color: Color) -> T {
        T::rich(vec![Span::new(s)], font, size, lh, color)
    }
    pub fn rich(spans: Vec<Span>, font: Font, size: f32, lh: f32, color: Color) -> T {
        T { spans, font, size, lh, color, width: Length::Fill, align: Align::Natural, dir: Dir::Auto, wrap: true, cut: false, link: None, under: None, hover: None }
    }
    pub fn width(mut self, w: impl Into<Length>) -> T {
        self.width = w.into();
        self
    }
    /// As wide as its words (a flex item of the page).
    pub fn shrink(self) -> T {
        self.width(Length::Shrink)
    }
    pub fn line_height(mut self, l: f32) -> T {
        self.lh = l;
        self
    }
    pub fn color(mut self, c: Color) -> T {
        self.color = c;
        self
    }
    pub fn font(mut self, f: Font) -> T {
        self.font = f;
        self
    }
    pub fn align(mut self, a: Align) -> T {
        self.align = a;
        self
    }
    pub fn dir(mut self, d: Dir) -> T {
        self.dir = d;
        self
    }
    pub fn no_wrap(mut self) -> T {
        self.wrap = false;
        self
    }
    /// One line, cut with "…" when it is too long (`text-overflow: ellipsis`).
    pub fn cut(mut self) -> T {
        self.wrap = false;
        self.cut = true;
        self
    }
    /// The part of it that says `words` is a link: underlined, as the page's links were.
    pub fn link(mut self, words: &str) -> T {
        self.link = self.spans.iter().position(|s| s.text.trim_start_matches(UNSEEN) == words);
        self
    }
    /// …with its line `px` under the letters (`text-underline-offset`).
    pub fn under(mut self, px: f32) -> T {
        self.under = Some(px);
        self
    }
    /// Its colour (its link's, when it has one) while the button it is on says so: a `button::Style` whose text colour is
    /// this one.
    pub fn hover(mut self, c: Color) -> T {
        self.hover = Some(c);
        self
    }
    /// Its letters' space, in em.
    pub fn spaced(mut self, em: f32) -> T {
        self.spans = self.spans.into_iter().map(|s| s.letter_spacing(em)).collect();
        self
    }
    /// The paragraph it is.
    pub fn para(&self) -> Para {
        let p = Para::rich(self.spans.clone()).font(self.font).size(self.size).line_height(self.lh).color(self.color).width(self.width).align(self.align).dir(self.dir);
        if self.wrap { p } else { p.no_wrap() }
    }
    /// The same in its `hover` colour.
    fn lit(&self) -> Option<Para> {
        let c = self.hover?;
        let mut t = self.clone();
        match self.link {
            Some(i) => {
                if let Some(s) = t.spans.get_mut(i) {
                    s.color = Some(c);
                }
            }
            None => {
                t.color = c;
                t.spans.iter_mut().for_each(|s| s.color = None);
            }
        }
        Some(t.para())
    }
    fn key(&self, w: f32) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for s in &self.spans {
            (&s.text, s.font, s.letter_spacing.to_bits()).hash(&mut h);
        }
        (self.font, self.size.to_bits(), self.align, self.dir, self.wrap, self.cut, self.link, w.to_bits()).hash(&mut h);
        h.finish()
    }
    /// Its first line runs from the right.
    fn runs_left(&self) -> bool {
        match self.dir {
            Dir::Rtl => true,
            Dir::Ltr => false,
            Dir::Auto => self.spans.iter().find(|s| s.text.chars().any(char::is_alphabetic)).is_some_and(|s| rtl_line(&s.text)),
        }
    }
    /// How wide it is on one line.
    pub fn natural(&self) -> f32 {
        static KEPT: OnceLock<Mutex<HashMap<u64, f32>>> = OnceLock::new();
        let kept = KEPT.get_or_init(Default::default);
        let k = self.key(-1.0);
        if let Some(w) = kept.lock().ok().and_then(|m| m.get(&k).copied()) {
            return w;
        }
        let w = self.para().no_wrap().measure(None).ink_w;
        if let Ok(mut m) = kept.lock() {
            if m.len() > 4000 {
                m.clear();
            }
            m.insert(k, w);
        }
        w
    }
}

/// The first letter that has a direction runs to the left (`dir="auto"`).
pub fn rtl_line(s: &str) -> bool {
    s.chars().find(|c| c.is_alphabetic()).is_some_and(|c| matches!(c as u32, 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff))
}

/// The first of these fonts of the system that this computer has.
fn system(names: &[&'static str]) -> Option<&'static str> {
    static HAVE: OnceLock<Mutex<HashMap<&'static str, bool>>> = OnceLock::new();
    let mut have = HAVE.get_or_init(Default::default).lock().ok()?;
    names.iter().copied().find(|n| *have.entry(*n).or_insert_with(|| !aca_ui::fonts::weights_of(n).is_empty()))
}
/// The words in the fonts the browser took for them (`--ui: "IBM Plex Sans", "IBM Plex Sans Arabic", "Segoe UI"`): in an
/// English box, Arabic in Plex Sans Arabic (left to itself the library took another one), arrows and signs in Segoe's, a
/// language's own name in the system's letters for it.
/// In an Arabic box (`ar`: `--uiar`) all of it but those signs is in Plex Sans Arabic, which has the Latin letters too.
pub fn faces(s: &str, weight: u16, ar: bool) -> Vec<Span> {
    faces_then(s, weight, ar, aca_ui::fonts::PLEX)
}
/// …in a box whose Arabic letters have another font than Plex Sans after them (`next`).
pub fn faces_then(s: &str, weight: u16, ar: bool, next: &'static str) -> Vec<Span> {
    use aca_ui::fonts::{PLEX_ARABIC, font};
    if s.is_ascii() {
        return vec![Span::new(s)];
    }
    #[derive(PartialEq, Clone, Copy)]
    enum F {
        Plex,
        Arabic,
        /// letters Plex Sans Arabic does not have (Русский in an Arabic box): the next font of the box
        Next,
        Arrow,
        Sign,
        Korean,
        Chinese,
        /// goes with what is before it
        Any,
    }
    let of = |c: char| match c as u32 {
        0x20 => F::Any,
        0x590..=0x8ff | 0xfb50..=0xfeff if ar => F::Plex,
        0x600..=0x6ff | 0x750..=0x77f | 0x8a0..=0x8ff | 0xfb50..=0xfdff | 0xfe70..=0xfeff => F::Arabic,
        // (in a line of Arabic an arrow is left to the library: beside a space it came out on its other side)
        0x2190 | 0x2192 if !ar => F::Arrow,
        0x2197 | 0x21bb | 0x25b6 | 0x26a0 | 0x2713 | 0x2715 => F::Sign,
        0x370..=0x52f if ar => F::Next,
        0xac00..=0xd7a3 => F::Korean,
        0x4e00..=0x9fff => F::Chinese,
        _ => F::Plex,
    };
    let mut out: Vec<(F, String)> = Vec::new();
    for (i, c) in s.char_indices() {
        let mut f = of(c);
        if f == F::Any {
            // (a space between two Arabic words is Arabic, any other is not)
            let next = s[i..].chars().find(|c| *c != ' ').map_or(F::Plex, of);
            let last = out.last().map_or(F::Plex, |l| l.0);
            f = if last == F::Arabic && next == F::Arabic { F::Arabic } else { F::Plex };
        }
        match out.last_mut() {
            Some(l) if l.0 == f => l.1.push(c),
            _ => out.push((f, c.to_string())),
        }
    }
    let spans = out
        .into_iter()
        .map(|(f, t)| {
            let face = match f {
                F::Arabic => Some(font(PLEX_ARABIC, weight)),
                F::Next => Some(font(next, weight)),
                F::Arrow => system(&["Segoe UI"]).map(|n| font(n, weight)),
                F::Sign => system(&["Segoe UI Symbol"]).map(|n| font(n, 400)),
                F::Korean => system(&["Noto Sans KR", "Malgun Gothic", "Apple SD Gothic Neo"]).map(|n| font(n, 400)),
                F::Chinese => system(&["Noto Sans SC", "Microsoft YaHei", "PingFang SC"]).map(|n| font(n, 400)),
                _ => None,
            };
            let sp = Span::new(t);
            match face {
                Some(f) => sp.font(f),
                None => sp,
            }
        })
        .collect();
    in_order(spans, ar)
}
/// (21 Dec 2026, from crates/welcome: cosmic-text 0.15 lays the parts of one word that are in different letters out left to
/// right even in a right-to-left line, and can put the word elsewhere in the line: «بنفسه» bold then «،» came out «،بنفسه»,
/// «و» then a bold «قص» came out «قصو», «اضغط » then a bold «/» then «.» came out «/اضغط .». A zero-width space where the
/// letters change makes words it orders right; in a left-to-right line it changes nothing.
/// 22 Dec 2026: and it gives a word of plain English letters the font of its first letter to its end: the comma after bold
/// words came out bold. A word joiner there, which has no width either and lets no line break, makes it look at each.)
pub fn in_order(mut spans: Vec<Span>, ar: bool) -> Vec<Span> {
    let arabic = |s: &str| s.chars().any(|c| matches!(c as u32, 0x590..=0x8ff | 0xfb50..=0xfeff));
    for i in 1..spans.len() {
        let (a, b) = (&spans[i - 1], &spans[i]);
        if a.font == b.font || b.text.starts_with(UNSEEN) {
            continue;
        }
        if ar || arabic(&a.text) || arabic(&b.text) {
            spans[i].text.insert(0, UNSEEN[0]);
        } else if !a.text.ends_with(' ') && !b.text.starts_with(' ') {
            spans[i].text.insert(0, UNSEEN[1]);
        }
    }
    spans
}
/// What is put between two fonts: a zero-width space, a word joiner.
const UNSEEN: [char; 2] = ['\u{200b}', '\u{2060}'];

/// How far above and below their line a font's letters reach, as shares of its size (the font files' own numbers).
fn reach(f: Font) -> Option<(f32, f32)> {
    let iced::font::Family::Name(name) = f.family else { return None };
    match name {
        aca_ui::fonts::PLEX => Some((1.025, 0.275)),
        aca_ui::fonts::PLEX_ARABIC => Some((1.085, 0.415)),
        aca_ui::fonts::NASKH => Some((1.069, 0.634)),
        "Segoe UI" | "Segoe UI Symbol" => Some((1.0791, 0.251)),
        "Noto Sans KR" | "Noto Sans SC" => Some((1.16, 0.288)),
        "Malgun Gothic" => Some((1.0884, 0.2417)),
        "Microsoft YaHei" => Some((1.0581, 0.2617)),
        _ => None,
    }
}
/// `line-height: normal`, as a share of the size: the font's own reach above and below, each in whole points as the browser had
/// them.
pub fn normal_line(f: Font, size: f32) -> f32 {
    let (up, down) = reach(f).unwrap_or((1.0, 0.3));
    let s = size * scale();
    ((up * s).round() + (down * s).round()) / s
}
/// How much lower the browser put the letters of a line than the library does (less than 0: higher), in points of the
/// screen: the browser rounds how far a font reaches and the room above it down to whole points, and the line's place with
/// them; the library rounds the line on its own. `size` and `line` in points, `own` the line's main font, `all` with the
/// others in it.
pub fn line_shift(size: f32, line: f32, own: (f32, f32), all: (f32, f32)) -> f32 {
    let (up, down) = ((own.0 * size).round(), (own.1 * size).round());
    let browser = ((line - up - down) / 2.0).floor() + up;
    let library = ((line - (all.0 + all.1) * size) / 2.0 + all.0 * size).round();
    browser - library
}

/// A line that is cut: what is seen of it across, and where its "…" stands (from the box's left).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cut {
    pub from: f32,
    pub to: f32,
    pub dots: f32,
}
/// Where a line laid out in `w` is cut. `marks`: the left edges of its letters; `ends`: where it starts and ends.
pub fn cut_at(marks: &[f32], ends: (f32, f32), w: f32, dots: f32) -> Option<Cut> {
    if ends.1 > w + 0.5 {
        let x = marks.iter().copied().filter(|x| *x <= w - dots).fold(ends.0.max(0.0), f32::max);
        Some(Cut { from: ends.0.min(0.0), to: x, dots: x })
    } else if ends.0 < -0.5 {
        let x = marks.iter().copied().filter(|x| *x >= dots).fold(f32::MAX, f32::min).min(w);
        Some(Cut { from: x, to: w.max(ends.1), dots: x - dots })
    } else {
        None
    }
}

/// Where a word stands in a line: `line` has its letters from left to right with their left edges, `end` is its right end.
fn word_at(line: &[(String, f32)], end: f32, word: &str) -> Option<(f32, f32)> {
    let edge = |i: usize| line.get(i).map_or(end, |c| c.1);
    let find = |back: bool| -> Option<(usize, usize)> {
        let at = |i: usize| if back { line.len() - 1 - i } else { i };
        let text: String = (0..line.len()).map(|i| line[at(i)].0.as_str()).collect();
        let from = text.find(word)?;
        let (mut pos, mut first, mut last) = (0, None, 0);
        for i in 0..line.len() {
            let len = line[at(i)].0.len();
            if pos + len > from && pos < from + word.len() {
                first = first.or(Some(i));
                last = i;
            }
            pos += len;
        }
        let (a, b) = (at(first?), at(last));
        Some((a.min(b), a.max(b)))
    };
    // (a word of Arabic: its letters from the right)
    let (a, b) = find(false).or_else(|| find(true))?;
    Some((edge(a), edge(b + 1)))
}

struct Letters {
    t: T,
    p: Para,
    /// the same under the pointer (or the same words again when there is no such look)
    lit: Option<Para>,
    dots: Para,
}
#[derive(Default)]
struct Kept {
    key: u64,
    cut: Option<Cut>,
    /// the link's lines: (across, down, how long)
    under: Vec<(f32, f32, f32)>,
}

impl Letters {
    /// `line_shift` for this paragraph now, in px.
    fn shift(&self, one_line: bool) -> f32 {
        let Some(own) = reach(self.t.font) else { return 0.0 };
        let mut all = own;
        if one_line {
            // (the library: as far as the letters that are in the line reach)
            let of = |s: &Span| s.font.map_or(own, |f| reach(f).unwrap_or(own));
            all = self.t.spans.iter().map(of).fold((0.0, 0.0), |a: (f32, f32), f| (a.0.max(f.0), a.1.max(f.1)));
        }
        let s = scale();
        line_shift(self.t.size * s, self.t.size * self.t.lh * s, own, all) / s
    }
    fn find(&self, w: f32, lh: f32) -> Kept {
        let mut k = Kept::default();
        let lines = self.p.clusters(Some(w));
        let ends = self.p.lines(Some(w));
        if self.t.cut
            && let (Some(l), Some(e)) = (lines.first(), ends.first())
        {
            let marks: Vec<f32> = l.iter().map(|c| c.1).collect();
            k.cut = cut_at(&marks, (e.1, e.2), w, self.dots.measure(None).ink_w);
        }
        if let Some(s) = self.t.link.and_then(|i| self.t.spans.get(i)) {
            // (where the library puts each line's letters: `line_shift` has already moved them)
            let own = reach(self.t.font).unwrap_or((1.025, 0.275));
            let base = lh / 2.0 + self.t.size * (own.0 - own.1) / 2.0;
            if self.t.spans.len() == 1 {
                // (the whole of it is the link)
                k.under = ends.iter().enumerate().map(|(n, e)| (e.1, n as f32 * lh + base, e.2 - e.1)).collect();
                return k;
            }
            // (its words, one after the other, where they are first)
            let mut words = s.text.split_whitespace().map(|w| w.trim_start_matches(UNSEEN)).peekable();
            for (n, l) in lines.iter().enumerate() {
                let end = ends.get(n).map_or(0.0, |e| e.2);
                let mut part: Option<(f32, f32)> = None;
                while let Some((x0, x1)) = words.peek().and_then(|w| word_at(l, end, w)) {
                    part = Some(part.map_or((x0, x1), |p| (p.0.min(x0), p.1.max(x1))));
                    words.next();
                }
                if let Some((a, b)) = part {
                    k.under.push((a, n as f32 * lh + base, b - a));
                }
            }
        }
        k
    }
}

type P = dyn Widget<(), Th, R>;
fn as_w<M>(p: &Para) -> &dyn Widget<M, Th, R> {
    p
}

impl<M> Widget<M, Th, R> for Letters {
    fn size(&self) -> Size<Length> {
        Size::new(self.t.width, Length::Shrink)
    }
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Kept>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Kept::default())
    }
    fn children(&self) -> Vec<Tree> {
        let mut v = vec![Tree::new(&self.p as &P), Tree::new(&self.dots as &P)];
        v.extend(self.lit.as_ref().map(|p| Tree::new(p as &P)));
        v
    }
    fn diff(&self, t: &mut Tree) {
        let mut v = vec![&self.p as &P, &self.dots as &P];
        v.extend(self.lit.as_ref().map(|p| p as &P));
        t.diff_children(&v);
    }
    fn layout(&mut self, t: &mut Tree, r: &R, l: &layout::Limits) -> layout::Node {
        let n = Widget::<M, Th, R>::layout(&mut self.p, &mut t.children[0], r, l);
        let lh = self.t.size * self.t.lh;
        let lines = ((n.size().height + 0.02) / lh).floor().max(1.0);
        // (as wide as its letters, to the part of a px; and all of the room it had when they take more than one line, a line
        // of Arabic from its right: `width: fit-content`, as the browser had it)
        let (mut w, mut n) = (n.size().width, n);
        if self.t.width == Length::Shrink {
            if lines == 1.0 {
                w = self.t.natural().min(w);
            } else if l.max().width.is_finite() {
                let room = l.max().width;
                if self.t.runs_left() {
                    n = n.move_to(Point::new(room - w, 0.0));
                }
                w = room;
            }
        }
        let h = lines * lh;
        // (where the browser had the letters in their line)
        n = n.translate(Vector::new(0.0, self.shift(lines == 1.0)));
        let kept = t.state.downcast_mut::<Kept>();
        if self.t.cut || self.t.link.is_some() {
            let key = self.t.key(w).max(1);
            if kept.key != key {
                *kept = self.find(w, lh);
                kept.key = key;
            }
        } else if kept.key != 0 {
            *kept = Kept::default();
        }
        if let Some(lit) = &mut self.lit {
            let _ = Widget::<M, Th, R>::layout(lit, &mut t.children[2], r, l);
        }
        let mut kids = vec![n];
        if let Some(c) = kept.cut {
            let d = Widget::<M, Th, R>::layout(&mut self.dots, &mut t.children[1], r, &layout::Limits::new(Size::ZERO, Size::new(f32::INFINITY, f32::INFINITY)));
            let y = kids[0].bounds().y;
            kids.push(d.move_to(Point::new(c.dots, y)));
        }
        layout::Node::with_children(Size::new(w, h), kids)
    }
    fn draw(&self, t: &Tree, r: &mut R, th: &Th, s: &renderer::Style, l: Layout<'_>, c: mouse::Cursor, v: &Rectangle) {
        let kept = t.state.downcast_ref::<Kept>();
        let b = l.bounds();
        let mut kids = l.children();
        let Some(words) = kids.next() else { return };
        let lit = self.lit.as_ref().filter(|_| self.t.hover == Some(s.text_color));
        let (p, i) = lit.map_or((as_w::<M>(&self.p), 0), |p| (as_w::<M>(p), 2));
        match kept.cut {
            None => p.draw(&t.children[i], r, th, s, words, c, v),
            Some(k) => {
                let room = Rectangle { x: b.x + k.from, y: b.y - b.height, width: k.to - k.from, height: b.height * 3.0 };
                if let Some(v) = v.intersection(&room) {
                    p.draw(&t.children[i], r, th, s, words, c, &v);
                }
                if let Some(d) = kids.next() {
                    as_w::<M>(&self.dots).draw(&t.children[1], r, th, s, d, c, v);
                }
            }
        }
        if let Some(sp) = self.t.link.and_then(|i| self.t.spans.get(i)) {
            use iced::advanced::Renderer as _;
            let sc = scale();
            let one = |v: f32| (v * sc).round() / sc;
            // (one point under the letters or as far as it was told, a tenth of their size thick, in whole points)
            let thick = (self.t.size * sc / 10.0).floor().max(1.0) / sc;
            let down = self.t.under.map_or(1.0, |px| (px * sc).round()) / sc;
            for (x, y, w) in &kept.under {
                let bounds = Rectangle { x: one(b.x + x), y: words.bounds().y + one(*y) + down, width: one(*w), height: thick };
                if bounds.intersects(v) {
                    let c = lit.and(self.t.hover).or(sp.color).unwrap_or(self.t.color);
                    r.fill_quad(renderer::Quad { bounds, ..Default::default() }, c);
                }
            }
        }
    }
}
impl<'a, M: 'a> From<T> for Element<'a, M> {
    fn from(t: T) -> Self {
        let (p, lit) = (t.para(), t.lit());
        // (the letters of the words it ends; the page's "…" is in the line's own colour)
        let c = if t.spans.len() == 1 { t.spans[0].color.unwrap_or(t.color) } else { t.color };
        let f = if t.spans.len() == 1 { t.spans[0].font.unwrap_or(t.font) } else { t.font };
        let dots = para("…").font(f).size(t.size).line_height(t.lh).color(c).width(Length::Shrink).dir(Dir::Ltr);
        Element::new(Letters { t, p, lit, dots })
    }
}

/// A line icon in one colour, and in another while the button it is on is pointed at.
pub struct Ico {
    h: svg::Handle,
    size: f32,
    color: Color,
    hover: Option<Color>,
}
/// `hover`: its colour while its button's words are in that colour.
pub fn ico<'a, M: 'a>(h: svg::Handle, size: f32, color: Color, hover: Option<Color>) -> Element<'a, M> {
    Element::new(Ico { h, size, color, hover })
}
impl<M> Widget<M, Th, R> for Ico {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.size), Length::Fixed(self.size))
    }
    fn layout(&mut self, _: &mut Tree, _: &R, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(self.size, self.size))
    }
    fn draw(&self, _: &Tree, r: &mut R, _: &Th, s: &renderer::Style, l: Layout<'_>, _: mouse::Cursor, v: &Rectangle) {
        use iced::advanced::svg::Renderer as _;
        let c = self.hover.filter(|h| *h == s.text_color).unwrap_or(self.color);
        // (its own size: the box round it may have been put on whole points a little larger or smaller)
        let b = Rectangle { width: self.size, height: self.size, ..l.bounds() };
        if b.intersects(v) {
            r.draw_svg(svg::Svg::new(self.h.clone()).color(c), b, *v);
        }
    }
}

// ------------------------------------------------------------------------------- the page's flex rows

/// How an item of a row takes its room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Flex {
    /// `flex: none`: as wide as it is
    Own,
    /// `flex: <share> 1 <basis>px`: at least that wide, and its share of what is left
    Grow(f32, f32),
}
/// `display: flex; flex-wrap: wrap`: side by side, and what has no room goes on the next line (`.row.wrap`: a control
/// under its words).
pub struct Flow<'a, M> {
    kids: Vec<Element<'a, M>>,
    flex: Vec<Flex>,
    gap: f32,
    down: f32,
    align: Alignment,
    /// it starts at the right (a row of an Arabic box)
    right: bool,
}
pub fn flow<'a, M: 'a>(kids: Vec<(Flex, Element<'a, M>)>, gap: f32, down: f32) -> Flow<'a, M> {
    let (flex, kids) = kids.into_iter().unzip();
    Flow { kids, flex, gap, down, align: MID, right: false }
}
impl<M> Flow<'_, M> {
    pub fn align(mut self, a: Alignment) -> Self {
        self.align = a;
        self
    }
    pub fn from_right(mut self, on: bool) -> Self {
        self.right = on;
        self
    }
    fn fills(&self) -> bool {
        self.right || self.flex.iter().any(|f| matches!(f, Flex::Grow(..)))
    }
}
/// The lines of a row `w` wide: (first item, one past the last, what is left of the line).
fn lines_of(sizes: &[f32], w: f32, gap: f32) -> Vec<(usize, usize, f32)> {
    let (mut out, mut from, mut used) = (Vec::new(), 0, 0.0f32);
    for (i, s) in sizes.iter().enumerate() {
        let next = if i == from { *s } else { used + gap + s };
        if i > from && next > w + 0.01 {
            out.push((from, i, w - used));
            (from, used) = (i, *s);
        } else {
            used = next;
        }
    }
    if from < sizes.len() {
        out.push((from, sizes.len(), w - used));
    }
    out
}
impl<M> Widget<M, Th, R> for Flow<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(if self.fills() { Length::Fill } else { Length::Shrink }, Length::Shrink)
    }
    fn children(&self) -> Vec<Tree> {
        self.kids.iter().map(Tree::new).collect()
    }
    fn diff(&self, t: &mut Tree) {
        t.diff_children(&self.kids);
    }
    fn layout(&mut self, t: &mut Tree, r: &R, l: &layout::Limits) -> layout::Node {
        let w = l.max().width;
        let mut nodes: Vec<Option<layout::Node>> = Vec::with_capacity(self.kids.len());
        let mut sizes = Vec::with_capacity(self.kids.len());
        for ((k, t), f) in self.kids.iter_mut().zip(&mut t.children).zip(&self.flex) {
            match f {
                Flex::Own => {
                    let n = k.as_widget_mut().layout(t, r, &layout::Limits::with_compression(Size::ZERO, Size::new(w, f32::INFINITY), Size::new(true, true)));
                    sizes.push(n.size().width);
                    nodes.push(Some(n));
                }
                Flex::Grow(_, basis) => {
                    sizes.push(basis.min(w));
                    nodes.push(None);
                }
            }
        }
        let (mut out, mut y, mut wide) = (Vec::with_capacity(nodes.len()), 0.0f32, 0.0f32);
        for (n, (from, to, left)) in lines_of(&sizes, w, self.gap).into_iter().enumerate() {
            let shares: f32 = self.flex[from..to].iter().map(|f| if let Flex::Grow(s, _) = f { *s } else { 0.0 }).sum();
            let mut line: Vec<layout::Node> = Vec::with_capacity(to - from);
            for i in from..to {
                line.push(match (nodes[i].take(), self.flex[i]) {
                    (Some(n), _) => n,
                    (None, f) => {
                        let share = if let Flex::Grow(s, _) = f { s } else { 0.0 };
                        let kw = sizes[i] + if shares > 0.0 { left.max(0.0) * share / shares } else { 0.0 };
                        self.kids[i].as_widget_mut().layout(&mut t.children[i], r, &layout::Limits::with_compression(Size::new(kw, 0.0), Size::new(kw, f32::INFINITY), Size::new(false, true)))
                    }
                });
            }
            if n > 0 {
                y += self.down;
            }
            let h = line.iter().map(|n| n.size().height).fold(0.0, f32::max);
            let mut x = 0.0;
            for (i, n) in line.into_iter().enumerate() {
                if i > 0 {
                    x += self.gap;
                }
                let s = n.size();
                let dy = match self.align {
                    Alignment::Start => 0.0,
                    Alignment::Center => (h - s.height) / 2.0,
                    Alignment::End => h - s.height,
                };
                out.push(n.move_to(Point::new(if self.right { w - x - s.width } else { x }, y + dy)));
                x += s.width;
            }
            y += h;
            wide = wide.max(x);
        }
        layout::Node::with_children(Size::new(if self.fills() { w } else { wide }, y), out)
    }
    fn operate(&mut self, t: &mut Tree, l: Layout<'_>, r: &R, o: &mut dyn Operation) {
        for ((k, t), l) in self.kids.iter_mut().zip(&mut t.children).zip(l.children()) {
            k.as_widget_mut().operate(t, l, r, o);
        }
    }
    fn update(&mut self, t: &mut Tree, e: &Event, l: Layout<'_>, c: mouse::Cursor, r: &R, cb: &mut dyn Clipboard, sh: &mut Shell<'_, M>, v: &Rectangle) {
        for ((k, t), l) in self.kids.iter_mut().zip(&mut t.children).zip(l.children()) {
            k.as_widget_mut().update(t, e, l, c, r, cb, sh, v);
        }
    }
    fn mouse_interaction(&self, t: &Tree, l: Layout<'_>, c: mouse::Cursor, v: &Rectangle, r: &R) -> mouse::Interaction {
        self.kids.iter().zip(&t.children).zip(l.children()).map(|((k, t), l)| k.as_widget().mouse_interaction(t, l, c, v, r)).max().unwrap_or_default()
    }
    fn draw(&self, t: &Tree, r: &mut R, th: &Th, st: &renderer::Style, l: Layout<'_>, c: mouse::Cursor, v: &Rectangle) {
        for ((k, t), l) in self.kids.iter().zip(&t.children).zip(l.children()) {
            k.as_widget().draw(t, r, th, st, l, c, v);
        }
    }
    fn overlay<'b>(&'b mut self, t: &'b mut Tree, l: Layout<'b>, r: &R, v: &Rectangle, tr: Vector) -> Option<overlay::Element<'b, M, Th, R>> {
        overlay::from_children(&mut self.kids, t, l, r, v, tr)
    }
}
impl<'a, M: 'a> From<Flow<'a, M>> for Element<'a, M> {
    fn from(w: Flow<'a, M>) -> Self {
        Element::new(w)
    }
}

/// Cards side by side, as many as fit at `least` px each, all of a line as tall as its tallest (`grid-template-columns:
/// repeat(auto-fill, minmax(<least>, 1fr))`). `last_wide`: a card alone on the last line takes the whole line.
pub struct Grid<'a, M> {
    kids: Vec<Element<'a, M>>,
    least: f32,
    gap: f32,
    last_wide: bool,
    /// a card's words stand in its middle when it is taller than they need (`button` of a grid: `.choice`)
    middle: bool,
    /// what fills a card's height is laid out again at the line's height (`flex: 1 0 auto` in it)
    tall: bool,
}
pub fn grid<'a, M: 'a>(kids: Vec<Element<'a, M>>, least: f32, gap: f32) -> Grid<'a, M> {
    Grid { kids, least, gap, last_wide: false, middle: false, tall: false }
}
impl<M> Grid<'_, M> {
    pub fn last_wide(mut self) -> Self {
        self.last_wide = true;
        self
    }
    pub fn middle(mut self) -> Self {
        self.middle = true;
        self
    }
    pub fn tall(mut self) -> Self {
        self.tall = true;
        self
    }
}
impl<M> Widget<M, Th, R> for Grid<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }
    fn children(&self) -> Vec<Tree> {
        self.kids.iter().map(Tree::new).collect()
    }
    fn diff(&self, t: &mut Tree) {
        t.diff_children(&self.kids);
    }
    fn layout(&mut self, t: &mut Tree, r: &R, l: &layout::Limits) -> layout::Node {
        let w = l.max().width;
        let across = (((w + self.gap) / (self.least + self.gap)).floor() as usize).max(1);
        let cw = (w - self.gap * (across - 1) as f32) / across as f32;
        let n = self.kids.len();
        let (mut nodes, mut y, mut i) = (Vec::with_capacity(n), 0.0f32, 0);
        while i < n {
            let end = (i + across).min(n);
            let wide = self.last_wide && end - i == 1 && n > 1;
            let kw = if wide { w } else { cw };
            // (each at its own height first, then all of the line as tall as the tallest)
            let own: Vec<layout::Node> = (i..end)
                .map(|k| {
                    let room = layout::Limits::with_compression(Size::new(kw, 0.0), Size::new(kw, f32::INFINITY), Size::new(false, self.tall));
                    self.kids[k].as_widget_mut().layout(&mut t.children[k], r, &room)
                })
                .collect();
            let h = own.iter().map(|n| n.size().height).fold(0.0, f32::max);
            for (k, mut node) in own.into_iter().enumerate() {
                if self.tall {
                    let s = Size::new(kw, h);
                    node = self.kids[i + k].as_widget_mut().layout(&mut t.children[i + k], r, &layout::Limits::new(s, s));
                }
                let down = if self.middle { (h - node.size().height) / 2.0 } else { 0.0 };
                let kids = node.children().iter().map(|c| c.clone().translate(Vector::new(0.0, down))).collect();
                nodes.push(layout::Node::with_children(Size::new(kw, h), kids).move_to(Point::new(k as f32 * (cw + self.gap), y)));
            }
            y += h + if end < n { self.gap } else { 0.0 };
            i = end;
        }
        layout::Node::with_children(Size::new(w, y), nodes)
    }
    fn operate(&mut self, t: &mut Tree, l: Layout<'_>, r: &R, o: &mut dyn Operation) {
        for ((k, t), l) in self.kids.iter_mut().zip(&mut t.children).zip(l.children()) {
            k.as_widget_mut().operate(t, l, r, o);
        }
    }
    fn update(&mut self, t: &mut Tree, e: &Event, l: Layout<'_>, c: mouse::Cursor, r: &R, cb: &mut dyn Clipboard, sh: &mut Shell<'_, M>, v: &Rectangle) {
        for ((k, t), l) in self.kids.iter_mut().zip(&mut t.children).zip(l.children()) {
            k.as_widget_mut().update(t, e, l, c, r, cb, sh, v);
        }
    }
    fn mouse_interaction(&self, t: &Tree, l: Layout<'_>, c: mouse::Cursor, v: &Rectangle, r: &R) -> mouse::Interaction {
        self.kids.iter().zip(&t.children).zip(l.children()).map(|((k, t), l)| k.as_widget().mouse_interaction(t, l, c, v, r)).max().unwrap_or_default()
    }
    fn draw(&self, t: &Tree, r: &mut R, th: &Th, st: &renderer::Style, l: Layout<'_>, c: mouse::Cursor, v: &Rectangle) {
        for ((k, t), l) in self.kids.iter().zip(&t.children).zip(l.children()) {
            if l.bounds().intersects(v) {
                k.as_widget().draw(t, r, th, st, l, c, v);
            }
        }
    }
}
impl<'a, M: 'a> From<Grid<'a, M>> for Element<'a, M> {
    fn from(g: Grid<'a, M>) -> Self {
        Element::new(g)
    }
}

/// A box as tall as its width asks for (`aspect-ratio: 16 / 9`), its picture in it.
pub struct Aspect<'a, M> {
    inner: Element<'a, M>,
    ratio: f32,
}
pub fn aspect<'a, M: 'a>(inner: impl Into<Element<'a, M>>, ratio: f32) -> Aspect<'a, M> {
    Aspect { inner: inner.into(), ratio }
}
impl<M> Widget<M, Th, R> for Aspect<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner)]
    }
    fn diff(&self, t: &mut Tree) {
        t.diff_children(std::slice::from_ref(&self.inner));
    }
    fn layout(&mut self, t: &mut Tree, r: &R, l: &layout::Limits) -> layout::Node {
        let s = Size::new(l.max().width, l.max().width / self.ratio);
        layout::Node::with_children(s, vec![self.inner.as_widget_mut().layout(&mut t.children[0], r, &layout::Limits::new(s, s))])
    }
    fn operate(&mut self, t: &mut Tree, l: Layout<'_>, r: &R, o: &mut dyn Operation) {
        self.inner.as_widget_mut().operate(&mut t.children[0], l.child(0), r, o);
    }
    fn update(&mut self, t: &mut Tree, e: &Event, l: Layout<'_>, c: mouse::Cursor, r: &R, cb: &mut dyn Clipboard, sh: &mut Shell<'_, M>, v: &Rectangle) {
        self.inner.as_widget_mut().update(&mut t.children[0], e, l.child(0), c, r, cb, sh, v);
    }
    fn mouse_interaction(&self, t: &Tree, l: Layout<'_>, c: mouse::Cursor, v: &Rectangle, r: &R) -> mouse::Interaction {
        self.inner.as_widget().mouse_interaction(&t.children[0], l.child(0), c, v, r)
    }
    fn draw(&self, t: &Tree, r: &mut R, th: &Th, st: &renderer::Style, l: Layout<'_>, c: mouse::Cursor, v: &Rectangle) {
        self.inner.as_widget().draw(&t.children[0], r, th, st, l.child(0), c, v);
    }
}
impl<'a, M: 'a> From<Aspect<'a, M>> for Element<'a, M> {
    fn from(a: Aspect<'a, M>) -> Self {
        Element::new(a)
    }
}

/// `Alignment` for the page's flex rows (kept here so both screens name it one way).
pub const MID: Alignment = Alignment::Center;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_border_is_whole_points_of_the_screen() {
        // (one test changes the scale: the others of this file do not read it)
        for (s, one, thick) in [(1.0, 1.0, 1.0), (1.25, 1.0, 1.0), (1.5, 1.0, 2.0), (1.75, 1.0, 2.0), (2.0, 2.0, 3.0), (3.0, 3.0, 4.0)] {
            set_scale(s);
            assert!((line(1.0) * s - one).abs() < 1e-3, "1 px at {s}: {} points", line(1.0) * s);
            assert!((line(1.5) * s - thick).abs() < 1e-3, "1.5 px at {s}: {} points", line(1.5) * s);
        }
        set_scale(1.0);
    }
    #[test]
    fn boxes_stand_on_whole_points() {
        let n = layout::Node::with_children(
            Size::new(100.0, 41.27),
            vec![layout::Node::new(Size::new(50.3, 18.9)).move_to(Point::new(10.2, 3.4)), layout::Node::new(Size::new(40.0, 19.375)).move_to(Point::new(10.2, 21.9))],
        )
        .move_to(Point::new(7.1, 5.3));
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            let p = on_points(&n, Point::ORIGIN, Point::ORIGIN, s);
            let whole = |v: f32| ((v * s).round() - v * s).abs() < 1e-2;
            let o = p.bounds();
            assert!(whole(o.x) && whole(o.y) && whole(o.x + o.width) && whole(o.y + o.height), "{o:?} at {s}");
            for (c, was) in p.children().iter().zip(n.children()) {
                let b = c.bounds();
                assert!(whole(o.x + b.x) && whole(o.y + b.y) && whole(b.width) && whole(b.height), "{b:?} at {s}");
                // (never further than half a point from where it was)
                let (x, y) = (7.1 + was.bounds().x, 5.3 + was.bounds().y);
                assert!((o.x + b.x - x).abs() * s <= 0.51 && (o.y + b.y - y).abs() * s <= 0.51);
            }
        }
    }
    #[test]
    fn what_has_no_room_goes_on_the_next_line() {
        // (settings.html: words of at least 240, 18 between, in 664: a control of 406 stays beside them, one of 417 goes under)
        assert_eq!(lines_of(&[240.0, 406.0], 664.0, 18.0), vec![(0, 2, 0.0)]);
        assert_eq!(lines_of(&[240.0, 417.0], 664.0, 18.0), vec![(0, 1, 424.0), (1, 2, 247.0)]);
        // a set prayer with its verse: its words, the list and the verse, then its two buttons
        assert_eq!(lines_of(&[220.0, 260.0, 130.0, 64.6, 31.8], 664.0, 8.0).iter().map(|l| (l.0, l.1)).collect::<Vec<_>>(), vec![(0, 3), (3, 5)]);
    }
    #[test]
    fn letters_stand_where_the_browser_had_them() {
        let plex = (1.025, 0.275);
        // 13 px in a line of 1.45 at 100 %: the browser 13 points down, the library 14; at 150 % both 21
        assert_eq!(line_shift(13.0, 18.85, plex, plex), -1.0);
        assert_eq!(line_shift(19.5, 28.275, plex, plex), 0.0);
        // never more than a point or two, whatever the size
        for size in [10.0f32, 11.0, 11.5, 12.0, 12.5, 13.0, 13.5, 14.0, 15.0, 15.5, 17.0, 24.0] {
            for s in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
                for l in [1.35f32, 1.45, 1.5, 1.55, 1.6] {
                    assert!(line_shift(size * s, size * s * l, plex, plex).abs() <= 2.0, "{size} at {s}, {l}");
                }
            }
        }
    }
    #[test]
    fn a_link_is_found_in_its_line() {
        let line = |s: &str| -> Vec<(String, f32)> { s.chars().enumerate().map(|(i, c)| (c.to_string(), i as f32 * 10.0)).collect() };
        assert_eq!(word_at(&line("at api.bible now"), 160.0, "api.bible"), Some((30.0, 120.0)));
        assert_eq!(word_at(&line("at api.bible"), 120.0, "api.bible"), Some((30.0, 120.0)));
        // «مرة أخرى» as it stands from left to right
        let ar: String = "مرة أخرى".chars().rev().collect();
        assert_eq!(word_at(&line(&ar), 80.0, "مرة"), Some((50.0, 80.0)));
        assert_eq!(word_at(&line(&ar), 80.0, "أخرى"), Some((0.0, 40.0)));
        assert_eq!(word_at(&line("nothing"), 70.0, "api"), None);
    }
    #[test]
    fn a_line_too_long_is_cut_at_a_letter() {
        let marks: Vec<f32> = (0..20).map(|i| i as f32 * 10.0).collect();
        // left to right, 200 wide in 105, dots of 9: 9 letters and the dots
        assert_eq!(cut_at(&marks, (0.0, 200.0), 105.0, 9.0), Some(Cut { from: 0.0, to: 90.0, dots: 90.0 }));
        assert_eq!(cut_at(&marks, (0.0, 200.0), 200.0, 9.0), None);
        // right to left: it runs out on the left
        let back: Vec<f32> = marks.iter().map(|x| x - 95.0).collect();
        assert_eq!(cut_at(&back, (-95.0, 105.0), 105.0, 9.0), Some(Cut { from: 15.0, to: 105.0, dots: 6.0 }));
    }
}

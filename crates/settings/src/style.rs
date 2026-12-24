//! The page's own look (the <style> of settings.html on styles.css) and small builders for its parts. The page's rules
//! met those of the console in styles.css, so some of its looks came from there, and are kept (22 Dec 2026, measured in
//! a browser: docs/look): a card's room inside (12 x 14) and 6 px between its rows, the first row's line, text boxes
//! with corners of 4, a label under another setting in the softer grey, the small square of "Hears best".
use crate::icons;
use crate::snap::{MID, T, ico, line};
use aca_ui::{Dir, Span};
use aca_ui::fonts::{NASKH, PLEX, PLEX_ARABIC, font};
use aca_ui::i18n::{is_rtl, t};
pub use aca_ui::theme::{
    BAR, BG, CORAL, FIELD, GOLD, GOLD_HOVER, GOLD_LINE, GOLD_SOFT, GREEN, HOVER, LINE, LINE_2, MUTED, ON_GOLD, PANEL, PANEL_2, RED,
    RED_LINE, RED_SOFT, RED_TEXT, SOFT, TEXT,
};
use iced::widget::{button, container, row, stack, text_input};
use iced::{Background, Border, Color, Element, Font, Length, Padding, Shadow, Theme, Vector};
use std::sync::OnceLock;

pub const fn hex(c: u32) -> Color {
    Color::from_rgb8(((c >> 16) & 0xff) as u8, ((c >> 8) & 0xff) as u8, (c & 0xff) as u8)
}
pub fn alpha(c: Color, a: f32) -> Color {
    Color { a: c.a * a, ..c }
}
/// `c` at `a` over `on`, as one plain colour. (A part of the page that is dimmed was dimmed as one picture: laid over
/// each other see-through, the switch would show through its knob.)
pub fn over(c: Color, a: f32, on: Color) -> Color {
    let a = c.a * a;
    let m = |c: f32, o: f32| c * a + o * (1.0 - a);
    Color { r: m(c.r, on.r), g: m(c.g, on.g), b: m(c.b, on.b), a: 1.0 }
}
/// Dimmed or not: what a colour comes out as (`dim`: the colour behind).
pub fn dimmed(c: Color, dim: Option<Color>) -> Color {
    match dim {
        Some(on) => over(c, DIM, on),
        None => c,
    }
}
fn bd(color: Color, px: f32, radius: f32) -> Border {
    Border { color, width: if px > 0.0 { line(px) } else { 0.0 }, radius: radius.into() }
}
/// A box's room inside with its border round it (the page's borders take their own room).
pub fn pad(top: f32, right: f32, bottom: f32, left: f32) -> Padding {
    let b = line(1.0);
    Padding { top: top + b, right: right + b, bottom: bottom + b, left: left + b }
}

pub const SIDE_BG: Color = hex(0x101114);
pub const ROW_LINE: Color = hex(0x202227);
pub const SUB_BG: Color = hex(0x121316);
pub const H3: Color = hex(0x848a93);
pub const RAIL_H: Color = hex(0x7d838c);
pub const TAB_ON: Color = hex(0xf1d9a6);
pub const ENG_LINE: Color = hex(0x2a2d33);
pub const LOG_BG: Color = hex(0x0b0c10);
pub const LOG_TEXT: Color = hex(0xc9c6bf);
/// a link under the pointer (`a:hover`)
pub const LINK_HOVER: Color = hex(0xe8c98c);
pub const GOLD_16: Color = Color { a: 0.16, ..GOLD };
pub const GOLD_07: Color = Color { a: 0.07, ..GOLD };
/// `.rdim { opacity: .45 }`, `.btn:disabled { opacity: .45 }`
pub const DIM: f32 = 0.45;

// ---- letters ----

/// The letters of the interface: IBM Plex Sans, or Plex Sans Arabic with Arabic chosen (`html[data-ui="ar"]`).
pub fn ui(weight: u16) -> Font {
    if is_rtl() { font(PLEX_ARABIC, weight) } else { font(PLEX, weight) }
}
/// `ui-monospace, 'Cascadia Mono', Consolas`: the first there is on this computer.
pub fn mono(weight: u16) -> Font {
    static NAME: OnceLock<Option<&'static str>> = OnceLock::new();
    let name = NAME.get_or_init(|| ["SF Mono", "Cascadia Mono", "Consolas", "Menlo"].into_iter().find(|n| !aca_ui::fonts::weights_of(n).is_empty()));
    match name {
        Some(n) => font(n, weight),
        None => Font { weight: aca_ui::fonts::weight_of(weight), ..Font::MONOSPACE },
    }
}
/// `ui-monospace, Consolas` (the PIN, the log)
pub fn consolas(weight: u16) -> Font {
    static NAME: OnceLock<Option<&'static str>> = OnceLock::new();
    let name = NAME.get_or_init(|| ["SF Mono", "Consolas", "Menlo"].into_iter().find(|n| !aca_ui::fonts::weights_of(n).is_empty()));
    name.map_or(mono(weight), |n| font(n, weight))
}

/// A block of the app's words (translated), as the old page laid it out: each line by its own direction
/// (`unicode-bidi: plaintext`), Arabic to the right.
pub fn tx(s: &str, size: f32, color: Color, weight: u16) -> T {
    words(t(s), size, color, weight)
}
/// The same for words that are not translated (names, links, numbers, what the server said).
pub fn words(s: impl Into<String>, size: f32, color: Color, weight: u16) -> T {
    let s = s.into();
    T::rich(faces(&s, weight), ui(weight), size, 1.45, color).dir(way(&s))
}
/// An English page runs from the left, also a line that begins with Arabic («العدد اللي بعده» or “next verse” …); with
/// Arabic chosen each line goes by its own first letter (`unicode-bidi: plaintext`).
fn way(s: &str) -> Dir {
    if !is_rtl() && s.chars().any(|c| matches!(c as u32, 0x590..=0x8ff | 0xfb50..=0xfeff)) { Dir::Ltr } else { Dir::Auto }
}
/// The words in the fonts the browser took for them (snap.rs), in the letters of the language chosen (with Arabic chosen
/// i18n.js put Segoe UI after them).
pub fn faces(s: &str, weight: u16) -> Vec<Span> {
    crate::snap::faces_then(s, weight, is_rtl(), "Segoe UI")
}
/// Parts of one paragraph in different letters: (words, translated?, colour, weight).
pub fn rich(parts: &[(&str, bool, Color, u16)], size: f32) -> T {
    let mut spans = Vec::new();
    let mut dir = Dir::Auto;
    for (s, tr, c, w) in parts {
        let s = if *tr { t(s) } else { s.to_string() };
        if way(&s) == Dir::Ltr {
            dir = Dir::Ltr;
        }
        spans.extend(faces(&s, *w).into_iter().map(|p| {
            let f = p.font.unwrap_or(ui(*w));
            p.color(*c).font(f)
        }));
    }
    T::rich(crate::snap::in_order(spans, is_rtl()), ui(400), size, 1.5, parts.first().map_or(TEXT, |p| p.2)).dir(dir)
}
/// Small capitals with room between the letters (`.grp > h3`, `.rail-h`, `.mhead`); Arabic has no such room.
pub fn caps(s: &str, size: f32, color: Color, em: f32) -> T {
    words(t(s).to_uppercase(), size, color, 600).spaced(if is_rtl() { 0.0 } else { em })
}

// ---- icons ----

pub fn icon<'a, M: 'a>(k: &str, size: f32, color: Color) -> Element<'a, M> {
    icon_w(k, size, color, 1.8)
}
pub fn icon_w<'a, M: 'a>(k: &str, size: f32, color: Color, width: f32) -> Element<'a, M> {
    ico(icons::handle(k, width), size, color, None)
}
/// …in `hover` while its button's words are in that colour
pub fn icon_hover<'a, M: 'a>(k: &str, size: f32, color: Color, width: f32, hover: Color) -> Element<'a, M> {
    ico(icons::handle(k, width), size, color, Some(hover))
}

/// `.tile`: the gold square with an icon at the head of a part
pub fn tile<'a, M: 'a>(k: &str, side: f32, radius: f32, ic: f32, on: bool) -> Element<'a, M> {
    let (bg, fg) = if on { (GOLD, ON_GOLD) } else { (GOLD_SOFT, GOLD) };
    container(icon(k, ic, fg)).width(side).height(side).center_x(side).center_y(side).style(fill(bg, radius)).into()
}
/// `.logo`: the app's letter on gold (`font: 600 <size> var(--ar)`: Noto Naskh, whose nearest weight is bold)
pub fn logo<'a, M: 'a>(side: f32, radius: f32, size: f32) -> Element<'a, M> {
    let f = font(NASKH, 700);
    let lh = aca_ui::fonts::normal_line_height(f);
    container(T::new("ع", f, size, lh, ON_GOLD).shrink()).width(side).height(side).center_x(side).center_y(side).style(fill(GOLD, radius)).into()
}
/// `<i>`: a round dot
pub fn dot<'a, M: 'a>(side: f32, c: Color) -> Element<'a, M> {
    container(iced::widget::Space::new()).width(side).height(side).style(fill(c, side / 2.0)).into()
}

// ---- buttons ----

/// The page's buttons (`.setp .btn` and its kinds)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum B {
    Normal,
    /// a link that looks like one (`a.btn`): its words lighten under the pointer
    Link,
    Primary,
    Ghost,
    /// `.btn-gold`: gold outline and letters
    Gold,
    /// …on the Soniox note (`.snote .btn`)
    GoldOnNote,
    Danger,
}
pub fn bstyle(kind: B) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (bg, edge, fg) = match kind {
            B::Normal => (if hover { HOVER } else { PANEL_2 }, LINE_2, TEXT),
            B::Link => (if hover { HOVER } else { PANEL_2 }, LINE_2, if hover { LINK_HOVER } else { TEXT }),
            B::Primary => (if hover { GOLD_HOVER } else { GOLD }, GOLD, ON_GOLD),
            B::Ghost => (if hover { HOVER } else { Color::TRANSPARENT }, Color::TRANSPARENT, SOFT),
            B::Gold => (if hover { GOLD_SOFT } else { Color::TRANSPARENT }, GOLD, GOLD),
            B::GoldOnNote => (if hover { GOLD_SOFT } else { PANEL }, GOLD, GOLD),
            B::Danger => (if hover { HOVER } else { Color::TRANSPARENT }, RED_LINE, RED_TEXT),
        };
        let off = status == button::Status::Disabled;
        let c = |c: Color| if off { alpha(c, DIM) } else { c };
        button::Style { background: Some(Background::Color(c(bg))), text_color: c(fg), border: bd(c(edge), 1.0, 7.0), ..Default::default() }
    }
}
fn bfg(kind: B) -> (Color, u16) {
    match kind {
        B::Normal | B::Link => (TEXT, 500),
        B::Primary => (ON_GOLD, 600),
        B::Ghost => (SOFT, 500),
        B::Gold | B::GoldOnNote => (GOLD, 600),
        B::Danger => (RED_TEXT, 500),
    }
}
/// A button with the app's words on it (and an icon before them); `None`: disabled.
pub fn btn<'a, M: Clone + 'a>(label: &str, kind: B, small: bool, ic: Option<&str>, msg: Option<M>) -> Element<'a, M> {
    btn_words(t(label), kind, small, ic, msg)
}
pub fn btn_words<'a, M: Clone + 'a>(label: String, kind: B, small: bool, ic: Option<&str>, msg: Option<M>) -> Element<'a, M> {
    btn_wide(label, kind, small, ic, None, Length::Shrink, msg)
}
/// …with an icon after its words too, or as wide as it is told
pub fn btn_wide<'a, M: Clone + 'a>(label: String, kind: B, small: bool, before: Option<&str>, after: Option<&str>, width: Length, msg: Option<M>) -> Element<'a, M> {
    let (fg, w) = bfg(kind);
    let fg = if msg.is_none() { alpha(fg, DIM) } else { fg };
    let (size, high) = if small { (12.0, 28.0) } else { (13.0, 32.0) };
    let mut label = words(label, size, fg, w).shrink();
    if kind == B::Link {
        label = label.hover(LINK_HOVER);
    }
    let mut r = row![].spacing(7).align_y(MID);
    if let Some(k) = before {
        r = r.push(icon(k, 14.0, fg));
    }
    let r: Element<'a, M> = match after {
        // (it keeps its room beside the words when they need two lines)
        Some(k) => stack![container(label).padding(Padding { right: 7.0 + 14.0, ..Padding::ZERO }), container(icon(k, 14.0, fg)).align_right(Length::Fill).center_y(Length::Fill)].into(),
        None => r.push(label).into(),
    };
    let inner = container(r);
    let inner = if width == Length::Shrink { inner } else { inner.center_x(Length::Fill) };
    // (28 or 32 px high with its words on one line, higher when they have no room for that)
    button(inner)
        .width(width)
        .padding(Padding::from([(high - size * 1.45) / 2.0, if small { 10.0 } else { 12.0 } + line(1.0)]))
        .style(bstyle(kind))
        .on_press_maybe(msg)
        .into()
}

// ---- boxes ----

/// `.card`: the rows of a group
pub fn card_box(_: &Theme) -> container::Style {
    container::Style { background: Some(Background::Color(PANEL)), border: bd(LINE, 1.0, 10.0), ..Default::default() }
}
pub fn fill(c: Color, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(Background::Color(c)), border: bd(Color::TRANSPARENT, 0.0, radius), ..Default::default() }
}
pub fn boxed(bg: Color, edge: Color, radius: f32) -> impl Fn(&Theme) -> container::Style {
    boxed_w(bg, edge, 1.0, radius)
}
/// …with a border of `px`
pub fn boxed_w(bg: Color, edge: Color, px: f32, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(Background::Color(bg)), border: bd(edge, px, radius), ..Default::default() }
}
/// The page's banner, red (`.banner`)
pub fn banner(_: &Theme) -> container::Style {
    container::Style { background: Some(Background::Color(RED_SOFT)), border: bd(Color { a: 0.38, ..RED }, 1.0, 4.0), ..Default::default() }
}
/// A line of one point across or down.
pub fn hline<'a, M: 'a>(c: Color) -> Element<'a, M> {
    container(iced::widget::Space::new().width(Length::Fill).height(line(1.0))).style(fill(c, 0.0)).into()
}
pub fn vline<'a, M: 'a>(c: Color) -> Element<'a, M> {
    container(iced::widget::Space::new().width(line(1.0)).height(Length::Fill)).style(fill(c, 0.0)).into()
}

/// `.sw`: the page's round switch (40 x 22, its knob 16 and 3 from the edge, gold when on). The row it is in is pressed.
/// `faint`: how much of it is seen and what is behind (dimmed, or off for good).
pub fn switch<'a, M: 'a>(on: bool, faint: Option<(f32, Color)>) -> Element<'a, M> {
    let c = move |c: Color| faint.map_or(c, |(a, behind)| over(c, a, behind));
    let shade = 0.35 * faint.map_or(1.0, |f| f.0);
    let knob = container(iced::widget::Space::new()).width(16.0).height(16.0).style(move |_| container::Style {
        background: Some(Background::Color(c(if on { ON_GOLD } else { MUTED }))),
        border: bd(Color::TRANSPARENT, 0.0, 8.0),
        shadow: Shadow { color: Color { a: shade, ..Color::BLACK }, offset: Vector::new(0.0, 1.0), blur_radius: 2.0 },
        ..Default::default()
    });
    container(knob)
        .width(40.0)
        .height(22.0)
        .padding(Padding { top: 3.0, bottom: 3.0, left: if on { 21.0 } else { 3.0 }, right: 0.0 })
        .style(fill(c(if on { GOLD } else { hex(0x33373e) }), 11.0))
        .into()
}

/// `.rng input[type=range]`: gold up to the knob, a light round knob. `dim`: the colour behind when it is dimmed.
pub fn range_style(dim: Option<Color>) -> impl Fn(&Theme, iced::widget::slider::Status) -> iced::widget::slider::Style {
    use iced::widget::slider;
    move |_, _| slider::Style {
        rail: slider::Rail {
            backgrounds: (Background::Color(dimmed(GOLD, dim)), Background::Color(dimmed(LINE_2, dim))),
            width: 4.0,
            border: bd(Color::TRANSPARENT, 0.0, 2.0),
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: 8.0 },
            background: Background::Color(dimmed(TEXT, dim)),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    }
}

/// `.seg` buttons: one of a few, the chosen one gold
pub fn seg_btn(on: bool, dim: Option<Color>) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if on { dimmed_soft(GOLD_16, dim) } else { Color::TRANSPARENT })),
            text_color: dimmed(if on { GOLD } else if hover { TEXT } else { SOFT }, dim),
            border: bd(Color::TRANSPARENT, 0.0, 6.0),
            ..Default::default()
        }
    }
}
fn dimmed_soft(c: Color, dim: Option<Color>) -> Color {
    if dim.is_some() { alpha(c, DIM) } else { c }
}
/// `.chips` buttons
pub fn chip_btn(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if on { GOLD_16 } else { Color::TRANSPARENT })),
            text_color: if on { GOLD } else if hover { TEXT } else { SOFT },
            border: bd(if on { GOLD } else { LINE_2 }, 1.0, 16.0),
            ..Default::default()
        }
    }
}
/// A button drawn by its content only (the content has its own look)
pub fn bare(_: &Theme, _: button::Status) -> button::Style {
    button::Style { background: None, text_color: TEXT, border: bd(Color::TRANSPARENT, 0.0, 0.0), ..Default::default() }
}
/// …whose words take `hover` under the pointer (a link)
pub fn bare_link(c: Color, hover: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let on = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style { background: None, text_color: if on { hover } else { c }, border: bd(Color::TRANSPARENT, 0.0, 0.0), ..Default::default() }
    }
}
/// `.eng` / `.choice`: a card that is a button
pub fn pick_card(on: bool, radius: f32, bg: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if on { GOLD_07 } else { bg })),
            text_color: TEXT,
            border: bd(if on { GOLD } else if hover { hex(0x3a3e45) } else { ENG_LINE }, 1.0, radius),
            ..Default::default()
        }
    }
}
/// a row of a list (`.mic`, `.trow`, `.stepper button`): no border, a light hover
pub fn list_row(on_bg: Option<Color>, hover_bg: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = on_bg.unwrap_or(if hover { hover_bg } else { Color::TRANSPARENT });
        button::Style { background: Some(Background::Color(bg)), text_color: TEXT, border: bd(Color::TRANSPARENT, 0.0, 0.0), ..Default::default() }
    }
}
pub const WHITE_025: Color = Color { a: 0.024, ..Color::WHITE };
pub const WHITE_04: Color = Color { a: 0.04, ..Color::WHITE };

// ---- boxes to type in ----

/// The grey of a box's hint (Chrome's `::placeholder`)
pub const HINT: Color = hex(0x757575);
/// `input`: corners of 4, its edge the same while it is typed in
pub fn field(_: &Theme, status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: Background::Color(FIELD),
        border: bd(LINE_2, 1.0, 4.0),
        icon: MUTED,
        placeholder: HINT,
        value: if status == text_input::Status::Disabled { MUTED } else { TEXT },
        selection: Color { a: 0.35, ..GOLD },
    }
}
/// …with nothing round it (it is in a box of its own: the search, the weeks)
pub fn bare_field(value: Color) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |th, st| text_input::Style { background: Background::Color(Color::TRANSPARENT), border: bd(Color::TRANSPARENT, 0.0, 4.0), value, ..field(th, st) }
}
/// The room round the letters of a box `h` high with letters of `size` (its line 1.45 of it).
pub fn field_pad(h: f32, size: f32, side: f32) -> Padding {
    let v = (h - size * 1.45) / 2.0;
    Padding { top: v, bottom: v, left: side + line(1.0), right: side + line(1.0) }
}
/// `select`: corners of 7, a gold edge while its list is open
pub fn select_style(_: &Theme, status: iced::widget::pick_list::Status) -> iced::widget::pick_list::Style {
    use iced::widget::pick_list;
    let open = matches!(status, pick_list::Status::Opened { .. });
    pick_list::Style {
        text_color: TEXT,
        placeholder_color: MUTED,
        handle_color: TEXT,
        background: Background::Color(FIELD),
        border: bd(if open { GOLD } else { LINE_2 }, 1.0, 7.0),
    }
}
/// Its list
pub fn menu_style(_: &Theme) -> iced::overlay::menu::Style {
    iced::overlay::menu::Style {
        background: Background::Color(PANEL_2),
        border: bd(LINE_2, 1.0, 7.0),
        text_color: TEXT,
        selected_text_color: TEXT,
        selected_background: Background::Color(hex(0x2a2d33)),
        shadow: Shadow::default(),
    }
}
pub fn editor_style(_: &Theme, status: iced::widget::text_editor::Status) -> iced::widget::text_editor::Style {
    use iced::widget::text_editor;
    let focused = matches!(status, text_editor::Status::Focused { .. });
    text_editor::Style {
        background: Background::Color(FIELD),
        border: bd(if focused { GOLD } else { LINE_2 }, 1.0, 8.0),
        placeholder: HINT,
        value: TEXT,
        selection: Color { a: 0.35, ..GOLD },
    }
}

/// The two columns' scroll bars (`scrollbar-width: thin; scrollbar-color: #2e3238 transparent`)
pub fn column_bars(_: &Theme, status: iced::widget::scrollable::Status) -> iced::widget::scrollable::Style {
    use iced::widget::scrollable;
    let c = match status {
        scrollable::Status::Active { .. } => LINE_2,
        scrollable::Status::Hovered { is_vertical_scrollbar_hovered: false, .. } => LINE_2,
        _ => hex(0x43484f),
    };
    let mut s = aca_ui::theme::scroll_bars(&aca_ui::theme::theme(), status);
    s.vertical_rail.scroller.background = Background::Color(c);
    s.vertical_rail.scroller.border = bd(Color::TRANSPARENT, 0.0, 3.0);
    s
}
/// …and of a list or the log in them (the same colour, as wide as the system's)
pub fn list_bars(th: &Theme, status: iced::widget::scrollable::Status) -> iced::widget::scrollable::Style {
    let mut s = column_bars(th, status);
    s.vertical_rail.scroller.border = bd(Color::TRANSPARENT, 0.0, 4.5);
    s
}
pub use aca_ui::theme::scroll_bars;

/// `.tag` (gold), `.tag.warn` (coral), `.tag.good` (green)
pub fn tag<'a, M: 'a>(label: &str, kind: &str, dim: Option<Color>) -> Element<'a, M> {
    let (bg, fg) = match kind {
        "warn" => (Color { a: 0.13, ..CORAL }, CORAL),
        "good" => (Color { a: 0.13, ..GREEN }, GREEN),
        _ => (Color { a: 0.14, ..GOLD }, GOLD),
    };
    container(tx(label, 11.0, dimmed(fg, dim), 500).shrink().line_height(1.5)).padding([2.0, 8.0]).style(fill(dimmed_soft(bg, dim), 10.0)).into()
}
/// `.badge`: with the small square the console's badges have (`.badge::before`)
pub fn badge<'a, M: 'a>(label: &str) -> Element<'a, M> {
    let square = container(iced::widget::Space::new()).width(8.0).height(8.0).style(fill(MUTED, 2.0));
    container(row![square, tx(label, 11.0, GOLD, 600).shrink()].spacing(6).align_y(MID)).padding([2.0, 8.0]).style(fill(GOLD_16, 10.0)).into()
}
/// `.et span`, `.langs span`: a small box with an edge
pub fn pill<'a, M: 'a>(words: T, down: f32, across: f32, radius: f32) -> Element<'a, M> {
    container(words.shrink()).padding(pad(down, across, down, across)).style(boxed(PANEL_2, LINE_2, radius)).into()
}

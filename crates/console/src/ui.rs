//! Small pieces every part of the console is made of, as the page's stylesheet had them (web/styles.css; the class each
//! one stands for is named with it): words (always through `Para`), buttons, icons, panels, boxes to tick.
//! A CSS border is inside the box and takes its own pixel: the paddings here are the stylesheet's plus that pixel.
use crate::Message;
pub use crate::widgets::{Dashed, Icon, Pulse, aspect, at_foot, at_least, at_most, at_rest, auto_grid, beside_mouse, clamp, drop, first_that_fits, flow, flow_mid, focus_box, from_width, grid_of, head_line, heavy, hover, one_line, rail, ringed, sentence, share, show_item, snug, stack_up, sticky, tall_at_least, under_mouse, wrap};
use aca_ui::i18n::{is_rtl, t};
use aca_ui::theme::{self as th, Btn, Tb, Tone};
use aca_ui::{Align, Dir, Para, Span, fonts, para};
use iced::widget::{Space, button, column, container, image, pick_list, row, scrollable, stack, svg, text_editor, text_input, tooltip};
use iced::{Alignment, Border, Color, ContentFit, Element, Font, Length, Padding};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

pub type El<'a> = Element<'a, Message>;

// ------------------------------------------------------------------ words
// (a weight a font has not got is asked for as the one it has: IBM Plex Sans comes in 400, 500 and 600, Noto Naskh in 400
// and 700. cosmic-text takes another font altogether for a weight that is not there, and the books' names came out in
// IBM Plex Sans Arabic.)
/// the UI's font (--ui, or --uiar with Arabic chosen)
pub fn ui_font(w: u16) -> Font {
    fonts::font(if is_rtl() { fonts::PLEX_ARABIC } else { fonts::PLEX }, w.min(600))
}
/// the UI's font for these words: the Arabic one when they hold Arabic letters
pub fn font_for(s: &str, w: u16) -> Font {
    if has_arabic(s) { plex_ar(w) } else { ui_font(w) }
}
/// --uiar: titles of songs and videos, references
pub fn plex_ar(w: u16) -> Font {
    fonts::font(fonts::PLEX_ARABIC, w.min(600))
}
/// Arabic content (--ar): verses, song lines, what was heard
pub fn ar_font(w: u16) -> Font {
    fonts::font(fonts::NASKH, if w > 500 { 700 } else { 400 })
}
/// the way the UI's own lines run: from the left in English (an Arabic name in one too), each by its first letter in
/// Arabic (i18n.js: unicode-bidi: plaintext). What the page marked dir="auto" says `.dir(Dir::Auto)`.
pub fn ui_dir() -> Dir {
    if is_rtl() { Dir::Auto } else { Dir::Ltr }
}
/// Georgia, "EB Garamond", serif: English verses on the cards and in the search
pub fn serif() -> Font {
    static G: OnceLock<bool> = OnceLock::new();
    if *G.get_or_init(|| !fonts::weights_of("Georgia").is_empty()) { fonts::font("Georgia", 400) } else { fonts::font(fonts::GARAMOND, 400) }
}
pub fn has_arabic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c) || ('\u{0750}'..='\u{077F}').contains(&c) || ('\u{FB50}'..='\u{FEFF}').contains(&c))
}
/// these words in the UI's font, as wide as they are
pub fn words(s: impl Into<String>, size: f32, w: u16, c: Color) -> Para {
    let s = s.into();
    let f = font_for(&s, w);
    para(s).font(f).size(size).color(c).dir(ui_dir()).width(Length::Shrink).line_height(th::LINE_HEIGHT)
}
/// UI words, translated (t), as wide as they are
pub fn tr(s: &str) -> Para {
    raw(t(s))
}
/// a line with a number or a name in it, in the language chosen (the table of words holds whole lines only)
pub fn either(en: String, ar: String) -> String {
    if is_rtl() { ar } else { en }
}
/// text as it is (a name, a title), in the UI's font
pub fn raw(s: impl Into<String>) -> Para {
    words(s, th::FONT_SIZE, 400, th::TEXT)
}
/// Arabic content in Naskh, right to left
pub fn arabic(s: impl Into<String>, size: f32) -> Para {
    para(s).font(ar_font(400)).size(size).color(th::TEXT).width(Length::Fill).line_height(1.6)
}
/// a translated sentence that wraps (.note)
pub fn note(s: &str) -> Para {
    muted(t(s)).width(Length::Fill)
}
/// small and grey (12 px, --muted)
pub fn muted(s: impl Into<String>) -> Para {
    words(s, th::SMALL, 400, th::MUTED)
}
/// .panel-head h2
pub fn h2(s: &str) -> Para {
    words(t(s), th::FONT_SIZE, 600, th::TEXT)
}
/// a sentence with some words in it bold, each part translated: `<b>` is weight 700, in the sentence's own colour
pub fn rich(parts: &[(&str, bool)], size: f32, c: Color) -> Para {
    let text: Vec<(String, bool)> = parts.iter().map(|(x, b)| (t(x), *b)).collect();
    let ar = text.iter().any(|(x, _)| has_arabic(x));
    let f = |w: u16| if ar { plex_ar(w) } else { ui_font(w) };
    // (a zero-width space where the font changes inside a word: without it cosmic-text puts the word's parts from left to
    // right in an Arabic line too)
    let mut spans: Vec<Span> = Vec::new();
    for (x, b) in text {
        let joined = spans.last().is_some_and(|p| !p.text.ends_with(char::is_whitespace)) && !x.starts_with(char::is_whitespace);
        let x = if joined { format!("\u{200b}{x}") } else { x };
        spans.push(if b { Span::new(x).font(f(700)) } else { Span::new(x) });
    }
    Para::rich(spans)
        .font(f(400))
        .size(size)
        .line_height(th::LINE_HEIGHT)
        .color(c)
        .dir(ui_dir())
        .width(Length::Fill)
}
/// a translated sentence's words one by one, for one with keys or links in it (`flow`): in Arabic each runs from the right,
/// so that a bracket standing alone faces the right way
pub fn each_word<'a>(s: &str, size: f32, w: u16, c: Color) -> Vec<El<'a>> {
    let dir = if is_rtl() { Dir::Rtl } else { Dir::Ltr };
    t(s).split_inclusive(' ').map(|x| snug(words(x, size, w, c).dir(dir))).collect()
}
/// a list with nothing in it (p.empty: 12 px above and under)
pub fn empty<'a>(s: &str) -> El<'a> {
    empty_rich(&[(s, false)])
}
pub fn empty_rich<'a>(parts: &[(&str, bool)]) -> El<'a> {
    container(rich(parts, th::FONT_SIZE, th::MUTED)).padding([12, 2]).width(Length::Fill).into()
}
/// one line, cut with "…" where its place ends (text-overflow: ellipsis)
pub fn line<'a>(s: impl Into<String>, size: f32, w: u16, c: Color) -> El<'a> {
    clamp(s, 1, move |x| words(x, size, w, c).width(Length::Fill))
}

// ------------------------------------------------------------------ buttons
/// what is in a button: an icon (13 px), words
#[derive(Clone, Copy)]
pub enum Bit<'s> {
    Ic(&'static str),
    T(&'s str),
}
/// .btn: its kind and its sizes
#[derive(Clone, Copy)]
pub struct Look {
    pub kind: Btn,
    pub h: f32,
    pub px: f32,
    pub size: f32,
    pub wide: bool,
    pub tone: Tone,
}
/// .btn
pub fn big(kind: Btn) -> Look {
    Look { kind, h: th::BTN_H, px: th::BTN_PAD, size: th::FONT_SIZE, wide: false, tone: Tone::FULL }
}
/// .btn-small
pub fn small(kind: Btn) -> Look {
    Look { kind, h: th::BTN_SMALL_H, px: th::BTN_SMALL_PAD, size: th::SMALL, wide: false, tone: Tone::FULL }
}
impl Look {
    pub fn h(self, h: f32) -> Look {
        Look { h, ..self }
    }
    pub fn px(self, px: f32) -> Look {
        Look { px, ..self }
    }
    /// as wide as its place, its words in the middle
    pub fn wide(self) -> Look {
        Look { wide: true, ..self }
    }
    pub fn tone(self, tone: Tone) -> Look {
        Look { tone, ..self }
    }
    /// the button; without a message it is off (opacity .45)
    pub fn of<'a>(self, bits: &[Bit], on: Option<Message>) -> El<'a> {
        let tone = if on.is_none() { self.tone.fade(th::OFF, th::PANEL) } else { self.tone };
        let ink = tone.c(self.kind.ink());
        let mut r = row![].spacing(7).align_y(Alignment::Center);
        for b in bits {
            r = r.push(match b {
                Bit::Ic(n) => icon(n, 13.0, ink),
                Bit::T(s) => words(t(s), self.size, self.kind.weight(), ink).no_wrap().into(),
            });
        }
        let c = container(r).height(Length::Fill).align_y(Alignment::Center);
        let c = if self.wide { c.width(Length::Fill).align_x(Alignment::Center) } else { c };
        let b = button(c).height(self.h).padding(Padding::from([0.0, self.px + 1.0])).style(th::btn(self.kind, tone)).on_press_maybe(on);
        if self.wide { b.width(Length::Fill).into() } else { b.into() }
    }
}
/// a button of translated words
pub fn tbtn<'a>(label: &str, kind: Btn, is_small: bool, on: Option<Message>) -> El<'a> {
    (if is_small { small(kind) } else { big(kind) }).of(&[Bit::T(label)], on)
}
/// an icon and words
pub fn ibtn<'a>(ic: &'static str, label: &str, kind: Btn, is_small: bool, on: Option<Message>) -> El<'a> {
    (if is_small { small(kind) } else { big(kind) }).of(&[Bit::Ic(ic), Bit::T(label)], on)
}
/// a small ghost button with only an icon in it (.btn-ghost.icon), w wide
pub fn icon_btn<'a>(ic: &'static str, w: f32, ink: Color, tone: Tone, on: Option<Message>) -> El<'a> {
    let tone = if on.is_none() { tone.fade(th::OFF, th::PANEL) } else { tone };
    button(container(icon(ic, 13.0, tone.c(ink))).center_x(Length::Fill).center_y(Length::Fill)).width(w).height(28).padding(0).style(th::btn(Btn::Ghost, tone)).on_press_maybe(on).into()
}
/// .x: a card's ×
pub fn x_btn<'a>(tone: Tone, on: Message) -> El<'a> {
    let one = |over: bool, on: Message| -> El<'a> {
        let c = tone.c(if over { th::TEXT } else { th::MUTED });
        button(container(icon("x", 13.0, c)).center_x(Length::Fill).center_y(Length::Fill))
            .width(24)
            .height(24)
            .padding(0)
            .style(move |_, _| th::plain_button(if over { th::HOVER } else { Color::TRANSPARENT }, Color::TRANSPARENT, th::R, c))
            .on_press(on)
            .into()
    };
    tip(hover(one(false, on.clone()), one(true, on)), "Dismiss")
}
/// .tb: a button of the top bar, 8 px between its parts
pub fn tb<'a>(parts: Vec<El<'a>>, kind: Tb, tone: Tone, px: f32, on: Option<Message>) -> El<'a> {
    button(container(row(parts).spacing(8).align_y(Alignment::Center)).height(Length::Fill).align_y(Alignment::Center))
        .height(th::BTN_H)
        .padding(Padding::from([0.0, px + 1.0]))
        .style(th::tb(kind, tone))
        .on_press_maybe(on)
        .into()
}
/// a link in a sentence: gold and underlined
pub fn link<'a>(s: &str, size: f32, on: Message) -> El<'a> {
    let one = |c: Color, on: Message| -> El<'a> {
        let w = words(t(s), size, 400, c);
        let under = container(Space::new()).width(Length::Fill).height(1).style(move |_| container::background(c));
        let under = container(under).padding(Padding { top: (size * (th::LINE_HEIGHT * 0.5 + 0.42)).round(), ..Padding::ZERO });
        button(stack![w, under]).padding(0).style(|_, _| button::Style::default()).on_press(on).into()
    };
    hover(one(th::GOLD, on.clone()), one(Color::from_rgb8(0xe8, 0xc9, 0x8c), on))
}
/// what a part is for, said when the mouse rests on it (the page's `title`)
pub fn tip<'a>(e: impl Into<El<'a>>, s: &str) -> El<'a> {
    if s.is_empty() {
        return e.into();
    }
    let said = container(words(t(s), th::SMALL, 400, th::SOFT).max_width(320.0)).padding([4, 8]).style(|_| th::boxed(th::PANEL_2, th::LINE_2, th::R));
    tooltip(e, said, tooltip::Position::Bottom).gap(4).padding(0).delay(std::time::Duration::from_millis(600)).into()
}

/// the "choose" group (.choose): buttons side by side in one box, one on
pub fn choose<'a>(items: Vec<(String, bool, Message)>) -> El<'a> {
    chooser(items.into_iter().map(|(s, on, m)| (words(s, th::SMALL, if on { 600 } else { 400 }, if on { th::TEXT } else { th::SOFT }).no_wrap().into(), on, m)).collect(), false)
}
/// the same as wide as its place, each the same width (.choose-full, .dm-mode)
pub fn choose_full<'a>(items: Vec<(String, bool, Message)>) -> El<'a> {
    chooser(items.into_iter().map(|(s, on, m)| (words(s, th::SMALL, if on { 600 } else { 400 }, if on { th::TEXT } else { th::SOFT }).no_wrap().into(), on, m)).collect(), true)
}
pub fn chooser<'a>(items: Vec<(El<'a>, bool, Message)>, full: bool) -> El<'a> {
    let n = items.len();
    let mut r = row![];
    for (i, (label, on, m)) in items.into_iter().enumerate() {
        let c = container(label).height(Length::Fill).align_y(Alignment::Center);
        let c = if full { c.width(Length::Fill).align_x(Alignment::Center) } else { c };
        let (first, last) = (i == 0, i + 1 == n);
        let radius = iced::border::Radius { top_left: if first { 3.0 } else { 0.0 }, bottom_left: if first { 3.0 } else { 0.0 }, top_right: if last { 3.0 } else { 0.0 }, bottom_right: if last { 3.0 } else { 0.0 } };
        let b = button(c)
            .height(28)
            .padding([0, if full { 4 } else { 12 }])
            .style(move |_, _| button::Style { background: on.then(|| th::CHOSEN.into()), border: Border { radius, ..Border::default() }, ..button::Style::default() })
            .on_press(m);
        r = r.push(if full { b.width(Length::Fill) } else { b });
        if !last {
            r = r.push(container(Space::new()).width(1).height(28).style(|_| container::background(th::LINE_2)));
        }
    }
    container(r).padding(1).style(|_| th::boxed(Color::TRANSPARENT, th::LINE_2, th::R)).into()
}

/// input[type=range]: a slider, 16 px tall with the browser's 2 px round it
pub fn range<'a>(from: f32, to: f32, step: f32, v: f32, on: fn(f32) -> Message, done: Message, accent: Color, tone: Tone) -> El<'a> {
    let s = iced::widget::slider(from..=to, v, on).step(step).on_release(done).height(16).width(Length::Fill).style(th::range_in(accent, tone));
    container(s).padding([0, 2]).width(Length::Fill).into()
}
/// the browser's box to tick, in gold
pub fn tick<'a>(on: bool, w: f32) -> El<'a> {
    let mark: El = if on {
        icon("tick", w, th::TICK)
    } else {
        Space::new().into()
    };
    container(mark).width(w).height(w).style(move |_| th::tick_box(on)).into()
}
/// .check: a box to tick with its words beside it; anywhere on it ticks it
pub fn check<'a>(on: bool, label: impl Into<El<'a>>, msg: fn(bool) -> Message) -> El<'a> {
    let b = container(tick(on, 15.0)).padding(Padding { top: 2.0, ..Padding::ZERO });
    button(row![b, label.into()].spacing(10)).width(Length::Fill).padding(8).style(check_style).on_press(msg(!on)).into()
}
/// .check.inline: one line of small words
pub fn check_inline<'a>(on: bool, label: &str, msg: fn(bool) -> Message) -> El<'a> {
    button(row![tick(on, 15.0), snug(words(t(label), th::SMALL, 400, th::SOFT))].spacing(10).align_y(Alignment::Center)).padding([4, 6]).style(check_style).on_press(msg(!on)).into()
}
fn check_style(_: &iced::Theme, st: button::Status) -> button::Style {
    let over = matches!(st, button::Status::Hovered | button::Status::Pressed);
    th::plain_button(if over { th::HOVER } else { Color::TRANSPARENT }, Color::TRANSPARENT, th::R, th::TEXT)
}

// ------------------------------------------------------------------ space, lines, panels
pub fn sp<'a>() -> El<'a> {
    Space::new().width(Length::Fill).into()
}
/// so wide a space (0: a part with nothing in it, which still has the space on its two sides)
pub fn gap<'a>(w: f32) -> El<'a> {
    Space::new().width(Length::Fixed(w.max(0.01))).into()
}
/// a line across, 1 px
pub fn rule_in<'a>(c: Color) -> El<'a> {
    container(Space::new()).width(Length::Fill).height(1).style(move |_| container::background(c)).into()
}
/// the line under a panel's head and over its foot (#1f2125)
pub fn rule<'a>() -> El<'a> {
    rule_in(th::BAR_LINE)
}
/// .panel-head: 44 px with its line
pub fn head<'a>(items: Vec<El<'a>>) -> El<'a> {
    head_h(items, th::PANEL_HEAD_H)
}
pub fn head_h<'a>(items: Vec<El<'a>>, h: f32) -> El<'a> {
    column![container(row(items).spacing(10).align_y(Alignment::Center)).height(h - 1.0).padding([0, 14]).align_y(Alignment::Center), rule()].into()
}
/// .panel-head.wrap: 44 px at least; what has no room goes to another line
pub fn head_wrap<'a>(start: Vec<El<'a>>, end: Vec<El<'a>>, h: f32) -> El<'a> {
    let parts = start.into_iter().map(|e| (e, None)).chain([(sp(), Some(0.0))]).chain(end.into_iter().map(|e| (e, None)));
    let r = container(wrap(parts.collect(), [10.0, 10.0])).padding([6, 14]).width(Length::Fill);
    column![container(tall_at_least(h - 1.0, r)).width(Length::Fill), rule()].into()
}
/// .panel: its head (h2 and what is beside it) and its body, in a box
pub fn panel<'a>(items: Vec<El<'a>>, body: El<'a>) -> El<'a> {
    panel_of(column![head(items), body].into())
}
pub fn panel_of<'a>(all: El<'a>) -> El<'a> {
    container(all).padding(1).width(Length::Fill).height(Length::Fill).clip(true).style(th::panel).into()
}
/// a list that scrolls, its bar beside it (10 px of the width, only when there is more than fits)
pub fn scroll<'a>(content: impl Into<El<'a>>) -> scrollable::Scrollable<'a, Message> {
    scrollable(content).direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(th::SCROLL_W).scroller_width(th::SCROLLER_W).spacing(0))).style(th::scroll_bars)
}
/// a text box in the console's style: 13 px, 32.85 px tall
pub fn field<'a>(placeholder: &str, value: &str, on: fn(String) -> Message) -> text_input::TextInput<'a, Message> {
    box_input(placeholder, value, on).style(th::text_field).padding([7, 10])
}
/// the same with no box of its own (it stands in one: .search-box, .gs-box)
pub fn bare<'a>(placeholder: &str, value: &str, on: fn(String) -> Message) -> text_input::TextInput<'a, Message> {
    box_input(placeholder, value, on).style(th::bare_field).padding(0)
}
fn box_input<'a>(placeholder: &str, value: &str, on: fn(String) -> Message) -> text_input::TextInput<'a, Message> {
    let hint = t(placeholder);
    let shown = if value.is_empty() { hint.as_str() } else { value };
    let f = font_for(shown, 400);
    // (dir="auto": words typed in Arabic begin at the right; the hint stays at the left, as an empty box has no letter yet)
    let right = !value.is_empty() && starts_rtl(value);
    text_input(&hint, value)
        .on_input(on)
        .size(th::FONT_SIZE)
        .line_height(iced::widget::text::LineHeight::Relative(th::LINE_HEIGHT))
        .font(f)
        .align_x(if right { iced::alignment::Horizontal::Right } else { iced::alignment::Horizontal::Left })
}
/// textarea rows="3"
pub fn area<'a>(value: &'a text_editor::Content, placeholder: &str, on: fn(text_editor::Action) -> Message) -> El<'a> {
    let hint = t(placeholder);
    let words = value.text();
    let f = font_for(if words.trim().is_empty() { &hint } else { &words }, 400);
    text_editor(value)
        .placeholder(hint)
        .on_action(on)
        .height(70.5)
        .padding([7, 10])
        .size(th::FONT_SIZE)
        .line_height(iced::widget::text::LineHeight::Relative(th::LINE_HEIGHT))
        .font(f)
        .style(th::text_area)
        .into()
}
/// a QR code on white, w wide (.vl-qr, .pa-qr)
pub fn qr<'a>(code: &image::Handle, w: f32) -> El<'a> {
    image(code.clone()).width(w).height(w).border_radius(6.0).into()
}
/// An address's QR code as a picture, made once and shown at any size: 6 pixels a square, 2 white squares round it. (iced's
/// own QR widget keeps one drawing for a code: one shown in two places at two sizes was blank in the first.)
pub fn qr_picture(url: &str) -> Option<image::Handle> {
    const K: usize = 6;
    let code = qrcode::QrCode::new(url.as_bytes()).ok()?;
    let (n, squares) = (code.width(), code.to_colors());
    let w = (n + 4) * K;
    let mut px = vec![255u8; w * w * 4];
    for (i, _) in squares.iter().enumerate().filter(|(_, c)| **c == qrcode::Color::Dark) {
        let (x, y) = ((i % n + 2) * K, (i / n + 2) * K);
        for row in y..y + K {
            px[(row * w + x) * 4..(row * w + x + K) * 4].chunks_exact_mut(4).for_each(|p| p[..3].fill(0));
        }
    }
    Some(image::Handle::from_rgba(w as u32, w as u32, px))
}
/// the first letter of a direction in these words is Arabic (dir="auto", unicode-bidi: plaintext)
pub fn starts_rtl(s: &str) -> bool {
    s.chars().find_map(|c| if c.is_ascii_alphabetic() || ('\u{00C0}'..='\u{024F}').contains(&c) { Some(false) } else if has_arabic(&c.to_string()) && c.is_alphabetic() { Some(true) } else { None }).unwrap_or(false)
}
/// a text box this tall
pub fn field_h<'a>(placeholder: &str, value: &str, on: fn(String) -> Message, h: f32) -> text_input::TextInput<'a, Message> {
    box_input(placeholder, value, on).style(th::text_field).padding(Padding::from([(h - th::FONT_SIZE * th::LINE_HEIGHT) / 2.0, 10.0]))
}
/// .search-box, .gs-box: a box with an icon, the words typed and what else is in it, its line gold while one types
pub fn search_box<'a>(parts: Vec<El<'a>>, h: f32) -> El<'a> {
    focus_box(container(row(parts).spacing(8).align_y(Alignment::Center)).height(h).width(Length::Fill).padding([0, 11]).align_y(Alignment::Center), th::FIELD, th::LINE_2, th::GOLD, th::R)
}
/// two lines beside something (a box to tick, a number), both at the side their words begin at
pub fn two_lines<'a>(a: Para, b: Para, gap: f32) -> El<'a> {
    column![snug(a), snug(b)].spacing(gap).align_x(if is_rtl() { Alignment::End } else { Alignment::Start }).into()
}
/// a list to choose from (<select>): what is chosen, a small arrow at its end
pub fn select<'a, T: ToString + PartialEq + Clone + 'a>(opts: Vec<T>, cur: Option<T>, on: impl Fn(T) -> Message + 'a, w: impl Into<Length>, size: f32) -> El<'a> {
    let shown = cur.as_ref().map(T::to_string).unwrap_or_default();
    let w = w.into();
    // (33 px at 13 px and 31 at 12 px; 35 and 34 in the taller Arabic font)
    let pad = if is_rtl() { (if size > 12.5 { 35.0 } else { 34.0 } - size * th::LINE_HEIGHT) / 2.0 } else { 7.0 };
    let list = pick_list(opts, cur, on)
        .width(w)
        .padding(Padding { top: pad, right: 26.0, bottom: pad, left: 14.0 })
        .text_size(size)
        .text_line_height(iced::widget::text::LineHeight::Relative(th::LINE_HEIGHT))
        .text_shaping(iced::widget::text::Shaping::Advanced)
        .font(font_for(&shown, 400))
        .handle(pick_list::Handle::None)
        // (what is chosen is drawn over it by a Para: an Arabic one begins at the right)
        .style(|_, st| pick_list::Style {
            text_color: Color::TRANSPARENT,
            placeholder_color: Color::TRANSPARENT,
            handle_color: th::TEXT,
            background: th::FIELD.into(),
            border: Border { color: if matches!(st, pick_list::Status::Opened { .. }) { th::GOLD } else { th::LINE_2 }, width: 1.0, radius: th::R.into() },
        })
        .menu_style(|_| iced::widget::overlay::menu::Style {
            background: th::RAISED.into(),
            border: Border { color: th::LINE_2, width: 1.0, radius: th::R.into() },
            text_color: th::TEXT,
            selected_text_color: th::TEXT,
            selected_background: th::CHOSEN.into(),
            shadow: th::shadow(12.0, 32.0, 0.45),
        });
    let arrow = container(icon("select", 10.0, th::TEXT)).width(w).height(Length::Fill).align_x(Alignment::End).align_y(Alignment::Center).padding(Padding { right: 4.0, ..Padding::ZERO });
    let label = clamp(shown, 1, move |x| words(x, size, 400, th::TEXT).dir(Dir::Auto).width(Length::Fill));
    let label = container(label).width(w).height(Length::Fill).align_y(Alignment::Center).padding(Padding { right: 26.0, left: 14.0, ..Padding::ZERO });
    stack![list, label, arrow].width(w).into()
}
/// <kbd>: 18 px square at least
pub fn kbd<'a>(k: &str) -> El<'a> {
    // (the arrows drawn: the font's own lose half their heads at this size)
    let arrow = match k {
        "←" => Some("arrow-left"),
        "→" => Some("arrow-right"),
        "↑" => Some("arrow-up"),
        "↓" => Some("arrow-down"),
        _ => None,
    };
    if let Some(rest) = k.strip_prefix("⊞ ") {
        let k = row![icon("windows", 10.0, th::SOFT), para(rest.to_string()).font(fonts::font(fonts::PLEX, 500)).size(th::TINY).line_height(16.0 / 11.0).color(th::SOFT).width(Length::Shrink)].spacing(3).align_y(Alignment::Center);
        return container(k).height(18).padding(Padding::from([1.0, 5.0])).style(|_| th::boxed(th::PANEL_2, th::LINE_2, 3.0)).into();
    }
    let k: El = match arrow {
        Some(a) => container(icon(a, 10.0, th::SOFT)).height(16).align_y(Alignment::Center).into(),
        None => para(k.to_string()).font(fonts::font(fonts::PLEX, 500)).size(th::TINY).line_height(16.0 / 11.0).color(th::SOFT).width(Length::Shrink).into(),
    };
    container(at_least(8.0, k)).height(18).padding(Padding::from([1.0, 5.0])).style(|_| th::boxed(th::PANEL_2, th::LINE_2, 3.0)).into()
}
/// a dimmed count beside a title (.dim)
pub fn dim<'a>(s: impl Into<String>) -> El<'a> {
    raw(s).color(th::MUTED).into()
}
/// a folding part's own line (<summary>): the browser's small triangle, then its words (an Arabic line begins at the right);
/// ink: at rest, and under the mouse
pub fn summary<'a>(s: &str, open: bool, size: f32, w: u16, (ink, over): (Color, Color), on: Message) -> El<'a> {
    let (said, back) = (t(s), is_rtl() && starts_rtl(&t(s)));
    let one = |c: Color, on: Message| -> El<'a> {
        let mark = container(icon(if open { "open" } else if back { "closed-back" } else { "closed" }, size * 0.7, c)).padding(Padding { top: size * 0.36, ..Padding::ZERO });
        let mut r: Vec<El<'a>> = vec![mark.into(), words(said.clone(), size, w, c).width(Length::Fill).into()];
        if back {
            r.reverse();
        }
        button(row(r).spacing(size * 0.4)).width(Length::Fill).padding(0).style(|_, _| button::Style::default()).on_press(on).into()
    };
    hover(one(ink, on.clone()), one(over, on))
}
/// a small square or bar of colour
pub fn dot<'a>(c: Color, w: f32, h: f32, r: f32) -> El<'a> {
    container(Space::new()).width(w).height(h).style(move |_| th::boxed(c, Color::TRANSPARENT, r)).into()
}
/// a box with a 4 px coloured start (border-left: 4px solid) and a 1 px line round the rest
pub fn started<'a>(body: El<'a>, pad: Padding, line: Color, edge: Color, bg: Color, tone: Tone) -> El<'a> {
    crate::widgets::started_box(body, pad, (tone.c(bg), tone.c(th::over(line, bg)), tone.c(edge)), th::RADIUS)
}
/// a small label over a picture (On screen, a video's length)
pub fn chip<'a>(s: &str, w: u16, ink: Color, bg: Color, pad: [f32; 2]) -> El<'a> {
    container(words(t(s), th::TINY, w, ink)).padding(Padding::from(pad)).style(move |_| th::boxed(bg, Color::TRANSPARENT, 3.0)).into()
}

/// equal columns (CSS grid repeat(n, 1fr))
pub fn grid_n<'a>(items: Vec<El<'a>>, n: usize, gap: f32) -> El<'a> {
    let mut col = column![].spacing(gap);
    let mut it = items.into_iter().peekable();
    while it.peek().is_some() {
        let mut r = row![].spacing(gap);
        for _ in 0..n {
            r = r.push(match it.next() {
                Some(e) => container(e).width(Length::FillPortion(1)),
                None => container(Space::new()).width(Length::FillPortion(1)),
            });
        }
        col = col.push(r);
    }
    col.into()
}
// ------------------------------------------------------------------ pictures
/// a video's picture filling its place (object-fit: cover), black until it is there
pub fn thumb<'a>(h: Option<&image::Handle>, w: f32, ht: f32, r: f32, tone: Tone) -> El<'a> {
    let black = tone.c(Color::BLACK);
    match h {
        Some(h) => image(h.clone()).width(w).height(ht).content_fit(ContentFit::Cover).border_radius(r).opacity(tone.k).into(),
        None => container(Space::new()).width(w).height(ht).style(move |_| th::boxed(black, Color::TRANSPARENT, r)).into(),
    }
}
/// .so-mini: a song's slide as the display would show it, small (112 × 63: the display's own dark background, the
/// slide's lines in the middle in Naskh)
pub fn mini_slide<'a>(lines: &[String], tone: Tone) -> El<'a> {
    let ink = tone.c(Color::from_rgb8(0xf4, 0xf1, 0xea));
    let text = para(lines.join("\n")).font(ar_font(400)).size(9.0).line_height(1.5).color(ink).align(Align::Center).width(Length::Fill);
    let back = image(mini_back()).width(MINI.0).height(MINI.1).border_radius(3.0).opacity(tone.k);
    let over = container(text).width(MINI.0).height(MINI.1).padding(4).align_y(Alignment::Center).clip(true);
    stack![back, over].width(MINI.0).height(MINI.1).into()
}
pub const MINI: (f32, f32) = (112.0, 63.0);
/// radial-gradient(ellipse at 50% 30%, #1d2230 0%, #0b0d12 70%), drawn once
fn mini_back() -> image::Handle {
    static G: OnceLock<image::Handle> = OnceLock::new();
    G.get_or_init(|| {
        let (w, h) = (224u32, 126u32);
        let (a, b) = ([29.0f32, 34.0, 48.0], [11.0f32, 13.0, 18.0]);
        // (farthest-corner: the ellipse has the sides' proportions and goes through the far corner)
        let (rx, ry) = (0.5 * 2f32.sqrt(), 0.7 * 2f32.sqrt());
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let (u, v) = ((x as f32 + 0.5) / w as f32 - 0.5, (y as f32 + 0.5) / h as f32 - 0.3);
                let k = (((u / rx).powi(2) + (v / ry).powi(2)).sqrt() / 0.7).min(1.0);
                px.extend((0..3).map(|i| (a[i] + (b[i] - a[i]) * k).round() as u8));
                px.push(255);
            }
        }
        image::Handle::from_rgba(w, h, px)
    })
    .clone()
}

/// every icon's name (for the test that looks at each)
pub fn icon_names() -> impl Iterator<Item = &'static str> {
    ICONS.iter().map(|x| x.0)
}
/// The icons of the page (index.html's <symbol>s), stroked at 1.8 as .ic is; tinted with the colour asked.
pub fn icon<'a>(name: &str, size: f32, color: Color) -> El<'a> {
    thread_local! {
        /// each icon at each size, made once
        static MADE: RefCell<HashMap<(String, u32), svg::Handle>> = RefCell::new(HashMap::new());
    }
    let handle = MADE.with(|m| m.borrow_mut().entry((name.to_string(), size.to_bits())).or_insert_with(|| {
        let body = ICONS.iter().find(|x| x.0 == name).map_or("", |x| x.1);
        let (n, w) = (if name == "tick" { 15.0 } else { 24.0 }, Icon::boxed(size).0);
        svg::Handle::from_memory(format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{}\" width=\"{w}\" height=\"{w}\" fill=\"none\" stroke=\"#ffffff\" stroke-width=\"1.8\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{body}</svg>",
            Icon::view_box(n, size)
        ).into_bytes())
    }).clone());
    Icon { handle, size, color }.into()
}
const ICONS: &[(&str, &str)] = &[
    ("live", r#"<path d="M22 12h-4l-3 9L9 3l-3 9H2"/>"#),
    ("book", r#"<path d="M2 4h6a4 4 0 0 1 4 4v13a3 3 0 0 0-3-3H2z"/><path d="M22 4h-6a4 4 0 0 0-4 4v13a3 3 0 0 1 3-3h7z"/>"#),
    ("music", r#"<path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>"#),
    ("image", r#"<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.1-3.1a2 2 0 0 0-2.8 0L6 21"/>"#),
    // (a presentation on its stand: 26 Dec 2026)
    ("slides", r#"<path d="M2 3h20M21 3v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V3M7 21l5-5 5 5"/>"#),
    ("list", r#"<path d="M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01"/>"#),
    ("clock", r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>"#),
    ("mic", r#"<rect x="9" y="2" width="6" height="12" rx="3"/><path d="M19 10v1a7 7 0 0 1-14 0v-1M12 18v4"/>"#),
    ("zap", r#"<path d="M13 2 3 14h9l-1 8 10-12h-9z"/>"#),
    ("hold", r#"<circle cx="12" cy="12" r="9"/><path d="M10 15V9M14 15V9"/>"#),
    // (the corners of a screen, out and in: 23 Dec 2026)
    ("full", r#"<path d="M8 3H5a2 2 0 0 0-2 2v3M16 3h3a2 2 0 0 1 2 2v3M8 21H5a2 2 0 0 1-2-2v-3M16 21h3a2 2 0 0 0 2-2v-3"/>"#),
    ("unfull", r#"<path d="M8 3v3a2 2 0 0 1-2 2H3M16 3v3a2 2 0 0 0 2 2h3M8 21v-3a2 2 0 0 0-2-2H3M16 21v-3a2 2 0 0 1 2-2h3"/>"#),
    ("monitor", r#"<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8M12 17v4"/>"#),
    ("sliders", r#"<path d="M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6"/>"#),
    ("down", r#"<path d="m6 9 6 6 6-6"/>"#),
    ("search", r#"<circle cx="11" cy="11" r="7"/><path d="m21 21-4.3-4.3"/>"#),
    ("keyboard", r#"<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>"#),
    ("left", r#"<path d="m15 18-6-6 6-6"/>"#),
    ("right", r#"<path d="m9 18 6-6-6-6"/>"#),
    ("back", r#"<path d="M9 14 4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/>"#),
    ("x", r#"<path d="M18 6 6 18M6 6l12 12"/>"#),
    ("rotate", r#"<path d="M21 12a9 9 0 1 1-3-6.7L21 8"/><path d="M21 3v5h-5"/>"#),
    ("crop", r#"<path d="M6 2v14a2 2 0 0 0 2 2h14"/><path d="M18 22V8a2 2 0 0 0-2-2H2"/>"#),
    ("trash", r#"<path d="M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/>"#),
    ("message", r#"<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>"#),
    ("link", r#"<path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7"/><path d="M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7"/>"#),
    ("upload", r#"<path d="M12 15V3M7 8l5-5 5 5M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4"/>"#),
    ("download", r#"<path d="M12 3v12M7 10l5 5 5-5M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4"/>"#),
    ("plus", r#"<path d="M12 5v14M5 12h14"/>"#),
    ("minus", r#"<path d="M5 12h14"/>"#),
    ("external", r#"<path d="M15 3h6v6M10 14 21 3M21 14v7H3V3h7"/>"#),
    ("restart", r#"<path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><path d="M3 3v5h5"/>"#),
    ("volume", r#"<path d="M11 5 6 9H2v6h4l5 4z"/><path d="M15.5 8.5a5 5 0 0 1 0 7M19 5a10 10 0 0 1 0 14"/>"#),
    ("lyrics", r#"<path d="M4 6h16M4 10h16M4 14h10M4 18h7"/><circle cx="18" cy="17" r="2.5"/><path d="M20.5 17V10"/>"#),
    ("video", r#"<rect x="2" y="5" width="20" height="14" rx="2"/><path d="m10 9 5 3-5 3z"/>"#),
    ("up", r#"<path d="m18 15-6-6-6 6"/>"#),
    ("file", r#"<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6M10 12l5 3-5 3z"/>"#),
    ("play", r#"<path d="m8 5 11 7-11 7z"/>"#),
    ("cast", r#"<path d="M2 8V6a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-6"/><path d="M2 12a9 9 0 0 1 8 8M2 16a5 5 0 0 1 4 4M2 20h.01"/>"#),
    ("phone", r#"<rect x="6" y="2" width="12" height="20" rx="2"/><path d="M11 18h2"/>"#),
    // (the "Quit?" question; ▶ filled, over a video's picture; a select's arrow)
    ("power", r#"<g stroke-width="2"><path d="M12 3v8"/><path d="M18.4 6.6a9 9 0 1 1-12.8 0"/></g>"#),
    ("playing", r##"<path stroke="none" fill="#ffffff" d="m8 5 11 7-11 7z"/>"##),
    // (the browser's mark in a ticked box, 15 px)
    ("tick", r##"<path stroke="none" fill="#ffffff" d="M2 8.25 4 6.75 6 8.6 11.25 2 13 3.75 6.25 12.25z"/>"##),
    // (a key's own signs)
    ("windows", r#"<path stroke-width="2.2" stroke-linejoin="miter" d="M2 2h20v20H2zM12 2v20M2 12h20"/>"#),
    ("arrow-left", r#"<path stroke-width="2.6" stroke-linecap="butt" stroke-linejoin="miter" d="M23 12H3M9 6l-6 6 6 6"/>"#),
    ("arrow-right", r#"<path stroke-width="2.6" stroke-linecap="butt" stroke-linejoin="miter" d="M1 12h20M15 6l6 6-6 6"/>"#),
    ("arrow-up", r#"<path stroke-width="2.6" stroke-linecap="butt" stroke-linejoin="miter" d="M12 23V3M6 9l6-6 6 6"/>"#),
    ("arrow-down", r#"<path stroke-width="2.6" stroke-linecap="butt" stroke-linejoin="miter" d="M12 1v20M6 15l6 6 6-6"/>"#),
    // (a sign that is a colour picture in the fonts: ⚠)
    ("warn", r#"<path stroke-width="2" d="M12 3 2 21h20z"/><path stroke-width="2.2" d="M12 10v5M12 18v.01"/>"#),
    ("play-sign", r##"<path stroke="none" fill="#ffffff" d="M3 1 23 12 3 23z"/>"##),
    ("paused", r##"<path stroke="none" fill="#ffffff" d="M5 4h5v16H5zM14 4h5v16h-5z"/>"##),
    // (the Sounds tab: a playing one is stopped; one that goes over and over)
    ("stop", r##"<path stroke="none" fill="#ffffff" d="M6 6h12v12H6z"/>"##),
    ("pencil", r#"<path d="M16.500 3.500a2.100 2.100 0 0 1 3 3L7 19l-4 1 1-4z"/>"#),
    ("repeat", r#"<path d="m17 2 4 4-4 4M3 11V9a3 3 0 0 1 3-3h15M7 22l-4-4 4-4M21 13v2a3 3 0 0 1-3 3H3"/>"#),
    ("closed", r##"<path stroke="none" fill="#ffffff" d="M4 1 21 12 4 23z"/>"##),
    ("closed-back", r##"<path stroke="none" fill="#ffffff" d="M20 1 3 12 20 23z"/>"##),
    ("open", r##"<path stroke="none" fill="#ffffff" d="M1 4h22L12 21z"/>"##),
    ("select", r#"<path stroke-width="4.4" stroke-linecap="butt" stroke-linejoin="miter" d="m2.5 7 9.5 9.5L21.500 7"/>"#),
];

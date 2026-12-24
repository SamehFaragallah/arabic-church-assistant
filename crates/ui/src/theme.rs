//! The console's look (public/styles.css): flat and quiet, dark greys, one accent (the gold of the projector's
//! reference), corners of 4-6 px. The old app has only this dark look. Colours, sizes and the iced styles of the basic
//! pieces; no screens.
use iced::widget::{button, container, scrollable, slider, text_editor, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector, border};

const fn rgb(h: u32) -> Color {
    Color { r: ((h >> 16) & 255) as f32 / 255.0, g: ((h >> 8) & 255) as f32 / 255.0, b: (h & 255) as f32 / 255.0, a: 1.0 }
}
const fn rgba(h: u32, a: f32) -> Color {
    Color { a, ..rgb(h) }
}

// :root of styles.css
pub const BG: Color = rgb(0x0d0e10);
pub const BAR: Color = rgb(0x111215);
pub const PANEL: Color = rgb(0x141518);
pub const PANEL_2: Color = rgb(0x1b1d21);
pub const RAISED: Color = rgb(0x17191c);
pub const HOVER: Color = rgb(0x202328);
pub const LINE: Color = rgb(0x24272c);
pub const LINE_2: Color = rgb(0x2e3238);
pub const TEXT: Color = rgb(0xe8eaed);
pub const SOFT: Color = rgb(0xc9cdd2);
pub const MUTED: Color = rgb(0x9aa0a9);
pub const GOLD: Color = rgb(0xd9b26a);
pub const GOLD_HOVER: Color = rgb(0xe3bf7c);
pub const GOLD_SOFT: Color = rgba(0xd9b26a, 0.1);
pub const GOLD_LINE: Color = rgba(0xd9b26a, 0.42);
pub const ON_GOLD: Color = rgb(0x1a1408);
pub const RED: Color = rgb(0xe5484d);
pub const RED_TEXT: Color = rgb(0xf08a8d);
pub const RED_LINE: Color = rgb(0x4a2a2d);
pub const RED_SOFT: Color = rgba(0xe5484d, 0.1);
pub const GREEN: Color = rgb(0x3fb27f);
pub const BLUE: Color = rgb(0x7ea6e0);
pub const CORAL: Color = rgb(0xe0896b);
/// a card that stayed a card (did not go up by itself)
pub const ORANGE: Color = rgb(0xe8953a);
/// songs: badge, card border, chorus
pub const TEAL: Color = rgb(0x5fb3a1);
/// the panels' own border and the bars' bottom line
pub const PANEL_LINE: Color = rgb(0x212328);
pub const BAR_LINE: Color = rgb(0x1f2125);
/// text fields
pub const FIELD: Color = rgb(0x0f1012);
pub const STRONG: Color = rgb(0x23262b);
pub const STRONG_LINE: Color = rgb(0x3a3d43);
pub const CHOSEN: Color = rgb(0x2a2d33);

/// --radius, --r
pub const RADIUS: f32 = 6.0;
pub const R: f32 = 4.0;
/// body font size and line height (13px/1.45)
pub const FONT_SIZE: f32 = 13.0;
pub const SMALL: f32 = 12.0;
pub const TINY: f32 = 11.0;
pub const LINE_HEIGHT: f32 = 1.45;
/// .btn height and side padding; .btn-small
pub const BTN_H: f32 = 32.0;
pub const BTN_PAD: f32 = 12.0;
pub const BTN_SMALL_H: f32 = 28.0;
pub const BTN_SMALL_PAD: f32 = 10.0;
/// gaps: .btnrow 8, .view 12, card padding 12 x 14
pub const GAP: f32 = 8.0;
pub const GAP_L: f32 = 12.0;
pub const CARD_PAD: [f32; 2] = [12.0, 14.0];
/// .rail width, .rail-item size, the screen column's width, .top's height, .panel-head's height
pub const RAIL_W: f32 = 68.0;
pub const RAIL_ITEM: [f32; 2] = [56.0, 54.0];
pub const SCREEN_COL_W: f32 = 404.0;
pub const TOP_H: f32 = 48.0;
pub const PANEL_HEAD_H: f32 = 44.0;

fn b(color: Color, width: f32, radius: f32) -> Border {
    Border { color, width, radius: radius.into() }
}

/// The iced theme the console runs in (its palette from the colours above).
pub fn theme() -> Theme {
    Theme::custom(
        "Arabic Church Assistant".to_string(),
        iced::theme::Palette { background: BG, text: TEXT, primary: GOLD, success: GREEN, warning: ORANGE, danger: RED },
    )
}

/// How strongly a part is seen (CSS `opacity`): each of its colours mixed with what is behind the part, which draws no
/// see-through layer. A part in a part: `fade` on the outer one's tone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    pub k: f32,
    add: [f32; 3],
}
impl Tone {
    pub const FULL: Tone = Tone { k: 1.0, add: [0.0; 3] };
    /// a part seen with `opacity: k` over `back`, inside a part seen with this tone
    pub fn fade(self, k: f32, back: Color) -> Tone {
        let m = |add: f32, b: f32| self.k * (1.0 - k) * b + add;
        Tone { k: self.k * k, add: [m(self.add[0], back.r), m(self.add[1], back.g), m(self.add[2], back.b)] }
    }
    pub fn c(self, c: Color) -> Color {
        let m = |x: f32, add: f32| (self.k * x + add).clamp(0.0, 1.0);
        Color { r: m(c.r, self.add[0]), g: m(c.g, self.add[1]), b: m(c.b, self.add[2]), a: c.a }
    }
}

/// .btn and its kinds
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Btn {
    Normal,
    Ghost,
    Primary,
    Strong,
    Danger,
    /// a ghost button that is on (.btn-never.on): gold words and line
    GhostOn,
    /// .btn-quit
    Quit,
}
impl Btn {
    /// the colour of its words and its icon
    pub fn ink(self) -> Color {
        match self {
            Btn::Normal | Btn::Strong => TEXT,
            Btn::Ghost => SOFT,
            Btn::Primary => ON_GOLD,
            Btn::Danger => RED_TEXT,
            Btn::GhostOn => GOLD,
            Btn::Quit => Color::WHITE,
        }
    }
    /// font-weight
    pub fn weight(self) -> u16 {
        if matches!(self, Btn::Primary | Btn::Strong | Btn::Quit) { 600 } else { 500 }
    }
}

/// .btn:disabled { opacity: .45 }, .listen:disabled { opacity: .5 }
pub const OFF: f32 = 0.45;

pub fn btn(kind: Btn, tone: Tone) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let clear = Color::TRANSPARENT;
        let (bg, line) = match kind {
            Btn::Normal => (if hover { HOVER } else { RAISED }, LINE_2),
            Btn::Ghost => (if hover { PANEL_2 } else { clear }, clear),
            Btn::GhostOn => (if hover { PANEL_2 } else { clear }, GOLD_LINE),
            Btn::Primary => (if hover { GOLD_HOVER } else { GOLD }, GOLD),
            Btn::Strong => (if hover { HOVER } else { STRONG }, STRONG_LINE),
            Btn::Danger => (if hover { RED_SOFT } else { clear }, RED_LINE),
            Btn::Quit => (if hover { rgb(0xd63c41) } else { RED }, RED),
        };
        plain_button(tone.c(bg), tone.c(line), R, tone.c(kind.ink()))
    }
}

/// a see-through colour lying on another (a browser draws a box's line over the box's own fill, iced in its place)
pub fn over(top: Color, under: Color) -> Color {
    let a = top.a + under.a * (1.0 - top.a);
    let m = |t: f32, u: f32| if a > 0.0 { (t * top.a + u * under.a * (1.0 - top.a)) / a } else { 0.0 };
    Color { r: m(top.r, under.r), g: m(top.g, under.g), b: m(top.b, under.b), a }
}
/// a box's line: none, or 1 px over its fill
fn line_on(bg: Color, line: Color, radius: impl Into<border::Radius>) -> Border {
    if line.a > 0.0 { Border { color: over(line, bg), width: 1.0, radius: radius.into() } } else { Border { color: line, width: 0.0, radius: radius.into() } }
}

/// a button's look from its colours
pub fn plain_button(bg: Color, line: Color, radius: f32, ink: Color) -> button::Style {
    button::Style { background: (bg.a > 0.0).then_some(Background::Color(bg)), text_color: ink, border: line_on(bg, line, radius), ..Default::default() }
}

/// .tb: the top bar's buttons (open: its menu is; Hold on: .hold:has(:checked))
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tb {
    Normal,
    Open,
    /// Hold's own look (no fill), and with Hold on
    Hold(bool),
    /// the listening button while it listens
    Listening,
}
pub fn tb(kind: Tb, tone: Tone) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (bg, line, ink) = match kind {
            Tb::Normal => (if hover { HOVER } else { RAISED }, LINE_2, TEXT),
            Tb::Open => (if hover { HOVER } else { RAISED }, GOLD_LINE, TEXT),
            Tb::Hold(false) => (if hover { HOVER } else { Color::TRANSPARENT }, LINE_2, SOFT),
            Tb::Hold(true) => (RED_SOFT, RED_LINE, RED_TEXT),
            Tb::Listening => (rgb(0x1e1517), RED_LINE, LISTENING),
        };
        plain_button(tone.c(bg), tone.c(line), R, tone.c(ink))
    }
}
/// the listening button's words while it listens
pub const LISTENING: Color = rgb(0xf3d5d6);

/// .rail-item (the console's tabs down the left)
pub fn tab(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (bg, ink) = if on { (rgb(0x1c1e22), TEXT) } else if hover { (rgb(0x18191d), SOFT) } else { (Color::TRANSPARENT, MUTED) };
        plain_button(bg, Color::TRANSPARENT, R, ink)
    }
}

/// .panel
pub fn panel(_: &Theme) -> container::Style {
    boxed(PANEL, PANEL_LINE, RADIUS)
}
/// a box: its fill, its 1 px line, its corners
pub fn boxed(bg: Color, line: Color, radius: impl Into<border::Radius>) -> container::Style {
    container::Style {
        background: (bg.a > 0.0).then_some(Background::Color(bg)),
        border: line_on(bg, line, radius),
        text_color: Some(TEXT),
        ..Default::default()
    }
}

/// .menu, .peek, .gs-drop: over the rest, with a soft shadow under it
pub fn floating(bg: Color, line: Color, radius: f32, shadow: Shadow) -> container::Style {
    container::Style { shadow, ..boxed(bg, line, radius) }
}
/// box-shadow: 0 <down>px <blur>px rgba(0, 0, 0, <a>)
pub fn shadow(down: f32, blur: f32, a: f32) -> Shadow {
    Shadow { color: rgba(0, a), offset: Vector::new(0.0, down), blur_radius: blur }
}

/// .badge's square by kind (reference, quote, video, song, the rest)
pub fn badge_color(kind: &str) -> Color {
    match kind {
        "reference" | "manual" => GOLD,
        "context" | "next" | "prev" | "read" | "plan" | "phrase" => rgb(0x8b93a0),
        "quote" => BLUE,
        "video" => CORAL,
        "song" => TEAL,
        _ => MUTED,
    }
}

/// .banner (red) and .banner.info (gold)
pub fn banner(info: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| if info { boxed(GOLD_SOFT, GOLD_LINE, R) } else { boxed(RED_SOFT, rgba(0xe5484d, 0.38), R) }
}

/// input, select, textarea
pub fn text_field(_: &Theme, status: text_input::Status) -> text_input::Style {
    let focused = matches!(status, text_input::Status::Focused { .. });
    text_input::Style {
        background: Background::Color(FIELD),
        border: b(if focused { GOLD } else { LINE_2 }, 1.0, R),
        icon: MUTED,
        placeholder: PLACEHOLDER,
        value: if status == text_input::Status::Disabled { MUTED } else { TEXT },
        selection: SELECTION,
    }
}
/// an input in a box that has the line itself (.search-box input, .gs-box input)
pub fn bare_field(_: &Theme, status: text_input::Status) -> text_input::Style {
    let mut s = text_field(&Theme::Dark, status);
    (s.background, s.border) = (Background::Color(Color::TRANSPARENT), b(Color::TRANSPARENT, 0.0, 0.0));
    s
}
pub fn text_area(_: &Theme, status: text_editor::Status) -> text_editor::Style {
    let focused = matches!(status, text_editor::Status::Focused { .. });
    text_editor::Style { background: Background::Color(FIELD), border: b(if focused { GOLD } else { LINE_2 }, 1.0, R), placeholder: PLACEHOLDER, value: TEXT, selection: SELECTION }
}
/// the browser's own colour for a field's hint
pub const PLACEHOLDER: Color = rgb(0x757575);
const SELECTION: Color = rgba(0xd9b26a, 0.35);

/// input[type=range] with accent-color: gold up to the thumb, in the browser's own grey track (8 px, 1 px line)
pub fn range_in(accent: Color, tone: Tone) -> impl Fn(&Theme, slider::Status) -> slider::Style {
    move |_, _| slider::Style {
        rail: slider::Rail {
            backgrounds: (Background::Color(tone.c(accent)), Background::Color(tone.c(rgb(0x3b3b3b)))),
            width: 8.0,
            border: b(tone.c(rgb(0x858585)), 1.0, 4.0),
        },
        handle: slider::Handle { shape: slider::HandleShape::Circle { radius: 8.0 }, background: Background::Color(tone.c(accent)), border_width: 0.0, border_color: Color::TRANSPARENT },
    }
}

/// input[type=checkbox] with accent-color: gold with the browser's own dark tick, white with a grey line when off
pub fn tick_box(on: bool) -> container::Style {
    if on { boxed(GOLD, Color::TRANSPARENT, 2.0) } else { boxed(Color::WHITE, rgb(0x767676), 2.5) }
}
pub const TICK: Color = rgb(0x3b3b3b);

/// ::-webkit-scrollbar: 10 px, a thumb of white at 13 % (22 % hovered, 30 % dragged), no track
pub fn scroll_bars(_: &Theme, status: scrollable::Status) -> scrollable::Style {
    let a = match status {
        scrollable::Status::Active { .. } => 0.13,
        scrollable::Status::Hovered { .. } => 0.22,
        scrollable::Status::Dragged { .. } => 0.3,
    };
    let rail = scrollable::Rail {
        background: None,
        border: b(Color::TRANSPARENT, 0.0, 0.0),
        scroller: scrollable::Scroller { background: Background::Color(Color { a, ..Color::WHITE }), border: b(Color::TRANSPARENT, 0.0, 8.0) },
    };
    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
        auto_scroll: scrollable::AutoScroll {
            background: Background::Color(PANEL_2),
            border: b(LINE_2, 1.0, R),
            shadow: Shadow { color: rgba(0, 0.4), offset: Vector::new(0.0, 2.0), blur_radius: 6.0 },
            icon: TEXT,
        },
    }
}

/// The scroll bar's width (10 px with a 2 px clear border round the thumb).
pub const SCROLL_W: f32 = 10.0;
pub const SCROLLER_W: f32 = 6.0;

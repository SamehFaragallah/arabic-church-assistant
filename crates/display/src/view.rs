//! The display as iced widgets, and the change from one slide to the next (Settings → Between verses).
use crate::layout::{self, DARK, Plan, rgb};
use crate::state::DisplayState;
use crate::widgets::{self, Picture, Place};
use aca_ui::fonts::{self, font};
use aca_ui::{Align, Dir, Para, Span};
use iced::widget::{Space, column, container, row, stack};
use iced::{Background, Border, Color, Element, Font, Length, Padding, Shadow, Vector, alignment};
use std::time::{Duration, Instant};

/// How the slide is drawn at this moment of a change: its opacity and how far it is moved (px).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anim {
    pub opacity: f32,
    pub dx: f32,
    pub dy: f32,
    /// the zoom change: how large the slide is drawn (1: as it is)
    pub scale: f32,
}
impl Default for Anim {
    fn default() -> Self {
        Anim { opacity: 1.0, dx: 0.0, dy: 0.0, scale: 1.0 }
    }
}

fn solid<'a, M: 'a>(c: Color) -> Element<'a, M> {
    container(Space::new()).width(Length::Fill).height(Length::Fill).style(move |_| container::background(c)).into()
}

fn background<'a, M: 'a>(st: &DisplayState) -> Element<'a, M> {
    // (Tasbe7na's look: plain black or white)
    let plain = st.settings.tasbe7na() && !st.settings.lower();
    match st.settings.background() {
        "dark" if plain => solid(Color::BLACK),
        "light" if plain => solid(Color::WHITE),
        "black" => solid(Color::BLACK),
        "light" => solid(rgb(0xf7f3ea)),
        "transparent" => solid(Color::TRANSPARENT),
        "green" => solid(rgb(0x00b140)),
        _ => Picture::ground().into(),
    }
}

/// The display for `plan` (made by `layout::plan` for this state and window size) in a window `w` x `h`.
pub fn view<'a, M: 'a>(st: &DisplayState, plan: &Plan, w: f32, h: f32, anim: Anim) -> Element<'a, M> {
    let (vh, vw) = (h / 100.0, w / 100.0);
    let content: Element<'a, M> = match plan {
        Plan::Nothing => Space::new().into(),
        Plan::Black => solid(Color::BLACK),
        Plan::Picture { path, zoom, x, y, turn } => {
            let pic: Element<'a, M> = match path.as_deref().and_then(|p| widgets::load_picture(p, *turn, st.preview)) {
                Some((hd, iw, ih)) => Picture::new(hd, iw, ih, Place::Zoom { zoom: *zoom, x: *x, y: *y }).still(st.still).into(),
                None => Space::new().into(),
            };
            stack![solid(Color::BLACK), pic].into()
        }
        Plan::Link { kind, url, lower } => link(st, kind, url, *lower, w, h),
        Plan::Slide { blocks, lower, fit, corner, .. } => {
            let mut col = column![].align_x(if *lower { alignment::Horizontal::Right } else { alignment::Horizontal::Center });
            for b in blocks {
                if b.top > 0.0 {
                    col = col.push(Space::new().height(b.top));
                }
                let words = |p: &Para| p.clone().width(Length::Fixed(b.width)).opacity(anim.opacity);
                col = match &b.over {
                    Some((over, right)) => col.push(widgets::Twice::new(words(&b.para), words(over), *right)),
                    None => col.push(words(&b.para)),
                };
            }
            if *lower {
                // (18 px and 3 px in the page, on a 1080p screen: the same part of any screen, at any scaling)
                let (round, line) = (18.0 / 10.8 * vh, 3.0 / 10.8 * vh);
                let c = layout::colors(st);
                let light = st.settings.background() == "light";
                let bg = if light { Color::from_rgba8(255, 255, 255, 0.92 * anim.opacity) } else { Color::from_rgba8(10, 12, 18, 0.86 * anim.opacity) };
                let rule = container(Space::new()).width(Length::Fill).height(line).style(move |_| container::Style {
                    background: Some(Background::Color(Color { a: anim.opacity, ..c.label })),
                    border: Border { radius: iced::border::Radius { top_left: round, top_right: round, bottom_right: 0.0, bottom_left: 0.0 }, ..Border::default() },
                    ..Default::default()
                });
                let card = container(column![rule, container(col).padding([2.6 * vh, 3.0 * vw])]).width(Length::Fill).style(move |_| container::Style {
                    background: Some(Background::Color(bg)),
                    border: Border { radius: round.into(), ..Border::default() },
                    ..Default::default()
                });
                container(card)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_y(alignment::Vertical::Bottom)
                    .padding(Padding { top: 0.0, right: 4.0 * vw, bottom: 5.0 * vh, left: 4.0 * vw })
                    .into()
            } else {
                // (each block has a width of its own, narrower than this: `layout::fit`)
                let (top, bottom) = if fit.en_lines > 0 { (layout::FREE_OVER * vh, layout::FREE_UNDER * vh) } else { (0.0, 0.0) };
                let slide = container(col).width(Length::Fill).height(Length::Fill).center(Length::Fill).padding(Padding { top, bottom, ..Padding::ZERO });
                match corner {
                    None => slide.into(),
                    Some((b, left)) => {
                        let words = |p: &Para| p.clone().width(Length::Fixed(b.width)).opacity(anim.opacity);
                        let small: Element<'a, M> = match &b.over {
                            Some((over, right)) => widgets::Twice::new(words(&b.para), words(over), *right).into(),
                            None => words(&b.para).into(),
                        };
                        stack![slide, container(small).padding(Padding { left: *left, ..Padding::ZERO })].into()
                    }
                }
            }
        }
    };
    let content = if anim == (Anim { opacity: anim.opacity, ..Anim::default() }) { content } else { crate::scale::Moved::new(content, anim.scale, Vector::new(anim.dx, anim.dy)).into() };
    // a page's preview (the console's On screen, ?obs=1&embed=1): a video shows its picture and title, not black. (A
    // display under 640 px across is taken for a preview too: the projector's window is never that small, and the
    // video's web view covers it there anyway.)
    let content = match (plan, &st.screen) {
        (Plan::Black, Some(crate::state::Screen::Video { title, .. })) if st.preview || w < 640.0 => video_card(st, title, w, h),
        _ => content,
    };
    // (a picture and a video's black cover all of it: no ground is drawn under them)
    if matches!(plan, Plan::Picture { .. } | Plan::Black) {
        return container(content).width(Length::Fixed(w)).height(Length::Fixed(h)).into();
    }
    stack![background(st), content].width(Length::Fixed(w)).height(Length::Fixed(h)).into()
}

/// display.html's `.video.thumb` (a preview that does not play the video): the video's picture filling the box (when
/// it was given: `DisplayState::video_picture`), and at its foot, over a dark gradient, its title and "▶ Playing on the
/// display".
fn video_card<'a, M: 'a>(st: &DisplayState, title: &str, w: f32, h: f32) -> Element<'a, M> {
    let vh = h / 100.0;
    let pic: Element<'a, M> = match &st.video_picture {
        Some((hd, iw, ih)) => widgets::Picture::new(hd.clone(), *iw, *ih, Place::Cover).into(),
        None => Space::new().into(),
    };
    let cap = column![
        Para::rich(vec![Span::new(title.to_string())]).font(font(fonts::PLEX_ARABIC, 600)).size(3.2 * vh).line_height(1.4).color(Color::WHITE).dir(Dir::Rtl).align(Align::Right).width(Length::Fill),
        // (the sign from the system's signs: left to itself the library takes the blue one of its emoji)
        Para::rich(vec![Span::new("▶").font(Font { family: iced::font::Family::Name("Segoe UI Symbol"), ..Font::DEFAULT }), Span::new(" Playing on the display")]).font(font(fonts::PLEX, 400)).size(2.2 * vh).color(Color { a: 0.8, ..Color::WHITE }).dir(Dir::Ltr).align(Align::Left).width(Length::Fill),
    ];
    let foot = container(cap).width(Length::Fill).padding([4.0 * vh, 5.0 * w / 100.0]).style(|_| container::Style {
        background: Some(Background::Gradient(iced::Gradient::Linear(
            iced::gradient::Linear::new(0.0).add_stop(0.0, Color::from_rgba8(0, 0, 0, 0.85)).add_stop(1.0, Color::TRANSPARENT),
        ))),
        ..container::Style::default()
    });
    stack![solid(Color::BLACK), pic, container(foot).width(Length::Fill).height(Length::Fill).align_y(alignment::Vertical::Bottom)].into()
}

/// A display link (8 Dec 2026): a big QR code that anyone in church can scan, and what it opens.
fn link<'a, M: 'a>(st: &DisplayState, kind: &str, url: &str, lower: bool, w: f32, h: f32) -> Element<'a, M> {
    // (the same words as web/display.html's)
    let [ar, en, sub] = match kind {
        "pictures" => ["امسح الرمز بكاميرا موبايلك وشاركنا صورك", "Scan with your phone\u{2019}s camera to add photos", "Choose them from your photo library"],
        "pictures-seen" => ["امسح الرمز بكاميرا موبايلك وشاركنا صورك", "Scan with your phone\u{2019}s camera to add photos", "And see and download everyone\u{2019}s"],
        _ => ["امسح الرمز بكاميرا موبايلك وتابع معنا", "Scan with your phone\u{2019}s camera to follow along", "In English and 20 other languages"],
    };
    let (vh, vw) = (h / 100.0, w / 100.0);
    let bg = st.settings.background();
    let card = lower || bg == "transparent" || bg == "green";
    let c = if card { DARK } else { layout::colors(st) };
    let (qr_side, qr_pad, gap, col_gap, text_max) =
        if lower { (30.0 * vh, 1.4 * vh, 2.4 * vw, 1.4 * vh, 34.0 * vw) } else { (62.0 * vh, 2.4 * vh, 5.0 * vw, 2.4 * vh, 48.0 * vw) };
    let (pad_v, pad_h) = if lower { (4.0 * vh, 3.0 * vw) } else { (6.0 * vh, 6.0 * vw) };
    let card_pad_h = if card { 3.0 * vw } else { 0.0 };
    let text_w = text_max.min(w - 2.0 * pad_h - 2.0 * card_pad_h - qr_side - gap).max(10.0 * vw);
    let qr: Element<'a, M> = match widgets::qr(url) {
        Some((hd, n)) => Picture::new(hd, n, n, Place::Stretch).nearest().into(),
        None => Space::new().into(),
    };
    let radius = 2.6 * vh;
    let qr_box = container(qr).width(qr_side).height(qr_side).padding(qr_pad).style(move |_| container::Style {
        background: Some(Background::Color(Color::WHITE)),
        border: Border { radius: radius.into(), ..Border::default() },
        shadow: Shadow { color: Color::from_rgba8(0, 0, 0, 0.45), offset: Vector::new(0.0, 2.0 * vh), blur_radius: 6.0 * vh },
        ..Default::default()
    });
    let sizes = if lower { [4.0, 2.8, 2.0] } else { [6.6, 4.6, 3.0] };
    let p = |t: &str, f: Font, size: f32, lh: f32, col: Color, dir: Dir| {
        Para::rich(vec![Span::new(t)]).font(f).size(size * vh).line_height(lh).color(col).align(Align::Center).dir(dir).width(Length::Fixed(text_w))
    };
    let mut texts = column![
        p(ar, font(st.settings.font().family, 700), sizes[0], 1.4, c.text, Dir::Rtl),
        p(en, font(fonts::GARAMOND, 400), sizes[1], 1.25, c.text, Dir::Ltr),
        p(sub, font(fonts::GARAMOND, 400), sizes[2], 1.35, c.label, Dir::Ltr),
    ]
    .spacing(col_gap)
    .align_x(alignment::Horizontal::Center);
    if !lower {
        let shown = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
        let mono = Font { family: iced::font::Family::Name("Consolas"), ..Font::MONOSPACE };
        texts = texts.push(p(shown, mono, 2.3, 1.3, c.en, Dir::Ltr));
    }
    let inner = row![qr_box, texts].spacing(gap).align_y(alignment::Vertical::Center);
    let boxed = container(inner).padding(if card { Padding::from([3.4 * vh, 3.0 * vw]) } else { Padding::ZERO }).style(move |_| {
        if card {
            container::Style { background: Some(Background::Color(Color::from_rgba8(10, 12, 18, 0.88))), border: Border { radius: radius.into(), ..Border::default() }, ..Default::default() }
        } else {
            container::Style::default()
        }
    });
    let outer = container(boxed).width(Length::Fill).height(Length::Fill).padding([pad_v, pad_h]);
    if lower { outer.align_x(alignment::Horizontal::Right).align_y(alignment::Vertical::Bottom).into() } else { outer.center(Length::Fill).into() }
}

/// cubic-bezier(x1, y1, x2, y2) at time t (0..1)
/// cubic-bezier(.2, .7, .2, 1): the move of a change, and of a picture's framing
pub(crate) fn ease_move(p: f32) -> f32 {
    bezier(0.2, 0.7, 0.2, 1.0, p)
}

fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let c = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3);
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..30 {
        let mid = (lo + hi) / 2.0;
        if c(x1, x2, mid) < t { lo = mid } else { hi = mid }
    }
    c(y1, y2, (lo + hi) / 2.0)
}

/// A change of slide (display.html render()): the old slide leaves in half the time (ease-in), then the new one comes
/// in from where its kind says (opacity with `ease`, the move and the zoom with cubic-bezier(.2, .7, .2, 1)): zoom comes
/// in from scale(.9) and leaves to scale(1.06), as display.html's TRANSITIONS.zoom.
#[derive(Debug, Clone)]
pub struct Transition {
    pub kind: String,
    pub ms: f32,
    pub started: Instant,
    /// a slide was up: it leaves first
    pub leaving: bool,
}

impl Transition {
    pub fn new(st: &DisplayState, was_on: bool, now: Instant) -> Self {
        let ms = st.settings.transition_ms();
        Transition { kind: st.settings.transition().to_string(), ms, started: now, leaving: was_on && ms > 0.0 }
    }
    /// where it comes in from and goes out to, as (dx, dy) in vw/vh
    fn moves(&self) -> ((f32, f32), (f32, f32)) {
        match self.kind.as_str() {
            "rise" => ((0.0, 2.2), (0.0, 0.0)),
            "slideup" => ((0.0, 14.0), (0.0, -14.0)),
            // the next verse comes in from the left (Arabic reads right to left)
            "slide" => ((-16.0, 0.0), (16.0, 0.0)),
            _ => ((0.0, 0.0), (0.0, 0.0)),
        }
    }
    /// At `now`: true while the old slide is still leaving (draw the old one), and how to draw the slide.
    pub fn at(&self, now: Instant, w: f32, h: f32) -> (bool, Anim) {
        let t = now.saturating_duration_since(self.started).as_secs_f32() * 1000.0;
        let ((ix, iy), (ox, oy)) = self.moves();
        let out = self.ms * 0.5;
        if self.leaving && t < out {
            let k = bezier(0.42, 0.0, 1.0, 1.0, t / out);
            let scale = if self.kind == "zoom" { 1.0 + 0.06 * k } else { 1.0 };
            return (true, Anim { opacity: 1.0 - k, dx: ox * w / 100.0 * k, dy: oy * h / 100.0 * k, scale });
        }
        let t = if self.leaving { t - out } else { t };
        if self.ms <= 0.0 || t >= self.ms {
            return (false, Anim::default());
        }
        let p = t / self.ms;
        let o = bezier(0.25, 0.1, 0.25, 1.0, p);
        let m = 1.0 - bezier(0.2, 0.7, 0.2, 1.0, p);
        let scale = if self.kind == "zoom" { 1.0 - 0.1 * m } else { 1.0 };
        (false, Anim { opacity: o, dx: ix * w / 100.0 * m, dy: iy * h / 100.0 * m, scale })
    }
    pub fn done(&self, now: Instant) -> bool {
        let total = if self.leaving { self.ms * 1.5 } else { self.ms };
        now.saturating_duration_since(self.started) >= Duration::from_secs_f32(total.max(0.0) / 1000.0)
    }
}

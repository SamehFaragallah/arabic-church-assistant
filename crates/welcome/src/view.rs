//! The pages (welcome.js: stepLanguage, stepWhat, stepSearch, stepImages, stepRemote, stepHelp, stepGuide) and the box
//! they are drawn in. An Arabic page is laid out right to left (the box's `dir="rtl"`); the pictures of the app keep
//! the app's own left-to-right layout, as they did (`dir="ltr"`).
use crate::look::*;
use crate::text::{self, Chip, Text};
use crate::snap::{Flex, T, flow, line, normal_line, scale, snap};
use crate::widgets::{GAP, Gives, NoteBack, ROUND, Room, bleed, board, mark, sheet};
use crate::{Act, GUIDE_STEPS, Kind, Message, Page, Welcome};
use aca_ui::i18n::Lang;
use aca_ui::theme::{SCROLL_W, SCROLLER_W};
use aca_ui::Dir;
use iced::widget::{Space, button, column, container, image, mouse_area, opaque, row, scrollable, stack};
use iced::{Alignment, Color, Element, Length, Padding, Theme};

pub(crate) type El<'a> = Element<'a, Message>;
type Parts<'a> = (Vec<El<'a>>, Gives);

/// A button drawn by what is in it (its look follows `Welcome::hot`)
fn bare(_: &Theme, _: button::Status) -> button::Style {
    button::Style { background: None, text_color: TEXT, border: bd(Color::TRANSPARENT, 0.0, 0.0), ..Default::default() }
}

/// The soniox.com pictures, one a step (Soniox's own pages with the account's details blurred), as pixels: no more of them
/// than the screen shows of it (all across `.wc-shot`, or all its height), scaled well once instead of by the graphics card each time. (22 Dec
/// 2026: step 4's picture was over 2 MB, which goes to the graphics card on another thread: its box stood empty at first.)
pub(crate) fn shot(i: usize) -> Option<image::Handle> {
    let bytes: &'static [u8] = match i {
        0 => include_bytes!("../assets/soniox-1.jpg"),
        1 => include_bytes!("../assets/soniox-2.jpg"),
        2 => include_bytes!("../assets/soniox-3.jpg"),
        3 => include_bytes!("../assets/soniox-4.jpg"),
        4 => include_bytes!("../assets/soniox-5.jpg"),
        _ => return None,
    };
    let mut rgba = ::image::load_from_memory_with_format(bytes, ::image::ImageFormat::Jpeg).ok()?.into_rgba8();
    let (w, h) = (rgba.width() as f32, rgba.height() as f32);
    let most = (2.0 * 1024.0 * 1024.0 - 1.0) / (4.0 * w * h);
    // (the room in it: 760 and 300 px without their borders and the room inside them)
    let (across, down) = (760.0 - 64.0 - 24.0 - 4.0 * line(1.0), 300.0 - 24.0 - 2.0 * line(1.0));
    let by = (across * scale() / w).min(down * scale() / h).min(most.sqrt());
    if by < 1.0 {
        let (w, h) = (((w * by).round() as u32).max(1), ((h * by).round() as u32).max(1));
        rgba = ::image::imageops::resize(&rgba, w, h, ::image::imageops::FilterType::CatmullRom);
    }
    let (w, h) = rgba.dimensions();
    Some(image::Handle::from_rgba(w, h, rgba.into_raw()))
}

impl Welcome {
    /// The page under the pointer or the keyboard (its :hover / :focus-visible look)
    pub(crate) fn hot(&self, a: Act) -> bool {
        self.hover == Some(a) || (self.ring && self.focus == Some(a))
    }
    /// The keyboard is on it and that shows (:focus-visible's outline)
    pub(crate) fn keyed(&self, a: Act) -> bool {
        self.ring && self.focus == Some(a)
    }

    /// A button: what is in it is its look; the pointer on it is noted (hover)
    pub(crate) fn press<'a>(&self, a: Act, face: impl Into<El<'a>>, width: Length) -> El<'a> {
        let b = button(face).padding(0).width(width).style(bare).on_press(Message::Act(a));
        mouse_area(b).on_enter(Message::Hover(a, true)).on_exit(Message::Hover(a, false)).into()
    }
    /// `:focus-visible { outline: 2px solid var(--gold); outline-offset: <off>px }` when the keyboard is on it
    fn outline<'a>(&self, a: Act, el: impl Into<El<'a>>, off: f32, radius: f32) -> El<'a> {
        if self.keyed(a) { mark(el).rings(&outline(off), radius).into() } else { el.into() }
    }

    /// The darkened page with the box in its middle (`.welcome` and `.wc-box`): it takes every click.
    pub fn view(&self) -> El<'_> {
        if let Some(s) = self.scale {
            crate::set_scale(s);
        }
        let ar = self.arabic() && self.page != Page::Language;
        let t = text::of(if ar { Lang::Ar } else { Lang::En });
        // (a page's parts, the last one its last line, and the one that gives way when the window is lower than the page)
        let (mut parts, gives): Parts = match self.page {
            Page::Language => self.page_language(),
            Page::What => self.page_what(t, ar),
            Page::Search => self.page_search(t, ar),
            Page::Images => self.page_images(t, ar),
            Page::Remote => self.page_remote(t, ar),
            Page::Help => self.page_help(t, ar),
            Page::Guide(i) => self.page_guide(t, ar, i),
        };
        let foot = parts.pop();
        let foot = container(foot).width(Length::Fill).padding(Padding { top: GAP, right: ROUND.1, bottom: ROUND.0, left: ROUND.1 });
        let room = Room::default();
        let bar = scrollable::Scrollbar::new().width(SCROLL_W).scroller_width(SCROLLER_W).spacing(0);
        let sc = scrollable(sheet(parts, gives, room.clone())).id(self.sheet_id()).direction(scrollable::Direction::Vertical(bar)).width(Length::Fill).style(aca_ui::theme::scroll_bars);
        let boxed = container(board(sc, foot, room)).max_width(760).width(Length::Fill).padding(line(1.0)).style(shadowed(PANEL, LINE_2, RADIUS, 24.0, 60.0, 0.55));
        let page: El = opaque(container(boxed).center(Length::Fill).padding(16).style(fill(SHADE, 0.0)));
        snap(page, Message::Seen, self.scale).into()
    }

    // ------------------------------------------------------------------------------------------- the frame of a page

    /// `.wc-top`: the page's place in the six (dots) and, when it can be closed, the ✕
    fn top(&self, n: usize, ar: bool) -> El<'_> {
        let dots = hrow(ar, (1..=6).map(|i| shape(28, 4.0, if i <= n { GOLD } else { LINE_2 }, 2.0)).collect()).spacing(6);
        let mut items: Vec<El> = vec![dots.into(), sp()];
        if self.closable() {
            items.push(self.x_button(ar));
        }
        hrow(ar, items).spacing(12).align_y(Alignment::Center).into()
    }
    /// `.wc-x` (hangs over the box's corner: `margin: -8px -12px -8px 0`)
    fn x_button(&self, ar: bool) -> El<'_> {
        let hot = self.hot(Act::Close);
        let glyph = tx("✕", 18.0, if hot { TEXT } else { MUTED }, 400, ar, Dir::Auto).shrink();
        let face = container(glyph).center(32).style(fill(if hot { HOVER } else { Color::TRANSPARENT }, R));
        let b = self.press(Act::Close, face, Length::Shrink);
        bleed(b, if ar { [8.0, 0.0, 8.0, 12.0] } else { [8.0, 12.0, 8.0, 0.0] }).into()
    }
    /// `.wc-head`: the page's title and the line under it
    fn head(&self, title: &str, sub: &str, ar: bool, guide: bool) -> El<'_> {
        let h1 = words(title, if guide { 22.0 } else { 24.0 }, TEXT, 600, ar).line_height(if guide { 1.3 } else { 1.45 });
        let p = words(sub, 14.0, if guide { SOFT } else { MUTED }, 400, ar).line_height(if guide { 1.6 } else { 1.45 });
        column![h1, p].spacing(6).into()
    }
    /// `.wc-foot`: "Take a moment to read this." and the page's button
    fn foot(&self, t: &Text, ar: bool, label: &str) -> El<'_> {
        let small = words(t.read, 13.0, MUTED, 400, ar);
        hrow(ar, vec![small.into(), self.go_button(label, ar)]).spacing(12).align_y(Alignment::Center).into()
    }
    /// `.wc-go`: off and counting down while the page waits ("Continue (3)"), then gold
    fn go_button(&self, label: &str, ar: bool) -> El<'_> {
        let waiting = self.wait_until.is_some();
        let words_ = if waiting { format!("{label} ({})", digits(ar, self.left)) } else { label.to_string() };
        let p = words(&words_, 14.0, if waiting { MUTED } else { ON_GOLD }, if waiting { 500 } else { 600 }, ar).no_wrap().shrink();
        // (min-width: 132px; padding: 0 20px)
        let w = (p.natural() + 40.0 + 2.0 * line(1.0)).max(132.0);
        let (bg, edge) = if waiting { (PANEL_2, LINE_2) } else { (GOLD, GOLD) };
        let face = container(p).center_x(w).center_y(44).style(boxed(bg, edge, R));
        if waiting {
            return face.into();
        }
        self.outline(Act::Go, self.press(Act::Go, face, Length::Shrink), 1.0, R)
    }

    // ------------------------------------------------------------------------------------------- 1: the language

    fn page_language(&self) -> Parts<'_> {
        // (the Arabic title in its own line height: `font: 600 24px var(--uiar)`)
        let head = row![
            tx(text::CHOOSE.0, 24.0, TEXT, 600, false, Dir::Ltr).shrink(),
            sp(),
            tx(text::CHOOSE.1, 24.0, TEXT, 600, true, Dir::Rtl).line_height(normal_line(ui(true, 600), 24.0)).shrink(),
        ]
        .spacing(16);
        let langs = row![self.lang_card(Lang::En), self.lang_card(Lang::Ar)].spacing(14);
        let foot = row![words(text::LATER.0, 13.0, MUTED, 400, false).shrink(), sp(), words(text::LATER.1, 13.0, MUTED, 400, true).shrink()].spacing(16);
        (vec![self.top(1, false), head.into(), langs.into(), foot.into()], None)
    }
    /// `.wc-langs button`
    fn lang_card(&self, l: Lang) -> El<'_> {
        let ar = l == Lang::Ar;
        let (name, what) = text::LANGS[usize::from(ar)];
        let a = Act::Pick(l);
        let hot = self.hot(a);
        let col = column![words(name, 26.0, TEXT, 600, ar), words(what, 13.0, MUTED, 400, ar)].spacing(6);
        let face = container(col)
            .padding(pad(22.0, 20.0, 22.0, 20.0))
            .width(Length::Fill)
            .height(112)
            .style(boxed(if hot { HOVER } else { PANEL_2 }, if hot { GOLD_LINE } else { LINE_2 }, RADIUS));
        self.press(a, face, Length::Fill)
    }

    // ------------------------------------------------------------------------------------------- 2: what the app does

    fn page_what(&self, t: &'static Text, ar: bool) -> Parts<'_> {
        let list = column(t.items.iter().map(|it| {
            let txt = marked(it.text, 15.0, TEXT, None, ar).line_height(1.5);
            let body = column![txt, self.example(t, it, ar)].spacing(8).width(Length::Fill);
            hrow(ar, vec![tile(it.icon, 36.0, 18.0), body.into()]).spacing(14).align_y(Alignment::Start).into()
        }))
        .spacing(16);
        let mut v = vec![self.top(2, ar), self.head(t.what_title, t.what_sub, ar, false), list.into()];
        if self.model_line() {
            v.push(callout(ar, marked(t.nano_have, 14.0, TEXT, Some(GOLD), ar).line_height(1.6).into()));
        }
        v.push(self.foot(t, ar, t.next));
        (v, None)
    }
    /// `.wc-ex`: "Like" and the samples, or the Language choice with Arabic chosen
    fn example(&self, t: &'static Text, it: &'static text::Item, ar: bool) -> El<'_> {
        let small = |s: &str| -> El { words(s, 12.0, MUTED, 400, ar).shrink().into() };
        let items: Vec<El> = if it.seg {
            let span = |s: &'static str, on: bool, ring: bool| -> El {
                let p = tx(s, 13.0, if on { GOLD } else if ring { TEXT } else { MUTED }, if on { 600 } else { 400 }, ar, Dir::Auto).shrink();
                let f = container(p).padding([4.0, 10.0]).style(fill(if on { GOLD_16 } else { Color::TRANSPARENT }, 3.0));
                if ring { ringed(f, 3.0, false, ar, None) } else { f.into() }
            };
            // (left to right as the app's own choice is: `dir="ltr"`)
            let seg = container(row![span(t.seg[0], false, true), span(t.seg[1], true, false), span(t.seg[2], false, false)].spacing(2))
                .padding(pad(2.0, 2.0, 2.0, 2.0))
                .style(boxed(BG, LINE_2, R));
            vec![small(t.lang_word), seg.into(), small(t.seg_note)]
        } else {
            let mut v = vec![small(t.like)];
            for (s, k) in it.ex {
                v.push(chip(s, *k));
            }
            v
        };
        flow(items.into_iter().map(|i| (Flex::Own, i)).collect(), 8.0, 8.0).from_right(ar).into()
    }

    // ------------------------------------------------------------------------------------------- 3-5

    fn page_search(&self, t: &'static Text, ar: bool) -> Parts<'_> {
        let pic = crate::pics::search(t, ar);
        (vec![self.top(3, ar), self.head(t.search_title, t.search_sub, ar, false), pic, steps(&t.search_steps, ar), self.foot(t, ar, t.next)], Some((2, 24.0)))
    }
    fn page_images(&self, t: &'static Text, ar: bool) -> Parts<'_> {
        let pic = crate::pics::images(t, ar);
        (vec![self.top(4, ar), self.head(t.images_title, t.images_sub, ar, false), pic, steps(&t.images_steps, ar), self.foot(t, ar, t.next)], Some((2, 40.0)))
    }
    fn page_remote(&self, t: &'static Text, ar: bool) -> Parts<'_> {
        let mut left: Vec<El> = t
            .cards
            .iter()
            .map(|c| {
                let tag = container(words(c.tag, 11.0, MUTED, 500, ar).shrink()).padding(pad(1.0, 8.0, 1.0, 8.0)).style(boxed(BG, LINE_2, R));
                let title = words(c.title, 15.0, TEXT, 600, ar).shrink();
                let top = hrow(ar, vec![tile(c.icon, 28.0, 15.0), title.into(), sp(), tag.into()]).spacing(8).align_y(Alignment::Center);
                let p = words(c.text, 13.0, SOFT, 400, ar).line_height(1.5);
                container(column![top, p].spacing(8)).padding(pad(14.0, 14.0, 14.0, 14.0)).width(Length::Fill).style(boxed(PANEL_2, LINE_2, RADIUS)).into()
            })
            .collect();
        left.push(crate::pics::languages(t, ar));
        let how = hrow(
            ar,
            vec![
                num(ar, 1),
                words(t.how, 13.0, SOFT, 400, ar).line_height(1.5).into(),
                container(iced::widget::svg(crate::icons::qr()).width(34).height(34)).padding(3).style(fill(Color::WHITE, 3.0)).into(),
            ],
        )
        .spacing(10)
        .align_y(Alignment::Center);
        left.push(how.into());
        let rm = hrow(ar, vec![column(left).spacing(12).width(Length::Fill).into(), crate::pics::phone(t, ar)]).spacing(24).align_y(Alignment::Start);
        (vec![self.top(5, ar), self.head(t.remote_title, t.remote_sub, ar, false), rm.into(), self.foot(t, ar, t.next)], None)
    }

    // ------------------------------------------------------------------------------------------- 6: help, and Soniox

    fn page_help(&self, t: &'static Text, ar: bool) -> Parts<'_> {
        let a = Act::Guide(0);
        let hot = self.hot(a);
        let (bg, fg) = if hot { (GOLD, ON_GOLD) } else { (PANEL, GOLD) };
        let label = words(t.soniox_btn, 14.0, fg, 600, ar).no_wrap().shrink();
        let arrow = icon(if ar { "arrow-rtl" } else { "arrow" }, 16.0, fg, 2.0);
        let face = container(hrow(ar, vec![label.into(), arrow]).spacing(8).align_y(Alignment::Center))
            .center_y(40)
            .padding(pad(0.0, 14.0, 0.0, 16.0))
            .style(boxed(bg, GOLD, R));
        let gbtn = self.press(a, face, Length::Shrink);
        let note = marked(t.soniox, 14.0, TEXT, Some(GOLD), ar).line_height(1.6);
        let body = column![note, gbtn].spacing(12).width(Length::Fill).align_x(if ar { Alignment::End } else { Alignment::Start });
        let pic = crate::pics::help(t, ar);
        (vec![self.top(6, ar), self.head(t.help_title, t.help_sub, ar, false), pic, callout(ar, body.into()), self.foot(t, ar, t.start)], None)
    }

    /// stepGuide(i): one real picture of Soniox's site a step, and the last drawn from Settings
    fn page_guide(&self, t: &'static Text, ar: bool, i: usize) -> Parts<'_> {
        let g = &t.guide;
        let s = &g.steps[i];
        let last = i + 1 == GUIDE_STEPS;
        // the top: the mark, SET UP SONIOX, Step n of 6, Back to the tutorial, ✕
        let kick = tx(g.kicker, 12.0, GOLD, 600, ar, Dir::Auto).spaced(if ar { 0.0 } else { 0.08 }).shrink();
        let gmark = container(icon("mic", 13.0, ON_GOLD, 2.0)).center(24).style(fill(GOLD, 12.0));
        let count = words(&g.count.replace("{n}", &digits(ar, i + 1)), 12.0, MUTED, 400, ar).shrink();
        let mut items: Vec<El> = vec![gmark.into(), kick.into(), count.into(), sp()];
        if self.kind != Kind::Soniox {
            let hot = self.hot(Act::Tour);
            let face = container(words(g.back_tour, 13.0, if hot { TEXT } else { SOFT }, 400, ar).shrink())
                .padding([4.0, 8.0])
                .style(fill(if hot { HOVER } else { Color::TRANSPARENT }, R));
            items.push(self.press(Act::Tour, face, Length::Shrink));
        }
        if self.closable() {
            items.push(self.x_button(ar));
        }
        let gtop = hrow(ar, items).spacing(10).align_y(Alignment::Center);
        // the steps' bar
        let bar = hrow(
            ar,
            (0..GUIDE_STEPS)
                .map(|k| {
                    let (edge, fg, w) = if k < i {
                        (GOLD, GOLD, 500)
                    } else if k == i {
                        (GOLD, TEXT, 600)
                    } else {
                        (LINE_2, MUTED, 500)
                    };
                    let label = words(&format!("{} · {}", digits(ar, k + 1), g.labels[k]), 12.0, fg, w, ar).cut();
                    let col = column![shape(Length::Fill, 4.0, edge, 2.0), self.outline(Act::Guide(k), label, 2.0, 2.0)]
                        .spacing(7)
                        .padding(Padding { bottom: 2.0, ..Padding::ZERO });
                    self.press(Act::Guide(k), col, Length::Fill)
                })
                .collect(),
        )
        .spacing(6);
        // the picture
        let pic: El = match self.shot.as_ref().filter(|s| s.0 == i) {
            Some((_, h)) => image(h.clone()).border_radius(R).into(),
            None if last => crate::pics::settings(t, ar),
            None => Space::new().into(),
        };
        let shot_box = container(pic).padding(pad(12.0, 12.0, 12.0, 12.0)).center_x(Length::Fill).center_y(300).clip(true).style(boxed(BG, LINE, RADIUS));
        let mut v: Vec<El> = vec![gtop.into(), bar.into(), self.head(s.title, s.text, ar, true), shot_box.into()];
        if !s.tip.is_empty() {
            v.push(hrow(ar, vec![icon("info", 14.0, GOLD, 1.8), words(s.tip, 13.0, MUTED, 400, ar).into()]).spacing(8).align_y(Alignment::Center).into());
        }
        // the foot: Need more help? Write to the developer · Open soniox.com / Back · Next
        let stuck = words(g.stuck, 13.0, MUTED, 400, ar).shrink();
        let link = words(g.write, 13.0, GOLD, 600, ar).link(g.write).under(3.0).shrink();
        let link = self.outline(Act::Write, self.press(Act::Write, link, Length::Shrink), 2.0, 2.0);
        // (a space between the two)
        let help = hrow(ar, vec![stuck.into(), link]).spacing(13.0 * SPACE).align_y(Alignment::Center);
        let help = container(help).width(Length::Fill).align_x(if ar { Alignment::End } else { Alignment::Start });
        let second = if i == 0 { self.btn2(g.site, Act::Site, Some("ext"), ar) } else { self.btn2(g.back, Act::Prev, None, ar) };
        let next = if !last {
            g.next
        } else if self.kind == Kind::Soniox {
            g.done
        } else {
            g.back_tour
        };
        let foot = hrow(ar, vec![help.into(), second, self.go_button(next, ar)]).spacing(12).align_y(Alignment::Center);
        v.push(foot.into());
        (v, None)
    }
    /// `.wc-btn2`
    fn btn2(&self, label: &str, a: Act, ic: Option<&str>, ar: bool) -> El<'_> {
        let hot = self.hot(a);
        let mut items: Vec<El> = vec![words(label, 14.0, TEXT, 500, ar).no_wrap().shrink().into()];
        if let Some(k) = ic {
            items.push(icon(k, 14.0, SOFT, 1.8));
        }
        let face = container(hrow(ar, items).spacing(8).align_y(Alignment::Center))
            .center_y(44)
            .padding(pad(0.0, 16.0, 0.0, 16.0))
            .style(boxed(if hot { HOVER } else { PANEL_2 }, if hot { GOLD_LINE } else { LINE_2 }, R));
        self.press(a, face, Length::Shrink)
    }
}

/// A space of IBM Plex Sans, as a share of the letters' size
const SPACE: f32 = 0.26;

/// `.wc-chip`: a sample of what is said or shown
fn chip<'a>(s: &'static str, k: Chip) -> El<'a> {
    let (p, down): (T, f32) = match k {
        Chip::Ltr => (tx(s, 13.0, SOFT, 400, false, Dir::Ltr), 3.0),
        Chip::Naskh => (naskh(s, 16.0, TEXT, 1.45), 2.0),
        Chip::Ar => (tx(s, 14.0, TEXT, 400, true, Dir::Rtl), 2.0),
    };
    container(p.shrink()).padding(pad(down, 10.0, down, 10.0)).style(boxed(BG, LINE_2, R)).into()
}

/// `.wc-steps`: the three steps under a picture, numbered as its badges
fn steps<'a>(list: &'static [&'static str; 3], ar: bool) -> El<'a> {
    let items: Vec<El> = list
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let p = marked(s, 13.0, SOFT, Some(TEXT), ar).line_height(1.5);
            hrow(ar, vec![num(ar, i as u32 + 1), p.into()]).spacing(8).align_y(Alignment::Start).width(Length::Fill).into()
        })
        .collect();
    hrow(ar, items).spacing(16).into()
}

/// `.callout`: a note not to be missed (gold, with a gold edge at its start: the user, 7 Dec 2026, "Blue color for
/// background makes people naturally skip it")
fn callout<'a>(ar: bool, body: El<'a>) -> El<'a> {
    let tile = container(icon("mic", 17.0, ON_GOLD, 1.8)).center(32).style(fill(GOLD, 16.0));
    let (thin, thick) = (line(1.0) + 16.0, line(4.0) + 16.0);
    let inner = container(hrow(ar, vec![tile.into(), body]).spacing(14).align_y(Alignment::Start)).width(Length::Fill).padding(Padding {
        top: line(1.0) + 14.0,
        bottom: line(1.0) + 14.0,
        left: if ar { thin } else { thick },
        right: if ar { thick } else { thin },
    });
    // (as large as what is in it: its back under it)
    stack![inner].push_under(NoteBack { ar }).into()
}

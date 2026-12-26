//! The page's frame: the tabs on the left, the settings in the middle and the preview, ideas and phones on the right;
//! the two columns scroll by themselves and the tab of the part in view lights up. The parts are built in parts.rs.
//! Sizes are the old page's, measured in a browser (22 Dec 2026).
use crate::logic::*;
use crate::snap::{Flex, MID, T, flow, grid, line, snap};
use crate::style::*;
use crate::tops::{MAIN_ID, SIDE_ID, grp_id, part_id};
use crate::{MAIN_PARTS, Message, SIDE_PARTS, Settings};
use aca_ui::i18n::{is_rtl, t};
use iced::widget::{Space, button, column, container, mouse_area, opaque, responsive, row, scrollable, stack, text_input};
use iced::{Background, Border, Color, Element, Length, Padding, border};

pub const STT_KEY_ID: &str = "stt-key";
pub const KEY_IDS: [&str; 2] = ["esv-key", "ab-key"];
pub const EN_SEARCH_ID: &str = "en-search";
pub const EN_LIST_ID: &str = "en-list";
/// A translation's row in the list: 7 + a line of 13 px, 1, a line of 11.5 px + 7, and its line under it
pub const EN_ROW_H: f32 = 7.0 + 13.0 * 1.45 + 1.0 + 11.5 * 1.45 + 7.0 + 1.0;
pub const PH_NEW_ID: &str = "ph-new";
pub const SEARCH_ID: &str = "set-search";

/// The page's three layouts, by the window's width: the three columns; from 1180 px down with a narrower rail and right
/// column; from 940 px down all in one column under a bar with the app's name and Close settings (its two `@media`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    /// the rail's width, the right column's (each with its line)
    rail: f32,
    side: f32,
    one: bool,
}
pub(crate) fn frame(width: f32) -> Frame {
    match width {
        w if w <= 940.0 => Frame { rail: w, side: w, one: true },
        w if w <= 1180.0 => Frame { rail: 206.0, side: 350.0, one: false },
        _ => Frame { rail: 232.0, side: 396.0, one: false },
    }
}
/// The columns' scroll bars take their own room (`scrollbar-width: thin`)
pub const BAR_W: f32 = 10.0;

/// A row of a card (or an engine's card): its words for the search (the old row's textContent) and whether the search
/// keeps or hides it by itself (`.row`, `.eng`) or it goes with its group.
pub(crate) struct U<'a> {
    pub text: String,
    pub el: Element<'a, Message>,
    pub unit: bool,
    /// a `.row`, with its line on top (it reaches 1 px into the room above it: `margin-top: -1px`)
    pub lined: bool,
    /// it follows a row of the same list (`#phraseList`, `#plList`): no room between them
    pub joined: bool,
}
impl<'a> U<'a> {
    pub fn unit(text: String, el: impl Into<Element<'a, Message>>) -> U<'a> {
        U { text, el: el.into(), unit: true, lined: true, joined: false }
    }
    pub fn plain(text: String, el: impl Into<Element<'a, Message>>) -> U<'a> {
        U { text, el: el.into(), unit: false, lined: false, joined: false }
    }
    /// a row of a list, the `i`-th
    pub fn listed(text: String, el: impl Into<Element<'a, Message>>, i: usize) -> U<'a> {
        U { joined: i > 0, ..U::unit(text, el) }
    }
}
pub(crate) enum Item<'a> {
    /// a note or block outside the card (`.gnote`, the Soniox note)
    Note(String, Element<'a, Message>),
    /// `.card` and its rows
    Card(Vec<U<'a>>),
    /// cards side by side (`.engines`)
    Grid(Vec<U<'a>>),
}
pub(crate) struct Grp<'a> {
    pub id: Option<&'static str>,
    /// its `h3` (English; "" for none)
    pub title: &'static str,
    pub items: Vec<Item<'a>>,
}
pub(crate) struct Part<'a> {
    pub key: &'static str,
    pub icon: &'static str,
    /// its `h2` (translated unless `title_as_is`)
    pub title: &'static str,
    pub title_as_is: bool,
    pub sub: &'static str,
    pub groups: Vec<Grp<'a>>,
}

/// The right column's parts and the words the search finds them by (their data-find).
pub(crate) const SIDE_FIND: [(&str, &str, &str, &str); 4] = [
    ("preview", "eye", "Preview", "preview display screen look live معاينة العرض الشاشة الشكل الداتا جهاز العرض شاشة العرض التنسيق"),
    ("feedback", "bulb", "Ideas and problems", "ideas problems developer write email bug help feedback أفكار مشاكل مشكلات المطور المطوّر المبرمج اكتب ابعت أرسل راسل مساعدة مشكلة فكرة إيميل البريد الإلكتروني"),
    ("remote", "phone", "Phone remote", "phone remote pin wifi network internet anywhere link qr code الموبايل الريموت الرقم السري كود الرمز الشبكة النت الإنترنت لينك رابط واي فاي"),
    ("viewer", "lang", "Viewer", "viewer follow along qr code link translation languages show screen english المتابعة تابع كود الرمز لينك رابط ترجمة اللغات الشاشة الإنجليزي الإنجليزية"),
];
/// The parts on the right a search finds (their tab is marked and the column shows the first).
pub fn side_found(words: &[String]) -> Vec<&'static str> {
    if words.is_empty() {
        return Vec::new();
    }
    SIDE_FIND.iter().filter(|(_, _, h2, find)| matches(words, &format!("{} {find}", t(h2)))).map(|p| p.0).collect()
}
/// The part a group is in.
pub fn group_part(g: &str) -> &'static str {
    match g {
        "speech" | "sttBox" | "modelGroup" | "record" => "engine",
        "keysGroup" | "enRow" => "english",
        "phrases" => "detection",
        "castGroup" => "screens",
        "updatesRow" => "about",
        _ => "language",
    }
}

// ---- small pieces of a row ----

/// How a row stands: a setting of its own, or one under another (`.sub`: further in, darker, its label in the softer
/// grey), and whether it is dimmed (`.rdim`: what it is under is off).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Look {
    pub sub: bool,
    pub dim: bool,
}
impl Look {
    pub const TOP: Look = Look { sub: false, dim: false };
    pub fn under(dim: bool) -> Look {
        Look { sub: true, dim }
    }
    /// the row's own colour
    pub fn back(self) -> Color {
        match (self.sub, self.dim) {
            (false, _) => PANEL,
            (true, false) => SUB_BG,
            (true, true) => over(SUB_BG, DIM, PANEL),
        }
    }
    /// what is behind what is dimmed (nothing when it is not)
    pub fn behind(self) -> Option<Color> {
        self.dim.then_some(PANEL)
    }
    /// a colour in it
    pub fn c(self, c: Color) -> Color {
        dimmed(c, self.behind())
    }
    fn label(self) -> Color {
        self.c(if self.sub { MUTED } else { TEXT })
    }
}

/// `.k`: the label (with its tags) and the words under it
pub(crate) fn k<'a>(label: &str, tags: &[(&str, &str)], desc: &[&str], look: Look) -> Element<'a, Message> {
    k_sized(label, tags, desc, look, 14.0, 12.5)
}
pub(crate) fn k_sized<'a>(label: &str, tags: &[(&str, &str)], desc: &[&str], look: Look, big: f32, small: f32) -> Element<'a, Message> {
    let words = tx(label, big, look.label(), 500).line_height(1.35);
    let l: Element<'a, Message> = if tags.is_empty() {
        words.into()
    } else {
        let mut r: Vec<(Flex, Element<'a, Message>)> = vec![(Flex::Own, words.shrink().into())];
        r.extend(tags.iter().map(|(tg, kind)| (Flex::Own, tag(tg, kind, look.behind()))));
        if is_rtl() {
            // (Arabic runs from the right, as the words under it: the label first, its tag after it)
            r.reverse();
            row![Space::new().width(Length::Fill), flow(r, 8.0, 8.0)].into()
        } else {
            flow(r, 8.0, 8.0).into()
        }
    };
    let mut c = column![l].spacing(3).width(Length::Fill);
    for d in desc.iter().filter(|d| !d.is_empty()) {
        c = c.push(tx(d, small, look.c(MUTED), 400).line_height(1.55));
    }
    c.into()
}
/// words under a label that are not translated as a whole (already made, or the server's)
pub(crate) fn d_words<'a>(s: String, color: Color) -> Element<'a, Message> {
    words(s, 12.5, color, 400).line_height(1.55).into()
}
/// `.row`: the label on one side, the control on the other
pub(crate) fn row_of<'a>(kk: Element<'a, Message>, control: Element<'a, Message>, look: Look) -> Element<'a, Message> {
    // (the page squeezed the words to any width; here the control goes under them when less than 130 px are left)
    row_box(flow(vec![(Flex::Grow(1.0, 130.0), kk), (Flex::Own, control)], 18.0, 10.0).into(), look)
}
/// `.row.wrap`: the control goes under the label when less than 240 px are left for it
pub(crate) fn row_wrap<'a>(kk: Element<'a, Message>, control: Element<'a, Message>, look: Look) -> Element<'a, Message> {
    row_box(flow(vec![(Flex::Grow(1.0, 240.0), kk), (Flex::Own, control)], 18.0, 10.0).into(), look)
}
/// The room of a row, its colour and the line on top of it.
pub(crate) fn row_box(inner: Element<'_, Message>, look: Look) -> Element<'_, Message> {
    let p = if look.sub { Padding { top: 12.0, right: 16.0, bottom: 12.0, left: 44.0 } } else { Padding::from([14.0, 16.0]) };
    row_padded(inner, p, look)
}
pub(crate) fn row_padded(inner: Element<'_, Message>, p: Padding, look: Look) -> Element<'_, Message> {
    let c = container(inner).padding(p).width(Length::Fill);
    let c = if look.sub { c.style(fill(look.back(), 0.0)) } else { c };
    column![hline(look.c(ROW_LINE)), c].into()
}
/// `.row.stack`: the label above its control
pub(crate) fn stack_of<'a>(kk: Element<'a, Message>, control: Element<'a, Message>) -> Element<'a, Message> {
    row_box(column![kk, control].spacing(10).into(), Look::TOP)
}
/// Rows of one list in a card (the set prayers, the playlists): no room between them, each line on the row above.
pub(crate) fn list_pad(down: f32, across: f32, last: bool) -> Padding {
    Padding { top: down, right: across, bottom: if last { down } else { down - 1.0 }, left: across }
}

/// `.seg`: one of a few
pub(crate) fn seg<'a>(opts: &[(&str, &str)], cur: &str, translate: bool, msg: impl Fn(String) -> Message + 'a) -> Element<'a, Message> {
    let buttons = opts
        .iter()
        .map(|(v, label)| {
            let on = *v == cur;
            let w = if translate { t(label) } else { label.to_string() };
            let words = words(w, 13.0, if on { GOLD } else { SOFT }, if on { 600 } else { 500 }).shrink();
            let words = if on { words } else { words.hover(TEXT) };
            let b = button(words).padding([5.0, 12.0]).style(seg_btn(on, None)).on_press(msg(v.to_string()));
            (Flex::Own, b.into())
        })
        .collect();
    container(flow(buttons, 2.0, 2.0)).padding(pad(3.0, 3.0, 3.0, 3.0)).style(boxed(BG, LINE_2, 8.0)).into()
}

/// `.rng`: a slider and its value's words
pub(crate) fn rng<'a>(key: &'static str, v: f64, words_: String, dim: bool) -> Element<'a, Message> {
    let (lo, hi, step, _) = range_of(key);
    let behind = dim.then_some(PANEL);
    let s = iced::widget::slider(lo..=hi, v, move |x| Message::Range(key, x)).step(step).width(150.0).height(16.0).style(range_style(behind));
    let val = words(words_, 13.0, dimmed(SOFT, behind), 400);
    let w = val.natural();
    row![s, container(val.shrink().no_wrap()).width(w.max(50.0)).align_right(Length::Fixed(w.max(50.0)))].spacing(14).align_y(MID).into()
}

/// The words of the page in a group's head (`.grp > h3`: small capitals with room between the letters)
pub(crate) fn h3<'a>(title: &str) -> Element<'a, Message> {
    container(caps(title, 11.5, H3, 0.07)).padding([0.0, 2.0]).into()
}
/// `.gnote`
pub(crate) fn gnote<'a>(parts: &[(&str, bool, Color, u16)]) -> Element<'a, Message> {
    container(rich(parts, 12.5)).padding(Padding { top: 0.0, bottom: 2.0, left: 2.0, right: 2.0 }).into()
}
pub(crate) fn gnote_text<'a>(s: &str) -> Element<'a, Message> {
    gnote(&[(s, true, MUTED, 400)])
}
/// The hint of a box in Arabic is laid out from the right by itself; what is typed in Arabic keeps to the right too
/// (`dir="auto"`).
pub(crate) fn typed_side(value: &str) -> iced::alignment::Horizontal {
    if crate::snap::rtl_line(value) { iced::alignment::Horizontal::Right } else { iced::alignment::Horizontal::Left }
}

impl Settings {
    pub(crate) fn dim_of(&self, parents: &[&str]) -> bool {
        parents.iter().any(|p| !is_on(&self.s, p))
    }

    /// A switch row (`label.row` with `.sw`): the whole row turns it.
    pub(crate) fn sw_row<'a>(&self, key: &'static str, label: &str, desc: &str, tags: &[(&str, &str)], sub: bool, parents: &[&str]) -> U<'a> {
        let on = is_on(&self.s, key);
        let look = Look { sub, dim: self.dim_of(parents) };
        let el = self.sw_box(k(label, tags, &[desc], look), on, look, Message::Toggle(key, !on));
        let mut text = format!("{} {}", t(label), t(desc));
        for (tg, _) in tags {
            text += &format!(" {}", t(tg));
        }
        U::unit(text, el)
    }
    pub(crate) fn sw_box<'a>(&self, kk: Element<'a, Message>, on: bool, look: Look, msg: Message) -> Element<'a, Message> {
        let sw = switch(on, look.behind().map(|b| (DIM, b)));
        button(row_of(kk, sw, look)).padding(0).width(Length::Fill).style(bare).on_press(msg).into()
    }
    /// A slider row (`.row.wrap` with `.rng`).
    pub(crate) fn range_row<'a>(&self, key: &'static str, label: &str, desc: &str, sub: bool, parents: &[&str]) -> U<'a> {
        let look = Look { sub, dim: self.dim_of(parents) };
        let (v, w) = range_value(&self.s, key);
        let text = format!("{} {} {}", t(label), t(desc), t(&w));
        U::unit(text, row_wrap(k(label, &[], &[desc], look), rng(key, v, t(&w), look.dim), look))
    }

    pub fn view(&self) -> Element<'_, Message> {
        self.frame(None, None)
    }
    /// The page with the program's own preview of the display in its box (the old iframe of /display?sample=1).
    pub fn view_with<'a>(&'a self, preview: Element<'a, Message>) -> Element<'a, Message> {
        self.frame(Some(preview), None)
    }
    /// The page as it looks scrolled to a part of the middle column and one of the right (for pictures of each part).
    pub fn view_at<'a>(&'a self, main: &str, side: &str) -> Element<'a, Message> {
        self.frame(None, Some((main.to_string(), side.to_string())))
    }

    fn frame<'a>(&'a self, preview: Option<Element<'a, Message>>, from: Option<(String, String)>) -> Element<'a, Message> {
        if let Some(s) = self.scale {
            crate::set_scale(s);
        }
        let qwords = words_of(self.search.trim());
        let mut parts = self.parts();
        // findSettings(): each row kept or hidden by its own words (with its part's and group's titles); a group
        // without separate rows by all its words
        let mut found = 0;
        let mut gone: Vec<&'static str> = Vec::new();
        if !qwords.is_empty() {
            for p in &mut parts {
                let title = if p.title_as_is { p.title.to_string() } else { t(p.title) };
                let mut hits = 0;
                p.groups.retain_mut(|g| {
                    let gt = if g.title.is_empty() { String::new() } else { t(g.title) };
                    let has_units = g.items.iter().any(|it| match it {
                        Item::Card(us) | Item::Grid(us) => us.iter().any(|u| u.unit),
                        Item::Note(..) => false,
                    });
                    let mut gh = 0;
                    if has_units {
                        for it in &mut g.items {
                            if let Item::Card(us) | Item::Grid(us) = it {
                                us.retain(|u| {
                                    if !u.unit {
                                        return true;
                                    }
                                    let hit = matches(&qwords, &format!("{title} {gt} {}", u.text));
                                    gh += usize::from(hit);
                                    hit
                                });
                            }
                        }
                    } else {
                        let all: Vec<&str> = g
                            .items
                            .iter()
                            .flat_map(|it| match it {
                                Item::Note(s, _) => vec![s.as_str()],
                                Item::Card(us) | Item::Grid(us) => us.iter().map(|u| u.text.as_str()).collect(),
                            })
                            .collect();
                        gh = usize::from(matches(&qwords, &format!("{title} {gt} {}", all.join(" "))));
                    }
                    hits += gh;
                    gh > 0
                });
                if hits == 0 {
                    gone.push(p.key);
                }
                found += hits;
            }
            parts.retain(|p| !gone.contains(&p.key));
        }
        let side_hits = side_found(&qwords);
        if let Some((m, _)) = &from {
            if let Some(i) = parts.iter().position(|p| p.key == m) {
                parts.drain(..i);
            }
        }

        // ---- the middle column
        let mut top = column![self.find_row()].spacing(10);
        if !qwords.is_empty() {
            let q = self.search.trim();
            top = top.push(container(words(t(&found_text(q, found, !side_hits.is_empty())), 13.0, MUTED, 400)).padding([0.0, 2.0]));
        }
        if let Some(b) = &self.banner {
            top = top.push(container(words(t(b), 13.0, TEXT, 400)).padding(pad(9.0, 12.0, 9.0, 12.0)).width(Length::Fill).style(banner));
        }
        // (.sfind's margin-bottom: -12px: the first part comes 28 px under the search, the others 40 px apart)
        let searching = !qwords.is_empty();
        let mut secs = column![].spacing(40);
        for p in parts {
            let key = p.key;
            secs = secs.push(container(self.part_view(p, searching)).id(part_id(key)));
        }
        let mid = if from.is_none() { column![top, secs].spacing(28) } else { column![secs] };
        let fr = frame(self.size.map_or(f32::INFINITY, |s| s.width));
        let around = if fr.one { Padding { top: 18.0, right: 16.0, bottom: 32.0, left: 16.0 } } else { Padding { top: 22.0, right: 30.0, bottom: 48.0, left: 30.0 } };
        let mwrap = container(mid.max_width(900.0).padding(around)).center_x(Length::Fill);

        // ---- the right column
        let mut side = column![].spacing(34);
        let mut preview = preview;
        let start = from.as_ref().and_then(|(_, s)| SIDE_PARTS.iter().position(|p| p == s)).unwrap_or(0);
        for name in &SIDE_PARTS[start..] {
            let el: Element<'a, Message> = match *name {
                "preview" => self.preview_part(preview.take()),
                "feedback" => self.feedback_part(),
                "remote" => self.remote_part(),
                _ => self.viewer_part(),
            };
            side = side.push(container(el).id(part_id(name)));
        }
        let side = container(side).padding(Padding { top: 24.0, right: 20.0, bottom: 48.0, left: 20.0 }).width(Length::Fill);

        let page: Element<'a, Message> = if fr.one {
            // (one column that scrolls as a whole: the bar with the name, the settings, then what was on the right)
            let bar = container(row![self.name(), Space::new().width(Length::Fill), btn_wide(t(self.back()), B::Link, false, None, None, Length::Shrink, Some(Message::Close))].spacing(12).align_y(MID))
                .padding([10.0, 14.0])
                .width(Length::Fill)
                .style(fill(BAR, 0.0));
            scrolled(column![bar, hline(LINE), mwrap, hline(LINE), side.style(fill(SIDE_BG, 0.0))].into(), MAIN_ID, 0)
        } else {
            row![
                container(self.rail(fr.rail - line(1.0), gone, side_hits)).width(fr.rail - line(1.0)).height(Length::Fill).style(fill(BAR, 0.0)),
                vline(LINE),
                container(scrolled(mwrap.into(), MAIN_ID, 0)).width(Length::Fill).height(Length::Fill).style(fill(BG, 0.0)),
                vline(LINE),
                container(scrolled(side.into(), SIDE_ID, 1)).width(fr.side - line(1.0)).height(Length::Fill).style(fill(SIDE_BG, 0.0)),
            ]
            .into()
        };
        let page: Element<'a, Message> = container(page).width(Length::Fill).height(Length::Fill).style(fill(BG, 0.0)).into();
        let page = match &self.confirm {
            None => stack![page],
            Some((q, _)) => stack![page, self.confirm_box(q)],
        };
        snap(page, Message::Seen, self.scale).into()
    }

    /// The page's `confirm()`: the question over the page with OK and Cancel.
    fn confirm_box<'a>(&'a self, q: &str) -> Element<'a, Message> {
        let card = container(
            column![
                words(t(q), 14.0, TEXT, 400).line_height(1.5),
                row![
                    Space::new().width(Length::Fill),
                    btn("Cancel", B::Normal, false, None, Some(Message::ConfirmNo)),
                    btn("OK", B::Primary, false, None, Some(Message::ConfirmYes))
                ]
                .spacing(8)
            ]
            .spacing(16),
        )
        .padding(20)
        .width(420.0)
        .style(boxed(PANEL_2, LINE_2, 10.0));
        let back = container(card).center(Length::Fill).style(fill(Color { a: 0.55, ..Color::BLACK }, 0.0));
        opaque(mouse_area(back).on_press(Message::ConfirmNo))
    }

    /// The search box and "Fold all"
    fn find_row(&self) -> Element<'_, Message> {
        // (the box is the text box itself, so its edge turns gold while it is typed in: `.sbox:focus-within`)
        let input = text_input(&t("Search settings"), &self.search)
            .id(SEARCH_ID)
            .on_input(Message::Search)
            .size(13.5)
            .line_height(iced::widget::text::LineHeight::Relative(1.45))
            .font(ui(400))
            .padding(Padding { left: 36.0 + line(1.0), right: if self.search.is_empty() { 10.0 } else { 32.0 } + line(1.0), ..field_pad(36.0, 13.5, 10.0) })
            .style(|th, st| {
                let on = matches!(st, text_input::Status::Focused { .. });
                text_input::Style { background: Background::Color(BAR), border: Border { color: if on { GOLD } else { LINE_2 }, width: line(1.0), radius: 8.0.into() }, ..field(th, st) }
            });
        let glass = container(icon_w("search", 15.0, hex(0x8a9099), 2.0)).padding(Padding { left: 12.0 + line(1.0), ..Padding::ZERO }).center_y(36.0);
        let sbox = stack![input, glass].push(crate::parts::clear_x(&self.search, 36.0, Message::SearchEscape)).width(Length::Fill).height(36.0);
        let all_folded = MAIN_PARTS.iter().all(|p| self.folded.contains(p));
        let fold = button(container(tx(if all_folded { "Open all" } else { "Fold all" }, 13.0, TEXT, 500).shrink()).center_y(Length::Fill))
            .height(36.0)
            .padding(Padding::from([0.0, 14.0 + line(1.0)]))
            .style(|th, st| {
                let s = bstyle(B::Normal)(th, st);
                button::Style { border: Border { radius: 8.0.into(), ..s.border }, ..s }
            })
            .on_press(Message::FoldAll);
        row![sbox, fold].spacing(10).align_y(MID).into()
    }

    /// One part of the middle column: its head (tile, title, words, fold) and its groups.
    fn part_view<'a>(&'a self, p: Part<'a>, searching: bool) -> Element<'a, Message> {
        let folded = self.folded.contains(p.key) && !searching;
        let title = if p.title_as_is { p.title.to_string() } else { t(p.title) };
        let key = p.key;
        let fold_btn: Element<'a, Message> = if searching {
            Space::new().width(30.0).height(30.0).into()
        } else {
            button(container(icon_hover(if folded { "chevside" } else { "chev" }, 14.0, MUTED, 2.0, TEXT)).center(Length::Fill))
                .width(30.0)
                .height(30.0)
                .padding(0)
                .style(|_, st| {
                    let hover = matches!(st, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: Some(Background::Color(if hover { PANEL_2 } else { Color::TRANSPARENT })),
                        text_color: if hover { TEXT } else { MUTED },
                        border: Border { color: LINE, width: line(1.0), radius: 7.0.into() },
                        ..Default::default()
                    }
                })
                .on_press(Message::Fold(key))
                .into()
        };
        let head = row![
            tile(p.icon, 34.0, 9.0, 18.0, false),
            column![words(title, 17.0, TEXT, 600), tx(p.sub, 12.5, MUTED, 400)].spacing(2).width(Length::Fill),
            fold_btn
        ]
        .spacing(12)
        .align_y(MID);
        let mut c = column![head].spacing(16);
        if !folded {
            let mut body = column![].spacing(18);
            for g in p.groups {
                let mut gc = column![].spacing(8);
                if !g.title.is_empty() {
                    gc = gc.push(h3(g.title));
                }
                for it in g.items {
                    gc = gc.push(match it {
                        Item::Note(_, el) => el,
                        Item::Card(us) => card(us),
                        // (Google's card is gone: the three left fill their lines two by two, the last one whole)
                        Item::Grid(us) => grid(us.into_iter().map(|u| u.el).collect(), 250.0, 10.0).last_wide().into(),
                    });
                }
                let gel: Element<'a, Message> = match g.id {
                    Some(id) => container(gc).id(grp_id(id)).into(),
                    None => gc.into(),
                };
                body = body.push(gel);
            }
            c = c.push(body);
        }
        c.into()
    }

    // ---- the tabs on the left ----

    /// The logo, "Settings" and the program's name (`.rail-head`)
    fn name<'a>(&self) -> Element<'a, Message> {
        let (a, b) = (tx("Settings", 15.0, TEXT, 600).line_height(1.3).no_wrap(), tx("Arabic Church Assistant", 11.5, MUTED, 400).line_height(1.3).no_wrap());
        let w = a.natural().max(b.natural());
        row![logo(30.0), column![a, b].width(w)].spacing(10).align_y(MID).into()
    }
    /// what the button that leaves Settings says
    fn back(&self) -> &'static str {
        if self.shell.desktop() { "Close settings" } else { "← Back to the console" }
    }

    fn rail<'a>(&'a self, width: f32, gone: Vec<&'static str>, found: Vec<&'static str>) -> Element<'a, Message> {
        responsive(move |size| self.rail_in(width, size.height, &gone, &found)).into()
    }
    /// `width`: the room there is in it
    fn rail_in<'a>(&'a self, width: f32, height: f32, gone: &[&str], found: &[&str]) -> Element<'a, Message> {
        // (styles.css' `.rail { align-items: center }` met this one: its lists, the line over "On the right" and its foot
        // are as wide as their words, in the middle of the rail)
        let head = container(self.name()).padding(Padding { top: 0.0, right: 8.0, bottom: 18.0, left: 8.0 });

        let main: Vec<Tab> = self
            .parts_meta()
            .into_iter()
            .map(|(key, icon, title)| Tab { key, icon, title, hint: self.hint(key), on: self.cur[0] == key, gone: gone.contains(&key), found: false })
            .collect();
        let side: Vec<Tab> = SIDE_FIND
            .iter()
            .map(|(key, icon, title, _)| Tab { key, icon, title: t(title), hint: String::new(), on: self.cur[1] == *key, gone: false, found: found.contains(key) })
            .collect();

        let title = caps("On the right", 11.0, RAIL_H, 0.08).no_wrap();
        let tw = title.natural();
        let right = container(column![hline(LINE), container(title).padding(Padding { top: 14.0, ..Padding::ZERO })].width(tw))
            .padding(Padding { top: 12.0, right: 6.0, bottom: 8.0, left: 6.0 });

        let back = self.back();
        let saves = tx("Changes save by themselves", 12.5, MUTED, 400);
        // (in a narrow rail its words take two lines)
        let bw = (words(t(back), 13.0, TEXT, 500).natural() + 24.0 + 2.0 * line(1.0)).max(15.0 + saves.natural().ceil()).min(width - 24.0 - 12.0);
        let foot = column![
            hline(LINE),
            container(
                column![
                    btn_wide(t(back), B::Link, false, None, None, Length::Fill, Some(Message::Close)),
                    row![dot(7.0, GREEN), saves].spacing(8).align_y(MID)
                ]
                .spacing(12)
            )
            .padding(Padding { top: 12.0, right: 6.0, bottom: 0.0, left: 6.0 })
        ]
        .width(bw + 12.0);

        let mid = |e: Element<'a, Message>| container(e).center_x(Length::Fill);
        let upper = column![mid(head.into()), self.tabs(main, width), mid(right.into()), self.tabs(side, width)].spacing(4);
        let around = Padding { top: 18.0, right: 0.0, bottom: 14.0, left: 0.0 };
        if height >= 683.0 {
            column![upper, Space::new().height(Length::Fill), mid(foot.into())].padding(around).height(Length::Fill).into()
        } else {
            // (a window too low for all of it: it scrolls, with no bar)
            scrollable(column![upper, mid(foot.into())].spacing(4).padding(around))
                .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::hidden()))
                .style(scroll_bars)
                .height(Length::Fill)
                .into()
        }
    }

    /// A list of tabs, all as wide as its widest (or as the rail lets them), each with its gold bar 12 px before it.
    fn tabs<'a>(&'a self, list: Vec<Tab>, room: f32) -> Element<'a, Message> {
        let w = list.iter().map(Tab::natural).fold(0.0, f32::max).min(room - 24.0);
        let mut c = column![];
        for tb in list {
            let bar = container(Space::new().width(3.0).height(18.0)).style({
                let on = tb.on;
                move |_| iced::widget::container::Style {
                    background: Some(Background::Color(if on { GOLD } else { Color::TRANSPARENT })),
                    border: Border { radius: border::Radius { top_left: 0.0, top_right: 2.0, bottom_right: 2.0, bottom_left: 0.0 }, ..Default::default() },
                    ..Default::default()
                }
            });
            c = c.push(container(row![container(bar).width(12.0), self.tab(tb, w), Space::new().width(12.0)].align_y(MID)).padding(Padding { bottom: 2.0, ..Padding::ZERO }));
        }
        // (12 px of the rail's own room on each side, for the bar)
        container(c).center_x(Length::Fill).into()
    }

    fn tab<'a>(&'a self, tb: Tab, w: f32) -> Element<'a, Message> {
        let wants = tb.natural();
        let Tab { key, on, gone, found, .. } = tb;
        let behind = gone.then_some(BAR);
        let c = |c: Color| if let Some(b) = behind { over(c, 0.4, b) } else { c };
        let (title, hint) = tb.words();
        let icon = icon(tb.icon, 17.0, c(if on { GOLD } else { MUTED }));
        let hw = hint.natural().min(84.0);
        // (with nothing to say, its room between is still there; not in a narrow rail, where the title needs it)
        let mut r = row![icon, title.color(c(tb.color())).cut()].spacing(11).align_y(MID);
        if hw > 0.0 || w >= wants {
            r = r.push(hint.color(c(RAIL_H)).cut().width(hw.max(0.01)));
        }
        button(container(r).center_y(36.0))
            .height(36.0)
            .width(w)
            .padding(Padding { left: 12.0, right: 10.0, ..Padding::ZERO })
            .style(move |_, st| {
                let hover = matches!(st, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: Some(Background::Color(if on { GOLD_SOFT } else if hover { WHITE_04 } else { Color::TRANSPARENT })),
                    text_color: TEXT,
                    border: Border { color: if found { Color { a: 0.55, ..GOLD } } else { Color::TRANSPARENT }, width: if found { line(1.0) } else { 0.0 }, radius: 7.0.into() },
                    ..Default::default()
                }
            })
            .on_press(Message::Tab(key))
            .into()
    }

    /// hints(): what each tab says about its part
    fn hint(&self, key: &str) -> String {
        match key {
            "language" => if str_of(self.s.get("uiLang")) == "ar" { "العربية".into() } else { "English".into() },
            "engine" => t(provider_name(&str_or(&self.s, "speechProvider", "google"))),
            "english" => en_current(&self.s, self.en_list.as_ref()).0,
            "detection" => {
                let on = ["autoShow", "readAlong", "navFollow", "catchQuotes", "autoShowQuotes", "songFollow"].iter().filter(|k| is_on(&self.s, k)).count();
                t(&format!("{on} on"))
            }
            "videos" => t(if is_on(&self.s, "videoDetect") { "On" } else { "Off" }),
            "display" => t(background_name(&str_of(self.s.get("background")))),
            "screens" => if self.shell.desktop() && !truthy(self.s.get("displayId")) { t("Auto") } else { String::new() },
            "about" => self.version.clone(),
            _ => String::new(),
        }
    }
}

/// A tab on the left.
pub(crate) struct Tab {
    key: &'static str,
    icon: &'static str,
    title: String,
    hint: String,
    on: bool,
    /// the search found nothing in its part
    gone: bool,
    /// the search found its part (on the right)
    found: bool,
}
impl Tab {
    fn color(&self) -> Color {
        if self.on || self.found { TAB_ON } else { SOFT }
    }
    fn words(&self) -> (T, T) {
        (words(self.title.clone(), 13.5, self.color(), if self.on { 600 } else { 500 }), words(self.hint.clone(), 12.0, RAIL_H, 400))
    }
    /// how wide it is by itself: the icon, the title and what it says (84 px at most), 11 px between them
    fn natural(&self) -> f32 {
        let (title, hint) = self.words();
        12.0 + 17.0 + 11.0 + title.natural() + 11.0 + hint.natural().min(84.0) + 10.0
    }
}

/// A column that scrolls by itself, its bar in its own room beside what it holds.
fn scrolled<'a>(inner: Element<'a, Message>, id: &'static str, n: usize) -> Element<'a, Message> {
    scrollable(inner)
        .id(id)
        .on_scroll(move |v| Message::Scrolled(n, v))
        .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(BAR_W).scroller_width(6).spacing(0)))
        .style(column_bars)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// `.card`: its rows, 6 px between them; a row's line reaches 1 px into that room.
pub(crate) fn card<'a>(us: Vec<U<'a>>) -> Element<'a, Message> {
    let mut c = column![];
    for (i, u) in us.into_iter().enumerate() {
        let room = match i {
            0 => 12.0 + line(1.0) - if u.lined { 1.0 } else { 0.0 },
            _ if u.joined => 0.0,
            _ => 6.0 - if u.lined { 1.0 } else { 0.0 },
        };
        c = c.push(container(u.el).padding(Padding { top: room, ..Padding::ZERO }).width(Length::Fill));
    }
    let b = line(1.0);
    container(c).width(Length::Fill).padding(Padding { top: 0.0, right: 14.0 + b, bottom: 12.0 + b, left: 14.0 + b }).style(card_box).into()
}

/// The page's rows, for the table in NOTES.md and the tests: its part, the i18n key of its label, the setting it
/// changes, its control, when it shows, and what changing it sends.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub part: &'static str,
    pub label: &'static str,
    pub key: &'static str,
    pub control: &'static str,
    pub shown: &'static str,
    pub sends: &'static str,
}
const fn r(part: &'static str, label: &'static str, key: &'static str, control: &'static str, shown: &'static str, sends: &'static str) -> Row {
    Row { part, label, key, control, shown, sends }
}
const SAVE: &str = "POST /api/settings {key: value} 250 ms after the last change";

/// Every row of the page, in its order.
pub fn rows() -> Vec<Row> {
    vec![
        r("language", "Menus and help", "uiLang", "seg en/ar", "always", "POST /api/settings {uiLang} at once; then the screen speaks it"),
        r("language", "Tutorial", "", "button", "always", "what waits is saved first; Shell::show_tutorial"),
        r("engine", "Speech engine", "", "status + Restart it + Show its log", "always", "POST /api/speech/restart (no body), the button off 3 s"),
        r("engine", "Speech recognition", "speechProvider", "cards local/auto/soniox", "always (Google left out)", SAVE),
        r("engine", "Need help setting up Soniox? Press here", "", "button", "speechProvider not soniox and not local", "Shell::soniox_steps"),
        r("engine", "Soniox key", "sonioxKey", "key: saved chip + Change key, or field + Save key", "speechProvider = soniox", "POST /api/english/keys {sonioxKey}"),
        r("engine", "Tell it the Bible book names and hymn titles", "speechHints", "switch (on by default)", "speechProvider = soniox", SAVE),
        r("engine", "Need help with Soniox?", "", "button Open the steps", "speechProvider = soniox", "Shell::soniox_steps"),
        r("engine", "Listen for the words on the screen", "speechPhrases", "switch (on by default)", "the model on this PC listens (local, or auto where it runs)", SAVE),
        r("engine", "How strongly", "speechBoost", "slider 0.5-2.5 step 0.25", "as above; dim while speechPhrases is off", SAVE),
        r("engine", "Microphones / This PC's sound", "inputKind, micName, speakerName", "list with a level meter", "always (This PC's sound hidden when devices.loopback is false)", "POST /api/speech/input {kind, name}"),
        r("engine", "A phone's microphone", "", "row in the list above: the QR code of the phone's page opens under it", "always", "POST /api/mic/link {action: open}"),
        r("engine", "Language", "listenLang", "seg auto/ar/en", "always", SAVE),
        r("engine", "End of a sentence", "pause", "slider 0.3-1.2 step 0.05", "always", SAVE),
        r("engine", "Voice sensitivity", "sensitivity", "slider 0.2-0.8 step 0.05", "always", SAVE),
        r("engine", "Microphone volume", "autoGain", "switch", "always", SAVE),
        r("engine", "Skip the microphone's own noise removal", "micRaw", "switch (on by default)", "Windows", SAVE),
        r("engine", "This microphone cannot skip it", "", "button Open Windows' sound settings", "Windows, its driver has no raw sound (inputState.raw false)", "Shell::sound_panel()"),
        r("engine", "Record what is listened to", "recordService", "switch", "always", SAVE),
        r("engine", "Keep the recordings for", "recordKeepWeeks", "stepper 1-52", "always; dim while recordService is off", SAVE),
        r("engine", "Send statistics to help app development", "sendReports", "switch (on by default)", "always", SAVE),
        r("engine", "Open a folder", "", "buttons History / Logs / Recordings", "always", "Shell::open_folder(history|logs|recordings)"),
        r("english", "English on screen", "englishVersion, apiBibleId, apiBibleAbbr", "box + list with a search", "always", "POST /api/settings at once; then John 3:16 tried (POST /api/english/test after 400 ms) for ESV with a key and API.Bible"),
        r("english", "English quotes", "englishForEnglish", "switch (on by default)", "always", SAVE),
        r("english", "ESV key", "esvKey", "key + Test", "englishVersion = esv", "POST /api/english/keys {esvKey}; Test: POST /api/english/test"),
        r("english", "API.Bible key", "apiBibleKey", "key + Test", "englishVersion = apibible, or no API.Bible key yet", "POST /api/english/keys {apiBibleKey}; Test: POST /api/english/test"),
        r("detection", "Auto-show", "autoShow", "switch", "always", SAVE),
        r("detection", "Follow the reading", "readAlong", "switch (on by default)", "always", SAVE),
        r("detection", "Move on as each verse ends", "readEnd", "switch (on by default)", "always; dim while readAlong is off", SAVE),
        r("detection", "How early", "readLead", "slider 0-3 step 0.25", "always; dim while readAlong or readEnd is off", SAVE),
        r("detection", "Follow “next verse”", "navFollow", "switch (on by default)", "always", SAVE),
        r("detection", "Follow the song", "songFollow", "switch", "always", SAVE),
        r("detection", "When the next slide goes up", "songEarly", "slider -2-4 step 0.5", "always; dim while songFollow is off", SAVE),
        r("detection", "Catch quotes", "catchQuotes", "switch (on by default)", "always", SAVE),
        r("detection", "Auto-show quotes", "autoShowQuotes", "switch", "always; dim while catchQuotes is off", SAVE),
        r("detection", "How exact a quote must be", "quoteMatch", "slider 1-5 step 1", "always; dim while catchQuotes or autoShowQuotes is off", SAVE),
        r("detection", "Show a quote while it is still being said", "quoteLive", "switch (on by default)", "always; dim while catchQuotes or autoShowQuotes is off", SAVE),
        r("detection", "Card only (Clear this list)", "cardOnly", "button", "cardOnly not empty", "POST /api/settings {cardOnly: []}"),
        r("detection", "Set prayers", "", "a row each: words, Ignore/Card only/Show passage, verse, Turn off, ✕", "always", "Save: POST /api/phrases {phrases}; Back to the built-in list (asked first): POST /api/phrases {reset: true}"),
        r("videos", "Playlists", "", "a row each: ↻ Refresh, Remove", "always", "POST /api/videos/refresh (no body); Remove (asked first): POST /api/videos/remove {id}"),
        r("videos", "Add a playlist", "", "field + Add", "always", "POST /api/videos/add {url}"),
        r("videos", "Detect titles", "videoDetect", "switch (on by default)", "always", SAVE),
        r("videos", "Play automatically", "videoAutoPlay", "switch", "always; dim while videoDetect is off", SAVE),
        r("videos", "Play each hymn by itself only once", "videoPlayOnce", "switch (on by default)", "always; dim while videoDetect or videoAutoPlay is off", SAVE),
        r("videos", "YouTube account", "", "buttons Sign in / Sign out", "always (not in the old page)", "Shell::youtube_account(true | false)"),
        r("display", "Slide style", "slideLook", "seg own/tasbe7na", "always", SAVE),
        r("display", "Arabic font", "font", "tiles with a sample (Amiri shows as Noto Naskh)", "always", SAVE),
        r("display", "Tashkeel", "tashkeel", "switch (on by default)", "always", SAVE),
        r("display", "Text size", "textSize", "slider 0.6-1.6 step 0.05", "always", SAVE),
        r("display", "Boldness", "textBold", "slider 0-2 step 0.1 (1: the font's own bold)", "always", SAVE),
        r("display", "Line spacing", "lineSpacing", "slider 0.7-1.3 step 0.05", "always", SAVE),
        r("display", "Song name under the words", "showSongName", "switch (on by default)", "always", SAVE),
        r("display", "English underneath", "showEnglish", "switch", "always", SAVE),
        r("display", "Layout", "layout", "seg full/lower", "always", SAVE),
        r("display", "Background", "background", "swatches dark/black/light/transparent/green", "always", SAVE),
        r("display", "Effect", "transition", "chips rise/fade/slideup/slide/zoom/none", "always", "POST /api/settings; the preview plays it"),
        r("display", "Speed", "transitionMs", "slider 100-2000 step 50", "always; dim while transition = none", SAVE),
        r("display", "See it", "", "button ▶ Try it in the preview", "always", "the preview plays the change (replays() counts up)"),
        r("screens", "Show the display on", "displayId", "select: Automatic + Shell::displays()", "the desktop program", SAVE),
        r("screens", "Open the display when the app starts", "displayAutoOpen", "switch (on by default)", "the desktop program", SAVE),
        r("screens", "Reference after the verse", "showReference", "switch (on by default)", "always", SAVE),
        r("screens", "Chromecast or a smart TV", "", "button Cast the display", "always", "Shell::open_in_browser(\"/cast\")"),
        r("screens", "A TV that takes a screen without a cable", "", "words (Mac or Windows)", "always", "nothing"),
        r("about", "Arabic Church Assistant", "", "version + The app’s page ↗", "always", "Shell::open_external(GitHub releases)"),
        r("about", "Update by itself when a new version is out", "autoUpdate", "switch (on by default)", "Updates hidden when /api/update says off", SAVE),
        r("about", "Check for updates", "", "Check now / Restart now / Open the download page", "as above", "POST /api/update/check, then GET /api/update (every 3 s while busy); POST /api/update/restart"),
        r("feedback", "Write to the developer", "", "form: A problem / An idea, words, email", "always", "POST /api/feedback {kind, text, email}"),
        r("remote", "From any network", "", "switch + QR + Copy link + New link", "on this PC (else greyed)", "POST /api/tunnel {action: start|stop|renew}"),
        r("viewer", "Show it on the screen", "", "QR + link + Copy link + button", "when there is a link", "POST /api/links/show {kind: viewer}"),
    ]
}

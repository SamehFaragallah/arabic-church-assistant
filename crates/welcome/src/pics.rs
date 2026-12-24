//! The pictures of the app in the tutorial (7 Dec 2026, the user: "show images to explain things, especially the
//! search bar"): drawn like the app, left to right as the app is, with gold rings and numbers that match the steps
//! under them (`.wc-pic`, `.wm-*`); the phone's Live tab, Settings' Ideas and problems, and Settings → Speech
//! recognition for the last Soniox step.
use crate::look::*;
use crate::snap::{Flex, T, flow, grid, line, normal_line, rtl_line};
use crate::text::{self, Text};
use crate::view::El;
use crate::widgets::{Corner, Part, crop, dashed_box, mark};
use aca_ui::fonts::PLEX_ARABIC;
use aca_ui::{Align, Dir};
use iced::widget::{Space, column, container, pin, row, stack, svg};
use iced::{Alignment, Color, ContentFit, Length, Padding, Rectangle};

/// Words in a picture: kept to the left as the app is laid out (`dir="ltr"`), in the letters of the box the picture is in
/// (`ar`); words in two languages read from the left («يوحنا ٣: ١٦ · John 3:16», as the page had it), Arabic alone from
/// the right (its full stop at its end, not before its first word as the page had it)
fn pw(s: &str, size: f32, color: Color, weight: u16, ar: bool) -> T {
    let dir = if has_arabic(s) && s.chars().any(|c| c.is_ascii_alphabetic()) { Dir::Ltr } else { Dir::Auto };
    tx(s, size, color, weight, ar, dir).align(Align::Left)
}
/// …as wide as they are, on one line
fn pn(s: &str, size: f32, color: Color, weight: u16, ar: bool) -> El<'static> {
    pw(s, size, color, weight, ar).no_wrap().shrink().into()
}

/// `.wm-btn`: a button in a picture (gold edge when ringed)
fn wm_btn(label: &str, h: f32, size: f32, gold_btn: bool, ring: bool, ar: bool) -> container::Container<'static, crate::Message> {
    let (bg, edge, fg, w) = if gold_btn { (GOLD, GOLD, ON_GOLD, 600) } else { (PANEL_2, if ring { GOLD } else { LINE_2 }, TEXT, 400) };
    container(pn(label, size, fg, w, ar)).center_y(h).padding(pad(0.0, 10.0, 0.0, 10.0)).style(boxed(bg, edge, R))
}

/// The search in the top bar, and its list of results (stepSearch)
pub fn search(t: &'static Text, ar: bool) -> El<'static> {
    let p = &t.pic;
    let arabic = aca_ui::fonts::font(PLEX_ARABIC, 400);
    // the top bar: the listening pill, the search box (badge 1), the projector's pill
    let pill = |items: Vec<El<'static>>| -> El<'static> {
        container(row(items).spacing(6).align_y(Alignment::Center)).center_y(30).padding(pad(0.0, 10.0, 0.0, 10.0)).style(boxed(Color::TRANSPARENT, LINE_2, R)).into()
    };
    // (`.wm-q` reads right to left: the words at its right, the caret after them, on their left)
    let q = row![sp(), shape(1, 18.0, TEXT, 0.0), tx("الرب راعي", 15.0, TEXT, 400, true, Dir::Rtl).line_height(normal_line(arabic, 15.0)).shrink()]
        .spacing(1)
        .align_y(Alignment::Center)
        .width(Length::Fill);
    let slash = pw("/", 11.0, SOFT, 500, ar).line_height(16.0 / 11.0).shrink();
    let kbd = container(slash).center_x(18).padding(pad(0.0, 4.0, 0.0, 4.0)).style(boxed(PANEL_2, LINE_2, 3.0));
    let field = container(row![icon("search", 15.0, MUTED, 1.8), q, kbd].spacing(8).align_y(Alignment::Center))
        .width(Length::Fill)
        .max_width(400)
        .center_y(34)
        .padding(pad(0.0, 10.0, 0.0, 10.0))
        .style(boxed(FIELD, GOLD, R));
    let field = mark(field).rings(&[(4.0, GOLD_20)], R).badge(badge(ar, 1), Corner::TopLeft, true);
    let bar = container(
        row![
            pill(vec![shape(7, 7.0, RED, 3.5), pn("AR", 12.0, SOFT, 400, ar)]),
            container(field).center_x(Length::Fill),
            pill(vec![pn(p.projector, 12.0, SOFT, 400, ar), shape(7, 7.0, GREEN, 3.5)]),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .center_y(52.0 - line(1.0))
    .padding([0.0, 14.0])
    .width(Length::Fill)
    .style(fill_in(BAR, [true, true, false, false]));
    // the list under it
    let asked = tx("«الرب راعي»", 13.0, TEXT, 500, true, Dir::Auto).line_height(normal_line(arabic, 13.0)).no_wrap().shrink();
    let dhead = container(row![pn(p.results_for, 12.0, MUTED, 400, ar), asked, sp(), pn(p.counts, 12.0, MUTED, 400, ar)].spacing(6).align_y(Alignment::Center))
        .padding([9.0, 14.0])
        .width(Length::Fill);
    let sec = |c: Color, label: &'static str, small: Option<&'static str>| -> El<'static> {
        let space = if has_arabic(label) { 0.0 } else { 0.3 / 11.0 };
        let mut items: Vec<El<'static>> = vec![shape(8, 8.0, c, 2.0), pw(label, 11.0, MUTED, 600, ar).spaced(space).no_wrap().shrink().into()];
        if let Some(s) = small {
            // (right after the label, cut where the column ends)
            items.push(tx(s, 11.0, MUTED, 500, ar, Dir::Auto).cut().shrink().into());
        }
        container(row(items).spacing(8).align_y(Alignment::Center)).padding(Padding { top: 8.0, right: 8.0, bottom: 4.0, left: 8.0 }).width(Length::Fill).into()
    };
    let col = |kids: Vec<El<'static>>| -> El<'static> {
        column(kids).spacing(2).padding(Padding { top: 4.0, right: 8.0, bottom: 10.0, left: 8.0 }).width(Length::Fill).into()
    };
    let col1 = col(vec![
        sec(TEAL, p.lyrics, None),
        result("الرب راعي فلا يعوزني شيء", "الرَّبُّ رَاعِيَّ فَلَا يُعْوِزنِي شَيْء · فِي مَرَاعٍ خُضْرٍ يُرْبِضُنِي", p.show_words, Opts { on: true, ring: Some(2), sub_ar: true, ..Opts::default() }, ar),
        result("الرب راعي مكفيني", "الرب راعيَّ مكفيني · وفايض بالخير", p.show_words, Opts { sub_ar: true, ..Opts::default() }, ar),
        sec(GOLD, p.bible, None),
        result("اَلرَّبُّ رَاعِيَّ فَلاَ يُعْوِزُنِي شَيْءٌ.", "مزمور ٢٣: ١ · Psalm 23:1", p.show, Opts { verse: true, ..Opts::default() }, ar),
    ]);
    let col2 = col(vec![
        sec(RED, p.youtube, Some(p.searched_as)),
        result("ترنيمة الرب راعي فلا يعوزني شيء - كلمات", "4:31", p.play, Opts { thumb: Some(hex(0x1c2b33)), ring: Some(3), ..Opts::default() }, ar),
        result("الرب راعي مكفيني | كلمة ولحن", "5:02", p.play, Opts { thumb: Some(hex(0x2e2a1f)), ..Opts::default() }, ar),
        result(p.more, p.more_sub, p.open, Opts::default(), ar),
    ]);
    // (two halves; the line between them is the second's edge)
    let cols = row![col1, container(row![vline(LINE_2), col2]).width(Length::Fill)];
    let drop = container(column![dhead, hline(LINE_2), cols]).width(Length::Fill).padding(line(1.0)).style(shadowed(PANEL, LINE_2, RADIUS, 12.0, 30.0, 0.45));
    let pic = column![bar, hline(LINE), container(drop).padding(Padding { top: 10.0, right: 12.0, bottom: 12.0, left: 12.0 })];
    container(crop(pic, None)).width(Length::Fill).padding(line(1.0)).style(boxed(BG, LINE, RADIUS)).into()
}

#[derive(Default)]
struct Opts {
    on: bool,
    ring: Option<u32>,
    sub_ar: bool,
    verse: bool,
    thumb: Option<Color>,
}

/// `.wm-row`: a result (a video's picture, its title and the words under it, its button). Both lines keep to the side the
/// first one starts at (`dir="auto"`), and are cut with "…" where the button is.
fn result(main: &'static str, sub: &'static str, btn: &'static str, o: Opts, ar: bool) -> El<'static> {
    let mut items: Vec<El<'static>> = Vec::new();
    if let Some(c) = o.thumb {
        let play = svg(crate::icons::play()).width(14).height(14).style(|_, _| svg::Style { color: Some(TEXT) });
        items.push(container(play).center_x(72).center_y(40).style(fill(c, 3.0)).into());
    }
    let dir = dir_of(rtl_line(main));
    let a = if o.verse { naskh(main, 15.0, TEXT, 1.7) } else { tx(main, 14.0, TEXT, 600, true, dir) };
    let s = if o.sub_ar { naskh(sub, 13.0, MUTED, 1.6) } else { tx(sub, 12.0, MUTED, 400, ar, dir) };
    items.push(column![a.cut(), s.cut()].width(Length::Fill).into());
    let b = wm_btn(btn, 28.0, 12.0, false, o.ring.is_some(), ar);
    items.push(match o.ring {
        Some(n) => ringed(b, R, true, ar, Some(n)),
        None => b.into(),
    });
    let (bg, edge) = if o.on { (GOLD_09, GOLD_40) } else { (Color::TRANSPARENT, Color::TRANSPARENT) };
    container(row(items).spacing(8).align_y(Alignment::Center)).padding(pad(6.0, 8.0, 6.0, 8.0)).width(Length::Fill).style(boxed(bg, edge, R)).into()
}

/// The Images view: the rail, the library with its drop zone and pictures, the picture with the part on the screen
/// (stepImages)
pub fn images(t: &'static Text, ar: bool) -> El<'static> {
    let p = &t.pic;
    let ri = |ic: &'static str, label: &'static str, on: bool| -> El<'static> {
        let fg = if on { GOLD } else { MUTED };
        let c = container(column![icon(ic, 15.0, fg, 1.8), pn(label, 10.0, fg, if on { 600 } else { 400 }, ar)].spacing(2).align_x(Alignment::Center))
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(fill(if on { GOLD_12 } else { Color::TRANSPARENT }, R));
        if on { ringed(c, R, false, ar, Some(1)) } else { c.into() }
    };
    // (six of 36 px, 2 px between them; in a low window they share what there is)
    let items =
        column![ri("live", p.live, false), ri("book", p.bible2, false), ri("music", p.lyrics2, false), ri("video", p.videos, false), ri("image", p.images, true), ri("list", p.plan, false)].spacing(2);
    let rail = container(container(items).max_height(6.0 * 36.0 + 5.0 * 2.0))
    .width(84.0 - line(1.0))
    .height(Length::Fill)
    .padding([8.0, 6.0])
    .style(fill_in(BAR, [true, false, false, true]));
    let head = |items: Vec<El<'static>>| -> El<'static> {
        column![container(row(items).spacing(6).align_y(Alignment::Center)).center_y(36.0 - line(1.0)).padding([0.0, 10.0]).width(Length::Fill), hline(LINE)].into()
    };
    let upload = container(row![icon("upload", 11.0, TEXT, 2.2), pn(p.upload, 11.0, TEXT, 500, ar)].spacing(4).align_y(Alignment::Center))
        .center_y(24)
        .padding(pad(0.0, 8.0, 0.0, 8.0))
        .style(boxed(PANEL_2, LINE_2, R));
    let lib_head = head(vec![pn(p.images, 12.0, TEXT, 600, ar), pn("4", 12.0, MUTED, 400, ar), sp(), upload.into()]);
    let dz_in = container(column![icon("upload", 15.0, GOLD, 1.8), pw(p.drop, 11.0, SOFT, 400, ar).align(Align::Center)].spacing(3).align_x(Alignment::Center))
        .width(Length::Fill)
        .center_y(58)
        .padding(pad(0.0, 6.0, 0.0, 6.0))
        .style(fill(GOLD_05, R));
    let dz = badged(stack![dz_in, dashed_box(GOLD, R)], ar, 2);
    let tile_of = |inner: El<'static>, bg: Color| -> El<'static> { container(inner).width(Length::Fill).height(57).clip(true).style(fill(bg, 3.0)).into() };
    let hills = |sun: bool| -> El<'static> { svg(crate::icons::hills(sun)).width(Length::Fill).height(Length::Fill).content_fit(ContentFit::Fill).into() };
    // (.wm-poster: three lines, the first wider and lighter: 70 % and 50 % of the tile)
    let bar_of = |part: u16, h: f32, c: Color| -> El<'static> { row![shape(Length::FillPortion(part), h, c, 2.0), Space::new().width(Length::FillPortion(10 - part))].into() };
    let poster = column![bar_of(7, 5.0, hex(0xc9a77a)), bar_of(5, 4.0, hex(0x7d6a54)), bar_of(5, 4.0, hex(0x7d6a54))].spacing(5).padding([0.0, 12.0]);
    let circle = container(Space::new()).width(26).height(26).style(|_| container::Style { border: bd(hex(0x8f6fa0), 3.0, 13.0), ..Default::default() });
    let tiles = column![
        row![
            ringed(tile_of(hills(true), hex(0x2b3440)), 3.0, false, ar, Some(3)),
            tile_of(container(poster).center_y(Length::Fill).into(), hex(0x3a2f24))
        ]
        .spacing(8),
        row![tile_of(hills(false), hex(0x23382f)), tile_of(container(circle).center(Length::Fill).into(), hex(0x34283a))].spacing(8),
    ]
    .spacing(8);
    // (cut at its bottom in a low window, its pictures as high as they are)
    let lib = container(crop(column![lib_head, column![dz, tiles].spacing(10).padding(10)], None)).width(230.0 - line(1.0)).height(Length::Fill).style(fill(PANEL, 0.0));
    // the picture chosen: the part of it on the screen
    let seg_span = |s: &'static str, on: bool| -> El<'static> {
        container(pn(s, 11.0, if on { GOLD } else { MUTED }, if on { 600 } else { 500 }, ar)).padding([2.0, 8.0]).style(fill(if on { GOLD_16 } else { Color::TRANSPARENT }, 3.0)).into()
    };
    let seg = container(row![seg_span(p.whole, false), seg_span(p.part, true)].spacing(2)).padding(pad(2.0, 2.0, 2.0, 2.0)).style(boxed(BG, LINE_2, R));
    let frame_head = head(vec![pn("announcements.png", 12.0, TEXT, 600, ar), sp(), seg.into()]);
    let label = container(pw(p.on_screen, 10.0, ON_GOLD, 600, ar).line_height(1.6).no_wrap().shrink()).padding([0.0, 6.0]).style(fill(GOLD, 0.0));
    let part = Part { part: Rectangle { x: 92.0, y: 14.0, width: 150.0, height: 84.0 }, color: GOLD, veil: Color { a: 0.45, ..Color::BLACK } };
    let pv = container(stack![hills(true), part, pin(label).x(92.0 + line(2.0)).y(14.0 + line(2.0))]).width(256).height(144).clip(true).style(fill(hex(0x2b3440), 2.0));
    let stage = container(pv).center(Length::Fill).style(fill(STAGE, 0.0));
    let sq = |s: &'static str| -> El<'static> { container(pn(s, 11.0, SOFT, 400, ar)).center(22).style(boxed(Color::TRANSPARENT, LINE_2, R)).into() };
    let slider = container(row![shape(30, 3.0, GOLD, 1.5), sp()]).width(70).height(3).style(fill(LINE_2, 1.5));
    let tbar = container(
        row![sq("−"), slider, sq("+"), pn("190%", 11.0, MUTED, 400, ar), sp(), wm_btn(p.crop, 26.0, 11.0, false, false, ar), wm_btn(p.show_on, 26.0, 11.0, true, false, ar)]
            .spacing(8)
            .align_y(Alignment::Center),
    )
    .center_y(40.0 - line(1.0))
    .padding([0.0, 10.0])
    .width(Length::Fill);
    let frame = container(column![frame_head, stage, hline(LINE), tbar]).width(Length::Fill).height(Length::Fill).style(fill_in(PANEL, [false, true, true, false]));
    let app = row![rail, vline(LINE), lib, vline(LINE), frame];
    // (262 px high with its border; in a low window lower, as far as the picture in its middle lets it, then cut)
    let edges = 2.0 * line(1.0);
    container(crop(app, Some((36.0 + 144.0 + 40.0, 262.0 - edges)))).width(Length::Fill).padding(line(1.0)).style(boxed(BG, LINE, RADIUS)).into()
}

/// `.wc-tl`: the languages a phone can translate into
pub fn languages(t: &'static Text, ar: bool) -> El<'static> {
    let title = hrow(ar, vec![icon("globe", 15.0, GOLD, 1.8), words(t.langs_title, 13.0, TEXT, 600, ar).shrink().into()]).spacing(8).align_y(Alignment::Center);
    let title = container(title).width(Length::Fill).align_x(if ar { Alignment::End } else { Alignment::Start });
    let chip = |s: &str, on: bool, more: bool| -> El<'static> {
        let fg = if on { GOLD } else if more { MUTED } else { SOFT };
        let edge = if on { GOLD } else if more { Color::TRANSPARENT } else { LINE_2 };
        container(tx(s, 12.0, fg, 400, ar, Dir::Auto).line_height(1.5).no_wrap().shrink())
            .padding(pad(2.0, 8.0, 2.0, 8.0))
            .style(boxed(if on { GOLD_SOFT } else { Color::TRANSPARENT }, edge, R))
            .into()
    };
    let mut chips: Vec<(Flex, El<'static>)> = text::CHIPS.iter().map(|c| (Flex::Own, chip(c, *c == "Español", false))).collect();
    chips.push((Flex::Own, chip(t.langs_more, false, true)));
    // (left to right as on the phone: `dir="ltr"`)
    let note = words(t.langs_note, 12.0, MUTED, 400, ar);
    container(column![title, flow(chips, 6.0, 6.0), note].spacing(10)).padding(pad(14.0, 14.0, 14.0, 14.0)).width(Length::Fill).style(boxed(BG, LINE, RADIUS)).into()
}

/// The viewer's Live tab on a phone (`.wc-phone`)
pub fn phone(t: &'static Text, ar: bool) -> El<'static> {
    let p = &t.pic;
    // (the gold line of the open tab is inside its box, at its bottom)
    let tab = |s: &'static str, on: bool| -> El<'static> {
        let under = if on { 2.0 } else { 0.0 };
        let w = container(pn(s, 12.0, if on { GOLD } else { MUTED }, 600, ar)).center_x(Length::Fill).padding(Padding { top: 8.0, bottom: 8.0 - under, ..Padding::ZERO });
        let mut c = column![w].width(Length::Fill);
        if on {
            c = c.push(shape(Length::Fill, 2.0, GOLD, 0.0));
        }
        c.into()
    };
    let tabs = column![row![tab(p.screen, false), tab(p.live, true)], hline(LINE)];
    let sel = container(row![pn("Español", 11.0, TEXT, 500, ar), icon("chev", 11.0, TEXT, 2.2)].spacing(6).align_y(Alignment::Center))
        .center_y(28)
        .padding([0.0, 8.0])
        .style(fill(PANEL_2, R));
    let tl = container(row![icon("globe", 13.0, GOLD, 1.8), pn(p.translate_into, 11.0, MUTED, 600, ar), sp(), sel].spacing(6).align_y(Alignment::Center))
        .center_y(38)
        .padding(pad(0.0, 4.0, 0.0, 10.0))
        .width(Length::Fill)
        .style(boxed(Color::TRANSPARENT, GOLD, R));
    let said = |time: &'static str, ar_: &'static str, latin: Option<&'static str>, es: &'static str, verse: bool| -> El<'static> {
        let mut c = column![pw(time, 10.0, if verse { GOLD } else { MUTED }, if verse { 600 } else { 400 }, ar)].spacing(3);
        let a = naskh(ar_, if verse { 14.0 } else { 16.0 }, TEXT, 1.6);
        c = c.push(if verse { a.cut() } else { a });
        if let Some(l) = latin {
            c = c.push(pw(l, 11.0, MUTED, 400, ar));
        }
        c = c.push(pw(es, 13.0, SAID, 400, ar));
        let (bg, edge) = if verse { (GOLD_08, GOLD_LINE) } else { (PANEL, LINE) };
        container(c).padding(pad(9.0, 10.0, 9.0, 10.0)).width(Length::Fill).style(boxed(bg, edge, RADIUS)).into()
    };
    let lines = column![
        said("10:42", "الله محبة", Some("Allah mahabba"), "Dios es amor.", false),
        said("10:42", "وهو يحبنا كما نحن", None, "Y él nos ama tal como somos.", false),
        said("يوحنا ٣: ١٦ · John 3:16", "لأَنَّهُ هكَذَا أَحَبَّ اللهُ الْعَالَمَ", None, "Porque Dios amó tanto al mundo…", true),
    ]
    .spacing(8)
    .padding(Padding { top: 6.0, right: 10.0, bottom: 14.0, left: 10.0 });
    let screen = container(column![tabs, container(tl).padding(Padding { top: 10.0, right: 10.0, bottom: 4.0, left: 10.0 }), lines])
        .padding(Padding { top: 22.0, ..Padding::ZERO })
        .width(Length::Fill)
        .style(fill(BG, 21.0));
    container(screen).width(236).padding(pad(8.0, 8.0, 8.0, 8.0)).style(boxed(PHONE, LINE_2, 28.0)).into()
}

/// Help: where Settings is, and its Write to the developer (`.wc-fig`)
pub fn help(t: &'static Text, ar: bool) -> El<'static> {
    let step = |n: u32, s: &'static str| -> El<'static> { hrow(ar, vec![num(ar, n), words(s, 13.0, SOFT, 400, ar).into()]).spacing(8).align_y(Alignment::Center).into() };
    // the console's top bar, its right end: the projector's button and Settings (ringed)
    let tb = container(row![icon("monitor", 14.0, SOFT, 1.8), pn(t.projector, 12.0, SOFT, 400, ar), shape(6, 6.0, GREEN, 3.0)].spacing(6).align_y(Alignment::Center))
        .center_y(32)
        .padding(pad(0.0, 10.0, 0.0, 10.0))
        .style(boxed(Color::TRANSPARENT, LINE_2, R));
    let gear = container(icon("sliders", 16.0, TEXT, 1.8)).center(34).style(|_| container::Style { border: bd(GOLD, 2.0, R), ..Default::default() });
    // (both pictures as tall as each other, as tall as their words need: 7 Dec 2026, a fixed height cut off the Write to
    // the developer button when the line above it took two lines)
    let bar = container(row![sp(), tb, mark(gear).rings(&WC_RING, R)].spacing(8).align_y(Alignment::Center))
        .width(Length::Fill)
        .center_y(Length::Fill)
        .padding(pad(0.0, 12.0, 0.0, 12.0))
        .style(boxed(BAR, LINE, R));
    // Settings' Ideas and problems, its button ringed
    let wbtn = container(words(t.write, 12.0, TEXT, 400, ar).no_wrap().shrink())
        .center_y(26)
        .padding([0.0, 10.0 + line(2.0)])
        .style(|_| container::Style { background: Some(iced::Background::Color(PANEL_2)), border: bd(GOLD, 2.0, R), ..Default::default() });
    let secb = column![words(t.section_note, 11.0, MUTED, 400, ar), mark(wbtn).rings(&WC_RING, R)]
        .spacing(8)
        .padding([8.0, 12.0])
        .width(Length::Fill)
        .align_x(if ar { Alignment::End } else { Alignment::Start });
    let sec = container(column![container(words(t.section, 12.0, TEXT, 600, ar)).padding([7.0, 12.0]), hline(LINE), secb])
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(line(1.0))
        .style(boxed(PANEL, LINE, R));
    let mut two: Vec<El<'static>> = vec![column![step(1, t.one), bar].spacing(10).into(), column![step(2, t.two), sec].spacing(10).into()];
    if ar {
        two.reverse();
    }
    let caption = words(t.caption, 12.0, MUTED, 400, ar);
    container(column![grid(two, 300.0, 16.0).tall(), caption].spacing(16)).padding(pad(16.0, 16.0, 16.0, 16.0)).width(Length::Fill).style(boxed(BG, LINE, RADIUS)).into()
}

/// The last Soniox step: Settings → Speech recognition drawn, Soniox chosen (badge 1), the key and Save key (badge 2)
pub fn settings(t: &'static Text, ar: bool) -> El<'static> {
    let g = &t.guide;
    let ch = |k: usize| -> El<'static> {
        let (title, sub) = g.choices[k];
        let on = k + 1 == g.choices.len();
        let c = container(column![pw(title, 12.0, if on { GOLD } else { TEXT }, 600, ar), pw(sub, 11.0, if on { SOFT } else { MUTED }, 400, ar)].spacing(2))
            .padding(pad(7.0, 10.0, 7.0, 10.0))
            .width(Length::Fill)
            .style(boxed(if on { GOLD_12 } else { PANEL_2 }, if on { GOLD } else { LINE_2 }, R));
        if on { badged(c, ar, 1) } else { c.into() }
    };
    // (two by two as the page had them, and Soniox across: as Settings itself shows them now)
    let chs = grid((0..g.choices.len()).map(ch).collect(), 200.0, 8.0).last_wide();
    let dots = tx("••••••••••••••••••••", 13.0, SOFT, 400, ar, Dir::Auto).spaced(0.2).no_wrap().shrink();
    let field = container(dots).width(Length::Fill).center_y(32).padding(pad(0.0, 10.0, 0.0, 10.0)).clip(true).style(boxed(BG, LINE_2, R));
    let save = ringed(wm_btn(g.set_save, 32.0, 12.0, false, true, ar), R, true, ar, Some(2));
    let key = row![field, save].spacing(8).align_y(Alignment::Center);
    container(column![pw(g.set_title, 13.0, TEXT, 600, ar), chs, key, pw(g.set_then, 11.0, MUTED, 400, ar)].spacing(10))
        .padding(pad(14.0, 16.0, 14.0, 16.0))
        .width(Length::Fill)
        .max_width(560)
        .style(boxed(PANEL, LINE_2, RADIUS))
        .into()
}

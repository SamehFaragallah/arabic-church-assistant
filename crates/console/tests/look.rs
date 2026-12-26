//! The look, where a number says it (NOTES.md, "The look"): the top bar's outlined buttons, the small picture of a slide
//! in a song's card, the gold tags in the transcript, the cards' coloured starts, the red dot, Arabic lines from the
//! right; the menus and questions over the page; and that a console with nothing new asks for no frame of its own.
mod common;
use aca_console::*;
use aca_console::ui::{self, El};
use aca_ui::fonts;
use aca_ui::theme as th;
use common::*;
use iced::advanced::layout::{Limits, Node};
use iced::advanced::widget::Tree;
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::{Color, Size};
use serde_json::json;
use std::sync::{Arc, Mutex};

const W: f32 = 1536.0;
const H: f32 = 821.0;

/// one of these tests at a time: the language is the whole program's, and one of them changes it
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    aca_ui::i18n::set_lang(aca_ui::i18n::Lang::En);
    g
}
fn rgb(c: Color) -> [u8; 3] {
    let [r, g, b, _] = c.into_rgba8();
    [r, g, b]
}
fn px(i: &image::RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let p = i.get_pixel(x, y).0;
    [p[0], p[1], p[2]]
}
fn near(a: [u8; 3], b: [u8; 3], by: i32) -> bool {
    a.iter().zip(b).all(|(x, y)| (*x as i32 - y as i32).abs() <= by)
}
/// the places in x0..x1, y0..y1 whose colour is so
fn places(i: &image::RgbaImage, x: std::ops::Range<u32>, y: std::ops::Range<u32>, is: impl Fn([u8; 3]) -> bool) -> Vec<(u32, u32)> {
    y.flat_map(|y| x.clone().map(move |x| (x, y))).filter(|&(x, y)| is(px(i, x, y))).collect()
}
/// the three columns of the Live view at this size
const TRANSCRIPT: std::ops::Range<u32> = 80..594;
const DETECTED: std::ops::Range<u32> = 606..1120;
const ON_SCREEN: std::ops::Range<u32> = 1132..1524;

/// what the server answers here: a YouTube search, pictures, a day's history, the viewer's link
fn shots() -> Router {
    Arc::new(|m: &str, u: &str, _b: &serde_json::Value| {
        let path = u.split('?').next().unwrap_or("");
        match (m, path) {
            ("GET", "/api/youtube/search") => Some(Answer::Json(200, json!({ "videos": (0..7).map(|i| json!({ "id": format!("y{i}"), "title": "ترنيمة اشتياق قلبي - كلمات وموسيقى", "channel": "Taraoke.j", "duration": "4:12", "lyrics": true })).collect::<Vec<_>>() }))),
            ("GET", "/api/images") => Some(Answer::Json(200, json!({ "images": [{ "name": "a.png" }, { "name": "A long file name for a picture of the youth night.png" }, { "name": "c.png" }] }))),
            ("GET", p) if p.starts_with("/images/") => Some(Answer::Bytes(png(900, 1200, 40))),
            ("GET", "/api/links") => Some(Answer::Json(200, json!({ "links": [{ "kind": "viewer", "url": "http://192.168.1.20:5050/viewer", "web": false }] }))),
            _ => history_router(m, path),
        }
    })
}
/// hears a sentence as told
#[derive(Default)]
struct Ear(Arc<Mutex<Vec<Heard>>>);
impl Brain for Ear {
    fn final_text(&mut self, _t: &str, _late: bool, _seg: Option<f64>, _now: f64) -> Heard {
        self.0.lock().ok().and_then(|mut q| q.pop()).unwrap_or_default()
    }
}
fn hearing(st: &Stand) -> (Console, Arc<Mutex<Vec<Heard>>>) {
    let ear = Ear::default();
    let next = ear.0.clone();
    (console_with(st, Arc::new(TestShell::default()), Box::new(ear)), next)
}
fn hear(c: &mut Console, next: &Mutex<Vec<Heard>>, said: &str, h: Heard) {
    next.lock().expect("the ear").push(h);
    event(c, "transcript", json!({ "text": said, "final": true }));
    timers(c);
}
fn verse_card(auto: bool) -> Card {
    let r = VRef::new(43, 3, Some(16), None);
    Card { id: 0, label: r.label(), label_en: r.label_en(), r, source: "reference".into(), probable: false, time: 1.766e12, also_in: vec![], fuzzy: false, auto: Some(auto), held: None, partial: false, match_info: None, shown: false, planned: false }
}

#[test]
fn the_top_bar_has_its_boxes() {
    let _one = alone();
    let st = stand(no_extra());
    let mut c = console(&st);
    let i = Page::new(W, H).draw(&mut c);
    // 48 px with its line
    assert_eq!(px(&i, 900, 47), rgb(th::BAR_LINE));
    assert_eq!(px(&i, 900, 46), rgb(th::BAR));
    // at 12 px down no word is in the way: the two sides of each box (listen, microphone, Automatic, Hold, the search,
    // Display options, Settings)
    let sides: Vec<u32> = places(&i, 180..1536, 12..13, |c| c == rgb(th::LINE_2)).into_iter().map(|p| p.0).collect();
    assert_eq!(sides.len(), 14, "{sides:?}");
    // (each filled, but Hold)
    let fills: Vec<[u8; 3]> = sides.chunks(2).map(|s| px(&i, s[0] + 3, 12)).collect();
    for (k, f) in fills.iter().enumerate() {
        let want = match k {
            3 => th::BAR,
            4 => th::FIELD,
            _ => th::RAISED,
        };
        assert_eq!(*f, rgb(want), "box {k}");
    }
}

/// (the page put everything under one another below 1,100 px; here the three columns stay, drawn smaller in a window under
/// 1,180 px, and the app's name leaves a narrow bar: by the window's width alone, or the buttons would jump when "Start
/// listening" becomes "Listening")
#[test]
fn a_narrow_window_keeps_the_search() {
    let _one = alone();
    let st = stand(no_extra());
    let mut c = console(&st);
    for (w, h) in WINDOWS {
        let k = zoom(w, h);
        assert!(w / k >= ROOM.0 - 0.1 && h / k >= ROOM.1 - 0.1 && (0.75..=1.0).contains(&k), "{w} x {h}: {k}");
        let i = Page::new(w / k, h / k).draw(&mut c);
        let sides: Vec<u32> = places(&i, 40..(w / k) as u32, 12..13, |c| c == rgb(th::LINE_2)).into_iter().map(|p| p.0).collect();
        assert_eq!(sides.len(), 14, "{w} x {h}: {sides:?}");
        // (its hint's words need 326)
        assert!(sides[9] - sides[8] >= 330, "{w} x {h}: the search box is {} px", sides[9] - sides[8]);
    }
    let mut p = Page::new(1280.0, 650.0);
    let start = |i: image::RgbaImage| places(&i, 40..200, 12..13, |c| c == rgb(th::LINE_2) || c == rgb(th::RED_LINE)).first().map(|p| p.0);
    let before = start(p.draw(&mut c));
    event(&mut c, "speech", json!({ "state": "ready", "listening": true, "device": "cpu" }));
    assert_eq!(start(p.draw(&mut c)), before, "the button that was pressed stays where it was");
}

/// the viewer's code among the pictures and in the On screen column at once
#[test]
fn a_code_shows_in_two_places() {
    let _one = alone();
    let links: Router = Arc::new(|_m: &str, u: &str, _b: &serde_json::Value| (u == "/api/links").then(|| Answer::Json(200, json!({ "links": [{ "kind": "viewer", "url": "http://192.168.1.20:5050/viewer", "web": false }] }))));
    let st = stand(links);
    let mut c = console(&st);
    act(&mut c, Message::Frame(FrameMsg::View(View::Images)));
    timers(&mut c);
    let black = |c: &mut Console| {
        let i = Page::new(W, H).draw(c);
        [80..594, ON_SCREEN].map(|x| places(&i, x, 60..800, |c| c == [0, 0, 0]).len())
    };
    let one = black(&mut c);
    act(&mut c, Message::Screen(ScreenMsg::Sect(2)));
    timers(&mut c);
    let two = black(&mut c);
    assert!(one[0] > 2000 && two[0] == one[0] && two[1] > one[1] + 1000, "{one:?}, then {two:?}");
}

#[test]
fn a_song_card_shows_the_slide_small() {
    let _one = alone();
    let st = stand(no_extra());
    let (mut c, next) = hearing(&st);
    let song = json!({ "id": 101, "title": "اشتياق قلبي", "author": "فريق التسبيح", "src": 2, "at": 2, "slides": 5, "mini": ["هللويا هللويا", "لك المجد"], "sub": "Heard in the chorus · 5 slides" });
    let card = Act::SongCard(json!({ "key": "l:101", "op": "new", "song": song, "meta": "Song lyrics", "heard": "Heard: “هللويا”", "time": 1.766e12 }));
    let before = Page::new(W, H).draw(&mut c);
    hear(&mut c, &next, "هللويا هللويا لك المجد", Heard { acts: vec![card], ..Heard::default() });
    let i = Page::new(W, H).draw(&mut c);
    // the display's own dark blue (#1d2230 to #0b0d12), which nothing else in that column has
    let blue = |c: [u8; 3]| c[0] < 31 && c[2] >= c[0] + 7;
    // (its rows and columns: those with many such places; the edges of coloured words have a few)
    let span = |i: &image::RgbaImage| {
        let p = places(i, DETECTED, 56..740, blue);
        let many = |at: Vec<u32>, least: usize| {
            let mut n = std::collections::BTreeMap::new();
            at.into_iter().for_each(|k| *n.entry(k).or_insert(0usize) += 1);
            let k: Vec<u32> = n.into_iter().filter(|x| x.1 >= least).map(|x| x.0).collect();
            k.first().copied().unwrap_or(0)..k.last().map_or(0, |x| x + 1)
        };
        (many(p.iter().map(|p| p.0).collect(), 30), many(p.iter().map(|p| p.1).collect(), 50))
    };
    assert_eq!(span(&before), (0..0, 0..0));
    let (x, y) = span(&i);
    assert_eq!((x.len(), y.len()), (112, 63), "a 16:9 picture, 112 px wide");
    // (its lines in it: light words on the dark)
    assert!(places(&i, x, y, |c| c[0] > 120).len() > 60, "the slide's words");
}

#[test]
fn a_verse_heard_is_tagged_and_carded() {
    let _one = alone();
    let st = stand(no_extra());
    let (mut c, next) = hearing(&st);
    let auto = |a: bool| Heard { found: vec![verse_card(a)], acts: vec![Act::Card(verse_card(a))], ..Heard::default() };
    hear(&mut c, &next, "نقرا من انجيل يوحنا الاصحاح الثالث والعدد السادس عشر", auto(true));
    let i = Page::new(W, H).draw(&mut c);
    // the tag after the sentence: a gold line round a gold tint
    let line = rgb(th::over(th::GOLD_LINE, th::over(th::GOLD_SOFT, th::PANEL)));
    let tag = places(&i, TRANSCRIPT, 100..300, |c| near(c, line, 3));
    let (w, h) = (tag.iter().map(|p| p.0).max().unwrap_or(0) + 1 - tag.iter().map(|p| p.0).min().unwrap_or(0), tag.iter().map(|p| p.1).max().unwrap_or(0) + 1 - tag.iter().map(|p| p.1).min().unwrap_or(0));
    assert!((50..=90).contains(&w) && (20..=28).contains(&h), "the tag's box is {w} x {h}");
    // the card: 4 px of green at its start (it went up by itself), orange when it stayed a card
    let start = |i: &image::RgbaImage, c: Color| {
        let p = places(i, DETECTED, 170..600, |x| near(x, rgb(c), 2));
        let (a, b) = (p.iter().map(|p| p.0).min().unwrap_or(0), p.iter().map(|p| p.0).max().unwrap_or(0));
        (p.len(), if p.is_empty() { 0 } else { b + 1 - a })
    };
    let (n, w) = start(&i, th::GREEN);
    assert!(n > 4 * 60 && w == 4, "green: {n} places, {w} px wide");
    let (mut c, next) = hearing(&st);
    hear(&mut c, &next, "نقرا من انجيل يوحنا الاصحاح الثالث والعدد السادس عشر", auto(false));
    let i = Page::new(W, H).draw(&mut c);
    let (n, w) = start(&i, th::ORANGE);
    assert!(n > 4 * 60 && w == 4, "orange: {n} places, {w} px wide");
    // a card made a moment before its verse was certain: the verse goes up by itself, and the card says so
    let (mut c, next) = hearing(&st);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64);
    let k = Card { time: now, held: Some("not enough of its words were heard clearly".into()), ..verse_card(false) };
    let up = Act::Show(k.r.clone(), "auto-quote".into());
    hear(&mut c, &next, "هكذا احب الله", Heard { found: vec![], acts: vec![Act::Card(k)], ..Heard::default() });
    assert!(start(&Page::new(W, H).draw(&mut c), th::ORANGE).0 > 4 * 60);
    hear(&mut c, &next, "لانه هكذا احب الله العالم حتى بذل ابنه الوحيد", Heard { found: vec![], acts: vec![up], ..Heard::default() });
    let i = Page::new(W, H).draw(&mut c);
    // (a card whose verse was shown is drawn paler)
    let pale = |c: Color| th::over(c.scale_alpha(0.62), th::PANEL);
    let (green, orange) = (start(&i, pale(th::GREEN)).0, start(&i, pale(th::ORANGE)).0);
    assert!(green > 4 * 60 && orange < 40, "green now: {green} green places, {orange} orange");
}

#[test]
fn a_red_dot_while_something_is_on_the_screen() {
    let _one = alone();
    let st = stand(no_extra());
    let mut c = console(&st);
    let red = |i: &image::RgbaImage| places(i, ON_SCREEN, 60..100, |c| near(c, rgb(th::RED), 6)).len();
    assert_eq!(red(&Page::new(W, H).draw(&mut c)), 0);
    event(&mut c, "screen", json!({ "type": "show", "ref": { "book": 43, "chapter": 3, "verse": 16 }, "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16" }));
    let n = red(&Page::new(W, H).draw(&mut c));
    assert!((12..=60).contains(&n), "a dot of 6 px, not {n} places");
}

#[test]
fn a_menu_opens_under_its_button_and_closes_beside_it() {
    let _one = alone();
    let st = stand(no_extra());
    let mut c = console(&st);
    let mut p = Page::new(W, H);
    p.draw(&mut c);
    let menu = |c: &Console| c.probe()["menu"].clone();
    let closed = menu(&c);
    p.click(&mut c, 425.0, 24.0);
    assert_ne!(menu(&c), closed, "the microphone's menu is open");
    let i = p.draw(&mut c);
    let line = places(&i, 380..420, 46..47, |c| c == rgb(th::LINE_2));
    assert!(line.len() > 20, "its line 6 px under the button");
    // a click on another tab closes it and opens the tab
    p.click(&mut c, 34.0, 142.0);
    assert_eq!(menu(&c), closed);
    assert_eq!(c.current_view(), View::Bible);
    // the question of the window's close button is never under a menu; Esc answers it
    p.click(&mut c, 425.0, 24.0);
    act(&mut c, Message::AskQuit(false));
    assert_eq!(menu(&c), closed);
    act(&mut c, Message::Key(Key::Named(Named::Escape), Modifiers::empty(), false));
    let i = p.draw(&mut c);
    assert!(places(&i, 500..1000, 300..560, |c| c == rgb(th::RED)).is_empty(), "the question is gone");
}

#[test]
fn nothing_new_no_frame() {
    let _one = alone();
    let st = stand(no_extra());
    let mut c = console(&st);
    let mut p = Page::new(W, H);
    for v in View::ALL {
        act(&mut c, Message::Frame(FrameMsg::View(v)));
        timers(&mut c);
        p.draw(&mut c);
        assert_eq!(p.frame(&mut c), iced::window::RedrawRequest::Wait, "{v:?}");
    }
    // while it listens the level draws it, ten times a second, and nothing asks for more
    event(&mut c, "speech", json!({ "state": "ready", "listening": true, "device": "cpu" }));
    p.draw(&mut c);
    assert_eq!(p.frame(&mut c), iced::window::RedrawRequest::Wait);
}

/// "Sign in to YouTube": a gold button beside the words and "Open it in the browser" after it, inside a laptop's window
/// (1536 x 800), up until it is pressed or closed or the video plays, whatever else is said or shown meanwhile
#[test]
fn youtubes_sign_in_stays_with_its_button() {
    let _one = alone();
    let st = stand(no_extra());
    let shell = Arc::new(TestShell::default());
    let mut c = console_with(&st, shell.clone(), Box::new(NoBrain));
    let refused = json!({ "id": "abc", "state": "error", "signIn": true, "message": "YouTube asks this computer to sign in before it plays videos." });
    let ask = |c: &mut Console| {
        event(c, "screen", json!({ "type": "video", "video": { "id": "abc", "title": "ترنيمة" } }));
        // (the display may say that it failed first, and why a moment later)
        event(c, "video-status", json!({ "id": "abc", "state": "error", "message": "The video could not be played." }));
        event(c, "video-status", refused.clone());
    };
    let gold = |c: &mut Console, p: &mut Page| {
        let i = p.draw(c);
        let g = places(&i, 20..1536, 50..110, |c| c == rgb(th::GOLD));
        (g.iter().map(|p| p.0).min().unwrap_or(0), g.iter().map(|p| p.0).max().unwrap_or(0), g.iter().map(|p| p.1).min().unwrap_or(0), g.len())
    };
    for l in ["en", "ar"] {
        event(&mut c, "settings", json!({ "uiLang": l }));
        ask(&mut c);
        // something else said, a verse on the screen, half a minute gone
        event(&mut c, "notice", json!({ "message": "Something else", "key": "x", "ms": 1000 }));
        event(&mut c, "screen", json!({ "type": "show", "ref": { "book": 43, "chapter": 3, "verse": 16 }, "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16" }));
        timers(&mut c);
        assert_eq!(c.banner_text().as_deref(), refused["message"].as_str(), "{l}");
        let mut p = Page::new(1536.0, 800.0);
        let (x0, x1, y, n) = gold(&mut c, &mut p);
        assert!(n > 2000 && x1 - x0 > 80 && x1 - x0 < 220 && x1 < 1500, "{l}: the button from {x0} to {x1}, {n} gold places");
        // (its words end 8 px before it, or begin 8 px after it in Arabic)
        let words = places(&p.draw(&mut c), if l == "en" { x0 - 20..x0 } else { x1 + 1..x1 + 21 }, y..y + 20, |c| c[0] > 120 && c[1] > 110);
        assert!(!words.is_empty(), "{l}: the words beside the button");
        // the second button: an outlined box 8 px after the gold one, which leaves the banner up
        let i = p.draw(&mut c);
        let sides: Vec<u32> = places(&i, 20..1490, y + 13..y + 14, |c| c == rgb(th::LINE_2)).into_iter().map(|p| p.0).collect();
        let (a, b) = (sides.first().copied().unwrap_or(0), sides.last().copied().unwrap_or(0));
        assert!(b - a > 80 && if l == "en" { a - x1 == 9 } else { x0 - b == 9 }, "{l}: the gold one from {x0} to {x1}, the other from {a} to {b}");
        p.click(&mut c, (a + b) as f32 / 2.0, y as f32 + 13.0);
        assert_eq!(shell.did().last().map(String::as_str), Some("external https://www.youtube.com/watch?v=abc"));
        assert!(c.banner_text().is_some());
        if l == "en" {
            p.click(&mut c, (x0 + x1) as f32 / 2.0, y as f32 + 13.0);
            assert_eq!(shell.did().last().map(String::as_str), Some("youtube sign-in"));
            assert_eq!(c.banner_text(), None);
        }
    }
    event(&mut c, "screen", json!({ "type": "video", "video": { "id": "abc", "title": "ترنيمة" } }));
    event(&mut c, "video-status", json!({ "id": "abc", "state": "playing", "time": 1, "duration": 100 }));
    assert_eq!(c.banner_text(), None);
    ask(&mut c);
    act(&mut c, Message::Screen(ScreenMsg::YtNotNow));
    assert_eq!(c.banner_text(), None);
}

/// Everything that takes room in the window: where it lies, and the list that scrolls it (None: it does not scroll)
#[derive(Default)]
struct Parts {
    next: Option<iced::Rectangle>,
    lists: Vec<iced::Rectangle>,
    parts: Vec<(iced::Rectangle, Option<iced::Rectangle>)>,
    /// lists that scroll sideways, or that are too low to be used
    odd: Vec<String>,
}
impl iced::advanced::widget::Operation for Parts {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
        // (straight after `scrollable`: what is in that list)
        let list = self.next.take();
        self.lists.extend(list);
        operate(self);
        if list.is_some() {
            self.lists.pop();
        }
    }
    fn container(&mut self, _id: Option<&iced::advanced::widget::Id>, b: iced::Rectangle) {
        self.parts.push((b, self.lists.last().copied()));
    }
    fn scrollable(&mut self, _id: Option<&iced::advanced::widget::Id>, b: iced::Rectangle, all: iced::Rectangle, _t: iced::Vector, _s: &mut dyn iced::advanced::widget::operation::Scrollable) {
        self.next = Some(b);
        if all.width > b.width + 1.0 {
            self.odd.push(format!("a list {} wide holds {}", b.width, all.width));
        }
        if b.height < 60.0 && all.height > b.height + 1.0 {
            self.odd.push(format!("a list only {} high", b.height));
        }
    }
}

/// Windows a laptop's screen leaves the console, at the screen's own scale, and what is drawn in them (`zoom`)
const WINDOWS: [(f32, f32); 9] = [(1366.0, 700.0), (1536.0, 790.0), (1280.0, 650.0), (1097.0, 565.0), (1093.0, 555.0), (960.0, 500.0), (900.0, 480.0), (1920.0, 1010.0), (2560.0, 1370.0)];

/// every tab, menu, question and banner in each of those windows, in both languages: no part of it outside the window
#[test]
fn nothing_is_out_of_the_window() {
    let _one = alone();
    let st = stand(shots());
    let (mut c, next) = hearing(&st);
    event(&mut c, "videos", library_fixture());
    let verse = json!({ "type": "show", "ref": { "book": 43, "chapter": 3, "verse": 16 }, "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16" });
    event(&mut c, "screen", verse);
    for q in ["رومية ٨: ٢٨", "مزمور ٢٣: ١-٣", "John 3:16"] {
        act(&mut c, Message::Live(LiveMsg::Search(q.into())));
        act(&mut c, Message::Live(LiveMsg::SearchSend));
    }
    let view = |v: View| Message::Frame(FrameMsg::View(v));
    let menu = |m: Menu| Message::Frame(FrameMsg::MenuToggle(m));
    let sounds = json!({ "solo": true, "duck": false, "volume": 80, "playing": [{ "n": 1, "id": "s1", "at": 12, "from": 0, "to": 300, "repeat": true, "going": false }],
        "sounds": (0..14).map(|i| json!({ "id": format!("s{i}"), "name": "موسيقى هادئة أثناء التقدمة والصلاة من أجل المرضى والمسافرين", "length": 300, "volume": 100, "fadeIn": 2.5, "fadeOut": 4, "repeat": true, "from": 0, "to": 300 })).collect::<Vec<_>>() });
    let states: Vec<(&str, Vec<Message>, Vec<Message>)> = vec![
        ("live", vec![view(View::Live)], vec![]),
        ("the microphone's menu", vec![menu(Menu::Input)], vec![Message::Frame(FrameMsg::MenusClose)]),
        ("Automatic", vec![menu(Menu::Auto)], vec![Message::Frame(FrameMsg::MenusClose)]),
        ("Display options", vec![menu(Menu::Display)], vec![Message::Frame(FrameMsg::MenusClose)]),
        ("a message", vec![Message::Screen(ScreenMsg::Sect(0))], vec![Message::Screen(ScreenMsg::Sect(0))]),
        ("the links", vec![Message::Screen(ScreenMsg::Sect(1))], vec![Message::Screen(ScreenMsg::Sect(1))]),
        ("the viewer", vec![Message::Screen(ScreenMsg::Sect(2))], vec![Message::Screen(ScreenMsg::Sect(2))]),
        ("books", vec![view(View::Bible)], vec![]),
        ("chapters", vec![Message::Bible(BibleMsg::Book(19))], vec![]),
        ("verses", vec![Message::Bible(BibleMsg::Chapter(23))], vec![Message::Bible(BibleMsg::Home)]),
        ("lyrics", vec![view(View::Lyrics), Message::Lyrics(LyMsg::Choose(0, -1))], vec![]),
        ("videos", vec![view(View::Hymns), Message::Videos(VidMsg::Input("اشتياق".into())), Message::Videos(VidMsg::Go)], vec![]),
        ("lists", vec![Message::Videos(VidMsg::Lists)], vec![Message::Videos(VidMsg::Lists)]),
        ("images", vec![view(View::Images), Message::Images(ImgMsg::Pick("a.png".into())), Message::Images(ImgMsg::Part)], vec![]),
        ("sounds", vec![view(View::Sounds), Message::Event(aca_client::Event { name: "sounds".into(), data: sounds }), Message::Sounds(SndMsg::Find("sad music".into()))], vec![Message::Sounds(SndMsg::Find(String::new()))]),
        ("a sound's options", vec![Message::Sounds(SndMsg::Options("s1".into()))], vec![Message::Sounds(SndMsg::Options("s1".into()))]),
        ("plan", vec![view(View::Plan)], vec![]),
        ("history", vec![view(View::History)], vec![]),
        ("cards at the corner", vec![view(View::Plan)], vec![view(View::Live)]),
        ("the top search", vec![view(View::Live), Message::Search(GsMsg::Input("اشتياق".into()))], vec![Message::Search(GsMsg::Close)]),
        ("a question", vec![Message::Videos(VidMsg::Remove("x".into(), "قائمة طويلة الاسم للتجربة".into()))], vec![Message::Frame(FrameMsg::Confirm(false))]),
        ("Quit", vec![Message::AskQuit(true)], vec![Message::Frame(FrameMsg::Quit(false))]),
    ];
    let mut wrong = vec![];
    let mut p = Page::new(W, H);
    for l in ["en", "ar"] {
        event(&mut c, "settings", json!({ "uiLang": l }));
        for (name, to, back) in &states {
            to.iter().for_each(|m| act(&mut c, m.clone()));
            timers(&mut c);
            if *name == "cards at the corner" {
                // (three found while another tab is open, and the speech model's own card)
                for v in [16, 17, 18] {
                    let mut k = verse_card(false);
                    k.r = VRef::new(43, 3, Some(v), None);
                    next.lock().expect("the ear").push(Heard { found: vec![k.clone()], acts: vec![Act::Card(k)], ..Heard::default() });
                    event(&mut c, "transcript", json!({ "text": "يوحنا", "final": true }));
                }
                event(&mut c, "model", json!({ "state": "running", "auto": true, "label": "Sameh's AI Speech Model", "modelMB": 120, "expectMB": 284 }));
                assert!(c.probe()["peeks"].as_u64() > Some(0));
            }
            for (w, h) in WINDOWS {
                // (with the two banners and the test bar over everything, as bad as it gets)
                for busy in [false, true] {
                    if busy {
                        event(&mut c, "screen", json!({ "type": "video", "video": { "id": "abc", "title": "ترنيمة طويلة الاسم جدًا للتجربة وفيها كلمات كثيرة" } }));
                        event(&mut c, "video-status", json!({ "id": "abc", "state": "error", "signIn": true, "message": "YouTube asks this computer to sign in before it plays videos." }));
                        event(&mut c, "speech", json!({ "state": "ready", "listening": true, "device": "cpu", "inputState": { "name": "USB Audio", "kind": "mic", "silent": true } }));
                        event(&mut c, "file", json!({ "state": "playing", "name": "2026-12-20 Sunday service with a long name.mp3", "t": 754, "dur": 3480 }));
                    }
                    let k = zoom(w, h);
                    p.size = Size::new(w / k, h / k);
                    p.frame(&mut c);
                    p.frame(&mut c);
                    let mut found = Parts::default();
                    p.look(&mut c, &mut found);
                    let win = iced::Rectangle::with_size(p.size);
                    let out = |b: &iced::Rectangle, r: &iced::Rectangle, down: bool| b.x < r.x - 1.0 || b.x + b.width > r.x + r.width + 1.0 || (down && (b.y < r.y - 1.0 || b.y + b.height > r.y + r.height + 1.0));
                    // (the app's name, left out of a narrow top bar, lies far off)
                    for (b, list) in found.parts.iter().filter(|(b, _)| b.width > 0.5 && b.height > 0.5 && b.x > -5000.0) {
                        if out(b, &win, list.is_none()) {
                            wrong.push(format!("{l} {name} in {w} x {h}{}: {b:?}", if busy { ", busy" } else { "" }));
                        }
                    }
                    wrong.extend(found.odd.iter().map(|o| format!("{l} {name} in {w} x {h}{}: {o}", if busy { ", busy" } else { "" })));
                    if busy {
                        event(&mut c, "file", json!(null));
                        event(&mut c, "speech", json!({ "state": "ready", "listening": false, "device": "cpu" }));
                        act(&mut c, Message::Screen(ScreenMsg::YtNotNow));
                    }
                }
            }
            back.iter().for_each(|m| act(&mut c, m.clone()));
        }
    }
    assert!(wrong.is_empty(), "{} parts: {:#?}", wrong.len(), &wrong[..wrong.len().min(20)]);
}

// ------------------------------------------------------------------ the pieces
fn lay<'a>(mut e: El<'a>, w: f32) -> Node {
    let mut t = Tree::new(&e);
    e.as_widget_mut().layout(&mut t, &renderer(), &Limits::new(Size::ZERO, Size::new(w, 1000.0)))
}
fn block<'a>(w: f32, h: f32) -> El<'a> {
    iced::widget::Space::new().width(w).height(h).into()
}
fn xs(n: &Node) -> Vec<(f32, f32, f32)> {
    n.children().iter().map(|c| (c.bounds().x, c.bounds().y, c.bounds().width)).collect()
}

#[test]
fn lines_of_parts() {
    let _one = alone();
    // words: from the left, from the right in Arabic, on another line with no room
    let three = || vec![block(40.0, 10.0), block(30.0, 10.0), block(50.0, 10.0)];
    assert_eq!(xs(&lay(ui::flow(three(), false, [0.0, 4.0]), 100.0)), [(0.0, 0.0, 40.0), (40.0, 0.0, 30.0), (0.0, 14.0, 50.0)]);
    assert_eq!(xs(&lay(ui::flow(three(), true, [0.0, 4.0]), 100.0)), [(60.0, 0.0, 40.0), (30.0, 0.0, 30.0), (50.0, 14.0, 50.0)]);
    // a slider that grows and a spacer: the last part at the end, or on a line of its own
    let bar = || vec![(block(20.0, 10.0), None), (ui::gap(0.0), Some(60.0)), (ui::sp(), Some(0.0)), (block(50.0, 20.0), None)];
    let n = lay(ui::wrap(bar(), [10.0, 10.0]), 200.0);
    assert_eq!((n.children()[3].bounds().x, n.size().height), (150.0, 20.0));
    let n = lay(ui::wrap(bar(), [10.0, 10.0]), 140.0);
    assert_eq!((n.children()[3].bounds().x, n.children()[3].bounds().y), (0.0, 20.0));
    // as many columns as fit, a row as tall as its tallest
    let n = lay(ui::auto_grid(vec![block(5.0, 10.0), block(5.0, 30.0), block(5.0, 12.0)], 90.0, [10.0, 6.0]), 200.0);
    assert_eq!(n.children().iter().map(|c| (c.bounds().x, c.bounds().y)).collect::<Vec<_>>(), [(0.0, 0.0), (105.0, 0.0), (0.0, 36.0)]);
}

#[test]
fn long_names_are_cut() {
    let _one = alone();
    fonts::load().expect("fonts");
    let name = "ترنيمة طويلة الاسم جدًا للتجربة وفيها كلمات كثيرة لا تتسع لها البطاقة";
    for w in [80.0, 160.0, 320.0] {
        let n = lay(ui::line(name, 14.0, 500, th::TEXT), w);
        assert!(n.size().width <= w + 0.5, "{} in {w}", n.size().width);
        assert!(n.size().height < 14.0 * 2.0, "one line");
    }
    let two = lay(ui::clamp(name, 2, |x| ui::words(x, 14.0, 500, th::TEXT).width(iced::Length::Fill)), 120.0);
    assert!((two.size().height - 2.0 * 14.0 * th::LINE_HEIGHT).abs() < 1.0, "two lines, not {}", two.size().height);
}

/// cosmic-text takes another font altogether for a weight a font has not got
#[test]
fn every_weight_is_one_the_font_has() {
    let _one = alone();
    fonts::load().expect("fonts");
    for w in [400, 500, 600, 700] {
        for f in [ui::ui_font(w), ui::plex_ar(w), ui::ar_font(w), ui::serif()] {
            let iced::font::Family::Name(name) = f.family else { panic!("a named font") };
            let has = fonts::weights_of(name);
            assert!(has.iter().any(|&x| fonts::weight_of(x) == f.weight), "{name} has {has:?}, not {:?} (asked: {w})", f.weight);
        }
    }
}

/// The Windows sign (a box with a cross in it) at every screen scale, the console's zoom in a small window among them,
/// wherever it lies, drawn both ways: as much of the cross as of the box. (iced painted an icon at its size rounded up and
/// showed it at its size rounded, without its middle row or column: vendor/README.md.)
#[test]
fn icons_are_whole_at_every_scale() {
    use iced::advanced::renderer::Headless;
    const CELL: f32 = 32.0;
    let sizes = [9.0f32, 10.0, 13.0, 15.0, 18.0, 20.0];
    // (each a tenth of a px further than the one before)
    let place = |i: usize, j: usize| (4.0 + i as f32 / 10.0, 4.0 + (i * 3 + j) as f32 % 10.0 / 10.0);
    let page = Size::new(CELL * 10.0, CELL * sizes.len() as f32);
    let draw = |r: &mut iced::Renderer, k: f32| {
        let mut out = (0, vec![]);
        // (twice: a picture may reach the graphics card a frame late)
        for _ in 0..2 {
            let mut col = iced::widget::Column::new();
            for (j, s) in sizes.iter().enumerate() {
                let cells = (0..10).map(|i| {
                    let (left, top) = place(i, j);
                    iced::widget::container(ui::icon("windows", *s, Color::WHITE)).width(CELL).height(CELL).padding(iced::Padding { left, top, right: 0.0, bottom: 0.0 }).into()
                });
                col = col.push(iced::widget::Row::with_children(cells));
            }
            let mut u = iced_runtime::UserInterface::build(El::from(col), page, Default::default(), r);
            u.draw(r, &th::theme(), &iced::advanced::renderer::Style { text_color: th::TEXT }, iced::mouse::Cursor::Unavailable);
            let (w, h) = ((page.width * k).round() as u32, (page.height * k).round() as u32);
            let px = r.screenshot(Size::new(w, h), k, Color::BLACK);
            out = (w as usize, px.chunks_exact(4).map(|p| p[0] as f32 / 255.0).collect::<Vec<f32>>());
        }
        out
    };
    // how much of the middle 28 % of it is covered: across, down
    let middle = |(w, v): &(usize, Vec<f32>), k: f32, i: usize, j: usize| -> [f32; 2] {
        let ((left, top), n) = (place(i, j), sizes[j] * k);
        let (x0, y0) = (((i as f32 * CELL + left) * k).round(), ((j as f32 * CELL + top) * k).round());
        let mut m = [0.0f32; 2];
        for y in -1..=(n as i32 + 1) {
            for x in -1..=(n as i32 + 1) {
                let ink = v.get((y0 as i32 + y) as usize * w + (x0 as i32 + x) as usize).copied().unwrap_or(0.0);
                for (q, at) in [x, y].into_iter().enumerate() {
                    // (the share of this point that lies in the middle)
                    let (a, b) = ((at as f32).max(n * 0.36), (at as f32 + 1.0).min(n * 0.64));
                    m[q] += ink * (b - a).clamp(0.0, 1.0);
                }
            }
        }
        m.map(|v| v / (n * n))
    };
    let mut bad = vec![];
    for backend in [None, Some("tiny-skia")] {
        let mut r = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(iced::Font::DEFAULT, iced::Pixels(13.0), backend)).expect("a renderer");
        let large = draw(&mut r, 8.0);
        for k in [1.0, 1.156, 1.25, 1.5, 1.627, 1.75, 2.0, 2.25, 2.5, 3.0] {
            let v = draw(&mut r, k);
            for (j, s) in sizes.iter().enumerate() {
                for i in 0..10 {
                    let (a, b) = (middle(&v, k, i, j), middle(&large, 8.0, i, j));
                    let off = (a[0] / b[0] - 1.0).abs().max((a[1] / b[1] - 1.0).abs());
                    if off > 0.3 {
                        bad.push((off, format!("{} {s} px, {i} at {k}", backend.unwrap_or("card"))));
                    }
                }
            }
        }
    }
    bad.sort_by(|a, b| b.0.total_cmp(&a.0));
    assert!(bad.is_empty(), "{} of 1200 are not whole: {:?}", bad.len(), &bad[..bad.len().min(24)]);
}

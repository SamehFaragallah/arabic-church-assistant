//! Pictures of each tab, in English and in Arabic, with real content, drawn with no window at all (iced's headless
//! renderer, as aca-display's display-shot does): crates/console/tests/shots/<tab>-<en|ar>.png, 1400x860.
mod common;
#[path = "../../settings/tests/common/fits.rs"]
mod fits;
#[path = "../../ui/tests/common/window.rs"]
mod window;
use aca_console::*;
use common::*;
use serde_json::{Value, json};
use std::path::PathBuf;

const W: f32 = 1400.0;
const H: f32 = 860.0;

/// The same state in windows of other sizes (23 Dec 2026): nothing hangs out of its box or lies on its neighbour; and drawn by
/// the processor step by step (the mouse over it, its lists scrolled) it is what it would be drawn from nothing.
fn holds(c: &mut Console, name: &str) {
    fits_in(c, name);
    stays_whole(c, name);
}
fn fits_in(c: &Console, name: &str) {
    aca_ui::fonts::load().expect("fonts");
    let r = fits::renderer();
    for (w, h) in [(1180.0, 600.0), (1280.0, 690.0), (1366.0, 700.0), (1536.0, 807.0), (1920.0, 1010.0), (2560.0, 1370.0)] {
        let n = fits::laid_out(&r, c.view(), iced::Size::new(w, h));
        // (what scrolls holds more than its height; what is left out for want of room stands far outside: widgets.rs, OUT)
        let f = fits::look(&n, &|b| b.height > 60.0, &|_| false);
        let wrong: Vec<String> = f.wrong.into_iter().filter(|x| !x.contains("-100") && !x.contains("-99")).collect();
        if std::env::var("ACA_FITS").is_ok() {
            wrong.iter().for_each(|x| println!("{name} {w}x{h}: {x}"));
        } else {
            assert!(wrong.is_empty(), "{name} {w}x{h}: {wrong:#?}");
        }
    }
}
fn stays_whole(c: &mut Console, name: &str) {
    for (w, h, scale) in [(1536.0f32, 807.0f32, 1.25f32), (1180.0, 600.0, 1.5)] {
        let mut win = window::Window::new(iced::Size::new(w, h), scale, aca_ui::fonts::font(aca_ui::fonts::PLEX, 400), aca_ui::theme::theme(), aca_ui::theme::BG);
        for i in 0..16 {
            let at = window::moved(40.0 + (i * 173) as f32 % (w - 60.0), 20.0 + (i * 97) as f32 % (h - 30.0));
            let said = win.frame(c.view(), &if i == 0 { vec![] } else { vec![at, window::wheel(if i < 11 { 83.0 } else { -121.0 })] });
            if let Some((n, r)) = win.left_behind() {
                window::save(&win.px, &std::env::temp_dir().join("aca-left-behind.png"));
                panic!("{name} {w}x{h} at {scale}: {n} points left behind in {r:?} after {i} steps");
            }
            // (only what the look of the parts asks: nothing is pressed)
            said.into_iter().for_each(|m| act(c, m));
        }
    }
}

fn shot(c: &mut Console, name: &str) {
    holds(c, name);
    pictured(c, name);
}
fn pictured(c: &mut Console, name: &str) {
    let img = Page::new(W, H).draw(c);
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("shots").join(format!("{name}.png"));
    let _ = std::fs::create_dir_all(out.with_file_name(""));
    image::DynamicImage::ImageRgba8(img).to_rgb8().save(&out).expect("saved");
}

/// The presentation that is open
const DECK: &str = "C:/Church/ترنيمة يا من تسمع الصلاة.pps";
/// what /api/pictures/link says
static LINK: std::sync::Mutex<Value> = std::sync::Mutex::new(Value::Null);

fn lang(c: &mut Console, l: &str) {
    event(c, "settings", json!({ "uiLang": l }));
}

// a service as it might be: listening, a verse up, a few sentences heard, cards, a plan
thread_local! {
    static NEXT: std::cell::RefCell<Option<std::sync::Arc<std::sync::Mutex<Vec<Act>>>>> = const { std::cell::RefCell::new(None) };
}
fn service(st: &Stand) -> Console {
    let brain = TestBrain::default();
    NEXT.with(|n| *n.borrow_mut() = Some(brain.next.clone()));
    let mut c = console_with(st, std::sync::Arc::new(TestShell::default()), Box::new(brain));
    event(&mut c, "videos", library_fixture());
    event(&mut c, "speech", json!({ "state": "ready", "listening": true, "device": "cpu", "model": "Sameh's AI Speech Model", "inputState": { "name": "Microphone (USB Audio)", "kind": "mic" } }));
    event(&mut c, "level", json!({ "db": -22, "speech": 0.9 }));
    for (t, f) in [
        ("نقرأ معا من انجيل يوحنا الاصحاح الثالث", true),
        ("لانه هكذا احب الله العالم حتى بذل ابنه الوحيد", true),
        ("لكي لا يهلك كل من يؤمن به بل تكون له الحياة الابدية", true),
    ] {
        event(&mut c, "transcript", json!({ "text": t, "final": f }));
    }
    event(&mut c, "transcript", json!({ "text": "لانه لم يرسل الله ابنه", "final": false }));
    for q in ["رومية ٨: ٢٨", "مزمور ٢٣: ١-٣", "John 3:16"] {
        act(&mut c, Message::Live(LiveMsg::Search(q.into())));
        act(&mut c, Message::Live(LiveMsg::SearchSend));
    }
    event(&mut c, "plan", json!({ "items": [
        { "kind": "verse", "book": 43, "chapter": 3, "verse": 16, "verseEnd": null, "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16" },
        { "kind": "verse", "book": 19, "chapter": 23, "verse": 1, "verseEnd": 3, "label": "مزمور ٢٣: ١-٣", "labelEn": "Psalm 23:1-3" },
        { "kind": "video", "id": "abc123", "title": "ترنيمة أبانا الذي في السموات" },
        { "kind": "verse", "book": 45, "chapter": 8, "verse": 28, "verseEnd": 30, "label": "رومية ٨: ٢٨-٣٠", "labelEn": "Romans 8:28-30" },
        { "kind": "deck", "path": DECK, "i": 2, "n": 7, "title": "ترنيمة يا من تسمع الصلاة" }
    ] }));
    event(&mut c, "screen", json!({ "type": "show", "ref": { "book": 43, "chapter": 3, "verse": 16 }, "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16" }));
    timers(&mut c);
    c
}

/// the hand-driven tabs (Lyrics, Videos, Images, History, the top search), each with what it would hold in a service
fn tabs(c: &mut Console, l: &str) {
    let verse = json!({ "type": "show", "ref": { "book": 43, "chapter": 3, "verse": 16 }, "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16" });
    // Lyrics: a song chosen, its third slide on the screen
    act(c, Message::Frame(FrameMsg::View(View::Lyrics)));
    act(c, Message::Lyrics(LyMsg::Search("".into())));
    timers(c);
    act(c, Message::Lyrics(LyMsg::Choose(0, -1)));
    event(c, "screen", json!({ "type": "lyrics", "song": { "id": 101, "title": "اشتياق قلبي", "slide": 2, "total": 5, "lines": ["هللويا هللويا", "لك المجد ×2"] } }));
    timers(c);
    shot(c, &format!("lyrics-{l}"));
    event(c, "screen", verse.clone());
    timers(c);
    // Videos: a YouTube search, one of ours playing
    act(c, Message::Frame(FrameMsg::View(View::Hymns)));
    act(c, Message::Videos(VidMsg::Input("ترنيمة اشتياق كلمه ولحن".into())));
    act(c, Message::Videos(VidMsg::Go));
    event(c, "screen", json!({ "type": "video", "video": { "id": "y3", "title": "ترنيمة يا من تسمع الصلاة" } }));
    shot(c, &format!("videos-{l}"));
    event(c, "screen", verse.clone());
    timers(c);
    // Images: the viewer's QR code among the pictures, one chosen and zoomed in on the screen
    act(c, Message::Frame(FrameMsg::View(View::Images)));
    act(c, Message::Images(ImgMsg::Pick("Easter sunrise.jpg".into())));
    act(c, Message::Images(ImgMsg::Zoom(200.0)));
    event(c, "screen", json!({ "type": "image", "image": { "name": "Easter sunrise.jpg", "zoom": 2, "x": 0.5, "y": 0.5 } }));
    act(c, Message::Images(ImgMsg::DragStart(10.0, 10.0)));
    act(c, Message::Images(ImgMsg::Drag(60.0, 30.0, 0.4)));
    act(c, Message::Images(ImgMsg::DragEnd));
    shot(c, &format!("images-{l}"));
    // … turned, and the QR code that adds pictures from a phone: being made, got for the first time, made larger, no internet,
    // no network at all
    act(c, Message::Images(ImgMsg::Turn));
    let link = |c: &mut Console, state: &str, message: &str, url: &str, lan: &str| {
        if let Ok(mut n) = LINK.lock() {
            *n = json!({ "state": state, "message": message, "url": url, "lan": lan });
        }
        event(c, "tunnel", json!({ "state": state, "message": message }));
    };
    let (web, lan) = ("https://quietest-rivers-nearby-mountainside.trycloudflare.com/add#abcdefghijklmnop", "http://192.168.1.20:5050/add");
    for (what, state, message, url, lan) in [
        ("starting", "starting", "Opening a temporary address on trycloudflare.com…", "", lan),
        ("getting", "starting", "Getting cloudflared from Cloudflare (once, about 40 MB)…", "", lan),
        ("slow", "starting", "Cloudflare is slow to open new links right now. It can take some minutes. The code comes by itself.", "", lan),
        ("slow-no-network", "starting", "Cloudflare is slow to open new links right now. It can take some minutes. The code comes by itself.", "", ""),
        ("no-internet", "error", "x", "", lan),
        ("no-network", "error", "x", "", ""),
        ("on", "on", "", web, lan),
    ] {
        link(c, state, message, url, lan);
        fits_in(c, &format!("images-link-{what}-{l}"));
        pictured(c, &format!("images-link-{what}-{l}"));
    }
    act(c, Message::Images(ImgMsg::PhoneBig));
    fits_in(c, &format!("images-link-large-{l}"));
    pictured(c, &format!("images-link-large-{l}"));
    act(c, Message::Images(ImgMsg::PhoneBig));
    event(c, "screen", verse.clone());
    timers(c);
    // PowerPoint: the files found, one of them open, its third slide on the screen and one slide left out of the show
    act(c, Message::Frame(FrameMsg::View(View::Decks)));
    act(c, Message::Decks(DeckMsg::Open(DECK.into())));
    (0..7).for_each(|i| act(c, Message::Decks(DeckMsg::Want(DECK.into(), i, 300.0))));
    event(c, "screen", json!({ "type": "image", "image": { "name": "deck~1~3.jpg", "zoom": 1, "x": 0.5, "y": 0.5, "deck": { "path": DECK, "name": "ترنيمة يا من تسمع الصلاة", "i": 2, "n": 7 } } }));
    timers(c);
    shot(c, &format!("decks-{l}"));
    event(c, "screen", verse.clone());
    timers(c);
    // History: today's service
    act(c, Message::Frame(FrameMsg::View(View::History)));
    act(c, Message::History(HistMsg::AllOpen));
    shot(c, &format!("history-{l}"));
    act(c, Message::History(HistMsg::AllOpen));
    // the top bar's search: a song's name, over the Live view
    act(c, Message::Frame(FrameMsg::View(View::Live)));
    act(c, Message::Search(GsMsg::Input("اشتياق".into())));
    timers(c);
    timers(c);
    shot(c, &format!("search-{l}"));
    act(c, Message::Search(GsMsg::Close));
    act(c, Message::Search(GsMsg::Input("".into())));
    // the cards the automatic part makes: a song heard, a hymn announced, one of our videos named
    let song = json!({ "id": 101, "title": "اشتياق قلبي", "author": "فريق التسبيح", "src": 2, "at": 2, "slides": 5, "chorus": true,
        "mini": ["هللويا هللويا", "لك المجد"], "sub": "Heard in the chorus · 5 slides" });
    let acts = vec![
        Act::VideoCard(json!({ "key": "v:v1", "op": "new", "video": { "id": "v1", "title": "ترنيمة أبانا الذي في السموات", "duration": "4:05", "channel": "كنيسة الرجاء" },
            "note": "Heard: “ترنيمة ابانا الذي”", "time": 1.766e12 })),
        Act::SongsCard(json!({ "key": "h:k", "op": "new", "badge": "Hymn announced", "heard": "ربي يسوع", "matches": versions("ربي يسوع أحبك من كل قلبي وأنا ماشي معاك", 2),
            "note": "The video database has 4 by that name: press Play on the one you want.", "time": 1.766e12 })),
        Act::SongsCard(json!({ "key": "h:k", "op": "song", "song": { "id": 103, "title": "ربي يسوع", "mini": ["ربي يسوع أحبك", "من كل قلبي"], "sub": "From slide 1 · 3 slides" }, "matches": [] })),
        Act::SongCard(json!({ "key": "l:101", "op": "new", "song": song, "meta": "فريق التسبيح · Song lyrics", "heard": "Heard: “هللويا هللويا لك المجد”, the chorus", "time": 1.766e12 })),
        Act::SongCard(json!({ "key": "l:101", "op": "video", "video": versions("اشتياق قلبي", 4)[0]["video"], "videos": versions("اشتياق قلبي", 4) })),
    ];
    let next = |acts: Vec<Act>| NEXT.with(|n| n.borrow().as_ref().map(|q| q.lock().map(|mut q| q.extend(acts)).is_ok()));
    next(acts);
    act(c, Message::Frame(FrameMsg::View(View::Live)));
    act(c, Message::Live(LiveMsg::Sim("نرنم معا ترنيمة ربي يسوع".into())));
    act(c, Message::Live(LiveMsg::SimSend));
    timers(c);
    shot(c, &format!("cards-{l}"));
    // «Show all» on the song's card
    let song = c.probe()["others"].as_array().and_then(|a| a.iter().find(|o| o["key"] == "l:101").and_then(|o| o["id"].as_u64())).unwrap_or(0);
    act(c, Message::Cards(CardMsg::All(song)));
    // a verse and a song from the same words: the verse's card on top, the song's under it
    let quote = Card { r: VRef::new(43, 1, Some(14), None), label: "يوحنا ١: ١٤".into(), label_en: "John 1:14".into(), source: "quote".into(), auto: Some(true), ..Card::default() };
    let both = json!({ "id": 104, "title": "الكلمة صار جسدا وحل بيننا ورأينا مجده", "author": "", "src": 0, "at": 0, "slides": 4, "chorus": false,
        "mini": ["الكلمة صار جسدا", "وحل بيننا"], "sub": "From slide 1 · 4 slides" });
    next(vec![
        Act::SongCard(json!({ "key": "l:104", "op": "new", "song": both, "meta": "Song lyrics", "heard": "Heard: “والكلمة صار جسدا وحل بيننا”", "time": 1.766e12 })),
        Act::Card(quote),
    ]);
    act(c, Message::Live(LiveMsg::Sim("والكلمة صار جسدا وحل بيننا".into())));
    act(c, Message::Live(LiveMsg::SimSend));
    timers(c);
    shot(c, &format!("cards-both-{l}"));
    // the Automatic menu, with its sliders
    act(c, Message::Frame(FrameMsg::MenuToggle(Menu::Auto)));
    shot(c, &format!("menu-automatic-{l}"));
    act(c, Message::Frame(FrameMsg::MenusClose));
    let ids: Vec<u64> = c.probe()["others"].as_array().map(|a| a.iter().filter_map(|o| o["id"].as_u64()).collect()).unwrap_or_default();
    for id in ids {
        act(c, Message::Cards(CardMsg::X(id)));
    }
}

/// a song's videos in each key, then two others
fn versions(name: &str, keys: usize) -> Value {
    let mut v: Vec<Value> = (1..=keys).map(|k| json!({ "video": { "id": format!("{name}{k}"), "title": format!("موسيقى ترنيمة {name} | طبقة{k} | توزيع بولس باسيلى (رابط الترنيمة فى الوصف)"), "playlist": "Boles Basely Music" } })).collect();
    v.push(json!({ "video": { "id": "v1", "title": format!("{name}- ترانيم كلمة ولحن"), "playlist": "ترانيم كلمة ولحن" } }));
    v.push(json!({ "video": { "id": format!("{name}9"), "title": format!("ترنيمة {name} موسيقى كاريوكي"), "playlist": "Taraoke.j" } }));
    json!(v)
}

/// what the server answers for the pictures: a YouTube search, pictures, a day's history
fn shots_router() -> Router {
    std::sync::Arc::new(|m: &str, u: &str, _b: &Value| {
        let path = u.split('?').next().unwrap_or("");
        let v = |id: &str, title: &str, ch: &str, d: &str, ly: bool| json!({ "id": id, "title": title, "channel": ch, "duration": d, "lyrics": ly });
        match (m, path) {
            ("GET", "/api/youtube/search") => Some(Answer::Json(200, json!({ "videos": [
                v("y1", "ترنيمة اشتياق قلبي - كلمات", "Taraoke.j", "4:12", true),
                v("y2", "اشتياق قلبي | كلمه ولحن | فريق التسبيح", "فريق التسبيح", "5:03", true),
                v("y3", "ترنيمة يا من تسمع الصلاة - كلمات", "Taraoke.j", "3:47", true),
                v("y4", "ترنيمة اشتياق - كاروكي", "ترانيم زمان", "4:40", true),
                v("v1", "ترنيمة أبانا الذي في السموات", "كنيسة الرجاء", "4:05", false),
                v("y5", "اشتياق قلبي - حفل الكنيسة", "قناة الحفلات", "6:30", false)
            ], "corrected": null }))),
            ("GET", "/api/images") => Some(Answer::Json(200, json!({ "images": [
                { "name": "Easter sunrise.jpg" }, { "name": "Welcome slide.png" }, { "name": "Offering.png" }, { "name": "Prayer requests.jpg" }, { "name": "Youth night.png" }
            ] }))),
            ("GET", "/api/decks") => {
                let f = |path: &str, name: &str, ext: &str, drive: &str, folder: &str, online: bool| json!({ "path": path, "name": name, "ext": ext, "modified": 1_640_000_000_000u64, "drive": drive, "folder": folder, "online": online });
                Some(Answer::Json(200, json!({ "files": [
                    f(DECK, "ترنيمة يا من تسمع الصلاة", "pps", "", "Church", false),
                    f("E:/a.pptx", "Sunday announcements", "pptx", "E: · SANDISK", "", false),
                    f("C:/b.ppt", "اجتماع الشباب والخدام يوم الجمعة من بعد صلاة الغروب وحتى نهاية اليوم الروحي الكبير", "ppt", "", "Youth", false),
                    f("C:/c.key", "Christmas play, the second act with every song in both languages (final, really final)", "key", "", "Keynote", false),
                    f("C:/d.pptx", "Conference", "pptx", "", "OneDrive", true)
                ], "more": true, "found": null, "searching": u.contains("n=5"), "seen": 1_234_567 })))
            }
            ("GET", "/api/decks/open") => Some(Answer::Json(200, json!({ "path": DECK, "name": "ترنيمة يا من تسمع الصلاة", "w": 960, "h": 720, "slides": (0..7).map(|i| json!({ "text": "", "hidden": i == 4 })).collect::<Vec<_>>() }))),
            ("GET", "/api/decks/slide") => {
                let i = u.split("i=").nth(1).and_then(|x| x.split('&').next()).and_then(|x| x.parse::<u8>().ok()).unwrap_or(0);
                let mut b = [320u32.to_le_bytes(), 240u32.to_le_bytes()].concat();
                (0..240u32).for_each(|y| (0..320u32).for_each(|x| b.extend([20 + i * 14, (x / 4) as u8, 60 + (y / 2) as u8, 255])));
                Some(Answer::Bytes(b))
            }
            (_, "/api/pictures/link") => LINK.lock().ok().map(|l| Answer::Json(200, l.clone())).filter(|_| m == "GET"),
            ("GET", "/images/Easter%20sunrise.jpg") => Some(Answer::Bytes(png(1600, 1000, 30))),
            ("GET", p) if p.starts_with("/images/") => Some(Answer::Bytes(png(800, 450, (p.len() * 37 % 255) as u8))),
            ("GET", "/api/links") => Some(Answer::Json(200, json!({ "links": [{ "kind": "viewer", "url": "http://192.168.1.20:5050/viewer", "web": false }] }))),
            _ => history_router(m, path),
        }
    })
}

#[test]
fn every_tab_in_both_languages() {
    aca_ui::fonts::load().expect("fonts");
    let st = stand(shots_router());
    let mut c = service(&st);
    for l in ["en", "ar"] {
        lang(&mut c, l);
        act(&mut c, Message::Frame(FrameMsg::View(View::Live)));
        shot(&mut c, &format!("live-{l}"));
        act(&mut c, Message::Frame(FrameMsg::View(View::Bible)));
        act(&mut c, Message::Bible(BibleMsg::Book(43)));
        act(&mut c, Message::Bible(BibleMsg::Chapter(3)));
        shot(&mut c, &format!("bible-{l}"));
        act(&mut c, Message::Frame(FrameMsg::View(View::Plan)));
        shot(&mut c, &format!("plan-{l}"));
        tabs(&mut c, l);
    }
    lang(&mut c, "en");
    let _ = Value::Null;
}

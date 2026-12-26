//! The PowerPoint tab (26 Dec 2026) over a stand-in server: the list, a presentation opened, its slides shown and stepped
//! through, the plan with them, what comes next.
mod common;
use aca_console::{Console, DeckMsg, FrameMsg, Message, PlanItem, PlanMsg, ScreenMsg, View};
use common::*;
use iced::keyboard::{Key, Modifiers, key::Named};
use serde_json::{Value, json};
use std::sync::Arc;

const SONG: &str = "C:/songs/a.pptx";
fn router() -> Router {
    Arc::new(|m, url, b| {
        let path = url.split('?').next().unwrap_or("");
        Some(match (m, path) {
            ("GET", "/api/decks") => {
                let n = if url.contains("n=5&") { 5 } else { 30 };
                let files: Vec<Value> = (0..n).map(|i| json!({ "path": if i == 0 { SONG.to_string() } else { format!("E:/old/{i}.ppt") }, "name": format!("deck {i}"), "ext": "pptx", "modified": 1_798_000_000_000u64, "drive": if i == 0 { "" } else { "E: · STICK" }, "folder": "songs" })).collect();
                Answer::Json(200, json!({ "files": files, "more": n == 5, "found": if url.contains("q=no") { json!(30) } else { Value::Null }, "searching": true, "seen": 1200 }))
            }
            ("GET", "/api/decks/open") if url.contains("bad") => Answer::Json(400, json!({ "error": "This presentation could not be read." })),
            ("GET", "/api/decks/open") => Answer::Json(200, json!({ "path": SONG, "name": "deck 0", "w": 960, "h": 720, "slides": [{ "text": "one" }, { "text": "two" }, { "text": "left out", "hidden": true }, { "text": "four" }] })),
            ("GET", "/api/decks/slide") => {
                let w: u32 = url.split("w=").nth(1).and_then(|w| w.parse().ok()).unwrap_or(4);
                Answer::Bytes([w.to_le_bytes().to_vec(), 3u32.to_le_bytes().to_vec(), vec![200u8; w as usize * 3 * 4]].concat())
            }
            ("POST", "/api/decks/show") if b["i"] == json!(9) => Answer::Json(400, json!({ "error": "There is no such slide." })),
            _ => return None,
        })
    })
}
/// what the server says once a slide is up
fn up(c: &mut Console, i: usize) {
    event(c, "screen", json!({ "type": "image", "at": 1, "image": { "name": format!("deck~x~{}.jpg", i + 1), "zoom": 1, "x": 0.5, "y": 0.5, "deck": { "path": SONG, "name": "deck 0", "i": i, "n": 4, "hidden": [2] } } }));
}

#[test]
fn the_tab_and_a_presentation() {
    let st = stand(router());
    let mut c = console(&st);
    let d = |c: &Console| c.probe()["decks"].clone();
    act(&mut c, Message::Frame(FrameMsg::View(View::Decks)));
    assert_eq!((d(&c)["files"].as_array().unwrap().len(), d(&c)["more"].clone(), d(&c)["searching"].clone()), (5, json!(true), json!(true)));
    act(&mut c, Message::Decks(DeckMsg::More));
    assert_eq!((d(&c)["files"].as_array().unwrap().len(), d(&c)["more"].clone()), (30, json!(false)));
    act(&mut c, Message::Decks(DeckMsg::Query("nour".into())));
    assert!(st.gets("/api/decks").last().unwrap().contains("q=nour") && d(&c)["found"] == json!(30));
    // the drives gone over again
    act(&mut c, Message::Decks(DeckMsg::Search));
    assert_eq!(st.posts("/api/decks/search").len(), 1);
    // opened; a slide's picture when it comes into sight
    act(&mut c, Message::Decks(DeckMsg::Open(SONG.into())));
    assert_eq!(d(&c)["open"], json!(["deck 0", 4]));
    let want = |c: &mut Console, w: f32| act(c, Message::Decks(DeckMsg::Want(SONG.into(), 0, w)));
    let made = |st: &Stand| st.gets("/api/decks/slide").iter().map(|g| g.split("w=").nth(1).unwrap().parse::<u32>().unwrap()).collect::<Vec<_>>();
    want(&mut c, 500.0);
    want(&mut c, 520.0);
    assert_eq!((d(&c)["pics"].clone(), made(&st)), (json!(1), vec![500]), "made once");
    // so many side by side: kept; larger, or much smaller, it is made again
    act(&mut c, Message::Decks(DeckMsg::Across(2)));
    assert_eq!(st.posts("/api/settings").last().unwrap()["deckAcross"], json!(2));
    want(&mut c, 800.0);
    want(&mut c, 300.0);
    assert_eq!((d(&c)["pics"].clone(), made(&st)), (json!(1), vec![500, 800, 300]));
    // pressed: on the screen
    act(&mut c, Message::Decks(DeckMsg::Show(SONG.into(), 0)));
    assert_eq!(st.posts("/api/decks/show").last(), Some(&json!({ "path": SONG, "i": 0, "why": "operator" })));
    up(&mut c, 0);
    assert_eq!((d(&c)["on"].clone(), c.probe()["pill"].clone()), (json!(["deck 0", 0, 4]), json!("deck 0 · 1/4")));
    timers(&mut c);
    assert_eq!(c.probe()["next"]["what"], "Slide 2 of 4");
    // the arrows, a clicker, the buttons, the phone; the slide left out is passed over; the ends hold
    let shown = |st: &Stand| st.posts("/api/decks/show").iter().map(|b| b["i"].as_u64().unwrap()).collect::<Vec<_>>();
    let key = |c: &mut Console, k: Named| act(c, Message::Key(Key::Named(k), Modifiers::default(), false));
    key(&mut c, Named::ArrowRight);
    up(&mut c, 1);
    timers(&mut c);
    assert_eq!(c.probe()["next"]["what"], "Slide 4 of 4", "what comes next is not the slide that is left out");
    key(&mut c, Named::PageDown);
    up(&mut c, 3);
    key(&mut c, Named::ArrowRight);
    act(&mut c, Message::Screen(ScreenMsg::Prev));
    up(&mut c, 1);
    event(&mut c, "remote", json!({ "action": "prev" }));
    up(&mut c, 0);
    key(&mut c, Named::ArrowLeft);
    assert_eq!(shown(&st), [0, 1, 3, 1, 0]);
    // the slide on the screen from another tab
    act(&mut c, Message::Frame(FrameMsg::View(View::Live)));
    act(&mut c, Message::Decks(DeckMsg::All));
    assert_eq!(c.probe()["view"], "Decks");
    // one that cannot be read says so; the one before it is not shown for it
    act(&mut c, Message::Decks(DeckMsg::Open("C:/bad.ppt".into())));
    assert_eq!((d(&c)["open"].clone(), d(&c)["trouble"].clone()), (Value::Null, json!("This presentation could not be read.")));
    act(&mut c, Message::Decks(DeckMsg::Show(SONG.into(), 9)));
    assert_eq!(c.banner_text().as_deref(), Some("There is no such slide."));
    // dropped on the window: opened here
    act(&mut c, Message::Frame(FrameMsg::View(View::Live)));
    act(&mut c, Message::Dropped(SONG.into()));
    assert_eq!((c.probe()["view"].clone(), d(&c)["open"].clone()), (json!("Decks"), json!(["deck 0", 4])));
}

#[test]
fn slides_in_the_plan() {
    let st = stand(router());
    let mut c = console(&st);
    act(&mut c, Message::Frame(FrameMsg::View(View::Decks)));
    act(&mut c, Message::Decks(DeckMsg::Open(SONG.into())));
    act(&mut c, Message::Decks(DeckMsg::Plan(SONG.into(), 3)));
    let kept = st.posts("/api/plan").last().unwrap()["items"].clone();
    assert_eq!(kept, json!([{ "kind": "deck", "path": SONG, "i": 3, "n": 4, "title": "deck 0" }]));
    event(&mut c, "plan", json!({ "items": kept }));
    assert_eq!(PlanItem::from_json(&kept[0]).unwrap().key(), format!("d:{SONG}#3"));
    // the plan's tab: a picture for it, and for a video, as the tab is opened
    event(&mut c, "plan", json!({ "items": [kept[0].clone(), { "kind": "video", "id": "tk1", "title": "a video" }, { "kind": "song", "id": "101", "title": "a song" }] }));
    act(&mut c, Message::Frame(FrameMsg::View(View::Plan)));
    assert_eq!(c.probe()["decks"]["pics"], json!(1));
    // shown from there, and with N
    act(&mut c, Message::Plan(PlanMsg::Run(0)));
    assert_eq!(st.posts("/api/decks/show").last(), Some(&json!({ "path": SONG, "i": 3, "why": "plan" })));
    // pressed again: out of the plan
    act(&mut c, Message::Decks(DeckMsg::Plan(SONG.into(), 3)));
    assert_eq!(st.posts("/api/plan").last().unwrap()["items"].as_array().unwrap().len(), 2);
}

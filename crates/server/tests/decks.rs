//! The PowerPoint tab's calls (26 Dec 2026): a presentation opened, a slide drawn, on the screen as a picture, the next one in
//! its place; what is not a presentation; nobody but this computer.
mod common;
#[path = "../../decks/tests/common/mod.rs"]
#[allow(dead_code)]
mod made;
use common::*;
use serde_json::{Value, json};

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[test]
fn a_presentation_on_the_screen() {
    let t = start("decks");
    let colour = |c: &str| made::shape(0.0, 0.0, 960.0, 540.0, "rect", &format!(r#"<a:solidFill><a:srgbClr val="{c}"/></a:solidFill>"#));
    let f = made::Made { slides: vec![colour("FF0000"), colour("00FF00"), format!("[show=\"0\"]{}", colour("0000FF"))], ..Default::default() }.file("church song.pptx");
    let path = f.0.to_string_lossy().into_owned();
    // opened: its slides, one of them left out of the show
    let o = t.get(&format!("/api/decks/open?path={}", enc(&path))).json();
    assert_eq!((o["w"].clone(), o["h"].clone()), (json!(960.0), json!(540.0)));
    assert_eq!(o["slides"].as_array().unwrap().iter().map(|s| s["hidden"] == json!(true)).collect::<Vec<_>>(), [false, false, true]);
    // a slide as it is drawn: its size, then its points
    let r = t.get(&format!("/api/decks/slide?path={}&i=1&w=320", enc(&path)));
    let b = r.body.clone();
    assert_eq!((u32::from_le_bytes(b[0..4].try_into().unwrap()), u32::from_le_bytes(b[4..8].try_into().unwrap()), b.len()), (320, 180, 8 + 320 * 180 * 4));
    assert_eq!(b[8 + 4 * (90 * 320 + 160)..][..4], [0, 255, 0, 255], "green");
    // on the screen: a picture every display can show; the ones beside it are made ready
    let mut sse = Sse::open(t.port);
    assert_eq!(t.post("/api/decks/show", &json!({ "path": path, "i": 0 })).status, 200);
    let up = sse.wait("screen", |s| s["type"] == json!("image"));
    let deck = |s: &Value| (s["image"]["deck"]["i"].clone(), s["image"]["deck"]["n"].clone());
    assert_eq!((deck(&up), up["image"]["deck"]["hidden"].clone()), ((json!(0), json!(3)), json!([2])));
    let name = up["image"]["name"].as_str().unwrap().to_string();
    let pic = t.get(up["image"]["url"].as_str().unwrap());
    let px = image::load_from_memory(&pic.body).unwrap().to_rgb8();
    assert_eq!(px.dimensions(), (1920, 1080));
    let p = px.get_pixel(900, 500).0;
    assert!(p[0] > 245 && p[1] < 12 && p[2] < 12, "red: {p:?}");
    // the next one: in its place, so Back goes to what was there before the presentation
    t.post("/api/message", &json!({ "title": "", "text": "before" }));
    t.post("/api/decks/show", &json!({ "path": path, "i": 0 }));
    t.post("/api/decks/show", &json!({ "path": path, "i": 1, "why": "arrows" }));
    let s = sse.wait("screen", |s| deck(s).0 == json!(1));
    assert_ne!(s["image"]["name"], json!(name));
    // zoomed in on: still that slide
    t.post("/api/image", &json!({ "name": s["image"]["name"], "zoom": 2, "x": 0.5, "y": 0.5 }));
    let z = sse.wait("screen", |s| s["image"]["zoom"] == json!(2));
    assert_eq!(deck(&z), (json!(1), json!(3)));
    t.post("/api/back", &json!({}));
    assert_eq!(sse.wait("screen", |s| s["type"] == json!("message"))["text"], json!("before"));
    // the pictures of slides are not among the church's own
    assert_eq!(t.get("/api/images").json()["images"], json!([]));
    // in the plan, and for the phone without where its file is
    let it = json!({ "kind": "deck", "path": path, "i": 1, "n": 3, "title": "church song" });
    let p = t.post("/api/plan", &json!({ "items": [it] })).json();
    assert_eq!((p["items"][0]["path"].clone(), p["items"][0]["i"].clone()), (json!(path), json!(1)));
    t.post("/api/decks/show", &json!({ "path": path, "i": 1 }));
    let phone = t.remote(json!({ "action": "state" })).json();
    assert!(!phone.to_string().contains(".pptx"), "{phone}");
    // (which slide of how many, and its picture, by a key)
    assert_eq!((phone["screen"]["slide"].clone(), phone["screen"]["total"].clone()), (json!(2), json!(3)));
    let pic = t.get(&format!("/api/viewer/picture?k={}", phone["screen"]["pic"]["k"].as_str().unwrap_or("")));
    let p = image::load_from_memory(&pic.body).unwrap().to_rgb8().get_pixel(640, 300).0;
    assert!(p[1] > 240 && p[0] < 15 && p[2] < 15, "green: {p:?}");
    // no such slide, no such file, no presentation
    assert_eq!(t.post("/api/decks/show", &json!({ "path": path, "i": 7 })).status, 400);
    let said = |p: &str| t.get(&format!("/api/decks/open?path={}", enc(p))).json()["error"].as_str().unwrap_or("").to_string();
    assert_eq!(said("C:/nowhere/a.pptx"), "This file is no longer there.");
    assert_eq!(said(t.data.join("settings.json").to_str().unwrap()), "This file is not a presentation that can be read.");
    // its file gone (a stick pulled out): the slides go on
    drop(f);
    assert_eq!(t.post("/api/decks/show", &json!({ "path": path, "i": 2 })).status, 200);
    t.s.stop();
}

/// The user (28 Dec 2026): "For the phone remote, I want a way to see the PowerPoints tab to select the PowerPoint and be able
/// to use the phone like a clicker that advanced and goes back."
#[test]
fn the_phone_is_a_clicker() {
    let t = start("decks-phone");
    let text = |s: &str| made::words(100.0, 100.0, 700.0, 100.0, "", &format!("<a:p><a:r><a:t>{s}</a:t></a:r></a:p>"));
    let slide = |c: &str, s: &str| made::shape(0.0, 0.0, 960.0, 540.0, "rect", &format!(r#"<a:solidFill><a:srgbClr val="{c}"/></a:solidFill>"#)) + &text(s);
    // six slides, the third and the last one left out of the show
    let slides = vec![slide("FF0000", "One"), slide("00FF00", "Two words"), format!("[show=\"0\"]{}", slide("0000FF", "Mine")), slide("FFFF00", "Four"), slide("FF00FF", "Five"), format!("[show=\"0\"]{}", slide("000000", "End"))];
    let f = made::Made { slides, ..Default::default() }.file("sermon.pptx");
    let path = f.0.to_string_lossy().into_owned();
    let name = f.0.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ask = |b: Value| t.remote(b);
    // what this computer has found is not what a test may look through: the presentation is known once it was on the screen
    assert_eq!(t.post("/api/decks/show", &json!({ "path": path, "i": 0 })).status, 200);
    let st = ask(json!({ "action": "state" })).json();
    let d = st["screen"]["deck"].clone();
    let id = d["id"].as_str().expect("its key").to_string();
    assert_eq!((d["name"].clone(), d["i"].clone(), d["n"].clone()), (json!(name), json!(0), json!(6)));
    // opened on the phone: its slides by their first words, and nothing of where the file is
    let o = ask(json!({ "action": "deck-open", "id": id })).json();
    let names: Vec<&str> = o["deck"]["slides"].as_array().expect("slides").iter().map(|s| s["title"].as_str().unwrap_or("")).collect();
    assert_eq!((names, o["deck"]["name"].clone(), o["deck"]["at"].clone()), (vec!["One", "Two words", "Mine", "Four", "Five", "End"], json!(name), json!(0)));
    assert!((o["deck"]["shape"].as_f64().unwrap() - 960.0 / 540.0).abs() < 0.001);
    let folder = json!(f.0.parent().expect("a folder").to_string_lossy()).to_string();
    for x in [&st, &o] {
        assert!(!x.to_string().contains(".pptx") && !x.to_string().contains(folder.trim_matches('"')), "{x}");
    }
    // a slide's picture, for whoever has the PIN
    let url = |pin: &str, i: usize, w: u32| format!("/api/remote/slide?pin={pin}&d={id}&i={i}&w={w}");
    let pin = t.pin();
    for (w, wide) in [(200, 320), (640, 640), (900, 1280), (9000, 1280)] {
        let r = t.get(&url(&pin, 1, w));
        let px = image::load_from_memory(&r.body).expect("a picture").to_rgb8();
        assert_eq!((r.status, px.width()), (200, wide));
        let p = px.get_pixel(5, 5).0;
        assert!(p[1] > 240 && p[0] < 20, "{p:?}");
    }
    assert_eq!((t.get(&url("000", 1, 640)).status, t.get(&url(&pin, 40, 640)).status), (403, 404));
    assert_eq!(t.get(&format!("/api/remote/slide?pin={pin}&d=0123456789abcdef&i=0")).status, 404);
    // the clicker: on and back, over the slides that are left out; at both ends nothing moves
    let step = |by: i64| {
        let j = ask(json!({ "action": "deck-step", "id": id, "by": by })).json();
        (j["moved"].clone(), j["screen"]["deck"]["i"].clone())
    };
    let on = |i: i64| (json!(true), json!(i));
    assert_eq!([step(1), step(1), step(1)], [on(1), on(3), on(4)]);
    assert_eq!(step(1), (json!(false), json!(4)), "the last one is left out");
    assert_eq!([step(-1), step(-1), step(-1)], [on(3), on(1), on(0)]);
    assert_eq!(step(-1), (json!(false), json!(0)));
    // a slide tapped, one that is left out too; from there on
    assert_eq!(ask(json!({ "action": "deck-show", "id": id, "i": 2 })).json()["screen"]["deck"]["i"], json!(2));
    assert_eq!(step(1), on(3));
    for i in [json!(6), json!(-1), Value::Null] {
        assert_eq!(ask(json!({ "action": "deck-show", "id": id, "i": i })).status, 400);
    }
    // a verse came up over it: Back shows the slide that was there, Next goes on after it
    let verse = || t.post("/api/message", &json!({ "title": "", "text": "a verse" }));
    verse();
    assert_eq!(step(-1), on(3));
    verse();
    assert_eq!(step(1), on(4));
    ask(json!({ "action": "clear" }));
    assert_eq!(step(-1), on(4));
    // the console's arrows meanwhile: the phone goes on from there
    t.post("/api/decks/show", &json!({ "path": path, "i": 1, "why": "arrows" }));
    assert_eq!(step(1), on(3));
    // a presentation nobody has found or shown is not to be had, whatever is asked
    for b in [json!({ "action": "deck-open", "id": "x" }), json!({ "action": "deck-step", "id": path, "by": 1 }), json!({ "action": "deck-show", "i": 0 })] {
        let r = ask(b.clone());
        assert_eq!((r.status, r.json()["error"].clone()), (400, json!("This file is no longer there.")), "{b}");
    }
    // the viewer is told nothing of it and may ask for nothing of it
    let v = t.post("/api/viewer", &json!({ "action": "state" })).json();
    assert!(v["screen"].get("deck").is_none() && v["screen"]["slide"] == json!(4), "{v}");
    assert_eq!(t.post("/api/viewer", &json!({ "action": "deck-step", "id": id, "by": 1 })).status, 403);
    // the wrong PIN
    assert_eq!(t.post("/api/remote", &json!({ "pin": "000", "action": "decks" })).status, 403);
    // pressed quicker than the slides are drawn: every press counts
    let slides: Vec<String> = (1..=9).map(|i| slide("123456", &format!("Slide {i}"))).collect();
    let long = made::Made { slides, ..Default::default() }.file("long.pptx");
    t.post("/api/decks/show", &json!({ "path": long.0.to_string_lossy(), "i": 0 }));
    let long_id = ask(json!({ "action": "state" })).json()["screen"]["deck"]["id"].clone();
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| ask(json!({ "action": "deck-step", "id": long_id, "by": 1 })));
        }
    });
    assert_eq!(ask(json!({ "action": "state" })).json()["screen"]["deck"]["i"], json!(6));
    t.s.stop();
}

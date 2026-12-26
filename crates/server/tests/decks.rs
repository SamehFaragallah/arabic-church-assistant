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

//! The display's fonts: fetched once from a stand-in Google Fonts, kept in data\fonts, served offline after; and `Media`,
//! the parts together, answering each route once.
mod common;
use aca_host::{Body, Module};
use aca_media::{Fonts, Media};
use common::*;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[test]
fn a_font_fetched_once_then_served_from_this_pc() {
    let files_base: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let fb = files_base.clone();
    let s = stand_in(move |a| {
        let fb = fb.lock().unwrap().clone();
        if a.target.starts_with("/css2?family=Noto+Naskh+Arabic:wght@400;700&display=swap") {
            text(200, &format!("@font-face {{ src: url({fb}/s/notonaskharabic/v1/a+b.woff2) format('woff2'); }}\n@font-face {{ src: url({fb}/s/notonaskharabic/v1/a+b.woff2); }}"))
        } else if a.target == "/s/notonaskharabic/v1/a+b.woff2" {
            (200, "font/woff2", b"wOF2-bytes".to_vec())
        } else {
            text(404, "")
        }
    });
    *files_base.lock().unwrap() = s.base.clone();
    let host = TestHost::new("fonts");
    let f = Fonts::with(host.clone(), &s.base, &s.base);
    let r = f.handle(&req("GET", "/fonts/naskh.css", Value::Null)).unwrap();
    assert!(matches!(&r.body, Body::Bytes(b) if b == b"/* font not downloaded yet */"), "not downloaded yet: fetched meanwhile");
    assert!(wait_for(5, || host.data.join("fonts").join("naskh.css").exists()));
    assert!(f.cache_font("naskh"));
    let css = std::fs::read_to_string(host.data.join("fonts").join("naskh.css")).unwrap();
    assert_eq!(css.matches("url(/fonts/files/s_notonaskharabic_v1_a_b.woff2)").count(), 2, "{css}");
    assert_eq!(s.count("/s/notonaskharabic/"), 1, "the file once");
    assert_eq!(s.asked()[0].header("User-Agent").map(|u| u.contains("Chrome/140.0")), Some(true));
    let r = f.handle(&req("GET", "/fonts/naskh.css", Value::Null)).unwrap();
    assert!(matches!(&r.body, Body::File(p) if p.ends_with("naskh.css")));
    let r = f.handle(&req("GET", "/fonts/files/s_notonaskharabic_v1_a_b.woff2", Value::Null)).unwrap();
    assert!(matches!(&r.body, Body::File(_)) && r.headers.iter().any(|h| h.1 == "font/woff2") && r.headers.iter().any(|h| h.1 == "max-age=31536000"));
    assert_eq!(f.handle(&req("GET", "/fonts/files/missing.woff2", Value::Null)).unwrap().status, 404);
    assert!(f.handle(&req("GET", "/fonts/nosuch.css", Value::Null)).is_none(), "not a font of the app");
    let n = s.asked().len();
    assert!(!f.cache_font("amiri"), "Google Fonts said no: not kept");
    assert!(!host.data.join("fonts").join("amiri.css").exists());
    assert!(f.cache_font("naskh") && s.asked().len() == n + 1, "kept: not asked again");
}

#[test]
fn the_parts_together() {
    let host = TestHost::new("media");
    let m = Media::new(host.clone());
    let routes = [("GET", "/api/videos"), ("GET", "/api/songs"), ("GET", "/api/lyrics/status"), ("GET", "/api/song-passes"), ("GET", "/api/verse-en")];
    for (method, path) in routes {
        assert!(m.handle(&req(method, path, Value::Null)).is_some(), "{method} {path}");
    }
    assert!(m.handle(&req("GET", "/api/settings", Value::Null)).is_none(), "the server's own");
    let (_, v) = answer(m.handle(&req("GET", "/api/videos", Value::Null)));
    assert_eq!(v, json!({ "playlists": [] }));
    assert_eq!(m.name(), "media");
}

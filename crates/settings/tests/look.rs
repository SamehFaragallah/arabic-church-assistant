#![recursion_limit = "512"]
//! Pictures of Settings beside the old page's, with the same data (22 Dec 2026): see "The look beside the old page" in
//! NOTES.md. Ignored unless asked for: it needs tests/look/lookserver.py (and the program with no windows behind it).
//!   ACA_LOOK=http://127.0.0.1:5381 ACA_LOOK_SHOTS=<shots.json> ACA_LOOK_OUT=<folder> [ACA_LOOK_ONLY=<part of a name>] \
//!     cargo test --profile fast -p aca-settings --test look -- --ignored
mod common;
#[path = "common/cam.rs"]
mod cam;
use aca_client::{Client, Event};
use aca_settings::{Message, Settings, StandIn};
use common::*;
use iced::{Point, Size};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;

/// A step of a shot on the new screen, as shots.json names it ("tab:engine", "log", "search:font" …).
fn step(st: &mut Settings, s: &str) {
    let (k, v) = s.split_once(':').unwrap_or((s, ""));
    let leak = |v: &str| -> &'static str { Box::leak(v.to_string().into_boxed_str()) };
    let m = match k {
        "tab" => Message::Tab(leak(v)),
        "fold" => Message::Fold(leak(v)),
        "foldall" => Message::FoldAll,
        "log" => Message::EngLog,
        "en" => Message::EnPick,
        "ensearch" => Message::EnSearch(v.into()),
        "search" => Message::Search(v.into()),
        "fb" => Message::FbOpen,
        "idea" => Message::FbKind("idea"),
        "fbsend" => Message::FbSend,
        "write" => Message::WriteToDeveloper,
        "tunnel" => Message::TunnelToggle(true),
        "phreset" => Message::PhReset,
        "phadd" => Message::PhAdd,
        "phoff" => Message::PhOff(v.parse().unwrap()),
        "sttchange" => Message::SttChange,
        "keychange" => Message::KeyChange(v.parse().unwrap()),
        "keytest" => Message::KeyTest(v.parse().unwrap()),
        "toggle" => {
            let (key, on) = v.split_once('=').unwrap();
            Message::Toggle(leak(key), on == "1")
        }
        "choose" => {
            let (key, x) = v.split_once('=').unwrap();
            Message::Choose(leak(key), x.into())
        }
        "wait" => {
            std::thread::sleep(std::time::Duration::from_millis(v.parse().unwrap()));
            Message::Tick
        }
        _ => panic!("no step {s}"),
    };
    send(st, m);
}

#[test]
#[ignore]
fn pictures_beside_the_old_page() {
    let _w = words_lock();
    let base = std::env::var("ACA_LOOK").unwrap_or_else(|_| "http://127.0.0.1:5381".into());
    let shots: Value = serde_json::from_slice(&std::fs::read(std::env::var("ACA_LOOK_SHOTS").expect("ACA_LOOK_SHOTS")).unwrap()).unwrap();
    let out = PathBuf::from(std::env::var("ACA_LOOK_OUT").expect("ACA_LOOK_OUT"));
    let only = std::env::var("ACA_LOOK_ONLY").unwrap_or_default();
    std::fs::create_dir_all(&out).unwrap();
    aca_ui::fonts::load().expect("fonts");
    for shot in shots.as_array().unwrap() {
        let name = shot["name"].as_str().unwrap();
        if !name.contains(&only) || shot.get("page").is_some() {
            continue;
        }
        let client = Client::new(&base);
        let scene = client.post("/_scene", &shot.get("scene").cloned().unwrap_or(serde_json::json!({}))).unwrap();
        let shell = Arc::new(StandIn::new());
        let (mut st, task) = Settings::new(client, shell);
        run(&mut st, task);
        for e in ["videos", "speech", "level"] {
            send(&mut st, Message::Event(Event { name: e.into(), data: scene[e].clone() }));
        }
        for e in scene["events"].as_array().cloned().unwrap_or_default() {
            send(&mut st, Message::Event(Event { name: e[0].as_str().unwrap().into(), data: e[1].clone() }));
        }
        send(&mut st, Message::Tick);
        for k in ["part", "sidepart"] {
            if let Some(p) = shot.get(k).and_then(Value::as_str) {
                step(&mut st, &format!("tab:{p}"));
            }
        }
        for s in shot.get("new").and_then(Value::as_array).cloned().unwrap_or_default() {
            step(&mut st, s.as_str().unwrap());
        }
        let num = |k: &str, d: f64| shot.get(k).and_then(Value::as_f64).unwrap_or(d) as f32;
        let (w, h) = (num("w", 1424.0), num("h", 971.0));
        let scale = num("scale", std::env::var("ACA_LOOK_SCALE").ok().and_then(|v| v.parse().ok()).unwrap_or(1.5));
        // (what its window would tell it)
        send(&mut st, Message::Seen(aca_settings::Seen::Size(Size::new(w, h))));
        send(&mut st, Message::Seen(aca_settings::Seen::Scale(scale)));
        let backend = std::env::var("ACA_LOOK_BACKEND").ok();
        let mut cam = cam::Cam::new(Size::new(w, h), backend.as_deref(), st.view());
        // how far each column is scrolled, where the pointer is
        for (col, x, part) in [("main", w / 2.0, "part"), ("side", w - 100.0, "sidepart")] {
            let at = shot.get(part).and_then(Value::as_str).and_then(|p| cam.find(&format!("part-{p}"))).map(|b| b.y - 18.0);
            let y = at.unwrap_or(num(col, 0.0));
            if y > 0.0 {
                cam.wheel(Point::new(x, h / 2.0), y);
            }
        }
        let at = shot.get("point").and_then(Value::as_array).map(|a| Point::new(a[0].as_f64().unwrap() as f32, a[1].as_f64().unwrap() as f32));
        cam.point(at.unwrap_or(Point::new(-10.0, -10.0)));
        let (px, pw, ph) = cam.shot(scale);
        cam::write_png(&out.join(format!("{name}.png")), &px, pw, ph);
        println!("new {name}");
    }
    aca_ui::i18n::set_lang(aca_ui::i18n::Lang::En);
}

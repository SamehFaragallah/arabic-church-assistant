//! The console's requests against the real program (not run by default): start it with its own data folder, e.g.
//!   target\rel\fast\arabic-church-assistant.exe --headless --data <scratch> --port 5253 --host 127.0.0.1 --offline --speech off
//! then `set ACA_REAL=http://127.0.0.1:5253` and `cargo test --profile fast -p aca-console --target-dir target/rel
//! --test real -- --ignored --nocapture`. Each tab's hand actions go to it and what it answers is checked.
mod common;
use aca_client::Client;
use aca_console::*;
use common::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn tab(c: &Console, t: &str) -> Value {
    c.probe()["tabs"][t].clone()
}

#[test]
#[ignore]
fn against_the_real_program() {
    let Ok(base) = std::env::var("ACA_REAL") else {
        eprintln!("ACA_REAL not set: skipped");
        return;
    };
    let shell = Arc::new(TestShell::default());
    let mut c = Console::new(Client::new(&base), shell.clone(), Box::new(NoBrain));
    let t = c.start();
    run(&mut c, t);
    let real = Client::new(&base);
    let p = c.probe();
    println!("start: ready {} status {:?} banner {:?}", p["ready"], p["status"], c.banner_text());
    assert_eq!(p["ready"], true);
    // Lyrics: the real song database
    let ly = tab(&c, "lyrics");
    println!("lyrics: {} indexed {}", ly["count"], ly["indexed"]);
    assert!(ly["count"].as_str().is_some_and(|x| x.ends_with(" songs")));
    act(&mut c, Message::Lyrics(LyMsg::Search("اشتياق".into())));
    timers(&mut c);
    let ly = tab(&c, "lyrics");
    println!("lyrics search: {} ({} rows)", ly["sum"], ly["rows"].as_array().map(Vec::len).unwrap_or(0));
    let first = ly["rows"][0].clone();
    assert!(first.is_array(), "{ly}");
    act(&mut c, Message::Lyrics(LyMsg::Choose(0, -1)));
    act(&mut c, Message::Lyrics(LyMsg::Slide(1)));
    let scr = real.get("/api/screen").unwrap_or(Value::Null);
    println!("after a slide: banner {:?}, the server's screen: {}", c.banner_text(), scr.to_string().chars().take(200).collect::<String>());
    assert_eq!(c.banner_text(), None);
    // the server's screen to the console, as its event would bring it; → moves the slide
    if scr.is_object() {
        event(&mut c, "screen", scr.clone());
        act(&mut c, Message::Key(iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowRight), Default::default(), false));
        let scr2 = real.get("/api/screen").unwrap_or(Value::Null);
        println!("after →: slide {} (was {})", scr2["song"]["slide"], scr["song"]["slide"]);
    }
    // Videos: the real video database, and YouTube (offline here: its error said)
    let v = tab(&c, "videos");
    println!("videos: lists {} database {} sources {}", v["lists"], v["db"], v["sources"]);
    act(&mut c, Message::Videos(VidMsg::Scope(VidScope::Db)));
    act(&mut c, Message::Videos(VidMsg::Input("ربي يسوع".into())));
    let v = tab(&c, "videos");
    println!("database search: {} → {} tiles", v["head"], v["tiles"].as_array().map(Vec::len).unwrap_or(0));
    act(&mut c, Message::Videos(VidMsg::Scope(VidScope::Yt)));
    act(&mut c, Message::Videos(VidMsg::Go));
    println!("YouTube: {}", tab(&c, "videos")["yt"]);
    // the phone asks for a hymn by its title: the database's (findSongs) and the server takes the answer
    event(&mut c, "voice-command", json!({ "id": "c1", "text": "ربي يسوع" }));
    println!("voice command: banner {:?}", c.banner_text());
    // Images: added, chosen, shown, zoomed, cropped, deleted
    let pic = root().join("target").join("rel").join("console-scratch").join("Real test.png");
    let _ = std::fs::create_dir_all(pic.parent().unwrap_or(&root()));
    std::fs::write(&pic, png(1280, 720, 11)).expect("written");
    act(&mut c, Message::Images(ImgMsg::Files(vec![pic])));
    let i = tab(&c, "images");
    println!("images after adding: {} chosen {} loaded {} banner {:?}", i["count"], i["sel"], i["loaded"], c.banner_text());
    let name = i["sel"].as_str().unwrap_or("").to_string();
    assert!(!name.is_empty(), "{i}");
    act(&mut c, Message::Images(ImgMsg::Pick(name.clone())));
    act(&mut c, Message::Images(ImgMsg::Zoom(200.0)));
    act(&mut c, Message::Images(ImgMsg::Crop));
    let i = tab(&c, "images");
    println!("after Crop: {} pictures, fresh {}, banner {:?}", i["count"], i["fresh"], c.banner_text());
    let shown = real.get("/api/screen").unwrap_or(Value::Null);
    println!("the screen: {}", shown.to_string().chars().take(160).collect::<String>());
    for n in [name.clone(), i["fresh"].as_str().unwrap_or("").to_string()] {
        if !n.is_empty() {
            act(&mut c, Message::Images(ImgMsg::Delete(n)));
            act(&mut c, Message::Frame(FrameMsg::Confirm(true)));
        }
    }
    act(&mut c, Message::Images(ImgMsg::List(None, None)));
    let left = real.get("/api/images").unwrap_or(Value::Null);
    println!("pictures left on the server: {}", left["images"].as_array().map(Vec::len).unwrap_or(99));
    // the top search: a reference, Enter
    act(&mut c, Message::Search(GsMsg::Input("يوحنا ٣ ١٦".into())));
    timers(&mut c);
    act(&mut c, Message::Search(GsMsg::Enter));
    println!("search Enter: banner {:?}, screen {}", c.banner_text(), real.get("/api/screen").map(|s| s["labelEn"].clone()).unwrap_or(Value::Null));
    // History: today's rows
    act(&mut c, Message::Frame(FrameMsg::View(View::History)));
    let h = tab(&c, "history");
    println!("history: days {} items {} runs {} error {}", h["days"], h["items"], h["runs"].as_array().map(Vec::len).unwrap_or(0), h["error"]);
    act(&mut c, Message::History(HistMsg::Export));
    println!("export: {:?}", shell.did().iter().filter(|x| x.starts_with("saved")).collect::<Vec<_>>());
    assert!(h["error"].is_null());
}

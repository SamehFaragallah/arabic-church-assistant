//! The list and its routes, as the console and a phone use them (no device is opened: `Where::Nowhere`).
mod common;
use aca_host::Module;
use aca_sounds::{Sounds, Where};
use common::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Tab {
    app: Arc<App>,
    s: Arc<Sounds>,
}
fn tab(data: &Path) -> Tab {
    tab_on(data, Where::Nowhere)
}
fn tab_on(data: &Path, to: Where) -> Tab {
    let app = App::new(data.into());
    Tab { s: Sounds::new(app.clone(), to), app }
}
impl Tab {
    fn get(&self, p: &str) -> (u16, Value) {
        answer(self.s.handle(&request("GET", p, "")).expect("a route"))
    }
    fn post(&self, p: &str, b: Value) -> (u16, Value) {
        answer(self.s.handle(&request("POST", p, b.to_string())).expect("a route"))
    }
    fn ok(&self, p: &str, b: Value) -> Value {
        let (st, v) = self.post(p, b);
        assert_eq!(st, 200, "{p}: {v}");
        v
    }
    fn names(&self) -> Vec<String> {
        self.get("/api/sounds").1["sounds"].as_array().expect("sounds").iter().map(|s| s["name"].as_str().unwrap_or("").to_string()).collect()
    }
    fn sound(&self, name: &str) -> Value {
        self.get("/api/sounds").1["sounds"].as_array().expect("sounds").iter().find(|s| s["name"] == name).cloned().unwrap_or(Value::Null)
    }
    fn playing(&self) -> Vec<(String, bool)> {
        let v = self.get("/api/sounds").1;
        let name = |id: &Value| v["sounds"].as_array().and_then(|a| a.iter().find(|s| s["id"] == *id)).map_or(String::new(), |s| s["name"].as_str().unwrap_or("").into());
        v["playing"].as_array().expect("playing").iter().map(|p| (name(&p["id"]), p["going"] == true)).collect()
    }
    /// its beginning is at hand and its wave made
    fn all_ready(&self) {
        until("the waves are made", || self.get("/api/sounds").1["sounds"].as_array().is_some_and(|a| a.iter().all(|s| s["wave"] == true)));
    }
}

#[test]
fn files_are_copied_kept_and_found_again() {
    let d = folder("kept");
    let from = folder("kept-from");
    let ar = from.join("جرس الكنيسة.mp3");
    std::fs::copy(data("tone.mp3"), &ar).expect("copied");
    std::fs::write(from.join("not a sound.mp3"), "words ".repeat(500)).expect("written");
    let t = tab(&d);
    assert_eq!(t.get("/api/sounds").1, json!({ "sounds": [], "solo": true, "duck": false, "volume": 100.0, "playing": [] }));
    // three files at once, one of them no sound: said by its name, the others kept
    let v = t.ok("/api/sounds/add", json!({ "paths": [ar, from.join("not a sound.mp3"), data("film.mp4")] }));
    assert_eq!(v["added"].as_array().map(Vec::len), Some(2), "{v}");
    assert_eq!(v["failed"][0]["name"], "not a sound.mp3");
    assert!(v["failed"][0]["error"].as_str().is_some_and(|e| e.starts_with("That is not a sound this app can read")), "{v}");
    assert_eq!(t.names(), ["جرس الكنيسة", "film"]);
    // the originals may go: the copies are in the folder, a video's without its picture; nothing else is left there
    std::fs::remove_dir_all(&from).expect("gone");
    t.all_ready();
    until("only what is kept is left in the folder", || {
        let mut files: Vec<String> = std::fs::read_dir(d.join("sounds")).expect("the folder").flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        files.sort();
        files == ["film.m4a", "sounds.json", "waves", "جرس الكنيسة.mp3"]
    });
    // the same name once more: beside the first one, and told apart from it
    let again = d.join("جرس الكنيسة.OGG");
    std::fs::copy(data("tone.ogg"), &again).expect("copied");
    let v = t.ok("/api/sounds/add", json!({ "paths": [again] }))["added"][0].clone();
    assert_eq!((v["name"].as_str(), v["file"].as_str()), (Some("جرس الكنيسة (2)"), Some("جرس الكنيسة (2).ogg")));
    assert!((v["length"].as_f64().unwrap_or(0.0) - 6.0).abs() < 0.03);
    // changed: kept in its bounds
    let id = v["id"].clone();
    t.ok("/api/sounds/change", json!({ "id": id, "name": "  Bell \n for Sunday ", "volume": 250, "fadeIn": 0.4, "fadeOut": -3, "repeat": true, "from": 1.25, "to": 4.5 }));
    let s = t.sound("Bell for Sunday");
    assert_eq!([&s["volume"], &s["fadeIn"], &s["fadeOut"], &s["repeat"], &s["from"], &s["to"]], [&json!(200.0), &json!(0.4), &json!(0.0), &json!(true), &json!(1.25), &json!(4.5)]);
    // (its end before its start: as near as can be; its start after its end: the same)
    t.ok("/api/sounds/change", json!({ "id": id, "to": 0.5 }));
    assert_eq!(t.sound("Bell for Sunday")["to"], 1.3);
    t.ok("/api/sounds/change", json!({ "id": id, "from": 5.0 }));
    assert_eq!(t.sound("Bell for Sunday")["from"], 1.25);
    t.ok("/api/sounds/change", json!({ "id": id, "from": 2, "to": 99 }));
    assert_eq!((t.sound("Bell for Sunday")["from"].as_f64(), t.sound("Bell for Sunday")["to"].as_f64()), (Some(2.0), t.sound("Bell for Sunday")["length"].as_f64()));
    // the order, and what the tab itself remembers
    let film = t.sound("film")["id"].clone();
    t.ok("/api/sounds/order", json!({ "ids": [id, film] }));
    t.ok("/api/sounds/options", json!({ "solo": false, "duck": true, "volume": 60 }));
    assert_eq!(t.names(), ["Bell for Sunday", "film", "جرس الكنيسة"]);
    // the program started again: all of it as it was
    t.all_ready();
    let was = t.get("/api/sounds").1;
    drop(t);
    let t = tab(&d);
    assert_eq!(t.get("/api/sounds").1, was);
    // a wave is a picture of a thousand columns
    assert_eq!(t.get(&format!("/api/sounds/wave?id={}", film.as_str().unwrap_or(""))), (200, json!(1000)));
    // deleted: its file and its wave too, the others stay
    t.ok("/api/sounds/remove", json!({ "id": film }));
    assert_eq!(t.names(), ["Bell for Sunday", "جرس الكنيسة"]);
    assert!(!d.join("sounds").join("film.m4a").exists() && std::fs::read_dir(d.join("sounds").join("waves")).expect("waves").count() == 2);
    assert_eq!(t.post("/api/sounds/remove", json!({ "id": film })).0, 400);
}

#[test]
fn a_spoilt_list_is_made_again_from_the_files() {
    let d = folder("spoilt");
    std::fs::create_dir_all(d.join("sounds")).expect("a folder");
    std::fs::copy(data("tone.ogg"), d.join("sounds").join("Bell.ogg")).expect("copied");
    std::fs::write(d.join("sounds").join("sounds.json"), "{ \"sounds\": [ { \"id\": \"a\", ").expect("written");
    let t = tab(&d);
    assert_eq!(t.names(), ["Bell"]);
    assert!(d.join("sounds").join("sounds.broken.json").is_file() && t.app.log.lock().expect("log").iter().any(|l| l.contains("sounds.broken.json")));
    t.ok("/api/sounds/ready", json!({ "on": true }));
    until("its length is found", || t.sound("Bell")["length"].as_f64().is_some_and(|l| (l - 6.0).abs() < 0.03));
    // a file taken away by hand: not in the list any more; a path out of the folder: never
    drop(t);
    std::fs::remove_file(d.join("sounds").join("Bell.ogg")).expect("gone");
    std::fs::write(d.join("sounds").join("sounds.json"), json!({ "sounds": [{ "id": "a1", "file": "Bell.ogg", "name": "Bell" }, { "id": "b2", "file": "..\\settings.json", "name": "x" }, { "id": "c", "file": "../../x.mp3" }] }).to_string())
        .expect("written");
    assert!(tab(&d).names().is_empty());
}

#[test]
fn a_press_plays_and_a_press_stops() {
    let d = folder("press");
    let t = tab(&d);
    for n in ["a", "b"] {
        let p = d.join(format!("{n}.wav"));
        wav(&p, 48000, &whole(48000));
        t.ok("/api/sounds/add", json!({ "paths": [p] }));
    }
    t.all_ready();
    t.ok("/api/sounds/ready", json!({ "on": true }));
    let (a, b) = (t.sound("a")["id"].clone(), t.sound("b")["id"].clone());
    // how long from the press to the first frame; a double click is one press, to start it and to stop it
    let twice = || std::thread::sleep(Duration::from_millis(400));
    let mut ms = vec![];
    for _ in 0..4 {
        let at = Instant::now();
        t.ok("/api/sounds/press", json!({ "id": a }));
        until("it is heard", || t.s.heard(a.as_str().unwrap_or("")).is_some_and(|h| h > at));
        ms.push(t.s.heard(a.as_str().unwrap_or("")).map_or(0.0, |h| (h - at).as_secs_f64() * 1000.0));
        t.ok("/api/sounds/press", json!({ "id": a }));
        assert_eq!(t.playing(), [("a".to_string(), false)]);
        twice();
        t.ok("/api/sounds/press", json!({ "id": a }));
        t.ok("/api/sounds/press", json!({ "id": a }));
        until("it is over", || t.playing().is_empty());
        twice();
        assert!(t.playing().is_empty());
    }
    println!("pressed to the first frame: {ms:.1?} ms (the stand-in asks every 50 ms)");
    // one at a time: the other goes when one starts, with its own fade
    t.ok("/api/sounds/change", json!({ "id": a, "fadeOut": 0.4 }));
    t.ok("/api/sounds/press", json!({ "id": a }));
    std::thread::sleep(Duration::from_millis(120));
    t.ok("/api/sounds/press", json!({ "id": b }));
    assert_eq!(t.playing(), [("a".to_string(), true), ("b".to_string(), false)]);
    until("a has gone", || t.playing() == [("b".to_string(), false)]);
    // both at once
    t.ok("/api/sounds/options", json!({ "solo": false }));
    t.ok("/api/sounds/press", json!({ "id": a }));
    assert_eq!(t.playing(), [("b".to_string(), false), ("a".to_string(), false)]);
    // where they are is told: the console draws it from that
    std::thread::sleep(Duration::from_millis(300));
    let v = t.get("/api/sounds").1;
    let at = v["playing"][0]["at"].as_f64().unwrap_or(0.0);
    assert!((0.2..3.0).contains(&at) && v["playing"][0]["to"] == 6.0, "{v}");
    // (again while it goes: it begins again)
    twice();
    t.ok("/api/sounds/stop", json!({ "id": a, "over": 5 }));
    t.ok("/api/sounds/press", json!({ "id": a }));
    assert_eq!(t.playing().iter().filter(|p| p.0 == "a" && !p.1).count(), 1);
    until("the first one has gone", || t.playing().len() == 2);
    // all of them out slowly, then at once
    t.ok("/api/sounds/stop", json!({ "over": 5 }));
    assert!(t.playing().iter().all(|p| p.1) && t.playing().len() == 2);
    t.ok("/api/sounds/stop", json!({ "over": 0 }));
    until("all is quiet", || t.playing().is_empty());
    // from a place in it; to its end by itself, and every page is told
    let n = t.app.events("sounds").len();
    t.ok("/api/sounds/play", json!({ "id": b, "at": 5.7 }));
    until("it is over by itself", || t.playing().is_empty());
    let said = t.app.events("sounds");
    assert!(said.len() >= n + 2 && said.last().is_some_and(|v| v["playing"] == json!([])));
    // its file gone: said, nothing breaks
    twice();
    std::fs::remove_file(d.join("sounds").join("b.wav")).expect("gone");
    assert_eq!(t.post("/api/sounds/press", json!({ "id": b })), (400, json!({ "error": "Its file is gone from this PC." })));
    assert_eq!(t.post("/api/sounds/press", json!({ "id": "nothing" })).0, 400);
}

/// The place a hand is on, over the wave: of a sound that plays, and of one that does not.
#[test]
fn heard_from_another_place() {
    let d = folder("seek");
    let t = tab(&d);
    let p = d.join("a.wav");
    wav(&p, 48000, &whole(48000));
    let id = t.ok("/api/sounds/add", json!({ "paths": [p] }))["added"][0]["id"].clone();
    t.all_ready();
    let lines = |what: &str| t.app.log.lock().expect("log").iter().filter(|l| l.starts_with(what)).count();
    // it does not play: it begins there
    let v = t.ok("/api/sounds/seek", json!({ "id": id, "at": 2.0, "from": 2.0, "to": 5.0 }));
    assert_eq!((v[0]["id"].clone(), v[0]["at"].as_f64(), v[0]["from"].as_f64(), v[0]["to"].as_f64(), v.as_array().map(Vec::len)), (id.clone(), Some(2.0), Some(2.0), Some(5.0), Some(1)));
    until("it is heard", || t.s.heard(id.as_str().unwrap_or("")).is_some());
    // it plays: the same one, elsewhere; the answer says so, and only that
    let n = t.app.events("sounds").len();
    for k in 0..20 {
        let at = 0.3 + k as f64 * 0.25;
        let v = t.ok("/api/sounds/seek", json!({ "id": id, "at": at, "from": 2.0, "to": 5.0 }));
        assert_eq!((v.as_array().map(Vec::len), v[0]["n"].as_u64(), v[0]["at"].as_f64()), (Some(1), Some(1), Some(at)));
        // (after its part: on to the end of the file, once)
        assert_eq!(v[0]["to"].as_f64(), Some(if at >= 5.0 { 6.0 } else { 5.0 }));
        std::thread::sleep(Duration::from_millis(12));
    }
    assert_eq!((t.app.events("sounds").len(), lines("Played"), lines("Over")), (n, 1, 0));
    t.ok("/api/sounds/seek", json!({ "id": id, "at": 5.9, "from": 2.0, "to": 5.0 }));
    until("it is over by itself, at the end of its file", || t.playing().is_empty());
    assert_eq!((lines("Played"), lines("Over")), (1, 1));
    // a press on another one with its place still awaited; that one goes, and nothing is left behind
    t.ok("/api/sounds/seek", json!({ "id": id, "at": 1.0 }));
    t.ok("/api/sounds/seek", json!({ "id": id, "at": 3.0 }));
    t.ok("/api/sounds/stop", json!({ "over": 0 }));
    until("quiet", || t.playing().is_empty());
    // a volume while it moves: heard, not kept; no page is told
    t.ok("/api/sounds/play", json!({ "id": id }));
    let n = t.app.events("sounds").len();
    t.ok("/api/sounds/live", json!({ "id": id, "volume": 35 }));
    t.ok("/api/sounds/live", json!({ "volume": 40 }));
    let v = t.get("/api/sounds").1;
    assert_eq!((v["playing"][0]["volume"].as_f64(), v["sounds"][0]["volume"].as_f64(), v["volume"].as_f64(), t.app.events("sounds").len()), (Some(35.0), Some(100.0), Some(100.0), n));
    t.ok("/api/sounds/change", json!({ "id": id, "volume": 35 }));
    assert_eq!(t.sound("a")["volume"], 35.0);
    assert_eq!(t.post("/api/sounds/seek", json!({ "id": "nothing", "at": 1 })).0, 400);
}

/// The user (28 Dec 2026): "give us a button to export and import all of these sounds at once, with all of their settings."
#[test]
fn all_of_them_to_another_computer() {
    let (d, d2) = (folder("export"), folder("import"));
    let t = tab(&d);
    let p = d.join("twice.wav");
    wav(&p, 48000, &whole(48000));
    let ar = d.join("جرس الكنيسة.mp3");
    std::fs::copy(data("tone.mp3"), &ar).expect("copied");
    t.ok("/api/sounds/add", json!({ "paths": [ar, p, data("film.mp4"), p] }));
    t.all_ready();
    let id = |t: &Tab, n: &str| t.sound(n)["id"].clone();
    // (one file twice, each with its own part)
    t.ok("/api/sounds/change", json!({ "id": id(&t, "twice"), "volume": 135, "fadeIn": 0.5, "fadeOut": 2.5, "from": 1.25, "to": 4.5 }));
    t.ok("/api/sounds/change", json!({ "id": id(&t, "twice (2)"), "repeat": true, "name": "Five minutes: «hymn» / 2" }));
    t.ok("/api/sounds/order", json!({ "ids": [id(&t, "film"), id(&t, "twice"), id(&t, "جرس الكنيسة")] }));
    t.ok("/api/sounds/options", json!({ "solo": false, "duck": true, "volume": 64 }));
    let zip = d.join("كل الأصوات 2026-12-28.zip");
    assert_eq!(t.ok("/api/sounds/export", json!({ "path": zip })), json!({ "count": 4 }));
    assert!(!d.join("كل الأصوات 2026-12-28.zip.part").exists());
    // (over the last one; to a place that is not there; as another kind of file)
    t.ok("/api/sounds/export", json!({ "path": zip }));
    for (p, says) in [(d.join("nowhere").join("x.zip"), "not there any more"), (d.join("sounds").join("sounds.json"), "has to end in .zip"), (d.clone(), "has to end in .zip")] {
        let (st, v) = t.post("/api/sounds/export", json!({ "path": p }));
        assert!(st == 400 && v["error"].as_str().is_some_and(|e| e.contains(says)), "{v}");
    }
    // a computer with none: all of them in their order, as they were, and the tab plays as it did there
    let how = |t: &Tab| {
        let mut v = t.get("/api/sounds").1;
        v["sounds"].as_array_mut().into_iter().flatten().for_each(|s| {
            for k in ["id", "file"] {
                s[k] = Value::Null;
            }
        });
        v
    };
    let u = tab(&d2);
    let v = u.ok("/api/sounds/import", json!({ "path": zip }));
    assert_eq!(v, json!({ "added": 4, "there": 0, "set": 0, "other": [], "failed": [] }));
    u.all_ready();
    assert_eq!(how(&u), how(&t));
    // each with its own sound in it, and it is all there when the program starts again
    for s in t.get("/api/sounds").1["sounds"].as_array().expect("sounds") {
        let there = u.sound(s["name"].as_str().unwrap_or(""));
        let of = |d: &Path, s: &Value| std::fs::read(d.join("sounds").join(s["file"].as_str().unwrap_or(""))).expect("its file");
        assert!(of(&d, s) == of(&d2, &there), "{s}");
    }
    let was = how(&u);
    drop(u);
    let u = tab(&d2);
    assert_eq!(how(&u), was);
    // once more: nothing is there twice, nothing changes
    let none = json!({ "added": 0, "there": 4, "set": 0, "other": [], "failed": [] });
    assert_eq!(u.ok("/api/sounds/import", json!({ "path": zip })), none);
    // played another way here meanwhile, or named otherwise: said, and left alone until the operator wants it as in the
    // file; one deleted here is added again; what is only here stays
    u.ok("/api/sounds/change", json!({ "id": id(&u, "twice"), "volume": 80, "to": 6 }));
    u.ok("/api/sounds/change", json!({ "id": id(&u, "film"), "name": "Film" }));
    u.ok("/api/sounds/remove", json!({ "id": id(&u, "جرس الكنيسة") }));
    u.ok("/api/sounds/add", json!({ "paths": [data("tone.ogg")] }));
    u.ok("/api/sounds/options", json!({ "volume": 90 }));
    let v = u.ok("/api/sounds/import", json!({ "path": zip }));
    assert_eq!(v, json!({ "added": 1, "there": 1, "set": 0, "other": ["film", "twice"], "failed": [] }));
    assert_eq!((u.sound("twice")["volume"].as_f64(), u.names()), (Some(80.0), ["Film", "twice", "Five minutes: «hymn» / 2", "tone", "جرس الكنيسة"].map(String::from).to_vec()));
    let v = u.ok("/api/sounds/import", json!({ "path": zip, "settle": true }));
    assert_eq!(v, json!({ "added": 0, "there": 2, "set": 2, "other": [], "failed": [] }));
    assert_eq!(u.names(), ["film", "twice", "Five minutes: «hymn» / 2", "tone", "جرس الكنيسة"]);
    assert_eq!((u.sound("twice")["volume"].as_f64(), u.sound("twice")["to"].as_f64(), u.get("/api/sounds").1["volume"].as_f64()), (Some(135.0), Some(4.5), Some(90.0)));
    assert!(!d2.join("sounds").join("adding").exists());
}

/// A set that a Mac's browser unpacked, one packed again by hand, one that is damaged, one made by somebody else.
#[test]
fn sets_of_every_kind() {
    let d = folder("sets");
    let t = tab(&d);
    let bell = std::fs::read(data("tone.mp3")).expect("read");
    let one = |file: &str, name: &str| json!({ "id": "s1", "file": file, "name": name, "length": 6.0, "volume": 70 });
    let list = |s: Vec<Value>| json!({ "solo": true, "sounds": s }).to_string();
    let import = |p: &Path| t.post("/api/sounds/import", json!({ "path": p }));
    // unpacked: its folder, or the list in it
    let f = d.join("Sounds 2026-12-28");
    std::fs::create_dir_all(&f).expect("a folder");
    std::fs::write(f.join("Bell.mp3"), &bell).expect("written");
    std::fs::write(f.join("sounds.json"), list(vec![one("Bell.mp3", "Bell"), one("gone.mp3", "Gone")])).expect("written");
    let (st, v) = import(&f);
    assert_eq!((st, v["added"].as_u64(), v["failed"].clone()), (200, Some(1), json!([{ "name": "Gone", "error": "Its file is not there." }])));
    assert_eq!(t.sound("Bell")["volume"], 70.0);
    assert_eq!(import(&f.join("sounds.json")).1["there"], 1);
    // packed again: in a folder, with a Mac's shadows beside it (two of the same file, played in two ways)
    let zip = |name: &str, parts: &[(&str, &[u8])]| {
        let p = d.join(name);
        let mut w = aca_zip::Writer::new(std::fs::File::create(&p).expect("made"), [2026, 12, 28, 9, 0, 0]);
        parts.iter().for_each(|(n, b)| w.add(n, &mut &b[..]).expect("added"));
        w.finish().expect("whole");
        p
    };
    let l = list(vec![one("Bell.mp3", "Bell"), one("Bell.mp3", "Bell again")]);
    let p = zip("again.zip", &[("__MACOSX/Sounds/._sounds.json", b"\0\x05"), ("Sounds/Bell.mp3", &bell), ("Sounds/sounds.json", l.as_bytes())]);
    let v = import(&p).1;
    assert_eq!((v["there"].as_u64(), v["added"].as_u64(), t.names()), (Some(1), Some(1), vec!["Bell".into(), "Bell again".into()]));
    // nothing of it is taken from, or put, anywhere else; what is no sound is no sound here either
    let l = list(vec![one("..\\..\\settings.json", "a"), one("x.exe", "Program"), one("words.mp3", "Words")]);
    let p = zip("bad.zip", &[("sounds.json", l.as_bytes()), ("x.exe", &std::fs::read(data("tone.ogg")).expect("read")), ("words.mp3", b"words words words")]);
    let v = import(&p).1;
    assert_eq!((v["added"].as_u64(), v["failed"].as_array().map(Vec::len)), (Some(0), Some(2)), "{v}");
    // damaged on its way: that one is not taken, the others are
    let mut other = bell.clone();
    other.truncate(bell.len() / 2);
    let l = list(vec![one("a.mp3", "A"), one("b.mp3", "B")]);
    let p = zip("damaged.zip", &[("a.mp3", &bell[..bell.len() - 2000]), ("b.mp3", &other), ("sounds.json", l.as_bytes())]);
    let mut b = std::fs::read(&p).expect("read");
    b[20_000] ^= 0x55;
    std::fs::write(&p, &b).expect("written");
    let v = import(&p).1;
    assert_eq!((v["added"].as_u64(), v["failed"].clone()), (Some(1), json!([{ "name": "A", "error": "It is damaged." }])));
    assert_eq!(t.names(), ["Bell", "Bell again", "B"]);
    // half of a file, a zip file of something else, a sound, nothing
    std::fs::write(d.join("half.zip"), &b[..b.len() / 2]).expect("written");
    let not = "That file has no sounds of this app in it. Choose one that was made with Export.";
    for p in [d.join("half.zip"), zip("other.zip", &[("readme.txt", b"hello")]), data("tone.mp3"), folder("sets-empty")] {
        assert_eq!(import(&p), (400, json!({ "error": not })), "{p:?}");
    }
    assert_eq!(import(&d.join("nowhere.zip")), (400, json!({ "error": "That file is not there any more." })));
    // the same one twice at the same moment: there once
    let l = list(vec![one("bell.ogg", "Ogg")]);
    let p = zip("twice.zip", &[("bell.ogg", &std::fs::read(data("tone.ogg")).expect("read")), ("sounds.json", l.as_bytes())]);
    std::thread::scope(|s| (0..3).for_each(|_| _ = s.spawn(|| import(&p))));
    assert_eq!(t.names().iter().filter(|n| n.starts_with("Ogg")).count(), 1);
    // no sounds: nothing to export
    assert_eq!(tab(&folder("sets-none")).post("/api/sounds/export", json!({ "path": d.join("x.zip") })).0, 400);
    assert!(!d.join("x.zip").exists());
}

#[test]
fn a_video_is_quieter_under_a_sound() {
    let d = folder("under");
    let t = tab(&d);
    let p = d.join("a.wav");
    wav(&p, 48000, &whole(48000));
    let id = t.ok("/api/sounds/add", json!({ "paths": [p] }))["added"][0]["id"].clone();
    // what the display is told: how much of the video's volume is left (its own volume is never spoken of)
    let told = || -> Vec<f64> {
        t.app.events("video-control").iter().inspect(|v| assert_eq!(v["action"], "under")).filter_map(|v| v["to"].as_f64()).collect()
    };
    // (not asked for: the video is left alone)
    t.ok("/api/sounds/play", json!({ "id": id }));
    t.ok("/api/sounds/stop", json!({}));
    until("quiet", || t.playing().is_empty());
    assert!(told().is_empty());
    // it is quieter from the first sound to the last one's going, and once only, though they come one after another
    t.ok("/api/sounds/options", json!({ "duck": true }));
    t.ok("/api/sounds/play", json!({ "id": id }));
    t.ok("/api/sounds/play", json!({ "id": id }));
    assert_eq!(told(), [0.25]);
    t.ok("/api/sounds/stop", json!({ "over": 3 }));
    assert_eq!(told(), [0.25, 1.0]);
    // the switch turned off while one plays; a sound that ends by itself
    t.ok("/api/sounds/play", json!({ "id": id }));
    t.ok("/api/sounds/options", json!({ "duck": false }));
    assert_eq!(told(), [0.25, 1.0, 0.25, 1.0]);
    t.ok("/api/sounds/options", json!({ "duck": true }));
    t.ok("/api/sounds/play", json!({ "id": id, "at": 5.8 }));
    until("quiet", || t.playing().is_empty());
    assert_eq!(told(), [0.25, 1.0, 0.25, 1.0, 0.25, 1.0]);
}

#[test]
fn nothing_half_made_stays() {
    let d = folder("half");
    let dir = d.join("sounds");
    // the program ended while a file was being added: what there was of it is no sound
    std::fs::create_dir_all(dir.join("adding")).expect("a folder");
    std::fs::copy(data("tone.mp3"), dir.join("adding").join("sound.mp3")).expect("copied");
    let t = tab(&d);
    assert!(t.names().is_empty() && !dir.join("adding").exists());
    let files = || {
        let mut f: Vec<String> = std::fs::read_dir(&dir).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        f.retain(|n| n != "waves");
        f.sort();
        f
    };
    let failed = |p: &Path| -> String {
        let v = t.ok("/api/sounds/add", json!({ "paths": [p] }));
        assert_eq!(v["added"], json!([]), "{v}");
        v["failed"][0]["error"].as_str().unwrap_or("").to_string()
    };
    // words, nothing at all, a film with no sound in it, half an MP4 (what it is comes at its end), a folder, one that
    // is not there
    let words = d.join("words.mp3");
    std::fs::write(&words, "words ".repeat(500)).expect("written");
    assert!(failed(&words).starts_with("That is not a sound this app can read"));
    let empty = d.join("empty.wav");
    std::fs::write(&empty, "").expect("written");
    assert_eq!(failed(&empty), "There is no sound in that file.");
    let silent = d.join("only a head.wav");
    wav(&silent, 48000, &[]);
    assert_eq!(failed(&silent), "There is no sound in that file.");
    let half = d.join("half.m4a");
    let b = std::fs::read(data("tone.m4a")).expect("read");
    std::fs::write(&half, &b[..b.len() / 3]).expect("written");
    assert!(!failed(&half).is_empty());
    assert!(!failed(&d).is_empty());
    assert_eq!(failed(&d.join("nowhere.mp3")), "That file is not there any more.");
    assert_eq!(files(), Vec::<String>::new());
    #[cfg(windows)]
    {
        // another program has it for itself
        use std::os::windows::fs::OpenOptionsExt;
        let p = d.join("held.wav");
        wav(&p, 48000, &whole(48000));
        let held = std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(&p).expect("held");
        assert_eq!(failed(&p), "Another program is using that file.");
        drop(held);
        assert_eq!(files(), Vec::<String>::new());
    }
    // one file twice at the same moment: two sounds, each with its own file. (It may only be read: the copies can go.)
    let p = d.join("twice.wav");
    wav(&p, 48000, &whole(48000));
    let mut only = std::fs::metadata(&p).expect("there").permissions();
    only.set_readonly(true);
    std::fs::set_permissions(&p, only).expect("set");
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| t.ok("/api/sounds/add", json!({ "paths": [p] })));
        }
    });
    t.all_ready();
    let mut names = t.names();
    names.sort();
    assert_eq!(names, ["twice", "twice (2)"]);
    until("the list is written", || files() == ["sounds.json", "twice (2).wav", "twice.wav"]);
    for n in names {
        t.ok("/api/sounds/remove", json!({ "id": t.sound(&n)["id"] }));
    }
    assert_eq!(files(), ["sounds.json"]);
}

#[test]
fn a_part_of_a_video_and_who_may_ask() {
    let d = folder("part-route");
    let t = tab(&d);
    let b = std::fs::read(data("pieces.webm")).expect("read");
    let head = json!({ "runs": [{ "bytes": b.len(), "shift": 0 }] }).to_string();
    let body = [(head.len() as u32).to_le_bytes().to_vec(), head.into_bytes(), b].concat();
    let ask = |path: &str, more: &[(&str, &str)], remote: &str, outside: bool| {
        let mut r = request("POST", path, body.clone());
        r.headers.extend(more.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        (r.remote, r.outside) = (remote.into(), outside);
        answer(t.s.handle(&r).expect("a route"))
    };
    let path = "/api/sounds/part?name=Offertory+hymn&from=1.5&to=3.25";
    let (st, v) = ask(path, &[("origin", "http://localhost:5400")], "127.0.0.1", false);
    assert_eq!((st, v["name"].as_str(), v["length"].as_f64(), v["file"].as_str()), (200, Some("Offertory hymn"), Some(1.75), Some("Offertory hymn.ogg")), "{v}");
    // another web site's page in this computer's browser
    assert_eq!(ask(path, &[("origin", "https://example.com")], "127.0.0.1", false).0, 403);
    // (what is no video's sound)
    let (st, v) = answer(t.s.handle(&request("POST", path, "nothing")).expect("a route"));
    assert_eq!((st, v), (400, json!({ "error": "The sound did not come whole." })));
    // another computer or phone on the church's network, and one from outside: nothing at all of this, reading neither
    let asks = [("GET", "/api/sounds"), ("GET", "/api/sounds/wave?id=x"), ("POST", "/api/sounds/press"), ("POST", "/api/sounds/add"), ("POST", path), ("POST", "/api/sounds/remove"), ("POST", "/api/sounds/export"), ("POST", "/api/sounds/import"), ("GET", "/sound.html"), ("GET", "/sound/fonts/IBMPlexSans-400.ttf")];
    for (remote, outside) in [("192.168.1.30", false), ("127.0.0.1", true), ("::1", true)] {
        for (m, p) in asks {
            let mut r = request(m, p, "{}");
            (r.remote, r.outside) = (remote.into(), outside);
            assert_eq!(answer(t.s.handle(&r).expect("a route")), (403, json!({ "error": "Only on this PC." })), "{m} {p} from {remote}");
        }
    }
    // what is not ours is left to the others (this computer's own look at the page: the server's)
    for (m, p) in [("GET", "/api/images"), ("POST", "/api/sounds/nothing"), ("GET", "/sound.html"), ("GET", "/")] {
        assert!(t.s.handle(&request(m, p, "")).is_none(), "{m} {p}");
    }
}

/// no speakers: said once, nothing is left playing, and the next press tries again
#[test]
fn a_computer_with_no_speakers() {
    let d = folder("no-speakers");
    let t = tab_on(&d, Where::Missing);
    let p = d.join("a.wav");
    wav(&p, 48000, &whole(48000));
    let id = t.ok("/api/sounds/add", json!({ "paths": [p] }))["added"][0]["id"].clone();
    t.ok("/api/sounds/options", json!({ "duck": true }));
    // (the tab in view waits for speakers that never come: nothing is said of that)
    t.ok("/api/sounds/ready", json!({ "on": true }));
    std::thread::sleep(Duration::from_millis(1300));
    assert!(t.app.events("notice").is_empty());
    for n in 1..=2 {
        t.ok("/api/sounds/play", json!({ "id": id }));
        until("it is said", || t.app.events("notice").len() == n);
        until("nothing is left playing", || t.playing().is_empty());
        until("the video is as it was", || t.app.events("video-control").last().is_some_and(|v| v["to"] == 1.0));
        assert_eq!(t.app.events("notice")[n - 1]["message"], "The sound could not be played: this PC has no speakers now.");
    }
    let at = Instant::now();
    Module::stop(&*t.s);
    assert!(at.elapsed() < Duration::from_millis(1200), "{:?}", at.elapsed());
}

#[test]
fn it_ends_with_the_program() {
    let d = folder("ends");
    let t = tab(&d);
    let p = d.join("a.wav");
    wav(&p, 48000, &whole(48000));
    let id = t.ok("/api/sounds/add", json!({ "paths": [p] }))["added"][0]["id"].clone();
    t.ok("/api/sounds/press", json!({ "id": id }));
    std::thread::sleep(Duration::from_millis(100));
    let at = Instant::now();
    Module::stop(&*t.s);
    assert!(at.elapsed() < Duration::from_millis(500), "{:?}", at.elapsed());
}

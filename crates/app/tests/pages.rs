//! Every call the pages make (web-dev/app.js, index.html, settings.html, welcome.js; web/remote.html, display.html,
//! cast.html), made against the whole backend on 127.0.0.1 (a stand-in speech engine, a scratch data folder, every
//! internet service at a stand-in on 127.0.0.1): each must be answered (not 404) with JSON of the shape the page reads,
//! or with its refusal where it would reach the internet. And every event the pages listen for must come on the stream.
//! `-- --nocapture` prints the table (crates/app/NOTES.md has it).
mod common;
use aca_app::SpeechChoice;
use aca_speech_api::{SpeechEngine, SpeechEvent};
use common::*;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A speech engine that hears what the test says it heard.
#[derive(Default)]
struct Stand {
    on: AtomicBool,
    cfg: Mutex<Value>,
    input: Mutex<Value>,
    subs: Mutex<Vec<Sender<SpeechEvent>>>,
}
impl Stand {
    fn emit(&self, e: SpeechEvent) {
        self.subs.lock().unwrap().retain(|s| s.send(e.clone()).is_ok());
    }
}
impl SpeechEngine for Stand {
    fn status(&self) -> Value {
        let on = self.on.load(Ordering::SeqCst);
        json!({ "state": if on { "listening" } else { "ready" }, "message": "", "installed": true, "listening": on, "running": true,
            "input": self.input(), "inputState": null, "file": null, "backlog": 0, "speed": null, "recording": null, "device": "cpu",
            "where": "processor", "gpu": "", "model": "stand-in", "test": null })
    }
    fn devices(&self) -> Value {
        json!({ "mics": [{ "name": "Mic A", "default": true }], "speakers": [{ "name": "Speakers", "default": true }], "error": null, "loopback": true, "os": "win32" })
    }
    fn log(&self) -> Vec<String> {
        vec!["12:00:00 stand-in engine".into()]
    }
    fn add_log(&self, _: &str) {}
    fn listening(&self) -> bool {
        self.on.load(Ordering::SeqCst)
    }
    fn set_listening(&self, on: bool) {
        self.on.store(on, Ordering::SeqCst);
        self.emit(SpeechEvent::Status(self.status()));
    }
    fn set_config(&self, patch: Value) {
        let mut c = self.cfg.lock().unwrap();
        if !c.is_object() {
            *c = json!({});
        }
        for (k, v) in patch.as_object().cloned().unwrap_or_default() {
            c[k] = v;
        }
    }
    fn config(&self) -> Value {
        self.cfg.lock().unwrap().clone()
    }
    fn set_input(&self, spec: Value) {
        *self.input.lock().unwrap() = spec;
    }
    fn input(&self) -> Value {
        let i = self.input.lock().unwrap().clone();
        if i.is_object() { i } else { json!({ "kind": "mic", "name": "" }) }
    }
    fn file_control(&self, _: &str, _: Option<f64>) {}
    fn set_phrases(&self, _: Vec<String>, _: Vec<String>) {}
    fn transcribe_once(&self, _: &std::path::Path) -> Result<String, String> {
        Ok("يوحنا ٣: ١٦".into())
    }
    fn refresh_devices(&self) {
        self.emit(SpeechEvent::Devices(self.devices()));
    }
    fn set_cloud_key(&self, _: &str) {}
    fn start(&self) {
        self.emit(SpeechEvent::Status(self.status()));
    }
    fn stop(&self) {}
    fn restart(&self) {}
    fn subscribe(&self) -> std::sync::mpsc::Receiver<SpeechEvent> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.subs.lock().unwrap().push(tx);
        rx
    }
}

/// What a call must give back.
enum Want {
    /// 200 and a JSON object with these fields
    Json(&'static [&'static str]),
    /// this status and a JSON object whose `error` (or `message`) holds this text
    Refused(u16, &'static str),
    /// 200 and this content type
    File(&'static str),
}

struct Row {
    pages: &'static str,
    call: String,
    by: &'static str,
    result: String,
    ok: bool,
}

struct Walk {
    port: u16,
    rows: Vec<Row>,
}
impl Walk {
    fn check(&mut self, pages: &'static str, by: &'static str, method: &str, path: &str, body: Option<Value>, want: Want) -> Value {
        let a = match &body {
            Some(b) => post(self.port, path, b),
            None if method == "POST" => call(self.port, "POST", path, None, &[]),
            None => get(self.port, path),
        };
        self.judge(pages, by, &format!("{method} {path}"), a, want)
    }
    fn judge(&mut self, pages: &'static str, by: &'static str, call: &str, a: Answer, want: Want) -> Value {
        let j = a.json();
        let keys = |j: &Value| j.as_object().map(|o| {
            let k: Vec<String> = o.keys().take(6).cloned().collect();
            k.join(", ") + if o.len() > 6 { ", …" } else { "" }
        }).unwrap_or_default();
        let (ok, result) = match want {
            Want::Json(need) => {
                let miss: Vec<&str> = need.iter().filter(|k| j.get(**k).is_none()).copied().collect();
                (a.status == 200 && j.is_object() && miss.is_empty(),
                    if a.status != 200 || !j.is_object() { format!("{} {}", a.status, short(&a.text())) }
                    else if miss.is_empty() { format!("OK {{{}}}", keys(&j)) } else { format!("missing {}: {{{}}}", miss.join(", "), keys(&j)) })
            }
            Want::Refused(status, text) => {
                let msg = j.get("error").or_else(|| j.get("message")).and_then(Value::as_str).unwrap_or("").to_string();
                (a.status == status && msg.contains(text), format!("{} refused: {}", a.status, short(&msg)))
            }
            Want::File(ct) => {
                let got = a.header("content-type").unwrap_or("").to_string();
                (a.status == 200 && got.starts_with(ct), format!("{} {} ({} bytes)", a.status, got, a.body.len()))
            }
        };
        self.rows.push(Row { pages, call: call.to_string(), by, result, ok });
        j
    }
    fn table(&self) -> String {
        let mut s = String::from("| page(s) | call | answered by | result |\n|---|---|---|---|\n");
        for r in &self.rows {
            s += &format!("| {} | `{}` | {} | {}{} |\n", r.pages, r.call.replace('|', "\\|"), r.by, if r.ok { "" } else { "**FAIL** " }, r.result.replace('|', "\\|"));
        }
        s
    }
}

fn short(s: &str) -> String {
    let s: String = s.chars().take(90).collect();
    s.replace('\n', " ")
}

const C: &str = "console";
const S: &str = "settings";
const R: &str = "remote";
const V: &str = "viewer";
const D: &str = "display";

#[test]
fn every_call_and_event_of_the_pages() {
    let net = internet();
    let data = scratch("pages");
    let stand = Arc::new(Stand::default());
    let b = start(options(&data, &net, SpeechChoice::Given(stand.clone())));
    let port = b.ports.port;
    let ev = events(port);
    let mut w = Walk { port, rows: Vec::new() };
    let pin = std::fs::read_to_string(data.join("settings.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|s| s.get("remotePin").and_then(Value::as_str).map(str::to_string)).expect("a PIN in settings.json");

    // ---- the pages and their files
    // (the old console's own pages: only where they are, not in the repository)
    let dev = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web-dev").is_dir();
    for (p, ct, by) in [("/", "text/html", "server (web-dev/index.html)"), ("/settings", "text/html", "server (web-dev/settings.html)"),
        ("/display", "text/html", "server (web/display.html)"), ("/remote", "text/html", "server (web/remote.html)"),
        ("/viewer", "text/html", "server (web/remote.html as viewer)"), ("/cast", "text/html", "server (web/cast.html)"),
        ("/add", "text/html", "server (web/add.html)"),
        ("/app.js", "text/javascript", "server (web-dev)"), ("/engine.js", "text/javascript", "server (web-dev)"),
        ("/welcome.js", "text/javascript", "server (web-dev)"), ("/i18n.js", "text/javascript", "server (web)"),
        ("/qr.js", "text/javascript", "server (web)"), ("/fonts.js", "text/javascript", "server (web)"), ("/styles.css", "text/css", "server (web)")] {
        if by.contains("web-dev") && !dev {
            continue;
        }
        let a = get(port, p);
        w.judge("all", by, &format!("GET {p}"), a, Want::File(ct));
    }

    // ---- what every page reads first
    w.check("console, settings, cast", "server", "GET", "/api/status", None, Want::Json(&["version", "desktop", "bibles", "english", "speech", "addresses", "secureAddresses"]));
    w.check("console, settings", "server", "GET", "/api/settings", None, Want::Json(&["speechProvider", "uiLang", "font"]));
    w.check("console, settings", "server", "POST", "/api/settings", Some(json!({ "listenLang": "ar" })), Want::Json(&[]));
    w.check("console, settings", "server", "GET", "/api/phrases", None, Want::Json(&["phrases", "custom"]));
    w.check("settings", "server", "POST", "/api/phrases", Some(json!({ "reset": true })), Want::Json(&["phrases", "custom"]));
    w.check("console", "server", "GET", "/api/bible/ar", None, Want::File("application/json"));
    w.check("console", "server", "GET", "/api/bible/en?v=kjv", None, Want::File("application/json"));
    w.check("settings", "server", "GET", "/api/speech", None, Want::Json(&["hardware", "devices", "log", "usage"]));
    w.check("settings", "server", "GET", "/api/remote/pin", None, Want::Json(&["pin"]));
    w.check("console, settings", "server", "GET", "/api/model", None, Want::Json(&["state", "ready"]));
    w.check("console, settings", "server", "POST", "/api/model/install", None, Want::Json(&["state"]));
    w.check("console, settings", "server", "POST", "/api/model/cancel", None, Want::Json(&["state"]));

    // ---- listening and the input
    w.check("console", "server", "POST", "/api/listening", Some(json!({ "on": true })), Want::Json(&[]));
    w.check("console, settings", "server", "POST", "/api/speech/input", Some(json!({ "kind": "mic", "name": "" })), Want::Json(&["state"]));
    w.check("console, settings", "server", "POST", "/api/speech/devices", None, Want::Json(&[]));
    // a microphone that is not plugged in: the notice, and its button
    w.check("settings", "server", "POST", "/api/speech/input", Some(json!({ "kind": "mic", "name": "Mic Z" })), Want::Json(&["state"]));
    w.check("console (a notice's button)", "server", "POST", "/api/speech/keep-default", None, Want::Json(&[]));
    // another speech service chosen, and back (the model event)
    w.check(S, "server", "POST", "/api/settings", Some(json!({ "speechProvider": "soniox" })), Want::Json(&[]));
    w.check(S, "server", "POST", "/api/settings", Some(json!({ "speechProvider": "auto" })), Want::Json(&[]));
    w.check("console, settings", "server", "POST", "/api/speech/restart", None, Want::Json(&[]));
    let up = call(port, "POST", "/api/upload", Some(b"RIFF....WAVEfmt "), &[("x-file-name", "test.wav"), ("Content-Type", "application/octet-stream")]);
    let upj = w.judge(C, "server", "POST /api/upload", up, Want::Json(&["path"]));
    let path = upj.get("path").and_then(Value::as_str).unwrap_or("").to_string();
    w.check(C, "server", "POST", "/api/speech/input", Some(json!({ "kind": "file", "path": path })), Want::Json(&["state"]));
    w.check(C, "server", "POST", "/api/speech/file", Some(json!({ "action": "pause" })), Want::Json(&[]));
    w.check(C, "server", "POST", "/api/listening", Some(json!({ "on": false })), Want::Json(&[]));
    // what the engine says, passed on to the pages
    stand.emit(SpeechEvent::Level(json!({ "db": -30, "speech": 0.8 })));
    stand.emit(SpeechEvent::Music(json!({ "music": 0.1, "bpm": 0 })));
    stand.emit(SpeechEvent::Transcript(json!({ "text": "في البدء كان الكلمة", "final": false, "lang": "ar", "seg": 1 })));
    stand.emit(SpeechEvent::Transcript(json!({ "text": "في البدء كان الكلمة والكلمة كان عند الله", "final": true, "lang": "ar", "seg": 1, "start": 1.0, "dur": 3.0, "ms": 120 })));
    stand.emit(SpeechEvent::File(json!({ "state": "playing", "t": 1.0, "dur": 80.0, "name": "test.wav" })));
    stand.emit(SpeechEvent::Warn("The microphone gives no sound.".into()));
    stand.emit(SpeechEvent::Log("a line for the engine's log".into()));

    // ---- the screen
    w.check(C, "server", "POST", "/api/show", Some(json!({ "type": "verse", "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16", "book": 43, "chapter": 3, "verse": 16,
        "text": "لأنه هكذا أحب الله العالم", "why": "operator" })), Want::Json(&[]));
    w.check(C, "server", "POST", "/api/hold", Some(json!({ "on": true })), Want::Json(&[]));
    w.check(C, "server", "POST", "/api/hold", Some(json!({ "on": false })), Want::Json(&[]));
    w.check(C, "server", "POST", "/api/message", Some(json!({ "title": "Welcome", "text": "Good morning" })), Want::Json(&[]));
    w.check(C, "server", "POST", "/api/back", None, Want::Json(&["ok"]));
    w.check(C, "server", "POST", "/api/clear", None, Want::Json(&[]));
    w.check(C, "server", "POST", "/api/card", Some(json!({ "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16", "ref": { "book": 43, "chapter": 3, "verse": 16, "verseEnd": null }, "source": "ref" })), Want::Json(&[]));
    w.check(C, "server", "POST", "/api/hymn", Some(json!({ "heard": "ترنيمة يا ربي", "how": "named", "found": 0 })), Want::Json(&[]));
    w.check(C, "server", "POST", "/api/found/song", Some(json!({ "key": "h:x", "heard": "x", "how": "named", "songs": [] })), Want::Json(&[]));
    w.check(C, "server", "POST", "/api/found/clear", None, Want::Json(&[]));
    w.check(C, "server", "GET", "/api/plan", None, Want::Json(&["items"]));
    w.check(C, "server", "POST", "/api/plan", Some(json!({ "items": [{ "kind": "verse", "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16", "book": 43, "chapter": 3, "verse": 16 }] })), Want::Json(&["items"]));
    w.check(C, "server", "GET", "/api/history", None, Want::Json(&["today", "days"]));
    let today = get(port, "/api/history").json().get("today").and_then(Value::as_str).unwrap_or("").to_string();
    w.check(C, "server", "GET", &format!("/api/history/day?d={today}"), None, Want::Json(&["rows"]));
    w.check(C, "server", "GET", &format!("/api/history/export?d={today}"), None, Want::File(""));

    // ---- pictures and links
    let png = std::fs::read(root().join("web").join("img").join(first_picture())).expect("a picture");
    let a = call(port, "POST", "/api/images", Some(&png), &[("x-file-name", "test.jpg"), ("Content-Type", "image/jpeg")]);
    let img = w.judge(C, "server", "POST /api/images", a, Want::Json(&[]));
    w.check(C, "server", "GET", "/api/images", None, Want::Json(&["images"]));
    let name = get(port, "/api/images").json()["images"].get(0).and_then(|i| i.get("name").or(Some(i))).and_then(Value::as_str).unwrap_or("").to_string();
    assert!(!name.is_empty(), "uploaded: {img}");
    w.judge(D, "server", "GET /images/<name>", get(port, &format!("/images/{}", enc(&name))), Want::File("image/"));
    w.check(C, "server", "POST", "/api/image", Some(json!({ "name": name, "zoom": 1, "x": 0, "y": 0 })), Want::Json(&[]));
    w.check(C, "server", "GET", "/api/links", None, Want::Json(&["links"]));
    w.check("console, settings", "server", "POST", "/api/links/show", Some(json!({ "kind": "viewer" })), Want::Json(&[]));
    w.check(C, "server", "GET", "/api/pictures/link", None, Want::Json(&["state", "url", "lan"]));
    w.check(C, "server", "POST", "/api/pictures/link", Some(json!({ "action": "open" })), Want::Json(&["state", "url", "lan"]));
    w.check(C, "server", "POST", "/api/images/turn", Some(json!({ "name": name, "turn": 1, "zoom": 1, "x": 0.5, "y": 0.5 })), Want::Json(&[]));
    // (the page that adds pictures from a phone)
    w.check("add", "server", "GET", "/api/pictures/hello", None, Want::Json(&[]));
    let a = call(port, "POST", "/api/pictures/add", Some(&png), &[("x-file-name", "added.jpg"), ("Content-Type", "image/jpeg")]);
    w.judge("add", "server", "POST /api/pictures/add", a, Want::Json(&["name"]));

    // ---- videos (YouTube at the stand-in: refused) and the video on the screen
    w.check("console, settings", "media", "GET", "/api/videos", None, Want::Json(&["playlists"]));
    w.check("console, settings", "media", "POST", "/api/videos/add", Some(json!({ "url": "https://www.youtube.com/watch?v=abcdefghijk" })), Want::Refused(400, ""));
    w.check("console, settings", "media", "POST", "/api/videos/refresh", None, Want::Json(&["playlists"]));
    w.check("console, settings", "media", "POST", "/api/videos/remove", Some(json!({ "id": "nothing" })), Want::Json(&["ok"]));
    w.check(C, "media", "GET", &format!("/api/youtube/search?q={}", enc("ترنيمة")), None, Want::Refused(502, ""));
    w.check(C, "media", "GET", "/api/songs", None, Want::Json(&["sources", "videos"]));
    w.check(C, "media", "POST", "/api/songs/add", Some(json!({ "url": "not a link" })), Want::Refused(400, ""));
    w.check(C, "media", "POST", "/api/songs/refresh", Some(json!({ "id": "nothing" })), Want::Json(&["ok", "sources"]));
    w.check(C, "media", "POST", "/api/songs/remove", Some(json!({ "id": "nothing" })), Want::Json(&["ok"]));
    w.check(C, "server", "POST", "/api/video", Some(json!({ "action": "play", "id": "abcdefghijk", "title": "A hymn" })), Want::Json(&[]));
    w.check(D, "server", "POST", "/api/video/status", Some(json!({ "id": "abcdefghijk", "playing": true, "time": 3, "duration": 200 })), Want::Json(&[]));
    w.check(C, "server", "POST", "/api/video", Some(json!({ "action": "pause" })), Want::Json(&[]));
    w.check(C, "server", "POST", "/api/clear", None, Want::Json(&[]));

    // ---- English (the services at the stand-in)
    w.check(C, "media", "GET", "/api/verse-en?b=43&c=3&v=16&e=16", None, Want::Refused(502, "API.Bible"));
    w.check(S, "media", "GET", "/api/english/list", None, Want::Json(&["items", "esvKey", "apiBibleKey"]));
    w.check(S, "media", "POST", "/api/english/test", None, Want::Json(&["ok"]));
    w.check(S, "server", "POST", "/api/english/keys", Some(json!({ "esvKey": "" })), Want::Json(&[]));
    // the display's font (one that ships: Amiri no longer does; Google Fonts at the stand-in: not downloaded)
    let a = get(port, "/fonts/naskh.css");
    w.judge(D, "media", "GET /fonts/<key>.css", a, Want::File("text/css"));

    // ---- the song database (made ready from <app>\data\songs.db a few seconds after the start)
    let t0 = std::time::Instant::now();
    // (wait for the start's own import to END, not only for its file: between the two the import route answers 409)
    loop {
        let st = get(port, "/api/lyrics/status").json();
        if (st["have"] == json!(true) && st["importing"] != json!(true)) || t0.elapsed() >= Duration::from_secs(60) {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    w.check(C, "media", "GET", "/api/lyrics/status", None, Want::Json(&["have", "info", "importing", "error"]));
    w.check(C, "media", "GET", "/api/lyrics", None, Want::File("application/json"));
    let a = call(port, "POST", "/api/lyrics/import", Some(b"not a database"), &[("x-file-name", "songs.db"), ("Content-Type", "application/octet-stream")]);
    w.judge(C, "media", "POST /api/lyrics/import", a, Want::Refused(400, "not a database"));
    let lyrics = get(port, "/api/lyrics").json();
    let song = lyrics.get("songs").and_then(Value::as_array).and_then(|s| s.first()).cloned().unwrap_or(Value::Null);
    let sid = song.get("id").cloned().unwrap_or(json!(1));
    w.check(C, "server", "POST", "/api/lyrics/show", Some(json!({ "id": sid, "title": "A song", "slide": 0, "total": 2, "lines": ["line one", "line two"], "next": ["line three"] })), Want::Json(&[]));
    w.check(C, "media", "GET", "/api/song-passes", None, Want::Json(&["songs"]));
    w.check(C, "media", "POST", "/api/song-passes", Some(json!({ "song": sid, "key": "line one", "passes": 2, "words": 4, "title": "A song", "slide": 0 })), Want::Json(&["ok"]));
    w.check(C, "server", "POST", "/api/clear", None, Want::Json(&[]));

    // ---- the phone remote and the viewer (with the PIN)
    let r = |action: &str, more: Value| {
        let mut b = json!({ "pin": pin, "action": action });
        if let (Some(b), Value::Object(m)) = (b.as_object_mut(), more) {
            b.extend(m);
        }
        b
    };
    for (action, more, want) in [
        ("state", json!({}), Want::Json(&["screen"])),
        ("books", json!({}), Want::Json(&["books"])),
        ("chapter", json!({ "book": 43, "chapter": 3 }), Want::Json(&["verses"])),
        ("show-ref", json!({ "book": 43, "chapter": 3, "verse": 16 }), Want::Json(&["ok"])),
        ("plan-verse", json!({ "book": 43, "chapter": 3, "verse": 17 }), Want::Json(&["ok"])),
        ("plan-go", json!({ "index": 0 }), Want::Json(&["ok"])),
        ("plan-video", json!({ "id": "abcdefghijk", "title": "A hymn" }), Want::Json(&["ok"])),
        ("unplan-video", json!({ "id": "abcdefghijk" }), Want::Json(&["ok"])),
        ("back", json!({}), Want::Json(&["ok"])),
        ("message", json!({ "title": "Welcome", "text": "Good morning" }), Want::Json(&["ok"])),
        ("command", json!({ "text": "يوحنا ٣: ١٦" }), Want::Json(&["ok"])),
        ("videos", json!({}), Want::Json(&["videos"])),
        ("youtube", json!({ "q": "ترنيمة" }), Want::Refused(502, "YouTube search failed")),
        ("add-video", json!({ "id": "abcdefghijk" }), Want::Refused(400, "")),
        ("find-songs", json!({ "q": "يسوع" }), Want::Json(&["songs"])),
        ("show-song", json!({ "id": sid, "src": "lyrics", "title": "A song" }), Want::Json(&["ok"])),
        ("video", json!({ "video": { "action": "play", "id": "abcdefghijk", "title": "A hymn" } }), Want::Json(&["ok"])),
        ("images", json!({}), Want::Json(&["images"])),
        ("live", json!({ "since": 0, "translate": false }), Want::Json(&["live"])),
        ("screen-text", json!({ "translate": false }), Want::Json(&["ok"])),
        ("clear", json!({}), Want::Json(&["ok"])),
    ] {
        let a = post(port, "/api/remote", &r(action, more));
        w.judge(R, "server", &format!("POST /api/remote {action}"), a, want);
    }
    // the phone's song search reaches the video database through the song rules' SongIndex (aca-songs)
    let found = post(port, "/api/remote", &r("find-songs", json!({ "q": "يسوع" }))).json();
    let from_db = found["songs"].as_array().map_or(0, |a| a.iter().filter(|s| s.get("mine").is_none()).count());
    assert!(from_db > 0, "no song from the video database: {found}");
    let a = post(port, "/api/remote", &json!({ "pin": "0000000", "action": "state" }));
    w.judge(R, "server", "POST /api/remote (a wrong PIN)", a, Want::Refused(403, ""));
    for (action, more, want) in [
        ("state", json!({}), Want::Json(&["screen"])),
        ("live", json!({ "since": 0 }), Want::Json(&["live"])),
        ("screen-text", json!({ "translate": false }), Want::Json(&["ok"])),
    ] {
        let mut b = json!({ "action": action });
        if let (Some(b), Value::Object(m)) = (b.as_object_mut(), more) {
            b.extend(m);
        }
        let a = post(port, "/api/viewer", &b);
        w.judge(V, "server", &format!("POST /api/viewer {action}"), a, want);
    }
    let a = call(port, "POST", &format!("/api/remote/image?pin={pin}"), Some(&png), &[("x-file-name", "phone.jpg"), ("Content-Type", "image/jpeg")]);
    w.judge(R, "server", "POST /api/remote/image?pin=", a, Want::Json(&["name"]));
    let a = get(port, &format!("/api/remote/thumb?pin={pin}&name={}", enc(&name)));
    w.judge(R, "server", "GET /api/remote/thumb?pin=&name=", a, Want::File("image/"));
    // a spoken command: the console is asked (voice-command), answers (voice-result), the phone gets the answer
    let phone = std::thread::spawn(move || call(port, "POST", &format!("/api/remote/voice?pin={pin}"), Some(b"OggS stand-in"), &[("Content-Type", "audio/webm")]));
    let cmd = ev.wait("voice-command", 10.0, |_| true);
    let id = cmd.as_ref().and_then(|c| c.get("id")).cloned().unwrap_or(Value::Null);
    w.check(C, "server", "POST", "/api/remote/voice-result", Some(json!({ "id": id, "message": "John 3:16", "songs": [], "verse": null })), Want::Json(&[]));
    let a = phone.join().expect("phone");
    w.judge(R, "server", "POST /api/remote/voice?pin=", a, Want::Json(&["text", "message"]));
    w.check(C, "server", "POST", "/api/images/remove", Some(json!({ "name": name })), Want::Json(&[]));

    // ---- net: updates (GitHub at the stand-in: it answers 404), reports, the tunnel (no cloudflared started)
    w.check(S, "net", "GET", "/api/update", None, Want::Json(&["enabled", "state", "current", "canApply", "why"]));
    let u = w.check(S, "net", "POST", "/api/update/check", None, Want::Json(&["state", "error", "checkedAt"]));
    assert_eq!(u["state"], json!("error"), "Check now ends (the page showed 'Looking for a new version…' for good): {u}");
    w.check(S, "net", "POST", "/api/update/restart", None, Want::Refused(409, "There is no update ready."));
    w.check(S, "net", "GET", "/api/tunnel", None, Want::Json(&["state", "message", "url"]));
    w.check(S, "net", "POST", "/api/tunnel", Some(json!({ "action": "stop" })), Want::Json(&["state", "message", "url"]));
    w.check(S, "net", "POST", "/api/feedback", Some(json!({ "kind": "idea", "text": "x", "email": "someone@example.com" })),
        // (the stand-in answers 404 without reading the body: "answered 404", or "could not be reached" if its close came first)
        Want::Refused(502, "The developer's server "));
    w.check(S, "net", "GET", "/api/reports", None, Want::Json(&["on", "waiting", "sending", "error", "to", "listening"]));

    // ---- the events the pages listen for
    std::thread::sleep(Duration::from_millis(500));
    let names = ev.names();
    let mut missing_events = Vec::new();
    for e in ["settings", "screen", "hold", "speech", "devices", "videos", "plan", "file", "notice", "phrases", "images", "lyrics", "model",
        "music", "level", "remote", "songs", "speech-warn", "speech-log", "transcript", "video-status", "video-control", "voice-command", "tunnel"] {
        let seen = names.iter().any(|n| n == e);
        w.rows.push(Row { pages: "console, settings, display", call: format!("event `{e}`"), by: if e == "tunnel" { "net" } else { "server" },
            result: if seen { "OK".into() } else { "not seen".into() }, ok: seen });
        if !seen {
            missing_events.push(e);
        }
    }
    b.stop();
    let table = w.table();
    println!("{table}");
    let _ = std::fs::write(Path::new(env!("CARGO_TARGET_TMPDIR")).join("pages-table.md"), &table);
    let fails: Vec<&Row> = w.rows.iter().filter(|r| !r.ok).collect();
    let n = w.rows.len();
    println!("{} calls and events, {} OK, {} failing", n, n - fails.len(), fails.len());
    assert_eq!(n, if dev { 150 } else { 145 }, "every call and event of the pages");
    assert!(fails.is_empty(), "failing:\n{}", fails.iter().map(|r| format!("{} -> {}", r.call, r.result)).collect::<Vec<_>>().join("\n"));
    // nothing reached the internet: every service call went to the stand-in
    println!("asked of the stand-in: {:?}", net.asked.lock().unwrap());
}

use std::path::Path;

fn first_picture() -> String {
    std::fs::read_dir(root().join("web").join("img")).expect("web/img").flatten()
        .map(|e| e.file_name().to_string_lossy().to_string()).find(|n| n.ends_with(".jpg")).expect("a .jpg in web/img")
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

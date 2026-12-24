//! A stand-in for the app's server on 127.0.0.1 (answers as the real one would, notes every request) and a small
//! runtime that runs the screen's tasks (its calls) and feeds their answers back, as iced would.
#![allow(dead_code)]
use aca_client::Client;
use aca_settings::{Message, Settings, StandIn};
use iced::Task;
use iced::futures::StreamExt;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// settings.json's defaults as /api/settings gives them (server settings.rs defaults() + the public view's key fields).
pub fn defaults() -> Value {
    json!({
        "listenLang": "ar", "inputKind": "mic", "micName": "", "speakerName": "", "micBefore": "", "speakerBefore": "",
        "pause": 0.5, "sensitivity": 0.5, "autoGain": true, "speechProvider": "auto", "localModel": "nano", "nanoAsked": false,
        "macModelAsked": false, "nanoSlow": 0, "speechHints": true, "speechPhrases": true, "speechBoost": 1.5,
        "autoShow": true, "autoShowQuotes": false, "quoteLive": true, "quoteMatch": 3, "navFollow": true, "readAlong": true, "readEnd": true,
        "readLead": 1, "songFollow": false, "songEarly": 1, "remoteTunnel": false, "catchQuotes": true, "cardOnly": [],
        "recordService": true, "recordKeepWeeks": 8, "sendReports": true, "autoUpdate": true,
        "font": "naskh", "tashkeel": true, "layout": "full", "background": "dark", "showEnglish": true, "textSize": 1,
        "lineSpacing": 1, "transition": "none", "transitionMs": 450, "showReference": true, "displayId": "", "consoleDisplayId": "",
        "displayAutoOpen": true, "englishVersion": "apibible", "apiBibleId": "63097d2a0a2f7db3-01", "apiBibleAbbr": "NKJV",
        "englishForEnglish": true, "videoDetect": true, "videoAutoPlay": true, "videoPlayOnce": true, "playlists": [],
        "uiLang": "", "welcomeSeen": false, "settingsVersion": 5,
        "esvKeySet": false, "apiBibleKeySet": true, "esvKeyHint": "", "apiBibleKeyHint": "", "esvKeyBuiltIn": false,
        "apiBibleKeyBuiltIn": true, "sonioxKeySet": false, "sonioxKeyHint": ""
    })
}

pub fn builtin_phrases() -> Value {
    json!([
        { "text": "باسم الآب والابن والروح القدس", "action": "ignore" },
        { "text": "أبانا الذي في السماوات ليتقدس اسمك", "action": "show", "ref": "Matthew 6:9-13" },
        { "text": "المجد للآب والابن والروح القدس", "action": "card", "off": true }
    ])
}

pub fn english_list() -> Value {
    json!({
        "items": [
            { "v": "kjv", "abbr": "KJV", "name": "King James Version", "where": "pc" },
            { "v": "bsb", "abbr": "BSB", "name": "Berean Standard Bible", "where": "pc", "ready": false },
            { "v": "esv", "abbr": "ESV", "name": "English Standard Version", "where": "esv" },
            { "v": "apibible", "id": "63097d2a0a2f7db3-01", "abbr": "NKJV", "name": "New King James Version", "where": "apibible" },
            { "v": "apibible", "id": "78a9f6124f344018-01", "abbr": "NIV", "name": "New International Version", "where": "apibible" }
        ],
        "apiBibleKey": true, "esvKey": false, "apiBibleCheckedAt": 1766300000000u64
    })
}

/// One request the stand-in got: method, path, body (JSON, or null when it had none, or the text).
pub type Req = (String, String, Value);

pub struct Stand {
    pub base: String,
    pub log: Arc<Mutex<Vec<Req>>>,
    /// answers set by a test: "POST /api/settings" -> (status, body)
    pub answers: Arc<Mutex<HashMap<String, (u16, Value)>>>,
    /// the settings it gives
    pub settings: Arc<Mutex<Value>>,
}

impl Stand {
    pub fn take(&self) -> Vec<Req> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
    pub fn answer(&self, route: &str, code: u16, v: Value) {
        self.answers.lock().unwrap().insert(route.to_string(), (code, v));
    }
    pub fn client(&self) -> Client {
        Client::new(&self.base)
    }
}

fn last4(v: &Value) -> String {
    let s = v.as_str().unwrap_or("");
    s.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect()
}

/// The stand-in server.
pub fn stand() -> Stand {
    stand_with(defaults())
}
pub fn stand_with(settings: Value) -> Stand {
    let srv = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = srv.server_addr().to_ip().unwrap().port();
    let log: Arc<Mutex<Vec<Req>>> = Arc::default();
    let answers: Arc<Mutex<HashMap<String, (u16, Value)>>> = Arc::default();
    let settings = Arc::new(Mutex::new(settings));
    let (l2, a2, s2) = (log.clone(), answers.clone(), settings.clone());
    std::thread::spawn(move || {
        for mut rq in srv.incoming_requests() {
            let method = rq.method().to_string();
            let url = rq.url().to_string();
            let mut body = Vec::new();
            let _ = std::io::Read::read_to_end(rq.as_reader(), &mut body);
            let got: Value = if body.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&body).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()))
            };
            l2.lock().unwrap().push((method.clone(), url.clone(), got.clone()));
            let route = format!("{method} {url}");
            let set = a2.lock().unwrap().get(&route).cloned();
            let (code, v) = match set {
                Some(a) => a,
                None => match route.as_str() {
                    "GET /api/settings" => (200, s2.lock().unwrap().clone()),
                    "GET /api/update" => (200, json!({ "state": "current", "current": "4.0.0" })),
                    "GET /api/phrases" => (200, json!({ "phrases": builtin_phrases(), "custom": false })),
                    "GET /api/status" => (200, json!({
                        "version": "4.0.0", "addresses": ["http://192.168.1.20:5050"], "secureAddresses": ["https://192.168.1.20:5051"],
                        "english": { "kjv": true, "bsb": false }, "bibles": { "ar": "tashkeel" }
                    })),
                    "GET /api/remote/pin" => (200, json!({ "pin": "4821" })),
                    "GET /api/tunnel" => (200, json!({ "state": "off" })),
                    "GET /api/model" => (200, json!({ "state": "idle", "ready": true, "nano": { "fits": true, "auto": true, "slow": 0 } })),
                    "GET /api/speech" => (200, json!({
                        "state": "ready", "message": "", "where": "On this PC",
                        "devices": { "mics": [{ "name": "Microphone (USB Audio)", "default": true }, { "name": "Line In (Realtek Audio)" }],
                                     "speakers": [{ "name": "Speakers (Realtek Audio)", "default": true }, { "name": "HDMI (Projector)" }],
                                     "loopback": true, "os": "win32" },
                        "log": ["09:58:01 Sameh's AI Speech Model loaded (graphics card)", "09:58:02 listening: Microphone (USB Audio)"],
                        "hardware": { "checked": true, "chrome": false, "localReady": true, "auto": "local", "platform": "win32", "nano": { "fits": true, "why": "" } },
                        "usage": { "hours": { "Soniox": 1.25 }, "cost": 0.15 }
                    })),
                    "GET /api/english/list" | "GET /api/english/list?refresh=1" => {
                        // (the list says which keys there are, as the real one does)
                        let st = s2.lock().unwrap();
                        let mut l = english_list();
                        l["esvKey"] = json!(st.get("esvKeySet").and_then(Value::as_bool).unwrap_or(false));
                        l["apiBibleKey"] = json!(st.get("apiBibleKeySet").and_then(Value::as_bool).unwrap_or(false));
                        (200, l)
                    }
                    "POST /api/settings" => (200, json!({ "ok": true })),
                    "POST /api/english/keys" => {
                        let mut out = serde_json::Map::new();
                        for (field, set, hint) in [("esvKey", "esvKeySet", "esvKeyHint"), ("apiBibleKey", "apiBibleKeySet", "apiBibleKeyHint"), ("sonioxKey", "sonioxKeySet", "sonioxKeyHint")] {
                            if let Some(k) = got.get(field) {
                                out.insert(set.into(), json!(true));
                                out.insert(hint.into(), json!(last4(k)));
                                if let Some(o) = s2.lock().unwrap().as_object_mut() {
                                    o.insert(set.into(), json!(true));
                                }
                            }
                        }
                        (200, Value::Object(out))
                    }
                    "POST /api/english/test" => (200, json!({ "ok": true, "version": "NKJV", "text": "For God so loved the world that He gave His only begotten Son, that whoever believes in Him should not perish but have everlasting life." })),
                    "POST /api/phrases" => {
                        if got.get("reset").is_some() {
                            (200, json!({ "phrases": builtin_phrases(), "custom": false }))
                        } else {
                            (200, json!({ "phrases": got.get("phrases").cloned().unwrap_or(json!([])), "custom": true }))
                        }
                    }
                    "POST /api/tunnel" => match got.get("action").and_then(Value::as_str) {
                        Some("start") => (200, json!({ "state": "on", "url": "https://abc-def.trycloudflare.com/r/123" })),
                        Some("renew") => (200, json!({ "state": "on", "url": "https://ghi-jkl.trycloudflare.com/r/456" })),
                        _ => (200, json!({ "state": "off" })),
                    },
                    "POST /api/update/check" => (200, json!({ "state": "current" })),
                    "POST /api/update/restart" => (400, json!({ "error": "There is no new version to restart into." })),
                    "POST /api/videos/add" | "POST /api/videos/refresh" | "POST /api/videos/remove" | "POST /api/feedback" | "POST /api/links/show"
                    | "POST /api/speech/restart" | "POST /api/speech/input" | "POST /api/speech/devices" => (200, json!({ "ok": true })),
                    _ => (404, Value::String("Not found".into())),
                },
            };
            let resp = match &v {
                Value::String(s) if code == 404 => tiny_http::Response::from_string(s.clone()).with_status_code(code),
                v => tiny_http::Response::from_string(v.to_string())
                    .with_status_code(code)
                    .with_header(tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap()),
            };
            let _ = rq.respond(resp);
        }
    });
    Stand { base: format!("http://127.0.0.1:{port}"), log, answers, settings }
}

/// Runs a task as iced would: its calls are made, and what they give back goes to `update`, whose tasks run too.
/// (Widget operations, as scrolling and focus, need a window: they are skipped.)
pub fn run(st: &mut Settings, task: Task<Message>) {
    run_depth(st, task, 0);
}
fn run_depth(st: &mut Settings, task: Task<Message>, depth: usize) {
    if depth > 12 {
        return;
    }
    let Some(mut stream) = iced_runtime::task::into_stream(task) else { return };
    // (an operation is dropped as it comes: it holds the sender its task waits on)
    let outs: Vec<Message> = iced::futures::executor::block_on(async {
        let mut outs = Vec::new();
        while let Some(a) = stream.next().await {
            if let iced_runtime::Action::Output(m) = a {
                outs.push(m);
            }
        }
        outs
    });
    for m in outs {
        let t = st.update(m);
        run_depth(st, t, depth + 1);
    }
}

/// One message, and everything it leads to.
pub fn send(st: &mut Settings, m: Message) {
    let t = st.update(m);
    run(st, t);
}

/// What the page's 250 ms wait leads to: the wait, then the screen's tick.
pub fn after_wait(st: &mut Settings) {
    std::thread::sleep(std::time::Duration::from_millis(270));
    send(st, Message::Tick);
}

/// The screen on a stand-in server, started as the program starts it.
pub fn boot(stand: &Stand) -> (Settings, Arc<StandIn>) {
    let shell = Arc::new(StandIn::new());
    let (mut st, task) = Settings::new(stand.client(), shell.clone());
    run(&mut st, task);
    (st, shell)
}

/// The language is one for the whole program: tests that look at words take turns.
pub fn words_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: Mutex<()> = Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

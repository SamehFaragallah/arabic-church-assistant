//! For the tests: a `Host` with its own folders, and a stand-in for the services on 127.0.0.1.
#![allow(dead_code)]
use aca_host::{Body, Host, Request, Response};
use aca_speech_api::SpeechEngine;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The real data of the old app, copied here (never written to).
pub fn real_data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

/// A new empty folder of its own under target/.
pub fn scratch(name: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("media-tests")
        .join(format!("{name}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("a scratch folder");
    d
}

pub struct TestHost {
    pub root: PathBuf,
    pub data: PathBuf,
    pub settings: Mutex<Map<String, Value>>,
    pub secrets: Mutex<HashMap<String, String>>,
    pub events: Mutex<Vec<(String, Value)>>,
    pub logs: Mutex<Vec<(String, String)>>,
    pub screens: Mutex<Vec<(Value, String)>>,
}

impl TestHost {
    /// root/ (the app's folder, with root/data for what comes with the app) and data/ (the church's), both empty.
    pub fn new(name: &str) -> Arc<TestHost> {
        let dir = scratch(name);
        let root = dir.join("app");
        let data = dir.join("data");
        std::fs::create_dir_all(root.join("data")).expect("folder");
        std::fs::create_dir_all(&data).expect("folder");
        Arc::new(TestHost {
            root,
            data,
            settings: Mutex::new(Map::new()),
            secrets: Mutex::new(HashMap::new()),
            events: Mutex::new(Vec::new()),
            logs: Mutex::new(Vec::new()),
            screens: Mutex::new(Vec::new()),
        })
    }
    pub fn set(&self, key: &str, v: Value) {
        self.settings.lock().unwrap().insert(key.into(), v);
    }
    pub fn set_secret(&self, key: &str, v: &str) {
        self.secrets.lock().unwrap().insert(key.into(), v.into());
    }
    pub fn events_named(&self, name: &str) -> Vec<Value> {
        self.events.lock().unwrap().iter().filter(|e| e.0 == name).map(|e| e.1.clone()).collect()
    }
    pub fn log_text(&self) -> String {
        self.logs.lock().unwrap().iter().map(|(t, m)| format!("[{t}] {m}\n")).collect()
    }
}

impl Host for TestHost {
    fn root(&self) -> &Path {
        &self.root
    }
    fn data(&self) -> &Path {
        &self.data
    }
    fn version(&self) -> &str {
        "4.0.0-test"
    }
    fn setting(&self, key: &str) -> Value {
        self.settings.lock().unwrap().get(key).cloned().unwrap_or(Value::Null)
    }
    fn secret(&self, name: &str) -> String {
        self.secrets.lock().unwrap().get(name).cloned().unwrap_or_default()
    }
    fn change_settings(&self, patch: Value) {
        if let Value::Object(p) = patch {
            let mut s = self.settings.lock().unwrap();
            for (k, v) in p {
                s.insert(k, v);
            }
            let all = Value::Object(s.clone());
            drop(s);
            self.broadcast("settings", &all);
        }
    }
    fn broadcast(&self, event: &str, data: &Value) {
        self.events.lock().unwrap().push((event.into(), data.clone()));
    }
    fn log_line(&self, tag: &str, text: &str) {
        self.logs.lock().unwrap().push((tag.into(), text.into()));
    }
    fn history(&self, _kind: &str, _data: Value) {}
    fn notice(&self, _id: &str, _text: &str, _ms: u64) {}
    fn clear_notice(&self, _id: &str) {}
    fn screen(&self) -> Value {
        json!({ "type": "clear" })
    }
    fn set_screen(&self, next: Value, why: &str) {
        self.screens.lock().unwrap().push((next, why.into()));
    }
    fn speech(&self) -> Arc<dyn SpeechEngine> {
        panic!("the media parts never use the speech engine")
    }
}

/// A request as the app's server gives it to a module.
pub fn req(method: &str, target: &str, body: Value) -> Request {
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    let query = query
        .split('&')
        .filter(|s| !s.is_empty())
        .map(|kv| match kv.split_once('=') {
            Some((k, v)) => (decode(k), decode(v)),
            None => (decode(kv), String::new()),
        })
        .collect();
    Request {
        method: method.into(),
        path: path.into(),
        query,
        headers: Vec::new(),
        body: if body.is_null() { Vec::new() } else { serde_json::to_vec(&body).unwrap() },
        remote: "127.0.0.1".into(),
        outside: false,
    }
}
/// The JSON of an answer (and its status).
pub fn answer(r: Option<Response>) -> (u16, Value) {
    let r = r.expect("the route is answered");
    match r.body {
        Body::Bytes(b) => (r.status, serde_json::from_slice(&b).unwrap_or(Value::String(String::from_utf8_lossy(&b).into()))),
        Body::File(p) => (r.status, json!({ "file": p.to_string_lossy() })),
        Body::Stream(_) => (r.status, Value::Null),
    }
}

/// Percent-decoding of a query's part (+ is a space).
pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                match std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(x) => {
                        out.push(x);
                        i += 3;
                        continue;
                    }
                    None => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A request the stand-in was sent.
#[derive(Clone, Debug)]
pub struct Asked {
    pub method: String,
    /// The path with its query, as sent.
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
impl Asked {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    pub fn param(&self, key: &str) -> Option<String> {
        self.params(key).into_iter().next()
    }
    pub fn params(&self, key: &str) -> Vec<String> {
        let q = self.target.split_once('?').map_or("", |x| x.1);
        q.split('&').filter_map(|kv| kv.split_once('=')).filter(|(k, _)| *k == key).map(|(_, v)| decode(v)).collect()
    }
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// What the stand-in answers: a status, a content type and a body. Status 0: the connection is dropped unanswered.
pub type Answer = (u16, &'static str, Vec<u8>);
pub fn text(status: u16, t: &str) -> Answer {
    (status, "text/html; charset=utf-8", t.as_bytes().to_vec())
}
pub fn json_answer(status: u16, v: &Value) -> Answer {
    (status, "application/json", serde_json::to_vec(v).unwrap())
}

pub struct StandIn {
    pub base: String,
    pub asked: Arc<Mutex<Vec<Asked>>>,
}
impl StandIn {
    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }
    pub fn count(&self, part: &str) -> usize {
        self.asked.lock().unwrap().iter().filter(|a| a.target.contains(part)).count()
    }
    pub fn clear(&self) {
        self.asked.lock().unwrap().clear();
    }
}

/// A stand-in for a service on 127.0.0.1 (each connection answered on its own thread, then closed).
pub fn stand_in(handler: impl Fn(&Asked) -> Answer + Send + Sync + 'static) -> StandIn {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let handler = Arc::new(handler);
    let log = asked.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(conn) = conn else { continue };
            let (log, handler) = (log.clone(), handler.clone());
            std::thread::spawn(move || serve(conn, &log, &*handler));
        }
    });
    StandIn { base, asked }
}

fn serve(conn: TcpStream, log: &Mutex<Vec<Asked>>, handler: &(dyn Fn(&Asked) -> Answer + Send + Sync)) {
    let _ = conn.set_read_timeout(Some(Duration::from_secs(10)));
    let mut r = BufReader::new(conn.try_clone().expect("the connection"));
    let mut line = String::new();
    if r.read_line(&mut line).is_err() || line.is_empty() {
        return;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();
    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).is_err() || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let len = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    let mut body = vec![0; len];
    if r.read_exact(&mut body).is_err() {
        return;
    }
    let a = Asked { method, target, headers, body };
    log.lock().unwrap().push(a.clone());
    let (status, ctype, out) = handler(&a);
    if status == 0 {
        return;
    }
    let mut w = conn;
    let head = format!("HTTP/1.1 {status} X\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len());
    let _ = w.write_all(head.as_bytes());
    let _ = w.write_all(&out);
    let _ = w.flush();
}

/// Waits until `cond` holds (at most `secs`).
pub fn wait_for(secs: u64, cond: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cond()
}

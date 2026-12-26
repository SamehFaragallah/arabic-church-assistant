//! A stand-in speech engine, a scratch data folder, a server on 127.0.0.1 with a free port, and a small HTTP client.
#![allow(dead_code)]
use aca_server::{Server, StartOptions};
use aca_speech_api::{SpeechEngine, SpeechEvent};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct FakeSpeech {
    pub listening: AtomicBool,
    pub phrases: Mutex<Vec<(Vec<String>, Vec<String>)>>,
    pub config: Mutex<Value>,
    pub input: Mutex<Value>,
    pub keys: Mutex<Vec<String>>,
    pub subs: Mutex<Vec<Sender<SpeechEvent>>>,
    pub heard: Mutex<String>,
    pub restarts: AtomicUsize,
    /// a phone's sound as the engine gets it: samples, how late, how many were lost before it
    pub phone: Mutex<Vec<(Vec<i16>, f64, usize)>>,
    /// this computer has no microphone
    pub no_mic: AtomicBool,
}
impl FakeSpeech {
    pub fn emit(&self, e: SpeechEvent) {
        self.subs.lock().unwrap().retain(|s| s.send(e.clone()).is_ok());
    }
    pub fn last_phrases(&self) -> (Vec<String>, Vec<String>) {
        self.phrases.lock().unwrap().last().cloned().unwrap_or_default()
    }
}
impl SpeechEngine for FakeSpeech {
    fn status(&self) -> Value {
        json!({ "state": if self.listening.load(Ordering::SeqCst) { "listening" } else { "ready" }, "message": "", "listening": self.listening.load(Ordering::SeqCst), "running": true })
    }
    fn devices(&self) -> Value {
        let mics = if self.no_mic.load(Ordering::SeqCst) { json!([]) } else { json!([{ "name": "Mic A", "default": true }]) };
        json!({ "mics": mics, "speakers": [], "loopback": true, "os": "win32" })
    }
    fn log(&self) -> Vec<String> {
        vec!["engine line".into()]
    }
    fn add_log(&self, _line: &str) {}
    fn listening(&self) -> bool {
        self.listening.load(Ordering::SeqCst)
    }
    fn set_listening(&self, on: bool) {
        self.listening.store(on, Ordering::SeqCst);
    }
    fn set_config(&self, patch: Value) {
        let mut c = self.config.lock().unwrap();
        if !c.is_object() {
            *c = json!({});
        }
        for (k, v) in patch.as_object().cloned().unwrap_or_default() {
            c[k] = v;
        }
    }
    fn config(&self) -> Value {
        self.config.lock().unwrap().clone()
    }
    fn set_input(&self, spec: Value) {
        *self.input.lock().unwrap() = spec;
    }
    fn input(&self) -> Value {
        self.input.lock().unwrap().clone()
    }
    fn file_control(&self, _a: &str, _t: Option<f64>) {}
    fn phone_sound(&self, pcm: &[i16], late: f64, lost: usize) {
        self.phone.lock().unwrap().push((pcm.to_vec(), late, lost));
    }
    fn set_phrases(&self, songs: Vec<String>, verses: Vec<String>) {
        self.phrases.lock().unwrap().push((songs, verses));
    }
    fn transcribe_once(&self, _f: &Path) -> Result<String, String> {
        Ok(self.heard.lock().unwrap().clone())
    }
    fn refresh_devices(&self) {}
    fn set_cloud_key(&self, key: &str) {
        self.keys.lock().unwrap().push(key.to_string());
    }
    fn start(&self) {}
    fn stop(&self) {}
    fn restart(&self) {
        self.restarts.fetch_add(1, Ordering::SeqCst);
    }
    fn subscribe(&self) -> Receiver<SpeechEvent> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.subs.lock().unwrap().push(tx);
        rx
    }
}

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").canonicalize().unwrap()
}
/// A fresh data folder of its own for each test
pub fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("aca-server-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub struct T {
    pub s: Arc<Server>,
    pub sp: Arc<FakeSpeech>,
    pub port: u16,
    pub https: Option<u16>,
    pub tunnel: Option<u16>,
    pub data: PathBuf,
}
pub fn start_in(data: PathBuf, https: bool) -> T {
    let sp = Arc::new(FakeSpeech::default());
    let s = Server::new(root(), &data, sp.clone(), vec![]);
    let o = StartOptions { host: "127.0.0.1".parse().unwrap(), port: 0, port_tries: 0, https_port: https.then_some(0), tunnel: true, speech: true };
    let st = s.start(o).unwrap();
    T { s, sp, port: st.port, https: st.https_port, tunnel: st.tunnel_port, data }
}
pub fn start(name: &str) -> T {
    start_in(scratch(name), false)
}
impl T {
    pub fn get(&self, path: &str) -> Resp {
        http(self.port, "GET", path, b"", &[])
    }
    pub fn post(&self, path: &str, body: &Value) -> Resp {
        http(self.port, "POST", path, body.to_string().as_bytes(), &[("Content-Type", "application/json")])
    }
    pub fn pin(&self) -> String {
        self.s.remote_pin()
    }
    pub fn remote(&self, b: Value) -> Resp {
        let mut b = b;
        b["pin"] = json!(self.pin());
        self.post("/api/remote", &b)
    }
}

pub struct Resp {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
impl Resp {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| panic!("not JSON: {}", self.text()))
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn header(&self, k: &str) -> String {
        self.headers.iter().find(|(h, _)| h.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone()).unwrap_or_default()
    }
}

fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let Some(i) = b.windows(2).position(|w| w == b"\r\n") else { return out };
        let n = usize::from_str_radix(String::from_utf8_lossy(&b[..i]).trim(), 16).unwrap_or(0);
        if n == 0 || b.len() < i + 2 + n {
            return out;
        }
        out.extend_from_slice(&b[i + 2..i + 2 + n]);
        b = &b[(i + 4 + n).min(b.len())..];
    }
}
fn parse(raw: &[u8]) -> Resp {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("no head");
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
    let body = &raw[end + 4..];
    let chunked = headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("transfer-encoding") && v.contains("chunked"));
    Resp { status, body: if chunked { dechunk(body) } else { body.to_vec() }, headers }
}
pub fn http(port: u16, method: &str, path: &str, body: &[u8], headers: &[(&str, &str)]) -> Resp {
    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers {
        req += &format!("{k}: {v}\r\n");
    }
    req += "\r\n";
    c.write_all(req.as_bytes()).unwrap();
    c.write_all(body).unwrap();
    let mut raw = Vec::new();
    let _ = c.read_to_end(&mut raw);
    parse(&raw)
}

/// A page listening to the live events
pub struct Sse {
    c: TcpStream,
    buf: Vec<u8>,
}
impl Sse {
    pub fn open(port: u16) -> Sse {
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(b"GET /api/events HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        c.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        Sse { c, buf: Vec::new() }
    }
    fn text(&self) -> String {
        let end = self.buf.windows(4).position(|w| w == b"\r\n\r\n").map_or(0, |e| e + 4);
        String::from_utf8_lossy(&dechunk(&self.buf[end..])).into_owned()
    }
    /// Every event so far: (name, data)
    pub fn events(&mut self) -> Vec<(String, Value)> {
        let mut b = [0u8; 65536];
        while let Ok(n) = self.c.read(&mut b) {
            if n == 0 {
                break;
            }
            self.buf.extend_from_slice(&b[..n]);
        }
        self.text().split("\n\n").filter_map(|e| {
            let name = e.lines().find_map(|l| l.strip_prefix("event: "))?;
            let data = e.lines().find_map(|l| l.strip_prefix("data: "))?;
            Some((name.to_string(), serde_json::from_str(data).unwrap_or(Value::Null)))
        }).collect()
    }
    /// Waits for an event (the last one of that name that `ok` accepts)
    pub fn wait(&mut self, name: &str, ok: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            if let Some((_, d)) = self.events().into_iter().rev().find(|(n, d)| n == name && ok(d)) {
                return d;
            }
            assert!(t.elapsed() < Duration::from_secs(10), "no {name} event");
        }
    }
    pub fn raw(&mut self) -> String {
        self.events();
        self.text()
    }
}

/// Today's history lines
pub fn history(t: &T) -> Vec<Value> {
    t.s.flush();
    let f = t.data.join("history").join(format!("{}.jsonl", aca_server::disk::today()));
    std::fs::read_to_string(f).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

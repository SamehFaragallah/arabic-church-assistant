//! Scratch data folders, a stand-in for the internet on 127.0.0.1, the backend started on 127.0.0.1, a small HTTP client
//! and an event-stream reader.
#![allow(dead_code)]
use aca_app::{Backend, Folders, Options, SpeechChoice, Start};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The workspace folder (the app's folder for these tests: web\, web-dev\, data\, engine\).
pub fn root() -> PathBuf {
    std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")).expect("workspace")
}

static N: AtomicUsize = AtomicUsize::new(0);

/// An empty data folder of its own under target\rel\tmp, with a settings.json that turns off what reaches out or
/// records: reports, updates, recordings, the tunnel, opening the display.
pub fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("scratch folder");
    let s = json!({ "settingsVersion": 5, "recordService": false, "sendReports": false, "autoUpdate": false, "remoteTunnel": false,
        "displayAutoOpen": false, "nanoAsked": true });
    std::fs::write(d.join("settings.json"), s.to_string()).expect("settings.json");
    d
}

/// A stand-in for every service on the internet: answers 404 to everything and counts what it was asked.
pub struct Internet {
    pub base: String,
    pub asked: Arc<Mutex<Vec<String>>>,
}
pub fn internet() -> Internet {
    let l = TcpListener::bind("127.0.0.1:0").expect("stand-in");
    let base = format!("http://127.0.0.1:{}", l.local_addr().expect("addr").port());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let a = asked.clone();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(mut c) = c else { continue };
            let a = a.clone();
            std::thread::spawn(move || {
                let _ = c.set_read_timeout(Some(Duration::from_secs(5)));
                let mut r = BufReader::new(c.try_clone().expect("clone"));
                let mut line = String::new();
                let _ = r.read_line(&mut line);
                a.lock().unwrap().push(line.trim().to_string());
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                }
                let _ = c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nContent-Length: 9\r\nConnection: close\r\n\r\nNot found");
            });
        }
    });
    Internet { base, asked }
}

/// The options for a backend on 127.0.0.1 with a free port, no https, no tunnel port, its own data folder, services at
/// the stand-in.
pub fn options(data: &Path, internet: &Internet, speech: SpeechChoice) -> Options {
    let mut o = Options::new(Folders { root: root(), data: data.to_path_buf() });
    o.host = "127.0.0.1".parse().expect("ip");
    o.port = 0;
    o.https = false;
    o.tunnel = false;
    o.speech = speech;
    o.services = aca_media::Services::all_at(&internet.base);
    o.net = aca_app::NetServices::all_at(&internet.base);
    o.net.sender = Some(exe());
    o
}

/// The program itself, as cargo built it for these tests (the reports' sender; the program started by hand).
pub fn exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_arabic-church-assistant"))
}

/// A request a stand-in got.
#[derive(Clone, Debug)]
pub struct Got {
    pub method: String,
    /// the path with its query
    pub target: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
impl Got {
    pub fn header(&self, k: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}
pub struct Reply {
    pub status: u16,
    pub ctype: &'static str,
    pub body: Vec<u8>,
}
impl Reply {
    pub fn json(v: &Value) -> Reply {
        Reply { status: 200, ctype: "application/json", body: v.to_string().into_bytes() }
    }
    pub fn bytes(b: Vec<u8>) -> Reply {
        Reply { status: 200, ctype: "application/octet-stream", body: b }
    }
    pub fn status(status: u16, v: &Value) -> Reply {
        Reply { status, ctype: "application/json", body: v.to_string().into_bytes() }
    }
}
/// A stand-in for one outside service on 127.0.0.1: answers with `f`, keeps what it got.
pub struct StandIn {
    pub base: String,
    got: Arc<Mutex<Vec<Got>>>,
}
impl StandIn {
    pub fn got(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }
}
pub fn stand_in(f: impl Fn(&Got, &str) -> Reply + Send + Sync + 'static) -> StandIn {
    let l = TcpListener::bind("127.0.0.1:0").expect("stand-in");
    let base = format!("http://127.0.0.1:{}", l.local_addr().expect("addr").port());
    let got = Arc::new(Mutex::new(Vec::new()));
    let (g, f, b) = (got.clone(), Arc::new(f), base.clone());
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(mut c) = c else { continue };
            let (g, f, b) = (g.clone(), f.clone(), b.clone());
            std::thread::spawn(move || {
                let _ = c.set_read_timeout(Some(Duration::from_secs(10)));
                let mut r = BufReader::new(c.try_clone().expect("clone"));
                let mut line = String::new();
                let _ = r.read_line(&mut line);
                let mut it = line.split_whitespace();
                let (method, target) = (it.next().unwrap_or("").to_string(), it.next().unwrap_or("").to_string());
                let mut headers = Vec::new();
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':') {
                        headers.push((k.trim().to_string(), v.trim().to_string()));
                    }
                }
                let n = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
                let mut body = vec![0u8; n];
                let _ = r.read_exact(&mut body);
                let path = target.split('?').next().unwrap_or("").to_string();
                let got = Got { method, target, path, headers, body };
                g.lock().unwrap().push(got.clone());
                let a = f(&got, &b);
                let head = format!("HTTP/1.1 {} X\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", a.status, a.ctype, a.body.len());
                let _ = c.write_all(head.as_bytes());
                let _ = c.write_all(&a.body);
            });
        }
    });
    StandIn { base, got }
}

/// The stand-in for cloudflared (aca-net's examples/fake_cloudflared.rs), built here with rustc alone (it needs only the
/// standard library). The real cloudflared is never run.
pub fn fake_cloudflared() -> PathBuf {
    static FAKE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    FAKE.get_or_init(|| {
        let src = root().join("crates").join("net").join("examples").join("fake_cloudflared.rs");
        let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("fake_cloudflared{}", std::env::consts::EXE_SUFFIX));
        let fresh = match (out.metadata().and_then(|m| m.modified()), src.metadata().and_then(|m| m.modified())) {
            (Ok(a), Ok(b)) => a >= b,
            _ => false,
        };
        if !fresh {
            let rustc = Path::new(env!("CARGO")).with_file_name(format!("rustc{}", std::env::consts::EXE_SUFFIX));
            let rustc = if rustc.is_file() { rustc } else { PathBuf::from("rustc") };
            let built = std::process::Command::new(rustc).args(["--edition", "2024", "--crate-name", "fake_cloudflared", "-C", "debuginfo=0"])
                .arg(&src).arg("-o").arg(&out).status().is_ok_and(|s| s.success());
            assert!(built, "the stand-in for cloudflared could not be built");
        }
        out
    }).clone()
}

/// Where the stand-in cloudflared says it started (`pid`, `arg …`, `address …`, `ready`) and is seen to end: told by a
/// `watch` line in `fake-cloudflared.txt` beside its config (`<data>\tools`).
pub struct Watch {
    pub lines: Arc<Mutex<Vec<String>>>,
    pub ended: Arc<Mutex<bool>>,
}
pub fn watch_cloudflared(tools: &Path) -> Watch {
    let l = TcpListener::bind("127.0.0.1:0").expect("watch");
    std::fs::create_dir_all(tools).expect("tools");
    std::fs::write(tools.join("fake-cloudflared.txt"), format!("stay\nwatch {}\n", l.local_addr().expect("addr"))).expect("orders");
    let (lines, ended) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(false)));
    let (ls, e) = (lines.clone(), ended.clone());
    std::thread::spawn(move || {
        // (one cloudflared at a time in these tests; the connection is kept while it runs)
        if let Some(Ok(s)) = l.incoming().next() {
            let mut r = BufReader::new(s);
            loop {
                let mut line = String::new();
                match r.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => ls.lock().unwrap().push(line.trim_end().to_string()),
                }
            }
            *e.lock().unwrap() = true;
        }
    });
    Watch { lines, ended }
}
impl Watch {
    pub fn ended_within(&self, secs: f64) -> bool {
        let t0 = Instant::now();
        while t0.elapsed().as_secs_f64() < secs {
            if *self.ended.lock().unwrap() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }
}

/// A zip of stored (not packed) files, as an Update zip.
pub fn zip_stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let (crc, n, off) = (aca_net::updater::crc32(data), data.len() as u32, out.len() as u32);
        out.extend(0x0403_4b50u32.to_le_bytes());
        for v in [20u16, 0, 0, 0, 0] {
            out.extend(v.to_le_bytes());
        }
        for v in [crc, n, n] {
            out.extend(v.to_le_bytes());
        }
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(name.as_bytes());
        out.extend(*data);
        central.extend(0x0201_4b50u32.to_le_bytes());
        for v in [20u16, 20, 0, 0, 0, 0] {
            central.extend(v.to_le_bytes());
        }
        for v in [crc, n, n] {
            central.extend(v.to_le_bytes());
        }
        for v in [name.len() as u16, 0, 0, 0, 0] {
            central.extend(v.to_le_bytes());
        }
        central.extend(0u32.to_le_bytes());
        central.extend(off.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let (at, size, count) = (out.len() as u32, central.len() as u32, files.len() as u16);
    out.extend(central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    for v in [0u16, 0, count, count] {
        out.extend(v.to_le_bytes());
    }
    out.extend(size.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

/// Waits until `f` is true (at most `secs`).
pub fn until(secs: f64, mut f: impl FnMut() -> bool) -> bool {
    let t0 = Instant::now();
    loop {
        if f() {
            return true;
        }
        if t0.elapsed().as_secs_f64() > secs {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn start(o: Options) -> Backend {
    match Backend::start(o) {
        Ok(Start::Running(b)) => b,
        Ok(Start::AlreadyRunning(p)) => panic!("already running ({p:?})"),
        Err(e) => panic!("{e}"),
    }
}

pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
impl Answer {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn header(&self, k: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }
}

/// One request (HTTP/1.1, Connection: close), the answer read whole.
pub fn call(port: u16, method: &str, path: &str, body: Option<&[u8]>, headers: &[(&str, &str)]) -> Answer {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    s.set_read_timeout(Some(Duration::from_secs(60))).expect("timeout");
    let body = body.unwrap_or(b"");
    let mut rq = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers {
        rq += &format!("{k}: {v}\r\n");
    }
    rq += "\r\n";
    s.write_all(rq.as_bytes()).expect("send");
    s.write_all(body).expect("send body");
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    // (no answer at all: status 0, so the table says so)
    let Some(split) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return Answer { status: 0, headers: Vec::new(), body: raw };
    };
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut lines = head.split("\r\n");
    let status = lines.next().and_then(|l| l.split(' ').nth(1)).and_then(|c| c.parse().ok()).expect("status");
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))).collect();
    let mut body = raw[split + 4..].to_vec();
    if headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("transfer-encoding") && v.eq_ignore_ascii_case("chunked")) {
        body = dechunk(&body);
    }
    Answer { status, headers, body }
}
fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(i) = b.windows(2).position(|w| w == b"\r\n") {
        let n = usize::from_str_radix(String::from_utf8_lossy(&b[..i]).trim(), 16).unwrap_or(0);
        if n == 0 || b.len() < i + 2 + n {
            break;
        }
        out.extend_from_slice(&b[i + 2..i + 2 + n]);
        b = &b[(i + 4 + n).min(b.len())..];
    }
    out
}
pub fn get(port: u16, path: &str) -> Answer {
    call(port, "GET", path, None, &[])
}
pub fn post(port: u16, path: &str, body: &Value) -> Answer {
    call(port, "POST", path, Some(body.to_string().as_bytes()), &[("Content-Type", "application/json")])
}

/// The live events (`/api/events`), read on a thread: (event, data) as they come.
pub struct Events {
    pub got: Arc<Mutex<Vec<(String, Value)>>>,
}
pub fn events(port: u16) -> Events {
    let got = Arc::new(Mutex::new(Vec::new()));
    let g = got.clone();
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    s.write_all(format!("GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes()).expect("send");
    std::thread::spawn(move || {
        let mut r = BufReader::new(s);
        let mut ev = String::new();
        loop {
            let mut line = String::new();
            match r.read_line(&mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            let line = line.trim_end();
            if let Some(e) = line.strip_prefix("event: ") {
                ev = e.to_string();
            } else if let Some(d) = line.strip_prefix("data: ") {
                g.lock().unwrap().push((ev.clone(), serde_json::from_str(d).unwrap_or(Value::Null)));
            }
        }
    });
    Events { got }
}
impl Events {
    /// Waits for an event of that name for which `f` is true.
    pub fn wait(&self, name: &str, secs: f64, f: impl Fn(&Value) -> bool) -> Option<Value> {
        let t0 = Instant::now();
        while t0.elapsed().as_secs_f64() < secs {
            if let Some((_, d)) = self.got.lock().unwrap().iter().find(|(e, d)| e == name && f(d)) {
                return Some(d.clone());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }
    pub fn names(&self) -> Vec<String> {
        self.got.lock().unwrap().iter().map(|(e, _)| e.clone()).collect()
    }
    pub fn all(&self, name: &str) -> Vec<Value> {
        self.got.lock().unwrap().iter().filter(|(e, _)| e == name).map(|(_, d)| d.clone()).collect()
    }
}

/// Today's log in a data folder.
pub fn log_text(data: &Path) -> String {
    let mut s = String::new();
    for e in std::fs::read_dir(data.join("logs")).into_iter().flatten().flatten() {
        s += &std::fs::read_to_string(e.path()).unwrap_or_default();
    }
    s
}

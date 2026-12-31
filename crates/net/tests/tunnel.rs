//! tunnel.js ported (`aca_net::tunnel`): checked with a stand-in for cloudflared (examples/fake_cloudflared.rs, which
//! writes what the real one writes) and stand-in downloads on 127.0.0.1. The real cloudflared is never run or got.
mod common;

use aca_host::{Body, Host, Module, Request, Response};
use aca_net::tunnel::{EXE, NOT_LED, NOT_MADE, NamesFn, RELEASES, SLOW, Tunnel, TunnelOptions, TunnelWaits};
use aca_net::updater::{CmdOut, RunFn};
use common::{Reply, StandIn, TestHost, scratch};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

const PORT: u16 = 47123;
const OPENING: &str = "Opening a temporary address on trycloudflare.com…";
const DROPPED: &str = "The tunnel dropped: opening a new address…";

/// The stand-in for cloudflared: the example cargo built beside the tests (`cargo test` builds the examples), or, when
/// it is not there or older than its source (`cargo test --test tunnel` builds no examples), built here with rustc
/// alone (it needs only the standard library).
fn fake_exe() -> PathBuf {
    static FAKE: OnceLock<PathBuf> = OnceLock::new();
    FAKE.get_or_init(|| {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples").join("fake_cloudflared.rs");
        let name = format!("fake_cloudflared{}", std::env::consts::EXE_SUFFIX);
        let fresh = |p: &Path| match (p.metadata().and_then(|m| m.modified()), src.metadata().and_then(|m| m.modified())) {
            (Ok(a), Ok(b)) => a >= b,
            _ => false,
        };
        if let Some(dir) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.parent()?.to_path_buf())) {
            let p = dir.join("examples").join(&name);
            if fresh(&p) {
                return p;
            }
        }
        let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join(&name);
        if !fresh(&out) {
            let rustc = Path::new(env!("CARGO")).with_file_name(format!("rustc{}", std::env::consts::EXE_SUFFIX));
            let rustc = if rustc.is_file() { rustc } else { PathBuf::from("rustc") };
            let built = Command::new(rustc)
                .args(["--edition", "2024", "--crate-name", "fake_cloudflared", "-C", "debuginfo=0"])
                .arg(&src)
                .arg("-o")
                .arg(&out)
                .status()
                .is_ok_and(|s| s.success());
            assert!(built, "the stand-in for cloudflared could not be built");
        }
        out
    })
    .clone()
}

fn wait_until(limit: Duration, mut f: impl FnMut() -> bool) -> bool {
    let t0 = Instant::now();
    loop {
        if f() {
            return true;
        }
        if t0.elapsed() > limit {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// One stand-in cloudflared as it said who it was (`ready`), and when it ended.
#[derive(Clone)]
struct Run {
    args: Vec<String>,
    address: String,
    at: Instant,
    gone: Arc<Mutex<Option<Instant>>>,
}

impl Run {
    fn gone_within(&self, d: Duration) -> bool {
        wait_until(d, || self.gone.lock().unwrap().is_some())
    }
    fn gone_at(&self) -> Instant {
        self.gone.lock().unwrap().expect("ended")
    }
    fn alive(&self) -> bool {
        self.gone.lock().unwrap().is_none()
    }
}

/// Where the stand-ins say they started and are seen to end (their connection closes when the program ends).
struct Watch {
    addr: String,
    runs: Arc<Mutex<Vec<Run>>>,
}

impl Watch {
    fn start() -> Watch {
        let l = TcpListener::bind("127.0.0.1:0").expect("watch port");
        let addr = l.local_addr().expect("watch port").to_string();
        let runs = Arc::new(Mutex::new(Vec::new()));
        let r = runs.clone();
        thread::spawn(move || {
            for s in l.incoming().flatten() {
                let r = r.clone();
                thread::spawn(move || follow(s, r));
            }
        });
        Watch { addr, runs }
    }
    fn count(&self) -> usize {
        self.runs.lock().unwrap().len()
    }
    /// The n-th cloudflared started (from 0).
    fn run(&self, n: usize) -> Run {
        let mut got = None;
        assert!(
            wait_until(Duration::from_secs(20), || {
                got = self.runs.lock().unwrap().get(n).cloned();
                got.is_some()
            }),
            "cloudflared number {n} did not start"
        );
        got.expect("started")
    }
}

fn follow(s: TcpStream, runs: Arc<Mutex<Vec<Run>>>) {
    let mut rd = BufReader::new(s);
    let mut run = Run { args: vec![], address: String::new(), at: Instant::now(), gone: Arc::new(Mutex::new(None)) };
    let mut line = String::new();
    loop {
        line.clear();
        match rd.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let l = line.trim_end_matches(['\r', '\n']);
        if let Some(a) = l.strip_prefix("arg ") {
            run.args.push(a.to_string());
        } else if let Some(a) = l.strip_prefix("address ") {
            run.address = a.to_string();
        } else if l == "ready" {
            run.at = Instant::now();
            runs.lock().unwrap().push(run.clone());
        }
    }
    *run.gone.lock().unwrap() = Some(Instant::now());
}

struct Setup {
    host: Arc<TestHost>,
    tools: PathBuf,
    watch: Watch,
}

fn setup(name: &str) -> Setup {
    let dir = scratch(&format!("tunnel-{name}"));
    let host = TestHost::new(&dir);
    let tools = host.data.join("tools");
    std::fs::create_dir_all(&tools).expect("tools folder");
    Setup { host, tools, watch: Watch::start() }
}

impl Setup {
    /// What the next cloudflared started does (`stay`, `die <ms>`, `offline`, `fail <code>`, `silent`).
    fn orders(&self, mode: &str) {
        std::fs::write(self.tools.join("fake-cloudflared.txt"), format!("watch {}\n{mode}\n", self.watch.addr)).expect("orders");
    }
    fn options(&self) -> TunnelOptions {
        TunnelOptions {
            port: Some(Arc::new(|| Some(PORT))),
            releases: "http://127.0.0.1:9/".into(), // (never the real one: nothing answers there)
            names: None,
            answers: None,
            system: false,
            program: Some(fake_exe()),
            waits: TunnelWaits {
                address: Duration::from_secs(20),
                known: Duration::from_secs(20),
                slow: Duration::from_secs(20),
                unasked: Duration::from_secs(20),
                answers: Duration::from_secs(20),
                restart: Duration::from_millis(300),
                auto_start: Duration::from_millis(200),
                look: Duration::from_millis(200),
                refused: Duration::from_millis(400),
            },
            reach: Some(Arc::new(|| true)), // (never the real one)
            ..Default::default()
        }
    }
    fn tunnel(&self, o: TunnelOptions) -> Tunnel {
        Tunnel::new(self.host.clone(), o)
    }
    /// The `tunnel` events sent to the consoles.
    fn events(&self) -> Vec<Value> {
        self.host.events.lock().unwrap().iter().filter(|(e, _)| e == "tunnel").map(|(_, v)| v.clone()).collect()
    }
    /// The lines in the log; how cloudflared got on with its own connection by themselves (they come when they come).
    fn logs(&self, connection: bool) -> Vec<String> {
        let logs = self.host.logs.lock().unwrap();
        assert!(logs.iter().all(|(tag, _)| tag == "app"));
        logs.iter().map(|(_, l)| l.clone()).filter(|l| (l.contains("connected to Cloudflare") || l.contains("connIndex=")) == connection).collect()
    }
    fn logged(&self) -> Vec<String> {
        self.logs(false)
    }
    fn files(&self) -> Vec<String> {
        let mut f: Vec<String> = std::fs::read_dir(&self.tools)
            .expect("tools folder")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        f.sort();
        f
    }
}

fn change(state: &str, message: &str) -> Value {
    json!({ "state": state, "message": message })
}

/// The address and the code of a status that is on.
fn parts(st: &Value) -> (String, String) {
    let url = st["url"].as_str().unwrap_or_else(|| panic!("no address in {st}"));
    let (base, code) = url.split_once("/remote#t=").expect("…/remote#t=…");
    (base.to_string(), code.to_string())
}

fn req(method: &str, path: &str, remote: &str, outside: bool, body: &str) -> Request {
    Request {
        method: method.into(),
        path: path.into(),
        query: vec![],
        headers: vec![("content-type".into(), "application/json".into())],
        body: body.as_bytes().to_vec(),
        remote: remote.into(),
        outside,
    }
}

fn body(r: &Response) -> Value {
    match &r.body {
        Body::Bytes(b) => serde_json::from_slice(b).expect("JSON"),
        _ => panic!("not bytes"),
    }
}

#[test]
fn what_it_is_made_with() {
    assert_eq!(TunnelWaits::default(), TunnelWaits {
        address: Duration::from_secs(45),
        known: Duration::from_secs(1800),
        slow: Duration::from_secs(20),
        unasked: Duration::from_secs(20),
        answers: Duration::from_secs(300),
        restart: Duration::from_secs(3),
        auto_start: Duration::from_secs(1),
        look: Duration::from_secs(20),
        refused: Duration::from_secs(60)
    });
    let o = TunnelOptions::default();
    assert_eq!(o.releases, RELEASES);
    assert_eq!(RELEASES, "https://github.com/cloudflare/cloudflared/releases/latest/download/");
    assert!(o.names.is_some() && o.answers.is_some());
    assert!(o.system && o.program.is_none() && o.port.is_none() && o.tools.is_none());
    assert!(!o.at_start, "never by itself in a test: the program says so (NetServices)");
    assert_eq!(EXE, if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" });
    let s = setup("made");
    let t = s.tunnel(TunnelOptions { program: None, ..s.options() });
    assert_eq!(serde_json::to_string(&t.status()).unwrap(), r#"{"state":"off","message":"","url":null}"#);
    assert!(!t.is_token("") && !t.is_token("abc"));
    assert_eq!(t.installed(), None); // (only its own copy, and there is none)
    assert_eq!(Module::name(&t), "tunnel");
}

#[test]
fn starts_and_tells_the_address() {
    let s = setup("start");
    s.orders("stay");
    let t = s.tunnel(s.options());
    let st = t.start();
    assert_eq!(st["state"], "on", "{st}");
    assert_eq!(st["message"], "");
    let run = s.watch.run(0);
    let (base, code) = parts(&st);
    assert_eq!(base, run.address);
    assert!(base.starts_with("https://quiet-river-") && base.ends_with(".trycloudflare.com"));
    // the code: 24 random bytes in base64url, as remote.html takes it (/[A-Za-z0-9_-]{16,}/)
    assert_eq!(code.len(), 32);
    assert!(code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
    assert_eq!(t.status(), st);
    let order: Vec<&str> = st.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(order, ["state", "message", "url"]);
    // run as the old code ran it, with an empty config of its own
    let cfg = s.tools.join("cloudflared-quick.yml");
    let cfg_s = cfg.to_string_lossy().into_owned();
    assert_eq!(run.args, ["tunnel", "--no-autoupdate", "--config", cfg_s.as_str(), "--url", "http://127.0.0.1:47123"]);
    assert_eq!(std::fs::read(&cfg).unwrap(), b"");
    // the code in the link, and only it
    assert!(t.is_token(&code));
    let mut wrong = code.clone().into_bytes();
    wrong[5] = if wrong[5] == b'A' { b'B' } else { b'A' };
    assert!(!t.is_token(&String::from_utf8(wrong).unwrap()));
    assert!(!t.is_token(&code[1..]) && !t.is_token("") && !t.is_token(&format!("{code}x")));
    // told
    assert_eq!(s.events(), [change("starting", OPENING), change("on", "")]);
    assert_eq!(s.logged(), ["Tunnel: starting cloudflared (the one installed on this PC)".to_string(), format!("Tunnel: {base}")]);
    // started once: a second start answers the same
    assert_eq!(t.start(), st);
    thread::sleep(Duration::from_millis(300));
    assert_eq!(s.watch.count(), 1);
    // stopped: the program gone, the code forgotten, and not opened again
    assert_eq!(t.stop(), json!({ "state": "off", "message": "", "url": null }));
    assert!(run.gone_within(Duration::from_secs(5)), "cloudflared still runs");
    assert!(!t.is_token(&code));
    assert_eq!(s.events().last(), Some(&change("off", "")));
    thread::sleep(Duration::from_millis(600));
    assert_eq!(t.status()["state"], "off");
    assert_eq!(s.watch.count(), 1);
    assert_eq!(s.logged().len(), 2);
}

#[test]
fn its_own_copy_in_data_tools() {
    let s = setup("own");
    s.orders("stay");
    let t = s.tunnel(TunnelOptions { program: None, ..s.options() });
    assert_eq!(t.installed(), None);
    std::fs::copy(fake_exe(), s.tools.join(EXE)).expect("copy");
    assert_eq!(t.installed(), Some(s.tools.join(EXE)));
    let st = t.start();
    assert_eq!(st["state"], "on", "{st}");
    assert_eq!(s.logged()[0], "Tunnel: starting cloudflared (its copy in data\\tools)");
    t.stop();
    assert!(s.watch.run(0).gone_within(Duration::from_secs(5)));
}

#[test]
fn a_dropped_tunnel_opens_again_with_a_new_address() {
    let s = setup("dropped");
    s.orders("die 400");
    let t = s.tunnel(TunnelOptions {
        waits: TunnelWaits { restart: Duration::from_millis(700), ..s.options().waits },
        ..s.options()
    });
    let st = t.start();
    assert_eq!(st["state"], "on", "{st}");
    let (base1, code1) = parts(&st);
    s.orders("stay"); // (the next one stays)
    let first = s.watch.run(0);
    assert!(first.gone_within(Duration::from_secs(5)));
    let second = s.watch.run(1);
    assert!(second.at.duration_since(first.gone_at()) >= Duration::from_millis(650), "opened again before the wait");
    assert!(wait_until(Duration::from_secs(10), || t.status()["state"] == "on"));
    let (base2, code2) = parts(&t.status());
    assert_eq!(base2, second.address);
    assert_ne!(base2, base1);
    assert_ne!(code2, code1);
    assert!(!t.is_token(&code1) && t.is_token(&code2));
    assert_eq!(s.events(), [
        change("starting", OPENING),
        change("on", ""),
        change("starting", DROPPED),
        change("starting", OPENING),
        change("on", "")
    ]);
    assert_eq!(s.logged(), [
        "Tunnel: starting cloudflared (the one installed on this PC)".to_string(),
        format!("Tunnel: {base1}"),
        "Tunnel: cloudflared stopped (1)".to_string(),
        "Tunnel: starting cloudflared (the one installed on this PC)".to_string(),
        format!("Tunnel: {base2}"),
    ]);
    t.stop();
    assert!(second.gone_within(Duration::from_secs(5)));
}

#[test]
fn keeps_opening_again_while_it_keeps_dropping() {
    // (as the old code: each start that gets its address counts the drops from 0 again, so "The tunnel stopped. Turn it
    // on again." does not come while each new one opens)
    let s = setup("drops");
    s.orders("die 100");
    let t = s.tunnel(TunnelOptions { waits: TunnelWaits { restart: Duration::from_millis(100), ..s.options().waits }, ..s.options() });
    assert_eq!(t.start()["state"], "on");
    assert!(wait_until(Duration::from_secs(20), || s.watch.count() >= 5), "opened {} times", s.watch.count());
    t.stop();
    thread::sleep(Duration::from_millis(300));
    let n = s.watch.count();
    for i in 0..n {
        assert!(s.watch.run(i).gone_within(Duration::from_secs(5)), "cloudflared {i} still runs");
    }
    thread::sleep(Duration::from_millis(500));
    assert_eq!(s.watch.count(), n, "opened after the stop");
    assert_eq!(t.status()["state"], "off");
    assert!(!s.events().iter().any(|e| e["state"] == "error"));
    assert!(s.logged().iter().filter(|l| *l == "Tunnel: cloudflared stopped (1)").count() >= 4);
    assert!(s.logs(true).contains(&"Tunnel: Connection terminated error=\"connection with edge closed\" connIndex=0".to_string()), "{:?}", s.logs(true));
}

#[test]
fn stopping_before_its_address_is_an_error() {
    let s = setup("early");
    // no internet: cloudflared names api.trycloudflare.com, which is not the address (the old code took it for one)
    s.orders("offline");
    let t = s.tunnel(s.options());
    let st = t.start();
    assert_eq!(st, json!({ "state": "error", "message": "cloudflared stopped (1):", "url": null }));
    assert_eq!(s.events(), [change("starting", OPENING), change("error", "cloudflared stopped (1):")]);
    assert_eq!(s.logged()[1], "Tunnel: cloudflared stopped (1):");
    thread::sleep(Duration::from_millis(800));
    assert_eq!(s.watch.count(), 1, "not opened again");
    assert_eq!(t.status()["state"], "error");
    // the last line about an error is said, with its code
    s.orders("fail 3");
    let st = t.start();
    let why = "cloudflared stopped (3): 2026-12-21T10:00:00Z ERR Couldn't start tunnel error=\"failed to unmarshal quick Tunnel: unexpected end of JSON input\"";
    assert_eq!(st, json!({ "state": "error", "message": why, "url": null }));
    assert_eq!(s.logged().last().unwrap(), &format!("Tunnel: {why}"));
    // no port for it
    let t = s.tunnel(TunnelOptions { port: None, ..s.options() });
    assert_eq!(t.start()["message"], "the tunnel's own port is not open");
    assert_eq!(s.watch.count(), 2);
}

#[test]
fn no_address_in_time() {
    let s = setup("silent");
    s.orders("silent");
    let t = s.tunnel(TunnelOptions { waits: TunnelWaits { address: Duration::from_secs(1), ..s.options().waits }, ..s.options() });
    let t0 = Instant::now();
    let st = t.start();
    assert!(t0.elapsed() >= Duration::from_secs(1) && t0.elapsed() < Duration::from_secs(10));
    let why = "Cloudflare did not give an address in 1 s (is there internet?)";
    assert_eq!(st, json!({ "state": "error", "message": why, "url": null }));
    assert!(s.watch.run(0).gone_within(Duration::from_secs(5)), "cloudflared still runs");
    assert_eq!(s.logged().last().unwrap(), &format!("Tunnel: {why}"));
}

#[test]
fn renew_gives_a_new_address() {
    let s = setup("renew");
    s.orders("stay");
    let t = s.tunnel(s.options());
    let (base1, code1) = parts(&t.start());
    let st = t.renew();
    assert_eq!(st["state"], "on", "{st}");
    let (base2, code2) = parts(&st);
    assert_ne!(base1, base2);
    assert_ne!(code1, code2);
    assert!(s.watch.run(0).gone_within(Duration::from_secs(5)), "the old cloudflared still runs");
    let second = s.watch.run(1);
    assert_eq!(second.address, base2);
    assert!(second.alive());
    assert!(!t.is_token(&code1) && t.is_token(&code2));
    assert_eq!(s.events()[2..], [change("off", ""), change("starting", OPENING), change("on", "")]);
    t.stop();
    assert!(second.gone_within(Duration::from_secs(5)));
}

#[test]
fn stop_or_renew_while_it_starts() {
    // (the old code's start waited for ever when it was stopped before cloudflared gave its address)
    let s = setup("midway");
    s.orders("silent");
    let t = s.tunnel(s.options());
    let t2 = t.clone();
    let h = thread::spawn(move || t2.start());
    let first = s.watch.run(0);
    let t0 = Instant::now();
    assert_eq!(t.stop()["state"], "off");
    let st = h.join().expect("start");
    assert!(t0.elapsed() < Duration::from_secs(5));
    assert_eq!(st["state"], "off");
    assert!(first.gone_within(Duration::from_secs(5)));
    // "New link" while it starts: a start of its own
    let t2 = t.clone();
    let h = thread::spawn(move || t2.start());
    let second = s.watch.run(1);
    s.orders("stay");
    let st = t.renew();
    assert_eq!(st["state"], "on", "{st}");
    assert_eq!(parts(&st).0, s.watch.run(2).address);
    assert!(second.gone_within(Duration::from_secs(5)));
    let _ = h.join().expect("start");
    assert_eq!(t.status()["state"], "on");
    t.stop();
    assert!(s.watch.run(2).gone_within(Duration::from_secs(5)));
    assert_eq!(s.watch.count(), 3);
}

#[test]
fn routes_only_on_this_pc() {
    let s = setup("routes");
    s.orders("stay");
    let t = s.tunnel(s.options());
    for remote in ["127.0.0.1", "::1", "::ffff:127.0.0.1"] {
        let r = t.handle(&req("GET", "/api/tunnel", remote, false, "")).expect("answered");
        assert_eq!(r.status, 200);
        assert_eq!(body(&r), t.status());
        assert!(r.headers.iter().any(|(k, v)| k == "Cache-Control" && v == "no-store"));
    }
    for (remote, outside) in [("192.168.1.20", false), ("127.0.0.1", true), ("::1", true), ("10.0.0.7", true)] {
        for method in ["GET", "POST"] {
            let r = t.handle(&req(method, "/api/tunnel", remote, outside, r#"{"action":"start"}"#)).expect("answered");
            assert_eq!(r.status, 403);
            assert_eq!(body(&r), json!({ "error": "Only on this PC." }));
        }
    }
    assert_eq!(s.host.setting("remoteTunnel"), Value::Null);
    assert_eq!(s.watch.count(), 0);
    let post = |b: &str| {
        let r = t.handle(&req("POST", "/api/tunnel", "127.0.0.1", false, b)).expect("answered");
        assert_eq!(r.status, 200);
        body(&r)
    };
    // start: on, and on with the app from now on
    let st = post(r#"{"action":"start"}"#);
    assert_eq!(st["state"], "on", "{st}");
    assert_eq!(s.host.setting("remoteTunnel"), json!(true));
    // anything else: the status
    assert_eq!(post("{}"), st);
    assert_eq!(post(""), st);
    assert_eq!(post(r#"{"action":"open"}"#), st);
    // renew: a new address, the setting as it was
    let st2 = post(r#"{"action":"renew"}"#);
    assert_eq!(st2["state"], "on");
    assert_ne!(parts(&st2).0, parts(&st).0);
    assert_eq!(s.host.setting("remoteTunnel"), json!(true));
    // stop: off, and not with the app
    assert_eq!(post(r#"{"action":"stop"}"#), json!({ "state": "off", "message": "", "url": null }));
    assert_eq!(s.host.setting("remoteTunnel"), json!(false));
    assert!(s.watch.run(1).gone_within(Duration::from_secs(5)));
    // not its routes
    assert!(t.handle(&req("GET", "/api/tunnels", "127.0.0.1", false, "")).is_none());
    assert!(t.handle(&req("PUT", "/api/tunnel", "127.0.0.1", false, "")).is_none());
    assert!(t.handle(&req("GET", "/api/remote", "127.0.0.1", false, "")).is_none());
}

#[test]
fn opens_with_the_app_when_it_was_on() {
    let s = setup("auto");
    s.orders("stay");
    s.host.set("remoteTunnel", json!(true));
    let t = s.tunnel(s.options());
    Module::start(&t);
    assert_eq!(t.status()["state"], "off");
    assert!(wait_until(Duration::from_secs(15), || t.status()["state"] == "on"));
    let run = s.watch.run(0);
    Module::stop(&t);
    assert_eq!(t.status()["state"], "off");
    assert!(run.gone_within(Duration::from_secs(5)));
    // off: not opened
    let s = setup("auto-off");
    s.orders("stay");
    s.host.set("remoteTunnel", json!(false));
    let t = s.tunnel(s.options());
    Module::start(&t);
    thread::sleep(Duration::from_millis(700));
    assert_eq!(t.status()["state"], "off");
    assert_eq!(s.watch.count(), 0);
    // turned off (or the app closing) in those seconds: it stays closed
    s.host.set("remoteTunnel", json!(true));
    Module::start(&t);
    Module::stop(&t);
    thread::sleep(Duration::from_millis(700));
    assert_eq!(t.status()["state"], "off");
    assert_eq!(s.watch.count(), 0);
}

/// The answer PowerShell gives for a file signed by Cloudflare (its certificate's subject).
fn signed_by(subject: &str) -> (RunFn, Arc<Mutex<Vec<(String, Vec<String>, u64)>>>) {
    let asked = Arc::new(Mutex::new(vec![]));
    let a = asked.clone();
    let out = format!("Valid|{subject}\r\n");
    let run: RunFn = Arc::new(move |cmd: &str, args: &[String], ms: u64| {
        a.lock().unwrap().push((cmd.to_string(), args.to_vec(), ms));
        CmdOut { code: 0, out: out.clone(), err: String::new() }
    });
    (run, asked)
}

#[cfg(windows)]
#[test]
fn downloads_cloudflared_once() {
    let s = setup("download");
    s.orders("stay");
    let bytes = std::fs::read(fake_exe()).expect("stand-in");
    let base: Arc<OnceLock<String>> = Arc::new(OnceLock::new());
    let (b, file) = (base.clone(), bytes.clone());
    // (GitHub sends the newest release's file from elsewhere)
    let stand = StandIn::start(move |hit| match hit.url.as_str() {
        "/latest/download/cloudflared-windows-amd64.exe" => {
            Reply::status(302, "").header("Location", &format!("{}/files/cloudflared-windows-amd64.exe", b.get().cloned().unwrap_or_default()))
        }
        "/files/cloudflared-windows-amd64.exe" => Reply::bytes(file.clone()),
        _ => Reply::status(404, "Not Found"),
    });
    base.set(stand.url.clone()).expect("once");
    let (run, asked) = signed_by("CN=\"Cloudflare, Inc.\", O=\"Cloudflare, Inc.\", L=San Francisco, S=California, C=US");
    let t = s.tunnel(TunnelOptions { program: None, releases: format!("{}/latest/download/", stand.url), run: Some(run), ..s.options() });
    let st = t.start();
    assert_eq!(st["state"], "on", "{st}");
    let urls: Vec<String> = stand.hits().iter().map(|h| format!("{} {}", h.method, h.url)).collect();
    assert_eq!(urls, ["GET /latest/download/cloudflared-windows-amd64.exe", "GET /files/cloudflared-windows-amd64.exe"]);
    // its signature looked at before it was put in
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    let (cmd, args, ms) = &asked[0];
    assert_eq!((cmd.as_str(), *ms), ("powershell.exe", 60000));
    assert_eq!(args[..3], ["-NoProfile", "-NonInteractive", "-Command"]);
    let part = s.tools.join("cloudflared-windows-amd64.exe.part");
    assert_eq!(
        args[3],
        format!(
            "$s = Get-AuthenticodeSignature -LiteralPath '{}'; Write-Output ([string]$s.Status + '|' + $s.SignerCertificate.Subject)",
            part.display()
        )
    );
    // kept in data\tools, and nothing else left
    assert_eq!(s.files(), ["cloudflared-quick.yml", "cloudflared.exe", "fake-cloudflared.txt"]);
    assert_eq!(std::fs::read(s.tools.join(EXE)).unwrap(), bytes);
    let (base, _) = parts(&st);
    assert_eq!(s.logged(), [
        "Tunnel: downloading cloudflared-windows-amd64.exe".to_string(),
        "Tunnel: cloudflared is in data\\tools".to_string(),
        "Tunnel: starting cloudflared (its copy in data\\tools)".to_string(),
        format!("Tunnel: {base}"),
    ]);
    assert_eq!(s.events(), [
        change("starting", "Getting cloudflared from Cloudflare (once, about 40 MB)…"),
        change("starting", OPENING),
        change("on", "")
    ]);
    // once: the next time it is there
    t.stop();
    assert_eq!(t.start()["state"], "on");
    assert_eq!(stand.count(), 2);
    t.stop();
    assert!(s.watch.run(1).gone_within(Duration::from_secs(5)));
}

#[cfg(windows)]
#[test]
fn a_download_refused() {
    let s = setup("refused");
    s.orders("stay");
    let try_with = |releases: String, run: Option<RunFn>| {
        let t = s.tunnel(TunnelOptions { program: None, releases, run, ..s.options() });
        let st = t.start();
        assert_eq!(st["state"], "error");
        assert_eq!(st["url"], Value::Null);
        assert!(!s.files().iter().any(|f| f.ends_with(".part") || f == EXE), "left: {:?}", s.files());
        st["message"].as_str().unwrap_or("").to_string()
    };
    // not there
    let missing = StandIn::start(|_| Reply::status(404, "Not Found"));
    assert_eq!(try_with(format!("{}/", missing.url), None), "the download failed (HTTP 404)");
    assert_eq!(s.logged()[..2], ["Tunnel: downloading cloudflared-windows-amd64.exe", "Tunnel: the download failed (HTTP 404)"]);
    // no answer at all
    assert_eq!(try_with("http://127.0.0.1:9/".into(), None), "fetch failed");
    // signed by someone else, or not signed
    let bytes = std::fs::read(fake_exe()).expect("stand-in");
    let stand = StandIn::start(move |_| Reply::bytes(bytes.clone()));
    let other = "the file downloaded is signed by someone other than Cloudflare";
    for subject in ["CN=Someone Else, O=Someone Else, C=US", "CN=x, XO=Cloudflare, Inc., C=US", ""] {
        assert_eq!(try_with(format!("{}/", stand.url), Some(signed_by(subject).0)), other, "{subject}");
    }
    let unsigned: RunFn = Arc::new(|_: &str, _: &[String], _: u64| CmdOut { code: 0, out: "NotSigned|\r\n".into(), err: String::new() });
    assert_eq!(try_with(format!("{}/", stand.url), Some(unsigned)), "the file downloaded is not signed as it should be (NotSigned)");
    let nothing: RunFn = Arc::new(|_: &str, _: &[String], _: u64| CmdOut { code: 1, out: String::new(), err: String::new() });
    assert_eq!(try_with(format!("{}/", stand.url), Some(nothing)), "the file downloaded is not signed as it should be (no signature)");
    // the real check (PowerShell) on the stand-in, which is not signed
    assert_eq!(try_with(format!("{}/", stand.url), None), "the file downloaded is not signed as it should be (NotSigned)");
    // a subject as Windows writes it without quotes is Cloudflare's too
    let ok = s.tunnel(TunnelOptions {
        program: None,
        releases: format!("{}/", stand.url),
        run: Some(signed_by("CN=Cloudflare, Inc., O=Cloudflare, Inc., L=San Francisco, S=California, C=US").0),
        ..s.options()
    });
    assert_eq!(ok.start()["state"], "on");
    ok.stop();
    assert!(s.watch.run(0).gone_within(Duration::from_secs(5)));
}

/// One cloudflared for the phone remote and for the page that adds pictures (24 Dec 2026): each with its own switch and its
/// own code.
#[test]
fn one_tunnel_for_the_remote_and_the_pictures() {
    let s = setup("pictures");
    s.orders("stay");
    let t = s.tunnel(s.options());
    let off = json!({ "state": "off", "message": "", "url": null });
    let link = |st: &Value| {
        let url = st["url"].as_str().unwrap_or_else(|| panic!("no address in {st}"));
        let (base, code) = url.split_once("/add#").expect("…/add#…");
        (base.to_string(), code.to_string())
    };
    // for the pictures alone: nothing of the remote's
    let p = t.open_pictures();
    assert_eq!(p["state"], "on", "{p}");
    let (base, pic) = link(&p);
    assert_eq!((base.as_str(), pic.len()), (s.watch.run(0).address.as_str(), 16));
    assert!(t.is_pictures_code(&pic) && !t.is_token(&pic) && !t.is_pictures_code("") && !t.is_pictures_code(&pic[1..]));
    assert_eq!(t.status(), off);
    // the remote turned on: at once, at the same address, with a code of its own
    let (b2, tok) = parts(&t.start());
    assert_eq!(b2, base);
    assert!(t.is_token(&tok) && !t.is_pictures_code(&tok) && !t.is_token(&pic));
    assert_eq!((t.pictures(), s.watch.count()), (p.clone(), 1));
    assert_eq!(s.events(), [change("starting", OPENING), change("on", ""), change("on", "")]);
    // off again: the pictures' link stays; the remote's old one is of no use, nor once it is turned on again
    assert_eq!(t.stop(), off);
    assert_eq!(s.events().last(), Some(&change("off", "")));
    assert!(!t.is_token(&tok) && t.is_pictures_code(&pic) && t.pictures() == p && s.watch.run(0).alive());
    let (_, tok2) = parts(&t.start());
    assert!(tok2 != tok && !t.is_token(&tok) && t.is_token(&tok2));
    // "New link": a new address, for both
    let (b3, _) = parts(&t.renew());
    let (b4, pic2) = link(&t.pictures());
    assert!(b3 != base && b4 == b3 && t.is_pictures_code(&pic2) && !t.is_pictures_code(&pic));
    assert!(s.watch.run(0).gone_within(Duration::from_secs(5)));
    // the app closes
    Module::stop(&t);
    assert_eq!((t.status(), t.pictures()), (off.clone(), off.clone()));
    assert!(s.watch.run(1).gone_within(Duration::from_secs(5)) && !t.is_pictures_code(&pic2));
    assert_eq!(s.watch.count(), 2);
}

/// A new address as the servers that hold its zone know it: from the `there`-th time they are asked. And the names asked for.
fn names(there: usize) -> (NamesFn, Arc<Mutex<Vec<String>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let a = asked.clone();
    (Arc::new(move |name: &str| {
        let mut a = a.lock().unwrap();
        a.push(name.to_string());
        Some(a.len() >= there)
    }), asked)
}

/// Told once a phone can reach it (24 Dec 2026: the QR code was there 4 to 18 seconds before its address was known; scanned at
/// once it led nowhere, for a minute).
#[test]
fn open_once_its_address_is_known() {
    let s = setup("known");
    s.orders("stay");
    let (known, asked) = names(4);
    let count = || asked.lock().unwrap().len();
    let t = s.tunnel(TunnelOptions { names: Some(known), ..s.options() });
    let u = t.clone();
    let opening = thread::spawn(move || u.open_pictures());
    assert!(wait_until(Duration::from_secs(10), || count() >= 2));
    assert_eq!(t.pictures(), json!({ "state": "starting", "message": OPENING, "url": null }), "cloudflared has its address, no phone could reach it yet");
    let p = opening.join().unwrap();
    assert_eq!((p["state"].clone(), count()), (json!("on"), 4), "{p}");
    let address = s.watch.run(0).address.clone();
    assert!(p["url"].as_str().is_some_and(|u| u.starts_with(&address)));
    assert_eq!(asked.lock().unwrap()[0], address.trim_start_matches("https://"));
    assert_eq!(s.events(), [change("starting", OPENING), change("on", "")]);
    // the remote, on the same address: at once
    assert_eq!((t.start()["state"].clone(), count()), (json!("on"), 4));
    t.close();
}

/// It cannot be asked from here: open after a while all the same. It is never there: no link, and why (it was shown all the same
/// until 30 Dec 2026, and led nowhere).
#[test]
fn open_when_nobody_can_say() {
    let (short, long) = (Duration::from_millis(500), Duration::from_millis(1500));
    let nobody: NamesFn = Arc::new(|_| None);
    for (name, known, wait) in [("nobody", nobody, short), ("never", names(usize::MAX).0, long)] {
        let s = setup(name);
        s.orders("stay");
        let o = s.options();
        let t = s.tunnel(TunnelOptions { names: Some(known), answers: Some(Arc::new(|_| None)), waits: TunnelWaits { known: long, unasked: short, ..o.waits.clone() }, ..o });
        let t0 = Instant::now();
        let p = t.open_pictures();
        assert!((wait..Duration::from_secs(15)).contains(&t0.elapsed()), "{name}: {:?}", t0.elapsed());
        if name == "nobody" {
            assert_eq!(p["state"], "on");
        } else {
            assert_eq!(p, json!({ "state": "error", "message": NOT_MADE, "url": null }));
            assert!(s.watch.run(0).gone_within(Duration::from_secs(5)));
        }
        t.close();
    }
}

/// Cloudflare takes its time (30 Dec 2026: more than three minutes): no link until it works; that it takes long is said, and written
/// down; and whoever asks on this PC is answered after some seconds.
#[test]
fn slow_to_be_known() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let s = setup("slow");
    s.orders("stay");
    let there = Arc::new(AtomicBool::new(false));
    let (h, o, short) = (there.clone(), s.options(), Duration::from_millis(100));
    let known: NamesFn = Arc::new(move |_| Some(h.load(SeqCst)));
    let waits = TunnelWaits { slow: Duration::from_millis(400), unasked: short, answers: short, ..o.waits.clone() };
    let t = s.tunnel(TunnelOptions { names: Some(known), answers: Some(Arc::new(|_| Some(true))), waits, ..o });
    let t0 = Instant::now();
    let r = t.handle(&req("POST", "/api/tunnel", "127.0.0.1", false, r#"{"action":"start"}"#)).expect("answered");
    assert_eq!(body(&r), json!({ "state": "starting", "message": SLOW, "url": null }));
    assert!((Duration::from_millis(2900)..Duration::from_secs(8)).contains(&t0.elapsed()), "{:?}", t0.elapsed());
    assert_eq!(s.events(), [change("starting", OPENING), change("starting", SLOW)]);
    let not_yet = s.logged().iter().filter(|l| l.starts_with("Tunnel: the address does not work yet, ")).count();
    assert!((2..=4).contains(&not_yet), "less and less often: {:?}", s.logged());
    there.store(true, SeqCst);
    assert!(wait_until(Duration::from_secs(5), || t.status()["state"] == "on"));
    assert!(s.logged().last().is_some_and(|l| l.starts_with("Tunnel: the address works, ")), "{:?}", s.logged());
    assert_eq!((s.events().last(), s.watch.count()), (Some(&change("on", "")), 1), "the same address all the while");
    t.close();
}

/// The internet goes while the address is not known yet: nothing is said of it any more, and that does not make it work.
#[test]
fn no_internet_while_it_is_not_known() {
    let s = setup("gone");
    s.orders("stay");
    let asked = Arc::new(Mutex::new(0));
    let (a, o, short) = (asked.clone(), s.options(), Duration::from_millis(300));
    let known: NamesFn = Arc::new(move |_| {
        let mut n = a.lock().unwrap();
        *n += 1;
        // (not there, twice; nobody answers for a while; there)
        if *n <= 2 { Some(false) } else { (*n > 6).then_some(true) }
    });
    let t = s.tunnel(TunnelOptions { names: Some(known), answers: Some(Arc::new(|_| None)), waits: TunnelWaits { unasked: short, ..o.waits.clone() }, ..o });
    let st = t.start();
    assert_eq!(st["state"], "on");
    assert!(*asked.lock().unwrap() >= 7, "open before it was there: asked {} times", asked.lock().unwrap());
    t.close();
}

/// "New link" (30 Dec 2026, the user: "when I press new link, it doesn't create a new link"): at once, at the same address while
/// that works; another address when it leads nowhere, also with the microphone's link open.
#[test]
fn a_new_link() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let s = setup("new-link");
    s.orders("stay");
    let (dead, trouble) = (Arc::new(Mutex::new(String::new())), Arc::new(AtomicUsize::new(0)));
    let (d, n) = (dead.clone(), trouble.clone());
    let leads: NamesFn = Arc::new(move |name| Some(*d.lock().unwrap() != name && n.fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_err()));
    let t = s.tunnel(TunnelOptions { answers: Some(leads), ..s.options() });
    let (base, mic) = link(&t.open_mic(), "/mic#");
    let (_, tok) = parts(&t.start());
    let t0 = Instant::now();
    let (b2, tok2) = parts(&t.renew());
    assert!(t0.elapsed() < Duration::from_millis(500), "{:?}", t0.elapsed());
    assert!(b2 == base && tok2 != tok && !t.is_token(&tok) && t.is_token(&tok2) && t.is_mic_code(&mic));
    // a moment's trouble does not cost the address
    trouble.store(2, SeqCst);
    let (b3, tok3) = parts(&t.renew());
    assert!(b3 == base && t.is_token(&tok3) && !t.is_token(&tok2) && s.watch.count() == 1 && s.watch.run(0).alive());
    // it leads nowhere
    *dead.lock().unwrap() = base.trim_start_matches("https://").into();
    let (b4, tok4) = parts(&t.renew());
    let (b5, mic2) = link(&t.mic(), "/mic#");
    assert!(b4 != base && b5 == b4 && t.is_token(&tok4) && !t.is_token(&tok3) && t.is_mic_code(&mic2) && !t.is_mic_code(&mic));
    assert!(s.watch.run(0).gone_within(Duration::from_secs(5)) && s.watch.run(1).alive());
    t.close();
}

/// Known, but Cloudflare does not lead from there to this computer yet (26 Dec 2026: for 45 s everyone got its error 530): the
/// QR code waits for that too. It never does: no address, and why; nobody can say: open all the same.
#[test]
fn open_once_its_address_leads_here() {
    let s = setup("led");
    s.orders("stay");
    let ((known, asked), (leads, tried)) = (names(2), names(3));
    let count = || (asked.lock().unwrap().len(), tried.lock().unwrap().len());
    let t = s.tunnel(TunnelOptions { names: Some(known), answers: Some(leads), ..s.options() });
    let u = t.clone();
    let opening = thread::spawn(move || u.open_mic());
    assert!(wait_until(Duration::from_secs(10), || count().1 >= 1));
    assert_eq!((t.mic()["state"].clone(), count().0), (json!("starting"), 2), "asked only once the name is known");
    let m = opening.join().unwrap();
    assert_eq!((m["state"].clone(), count()), (json!("on"), (2, 3)), "{m}");
    assert_eq!(tried.lock().unwrap()[0], s.watch.run(0).address.trim_start_matches("https://"));
    assert!(wait_until(Duration::from_secs(5), || s.logs(true) == ["Tunnel: connected to Cloudflare (fra08, quic)"]), "{:?}", s.logs(true));
    t.close();
    let (short, long) = (Duration::from_millis(500), Duration::from_millis(1500));
    let nobody: NamesFn = Arc::new(|_| None);
    for (name, leads, state, wait) in [("led-nobody", nobody, "on", short), ("led-never", names(usize::MAX).0, "error", long)] {
        let s = setup(name);
        s.orders("stay");
        let o = s.options();
        let t = s.tunnel(TunnelOptions { answers: Some(leads), waits: TunnelWaits { answers: long, unasked: short, ..o.waits.clone() }, ..o });
        let t0 = Instant::now();
        let m = t.open_mic();
        assert_eq!((m["state"].as_str(), m["url"].is_null()), (Some(state), state == "error"), "{m}");
        assert!((wait..Duration::from_secs(15)).contains(&t0.elapsed()), "{name}: {:?}", t0.elapsed());
        if state == "error" {
            assert_eq!(m["message"], json!(NOT_LED));
            assert!(s.watch.run(0).gone_within(Duration::from_secs(5)) && s.logged().contains(&format!("Tunnel: {NOT_LED}")));
        }
        t.close();
    }
}

/// Closed, or cloudflared gone, while its address is not known yet.
#[test]
fn stopped_or_dropped_before_it_is_known() {
    let s = setup("known-stop");
    s.orders("stay");
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    let (there, asked) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    let (h, a) = (there.clone(), asked.clone());
    let known: NamesFn = Arc::new(move |_| {
        a.fetch_add(1, SeqCst);
        Some(h.load(SeqCst))
    });
    let t = s.tunnel(TunnelOptions { names: Some(known), ..s.options() });
    let u = t.clone();
    let opening = thread::spawn(move || u.start());
    assert!(wait_until(Duration::from_secs(10), || asked.load(SeqCst) >= 1));
    let t0 = Instant::now();
    assert_eq!(t.stop()["state"], "off");
    assert_eq!(opening.join().unwrap()["state"], "off");
    assert!(t0.elapsed() < Duration::from_secs(5) && s.watch.run(0).gone_within(Duration::from_secs(5)));
    // it drops by itself, and opens again with another address
    s.orders("die 300");
    let u = t.clone();
    let opening = thread::spawn(move || u.start());
    let n = asked.load(SeqCst);
    assert!(wait_until(Duration::from_secs(10), || asked.load(SeqCst) > n));
    s.orders("stay");
    let next = s.watch.run(2);
    there.store(true, SeqCst);
    let st = opening.join().unwrap();
    assert!(wait_until(Duration::from_secs(10), || t.status()["state"] == "on"), "{st}");
    assert_eq!(parts(&t.status()).0, next.address);
    t.stop();
    assert!(next.gone_within(Duration::from_secs(5)));
}

#[test]
fn the_pictures_link_opens_again_when_it_drops() {
    let s = setup("pictures-dropped");
    s.orders("die 400");
    let t = s.tunnel(s.options());
    let first = t.open_pictures();
    assert_eq!(first["state"], "on", "{first}");
    s.orders("stay");
    let second = s.watch.run(1);
    assert!(wait_until(Duration::from_secs(10), || t.pictures()["state"] == "on"));
    assert!(t.pictures()["url"].as_str().is_some_and(|u| u.starts_with(&second.address)) && t.pictures() != first);
    assert_eq!(t.status()["state"], "off", "the remote stays off");
    t.close();
    assert!(second.gone_within(Duration::from_secs(5)));
}

/// The code in a link to `page`, and its address.
fn link(st: &Value, page: &str) -> (String, String) {
    let url = st["url"].as_str().unwrap_or_else(|| panic!("no address in {st}"));
    let (base, code) = url.split_once(page).unwrap_or_else(|| panic!("{page} in {url}"));
    (base.to_string(), code.to_string())
}

/// 26 Dec 2026 (the user: "Cloudflared should be downloaded and used right away"): it opens by itself after the start, once
/// there is internet, and stays open; each use is still switched on by itself, with its own code.
#[test]
fn kept_open_from_the_start() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    let s = setup("kept");
    s.orders("die 900");
    let (net, looked) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    let (n, l) = (net.clone(), looked.clone());
    let reach = Arc::new(move || {
        l.fetch_add(1, SeqCst);
        n.load(SeqCst)
    });
    let t = s.tunnel(TunnelOptions { at_start: true, reach: Some(reach), answers: Some(Arc::new(|_| Some(true))), ..s.options() });
    let off = json!({ "state": "off", "message": "", "url": null });
    Module::start(&t);
    // no internet: looked for now and then, and nobody is told
    assert!(wait_until(Duration::from_secs(10), || looked.load(SeqCst) >= 3));
    assert_eq!((s.watch.count(), s.events().len(), s.logged().len()), (0, 0, 0));
    // it is there: open, for nobody yet
    net.store(true, SeqCst);
    let first = s.watch.run(0);
    s.orders("stay");
    assert!(wait_until(Duration::from_secs(10), || s.events().contains(&change("on", ""))));
    assert_eq!((t.status(), t.pictures(), t.mic()), (off.clone(), off.clone(), off.clone()));
    assert!(!t.is_token("") && !t.is_pictures_code("") && !t.is_mic_code(""));
    // it drops: open again by itself
    let run = s.watch.run(1);
    assert!(first.gone_within(Duration::from_secs(5)));
    assert!(wait_until(Duration::from_secs(10), || s.events().last() == Some(&change("on", ""))));
    // asked for: there at once, each with a code of its own
    let t0 = Instant::now();
    let (m, p) = (t.open_mic(), t.open_pictures());
    assert!(t0.elapsed() < Duration::from_millis(500) && s.watch.count() == 2);
    let ((base, mic), (b2, pic)) = (link(&m, "/mic#"), link(&p, "/add#"));
    assert_eq!((base.as_str(), b2.as_str(), mic.len()), (run.address.as_str(), run.address.as_str(), 16));
    assert!(t.is_mic_code(&mic) && !t.is_mic_code(&pic) && !t.is_mic_code(&mic[1..]) && !t.is_pictures_code(&mic) && !t.is_token(&mic));
    assert_eq!(t.status(), off, "\"From any network\" stays off");
    // the remote on, a new link for it while a phone may be the microphone, and off: the address stays
    let (_, tok) = parts(&t.start());
    let (b3, tok2) = parts(&t.renew());
    assert!(b3 == base && tok2 != tok && t.is_token(&tok2) && !t.is_token(&tok) && t.is_mic_code(&mic));
    assert_eq!(t.stop(), off);
    assert!(!t.is_token(&tok2) && t.mic() == m && run.alive());
    // the app closes
    Module::stop(&t);
    assert!(run.gone_within(Duration::from_secs(5)) && !t.is_mic_code(&mic));
    thread::sleep(Duration::from_millis(900));
    assert_eq!((t.mic(), s.watch.count()), (off, 2), "not opened again");
}

/// Cloudflare gives no address (it gives only so many): asked again less and less often.
#[test]
fn cloudflare_refuses() {
    let s = setup("refuses");
    s.orders("fail");
    let t = s.tunnel(TunnelOptions { at_start: true, ..s.options() });
    Module::start(&t);
    // (0.4, 0.8, 1.6, 3.2 s after one another)
    for i in 0..3 {
        s.watch.run(i);
    }
    let (a, b, c) = (s.watch.run(0).at, s.watch.run(1).at, s.watch.run(2).at);
    assert!(b - a >= Duration::from_millis(400) && c - b >= Duration::from_millis(800), "{:?} {:?}", b - a, c - b);
    s.orders("stay");
    assert!(wait_until(Duration::from_secs(10), || s.events().last() == Some(&change("on", ""))));
    Module::stop(&t);
}

/// The one that comes with the app is used; one downloaded before is not needed any more.
#[test]
fn the_one_that_comes_with_the_app() {
    let s = setup("packed");
    s.orders("stay");
    let dir = s.host.root.join("engine").join("cloudflared");
    std::fs::create_dir_all(&dir).expect("folder");
    let copy = |to: PathBuf| std::fs::copy(fake_exe(), to).expect("copy");
    copy(s.tools.join(EXE));
    let t = s.tunnel(TunnelOptions { program: None, ..s.options() });
    assert_eq!(t.installed(), Some(s.tools.join(EXE)));
    copy(dir.join(EXE));
    assert_eq!(t.installed(), Some(dir.join(EXE)));
    assert_eq!(t.open_mic()["state"], "on");
    assert_eq!(s.logged()[0], "Tunnel: starting cloudflared (it comes with the app)");
    assert_eq!(s.files(), ["cloudflared-quick.yml", "fake-cloudflared.txt"]);
    t.close();
}

/// It ends with the program, also when that is ended from outside: this test's own program, started again as one that opens a
/// tunnel and waits (`opens_a_tunnel_and_waits`), is killed.
#[test]
fn it_ends_with_the_program() {
    let s = setup("killed");
    s.orders("stay");
    let mut p = Command::new(std::env::current_exe().expect("this test"))
        .args(["--exact", "opens_a_tunnel_and_waits", "--ignored", "--nocapture"])
        .envs([("ACA_TUNNEL_DATA", s.host.root.as_os_str()), ("ACA_TUNNEL_PROGRAM", fake_exe().as_os_str())])
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("started");
    let run = s.watch.run(0);
    thread::sleep(Duration::from_millis(500));
    assert!(run.alive() && p.try_wait().expect("asked").is_none());
    p.kill().expect("killed");
    let _ = p.wait();
    assert!(run.gone_within(Duration::from_secs(5)), "cloudflared goes on without its program");
}
#[test]
#[ignore = "started by it_ends_with_the_program"]
fn opens_a_tunnel_and_waits() {
    let (Some(dir), Some(program)) = (std::env::var_os("ACA_TUNNEL_DATA"), std::env::var_os("ACA_TUNNEL_PROGRAM")) else { return };
    let host = TestHost::new(Path::new(&dir));
    let o = TunnelOptions { port: Some(Arc::new(|| Some(PORT))), names: None, answers: None, system: false, program: Some(program.into()), ..Default::default() };
    let t = Tunnel::new(host, o);
    t.open_mic();
    thread::sleep(Duration::from_secs(60));
}

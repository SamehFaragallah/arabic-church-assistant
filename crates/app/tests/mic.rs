//! A phone as the program's microphone, the whole way (26 Dec 2026): a made-up phone sends a church's recording through the
//! tunnel's own server, piece by piece as its page does, to the real engine and the real model on this computer. Skipped when
//! the model or the recording is not there. Nothing goes to the internet, no microphone is opened, nothing is played.
mod common;
use aca_app::SpeechChoice;
use aca_app::quiet::NoDevices;
use aca_server::mic_sound::Writer;
use common::*;
use serde_json::{Value, json};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

/// The tunnel, open for the microphone
struct Open;
impl aca_server::Tunnel for Open {
    fn mic(&self) -> Value {
        json!({ "state": "on", "message": "", "url": "https://quiet-river.trycloudflare.com/mic#mic-code" })
    }
    fn is_mic_code(&self, code: &str) -> bool {
        code == "mic-code"
    }
}

/// The recording's sound (16 kHz mono), and where it is
fn church() -> Option<Vec<i16>> {
    let root = root();
    let model = root.join("engine").join("models").join("sameh-speech-model-v3").join("model-q4_k.gguf");
    let wav = root.join("crates").join("speech").join("tests").join("data").join("church_cut.wav");
    if !model.is_file() || !wav.is_file() {
        eprintln!("(the model or the recording is not here: skipped)");
        return None;
    }
    let b = std::fs::read(&wav).ok()?;
    let at = b.windows(4).position(|w| w == b"data")? + 8;
    Some(b[at..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect())
}

/// A made-up phone, as its page is: pieces of 100 ms, each with its place and the phone's clock
struct Phone {
    ws: WebSocket<TcpStream>,
    w: Writer,
    /// what is not sent yet (a network that stands still)
    held: Vec<Vec<u8>>,
}
fn connect(port: u16) -> (WebSocket<TcpStream>, Value) {
    let c = TcpStream::connect(("127.0.0.1", port)).expect("the tunnel's server");
    let (mut ws, _) = tungstenite::client("ws://localhost/api/mic/live?c=mic-code&by=one&page=1", c).expect("a connection");
    let hello = loop {
        if let Message::Text(t) = ws.read().expect("an answer") {
            break serde_json::from_str(&t).expect("JSON");
        }
    };
    (ws, hello)
}
impl Phone {
    fn open(port: u16) -> Phone {
        let (ws, hello) = connect(port);
        assert_eq!(hello, json!({ "on": true, "next": null }));
        Phone { ws, w: Writer::default(), held: vec![] }
    }
    fn say(&mut self, x: &[i16], go: bool) {
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        self.held.push(self.w.write(x, ms));
        if go {
            for b in self.held.drain(..) {
                self.ws.send(Message::binary(b)).expect("sent");
            }
        }
    }
}

struct Run {
    b: aca_app::Backend,
    ev: Events,
    port: u16,
    data: std::path::PathBuf,
}
/// The program with the real engine and no sound devices, its recording of the service kept, the tunnel open for the microphone
fn program(name: &str) -> Run {
    let mut parts = aca_speech::engine::Parts::system();
    parts.host = Arc::new(NoDevices);
    parts.engine_dir = root().join("engine");
    let speech = Arc::new(aca_speech::Speech::new(parts, aca_speech::speech::Waits::default()));
    // (ACA_TEST_DEVICE=cpu: while a game has the graphics card)
    if let Ok(d) = std::env::var("ACA_TEST_DEVICE") {
        aca_speech_api::SpeechEngine::set_config(speech.as_ref(), json!({ "device": d }));
    }
    let net = internet();
    let data = scratch(name);
    let set = std::fs::read_to_string(data.join("settings.json")).expect("settings").replace("\"recordService\":false", "\"recordService\":true");
    std::fs::write(data.join("settings.json"), set).expect("settings");
    let mut o = options(&data, &net, SpeechChoice::Given(speech));
    o.tunnel = true;
    let b = start(o);
    b.server.set_parts(aca_server::Parts { tunnel: Arc::new(Open), ..Default::default() });
    let ev = events(b.ports.port);
    assert!(ev.wait("speech", 180.0, |s| s["state"] == json!("ready")).is_some(), "never ready: {:?}", ev.all("speech").last());
    Run { port: b.ports.tunnel_port.expect("the tunnel's port"), b, ev, data }
}
fn finals(ev: &Events) -> Vec<Value> {
    ev.all("transcript").into_iter().filter(|t| t["final"] == json!(true)).collect()
}
fn wall() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// 80 s over a bad network: pieces late, pieces lost, a connection that breaks. The sentences come, each at the time it was
/// said, and the engine takes the phone for a microphone that works.
#[test]
fn a_phones_sound_over_a_bad_network() {
    let Some(mut pcm) = church() else { return };
    // (a phone goes on when nobody speaks)
    pcm.resize(pcm.len() + 4 * 16_000, 0);
    let r = program("mic");
    let mut p = Phone::open(r.port);
    assert!(r.ev.wait("speech", 5.0, |s| s["listening"] == json!(true) && s["input"]["kind"] == json!("phone")).is_some(), "{:?}", r.ev.all("speech").last());
    let rough = std::env::var_os("ACA_MIC_STEADY").is_none();
    let (t0, began) = (Instant::now(), wall());
    for (i, x) in pcm.chunks(1600).enumerate() {
        while t0.elapsed().as_secs_f64() < 0.1 * (i + 1) as f64 {
            std::thread::sleep(Duration::from_millis(2));
        }
        let s = i as f64 / 10.0;
        // half a second, and three seconds, that never come; 0.8 s and 2.5 s that come late
        if rough && ((25.0..25.5).contains(&s) || (60.0..63.0).contains(&s)) {
            p.w.write(x, 0.0);
            continue;
        }
        let late = rough && ((15.0..15.8).contains(&s) || (35.0..37.5).contains(&s));
        // the connection breaks, and is there again 1.5 s later: on from where it was cut off
        if rough && s == 50.0 {
            drop(std::mem::replace(&mut p.ws, connect_later(r.port)));
        }
        p.say(x, !late);
    }
    std::thread::sleep(Duration::from_secs(1));
    let said = finals(&r.ev);
    let secs = |v: &Value| v.as_f64().unwrap_or(-99.0);
    for f in &said {
        eprintln!("{:6.2} s (in the recording {}): {} [{} s, {} ms]", secs(&f["start"]) - began, f["at"], f["text"], f["dur"], f["ms"]);
    }
    let log = log_text(&r.data);
    assert!(said.len() >= 7 && !log.contains("reopening") && !log.contains("piling up"), "{} sentences\n{log}", said.len());
    // the engine's clock and the recording's are the phone's: each sentence at its own time, in both
    for f in &said {
        let (at, rec) = (secs(&f["start"]) - began, secs(&f["at"]));
        assert!((at - rec).abs() < 0.35, "said at {at}, in the recording at {rec}: {}", f["text"]);
    }
    let words: usize = said.iter().map(|f| f["text"].as_str().unwrap_or("").split(' ').count()).sum();
    assert!(words >= 75, "{words} words");
    // Stop: listening ends with it, and the recording holds the whole time
    p.ws.send(Message::text("stop")).expect("sent");
    let done = r.ev.wait("speech", 5.0, |s| s["listening"] == json!(false) && s["input"]["kind"] == json!("mic"));
    assert!(done.is_some(), "{:?}", r.ev.all("speech").last());
    std::thread::sleep(Duration::from_millis(500));
    let (log, whole) = (log_text(&r.data), t0.elapsed().as_secs_f64());
    let kept: f64 = log.lines().find(|l| l.contains("stopped 20")).and_then(|l| l.rsplit('(').next()?.trim_end_matches(" s)").parse().ok()).unwrap_or(0.0);
    assert!((79.5..whole).contains(&kept), "{kept} s recorded of {whole}");
    r.b.stop();
}
fn connect_later(port: u16) -> WebSocket<TcpStream> {
    std::thread::sleep(Duration::from_millis(1500));
    connect(port).0
}

/// For trying the page itself (web/mic.html) in a browser on this computer, or on another over ssh: the program for
/// `ACA_MIC_SECS` seconds with the tunnel's server on `ACA_MIC_PORT` (http://localhost:<port>/mic#mic-code), then what it heard.
#[test]
#[ignore = "waits for a browser"]
fn serves_the_page() {
    let secs: f64 = std::env::var("ACA_MIC_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(120.0);
    let r = program("mic-page");
    if std::env::var_os("ACA_MIC_AR").is_some() {
        post(r.b.ports.port, "/api/settings", &json!({ "uiLang": "ar" }));
    }
    // (the port asked for passed on to the free one the server has)
    let l = std::net::TcpListener::bind(("127.0.0.1", std::env::var("ACA_MIC_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(0))).expect("the port");
    println!("http://localhost:{}/mic#mic-code (the program: {})", l.local_addr().expect("port").port(), r.b.ports.port);
    let bytes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (to, n) = (r.port, bytes.clone());
    std::thread::spawn(move || {
        for mut a in l.incoming().flatten() {
            let (mut b, n) = (TcpStream::connect(("127.0.0.1", to)).expect("the server"), n.clone());
            let (mut a2, mut b2) = (a.try_clone().expect("clone"), b.try_clone().expect("clone"));
            std::thread::spawn(move || {
                let mut buf = [0u8; 16384];
                while let Ok(k) = std::io::Read::read(&mut a, &mut buf) {
                    n.fetch_add(k, std::sync::atomic::Ordering::Relaxed);
                    if k == 0 || std::io::Write::write_all(&mut b, &buf[..k]).is_err() {
                        break;
                    }
                }
                let _ = b.shutdown(std::net::Shutdown::Both);
            });
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut b2, &mut a2);
                let _ = a2.shutdown(std::net::Shutdown::Both);
            });
        }
    });
    std::thread::sleep(Duration::from_secs_f64(secs));
    for f in finals(&r.ev) {
        println!("{:.2} {}: {} [{} s, {} ms]", f["start"].as_f64().unwrap_or(0.0), f["at"], f["text"], f["dur"], f["ms"]);
    }
    let log = log_text(&r.data);
    log.lines().filter(|l| ["phone", "record", "sound in"].iter().any(|w| l.contains(w))).for_each(|l| println!("{l}"));
    println!("{} bytes came from the page", bytes.load(std::sync::atomic::Ordering::Relaxed));
    r.b.stop();
}

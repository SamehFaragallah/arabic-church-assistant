//! A phone as the microphone (src/mic.rs): its page and its one connection through the tunnel's own server, with the code
//! from its QR code; one phone at a time; the input and listening while it is there and after it.
mod common;
use aca_server::mic_sound::Writer;
use aca_speech_api::{SpeechEngine, SpeechEvent};
use common::*;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

/// The tunnel, open for the microphone only
struct Open;
impl aca_server::Tunnel for Open {
    fn mic(&self) -> Value {
        json!({ "state": "on", "message": "", "url": "https://quiet-river.trycloudflare.com/mic#mic-code" })
    }
    fn is_mic_code(&self, code: &str) -> bool {
        code == "mic-code"
    }
    fn is_pictures_code(&self, code: &str) -> bool {
        code == "pictures-code"
    }
}
fn open(name: &str) -> (T, u16) {
    let t = start(name);
    t.s.set_parts(aca_server::Parts { tunnel: Arc::new(Open), ..Default::default() });
    let tp = t.tunnel.unwrap();
    (t, tp)
}

struct Phone {
    ws: WebSocket<TcpStream>,
    w: Writer,
}
impl Phone {
    /// A phone's page, and the first thing it is told
    fn open(port: u16, by: &str, page: &str) -> (Phone, Value) {
        let c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
        let (ws, _) = tungstenite::client(format!("ws://localhost/api/mic/live?c=mic-code&by={by}&page={page}"), c).unwrap();
        let mut p = Phone { ws, w: Writer::default() };
        let v = p.told();
        (p, v)
    }
    fn told(&mut self) -> Value {
        loop {
            match self.ws.read().unwrap() {
                Message::Text(t) => return serde_json::from_str(&t).unwrap(),
                Message::Close(_) => return Value::Null,
                _ => {}
            }
        }
    }
    /// what it is told until `key` is in it
    fn told_of(&mut self, key: &str) -> Value {
        loop {
            let v = self.told();
            assert!(!v.is_null(), "closed before {key}");
            if let Some(x) = v.get(key) {
                return x.clone();
            }
        }
    }
    /// 100 ms of sound, cut at this time of the phone's clock (ms)
    fn piece(&mut self, ms: f64) -> Vec<u8> {
        self.w.write(&[500; 1600], ms)
    }
    fn say(&mut self, ms: f64) {
        let b = self.piece(ms);
        self.ws.send(Message::binary(b)).unwrap();
    }
}
fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64() * 1000.0
}
fn until(mut f: impl FnMut() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(5) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}
fn input(t: &T) -> String {
    t.sp.input()["kind"].as_str().unwrap_or("").to_string()
}

#[test]
fn its_page_and_nothing_else() {
    let (t, tp) = open("mic-page");
    // for the console: the link; the address only on this PC
    let l = t.get("/api/mic/link").json();
    assert_eq!(l, json!({ "state": "on", "message": "", "url": "https://quiet-river.trycloudflare.com/mic#mic-code", "phone": false }));
    assert_eq!(t.post("/api/mic/link", &json!({ "action": "open" })).json()["state"], json!("on"));
    // the page, with no code; its call with the code only, and with no other's
    let page = http(tp, "GET", "/mic", b"", &[]);
    assert!(page.status == 200 && page.text().contains("data-ui=\"auto\">") && page.text().contains("/api/mic/"));
    assert_eq!(http(tp, "GET", "/api/mic/hello?c=mic-code&by=a", b"", &[]).json(), json!({ "ok": true, "busy": false }));
    for c in ["", "?c=", "?c=mic-cod", "?c=pictures-code"] {
        let r = http(tp, "GET", &format!("/api/mic/hello{c}"), b"", &[]);
        assert_eq!((r.status, r.json()["ended"].clone()), (403, json!(true)), "{c}");
    }
    assert_eq!(http(tp, "GET", "/api/pictures/hello?c=mic-code", b"", &[]).status, 403);
    for (m, p) in [("GET", "/remote"), ("GET", "/viewer"), ("POST", "/api/remote"), ("GET", "/api/mic/link"), ("POST", "/api/mic/link"), ("POST", "/api/speech/input"), ("GET", "/api/speech"), ("GET", "/mic.html")] {
        assert!([403, 404].contains(&http(tp, m, &format!("{p}?c=mic-code"), b"{}", &[]).status), "{m} {p}");
    }
    // the connection: refused without its code, elsewhere, or when it is no WebSocket; not there on this computer's own port
    let ask = |port: u16, path: &str, key: &str| {
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        c.write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n{key}\r\n").as_bytes()).unwrap();
        let mut b = [0u8; 200];
        let n = c.read(&mut b).unwrap_or(0);
        String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or("").to_string()
    };
    let key = "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n";
    for (path, key, want) in [("/api/mic/live?c=mic-code&by=a&page=1", key, "101"), ("/api/mic/live?c=pictures-code", key, "403"), ("/api/mic/live", key, "403"), ("/api/viewer?c=mic-code", key, "404"), ("/api/mic/live?c=mic-code", "", "400")] {
        assert_eq!(ask(tp, path, key), want, "{path}");
    }
    t.s.stop();
}

#[test]
fn a_phone_is_the_microphone() {
    let (t, tp) = open("mic");
    assert!(!t.sp.listening() && input(&t) != "phone");
    let (mut p, hello) = Phone::open(tp, "a", "1");
    assert_eq!(hello, json!({ "on": true, "next": null }));
    // the program listens to it at once
    assert_eq!((input(&t).as_str(), t.sp.listening()), ("phone", true));
    assert_eq!(t.get("/api/mic/link").json()["phone"], json!(true));
    let got = |n: usize| assert!(until(|| t.sp.phone.lock().unwrap().len() == n), "{}", t.sp.phone.lock().unwrap().len());
    let last = || t.sp.phone.lock().unwrap().last().map(|(x, late, lost)| (x.len(), (late * 10.0).round() / 10.0, *lost)).unwrap();
    // (its clock is wrong by a minute: only how late a piece is against the others counts)
    let clock = now() - 60_000.0;
    p.say(clock);
    got(1);
    assert_eq!(last(), (1600, 0.0, 0));
    assert!(t.sp.phone.lock().unwrap()[0].0[800..].iter().all(|x| (450..550).contains(x)));
    // its words and its state, as they are
    assert_eq!(p.told_of("state"), json!("listening"));
    t.sp.emit(SpeechEvent::Transcript(json!({ "text": "في البدء كان الكلمة", "final": false, "lang": "ar", "seg": 1 })));
    std::thread::sleep(Duration::from_millis(100));
    p.say(clock + 100.0);
    assert_eq!(p.told_of("said"), json!("في البدء كان الكلمة"));
    // held up for two seconds; three pieces that never come; one that is there twice
    p.say(clock + 200.0 - 2000.0);
    got(3);
    assert_eq!(last(), (1600, 1.9, 0));
    let twice = p.piece(clock + 300.0);
    p.piece(0.0);
    p.piece(0.0);
    p.ws.send(Message::binary(twice.clone())).unwrap();
    p.ws.send(Message::binary(twice)).unwrap();
    p.say(clock + 600.0);
    got(5);
    assert_eq!(last(), (1600, 0.0, 3200));
    // nothing but sound: anything else is passed over
    for m in [Message::text("{\"action\":\"clear\"}"), Message::text("start"), Message::binary(vec![1, 2, 3]), Message::binary(vec![255; 40_000])] {
        p.ws.send(m).unwrap();
    }
    p.say(clock + 700.0);
    got(6);
    // its phone mutes it, with its screen off: the consoles are told at once, and when it gives sound again
    let mut sse = Sse::open(t.port);
    sse.wait("settings", |_| true);
    for (m, off) in [(true, true), (true, true), (false, false)] {
        p.ws.send(Message::text(json!({ "muted": m, "off": off }).to_string())).unwrap();
    }
    sse.wait("mic", |v| v["muted"] == json!(false));
    let said: Vec<Value> = sse.events().into_iter().filter(|e| e.0 == "mic").map(|e| e.1).collect();
    assert_eq!(said, [json!({ "phone": true, "muted": true, "off": true }), json!({ "phone": true, "muted": false, "off": false })]);
    // (nothing new to say for two seconds: a word all the same, by which its page knows that its sound arrives)
    std::thread::sleep(Duration::from_millis(2100));
    p.say(clock + 800.0);
    got(7);
    assert_eq!(p.told_of("here"), json!(true));
    // the connection breaks and comes back: from where the sound was cut off, and nobody else's meanwhile
    drop(p.ws);
    let (_, v) = Phone::open(tp, "b", "1");
    assert_eq!(v, json!({ "busy": true }));
    assert_eq!(http(tp, "GET", "/api/mic/hello?c=mic-code&by=b", b"", &[]).json()["busy"], json!(true));
    let (q, v) = Phone::open(tp, "a", "1");
    assert_eq!(v, json!({ "on": true, "next": 1600 * 9 }));
    // its page opened again: its sound is counted from the beginning
    let (mut r, v) = Phone::open(tp, "a", "2");
    assert_eq!(v, json!({ "on": true, "next": null }));
    drop(q);
    let t1 = Instant::now();
    r.say(clock + 900.0);
    got(8);
    // (between the two nothing was heard)
    let lost = last().2 as f64 / 16_000.0;
    assert!(lost > 0.0 && lost < t1.elapsed().as_secs_f64() + 3.0, "{lost}");
    // Stop: the computer's own microphone again, and listening ends as the phone began it
    r.ws.send(Message::text("stop")).unwrap();
    assert!(until(|| input(&t) == "mic" && !t.sp.listening()));
    let (mut b, v) = Phone::open(tp, "b", "1");
    assert_eq!((v["on"].clone(), input(&t).as_str()), (json!(true), "phone"));
    // another input is chosen on the computer: the phone is told, and listening goes on
    t.post("/api/speech/input", &json!({ "kind": "loopback", "name": "" }));
    assert_eq!((input(&t).as_str(), t.sp.listening()), ("loopback", true));
    b.say(clock);
    assert_eq!(b.told_of("off"), json!(true));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(t.sp.phone.lock().unwrap().len(), 8);
    // a message that is far too large ends its connection
    let (mut c, _) = Phone::open(tp, "c", "1");
    let _ = c.ws.send(Message::binary(vec![0; 300_000]));
    assert!(until(|| !matches!(c.ws.read(), Ok(Message::Text(_) | Message::Binary(_)))));
    // the program closes: the phone that speaks is told
    let (mut d, v) = Phone::open(tp, "c", "2");
    assert_eq!(v["on"], json!(true));
    d.say(clock);
    let s = t.s.clone();
    let closing = std::thread::spawn(move || s.stop());
    while !closing.is_finished() {
        let b = d.piece(clock);
        let _ = d.ws.send(Message::binary(b));
        std::thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(d.told_of("closed"), json!(true));
}

/// Gone without a word: the computer's own microphone after 10 seconds, or, without one, still the phone; and another phone
/// may take over.
#[test]
fn a_phone_that_is_gone() {
    let ((t, tp), (u, up)) = (open("mic-gone"), open("mic-gone-none"));
    u.sp.no_mic.store(true, Ordering::SeqCst);
    let (mut p, _) = Phone::open(tp, "a", "1");
    let (mut q, _) = Phone::open(up, "a", "1");
    p.say(now());
    q.say(now());
    assert!(until(|| t.sp.phone.lock().unwrap().len() == 1 && u.sp.phone.lock().unwrap().len() == 1));
    let t0 = Instant::now();
    drop(q);
    // (the first one's connection stays, and nothing comes over it)
    while t0.elapsed() < Duration::from_secs(9) {
        assert_eq!((input(&t).as_str(), input(&u).as_str()), ("phone", "phone"));
        assert_eq!(Phone::open(tp, "b", "1").1, json!({ "busy": true }));
        std::thread::sleep(Duration::from_millis(500));
    }
    assert!(until(|| input(&t) == "mic"), "its own microphone again");
    assert!(t.sp.listening() && input(&u) == "phone");
    let mut s = Sse::open(t.port);
    s.wait("notice", |n| n["key"] == json!("phoneGone") && n["clear"] != json!(true));
    // it speaks again (it was in a call): its connection ends, and its page opens another by itself. It is listened to again, from
    // where it stopped
    p.say(now());
    let told: Vec<Value> = std::iter::from_fn(|| Some(p.told()).filter(|v| !v.is_null())).collect();
    assert!(told.iter().all(|v| v.get("off").is_none()) && t.sp.phone.lock().unwrap().len() == 1, "{told:?}");
    let (mut p, v) = Phone::open(tp, "a", "1");
    assert_eq!((v, input(&t).as_str()), (json!({ "on": true, "next": 1600 }), "phone"));
    s.wait("notice", |n| n["key"] == json!("phoneGone") && n["clear"] == json!(true));
    p.say(now());
    // where there is no other microphone: another phone
    let (mut b, v) = Phone::open(up, "b", "1");
    assert_eq!(v["on"], json!(true));
    b.say(now());
    assert!(until(|| u.sp.phone.lock().unwrap().len() == 2));
    let lost = u.sp.phone.lock().unwrap()[1].2 as f64 / 16_000.0;
    assert!((lost - t0.elapsed().as_secs_f64()).abs() < 0.5, "{lost} s of silence between them");
    t.s.stop();
    u.s.stop();
}

//! The server on 127.0.0.1 with a free port, a scratch data folder and a stand-in speech engine: settings, live events,
//! the screen, history, the plan, Bibles, the phone remote and the viewer, pictures, pages, the words on the screen.
mod common;
use aca_speech_api::{SpeechEngine, SpeechEvent};
use common::*;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

fn keys(v: &Value) -> Vec<String> {
    v.as_object().unwrap().keys().cloned().collect()
}

#[test]
fn settings_file_and_pages() {
    let t = start("settings");
    // the file: every setting in the old order, then the keys; written as JSON.stringify(s, null, 2)
    let txt = std::fs::read_to_string(t.data.join("settings.json")).unwrap();
    assert!(txt.starts_with("{\n  \"listenLang\": \"ar\",\n  \"inputKind\": \"mic\","), "{txt}");
    assert!(txt.ends_with("  \"settingsVersion\": 5,\n  \"esvKey\": \"\",\n  \"apiBibleKey\": \"\",\n  \"sonioxKey\": \"\"\n}\n"));
    assert!(txt.contains("\"cardOnly\": [],") && txt.contains("\"textSize\": 1,") && txt.contains("\"pause\": 0.5,"));
    let pin = t.pin();
    assert!(pin.len() == 4 && pin.chars().all(|c| c.is_ascii_digit()));
    // what a page sees: never the PIN or a key
    let s = t.get("/api/settings").json();
    assert!(s.get("remotePin").is_none() && s.get("sonioxKey").is_none());
    assert_eq!(s["sonioxKeySet"], json!(false));
    let mut sse = Sse::open(t.port);
    sse.wait("settings", |_| true);
    // cleaned as before
    let r = t.post("/api/settings", &json!({ "textSize": "5", "font": "bad", "autoShow": 0, "cardOnly": [" a ", "", 3], "speechProvider": "soniox", "x": 1 })).json();
    assert_eq!((r["textSize"].clone(), r["font"].clone(), r["autoShow"].clone()), (json!(2), json!("naskh"), json!(false)));
    assert_eq!(r["cardOnly"], json!(["a", "3"]));
    assert_eq!(r["listenLang"], json!("auto"), "Soniox chosen: Arabic and English");
    assert!(r.get("x").is_none());
    sse.wait("settings", |s| s["textSize"] == json!(2));
    // a key: kept in the file, its last 4 characters shown, never the key
    let r = t.post("/api/english/keys", &json!({ "sonioxKey": "Bearer abcd efgh1234" })).json();
    assert_eq!((r["sonioxKeySet"].clone(), r["sonioxKeyHint"].clone()), (json!(true), json!("1234")));
    let file: Value = serde_json::from_str(&std::fs::read_to_string(t.data.join("settings.json")).unwrap()).unwrap();
    assert_eq!(file["sonioxKey"], json!("abcdefgh1234"));
    assert_eq!(keys(&file).last().unwrap(), "sonioxKey");
    assert_eq!(t.sp.keys.lock().unwrap().last().unwrap(), "abcdefgh1234", "the engine has the key");
    assert!(!sse.raw().contains("abcdefgh1234") && !sse.raw().contains(&pin));
    assert_eq!(t.get("/api/remote/pin").json()["pin"], json!(pin));
    // settings.json changed by hand: used within a few seconds
    let txt = std::fs::read_to_string(t.data.join("settings.json")).unwrap().replace("\"textSize\": 2", "\"textSize\": 1.5");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    std::fs::write(t.data.join("settings.json"), txt).unwrap();
    sse.wait("settings", |s| s["textSize"] == json!(1.5));
    t.s.stop();
}

#[test]
fn settings_repaired_and_migrated() {
    let d = scratch("repair");
    // curly quotes, a missing comma, a comma too many; version 2 with a USB name
    std::fs::write(d.join("settings.json"), "{\n “textSize”: 1.2\n \"offlineDeviceName\": \"USB Mic (1a2b:3C4d)\",\n \"settingsVersion\": 2,\n \"remotePin\": \"12345\",}").unwrap();
    let t = start_in(d.clone(), false);
    assert!(d.join("settings.broken.json").exists());
    let s = t.s.settings();
    assert_eq!((s["textSize"].clone(), s["micName"].clone(), s["remotePin"].clone()), (json!(1.2), json!("USB Mic"), json!("12345")));
    assert_eq!((s["speechProvider"].clone(), s["recordService"].clone(), s["settingsVersion"].clone()), (json!("auto"), json!(true), json!(5)));
    t.s.stop();
}

#[test]
fn live_events_screen_history() {
    let t = start("screen");
    let mut a = Sse::open(t.port);
    let hello: Vec<String> = a.events().into_iter().map(|e| e.0).take(7).collect();
    assert_eq!(hello, ["settings", "screen", "hold", "speech", "devices", "videos", "plan"]);
    // a verse
    let verse = json!({ "ref": { "book": 43, "chapter": 3, "verse": 16, "verseEnd": null }, "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16",
        "verses": [{ "n": 16, "text": "لأَنَّهُ هكَذَا أَحَبَّ اللهُ الْعَالَمَ" }], "why": "auto-reference" });
    assert_eq!(t.post("/api/show", &verse).json(), json!({ "ok": true }));
    let sc = a.wait("screen", |s| s["type"] == "show");
    assert_eq!((sc["by"].clone(), sc["labelEn"].clone()), (json!("auto-reference"), json!("John 3:16")));
    assert_eq!(keys(&sc).last().unwrap(), "by");
    // a second page sees what is on the screen
    let mut b = Sse::open(t.port);
    assert_eq!(b.wait("screen", |_| true)["labelEn"], json!("John 3:16"));
    // a song, slide 1 then 2 (changed where it is), a message, a picture is refused when it is not there, clear, Back
    let song = json!({ "id": 77, "title": "Song", "slide": 0, "total": 3, "lines": ["one", "two"], "next": ["three"], "all": ["one ×2", "two", "three"] });
    assert_eq!(t.post("/api/lyrics/show", &song).status, 200);
    let mut s2 = song.clone();
    s2["slide"] = json!(1);
    t.post("/api/lyrics/show", &s2);
    assert_eq!(a.wait("screen", |s| s["type"] == "lyrics" && s["song"]["slide"] == 1)["song"]["total"], json!(3));
    assert_eq!(t.post("/api/image", &json!({ "name": "none.png" })).status, 404);
    t.post("/api/message", &json!({ "title": "Welcome", "text": "Line" }));
    t.post("/api/clear", &json!({}));
    assert_eq!(t.post("/api/back", &json!({})).json()["ok"], json!(true));
    assert_eq!(t.get("/api/state").json()["type"], json!("message"));
    t.post("/api/hold", &json!({ "on": true }));
    a.wait("hold", |h| h["on"] == true);
    // the speech engine's events, passed on in the old shape, and into the history and the phone's Live view
    t.sp.emit(SpeechEvent::Transcript(json!({ "text": "قال يسوع", "final": true, "lang": "ar", "seg": 3, "start": 12.5, "dur": 2.1, "ms": 300, "rec": "r.ogg", "at": 61 })));
    assert_eq!(a.wait("transcript", |_| true)["seg"], json!(3));
    t.sp.emit(SpeechEvent::Level(json!({ "db": -20, "speech": 0.9 })));
    assert_eq!(a.wait("level", |_| true)["db"], json!(-20));
    t.sp.emit(SpeechEvent::Log("hello".into()));
    assert_eq!(a.wait("speech-log", |_| true), json!(["hello"]));
    // history lines as before
    let h = history(&t);
    let ty: Vec<&str> = h.iter().map(|l| l["type"].as_str().unwrap()).collect();
    assert_eq!(ty, ["start", "shown", "song", "message", "clear", "message", "hold-on", "heard"], "{h:?}");
    assert_eq!(keys(&h[1]), ["t", "type", "label", "labelEn", "ref", "why"]);
    assert_eq!(h[2]["slide"], json!(0));
    assert_eq!(h[5]["why"], json!("back"));
    assert_eq!(keys(&h[7]), ["t", "type", "text", "lang", "start", "dur", "ms", "rec", "at"]);
    let days = t.get("/api/history").json();
    assert_eq!(days["days"][0]["shown"], json!(1));
    let day = days["today"].as_str().unwrap().to_string();
    assert_eq!(t.get(&format!("/api/history/day?d={day}")).json()["rows"].as_array().unwrap().len(), 8);
    let ex = t.get(&format!("/api/history/export?d={day}"));
    assert!(ex.text().starts_with("\u{FEFF}Arabic Church Assistant — service of") && ex.text().contains("John 3:16  يوحنا") && ex.text().contains(", r.ogg at 1:01] قال يسوع"));
    t.s.stop();
}

#[test]
fn plan_bibles_and_phrases() {
    let t = start("plan");
    let mut a = Sse::open(t.port);
    let p = t.post("/api/plan", &json!({ "items": [{ "label": "x", "book": "43", "chapter": 3.7, "verse": 16, "verseEnd": 0 }, { "kind": "video", "id": "abc", "title": "T" }] })).json();
    assert_eq!(p["items"][0], json!({ "text": "", "label": "x", "labelEn": "", "book": 43, "chapter": 3, "verse": 16, "verseEnd": null, "kind": "verse", "id": "", "title": "" }));
    assert!(std::fs::read_to_string(t.data.join("plan.json")).unwrap().starts_with("{\n \"items\": [\n  {\n   \"text\": \"\","));
    assert_eq!(a.wait("plan", |p| p["items"].as_array().is_some_and(|i| i.len() == 2))["items"][1]["kind"], json!("video"));
    // the Bibles that come with the app
    let ar = t.get("/api/bible/ar");
    assert_eq!((ar.status, ar.header("X-Bible-Edition")), (200, "ar_vandyke.json".to_string()));
    assert!(ar.header("Content-Type").starts_with("application/json"));
    assert_eq!(t.get("/api/bible/en?v=web").header("X-Bible-Edition"), "en_web.json");
    let st = t.get("/api/status").json();
    assert_eq!((st["bibles"]["ar"].clone(), st["english"]["asv"].clone()), (json!("full"), json!(true)));
    // set prayers: the built-in list; a verse typed by hand is checked
    assert_eq!(t.get("/api/phrases").json()["phrases"].as_array().unwrap().len(), 8);
    let bad = t.post("/api/phrases", &json!({ "phrases": [{ "text": "x", "action": "card", "ref": "nothing 99" }] }));
    assert_eq!(bad.status, 400);
    let ok = t.post("/api/phrases", &json!({ "phrases": [{ "text": "قدوس", "action": "show", "ref": "يوحنا ٣: ١٦" }, { "text": "y", "action": "ignore", "ref": "z" }] })).json();
    assert_eq!(ok["custom"], json!(true));
    assert_eq!(ok["phrases"][1], json!({ "text": "y", "action": "ignore", "off": false }));
    t.s.stop();
}

#[test]
fn phone_remote_and_viewer() {
    let t = start("remote");
    let mut a = Sse::open(t.port);
    assert_eq!(t.post("/api/remote", &json!({ "pin": "0", "action": "state" })).status, 403);
    let st = t.remote(json!({ "action": "state" })).json();
    for k in ["ok", "screen", "video", "planItems", "plan", "listening", "speech", "engine", "hold", "canBack", "found", "foundSeq"] {
        assert!(st.get(k).is_some(), "{k}");
    }
    t.remote(json!({ "action": "message", "title": "T", "text": "a\nb" }));
    assert_eq!(t.remote(json!({ "action": "screen-text" })).json()["screenText"]["lines"], json!(["a", "b"]));
    assert_eq!(t.remote(json!({ "action": "back" })).json()["message"], json!("Back to what was on screen before."));
    t.remote(json!({ "action": "hold-on" }));
    assert!(t.s.hold());
    t.remote(json!({ "action": "listen-on" }));
    assert!(t.sp.listening.load(Ordering::SeqCst));
    assert_eq!(a.wait("remote", |r| r["action"] == "listen-on")["action"], json!("listen-on"));
    t.remote(json!({ "action": "video", "video": { "action": "play", "id": "vid1", "title": "Hymn" } }));
    assert_eq!(t.remote(json!({ "action": "state" })).json()["video"]["id"], json!("vid1"));
    assert_eq!(t.remote(json!({ "action": "youtube", "q": "x" })).status, 502);
    assert_eq!(t.remote(json!({ "action": "videos" })).json()["videos"], json!([]));
    t.remote(json!({ "action": "plan-video", "id": "vid1", "title": "Hymn" }));
    let pv = t.remote(json!({ "action": "plan-verse", "book": 43, "chapter": "3", "verse": 16, "verseEnd": 17 })).json();
    assert_eq!(pv["message"], json!("Added to the plan: John 3:16-17"));
    assert_eq!(pv["plan"][1]["kind"], json!("verse"));
    assert!(pv["plan"][1]["text"].as_str().unwrap().starts_with("لأنه"));
    t.remote(json!({ "action": "unplan-video", "id": "vid1" }));
    assert_eq!(t.s.plan()["items"].as_array().unwrap().len(), 1);
    assert_eq!(t.remote(json!({ "action": "plan-go", "index": 0 })).json()["message"], json!("On screen: John 3:16-17"));
    assert_eq!(t.remote(json!({ "action": "slide", "index": 0 })).status, 400);
    assert_eq!(t.remote(json!({ "action": "show-song", "id": 5, "title": "S" })).json()["message"], json!("On screen: S"));
    let books = t.remote(json!({ "action": "books" })).json();
    assert_eq!(books["books"][42], json!({ "n": 43, "ar": "يوحنا", "en": "John", "ch": 21 }));
    assert_eq!(t.remote(json!({ "action": "chapter", "book": 43, "chapter": 3 })).json()["verses"].as_array().unwrap().len(), 36);
    assert_eq!(t.remote(json!({ "action": "show-ref", "book": 43, "chapter": 3, "verse": 99 })).status, 400);
    t.remote(json!({ "action": "show-ref", "book": 43, "chapter": 3, "verse": 16 }));
    assert_eq!(a.wait("remote", |r| r["action"] == "show-ref")["verseEnd"], Value::Null);
    assert_eq!(t.remote(json!({ "action": "translate", "texts": ["x"] })).status, 502);
    assert_eq!(t.remote(json!({ "action": "nothing" })).status, 400);
    // a typed command: the console answers it
    let s2 = t.s.clone();
    let port = t.port;
    std::thread::spawn(move || {
        let mut c = Sse::open(port);
        let v = c.wait("voice-command", |_| true);
        s2.voice_result(&json!({ "id": v["id"], "message": "Found it", "songs": [{ "id": "s1", "title": "Song" }] }));
    });
    std::thread::sleep(std::time::Duration::from_millis(300));
    let c = t.remote(json!({ "action": "command", "text": "John 3:16" })).json();
    assert_eq!((c["message"].clone(), c["songs"][0]["id"].clone()), (json!("Found it"), json!("s1")));
    // spoken: the engine writes it, nobody answers in 8 s
    *t.sp.heard.lock().unwrap() = String::new();
    let v = http(t.port, "POST", &format!("/api/remote/voice?pin={}", t.pin()), b"RIFF", &[("Content-Type", "audio/wav")]).json();
    assert_eq!(v["message"], json!("Didn't catch anything. Hold the button while you speak."));
    // the Live view
    t.sp.emit(SpeechEvent::Transcript(json!({ "text": "كلام", "final": true, "lang": "ar" })));
    a.wait("transcript", |_| true);
    let live = t.remote(json!({ "action": "live", "since": 0 })).json()["live"].clone();
    assert_eq!((live["lines"][0]["text"].clone(), live["lines"][0]["tr"].clone(), live["lines"][0]["trError"].clone()), (json!("كلام"), Value::Null, json!("")));
    // the viewer: no PIN, only follows along
    assert_eq!(t.post("/api/viewer", &json!({ "action": "clear" })).status, 403);
    let v = t.post("/api/viewer", &json!({ "action": "state" })).json();
    assert!(v.get("share").is_some() && v.get("plan").is_none());
    // the tunnel's own server: only with its code
    let tp = t.tunnel.unwrap();
    assert_eq!(http(tp, "POST", "/api/remote", json!({ "pin": t.pin(), "action": "state" }).to_string().as_bytes(), &[]).json()["expired"], json!(true));
    assert_eq!(http(tp, "GET", "/api/settings", b"", &[]).status, 404);
    assert!(http(tp, "GET", "/viewer", b"", &[]).text().contains("data-mode=\"viewer\""));
    t.s.stop();
}

#[test]
fn pictures_and_files() {
    let t = start_in(scratch("pictures"), true);
    let mut png = Vec::new();
    image::DynamicImage::new_rgb8(640, 320).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let up = http(t.port, "POST", "/api/images", &png, &[("X-File-Name", "My%20Pic%3F.png"), ("Content-Type", "image/png")]).json();
    assert_eq!(up["name"], json!("My Pic_.png"));
    assert_eq!(http(t.port, "POST", "/api/images", b"x", &[("X-File-Name", "a.txt")]).status, 400);
    let list = t.get("/api/images").json();
    assert_eq!(list["images"][0]["name"], json!("My Pic_.png"));
    let th = t.get(&format!("/api/remote/thumb?pin={}&name=My%20Pic_.png", t.pin()));
    assert_eq!((th.status, th.header("Content-Type")), (200, "image/jpeg".to_string()));
    assert_eq!(image::load_from_memory(&th.body).unwrap().width(), 320);
    assert_eq!(t.get("/api/remote/thumb?pin=1&name=My%20Pic_.png").status, 403);
    let f = t.get("/images/My%20Pic_.png");
    assert_eq!((f.status, f.header("Content-Type"), f.body.len()), (200, "image/png".to_string(), png.len()));
    let part = http(t.port, "GET", "/images/My%20Pic_.png", b"", &[("Range", "bytes=0-9")]);
    assert_eq!((part.status, part.body.len()), (206, 10));
    assert_eq!(t.post("/api/image", &json!({ "name": "My Pic_.png", "zoom": 20 })).status, 200);
    assert_eq!(t.get("/api/state").json()["image"]["zoom"], json!(8));
    assert_eq!(t.post("/api/images/remove", &json!({ "name": "My Pic_.png" })).json(), json!({ "ok": true }));
    assert_eq!(t.get("/api/state").json()["type"], json!("clear"));
    // pages and their files, as the old server sent them (the old console's own only where web-dev\ is: not in the repository)
    let dev = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web-dev").is_dir();
    for (p, ct) in [("/", "text/html; charset=utf-8"), ("/remote", "text/html; charset=utf-8"), ("/styles.css", "text/css; charset=utf-8"),
        ("/qr.js", "text/javascript; charset=utf-8"), ("/img/soniox-1.jpg", "image/jpeg"), ("/app.js", "text/javascript; charset=utf-8")]
    {
        if !dev && ["/", "/app.js"].contains(&p) {
            continue;
        }
        let r = t.get(p);
        assert_eq!((r.status, r.header("Content-Type")), (200, ct.to_string()), "{p}");
    }
    assert_eq!(t.get("/../Cargo.toml").status, 404);
    assert_eq!(t.get("/nothing.html").text(), "Not found");
    assert!(t.get("/viewer").text().contains("data-mode=\"viewer\" data-ui=\"auto\">"));
    t.post("/api/settings", &json!({ "uiLang": "ar" }));
    assert!(!dev || t.get("/").text().contains("lang=\"ar\" data-ui=\"ar\">"));
    // the phone remote's HTTPS port: the same server, a phone is not "this PC"
    let hp = t.https.expect("https");
    assert!(std::fs::read_to_string(t.data.join("remote-cert.pem")).unwrap().contains("BEGIN CERTIFICATE"));
    let r = https_get(hp, "/api/remote/pin");
    assert!(r.starts_with("HTTP/1.1 403"), "{r}");
    assert!(https_get(hp, "/api/settings").contains("\"textSize\""));
    t.s.stop();
}

/// A GET over TLS that trusts any certificate (a phone after its warning)
fn https_get(port: u16, path: &str) -> String {
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    #[derive(Debug)]
    struct Any;
    impl ServerCertVerifier for Any {
        fn verify_server_cert(&self, _: &CertificateDer, _: &[CertificateDer], _: &ServerName, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
            Ok(ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer, _: &rustls::DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }
        fn verify_tls13_signature(&self, _: &[u8], _: &CertificateDer, _: &rustls::DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }
        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
            #[allow(deprecated)]
            rustls::crypto::ring::default_provider().signature_verification_algorithms.supported_schemes()
        }
    }
    use std::io::{Read, Write};
    #[allow(deprecated)]
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().unwrap()
        .dangerous().with_custom_certificate_verifier(std::sync::Arc::new(Any)).with_no_client_auth();
    let conn = rustls::ClientConnection::new(std::sync::Arc::new(cfg), ServerName::try_from("localhost").unwrap()).unwrap();
    let sock = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    sock.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
    let mut tls = rustls::StreamOwned::new(conn, sock);
    tls.write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = tls.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

#[test]
fn words_on_the_screen() {
    let t = start("phrases");
    // a verse: its words and the five after it (the Arabic Bible), in pieces of 12 words, without tashkeel
    t.post("/api/show", &json!({ "ref": { "book": 43, "chapter": 3, "verse": 16 }, "verses": [{ "n": 16, "text": "لأَنَّهُ هكَذَا أَحَبَّ اللهُ الْعَالَمَ حَتَّى بَذَلَ ابْنَهُ الْوَحِيدَ، لِكَيْ لاَ يَهْلِكَ كُلُّ مَنْ يُؤْمِنُ بِهِ، بَلْ تَكُونُ لَهُ الْحَيَاةُ الأَبَدِيَّةُ" }] }));
    let (songs, verses) = t.sp.last_phrases();
    assert!(songs.is_empty());
    assert_eq!(verses[0], "لأنه هكذا أحب الله العالم حتى بذل ابنه الوحيد، لكي لا يهلك");
    assert!(verses.iter().all(|p| p.split(' ').count() <= 12) && verses.len() > 8);
    let n = verses.len();
    // a song with all its lines: the song's lines too (without ×2), the verses stay (10 minutes)
    t.post("/api/lyrics/show", &json!({ "id": "s9", "title": "S", "slide": 0, "total": 2, "lines": ["a"], "all": ["first line ×2", "second line", "first line"] }));
    let (songs, verses) = t.sp.last_phrases();
    assert_eq!(songs, ["first line", "second line"]);
    assert_eq!(verses.len(), n);
    // turned off: nothing
    t.post("/api/settings", &json!({ "speechPhrases": false }));
    assert_eq!(t.sp.last_phrases(), (vec![], vec![]));
    // the engine's settings: the model on this computer, Soniox with its hints when chosen
    assert_eq!(t.sp.config()["provider"], json!("local"));
    t.post("/api/settings", &json!({ "speechProvider": "soniox" }));
    let c = t.sp.config();
    assert_eq!(c["provider"], json!("soniox"));
    assert!(c["keyterms"].as_array().unwrap().iter().any(|k| k == "ترنيمة"));
    t.s.stop();
}

/// Many connect in the same moment and stay connected, as a console and its phones do when a service begins: each gets its
/// answer. (24 Dec 2026, seen on a slow Mac: a console's request had no answer for ten minutes. tiny_http wakes a waiting
/// thread for a new connection; one more that came before that thread was up was counted on it as well, and waited until some
/// other connection ended: vendor/tiny_http.)
#[test]
fn many_at_the_same_moment() {
    use std::io::{Read, Write};
    let t = start("many");
    for round in 0..40 {
        // (more of them each time than there are threads left waiting from the time before)
        let n = 5 + round;
        let all = std::sync::Arc::new(std::sync::Barrier::new(n));
        let asked: Vec<_> = (0..n)
            .map(|_| {
                let (all, port) = (all.clone(), t.port);
                std::thread::spawn(move || {
                    all.wait();
                    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connected");
                    s.set_read_timeout(Some(std::time::Duration::from_secs(8))).expect("a limit");
                    s.write_all(b"GET /api/links HTTP/1.1\r\nHost: localhost\r\n\r\n").expect("asked");
                    let mut b = [0u8; 15];
                    let ok = s.read_exact(&mut b).is_ok() && &b == b"HTTP/1.1 200 OK";
                    (s, ok)
                })
            })
            .collect();
        let kept: Vec<_> = asked.into_iter().map(|h| h.join().expect("its thread")).collect();
        let none = kept.iter().filter(|k| !k.1).count();
        assert_eq!(none, 0, "round {round}: {none} of {n} had no answer");
    }
    t.s.stop();
}

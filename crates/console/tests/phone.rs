//! A phone as the microphone: the dialog with its page's QR code, from "Listen to" and by itself on a computer without a
//! microphone; what it says while the link is made, without internet, and once a phone is there; and how it looks
//! (crates/console/tests/shots/phone-<what>-<en|ar>.png).
mod common;
#[path = "../../settings/tests/common/fits.rs"]
mod fits;
#[path = "../../ui/tests/common/window.rs"]
mod window;
use aca_console::*;
use common::*;
use iced::keyboard::{Key, Modifiers, key::Named};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const URL: &str = "https://quietest-rivers-nearby-mountainside.trycloudflare.com/mic#abcdefghijklmnop";

fn stand_with(link: Value) -> (Stand, Arc<Mutex<Value>>) {
    let l = Arc::new(Mutex::new(link));
    let l2 = l.clone();
    (stand(Arc::new(move |_, url, _| (url == "/api/mic/link").then(|| Answer::Json(200, l2.lock().unwrap().clone())))), l)
}
fn link(state: &str, message: &str, url: &str, phone: bool) -> Value {
    json!({ "state": state, "message": message, "url": url, "phone": phone })
}
fn p(c: &Console) -> Value {
    c.probe()["phone"].clone()
}
fn devices(c: &mut Console, mics: Value) {
    event(c, "devices", json!({ "mics": mics, "speakers": [{ "name": "Speakers", "default": true }], "loopback": true, "os": "win32", "error": "" }));
}
fn speech(c: &mut Console, kind: &str) {
    event(c, "speech", json!({ "state": "ready", "listening": false, "device": "cpu", "input": { "kind": kind, "name": "" } }));
}

#[test]
fn from_listen_to() {
    let (st, l) = stand_with(link("starting", "", "", false));
    let mut c = console(&st);
    speech(&mut c, "mic");
    devices(&mut c, json!([{ "name": "USB Mic", "default": true }]));
    assert_eq!(p(&c)["open"], Value::Null, "there is a microphone");
    assert_eq!(c.probe()["inputs"], json!(["mic:", "mic:USB Mic", "-", "loop:", "phone", "file"]));
    act(&mut c, Message::Frame(FrameMsg::Input("phone".into())));
    assert_eq!(st.posts("/api/mic/link"), vec![json!({ "action": "open" })]);
    assert_eq!(p(&c), json!({ "open": false, "here": false, "state": "starting", "url": "" }));
    // (nothing is chosen yet: the program listens to the phone once it speaks)
    assert_eq!((st.posts("/api/speech/input").len(), c.probe()["input"].clone()), (0, json!("mic:")));
    // the tunnel is there
    *l.lock().unwrap() = link("on", "", URL, false);
    event(&mut c, "tunnel", json!({ "state": "on", "message": "" }));
    assert_eq!((p(&c)["state"].clone(), p(&c)["url"].clone()), (json!("on"), json!(URL)));
    // no key does anything behind it, and a device plugged in changes nothing
    act(&mut c, Message::Key(Key::Character("h".into()), Modifiers::default(), false));
    devices(&mut c, json!([{ "name": "USB Mic", "default": true }, { "name": "Another" }]));
    assert!(st.posts("/api/hold").is_empty() && p(&c)["open"] == json!(false));
    // the phone: said, then it closes by itself
    event(&mut c, "mic", json!({ "phone": true }));
    speech(&mut c, "phone");
    assert_eq!(p(&c)["here"], json!(true));
    assert_eq!(c.probe()["input"], json!("phone"));
    timers(&mut c);
    assert_eq!(p(&c)["open"], Value::Null);
    // opened again while a phone is there (for another one): it stays; Esc closes it
    *l.lock().unwrap() = link("on", "", URL, true);
    act(&mut c, Message::Frame(FrameMsg::Input("phone".into())));
    timers(&mut c);
    assert_eq!(p(&c)["open"], json!(false));
    act(&mut c, Message::Key(Key::Named(Named::Escape), Modifiers::default(), false));
    assert_eq!(p(&c)["open"], Value::Null);
    let asked = st.gets("/api/mic/link").len();
    event(&mut c, "tunnel", json!({ "state": "on", "message": "" }));
    assert_eq!(st.gets("/api/mic/link").len(), asked, "closed: not asked for");
    // no sound from it: the banner has the code again
    let silent = |k: &str| json!({ "state": "listening", "listening": true, "input": { "kind": k }, "inputState": { "kind": k, "name": "A phone's microphone", "ok": true, "silent": true } });
    event(&mut c, "speech", silent("phone"));
    assert!(c.banner_text().unwrap().starts_with("No sound is coming from the phone."));
    event(&mut c, "speech", silent("mic"));
    assert!(c.banner_text().unwrap().contains("sound desk"));
    // the phone itself says that it is muted: at once, and why; what the engine says of it later changes nothing
    event(&mut c, "speech", json!({ "state": "listening", "listening": true, "input": { "kind": "phone" }, "inputState": { "kind": "phone", "ok": true, "silent": false } }));
    event(&mut c, "mic", json!({ "phone": true, "muted": true, "off": true }));
    event(&mut c, "speech", silent("phone"));
    assert!(c.banner_text().unwrap().starts_with("The phone's screen is off, and its microphone with it."), "{:?}", c.banner_text());
    event(&mut c, "mic", json!({ "phone": true, "muted": true, "off": false }));
    assert!(c.banner_text().unwrap().starts_with("The phone's microphone gives no sound."));
    event(&mut c, "mic", json!({ "phone": true, "muted": false, "off": false }));
    assert_eq!((c.banner_text(), p(&c)["open"].clone()), (None, Value::Null));
}

#[test]
fn a_computer_without_a_microphone() {
    let (st, _) = stand_with(link("on", "", URL, false));
    let mut c = console(&st);
    let seen = |c: &mut Console, on: bool| event(c, "settings", json!({ "welcomeSeen": on, "inputKind": "mic" }));
    // before the list was read, and while the welcome is up: nothing
    seen(&mut c, true);
    speech(&mut c, "mic");
    event(&mut c, "devices", json!({ "mics": [], "speakers": [] }));
    assert_eq!(p(&c)["open"], Value::Null);
    event(&mut c, "devices", json!({ "mics": [], "speakers": [], "os": "win32", "error": "the list could not be read" }));
    assert_eq!(p(&c)["open"], Value::Null);
    seen(&mut c, false);
    devices(&mut c, json!([]));
    assert_eq!(p(&c)["open"], Value::Null);
    // the welcome was read: it opens
    seen(&mut c, true);
    assert_eq!((p(&c)["open"].clone(), p(&c)["url"].clone()), (json!(true), json!(URL)));
    // a microphone is plugged in: it closes; and taken out: it is there again
    devices(&mut c, json!([{ "name": "USB Mic", "default": true }]));
    assert_eq!(p(&c)["open"], Value::Null);
    devices(&mut c, json!([]));
    assert_eq!(p(&c)["open"], json!(true));
    // a phone: it closes, and stays closed while the phone is the input
    event(&mut c, "mic", json!({ "phone": true }));
    speech(&mut c, "phone");
    timers(&mut c);
    devices(&mut c, json!([]));
    assert_eq!(p(&c)["open"], Value::Null);
    // "Not now": not by itself again
    event(&mut c, "mic", json!({ "phone": false }));
    speech(&mut c, "mic");
    assert_eq!(p(&c)["open"], json!(true));
    act(&mut c, Message::Phone(PhoneMsg::Close));
    speech(&mut c, "mic");
    devices(&mut c, json!([]));
    assert_eq!(p(&c)["open"], Value::Null);
    // … but when listening is turned on, with nothing to listen with
    act(&mut c, Message::Frame(FrameMsg::Listen));
    assert_eq!((p(&c)["open"].clone(), st.posts("/api/listening").len()), (json!(true), 1));
    // the computer's own sound instead; and where that is the choice, or a recording is tested, it does not open
    let mut c = console(&st);
    seen(&mut c, true);
    speech(&mut c, "mic");
    devices(&mut c, json!([]));
    assert_eq!(p(&c)["open"], json!(true));
    act(&mut c, Message::Phone(PhoneMsg::OwnSound));
    assert_eq!((p(&c)["open"].clone(), st.posts("/api/speech/input")), (Value::Null, vec![json!({ "kind": "loopback", "name": "" })]));
    for (input, setting) in [("loopback", "loopback"), ("file", "mic"), ("mic", "loopback")] {
        let mut c = console(&st);
        speech(&mut c, input);
        event(&mut c, "settings", json!({ "welcomeSeen": true, "inputKind": setting }));
        devices(&mut c, json!([]));
        assert_eq!(p(&c)["open"], Value::Null, "{input}, {setting}");
    }
}

#[test]
fn how_it_looks() {
    aca_ui::fonts::load().expect("fonts");
    let r = fits::renderer();
    for l in ["en", "ar"] {
        for (what, by_itself, state, message, url, here) in [
            ("starting", true, "starting", "Opening a temporary address on trycloudflare.com…", "", false),
            ("getting", true, "starting", "Getting cloudflared from Cloudflare (once, about 40 MB)…", "", false),
            ("slow", true, "starting", "Cloudflare is slow to open new links right now. It can take some minutes. The code comes by itself.", "", false),
            ("no-internet", true, "error", "x", "", false),
            ("waiting", true, "on", "", URL, false),
            ("here", true, "on", "", URL, true),
            ("menu", false, "on", "", URL, false),
        ] {
            let (st, _) = stand_with(link(state, message, url, false));
            let mut c = console(&st);
            event(&mut c, "settings", json!({ "uiLang": l, "welcomeSeen": true, "inputKind": "mic" }));
            speech(&mut c, "mic");
            devices(&mut c, if by_itself { json!([]) } else { json!([{ "name": "Microphone (USB Audio)", "default": true }]) });
            if !by_itself {
                act(&mut c, Message::Frame(FrameMsg::Input("phone".into())));
            }
            if here {
                event(&mut c, "mic", json!({ "phone": true }));
            }
            assert_eq!(p(&c)["open"], json!(by_itself), "{what}");
            let name = format!("phone-{what}-{l}");
            for (w, h) in [(1180.0, 600.0), (1366.0, 700.0), (1920.0, 1010.0)] {
                let n = fits::laid_out(&r, c.view(), iced::Size::new(w, h));
                let f = fits::look(&n, &|b| b.height > 60.0, &|_| false);
                let wrong: Vec<String> = f.wrong.into_iter().filter(|x| !x.contains("-100") && !x.contains("-99")).collect();
                assert!(wrong.is_empty(), "{name} {w}x{h}: {wrong:#?}");
            }
            let mut win = window::Window::new(iced::Size::new(1180.0, 600.0), 1.5, aca_ui::fonts::font(aca_ui::fonts::PLEX, 400), aca_ui::theme::theme(), aca_ui::theme::BG);
            for i in 0..6 {
                win.frame(c.view(), &if i == 0 { vec![] } else { vec![window::moved(300.0 + 120.0 * i as f32, 130.0 + 70.0 * i as f32)] });
                assert!(win.left_behind().is_none(), "{name}");
            }
            let (w, h) = if what == "menu" { (1180.0, 600.0) } else { (1400.0, 860.0) };
            let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("shots").join(format!("{name}.png"));
            let _ = std::fs::create_dir_all(out.with_file_name(""));
            image::DynamicImage::ImageRgba8(Page::new(w, h).draw(&mut c)).to_rgb8().save(&out).expect("saved");
        }
    }
}

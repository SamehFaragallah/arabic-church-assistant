#![recursion_limit = "512"]
//! Each row of Settings driven through `update` against a stand-in server: the request is what settings.html's script
//! would have sent (route and body), and loading the old defaults fills every control as the page's render() did.
mod common;
use aca_client::Event;
use aca_settings::{Message, rows};
use common::*;
use serde_json::{Value, json};

fn posts(reqs: &[Req], path: &str) -> Vec<Value> {
    reqs.iter().filter(|r| r.0 == "POST" && r.1 == path).map(|r| r.2.clone()).collect()
}
fn routes(reqs: &[Req]) -> Vec<String> {
    reqs.iter().map(|r| format!("{} {}", r.0, r.1)).collect()
}
fn control(st: &aca_settings::Settings, k: &str) -> String {
    st.controls().into_iter().find(|c| c.0 == k).map(|c| c.1).unwrap_or_else(|| panic!("no control {k}"))
}

#[test]
fn starting_asks_what_the_page_asked() {
    let s = stand();
    let (_st, shell) = boot(&s);
    let mut got = routes(&s.take());
    got.sort();
    let mut want: Vec<String> = [
        "GET /api/update", "GET /api/phrases", "GET /api/status", "GET /api/remote/pin", "GET /api/tunnel", "GET /api/model",
        "GET /api/speech", "GET /api/settings", "POST /api/speech/devices", "GET /api/english/list",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    want.sort();
    assert_eq!(got, want);
    assert!(shell.calls().contains(&"displays".to_string()));
}

#[test]
fn the_old_defaults_fill_every_control() {
    let s = stand();
    let (st, _) = boot(&s);
    let want = [
        ("autoShow", "on"), ("autoShowQuotes", "off"), ("quoteLive", "on"), ("catchQuotes", "on"), ("speechHints", "on"),
        ("speechPhrases", "on"), ("showEnglish", "on"), ("tashkeel", "on"), ("videoDetect", "on"), ("videoAutoPlay", "on"),
        ("videoPlayOnce", "on"), ("englishForEnglish", "on"), ("navFollow", "on"), ("readAlong", "on"), ("readEnd", "on"),
        ("songFollow", "off"), ("recordService", "on"), ("autoGain", "on"), ("micRaw", "on"), ("sendReports", "on"), ("autoUpdate", "on"),
        ("displayAutoOpen", "on"), ("showReference", "on"), ("textBold", "0 | 0%"), ("showSongName", "on"),
        ("speechBoost", "1.5 | 1.5"), ("pause", "0.5 | 0.50 s"), ("sensitivity", "0.5 | 50%"), ("readLead", "1 | 1 s before the end"),
        ("songEarly", "1 | as its words begin"), ("quoteMatch", "3 | Normal"), ("textSize", "1 | 100%"), ("lineSpacing", "1 | 100%"), ("transitionMs", "450 | 0.45 s"),
        ("font", "naskh"), ("slideLook", "own"), ("layout", "full"), ("background", "dark"), ("transition", "none"), ("listenLang", "ar"), ("uiLang", "en"),
        ("speechProvider", "auto"), ("recordKeepWeeks", "8 weeks"), ("displayId", "Automatic: the second screen (projector)"),
        ("englishVersion", "NKJV · New King James Version"), ("modelGroup", "shown"), ("sttBox", "hidden"), ("cardOnly", ""), ("noRaw", "hidden"),
    ];
    let got = st.controls();
    for (k, v) in want {
        let g = got.iter().find(|c| c.0 == k).map(|c| c.1.as_str());
        assert_eq!(g, Some(v), "{k}");
    }
    assert_eq!(got.len(), want.len(), "every control is checked");
}

#[test]
fn a_phone_in_the_list_of_microphones() {
    let s = stand();
    let (mut st, _) = boot(&s);
    let tell = |st: &mut aca_settings::Settings, name: &str, data: Value| send(st, Message::Event(Event { name: name.into(), data }));
    tell(&mut st, "speech", json!({ "state": "listening", "listening": true, "input": { "kind": "mic", "name": "" } }));
    let url = "https://quiet-river.trycloudflare.com/mic#abcdefghijklmnop";
    s.take();
    // pressed: its page's link is asked for, and looked at again when the tunnel changes
    s.answer("POST /api/mic/link", 200, json!({ "state": "starting", "message": "", "url": null, "phone": false }));
    s.answer("GET /api/mic/link", 200, json!({ "state": "on", "message": "", "url": url, "phone": false }));
    send(&mut st, Message::PhoneMic);
    assert_eq!(posts(&s.take(), "/api/mic/link"), vec![json!({ "action": "open" })]);
    assert_eq!(st.phone(), (true, "starting", ""));
    tell(&mut st, "tunnel", json!({ "state": "on" }));
    assert_eq!(st.phone(), (true, "on", url));
    // muted, or sound again: not a phone that began; one that did closes it, and the computer's own input is chosen no more
    tell(&mut st, "mic", json!({ "phone": true, "muted": true, "off": true }));
    assert!(st.phone().0);
    tell(&mut st, "mic", json!({ "phone": true }));
    assert!(!st.phone().0);
    s.take();
    tell(&mut st, "tunnel", json!({ "state": "on" }));
    assert!(!routes(&s.take()).contains(&"GET /api/mic/link".to_string()), "closed: not asked for");
    // opened and closed by hand; no internet: tried again
    s.answer("POST /api/mic/link", 200, json!({ "state": "error", "message": "x", "url": null, "phone": true }));
    send(&mut st, Message::PhoneMic);
    assert_eq!(st.phone(), (true, "error", ""));
    send(&mut st, Message::PhoneAgain);
    assert_eq!(posts(&s.take(), "/api/mic/link").len(), 2);
    send(&mut st, Message::PhoneMic);
    assert!(!st.phone().0 && s.take().is_empty());
}

#[test]
fn missing_settings_show_the_pages_own_defaults() {
    // an old or hand-made settings.json without these keys: render() fell back to DEFAULT_ON and the sliders' own values
    let s = stand_with(json!({ "font": "amiri", "textSize": 1.234, "cardOnly": ["43:3:16", "19:23:1"], "recordKeepWeeks": 1 }));
    let (st, _) = boot(&s);
    for (k, v) in [
        ("autoShow", "off"), ("catchQuotes", "on"), ("autoGain", "off"), ("micRaw", "on"), ("recordService", "off"), ("tashkeel", "on"),
        ("pause", "0.5 | 0.50 s"), ("readLead", "1 | 1 s before the end"), ("textSize", "1.234 | 123%"), ("transitionMs", "450 | 0.45 s"),
        ("font", "naskh"), ("transition", "rise"), ("listenLang", "ar"), ("speechProvider", "google"), ("recordKeepWeeks", "1 week"),
        ("cardOnly", "John 3:16, Psalms 23:1"), ("modelGroup", "hidden"),
    ] {
        assert_eq!(control(&st, k), v, "{k}");
    }
}

#[test]
fn switches_sliders_and_choices_save_as_the_page_did() {
    let s = stand();
    let (mut st, _) = boot(&s);
    s.take();
    // every switch: one POST /api/settings with only that key, 250 ms after the change
    for k in aca_settings::logic::TOGGLES {
        let on = control(&st, k) == "on";
        send(&mut st, Message::Toggle(k, !on));
        assert!(posts(&s.take(), "/api/settings").is_empty(), "{k}: nothing before the wait");
        after_wait(&mut st);
        assert_eq!(posts(&s.take(), "/api/settings"), vec![json!({ k: !on })], "{k}");
    }
    // sliders: the value on the slider's step, as the browser's input gave it (parseFloat; parseInt for the speed)
    for (k, raw, want) in [
        ("speechBoost", 1.7600000001, json!(1.75)),
        ("pause", 0.5500000000000002, json!(0.55)),
        ("sensitivity", 0.71, json!(0.7)),
        ("readLead", 2.0, json!(2)),
        ("songEarly", -1.4, json!(-1.5)),
        ("quoteMatch", 5.0, json!(5)),
        ("textSize", 1.15, json!(1.15)),
        ("lineSpacing", 0.8999999, json!(0.9)),
        ("textBold", 0.7000001, json!(0.7)),
        ("transitionMs", 1234.0, json!(1250)),
    ] {
        send(&mut st, Message::Range(k, raw));
        after_wait(&mut st);
        assert_eq!(posts(&s.take(), "/api/settings"), vec![json!({ k: want })], "{k}");
    }
    assert_eq!(control(&st, "songEarly"), "-1.5 | 2.5 s after its words");
    assert_eq!(control(&st, "quoteMatch"), "5 | Exact");
    assert_eq!(control(&st, "transitionMs"), "1250 | 1.25 s");
    // one of a few
    for (k, v) in [
        ("font", "kufi"), ("slideLook", "tasbe7na"), ("layout", "lower"), ("background", "green"), ("transition", "slideup"), ("listenLang", "auto"), ("speechProvider", "soniox"),
    ] {
        send(&mut st, Message::Choose(k, v.into()));
        after_wait(&mut st);
        assert_eq!(posts(&s.take(), "/api/settings"), vec![json!({ k: v })], "{k}");
    }
    assert_eq!(st.replays(), 1, "a new effect plays in the preview");
    assert_eq!(control(&st, "sttBox"), "shown");
    // two changes inside 250 ms: one POST with both
    send(&mut st, Message::Toggle("autoShow", false));
    send(&mut st, Message::Range("pause", 0.8));
    std::thread::sleep(std::time::Duration::from_millis(120));
    send(&mut st, Message::Tick);
    assert!(posts(&s.take(), "/api/settings").is_empty(), "not yet");
    after_wait(&mut st);
    assert_eq!(posts(&s.take(), "/api/settings"), vec![json!({ "autoShow": false, "pause": 0.8 })]);
    // the weeks: - and +, typed (kept between 1 and 52), its unit
    send(&mut st, Message::WeeksBy(-1));
    after_wait(&mut st);
    assert_eq!(posts(&s.take(), "/api/settings"), vec![json!({ "recordKeepWeeks": 7 })]);
    send(&mut st, Message::WeeksTyped("99".into()));
    send(&mut st, Message::WeeksDone);
    after_wait(&mut st);
    assert_eq!(posts(&s.take(), "/api/settings"), vec![json!({ "recordKeepWeeks": 52 })]);
    send(&mut st, Message::WeeksTyped("x".into()));
    send(&mut st, Message::Toggle("autoGain", true)); // (typed, then something else clicked: the field's "change")
    after_wait(&mut st);
    assert_eq!(posts(&s.take(), "/api/settings"), vec![json!({ "recordKeepWeeks": 8, "autoGain": true })]);
    // the screen for the display; the card-only list cleared
    send(&mut st, Message::DisplayId("2779098405".into()));
    after_wait(&mut st);
    assert_eq!(posts(&s.take(), "/api/settings"), vec![json!({ "displayId": "2779098405" })]);
    assert_eq!(control(&st, "displayId"), "Screen 2 — 1280×720");
    send(&mut st, Message::CardOnlyClear);
    after_wait(&mut st);
    assert_eq!(posts(&s.take(), "/api/settings"), vec![json!({ "cardOnly": [] })]);
}

#[test]
fn the_language_saves_at_once() {
    let _w = words_lock();
    let s = stand();
    let (mut st, _) = boot(&s);
    s.take();
    send(&mut st, Message::UiLang("en".into())); // already English: nothing
    assert!(s.take().is_empty());
    send(&mut st, Message::UiLang("ar".into()));
    assert_eq!(posts(&s.take(), "/api/settings"), vec![json!({ "uiLang": "ar" })]);
    assert_eq!(st.lang(), aca_ui::i18n::Lang::Ar);
    send(&mut st, Message::UiLang("en".into()));
    assert_eq!(st.lang(), aca_ui::i18n::Lang::En);
}

#[test]
fn listening_rows() {
    let s = stand();
    let (mut st, shell) = boot(&s);
    s.take();
    send(&mut st, Message::Input("loopback".into(), "HDMI (Projector)".into()));
    assert_eq!(posts(&s.take(), "/api/speech/input"), vec![json!({ "kind": "loopback", "name": "HDMI (Projector)" })]);
    send(&mut st, Message::Input("mic".into(), "".into()));
    assert_eq!(posts(&s.take(), "/api/speech/input"), vec![json!({ "kind": "mic", "name": "" })]);
    send(&mut st, Message::EngRestart);
    assert_eq!(posts(&s.take(), "/api/speech/restart"), vec![Value::Null], "no body");
    send(&mut st, Message::Focused);
    assert_eq!(posts(&s.take(), "/api/speech/devices"), vec![Value::Null]);
    // the Soniox key: only while Soniox is chosen
    send(&mut st, Message::SttKey("abc123XYZ9".into()));
    send(&mut st, Message::SttSave);
    assert!(s.take().is_empty(), "not chosen: nothing sent");
    send(&mut st, Message::Choose("speechProvider", "soniox".into()));
    after_wait(&mut st);
    s.take();
    send(&mut st, Message::SttSave);
    assert_eq!(posts(&s.take(), "/api/english/keys"), vec![json!({ "sonioxKey": "abc123XYZ9" })]);
    assert_eq!(st.values()["sonioxKeySet"], json!(true));
    assert_eq!(st.values()["sonioxKeyHint"], json!("XYZ9"));
    for (m, call) in [
        (Message::SonioxHelp, "soniox_steps en"),
        (Message::OpenFolder("logs"), "open_folder logs"),
        (Message::OpenFolder("recordings"), "open_folder recordings"),
        (Message::CastOpen, "open_in_browser /cast"),
        (Message::Close, "close"),
    ] {
        send(&mut st, m);
        assert_eq!(shell.calls().last().map(String::as_str), Some(call));
    }
    // the tutorial: what waits is saved first
    send(&mut st, Message::Toggle("autoShow", false));
    send(&mut st, Message::Tutorial);
    assert_eq!(posts(&s.take(), "/api/settings"), vec![json!({ "autoShow": false })]);
    assert_eq!(shell.calls().last().map(String::as_str), Some("show_tutorial"));
}

#[test]
fn english_rows() {
    let s = stand();
    let (mut st, _) = boot(&s);
    s.take();
    // a translation picked: saved at once, then John 3:16 tried after 400 ms (API.Bible)
    send(&mut st, Message::EnPick);
    send(&mut st, Message::EnChoose(4));
    assert_eq!(posts(&s.take(), "/api/settings"), vec![json!({ "englishVersion": "apibible", "apiBibleId": "78a9f6124f344018-01", "apiBibleAbbr": "NIV" })]);
    std::thread::sleep(std::time::Duration::from_millis(420));
    send(&mut st, Message::Tick);
    assert_eq!(posts(&s.take(), "/api/english/test"), vec![Value::Null]);
    assert_eq!(control(&st, "englishVersion"), "NIV · New International Version");
    // the ESV: no key yet, so no test
    send(&mut st, Message::EnChoose(2));
    assert_eq!(posts(&s.take(), "/api/settings"), vec![json!({ "englishVersion": "esv" })]);
    std::thread::sleep(std::time::Duration::from_millis(420));
    send(&mut st, Message::Tick);
    assert!(posts(&s.take(), "/api/english/test").is_empty());
    // its key: saved, then the list asked for again
    send(&mut st, Message::KeyInput(0, "  esv-key-1234 ".into()));
    send(&mut st, Message::KeySave(0));
    let r = s.take();
    assert_eq!(posts(&r, "/api/english/keys"), vec![json!({ "esvKey": "esv-key-1234" })]);
    assert!(routes(&r).contains(&"GET /api/english/list".to_string()));
    assert_eq!(st.values()["esvKeySet"], json!(true));
    // Test
    send(&mut st, Message::KeyTest(0));
    std::thread::sleep(std::time::Duration::from_millis(420));
    send(&mut st, Message::Tick);
    assert_eq!(posts(&s.take(), "/api/english/test"), vec![Value::Null]);
    // the API.Bible key
    send(&mut st, Message::KeyChange(1));
    send(&mut st, Message::KeyInput(1, "ab-9876".into()));
    send(&mut st, Message::KeySave(1));
    assert_eq!(posts(&s.take(), "/api/english/keys"), vec![json!({ "apiBibleKey": "ab-9876" })]);
    // Check again
    send(&mut st, Message::EnRefresh);
    assert_eq!(routes(&s.take()), vec!["GET /api/english/list?refresh=1".to_string()]);
}

#[test]
fn set_prayers_playlists_and_the_rest() {
    let s = stand();
    let (mut st, shell) = boot(&s);
    s.take();
    // the YouTube account: the program is asked, the server is not (22 Dec 2026, a row the old page did not have)
    send(&mut st, Message::YoutubeAccount(true));
    send(&mut st, Message::YoutubeAccount(false));
    assert!(shell.calls().ends_with(&["youtube_account sign in".to_string(), "youtube_account sign out".to_string()]));
    assert!(s.take().is_empty());
    // set prayers: changed, a new one, one removed, saved
    send(&mut st, Message::PhText(0, "باسم الآب".into()));
    send(&mut st, Message::PhAction(0, "card".into()));
    send(&mut st, Message::PhRef(0, "Matthew 28:19".into()));
    send(&mut st, Message::PhOff(2));
    send(&mut st, Message::PhDel(1));
    send(&mut st, Message::PhAdd);
    send(&mut st, Message::PhText(2, "آمين".into()));
    send(&mut st, Message::PhSave);
    assert_eq!(
        posts(&s.take(), "/api/phrases"),
        vec![json!({ "phrases": [
            { "text": "باسم الآب", "action": "card", "ref": "Matthew 28:19" },
            { "text": "المجد للآب والابن والروح القدس", "action": "card", "off": false },
            { "text": "آمين", "action": "ignore" }
        ] })]
    );
    // back to the built-in list: asked first
    send(&mut st, Message::PhReset);
    assert!(st.question().is_some_and(|q| q.starts_with("Go back to the built-in list")));
    send(&mut st, Message::ConfirmNo);
    assert!(s.take().is_empty());
    send(&mut st, Message::PhReset);
    send(&mut st, Message::ConfirmYes);
    assert_eq!(posts(&s.take(), "/api/phrases"), vec![json!({ "reset": true })]);
    // playlists
    send(&mut st, Message::PlInput("  https://www.youtube.com/playlist?list=PL123  ".into()));
    send(&mut st, Message::PlAdd);
    assert_eq!(posts(&s.take(), "/api/videos/add"), vec![json!({ "url": "https://www.youtube.com/playlist?list=PL123" })]);
    send(&mut st, Message::Event(Event { name: "videos".into(), data: json!({ "playlists": [{ "id": "PL123", "title": "ترانيم", "videos": [1, 2, 3] }] }) }));
    send(&mut st, Message::PlRefresh("PL123".into()));
    assert_eq!(posts(&s.take(), "/api/videos/refresh"), vec![Value::Null]);
    send(&mut st, Message::PlRemove("PL123".into(), "ترانيم".into()));
    assert_eq!(st.question(), Some("Remove the playlist “ترانيم”?"));
    send(&mut st, Message::ConfirmYes);
    assert_eq!(posts(&s.take(), "/api/videos/remove"), vec![json!({ "id": "PL123" })]);
    // updates
    send(&mut st, Message::UpdateCheck);
    assert_eq!(routes(&s.take()), vec!["POST /api/update/check".to_string(), "GET /api/update".to_string()]);
    send(&mut st, Message::UpdateRestart);
    assert_eq!(posts(&s.take(), "/api/update/restart"), vec![Value::Null]);
    assert_eq!(st.banner(), Some("There is no new version to restart into."));
    // ideas and problems: its two checks, then sent with the email kept on this computer
    send(&mut st, Message::FbOpen);
    send(&mut st, Message::FbSend);
    assert!(s.take().is_empty(), "nothing written: not sent");
    send(&mut st, Message::FbKind("idea"));
    send(&mut st, Message::FbText(iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(std::sync::Arc::new("A bigger font button".into())))));
    send(&mut st, Message::FbEmail("not an email".into()));
    send(&mut st, Message::FbSend);
    assert!(s.take().is_empty(), "no email: not sent");
    send(&mut st, Message::FbEmail(" me@church.org ".into()));
    send(&mut st, Message::FbSend);
    assert_eq!(posts(&s.take(), "/api/feedback"), vec![json!({ "kind": "idea", "text": "A bigger font button", "email": "me@church.org" })]);
    assert!(shell.calls().contains(&"set_local vf-feedback-email me@church.org".to_string()));
    // the phone remote from any network, the viewer on the screen
    send(&mut st, Message::TunnelToggle(true));
    assert_eq!(posts(&s.take(), "/api/tunnel"), vec![json!({ "action": "start" })]);
    send(&mut st, Message::TunnelCopy);
    assert_eq!(shell.calls().last().map(String::as_str), Some("copy https://abc-def.trycloudflare.com/r/123"));
    send(&mut st, Message::ViewerCopy);
    assert_eq!(shell.calls().last().map(String::as_str), Some("copy https://abc-def.trycloudflare.com/viewer"), "the tunnel's viewer");
    send(&mut st, Message::TunnelNew);
    assert_eq!(posts(&s.take(), "/api/tunnel"), vec![json!({ "action": "renew" })]);
    send(&mut st, Message::TunnelToggle(false));
    assert_eq!(posts(&s.take(), "/api/tunnel"), vec![json!({ "action": "stop" })]);
    send(&mut st, Message::ViewerCopy);
    assert_eq!(shell.calls().last().map(String::as_str), Some("copy http://192.168.1.20:5050/viewer"), "back to this network's");
    send(&mut st, Message::ViewerShow);
    assert_eq!(posts(&s.take(), "/api/links/show"), vec![json!({ "kind": "viewer" })]);
    // links
    send(&mut st, Message::Link("https://api.esv.org/".into()));
    assert_eq!(shell.calls().last().map(String::as_str), Some("open_external https://api.esv.org/"));
    // folds are remembered on this computer
    send(&mut st, Message::Fold("videos"));
    assert_eq!(shell.calls().last().map(String::as_str), Some(r#"set_local vf-settings-folded ["videos"]"#));
    send(&mut st, Message::FoldAll);
    send(&mut st, Message::FoldAll);
    assert_eq!(shell.calls().last().map(String::as_str), Some("set_local vf-settings-folded []"));
}

#[test]
fn failures_show_the_pages_words() {
    let s = stand();
    let (mut st, _) = boot(&s);
    s.answer("POST /api/settings", 500, json!({ "error": "The disk is full" }));
    send(&mut st, Message::Toggle("autoShow", false));
    after_wait(&mut st);
    assert_eq!(st.banner(), Some("Could not save: The disk is full"));
    s.answer("POST /api/settings", 500, json!({}));
    send(&mut st, Message::Toggle("autoShow", true));
    after_wait(&mut st);
    assert_eq!(st.banner(), Some("Could not save: HTTP 500"));
    s.answer("POST /api/settings", 200, json!({ "ok": true }));
    send(&mut st, Message::Toggle("autoShow", false));
    after_wait(&mut st);
    assert_eq!(st.banner(), None, "a good save clears it");
    // a route that is not there (as in the server alone): the page's own words
    s.answer("POST /api/videos/add", 404, json!("Not found"));
    send(&mut st, Message::PlInput("https://youtu.be/x".into()));
    send(&mut st, Message::PlAdd);
    assert_eq!(st.banner(), Some("Could not add it"));
    s.answer("POST /api/tunnel", 404, json!("Not found"));
    send(&mut st, Message::TunnelToggle(true));
    let v = aca_settings::logic::tunnel_view(&json!({ "state": "error", "message": "HTTP 404" }));
    assert_eq!(v.note, "It could not start: HTTP 404");
    // the server not there at all
    let gone = common::stand();
    let base = gone.base.clone();
    drop(gone);
    let _ = base;
}

#[test]
fn events_change_the_screen_as_on_the_page() {
    let s = stand();
    let (mut st, _) = boot(&s);
    // settings from elsewhere: taken while nothing waits to be saved
    send(&mut st, Message::Event(Event { name: "settings".into(), data: json!({ "pause": 0.9 }) }));
    assert_eq!(control(&st, "pause"), "0.9 | 0.90 s");
    send(&mut st, Message::Toggle("autoShow", false));
    send(&mut st, Message::Event(Event { name: "settings".into(), data: json!({ "pause": 0.4, "autoShow": true }) }));
    assert_eq!(control(&st, "pause"), "0.9 | 0.90 s", "kept: a change waits");
    assert_eq!(control(&st, "autoShow"), "off");
    // the tunnel changed: asked again
    s.take();
    send(&mut st, Message::Event(Event { name: "tunnel".into(), data: json!({}) }));
    assert_eq!(routes(&s.take()), vec!["GET /api/tunnel".to_string()]);
    // the model listens on this computer only for local, or Automatic where it runs
    send(&mut st, Message::Event(Event { name: "model".into(), data: json!({ "nano": { "auto": false } }) }));
    assert_eq!(control(&st, "modelGroup"), "hidden");
    send(&mut st, Message::Choose("speechProvider", "local".into()));
    assert_eq!(control(&st, "modelGroup"), "shown");
}

/// 22 Dec 2026: a microphone whose driver has no raw sound gets a row with Windows' own sound settings, and only then.
#[test]
fn a_microphone_without_raw_sound() {
    let s = stand();
    let (mut st, shell) = boot(&s);
    let says = |st: &mut aca_settings::Settings, inp: Value| {
        send(st, Message::Event(Event { name: "speech".into(), data: json!({ "state": "listening", "inputState": inp }) }));
        control(st, "noRaw")
    };
    assert_eq!(says(&mut st, json!({ "kind": "mic", "name": "Mic", "ok": true })), "hidden", "still being opened");
    assert_eq!(says(&mut st, json!({ "kind": "mic", "name": "Mic", "ok": true, "raw": true })), "hidden");
    assert_eq!(says(&mut st, json!({ "kind": "loopback", "name": "Speakers", "ok": true, "raw": false })), "hidden");
    assert_eq!(says(&mut st, json!({ "kind": "mic", "name": "Mic", "ok": true, "raw": false })), "shown");
    send(&mut st, Message::SoundPanel);
    assert!(shell.calls().contains(&"sound_panel".to_string()));
    send(&mut st, Message::Toggle("micRaw", false));
    assert_eq!(control(&st, "noRaw"), "hidden", "not asked for");
}

#[test]
fn the_rows_table_is_whole() {
    let all = rows();
    assert_eq!(all.len(), 69);
    assert!(all.iter().any(|r| r.part == "engine" && r.key == "micRaw"));
    assert!(all.iter().any(|r| r.part == "videos" && r.label == "YouTube account"));
    for k in aca_settings::logic::TOGGLES {
        assert!(all.iter().any(|r| r.key == k), "{k} in the table");
    }
    for (k, ..) in aca_settings::logic::RANGES {
        assert!(all.iter().any(|r| r.key == k), "{k} in the table");
    }
}

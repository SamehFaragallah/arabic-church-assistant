//! Every route of the server (server.js 1867-2341, 2763-2849): thin, each a call into the server's functions. What is
//! not here goes to the modules in turn, then to the pages and their files.
use crate::{Server, bible, js, lk, plan, remote};
use aca_host::{Request, Response};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub(crate) fn mime(p: &Path) -> &'static str {
    match p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn ok() -> Response {
    Response::ok(&json!({ "ok": true }))
}
fn obj(v: Value) -> Map<String, Value> {
    plan::obj(v)
}
fn not_found() -> Response {
    Response::new(404, "text/plain", b"Not found".to_vec())
}

/// `isLocal(req)`: this computer's own address, on this computer's own port
fn is_local(req: &Request) -> bool {
    !req.outside && matches!(req.remote.as_str(), "::1" | "127.0.0.1" | "::ffff:127.0.0.1")
}

/// The phone remote's PIN as a page sent it (in the body, or in the address)
fn pin_ok(s: &Server, pin: Option<&Value>) -> bool {
    let p = js::str_or(pin, "");
    p == lk(&s.st).settings.str("remotePin")
}

/// What a page is opened as (`sendPage`)
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum As {
    Page,
    /// the remote's page at /viewer
    Viewer,
    /// a page with a code of its own: the one that adds pictures, the one that makes a phone the microphone
    Adder,
}

impl Server {
    /// `sendPage(res, file, cache, viewer)`: a page, marked Arabic when the app's language is Arabic (i18n.js changes
    /// its words). The viewer (the remote's page, for anyone in church) goes by each phone's own language instead; the
    /// page that adds pictures is Arabic when either is.
    pub(crate) fn send_page(&self, file: &Path, cache: &str, how: As) -> Response {
        let ar = lk(&self.st).settings.str("uiLang") == "ar";
        let is_html = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("html"));
        let viewer = how == As::Viewer;
        if how == As::Page && (!ar || !is_html) {
            return Response::file(file, mime(file)).header("Cache-Control", cache);
        }
        static HTML: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<html([^>]*)>").expect("regex"));
        static LANG: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r#"{}lang="[^"]*""#, js::S)).expect("regex"));
        let Ok(html) = std::fs::read_to_string(file) else { return not_found() };
        let html = HTML.replace(&html, |c: &regex::Captures| {
            if viewer {
                format!("<html{} data-mode=\"viewer\" data-ui=\"auto\">", &c[1])
            } else if !ar {
                format!("<html{} data-ui=\"auto\">", &c[1])
            } else {
                format!("<html{} lang=\"ar\" data-ui=\"ar\">", LANG.replace(&c[1], ""))
            }
        });
        Response::new(200, "text/html; charset=utf-8", html.into_owned().into_bytes()).header("Cache-Control", cache)
    }

    /// A file of the pages: `web/` (phones, TVs, the web display), then `web-dev/` (the old console's pages)
    fn page_file(&self, p: &str) -> Option<PathBuf> {
        let file = match p {
            "/" => "/index.html",
            "/display" => "/display.html",
            "/settings" => "/settings.html",
            "/remote" | "/viewer" => "/remote.html",
            "/add" => "/add.html",
            "/history" => "/history.html",
            "/cast" => "/cast.html",
            p => p,
        };
        let rel = file.trim_start_matches('/');
        // (never a file outside them)
        if rel.is_empty() || rel.split(['/', '\\']).any(|s| s.is_empty() || s == "." || s == ".." || s.contains(':')) {
            return None;
        }
        ["web", "web-dev"].iter().map(|d| self.root_dir().join(d).join(rel)).find(|f| f.is_file())
    }
}

pub(crate) fn handle(s: &Server, req: &Request) -> Response {
    let b = || req.json();
    let q = |k: &str| req.query(k).map(|v| json!(v));
    let p = req.path.as_str();
    match (req.method.as_str(), p) {
        ("GET", "/api/events") => s.events(),
        ("POST", "/api/show") => {
            let body = b();
            let mut o = obj(body.clone());
            o.insert("type".into(), json!("show"));
            s.set_screen(Value::Object(o), &js::slice(&js::str_or(body.get("why"), "operator"), 40));
            ok()
        }
        // Back: what was on the screen before
        ("POST", "/api/back") => Response::ok(&json!({ "ok": s.screen_back() })),
        // Hold: nothing goes on the screen by itself (every console follows it)
        ("POST", "/api/hold") => {
            s.set_hold(js::truthy(b().get("on")), "operator");
            Response::ok(&json!({ "hold": s.hold() }))
        }
        ("POST", "/api/hymn") => {
            s.post_hymn(&b());
            ok()
        }
        ("POST", "/api/card") => {
            s.post_card(&b());
            ok()
        }
        ("POST", "/api/found/song") => {
            s.post_found_song(&b());
            ok()
        }
        // the song of the video (or of the slides) on the screen as it is sung, for the phones
        ("POST", "/api/sung") => {
            s.sung(&b());
            ok()
        }
        // the console's Clear: the phone's "Found" list is emptied too
        ("POST", "/api/found/clear") => {
            let mut st = lk(&s.st);
            st.found.clear();
            st.found_seq += 1;
            ok()
        }
        ("GET", "/api/phrases") => Response::ok(&s.phrases_answer()),
        ("POST", "/api/phrases") => s.post_phrases(&b()),
        // a message of your own on the screen (announcement, sermon title, prayer points …)
        ("POST", "/api/message") => {
            let body = b();
            let text = js::slice(&js::str_or(body.get("text"), ""), 2000);
            let title = js::slice(&js::str_or(body.get("title"), ""), 200);
            if js::trim(&text).is_empty() && js::trim(&title).is_empty() {
                return Response::error(400, "Type a message first.");
            }
            s.set_screen(json!({ "type": "message", "title": title, "text": text }), "operator");
            ok()
        }
        ("POST", "/api/clear") => {
            s.set_screen(json!({ "type": "clear" }), "operator");
            ok()
        }
        ("GET", "/api/state") => Response::ok(&Value::Object(lk(&s.st).screen.clone())),
        // ---- pictures to show (data\images): added on the console by choosing, dropping or pasting them
        ("GET", "/api/images") => Response::ok(&json!({ "images": s.list_images() })),
        ("POST", "/api/images") => s.save_image_upload(&req.body, req.header("x-file-name"), req.header("content-type"), ""),
        // a picture chosen on the phone remote (13 Dec 2026, the user: «Add image to program through admin remote on
        // phone. Ability to choose images from phone»): the same, with the remote's PIN
        ("POST", "/api/remote/image") => {
            if !pin_ok(s, q("pin").as_ref()) {
                return Response::error(403, "Wrong PIN.");
            }
            s.save_image_upload(&req.body, req.header("x-file-name"), req.header("content-type"), " (from the phone)")
        }
        // the pictures, small, for the phone's list (the PIN too: the remote's page asks with it on any network)
        ("GET", "/api/remote/thumb") => {
            if !pin_ok(s, q("pin").as_ref()) {
                return Response::error(403, "Wrong PIN.");
            }
            s.thumb(q("name").as_ref())
        }
        // a slide of a presentation, small, for the phone's PowerPoint tab and its clicker
        ("GET", "/api/remote/slide") => {
            if !pin_ok(s, q("pin").as_ref()) {
                return Response::error(403, "Wrong PIN.");
            }
            slide_for_phone(s, req)
        }
        ("POST", "/api/images/remove") => s.remove_image(b().get("name")),
        ("POST", "/api/images/turn") => s.turn_image(&b()),
        // the page that adds pictures from a phone, on this network (no code: as everything of this server's)
        ("GET", "/api/pictures/hello") => ok(),
        ("GET", "/api/pictures/list") => s.shared_list(req),
        ("GET", "/api/pictures/one") => s.shared_picture(req),
        ("POST", "/api/pictures/add") => s.phone_picture(req),
        ("GET", "/api/pictures/link") => Response::ok(&s.pictures_link(is_local(req))),
        ("POST", "/api/pictures/link") => {
            if !is_local(req) {
                return Response::error(403, "Only on this PC.");
            }
            Response::ok(&s.open_pictures_link())
        }
        // the page that makes a phone the microphone (its page and its sound: only through the tunnel, mic.rs)
        ("GET", "/api/mic/link") => Response::ok(&s.mic_link(is_local(req))),
        ("POST", "/api/mic/link") => {
            if !is_local(req) {
                return Response::error(403, "Only on this PC.");
            }
            Response::ok(&s.open_mic_link())
        }
        // the words of a song on the screen, a slide at a time (the console sends the slide's lines)
        ("POST", "/api/lyrics/show") => s.show_lyrics(&b()),
        ("POST", "/api/image") => s.show_image(&b()),
        // Display links (8 Dec 2026, the user: "show the Viewer QR code as an image on screen so anyone can open it"): a
        // big QR code on the display, for a page anyone in church can open on a phone: the viewer, or (from the Images
        // tab) the page that adds pictures.
        ("GET", "/api/links") => Response::ok(&json!({ "links": [s.display_link("viewer")] })),
        ("POST", "/api/links/show") => {
            let kind = js::str_or(b().get("kind"), "");
            let Some(l) = s.display_link(&kind) else { return Response::error(404, "There is no such link.") };
            if !js::truthy(l.get("url")) {
                return Response::error(409, "This PC is not on a network, so no phone can open the viewer. Connect it to the church Wi-Fi, or turn on \"From any network\" in Settings → Phone remote.");
            }
            if kind == "pictures" {
                s.code_shown(true);
            }
            s.set_screen(json!({ "type": "link", "link": l }), "operator");
            Response::ok(&json!({ "ok": true, "link": l }))
        }
        ("GET", "/api/settings") => Response::ok(&s.public_settings()),
        ("POST", "/api/settings") => match s.post_settings(&b()) {
            Ok(v) => Response::ok(&v),
            Err(e) => Response::error(500, &e),
        },
        ("GET", "/api/status") => Response::ok(&s.status()),
        // ---- speech engine
        ("GET", "/api/speech") => Response::ok(&s.speech_info()),
        ("POST", "/api/listening") => {
            let on = js::truthy(b().get("on"));
            s.set_listening(on, "operator");
            Response::ok(&json!({ "listening": s.speech_engine().listening() }))
        }
        ("POST", "/api/speech/input") => match s.speech_input(&b()) {
            Ok(v) => Response::ok(&v),
            Err(e) => Response::error(400, &e),
        },
        ("POST", "/api/speech/keep-default") => {
            s.keep_default_input();
            ok()
        }
        ("POST", "/api/speech/file") => {
            let body = b();
            let a = body.get("action").and_then(Value::as_str).unwrap_or("");
            if !["pause", "resume", "seek", "stop"].contains(&a) {
                return Response::error(400, "bad action");
            }
            let t = js::number(body.get("t"));
            s.speech_engine().file_control(a, t.is_finite().then_some(t));
            ok()
        }
        ("POST", "/api/speech/restart") => {
            s.speech_engine().restart();
            Response::ok(&s.speech_engine().status())
        }
        ("POST", "/api/speech/devices") => {
            s.speech_engine().refresh_devices();
            ok()
        }
        // a recording to test with (browser version; the desktop app passes the file's path directly)
        ("POST", "/api/upload") => s.upload(&req.body, req.header("x-file-name")),
        // ---- history
        ("GET", "/api/history") => Response::ok(&json!({ "days": s.history_days(), "today": crate::disk::today() })),
        ("GET", "/api/history/day") => {
            let d = req.query("d");
            Response::ok(&json!({ "day": d, "rows": s.history_day(d.unwrap_or("")) }))
        }
        ("GET", "/api/history/export") => {
            let d = req.query("d").unwrap_or("");
            if s.history_day_ok(d) {
                let txt = format!("\u{FEFF}{}", s.history_text(d));
                Response::new(200, "text/plain; charset=utf-8", txt.into_bytes())
                    .header("Content-Disposition", &format!("attachment; filename=\"Arabic Church Assistant {d}.txt\""))
            } else {
                Response::error(400, "bad date")
            }
        }
        // ---- service plan
        // PowerPoint: the presentations on this computer. Files anywhere on it are read, so only its own console may ask.
        (_, p) if p.starts_with("/api/decks") => {
            if !is_local(req) {
                return Response::error(403, "only on this PC");
            }
            let q = |k: &str| req.query(k).unwrap_or("").to_string();
            match (req.method.as_str(), p) {
                ("GET", "/api/decks") => Response::ok(&s.decks_list(q("n").parse().unwrap_or(5).clamp(1, 2000), &q("q"))),
                ("POST", "/api/decks/search") => s.decks_search(),
                ("GET", "/api/decks/open") => s.deck_open(&q("path")),
                ("GET", "/api/decks/slide") => s.deck_slide(&q("path"), q("i").parse().unwrap_or(0), q("w").parse().unwrap_or(320)),
                ("POST", "/api/decks/show") => s.deck_show(&b()),
                _ => not_found(),
            }
        }
        ("GET", "/api/plan") => Response::ok(&s.plan()),
        ("POST", "/api/plan") => Response::ok(&s.post_plan(&b())),
        // ---- phone remote (needs the PIN shown in Settings)
        ("GET", "/api/remote/pin") => {
            if is_local(req) { Response::ok(&json!({ "pin": s.remote_pin() })) } else { Response::error(403, "only on this PC") }
        }
        ("POST", "/api/remote") => {
            let body = b();
            if !pin_ok(s, body.get("pin")) {
                return Response::error(403, "Wrong PIN. It is shown in Arabic Church Assistant → Settings → Phone remote.");
            }
            s.remote_action(&obj(body), None)
        }
        // spoken command from the phone: hold to speak, let go -> a recording arrives here
        ("POST", "/api/remote/voice") => {
            if !pin_ok(s, q("pin").as_ref()) {
                return Response::error(403, "Wrong PIN.");
            }
            if req.body.len() as f64 > 4e6 {
                return Response::error(413, "That recording is too long.");
            }
            s.remote_voice(&req.body, req.header("content-type").unwrap_or(""))
        }
        // the viewer (no PIN): what is on the screen and what is said, in English; it changes nothing
        ("POST", "/api/viewer") => s.viewer_action(&b(), false),
        ("GET", "/api/viewer/picture") => s.viewer_picture(req.query("k").unwrap_or("")),
        ("POST", "/api/remote/voice-result") => {
            s.voice_result(&b());
            ok()
        }
        // ---- desktop app
        ("POST", "/api/app/display") => {
            let body = b();
            s.emit(crate::AppEvent::Display { action: js::str_or(body.get("action"), "open"), body });
            Response::ok(&json!({ "ok": true, "desktop": s.desktop() }))
        }
        ("POST", "/api/video") => {
            let body = obj(b());
            s.locked(|st, fx| s.video_action_in(st, fx, &body));
            Response::ok(&json!({ "ok": true, "screen": s.screen_now() }))
        }
        ("POST", "/api/video/status") => {
            s.video_status(&b());
            ok()
        }
        ("POST", "/api/english/keys") => {
            if !is_local(req) {
                return Response::error(403, "Keys can only be changed on this PC.");
            }
            match s.post_keys(&b()) {
                Ok(v) => Response::ok(&v),
                Err(e) => Response::error(500, &e),
            }
        }
        // the speech model for this PC (Settings -> Listening -> On this PC): it comes with the app
        ("GET", "/api/model") => Response::ok(&s.model_info()),
        ("POST", "/api/model/install") => {
            if !is_local(req) {
                return Response::error(403, "The model can only be downloaded from this PC.");
            }
            Response::ok(&s.model_info())
        }
        ("POST", "/api/model/cancel") => {
            if !is_local(req) {
                return Response::error(403, "Only from this PC.");
            }
            Response::ok(&s.model_info())
        }
        _ => other(s, req),
    }
}

fn other(s: &Server, req: &Request) -> Response {
    let p = req.path.as_str();
    if req.method == "GET" || req.method == "HEAD" {
        if let Some(lang) = p.strip_prefix("/api/bible/").filter(|l| *l == "ar" || *l == "en") {
            let key = bible::ENGLISH_BUILT_IN.iter().find(|(v, _)| Some(*v) == Some(req.query("v").filter(|v| !v.is_empty()).unwrap_or("kjv")))
                .map_or("en", |(_, k)| *k);
            let f = if lang == "ar" { s.arabic_file() } else { s.bible_file(key) };
            let Some(f) = f else {
                return Response::error(404, &format!("Could not download the {} Bible. Check the internet connection and restart.",
                    if lang == "ar" { "Arabic" } else { "English" }));
            };
            return bible::bible_response(&f, req.header("accept-encoding"));
        }
        if let Some(name) = p.strip_prefix("/images/").filter(|n| !n.is_empty() && !n.contains('/')) {
            return match s.image_file(name) {
                Some(f) => Response::file(&f, mime(&f)).header("Cache-Control", "no-cache"),
                None => Response::new(404, "text/plain", Vec::new()),
            };
        }
    }
    for m in s.modules() {
        if let Some(r) = m.handle(req) {
            return r;
        }
    }
    if req.method == "GET" || req.method == "HEAD" {
        if let Some(f) = s.page_file(p) {
            return s.send_page(&f, "no-cache", match p { "/viewer" => As::Viewer, "/add" => As::Adder, _ => As::Page });
        }
        // 21 Dec 2026: the program people get has no web-dev\ (the old console's pages: the console is a window now), so
        // the bare address a phone or another computer opens goes to the phone remote, as the tunnel's address does
        if p == "/" {
            return Response::new(302, "text/plain", Vec::new()).header("Location", "/remote");
        }
    }
    not_found()
}

/// The tunnel's own server (tunnel.js `handle`): the remote's page and its calls, with the code from the QR code, while
/// "From any network" is on; the page that adds pictures and its call, with the code from its own QR code; the one that makes
/// a phone the microphone, with its own (its sound: mic.rs); nothing else.
pub(crate) fn handle_tunnel(s: &Server, req: &Request) -> Response {
    let mut r = tunnel_route(s, req);
    for (k, v) in [("Cache-Control", "no-store"), ("Referrer-Policy", "no-referrer"), ("X-Content-Type-Options", "nosniff"), ("X-Frame-Options", "DENY")] {
        if !r.headers.iter().any(|(h, _)| h.eq_ignore_ascii_case(k)) {
            r.headers.push((k.into(), v.into()));
        }
    }
    r
}
fn tunnel_route(s: &Server, req: &Request) -> Response {
    let expired = || Response::json(403, &json!({ "error": "This link has expired. Scan the QR code in Settings → Phone remote again.", "expired": true }));
    let tunnel = s.parts().tunnel;
    let token = |v: Option<&str>| tunnel.is_token(v.unwrap_or(""));
    let web = |f: &str| s.root_dir().join("web").join(f);
    let code = || tunnel.is_pictures_code(req.query("c").unwrap_or(""));
    let ended = || Response::json(403, &json!({ "error": "This link has ended. Scan the QR code again.", "ended": true }));
    let remote = tunnel.status().get("state").and_then(Value::as_str) == Some("on");
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/add") => return s.send_page(&web("add.html"), "no-store", As::Adder),
        ("GET", "/api/pictures/hello") => return if code() { ok() } else { ended() },
        ("GET", "/api/pictures/list") => return if code() { s.shared_list(req) } else { ended() },
        ("GET", "/api/pictures/one") => return if code() { s.shared_picture(req) } else { ended() },
        ("POST", "/api/pictures/add") => {
            if !code() {
                return ended();
            }
            return s.phone_picture(req);
        }
        ("GET", "/mic") => return s.send_page(&web("mic.html"), "no-store", As::Adder),
        ("GET", "/api/mic/hello") => {
            let on = tunnel.is_mic_code(req.query("c").unwrap_or(""));
            return if on { Response::ok(&s.mic_hello(req.query("by").unwrap_or(""))) } else { ended() };
        }
        ("GET", "/i18n.js") => {}
        ("GET", "/") if !remote => return Response::new(302, "text/plain", Vec::new()).header("Location", "/add"),
        // (a remote still open on a phone is told, as with an old link)
        (_, p) if !remote => return if p.starts_with("/api/remote") { expired() } else { not_found() },
        _ => {}
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") => Response::new(302, "text/plain", Vec::new()).header("Location", "/remote"),
        ("GET", "/remote") => s.send_page(&web("remote.html"), "no-store", As::Page),
        ("GET", "/i18n.js") => Response::file(web("i18n.js"), mime(Path::new("i18n.js"))).header("Cache-Control", "no-cache"),
        ("GET", "/qr.js") => Response::file(web("qr.js"), mime(Path::new("qr.js"))).header("Cache-Control", "no-cache"),
        // the viewer: no code (it only follows along); the remote needs the code from the QR code
        ("GET", "/viewer") => s.send_page(&web("remote.html"), "no-store", As::Viewer),
        ("POST", "/api/viewer") => s.viewer_action(&req.json(), true),
        ("GET", "/api/viewer/picture") => s.viewer_picture(req.query("k").unwrap_or("")),
        ("POST", "/api/remote") => {
            let b = req.json();
            if !token(b.get("pin").map(|p| js::string(Some(p))).as_deref().filter(|_| js::truthy(b.get("pin")))) {
                return expired();
            }
            s.remote_action(&obj(b), None)
        }
        ("POST", "/api/remote/voice") => {
            if !token(req.query("pin")) {
                return expired();
            }
            if req.body.len() as f64 > 4e6 {
                return Response::error(413, "That recording is too long.");
            }
            s.remote_voice(&req.body, req.header("content-type").unwrap_or(""))
        }
        // pictures from the phone, and the small ones for its list (13 Dec 2026)
        ("POST", "/api/remote/image") => {
            if !token(req.query("pin")) {
                return expired();
            }
            s.save_image_upload(&req.body, req.header("x-file-name"), req.header("content-type"), " (from the phone)")
        }
        ("GET", "/api/remote/thumb") => {
            if !token(req.query("pin")) {
                return expired();
            }
            s.thumb(req.query("name").map(|n| json!(n)).as_ref())
        }
        ("GET", "/api/remote/slide") => {
            if !token(req.query("pin")) {
                return expired();
            }
            slide_for_phone(s, req)
        }
        _ => not_found(),
    }
}
fn slide_for_phone(s: &Server, req: &Request) -> Response {
    let q = |k: &str| req.query(k).unwrap_or("");
    s.deck_slide_for_phone(q("d"), q("i").parse().unwrap_or(0), q("w").parse().unwrap_or(640))
}

impl Server {
    pub(crate) fn history_day_ok(&self, d: &str) -> bool {
        let b = d.as_bytes();
        b.len() == 10 && b[4] == b'-' && b[7] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    }
    pub(crate) fn screen_now(&self) -> Value {
        Value::Object(lk(&self.st).screen.clone())
    }

    /// `GET /api/status`
    pub fn status(&self) -> Value {
        let english: Map<String, Value> = bible::ENGLISH_BUILT_IN.iter().map(|(v, k)| (v.to_string(), json!(self.have_bible(k)))).collect();
        let port = self.http_port();
        let ips = crate::http::lan_addresses();
        let https = self.https_port();
        json!({
            "version": crate::VERSION,
            "desktop": self.desktop(),
            "bibles": { "ar": if self.have_bible("arFull") { json!("full") } else if self.have_bible("arPlain") { json!("plain") } else { Value::Null },
                "en": self.have_bible("en") },
            "english": english,
            "speech": self.speech_engine().status(),
            "addresses": ips.iter().map(|ip| format!("http://{ip}:{port}")).collect::<Vec<_>>(),
            "secureAddresses": https.map(|h| ips.iter().map(|ip| format!("https://{ip}:{h}")).collect::<Vec<_>>()).unwrap_or_default(),
        })
    }

    /// `POST /api/hymn`: a hymn was heard: from the playlists (and whether it started by itself), or looked up in the
    /// video database
    pub fn post_hymn(&self, b: &Value) {
        let t = js::slice(&js::str_or(b.get("title"), ""), 120);
        let heard = js::slice(&js::str_or(b.get("heard"), ""), 80);
        let how = js::slice(&js::str_or(b.get("how"), ""), 12);
        // the song (Tasbe7na's) whose title or line the name is
        let song = js::truthy(b.get("song")).then(|| js::slice(&js::string(b.get("song")), 120));
        let mine = js::truthy(b.get("mine"));
        let played = js::truthy(b.get("played"));
        let id = js::truthy(b.get("id")).then(|| js::slice(&js::string(b.get("id")), 20));
        let found = js::number(b.get("found"));
        let found = if found.is_nan() { 0.0 } else { found };
        let mut h = Map::new();
        js::put(&mut h, "id", id.clone().map(Value::String));
        h.insert("title".into(), json!(t));
        h.insert("heard".into(), json!(heard));
        h.insert("how".into(), json!(how));
        h.insert("played".into(), json!(played));
        h.insert("mine".into(), json!(mine));
        js::put(&mut h, "found", (!mine).then(|| js::num(found)));
        js::put(&mut h, "song", song.clone().map(Value::String));
        self.history("hymn", h);
        if mine {
            if let Some(id) = &id {
                let mut st = lk(&self.st);
                Server::add_found(&mut st, obj(json!({ "k": "song", "key": format!("s:{id}"), "id": id, "title": t, "played": played })));
            }
        }
        let line = if mine {
            format!("{t}  (heard “{heard}”; {how}; {})", if played { "played by itself" } else { "card only" })
        } else {
            format!("“{heard}”  ({how}; not in the playlists; {}video database: {})", song.map(|s| format!("the song «{s}»; ")).unwrap_or_default(),
                if found != 0.0 { format!("{} found, first: {t}", js::num_string(found)) } else { "nothing".into() })
        };
        self.log_line("hymn", &line);
    }

    /// `POST /api/card`: a console found a verse (the record of the service: what was found, and whether it went up by
    /// itself)
    pub fn post_card(&self, b: &Value) {
        let s100 = |k: &str| js::slice(&js::str_or(b.get(k), ""), 100);
        let source = js::slice(&js::str_or(b.get("source"), ""), 20);
        // why it stayed a card although the settings would put it up
        let held = js::truthy(b.get("held")).then(|| js::slice(&js::string(b.get("held")), 100));
        let mut h = Map::new();
        h.insert("label".into(), json!(s100("label")));
        h.insert("labelEn".into(), json!(s100("labelEn")));
        js::put(&mut h, "ref", b.get("ref").cloned());
        h.insert("source".into(), json!(source));
        for k in ["auto", "partial", "probable"] {
            h.insert(k.into(), json!(js::truthy(b.get(k))));
        }
        js::put(&mut h, "held", held.clone().map(Value::String));
        js::put(&mut h, "match", b.get("match").cloned());
        js::put(&mut h, "again", js::truthy(b.get("again")).then(|| json!(true)));
        self.history("card", h);
        let m = b.get("match").filter(|m| m.is_object());
        let how = m.map(|m| {
            let hits = js::number(m.get("hits"));
            let block = js::number(m.get("block"));
            format!("; {}{} words{}{}", if js::truthy(m.get("second")) { "second look, " } else { "" }, js::num_string(if hits.is_nan() || hits == 0.0 { 0.0 } else { hits }),
                if js::truthy(m.get("fuzzy")) { ", some heard differently" } else { "" },
                if block.is_nan() || block == 0.0 { String::new() } else { format!(", {} in a row", js::num_string(block)) })
        }).unwrap_or_default();
        // via: how the song was found, when not the usual way; again: a song heard again, its card brought back to the top
        let via = if js::truthy(b.get("via")) { format!(", {}", js::slice(&js::string(b.get("via")), 80)) } else { String::new() };
        let name = js::slice(&(if js::truthy(b.get("labelEn")) { js::string(b.get("labelEn")) } else { js::str_or(b.get("label"), "") }), 100);
        let end = if js::truthy(b.get("again")) {
            "heard again: its card back at the top".to_string()
        } else if js::truthy(b.get("auto")) {
            "went up".to_string()
        } else {
            format!("card only{}", held.map(|h| format!(": {h}")).unwrap_or_default())
        };
        self.log_line("card", &format!("{name}  ({source}{}{}{via}{how}; {end})", if js::truthy(b.get("probable")) { ", not sure" } else { "" },
            if js::truthy(b.get("partial")) { ", from words still being said" } else { "" }));
        let r = b.get("ref").filter(|r| js::truthy(Some(r))).cloned().unwrap_or(json!({}));
        let num = |k: &str| js::pos_int(r.get(k));
        if let (Some(bk), Some(ch)) = (num("book"), num("chapter")) {
            let (v, e) = (num("verse"), num("verseEnd"));
            let key = format!("v:{bk}:{ch}:{}:{}", v.map_or("null".into(), |x| x.to_string()), e.map_or("null".into(), |x| x.to_string()));
            let f = json!({ "k": "verse", "key": key, "label": s100("label"), "labelEn": s100("labelEn"),
                "ref": { "book": bk, "chapter": ch, "verse": v, "verseEnd": e }, "source": source, "auto": js::truthy(b.get("auto")),
                "probable": js::truthy(b.get("probable")) });
            Server::add_found(&mut lk(&self.st), obj(f));
        }
    }

    /// `POST /api/found/song`: a song card of the console, for the phone's "Found" list: the song's words (PowerPoint:
    /// its id, title and the slide heard) and its videos, to choose from there. Sent again when the card gets more (its
    /// song named a sentence later, YouTube's videos): the same key, so it replaces the one before.
    pub fn post_found_song(&self, b: &Value) {
        let l = b.get("lyric").filter(|l| l.is_object());
        let lyric = l.and_then(|l| {
            let id = match l.get("id") {
                Some(Value::Number(n)) if n.as_f64().is_some_and(f64::is_finite) => Value::Number(n.clone()),
                Some(Value::String(s)) if !s.is_empty() => json!(js::slice(s, 40)),
                _ => return None,
            };
            let src = l.get("src").and_then(Value::as_f64).filter(|f| *f == f.trunc()).map_or(json!(0), js::num);
            Some(json!({ "id": id, "title": js::slice(&js::str_or(l.get("title"), ""), 200), "src": src }))
        });
        let songs = remote::clean_songs(b.get("songs"));
        let heard = js::slice(&js::str_or(b.get("heard"), ""), 120);
        if lyric.is_some() || !songs.is_empty() {
            let key = js::slice(&(if js::truthy(b.get("key")) { js::string(b.get("key")) } else { format!("h:{heard}") }), 140);
            let f = json!({ "k": "songs", "key": key, "heard": heard, "how": js::slice(&js::str_or(b.get("how"), ""), 12), "lyric": lyric, "songs": songs });
            Server::add_found(&mut lk(&self.st), obj(f));
        }
    }

    /// `POST /api/lyrics/show`: the words of a song on the screen, a slide at a time
    pub fn show_lyrics(&self, b: &Value) -> Response {
        let list = |k: &str| -> Vec<Value> {
            b.get(k).and_then(Value::as_array).map(|a| a.iter().map(|x| js::slice(&js::string(Some(x)), 300)).filter(|x| !x.is_empty()).take(12).map(Value::String).collect())
                .unwrap_or_default()
        };
        let lines = list("lines");
        if lines.is_empty() {
            return Response::error(400, "No words to show.");
        }
        // (next: the first lines of the slide after it, for the phone's "Next" and its Translate tab)
        let next = list("next");
        let nz = |k: &str| {
            let n = js::number(b.get(k));
            js::num(if n.is_nan() || n == 0.0 { 0.0 } else { n.max(0.0) })
        };
        let mut song = Map::new();
        js::put(&mut song, "id", b.get("id").cloned());
        song.insert("title".into(), json!(js::slice(&js::str_or(b.get("title"), ""), 200)));
        song.insert("slide".into(), nz("slide"));
        song.insert("total".into(), nz("total"));
        song.insert("tag".into(), json!(js::slice(&js::str_or(b.get("tag"), ""), 40)));
        song.insert("lines".into(), Value::Array(lines));
        song.insert("next".into(), Value::Array(next));
        // (for Tasbe7na's look: the sign before the part, the chorus, where what is sung again begins and ends)
        if let Some(l) = b.get("look").filter(|l| l.is_object()) {
            let marks: Vec<Value> = l.get("marks").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]).iter().take(40)
                .filter_map(|m| Some(json!([m.get(0)?.as_u64()?, m.get(1)?.as_u64()?, m.get(2)?.as_u64()?]))).collect();
            song.insert("look".into(), json!({ "lead": js::slice(&js::str_or(l.get("lead"), ""), 8), "chorus": js::truthy(l.get("chorus")), "marks": marks }));
        }
        let why = js::slice(&js::str_or(b.get("why"), "operator"), 30);
        self.locked(|st, fx| {
            // (all: every line of the song, for the model on this computer to listen out for: phraseList)
            if let Some(Value::Array(all)) = b.get("all") {
                let all = Value::Array(all.iter().map(|x| json!(js::slice(&js::string(Some(x)), 300))).collect());
                crate::phrases::remember_song(&mut st.shown_songs, b.get("id"), Some(&all), crate::disk::now_ms());
            }
            self.set_screen_in(st, fx, obj(json!({ "type": "lyrics", "song": song })), &why);
        });
        ok()
    }

    /// `POST /api/video/status`: the display's report on the video (for the phone's progress bar); a video that ended
    /// leaves the screen
    pub fn video_status(&self, b: &Value) {
        self.broadcast("video-status", b);
        let state = b.get("state").and_then(Value::as_str).unwrap_or("");
        // (in the log too: on 22 Dec 2026 the banner was the only place that said why no video played)
        if state == "error" || state == "blocked" {
            self.log_line("video", &format!("not playing ({}): {}", js::string(b.get("id")), js::slice(&js::string(b.get("message")), 300)));
        }
        self.locked(|st, fx| {
            if js::truthy(b.get("id")) && (state == "playing" || state == "paused") {
                let n = |k: &str| {
                    let f = js::number(b.get(k));
                    js::num(if f.is_nan() { 0.0 } else { f.max(0.0) })
                };
                st.video_status = Some(json!({ "id": js::string(b.get("id")), "playing": state == "playing", "time": n("time"), "duration": n("duration"),
                    "at": crate::disk::now_ms() }));
            }
            let on = st.screen.get("type").and_then(Value::as_str) == Some("video")
                && js::strict_eq(st.screen.get("video").and_then(|v| v.get("id")), b.get("id"));
            if state == "ended" && on {
                self.set_screen_in(st, fx, obj(json!({ "type": "clear" })), "video-ended");
            }
        });
    }

    /// `POST /api/upload`: a recording to test with
    pub fn upload(&self, body: &[u8], file_name: Option<&str>) -> Response {
        let raw = file_name.unwrap_or("recording");
        let clean: String = raw.chars().map(|c| if c.is_ascii_alphanumeric() || "_.- ()".contains(c) || ('\u{0600}'..='\u{06FF}').contains(&c) { c } else { '_' }).collect();
        let name = js::slice_end(&clean, 120);
        let dir = self.data_dir().join("uploads");
        let _ = std::fs::create_dir_all(&dir);
        let name = percent_encoding::percent_decode_str(&name).decode_utf8_lossy().into_owned();
        let dest = dir.join(format!("{}-{}", crate::disk::now_ms(), name.replace(['/', '\\'], "_")));
        match std::fs::write(&dest, body) {
            Ok(()) => Response::ok(&json!({ "path": dest.to_string_lossy() })),
            Err(e) => Response::error(500, &e.to_string()),
        }
    }

    // ---- set prayers and formulas (data\phrases.json; the built-in list until it is changed)

    fn phrases_file(&self) -> PathBuf {
        self.data_dir().join("phrases.json")
    }
    /// `loadPhrases()`
    pub fn load_phrases(&self) -> Value {
        let list = std::fs::read_to_string(self.phrases_file()).ok()
            .and_then(|t| serde_json::from_str::<Value>(t.strip_prefix('\u{FEFF}').unwrap_or(&t)).ok());
        // the Lord's Prayer as it was built in until 3.4.3 (on the screen by itself), saved unchanged in a list of the
        // church's own: as it is built in now (a card, never on the screen by itself)
        if let Some(Value::Array(list)) = list {
            let defaults = default_phrases();
            let now = defaults.as_array().and_then(|d| d.iter().find(|p| p.get("ref").and_then(Value::as_str) == Some("Matthew 6:9-13"))).cloned();
            return Value::Array(list.into_iter().map(|p| {
                if p.get("text").and_then(Value::as_str) == Some(aca_quotes::LORDS_PRAYER_BEFORE) && p.get("action").and_then(Value::as_str) == Some("show") {
                    if let Some(Value::Object(mut n)) = now.clone() {
                        n.insert("off".into(), json!(js::truthy(p.get("off"))));
                        return Value::Object(n);
                    }
                }
                p
            }).collect());
        }
        default_phrases()
    }
    fn phrases_answer(&self) -> Value {
        json!({ "phrases": self.load_phrases(), "custom": self.phrases_file().exists() })
    }
    /// `POST /api/phrases`: the church's own list (each phrase's verse checked), or back to the built-in one
    pub fn post_phrases(&self, b: &Value) -> Response {
        if js::truthy(b.get("reset")) {
            let _ = std::fs::remove_file(self.phrases_file());
        } else {
            let mut list: Vec<Map<String, Value>> = Vec::new();
            for x in b.get("phrases").and_then(Value::as_array).map(|a| a.iter().take(80).collect::<Vec<_>>()).unwrap_or_default() {
                let text = js::slice(js::trim(&js::str_or(x.get("text"), "")), 300);
                let action = match x.get("action").and_then(Value::as_str) {
                    Some(a @ ("ignore" | "card" | "show")) => a,
                    _ => "ignore",
                };
                if text.is_empty() {
                    continue;
                }
                list.push(obj(json!({ "text": text, "action": action, "ref": js::slice(js::trim(&js::str_or(x.get("ref"), "")), 60), "off": js::truthy(x.get("off")) })));
            }
            let bible = self.remote_bible();
            for x in &mut list {
                if x.get("action").and_then(Value::as_str) == Some("ignore") {
                    x.shift_remove("ref");
                    continue;
                }
                if let Some(bible) = &bible {
                    let r = js::str_or(x.get("ref"), "");
                    let ok = aca_text::parse_query(&r, Some(bible)).is_some_and(|p| p.verse.is_some() && bible.valid(p.book as i64, p.chapter, p.verse));
                    if !ok {
                        return Response::error(400, &format!("“{}” is not a verse. Write it like John 3:16 or متى ٦: ٩-١٣.", if r.is_empty() { "(empty)".to_string() } else { r }));
                    }
                }
            }
            let _ = std::fs::create_dir_all(self.data_dir());
            let list = Value::Array(list.into_iter().map(Value::Object).collect());
            if let Err(e) = std::fs::write(self.phrases_file(), js::pretty(&list, 1)) {
                return Response::error(500, &format!("Could not save: {e}"));
            }
        }
        self.broadcast("phrases", &self.load_phrases());
        Response::ok(&self.phrases_answer())
    }
}

/// engine.js `DEFAULT_PHRASES`, from the quote rules (aca-quotes)
fn default_phrases() -> Value {
    aca_quotes::default_phrases_json()
}

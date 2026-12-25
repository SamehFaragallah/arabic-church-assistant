//! A stand-in for the app's server on 127.0.0.1 (every request kept, answers by route), a way to run the console's
//! tasks to their end without a window, and `Page`: the console drawn and clicked with none.
#![allow(dead_code)]
use aca_client::{Client, Event};
use aca_console::{Brain, Console, Message, NoBrain, NoShell, Shell};
use iced::Task;
use iced::futures::StreamExt;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub type Log = Arc<Mutex<Vec<(String, String, Value)>>>;
/// a route's answer: status and body (JSON, or bytes as they are)
pub enum Answer {
    Json(u16, Value),
    Bytes(Vec<u8>),
}
pub type Router = Arc<dyn Fn(&str, &str, &Value) -> Option<Answer> + Send + Sync>;

pub struct Stand {
    pub base: String,
    pub log: Log,
    /// each request's X-File-Name header (path, the name decoded)
    pub names: Arc<Mutex<Vec<(String, String)>>>,
    /// the files sent with one (path, their bytes)
    pub files: Arc<Mutex<Vec<(String, Vec<u8>)>>>,
}
impl Stand {
    pub fn bodies(&self, path: &str) -> Vec<Vec<u8>> {
        self.files.lock().map(|l| l.iter().filter(|f| f.0 == path).map(|f| f.1.clone()).collect()).unwrap_or_default()
    }
    pub fn file_names(&self) -> Vec<(String, String)> {
        self.names.lock().map(|l| l.clone()).unwrap_or_default()
    }
    /// the requests so far: (method, path with its query, body)
    pub fn requests(&self) -> Vec<(String, String, Value)> {
        self.log.lock().map(|l| l.clone()).unwrap_or_default()
    }
    pub fn clear(&self) {
        if let Ok(mut l) = self.log.lock() {
            l.clear();
        }
    }
    /// the bodies POSTed to a path (its query left out)
    pub fn posts(&self, path: &str) -> Vec<Value> {
        self.requests().into_iter().filter(|(m, p, _)| m == "POST" && p.split('?').next() == Some(path)).map(|x| x.2).collect()
    }
    pub fn gets(&self, path: &str) -> Vec<String> {
        self.requests().into_iter().filter(|(m, p, _)| m == "GET" && p.split('?').next() == Some(path)).map(|x| x.1).collect()
    }
}

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}
pub fn bible_bytes(name: &str) -> Vec<u8> {
    std::fs::read(root().join("data").join(name)).expect("the Bible files in data/")
}

/// The usual answers of the server; `extra` answers first.
pub fn stand(extra: Router) -> Stand {
    let server = tiny_http::Server::http("127.0.0.1:0").expect("a port");
    let port = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(0);
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let l2 = log.clone();
    let names = Arc::new(Mutex::new(Vec::new()));
    let n2 = names.clone();
    let files = Arc::new(Mutex::new(Vec::new()));
    let f2 = files.clone();
    let ar = Arc::new(bible_bytes("ar_vandyke.json"));
    let kjv = Arc::new(bible_bytes("en_kjv.json"));
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let method = req.method().to_string();
            let url = req.url().to_string();
            if let Some(h) = req.headers().iter().find(|h| h.field.equiv("X-File-Name")) {
                let raw = h.value.as_str().to_string();
                let bytes: Vec<u8> = {
                    let b = raw.as_bytes();
                    let mut out = Vec::new();
                    let mut i = 0;
                    while i < b.len() {
                        if b[i] == b'%' && i + 2 < b.len() {
                            if let Ok(x) = u8::from_str_radix(&raw[i + 1..i + 3], 16) {
                                out.push(x);
                                i += 3;
                                continue;
                            }
                        }
                        out.push(b[i]);
                        i += 1;
                    }
                    out
                };
                if let Ok(mut l) = n2.lock() {
                    l.push((url.clone(), String::from_utf8_lossy(&bytes).to_string()));
                }
            }
            let mut bytes = Vec::new();
            let _ = req.as_reader().read_to_end(&mut bytes);
            let body = String::from_utf8_lossy(&bytes).to_string();
            if req.headers().iter().any(|h| h.field.equiv("X-File-Name")) {
                if let Ok(mut l) = f2.lock() {
                    l.push((url.clone(), bytes));
                }
            }
            let bj: Value = serde_json::from_str(&body).unwrap_or(if body.is_empty() { Value::Null } else { json!({ "_bytes": body.len() }) });
            if let Ok(mut l) = l2.lock() {
                l.push((method.clone(), url.clone(), bj.clone()));
            }
            let path = url.split('?').next().unwrap_or("").to_string();
            let ans = extra(&method, &url, &bj).unwrap_or_else(|| match (method.as_str(), path.as_str()) {
                ("GET", "/api/bible/ar") => Answer::Bytes(ar.to_vec()),
                ("GET", "/api/bible/en") => Answer::Bytes(kjv.to_vec()),
                ("GET", "/api/settings") => Answer::Json(200, json!({ "listenLang": "ar", "uiLang": "en" })),
                ("GET", "/api/model") => Answer::Json(200, json!({ "state": "ready" })),
                ("GET", "/api/status") => Answer::Json(200, json!({ "addresses": ["http://192.168.1.20:5050"], "english": { "kjv": true } })),
                ("GET", "/api/lyrics/status") => Answer::Json(200, json!({ "have": true, "importing": false, "error": null })),
                ("GET", "/api/lyrics") => Answer::Json(200, lyrics_fixture()),
                ("GET", "/api/song-passes") => Answer::Json(200, json!({ "songs": {} })),
                ("GET", "/api/songs") => Answer::Json(200, songs_fixture()),
                ("GET", "/api/images") => Answer::Json(200, json!({ "images": [] })),
                ("GET", "/api/links") => Answer::Json(200, json!({ "links": [] })),
                (_, "/api/pictures/link") => Answer::Json(200, json!({ "state": "on", "message": "", "url": "https://quiet-river.trycloudflare.com/add#abc", "lan": "http://192.168.1.20:5050/add" })),
                ("GET", "/api/history") => Answer::Json(200, json!({ "days": [], "today": "2026-12-21" })),
                ("GET", "/api/youtube/search") => Answer::Json(200, json!({ "items": [] })),
                ("POST", "/api/back") => Answer::Json(200, json!({ "ok": false })),
                ("POST", "/api/plan") => Answer::Json(200, json!({ "items": bj.get("items").cloned().unwrap_or(json!([])) })),
                ("POST", _) => Answer::Json(200, json!({ "ok": true })),
                _ => Answer::Json(404, json!({ "error": "Not found" })),
            });
            let resp = match ans {
                Answer::Json(st, v) => tiny_http::Response::from_data(v.to_string().into_bytes())
                    .with_status_code(st)
                    .with_header(tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).expect("header")),
                Answer::Bytes(b) => tiny_http::Response::from_data(b).with_status_code(200),
            };
            let _ = req.respond(resp);
        }
    });
    Stand { base: format!("http://127.0.0.1:{port}"), log, names, files }
}
pub fn no_extra() -> Router {
    Arc::new(|_, _, _| None)
}

/// a console on the stand-in, started (its Bible loaded and indexed)
pub fn console(st: &Stand) -> Console {
    console_with(st, Arc::new(NoShell), Box::new(NoBrain))
}
pub fn console_with(st: &Stand, shell: Arc<dyn Shell>, brain: Box<dyn Brain>) -> Console {
    let mut c = Console::new(Client::new(&st.base), shell, brain);
    let t = c.start();
    run(&mut c, t);
    c
}

/// Three songs as /api/lyrics gives them: [id, title, author, [[kind, [[line, …], …]], …]]
pub fn lyrics_fixture() -> Value {
    json!({ "songs": [
        [101, "اشتياق قلبي", "فريق التسبيح", [
            [0, [["اشتياق قلبي أن أراك", "يا يسوع المسيح"], ["في حضرتك أحيا ×2"]]],
            [1, [["هللويا هللويا", "لك المجد ×2"]]],
            [0, [["أنت الراعي الصالح", "تقود خطواتي"]]]
        ]],
        [102, "أبانا الذي في السموات", "", [
            [null, [["أبانا الذي في السموات", "ليتقدس اسمك"], ["ليأت ملكوتك", "لتكن مشيئتك"]]]
        ]],
        [103, "ربي يسوع", "ترانيم", [
            [0, [["ربي يسوع أحبك", "من كل قلبي"]]],
            [1, [["مجدا لاسمك", "يا رب الجنود"]]]
        ]]
    ], "passes": {} })
}
/// The video database as /api/songs gives it
pub fn songs_fixture() -> Value {
    json!({ "sources": [
        { "id": "s1", "kind": "channel", "url": "https://www.youtube.com/@taraokej", "title": "Taraoke.j", "fetchedAt": 0, "error": "", "count": 3 }
    ], "videos": [
        ["tk1", "ترنيمة اشتياق قلبي - كلمات", 0],
        ["tk2", "ترنيمة ربي يسوع | كلمه ولحن", 0],
        ["tk3", "ترنيمة أبانا الذي في السموات", 0]
    ] })
}
/// Our playlists as the 'videos' event gives them
pub fn library_fixture() -> Value {
    json!({ "playlists": [
        { "id": "p1", "url": "https://www.youtube.com/playlist?list=PL1", "title": "ترانيم الأحد", "videos": [
            { "id": "v1", "title": "ترنيمة أبانا الذي في السموات", "duration": "4:05", "channel": "كنيسة الرجاء" },
            { "id": "v2", "title": "ترنيمة ربي يسوع أحبك", "duration": "3:20", "channel": "كنيسة الرجاء" }
        ] }
    ] })
}

/// A Shell that answers what a test sets, and keeps what it was asked
#[derive(Default)]
pub struct TestShell {
    pub song_db: Mutex<Option<PathBuf>>,
    pub images: Mutex<Vec<PathBuf>>,
    pub clipboard: Mutex<Option<(String, Vec<u8>)>>,
    /// what it did: "external <url>", "folder <which>", "browser <path>", "settings <part>", "saved <name> <bytes>", "display"
    pub did: Mutex<Vec<String>>,
    pub saved: Mutex<Vec<(String, Vec<u8>)>>,
}
impl TestShell {
    pub fn did(&self) -> Vec<String> {
        self.did.lock().map(|l| l.clone()).unwrap_or_default()
    }
    fn note(&self, s: String) {
        if let Ok(mut l) = self.did.lock() {
            l.push(s);
        }
    }
}
impl Shell for TestShell {
    fn open_external(&self, url: &str) {
        self.note(format!("external {url}"));
    }
    fn open_in_browser(&self, path: &str) {
        self.note(format!("browser {path}"));
    }
    fn open_settings(&self, part: &str) {
        self.note(format!("settings {part}"));
    }
    fn open_folder(&self, which: &str) {
        self.note(format!("folder {which}"));
    }
    fn open_display(&self) {
        self.note("display".into());
    }
    fn youtube_sign_in(&self) {
        self.note("youtube sign-in".into());
    }
    fn pick_song_db(&self) -> Option<PathBuf> {
        self.song_db.lock().ok().and_then(|x| x.clone())
    }
    fn pick_images(&self) -> Vec<PathBuf> {
        self.images.lock().map(|x| x.clone()).unwrap_or_default()
    }
    fn clipboard_image(&self) -> Option<(String, Vec<u8>)> {
        self.clipboard.lock().ok().and_then(|x| x.clone())
    }
    fn save_file(&self, name: &str, bytes: &[u8]) -> bool {
        self.note(format!("saved {name} {}", bytes.len()));
        if let Ok(mut l) = self.saved.lock() {
            l.push((name.to_string(), bytes.to_vec()));
        }
        true
    }
    /// a small picture of its own colour for each video
    fn video_thumb(&self, id: &str) -> Option<Vec<u8>> {
        let h = id.bytes().fold(0x811c9dc5u32, |a, b| (a ^ b as u32).wrapping_mul(0x01000193));
        let (r, g, b) = ((h & 0x7f) as u8 + 40, ((h >> 11) & 0x7f) as u8 + 40, ((h >> 22) & 0x7f) as u8 + 60);
        let img = image::RgbImage::from_fn(320, 180, |x, y| {
            let f = (x + y) as f32 / 500.0;
            image::Rgb([(r as f32 * (1.0 - f * 0.5)) as u8, (g as f32 * (1.0 - f * 0.3)) as u8, (b as f32 * (0.6 + f * 0.4)) as u8])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
        Some(out.into_inner())
    }
}

/// a task and every task its messages make, to their end
pub fn run(c: &mut Console, t: Task<Message>) {
    let mut queue = vec![t];
    let mut rounds = 0;
    while let Some(t) = queue.pop() {
        rounds += 1;
        assert!(rounds < 10_000, "tasks without end");
        let Some(stream) = iced_runtime::task::into_stream(t) else { continue };
        let outs: Vec<Message> = iced::futures::executor::block_on(
            stream.filter_map(|a| async move {
                match a {
                    iced_runtime::Action::Output(m) => Some(m),
                    // (a picture made ready to be drawn: there is no window here to do it)
                    iced_runtime::Action::Image(iced_runtime::image::Action::Allocate(_, tx)) => {
                        let _ = tx.send(Err(iced::advanced::image::Error::Unsupported));
                        None
                    }
                    _ => None,
                }
            }).collect(),
        );
        for m in outs {
            queue.push(c.update(m));
        }
    }
}
/// a message through update(), and what it starts
pub fn act(c: &mut Console, m: Message) {
    let t = c.update(m);
    run(c, t);
}
/// an event of the server's stream
pub fn event(c: &mut Console, name: &str, data: Value) {
    act(c, Message::Event(Event { name: name.into(), data }));
}
/// every timer due now
pub fn timers(c: &mut Console) {
    act(c, Message::Tick(std::time::Instant::now() + std::time::Duration::from_secs(30)));
}

/// A Brain that gives back the acts a test queues (on the next sentence heard) and notes what it was handed
#[derive(Default)]
pub struct TestBrain {
    pub next: Arc<Mutex<Vec<aca_console::Act>>>,
    pub log: Arc<Mutex<Vec<String>>>,
}
impl TestBrain {
    fn note(&self, s: String) {
        if let Ok(mut l) = self.log.lock() {
            l.push(s);
        }
    }
}
impl Brain for TestBrain {
    fn lyrics(&mut self, songs: Arc<aca_console::Lyrics>, slides: Arc<aca_quotes::FuzzyQuoteIndex>, _passes: &Value) {
        self.note(format!("lyrics {} {}", songs.songs.len(), slides.size()));
    }
    fn church_passes(&mut self, _p: &Value) {
        self.note("church".into());
    }
    fn playlists(&mut self, v: &[aca_console::Vid]) {
        self.note(format!("playlists {}", v.len()));
    }
    fn video_db(&mut self, _i: Arc<aca_songs::SongIndex>) {
        self.note("video_db".into());
    }
    fn final_text(&mut self, text: &str, _late: bool, _seg: Option<f64>, _now: f64) -> aca_console::Heard {
        self.note(format!("final {text}"));
        let acts = self.next.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default();
        aca_console::Heard { acts, ..aca_console::Heard::default() }
    }
}
/// what a TestBrain was handed so far
pub fn brain_log(l: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    l.lock().map(|x| x.clone()).unwrap_or_default()
}

/// a picture of its own colour (PNG), w × h
pub fn png(w: u32, h: u32, seed: u8) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x * 255 / w.max(1)) as u8 ^ seed, (y * 255 / h.max(1)) as u8, 120u8.wrapping_add(seed)]));
    let mut out = std::io::Cursor::new(Vec::new());
    let _ = image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Png);
    out.into_inner()
}

/// a service's record as /api/history/day gives it
pub fn history_rows() -> Value {
    let t0 = 1_766_329_200_000.0_f64; // 21 Dec 2026, 3:00 PM (UTC)
    let at = |m: f64| t0 + m * 60_000.0;
    json!({ "day": "2026-12-21", "rows": [
        { "type": "heard", "t": at(0.0), "text": "نقرأ معا من انجيل يوحنا الاصحاح الثالث", "rec": "2026-12-21 15-00.ogg", "at": 12.5 },
        { "type": "shown", "t": at(1.0), "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16", "ref": { "book": 43, "chapter": 3, "verse": 16, "verseEnd": null }, "why": "auto-reference" },
        { "type": "song", "t": at(5.0), "id": 101, "title": "اشتياق قلبي", "slide": 0, "why": "operator" },
        { "type": "song", "t": at(6.0), "id": 101, "title": "اشتياق قلبي", "slide": 1, "why": "arrows" },
        { "type": "video", "t": at(9.0), "id": "v1", "title": "ترنيمة أبانا الذي في السموات", "why": "auto-video" },
        { "type": "clear", "t": at(13.0), "why": "console" },
        { "type": "shown", "t": at(20.0), "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16", "ref": { "book": 43, "chapter": 3, "verse": 16, "verseEnd": null }, "why": "card" },
        { "type": "image", "t": at(25.0), "name": "cross.jpg", "why": "operator" },
        { "type": "message", "t": at(30.0), "title": "أهلاً بكم", "text": "نرحب بكم في كنيسة الرجاء" },
        { "type": "link", "t": at(31.0), "kind": "viewer" },
        { "type": "heard", "t": at(32.0), "text": "لانه هكذا احب الله العالم حتى بذل ابنه الوحيد" }
    ] })
}
pub fn history_router(m: &str, path: &str) -> Option<Answer> {
    match (m, path) {
        ("GET", "/api/history") => Some(Answer::Json(200, json!({ "days": [{ "day": "2026-12-20", "shown": 3, "heard": 40 }], "today": "2026-12-21" }))),
        ("GET", "/api/history/day") => Some(Answer::Json(200, history_rows())),
        ("GET", "/api/history/export") => Some(Answer::Bytes("\u{FEFF}Arabic Church Assistant, 21 Dec 2026\n".as_bytes().to_vec())),
        _ => None,
    }
}

/// The console laid out, drawn and clicked with no window at all (iced's headless renderer), at 100 %
pub struct Page {
    pub r: iced::Renderer,
    pub cache: iced_runtime::user_interface::Cache,
    pub size: iced::Size,
    pub at: iced::mouse::Cursor,
}
struct NoClip;
impl iced::advanced::Clipboard for NoClip {
    fn read(&self, _k: iced::advanced::clipboard::Kind) -> Option<String> {
        None
    }
    fn write(&mut self, _k: iced::advanced::clipboard::Kind, _s: String) {}
}
pub fn renderer() -> iced::Renderer {
    use iced::advanced::renderer::Headless;
    iced::futures::executor::block_on(<iced::Renderer as Headless>::new(iced::Font::DEFAULT, iced::Pixels(13.0), None)).expect("a renderer")
}
impl Page {
    pub fn new(w: f32, h: f32) -> Page {
        aca_ui::fonts::load().expect("fonts");
        Page { r: renderer(), cache: Default::default(), size: iced::Size::new(w, h), at: iced::mouse::Cursor::Unavailable }
    }
    /// events to the widgets, and what they said to the console, to its end; -> when they want another frame
    pub fn events(&mut self, c: &mut Console, evs: &[iced::Event]) -> iced::window::RedrawRequest {
        let mut msgs = Vec::new();
        let mut ui = iced_runtime::UserInterface::build(c.view(), self.size, std::mem::take(&mut self.cache), &mut self.r);
        let (st, _) = ui.update(evs, self.at, &mut self.r, &mut NoClip, &mut msgs);
        self.cache = ui.into_cache();
        for m in msgs {
            act(c, m);
        }
        match st {
            iced_runtime::user_interface::State::Updated { redraw_request, .. } => redraw_request,
            iced_runtime::user_interface::State::Outdated => iced::window::RedrawRequest::NextFrame,
        }
    }
    /// a frame asked for, as a window asks: buttons take their look (hovered, off) from it, the parts that measure settle
    pub fn frame(&mut self, c: &mut Console) -> iced::window::RedrawRequest {
        self.events(c, &[iced::Event::Window(iced::window::Event::RedrawRequested(std::time::Instant::now()))])
    }
    pub fn draw(&mut self, c: &mut Console) -> image::RgbaImage {
        for _ in 0..3 {
            self.frame(c);
        }
        let mut ui = iced_runtime::UserInterface::build(c.view(), self.size, std::mem::take(&mut self.cache), &mut self.r);
        // (the last frame belongs to the widgets that are drawn)
        let mut msgs = Vec::new();
        ui.update(&[iced::Event::Window(iced::window::Event::RedrawRequested(std::time::Instant::now()))], self.at, &mut self.r, &mut NoClip, &mut msgs);
        ui.draw(&mut self.r, &aca_ui::theme::theme(), &iced::advanced::renderer::Style { text_color: aca_ui::theme::TEXT }, self.at);
        self.cache = ui.into_cache();
        let (w, h) = (self.size.width as u32, self.size.height as u32);
        let px = iced::advanced::renderer::Headless::screenshot(&mut self.r, iced::Size::new(w, h), 1.0, aca_ui::theme::BG);
        image::RgbaImage::from_raw(w, h, px).expect("pixels")
    }
    /// an operation over everything that is laid out, a menu too
    pub fn look(&mut self, c: &mut Console, op: &mut dyn iced::advanced::widget::Operation) {
        let mut ui = iced_runtime::UserInterface::build(c.view(), self.size, std::mem::take(&mut self.cache), &mut self.r);
        ui.operate(&self.r, op);
        self.cache = ui.into_cache();
    }
    /// a click there (the mouse stays there)
    pub fn click(&mut self, c: &mut Console, x: f32, y: f32) {
        use iced::mouse::{Button, Event as M};
        let position = iced::Point::new(x, y);
        self.at = iced::mouse::Cursor::Available(position);
        for e in [M::CursorMoved { position }, M::ButtonPressed(Button::Left), M::ButtonReleased(Button::Left)] {
            self.events(c, &[iced::Event::Mouse(e)]);
        }
    }
}

//! The console with this brain behind it (not the stand-in), as the program puts them together: a `Desk` drives the
//! console's `update` with the server's events (sentences, words still being said, the music meter, the screen), and a
//! stand-in for the app's server (the console's own, tests/common of aca-console) answers from the files in data/ and
//! echoes what goes up as its 'screen' event, as the real server does. Time: the console's clock is moved on 250 ms at a
//! time (`aca_console::clock_shift`), each step a `Message::BrainTick`; the brain's clock follows the times it is given.
#![allow(dead_code)]

#[path = "../../../console/tests/common/mod.rs"]
pub mod stand;
#[path = "../common/mod.rs"]
pub mod common;

use aca_brain::{AutoBrain, Clock, Prebuilt, Source};
use aca_client::Client;
use aca_console::model::{Card, Lyrics, VRef, Vid};
use aca_console::{Act, Brain, Console, Heard, Message};
use aca_quotes::FuzzyQuoteIndex;
use aca_songs::SongIndex;
use aca_text::Bible;
use serde_json::{Map, Value, json};
use stand::{Answer, Stand, TestShell, act, event, run};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

pub use common::{SONGS, WORLD, data, desk_settings};

fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The brain as the console holds it (`Box<dyn Brain>`), with a handle kept by the test (its state, `settle`) and a
/// note of the calls that are not every 250 ms
pub struct Shared {
    pub b: Arc<Mutex<AutoBrain>>,
    pub calls: Arc<Mutex<Vec<String>>>,
}
impl Shared {
    fn note(&self, s: String) {
        lk(&self.calls).push(s);
    }
}
impl Brain for Shared {
    fn bible(&mut self, ar: Arc<Bible>, fuzzy: Option<Arc<FuzzyQuoteIndex>>) {
        self.note(format!("bible {}", if fuzzy.is_some() { "+index" } else { "alone" }));
        lk(&self.b).bible(ar, fuzzy)
    }
    fn english(&mut self, bibles: Vec<Arc<Bible>>) {
        lk(&self.b).english(bibles)
    }
    fn phrases(&mut self, list: &Value) {
        lk(&self.b).phrases(list)
    }
    fn ready(&self) -> (bool, bool) {
        lk(&self.b).ready()
    }
    fn settings(&mut self, s: &Value) {
        lk(&self.b).settings(s)
    }
    fn speech_model(&mut self, m: &str) {
        lk(&self.b).speech_model(m)
    }
    fn hold(&mut self, on: bool) {
        self.note(format!("hold {on}"));
        lk(&self.b).hold(on)
    }
    fn show(&mut self, r: &VRef, why: &str) -> Option<VRef> {
        self.note(format!("show {} {why}{}", r.label_en(), if r.from { " from" } else { "" }));
        lk(&self.b).show(r, why)
    }
    fn note_card(&mut self, c: &Card) {
        lk(&self.b).note_card(c)
    }
    fn screen(&mut self, s: &Value, now: f64) -> Vec<Act> {
        lk(&self.b).screen(s, now)
    }
    fn final_text(&mut self, text: &str, late: bool, seg: Option<f64>, now: f64) -> Heard {
        lk(&self.b).final_text(text, late, seg, now)
    }
    fn interim(&mut self, text: &str, seg: Option<f64>, now: f64) -> Vec<Act> {
        lk(&self.b).interim(text, seg, now)
    }
    fn ticks(&self) -> bool {
        lk(&self.b).ticks()
    }
    fn tick(&mut self, now: f64) -> Vec<Act> {
        lk(&self.b).tick(now)
    }
    fn music(&mut self, level: &Value, now: f64) {
        lk(&self.b).music(level, now)
    }
    fn reset(&mut self) {
        self.note("reset".into());
        lk(&self.b).reset()
    }
    fn playlists(&mut self, v: &[Vid]) {
        self.note(format!("playlists {}", v.len()));
        lk(&self.b).playlists(v)
    }
    fn video_db(&mut self, i: Arc<SongIndex>) {
        self.note(format!("video_db {}", i.videos.len()));
        lk(&self.b).video_db(i)
    }
    fn lyrics(&mut self, songs: Arc<Lyrics>, slides: Arc<FuzzyQuoteIndex>, passes: &Value) {
        self.note(format!("lyrics {}", songs.songs.len()));
        lk(&self.b).lyrics(songs, slides, passes)
    }
    fn church_passes(&mut self, p: &Value) {
        lk(&self.b).church_passes(p)
    }
    fn voice_video(&mut self, text: &str) -> Option<Vid> {
        lk(&self.b).voice_video(text)
    }
    fn voice_verse(&mut self, text: &str) -> Option<VRef> {
        lk(&self.b).voice_verse(text)
    }
    fn voice_song(&mut self, text: &str) -> Option<(i64, usize)> {
        lk(&self.b).voice_song(text)
    }
    fn card_gone(&mut self, key: &str, top: Option<&str>) {
        self.note(format!("card_gone {key} top={}", top.unwrap_or("-")));
        lk(&self.b).card_gone(key, top)
    }
    fn cards_cleared(&mut self) {
        self.note("cards_cleared".into());
        lk(&self.b).cards_cleared()
    }
    fn voice_hymn(&mut self, text: &str, found: &[Vid]) -> Vec<Act> {
        self.note(format!("voice_hymn {}", found.len()));
        lk(&self.b).voice_hymn(text, found)
    }
    fn lyrics_gone(&mut self) {
        self.note("lyrics_gone".into());
        lk(&self.b).lyrics_gone()
    }
}

/// lyrics.json as the app makes it from data/songs.db (made once, in cargo's tmp folder)
pub static LYRICS_FILE: LazyLock<PathBuf> = LazyLock::new(|| {
    let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("lyrics.json");
    if !out.exists() {
        let part = out.with_extension("part.json");
        if let Err(e) = aca_media::lyrics::import(std::path::Path::new(&data("songs.db")), &part) {
            panic!("songs.db: {e}");
        }
        let _ = std::fs::rename(&part, &out);
    }
    out
});
/// /api/songs from data/songs.json and data/songs-given.json: { sources, videos: [[id, title, source], …] }
pub static VIDEO_DB: LazyLock<Value> = LazyLock::new(|| {
    let (mut sources, mut videos, mut seen) = (Vec::new(), Vec::new(), std::collections::HashSet::new());
    for f in ["songs.json", "songs-given.json"] {
        let j: Value = serde_json::from_str(&std::fs::read_to_string(data(f)).unwrap_or_default()).unwrap_or(Value::Null);
        for src in j["sources"].as_array().into_iter().flatten() {
            let si = sources.len();
            let mut s = src.clone();
            if let Some(o) = s.as_object_mut() {
                o.remove("videos");
            }
            sources.push(s);
            for v in src["videos"].as_array().into_iter().flatten() {
                let (Some(id), Some(t)) = (v[0].as_str(), v[1].as_str()) else { continue };
                if seen.insert(id.to_string()) {
                    videos.push(json!([id, t, si]));
                }
            }
        }
    }
    json!({ "sources": sources, "videos": videos })
});

/// «باركي يا نفسي الرب ولا تنسي كل حسناته» (Tasbe7na's song 461): a chorus and three verses of two slides; its video
pub const BLESS: i64 = 461;
pub const BLESS_VIDEO: &str = "SvwBjIxZozM";
pub const ANNOUNCE: &str = "والان هنرنم مع بعض ترنيمة باركي يا نفسي الرب ولا تنسي كل حسناته";
/// our playlists (the 'videos' event): the hymn above and another
pub fn our_playlists() -> Value {
    json!({ "playlists": [{ "id": "p1", "url": "https://www.youtube.com/playlist?list=PL1", "title": "Our hymns", "videos": [
        { "id": BLESS_VIDEO, "title": "باركي يا نفسي الرب ولا تنسي كل حسانته- ترانيم كلمة ولحن", "duration": "5:10", "channel": "ترانيم" },
        { "id": "QT4vbYcUCnA", "title": "امكث معي يا سيدي- ترانيم كلمة ولحن", "duration": "4:02", "channel": "ترانيم" }
    ] }] })
}

/// what the stand-in server keeps between requests: the screens (for Back) and the events it sends
#[derive(Default)]
pub struct Srv {
    pub stack: Vec<Value>,
    pub events: VecDeque<(String, Value)>,
    /// the song database taken away (Settings): /api/lyrics/status says there is none
    pub songs_gone: bool,
}
fn screen_of(path: &str, b: &Value) -> Option<Value> {
    let why = b.get("why").cloned().filter(|w| w.is_string()).unwrap_or(json!("operator"));
    Some(match path {
        "/api/show" => {
            let mut s = b.clone();
            if let Some(o) = s.as_object_mut() {
                o.remove("why");
                o.insert("type".into(), json!("show"));
                o.insert("by".into(), why);
            }
            s
        }
        "/api/lyrics/show" => json!({ "type": "lyrics", "song": { "id": b["id"], "title": b["title"], "slide": b["slide"], "total": b["total"],
            "lines": b["lines"], "next": b["next"], "tag": b["tag"] }, "by": why }),
        "/api/video" if b["action"] == "play" => json!({ "type": "video", "video": { "id": b["id"], "title": b["title"] }, "by": why }),
        "/api/clear" => json!({ "type": "clear", "by": "console" }),
        "/api/image" => json!({ "type": "image", "image": b, "by": "operator" }),
        "/api/message" => json!({ "type": "message", "title": b["title"], "text": b["text"], "by": "operator" }),
        _ => return None,
    })
}

/// The console + AutoBrain on the stand-in
pub struct Desk {
    pub c: Console,
    pub st: Stand,
    pub srv: Arc<Mutex<Srv>>,
    pub b: Arc<Mutex<AutoBrain>>,
    pub calls: Arc<Mutex<Vec<String>>>,
    pub shell: Arc<TestShell>,
    /// the clock at the start (ms); `t()` is seconds since
    pub t0: f64,
    /// every screen event: (seconds since the start, the screen)
    pub screens: Vec<(f64, Value)>,
    /// the band playing: the music meter sent twice a second
    pub band: Option<f64>,
    pub seg: f64,
}

pub struct Opts {
    /// the settings over the Director tests' own
    pub over: Value,
    /// the song database (lyrics.json from data/songs.db) and the video database (data/songs.json)
    pub songs: bool,
    /// indexes built once for all tests (false: the brain builds its own in the background, from the server's answers)
    pub prebuilt: bool,
    pub ui: &'static str,
}
impl Default for Opts {
    fn default() -> Opts {
        Opts { over: json!({}), songs: false, prebuilt: true, ui: "en" }
    }
}

impl Desk {
    pub fn new(over: Value) -> Desk {
        Desk::with(Opts { over, ..Opts::default() })
    }
    pub fn songs(over: Value) -> Desk {
        Desk::with(Opts { over, songs: true, ..Opts::default() })
    }
    /// the stand-in and a console over it, not started
    pub fn bare(o: &Opts) -> Desk {
        let srv = Arc::new(Mutex::new(Srv::default()));
        let mut settings: Map<String, Value> = desk_settings(o.over.clone()).as_object().cloned().unwrap_or_default();
        settings.insert("uiLang".into(), json!(o.ui));
        settings.insert("listenLang".into(), json!("ar"));
        let settings = Value::Object(settings);
        let (s2, songs) = (srv.clone(), o.songs);
        let lyrics_file = if songs { Some(LYRICS_FILE.clone()) } else { None };
        let st = stand::stand(Arc::new(move |m: &str, url: &str, b: &Value| {
            let path = url.split('?').next().unwrap_or("");
            let q = url.split_once('?').map(|x| x.1).unwrap_or("");
            match (m, path) {
                ("GET", "/api/settings") => Some(Answer::Json(200, settings.clone())),
                ("GET", "/api/status") => Some(Answer::Json(200, json!({ "addresses": ["http://192.168.1.20:5050"],
                    "english": { "kjv": true, "bsb": true, "web": true, "asv": true } }))),
                ("GET", "/api/bible/en") => {
                    let v = q.strip_prefix("v=").unwrap_or("kjv");
                    std::fs::read(data(&format!("en_{v}.json"))).ok().map(Answer::Bytes)
                }
                ("GET", "/api/phrases") => Some(Answer::Json(200, json!({ "phrases": aca_quotes::default_phrases_json() }))),
                ("GET", "/api/lyrics/status") => {
                    let have = songs && !lk(&s2).songs_gone;
                    Some(Answer::Json(200, json!({ "have": have, "importing": false, "error": null })))
                }
                ("GET", "/api/lyrics") => lyrics_file.as_ref().and_then(|f| std::fs::read(f).ok()).map(Answer::Bytes),
                ("GET", "/api/songs") => Some(Answer::Json(200, if songs { VIDEO_DB.clone() } else { json!({ "sources": [], "videos": [] }) })),
                ("GET", "/api/youtube/search") => Some(Answer::Json(200, json!({ "videos": [] }))),
                ("POST", "/api/hold") => {
                    lk(&s2).events.push_back(("hold".into(), json!({ "on": b["on"] == true })));
                    Some(Answer::Json(200, json!({ "ok": true })))
                }
                ("POST", "/api/settings") => {
                    lk(&s2).events.push_back(("settings".into(), b.clone()));
                    Some(Answer::Json(200, json!({ "ok": true })))
                }
                ("POST", "/api/back") => {
                    let mut s = lk(&s2);
                    if s.stack.len() < 2 {
                        return Some(Answer::Json(200, json!({ "ok": false })));
                    }
                    s.stack.pop();
                    let mut prev = s.stack.last().cloned().unwrap_or(json!({ "type": "clear" }));
                    prev["back"] = json!(true);
                    prev["by"] = json!("operator");
                    s.events.push_back(("screen".into(), prev));
                    Some(Answer::Json(200, json!({ "ok": true })))
                }
                ("POST", p) => {
                    let scr = screen_of(p, b)?;
                    let mut s = lk(&s2);
                    s.stack.push(scr.clone());
                    s.events.push_back(("screen".into(), scr));
                    Some(Answer::Json(200, json!({ "ok": true })))
                }
                _ => None,
            }
        }));
        let w = &*WORLD;
        let mut ab = AutoBrain::with_clock(Some(Arc::new(Client::new(&st.base)) as Arc<dyn Source>), Clock::manual(aca_console::now_ms()));
        if o.prebuilt {
            ab = ab.prebuilt(Prebuilt { quotes: w.qi.clone(), second: Some(w.second.clone()), english: Some((w.qe.clone(), w.fe.clone(), w.en.clone())) });
        }
        let b = Arc::new(Mutex::new(ab));
        let calls = Arc::new(Mutex::new(Vec::new()));
        let shell = Arc::new(TestShell::default());
        let c = Console::new(Client::new(&st.base), shell.clone(), Box::new(Shared { b: b.clone(), calls: calls.clone() }));
        Desk { c, st, srv, b, calls, shell, t0: aca_console::now_ms(), screens: Vec::new(), band: None, seg: 0.0 }
    }
    /// started as the program starts it: the boot requests, the Bible, the songs; then the brain's background work
    pub fn with(o: Opts) -> Desk {
        let mut d = Desk::bare(&o);
        let t = d.c.start();
        run(&mut d.c, t);
        d.settle();
        if o.songs {
            event(&mut d.c, "songs", Value::Null);
            d.settle();
        }
        d.pump();
        d
    }
    /// the brain's background work (indexes, English, set prayers, YouTube) waited for and taken in
    pub fn settle(&mut self) {
        lk(&self.b).settle();
        self.tick();
    }
    pub fn brain(&self) -> MutexGuard<'_, AutoBrain> {
        lk(&self.b)
    }
    pub fn calls(&self) -> Vec<String> {
        lk(&self.calls).clone()
    }
    /// seconds since the desk began (the console's clock)
    pub fn t(&self) -> f64 {
        (aca_console::now_ms() - self.t0) / 1000.0
    }
    /// the server's events, as they came, through the console (what goes up comes back as 'screen')
    pub fn pump(&mut self) {
        for _ in 0..200 {
            let next = lk(&self.srv).events.pop_front();
            let Some((name, data)) = next else { return };
            if name == "screen" {
                self.screens.push((self.t(), data.clone()));
            }
            event(&mut self.c, &name, data);
        }
        panic!("events without end");
    }
    pub fn act(&mut self, m: Message) {
        act(&mut self.c, m);
        self.pump();
    }
    pub fn event(&mut self, name: &str, data: Value) {
        event(&mut self.c, name, data);
        self.pump();
    }
    /// the console's 250 ms timer for the brain (now)
    pub fn tick(&mut self) {
        self.act(Message::BrainTick(std::time::Instant::now()));
    }
    /// time passes: 250 ms at a time, the music meter twice a second while the band plays
    pub fn go(&mut self, s: f64) {
        let n = (s / 0.25).round() as i64;
        for i in 0..n {
            aca_console::clock_shift(250.0);
            if let Some(level) = self.band {
                if i % 2 == 1 {
                    self.event("music", json!({ "music": level }));
                }
            }
            self.tick();
        }
    }
    /// a finished sentence, `after` seconds on
    pub fn say(&mut self, text: &str, after: f64) {
        self.go(after);
        self.seg += 1.0;
        let seg = self.seg;
        self.event("transcript", json!({ "text": text, "final": true, "seg": seg }));
    }
    /// words still being said, `after` seconds on
    pub fn hear(&mut self, text: &str, after: f64) {
        self.go(after);
        let seg = self.seg + 1.0;
        self.event("transcript", json!({ "text": text, "final": false, "seg": seg }));
    }
    /// a sentence said word by word, then finished
    pub fn read(&mut self, text: &str, each: f64) {
        let w: Vec<&str> = text.split(' ').collect();
        for i in 1..=w.len() {
            self.hear(&w[..i].join(" "), each);
        }
        self.say(text, 0.4);
    }
    /// a song's slides from `from` to `upto` sung with the band: each line word by word, its sentence at its end
    pub fn sing(&mut self, song: i64, from: usize, upto: usize) {
        let s = SONGS.lyrics.get(song).cloned().unwrap_or_default();
        for sl in aca_console::model::song_slides(&s).iter().skip(from).take(upto - from) {
            for l in &sl.lines {
                let line = aca_console::model::no_rep(l);
                let times = aca_console::model::rep_of(l).and_then(|(_, n)| n.parse::<usize>().ok()).unwrap_or(1);
                for _ in 0..times {
                    let w: Vec<&str> = line.split(' ').collect();
                    for i in 1..=w.len() {
                        self.hear(&w[..i].join(" "), 0.25);
                    }
                    self.say(&line, 0.5);
                }
            }
            self.go(1.0);
        }
    }

    // ---- what the window shows
    pub fn probe(&self) -> Value {
        self.c.probe()
    }
    /// the verse cards (newest first): (labelEn, source, auto)
    pub fn cards(&self) -> Vec<(String, String, Value)> {
        self.probe()["cards"].as_array().cloned().unwrap_or_default().iter().map(|c| (c["labelEn"].as_str().unwrap_or("").to_string(),
            c["source"].as_str().unwrap_or("").to_string(), c["auto"].clone())).collect()
    }
    /// the other cards (newest first, by their place): (kind, key, data)
    pub fn others(&self) -> Vec<(String, String, Value)> {
        let mut o = self.probe()["others"].as_array().cloned().unwrap_or_default();
        o.sort_by_key(|x| std::cmp::Reverse(x["top"].as_u64().unwrap_or(0)));
        o.iter().map(|x| (x["kind"].as_str().unwrap_or("").to_string(), x["key"].as_str().unwrap_or("").to_string(), x["data"].clone())).collect()
    }
    pub fn other(&self, key: &str) -> Option<Value> {
        self.others().into_iter().find(|o| o.1 == key).map(|o| o.2)
    }
    /// the id of the card with that label, or the other card with that key (for its buttons)
    pub fn card_id(&self, label_en: &str) -> Option<u64> {
        self.probe()["cards"].as_array()?.iter().find(|c| c["labelEn"] == label_en).and_then(|c| c["id"].as_u64())
    }
    pub fn other_id(&self, key: &str) -> Option<u64> {
        self.probe()["others"].as_array()?.iter().find(|c| c["key"] == key).and_then(|c| c["id"].as_u64())
    }
    /// the verses that went up: (seconds, labelEn, by)
    pub fn shown(&self) -> Vec<(f64, String, String)> {
        self.screens.iter().filter(|(_, s)| s["type"] == "show" && s["back"] != true)
            .map(|(t, s)| (*t, s["labelEn"].as_str().unwrap_or("").to_string(), s["by"].as_str().unwrap_or("").to_string())).collect()
    }
    pub fn labels(&self) -> Vec<String> {
        self.shown().into_iter().map(|x| x.1).collect()
    }
    pub fn last_label(&self) -> Option<String> {
        self.shown().last().map(|x| x.1.clone())
    }
    /// the slides put up: (song, slide, by)
    pub fn slides(&self) -> Vec<(i64, i64, String)> {
        self.screens.iter().filter(|(_, s)| s["type"] == "lyrics").map(|(_, s)| (s["song"]["id"].as_i64().unwrap_or(0), s["song"]["slide"].as_i64().unwrap_or(-1),
            s["by"].as_str().unwrap_or("").to_string())).collect()
    }
    pub fn screen_now(&self) -> Value {
        self.c.screen().clone()
    }
    pub fn posts(&self, path: &str) -> Vec<Value> {
        self.st.posts(path)
    }
}

/// the console drawn with no window (iced's headless renderer, as aca-console's shots): a PNG in tests/shots
pub fn shot(c: &Console, name: &str) -> PathBuf {
    use iced::advanced::renderer::{self, Headless};
    use iced::{Font, Pixels, Size};
    use iced_runtime::user_interface::{self, UserInterface};
    const W: u32 = 1400;
    const H: u32 = 860;
    let mut r = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(13.0), None)).expect("a renderer");
    let theme = aca_ui::theme::theme();
    let mut cache = user_interface::Cache::default();
    for _ in 0..2 {
        let ui = UserInterface::build(c.view(), Size::new(W as f32, H as f32), cache, &mut r);
        cache = ui.into_cache();
    }
    let mut ui = UserInterface::build(c.view(), Size::new(W as f32, H as f32), cache, &mut r);
    ui.draw(&mut r, &theme, &renderer::Style { text_color: aca_ui::theme::TEXT }, iced::mouse::Cursor::Unavailable);
    let px = r.screenshot(Size::new(W, H), 1.0, aca_ui::theme::BG);
    let img = image::RgbaImage::from_raw(W, H, px).expect("pixels");
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("shots");
    let _ = std::fs::create_dir_all(&dir);
    let out = dir.join(format!("{name}.png"));
    image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(img).to_rgb8()).save(&out).expect("saved");
    out
}

//! The server of Arabic Church Assistant (a port of the core of the old `server.js`): settings, what is on the screen,
//! the live events (SSE), history, the service plan, the Bibles, the speech engine's wiring and the words on the screen
//! it listens out for, the phone remote with its PIN, the viewer, pictures, and the HTTP API with its HTTPS port. The web
//! pages that stay (phones, TVs, the web display, the old console in `web-dev/`) get the same JSON and the same events.
//!
//! `Server` is the `Host` the other parts see. The desktop program calls the same functions the routes call (the routes
//! are thin: `routes.rs`). Routes the server does not know go to the `Module`s, in turn.
#![recursion_limit = "256"]
pub mod bible;
mod decks;
pub mod disk;
mod history;
mod http;
mod images;
pub mod js;
mod live;
mod mic;
pub mod parts;
pub mod phrases;
mod plan;
mod remote;
mod routes;
mod screen;
pub mod settings;
mod shared;
mod speechwire;

pub use http::{Started, StartOptions, lan_addresses};
pub use mic::sound as mic_sound;
pub use parts::{English, Fonts, Nothing, Parts, Reports, SongSearch, Translator, Tunnel, Videos};

use aca_host::{Body, Host, Module, Request, Response};
use aca_speech_api::SpeechEngine;
use aca_text::Bible;
use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use settings::Settings;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, Weak};
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A lock, also after a thread panicked while holding it.
pub(crate) fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the desktop program hears from the server (the old `hub` events).
#[derive(Debug, Clone)]
pub enum AppEvent {
    /// The settings changed (`hub.emit('settings', settings, before)`): both whole, with the PIN.
    Settings { before: Value, after: Value },
    /// Listening was turned on or off from a page or the phone.
    Listening(bool),
    /// `POST /api/app/display`: open, close, move … the display (`{ action, ... }` as the console sent it).
    Display { action: String, body: Value },
    /// The speech engine's status changed.
    Speech(Value),
}

/// Work for the other parts, done once the server's state is let go (they may call the server back).
pub(crate) enum Fx {
    Fums(String),
    SettingChanged(Value, Value),
    Font(String),
    KeysChanged,
    ListeningEnded(u64, u64),
    RecordingEnded(Value),
    LiveTranslate,
}

pub(crate) struct Notice {
    pub value: Value,
    pub until: Option<u64>,
}

/// A song shown lately: every line (from the console), for the words on the screen
pub struct ShownSong {
    pub lines: Vec<String>,
    pub t: u64,
}

/// What is being said, for the phone's Live view: the last sentences and the words still being said (nothing is kept).
#[derive(Default)]
pub(crate) struct Live {
    pub seq: u64,
    pub lines: Vec<Map<String, Value>>,
    pub words: String,
    /// the lines taken back (their ids, the newest 20)
    pub gone: Vec<String>,
    /// the last sentence given (its number, its line's id)
    pub said: Option<(f64, String)>,
}

/// The phones' translation of the Live view (when and in what languages).
#[derive(Default)]
pub(crate) struct LiveTr {
    pub want: IndexMap<String, u64>,
    /// the languages a song's slides are put into ahead
    pub songs: IndexMap<String, u64>,
    pub ro_until: u64,
    pub turn: usize,
    pub rest_until: u64,
    pub busy: bool,
    pub last: u64,
    pub timer: bool,
    /// (tests) ms between two requests, for the 4 s
    pub gap: Option<u64>,
}

/// Everything that changes, under one lock (the old server did one thing at a time).
pub(crate) struct State {
    pub settings: Settings,
    pub settings_mtime: Option<std::time::SystemTime>,
    pub screen: Map<String, Value>,
    /// what was on the screen before (videos left out): Back goes down it
    pub stack: Vec<Map<String, Value>>,
    /// Hold: the consoles list what they find but put nothing on the screen by themselves (off at every start)
    pub hold: bool,
    pub notices: IndexMap<String, Notice>,
    pub sleep_notice: Option<Value>,
    pub plan: Value,
    pub shown_songs: IndexMap<String, ShownSong>,
    pub shown_verses: Option<(Value, u64)>,
    pub phrases_sent: Option<String>,
    pub live: Live,
    pub tr: LiveTr,
    pub sung: live::Sung,
    pub slides_seen: IndexMap<String, Vec<String>>,
    pub found: Vec<Value>,
    pub found_seq: u64,
    /// the display's last report on the video: { id, playing, time, duration, at } (for the phone's progress bar)
    pub video_status: Option<Value>,
    pub video_volume: i64,
    pub video_muted: bool,
    /// the test recording being played, as the engine said last
    pub speech_file: Option<Value>,
    pub usage: Map<String, Value>,
    pub usage_timer: u64,
    pub listen_since: u64,
    pub was_listening: bool,
    pub last_speech_line: String,
    /// the music meter in the log: (on, since, off)
    pub music: (bool, u64, u64),
    pub log_queue: Vec<String>,
    /// the words a paid speech service is told to listen out for (the hymn titles come from another part)
    pub keyterms: Vec<String>,
    /// the paid speech service's key, as the engine was given it last
    pub cloud_key: String,
    pub thumbs: images::Made,
    /// how the pictures were turned (images.rs, `TURNS`)
    pub turns: Map<String, Value>,
    /// the photos people add, for each other (shared.rs)
    pub shared: shared::Shared,
    /// a phone is the microphone (mic.rs), whatever input is in the settings
    pub phone_in: bool,
}

pub struct Server {
    root: PathBuf,
    data: PathBuf,
    settings_file: PathBuf,
    speech: Arc<dyn SpeechEngine>,
    modules: RwLock<Vec<Arc<dyn Module>>>,
    parts: RwLock<Parts>,
    built_in_keys: Map<String, Value>,
    pub(crate) st: Mutex<State>,
    sse: Mutex<Vec<SyncSender<Arc<str>>>>,
    app: Mutex<Vec<Sender<AppEvent>>>,
    pub(crate) voice: Mutex<HashMap<String, Sender<Option<Value>>>>,
    pub(crate) bible: Mutex<Option<Arc<Bible>>>,
    pub(crate) disk: disk::Disk,
    pub(crate) mic: Mutex<mic::Mic>,
    pub(crate) me: Weak<Server>,
    pub(crate) net: Mutex<http::Listening>,
    desktop: AtomicBool,
    stopping: AtomicBool,
    pub(crate) decks: decks::Decks,
}

impl Server {
    /// The server for an app folder (`web/`, `web-dev/`, `bible-keys.json` in it) and a data folder (`VF_DATA_DIR`, or
    /// `data` in the app's folder). Reads the settings (and writes them back cleaned), the plan and the month's paid
    /// listening; listens on nothing until `start`.
    pub fn new(root: impl Into<PathBuf>, data: impl Into<PathBuf>, speech: Arc<dyn SpeechEngine>, modules: Vec<Arc<dyn Module>>) -> Arc<Server> {
        let root = root.into();
        let data = data.into();
        // (settings.json is beside the app, or in a data folder of its own: VF_DATA_DIR)
        let settings_file = if data == root.join("data") { root.join("settings.json") } else { data.join("settings.json") };
        let (settings, loaded) = settings::load(&settings_file);
        let plan = plan::load(&data);
        let usage = std::fs::read_to_string(data.join("usage.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| if let Value::Object(o) = v { Some(o) } else { None }).unwrap_or_default();
        let mut screen = Map::new();
        screen.insert("type".into(), json!("clear"));
        screen.insert("at".into(), json!(disk::now_ms()));
        let st = State {
            settings,
            settings_mtime: None,
            screen,
            stack: Vec::new(),
            hold: false,
            notices: IndexMap::new(),
            sleep_notice: None,
            plan,
            shown_songs: IndexMap::new(),
            shown_verses: None,
            phrases_sent: None,
            live: Live::default(),
            tr: LiveTr::default(),
            sung: live::Sung::default(),
            slides_seen: IndexMap::new(),
            found: Vec::new(),
            found_seq: 0,
            video_status: None,
            video_volume: 100,
            video_muted: false,
            speech_file: None,
            usage,
            usage_timer: 0,
            listen_since: 0,
            was_listening: false,
            last_speech_line: String::new(),
            music: (false, 0, 0),
            log_queue: Vec::new(),
            keyterms: Vec::new(),
            cloud_key: String::new(),
            thumbs: images::Made::default(),
            turns: images::load_turns(&data),
            shared: shared::Shared::load(&data),
            phone_in: false,
        };
        let server = Arc::new_cyclic(|me| Server {
            built_in_keys: settings::built_in_keys(&root),
            root,
            data,
            settings_file,
            speech,
            modules: RwLock::new(modules),
            parts: RwLock::new(Parts::default()),
            st: Mutex::new(st),
            sse: Mutex::new(Vec::new()),
            app: Mutex::new(Vec::new()),
            voice: Mutex::new(HashMap::new()),
            bible: Mutex::new(None),
            disk: disk::Disk::default(),
            mic: Mutex::default(),
            me: me.clone(),
            net: Mutex::new(http::Listening::default()),
            desktop: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            decks: decks::Decks::default(),
        });
        match loaded {
            settings::Loaded::Repaired => server.log("  settings.json had a small mistake in it. Repaired it (the original is kept as settings.broken.json)."),
            settings::Loaded::Unreadable => server.log("  settings.json could not be read, so the default settings are used (the original is kept as settings.broken.json)."),
            _ => {}
        }
        server.check_app_files();
        {
            let mut st = lk(&server.st);
            let _ = server.save_settings(&mut st); // (a read-only folder: kept in memory)
        }
        server
    }

    /// Parts of the app that are not the server's (see `parts.rs`); until they are set, each does nothing.
    pub fn set_parts(&self, parts: Parts) {
        *self.parts.write().unwrap_or_else(|e| e.into_inner()) = parts;
    }
    pub(crate) fn parts(&self) -> Parts {
        self.parts.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn add_module(&self, m: Arc<dyn Module>) {
        self.modules.write().unwrap_or_else(|e| e.into_inner()).push(m);
    }
    pub(crate) fn modules(&self) -> Vec<Arc<dyn Module>> {
        self.modules.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// Run by the desktop program (`/api/status` and `/api/app/display` say so to the pages).
    pub fn set_desktop(&self, on: bool) {
        self.desktop.store(on, Ordering::Relaxed);
    }
    pub(crate) fn desktop(&self) -> bool {
        self.desktop.load(Ordering::Relaxed)
    }
    pub fn settings_file(&self) -> &Path {
        &self.settings_file
    }
    /// The phone remote's PIN (Settings shows it; never logged, never sent to a page but on this PC).
    pub fn remote_pin(&self) -> String {
        lk(&self.st).settings.str("remotePin").to_string()
    }
    /// All the settings as they are now (with the PIN; never the keys).
    pub fn settings(&self) -> Value {
        Value::Object(lk(&self.st).settings.s.clone())
    }
    /// What pages may see of the settings (`publicSettings()`).
    pub fn public_settings(&self) -> Value {
        settings::public(&lk(&self.st).settings, &self.built_in_keys)
    }
    pub(crate) fn public_settings_of(&self, st: &State) -> Value {
        settings::public(&st.settings, &self.built_in_keys)
    }
    /// `bibleKey(k)`: the church's own key, else the one that comes with the app
    pub(crate) fn bible_key(&self, st: &State, k: &str) -> String {
        let own = st.settings.secret(k);
        if !own.is_empty() {
            return own.to_string();
        }
        self.built_in_keys.get(k).and_then(Value::as_str).unwrap_or("").to_string()
    }

    /// Runs `f` on the state, then the work it left for the other parts.
    pub(crate) fn locked<R>(&self, f: impl FnOnce(&mut State, &mut Vec<Fx>) -> R) -> R {
        let mut fx = Vec::new();
        let r = {
            let mut st = lk(&self.st);
            f(&mut st, &mut fx)
        };
        self.run(fx);
        r
    }
    pub(crate) fn run(&self, fx: Vec<Fx>) {
        if fx.is_empty() {
            return;
        }
        let p = self.parts();
        for f in fx {
            match f {
                Fx::Fums(t) => p.english.fums_report(&t),
                Fx::SettingChanged(b, a) => p.reports.setting_changed(&b, &a),
                Fx::Font(k) => p.fonts.font_chosen(&k),
                Fx::KeysChanged => p.english.keys_changed(),
                Fx::ListeningEnded(s, n) => p.reports.listening_ended(s, n),
                Fx::RecordingEnded(r) => p.reports.recording_ended(&r),
                Fx::LiveTranslate => self.live_translate(),
            }
        }
    }

    // ---- the log and the history

    /// `logLine(src, msg)`: a line in today's log
    pub fn log_line(&self, src: &str, msg: &str) {
        self.disk.write_later(self.data.join("logs").join(format!("{}.log", disk::today())), &disk::log_text(src, msg));
    }
    pub(crate) fn log(&self, msg: &str) {
        self.log_line("app", js::trim(msg));
    }
    /// `history(type, data)`: a line in today's history, `{ t, type, ...data }`
    pub fn history(&self, kind: &str, data: Map<String, Value>) {
        let mut o = Map::new();
        o.insert("t".into(), json!(disk::now_ms()));
        o.insert("type".into(), json!(kind));
        for (k, v) in data {
            o.insert(k, v);
        }
        self.disk.write_later(self.data.join("history").join(format!("{}.jsonl", disk::today())), &(js::stringify(&Value::Object(o)) + "\n"));
    }
    /// The log's and the history's lines that are still waiting, written now.
    pub fn flush(&self) {
        self.disk.flush();
    }

    // ---- live events

    /// `broadcast(event, data)`: to every page that listens
    pub fn broadcast(&self, event: &str, data: &Value) {
        let msg: Arc<str> = format!("event: {event}\ndata: {}\n\n", js::stringify(data)).into();
        // (a page that has not taken the last thousand events is let go: it connects again by itself)
        lk(&self.sse).retain(|tx| tx.try_send(msg.clone()).is_ok());
    }
    /// `GET /api/events`: what is now, then every change.
    pub(crate) fn events(&self) -> Response {
        let videos = self.parts().videos.library();
        let status = self.speech.status();
        let devices = self.speech.devices();
        let st = lk(&self.st);
        let ev = |e: &str, d: &Value| format!("event: {e}\ndata: {}\n\n", js::stringify(d));
        let mut hello = String::from("retry: 2000\n\n");
        hello += &ev("settings", &self.public_settings_of(&st));
        hello += &ev("screen", &Value::Object(st.screen.clone()));
        hello += &ev("hold", &json!({ "on": st.hold }));
        hello += &ev("speech", &status);
        hello += &ev("devices", &devices);
        hello += &ev("videos", &videos);
        hello += &ev("plan", &st.plan);
        if let Some(f) = st.speech_file.as_ref().filter(|f| js::truthy(Some(f))) {
            hello += &ev("file", f);
        }
        if let Some(n) = &st.sleep_notice {
            hello += &ev("notice", n);
        }
        let now = disk::now_ms();
        for n in st.notices.values().filter(|n| n.until.is_none_or(|u| u > now)) {
            hello += &ev("notice", &n.value);
        }
        let (tx, rx) = std::sync::mpsc::sync_channel::<Arc<str>>(1000);
        let _ = tx.try_send(hello.into());
        lk(&self.sse).push(tx);
        drop(st);
        Response {
            status: 200,
            headers: vec![("Content-Type".into(), "text/event-stream".into()), ("Cache-Control".into(), "no-cache".into()),
                ("Connection".into(), "keep-alive".into()), ("Access-Control-Allow-Origin".into(), "*".into())],
            body: Body::Stream(Box::new(SseStream { rx, buf: Vec::new(), pos: 0 })),
        }
    }
    /// How many pages listen to the live events.
    pub fn listeners(&self) -> usize {
        lk(&self.sse).len()
    }

    /// `notice(key, message, action, ms)`: a notice for the consoles, also to a console that opens later; `action` is a
    /// button: `{ label, post }` (sent to this server) or `{ label, open }` (a web page). ms: the console takes it away
    /// after that long.
    pub fn notice_with(&self, key: &str, message: &str, action: Option<Value>, ms: u64) {
        let mut st = lk(&self.st);
        self.notice_in(&mut st, key, message, action, ms);
    }
    pub(crate) fn notice_in(&self, st: &mut State, key: &str, message: &str, action: Option<Value>, ms: u64) {
        let mut n = Map::new();
        n.insert("key".into(), json!(key));
        n.insert("message".into(), json!(message));
        js::put(&mut n, "action", action);
        js::put(&mut n, "ms", (ms > 0).then(|| json!(ms)));
        let n = Value::Object(n);
        st.notices.insert(key.into(), Notice { value: n.clone(), until: (ms > 0).then(|| disk::now_ms() + ms) });
        self.broadcast("notice", &n);
    }
    pub(crate) fn notice_live(st: &State, key: &str) -> bool {
        st.notices.get(key).is_some_and(|n| n.until.is_none_or(|u| u > disk::now_ms()))
    }
    pub(crate) fn clear_notice_in(&self, st: &mut State, key: &str) {
        if st.notices.shift_remove(key).is_some() {
            self.broadcast("notice", &json!({ "key": key, "clear": true }));
        }
    }

    /// The desktop program's own events (`hub`).
    pub fn subscribe_app(&self) -> Receiver<AppEvent> {
        let (tx, rx) = std::sync::mpsc::channel();
        lk(&self.app).push(tx);
        rx
    }
    pub(crate) fn emit(&self, e: AppEvent) {
        lk(&self.app).retain(|tx| tx.send(e.clone()).is_ok());
    }

    /// Runs a closure a moment later on a thread of its own (the old `setTimeout`).
    pub(crate) fn after(&self, ms: u64, f: impl FnOnce(&Server) + Send + 'static) {
        let me = self.me.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(ms));
            if let Some(s) = me.upgrade() {
                if !s.stopping() {
                    f(&s);
                }
            }
        });
    }
    pub(crate) fn stopping(&self) -> bool {
        self.stopping.load(Ordering::Relaxed)
    }
    pub(crate) fn set_stopping(&self) {
        self.stopping.store(true, Ordering::Relaxed);
    }

    /// Answers one request as the old server did (the routes, the Bibles, pictures, the modules' routes, the pages).
    pub fn handle(&self, req: &Request) -> Response {
        routes::handle(self, req)
    }
    /// The tunnel's own server (tunnel.js `handle`): the remote's page and its calls, with the code from the QR code;
    /// nothing else.
    pub fn handle_tunnel(&self, req: &Request) -> Response {
        routes::handle_tunnel(self, req)
    }

    pub(crate) fn speech_engine(&self) -> &Arc<dyn SpeechEngine> {
        &self.speech
    }
    pub(crate) fn root_dir(&self) -> &Path {
        &self.root
    }
    pub(crate) fn data_dir(&self) -> &Path {
        &self.data
    }
}

/// The live events for one page: what is waiting, a ping every 20 seconds, until the page goes.
struct SseStream {
    rx: Receiver<Arc<str>>,
    buf: Vec<u8>,
    pos: usize,
}
impl Read for SseStream {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.buf.len() {
            self.buf = match self.rx.recv_timeout(Duration::from_secs(20)) {
                Ok(m) => m.as_bytes().to_vec(),
                Err(RecvTimeoutError::Timeout) => b": ping\n\n".to_vec(),
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
            };
            self.pos = 0;
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

impl Host for Server {
    fn root(&self) -> &Path {
        &self.root
    }
    fn data(&self) -> &Path {
        &self.data
    }
    fn version(&self) -> &str {
        VERSION
    }
    fn setting(&self, key: &str) -> Value {
        if key == "remotePin" {
            return Value::Null;
        }
        lk(&self.st).settings.get(key).cloned().unwrap_or(Value::Null)
    }
    fn secret(&self, name: &str) -> String {
        let st = lk(&self.st);
        self.bible_key(&st, name)
    }
    fn change_settings(&self, patch: Value) {
        let _ = self.post_settings(&patch);
    }
    fn broadcast(&self, event: &str, data: &Value) {
        Server::broadcast(self, event, data);
    }
    fn log_line(&self, tag: &str, text: &str) {
        Server::log_line(self, tag, text);
    }
    fn history(&self, kind: &str, data: Value) {
        Server::history(self, kind, if let Value::Object(o) = data { o } else { Map::new() });
    }
    fn notice(&self, id: &str, text: &str, ms: u64) {
        self.notice_with(id, text, None, ms);
    }
    fn clear_notice(&self, id: &str) {
        let mut st = lk(&self.st);
        self.clear_notice_in(&mut st, id);
    }
    fn screen(&self) -> Value {
        Value::Object(lk(&self.st).screen.clone())
    }
    fn set_screen(&self, next: Value, why: &str) {
        if let Value::Object(o) = next {
            self.locked(|st, fx| self.set_screen_in(st, fx, o, why));
        }
    }
    fn speech(&self) -> Arc<dyn SpeechEngine> {
        self.speech.clone()
    }
}

//! The Settings screen of Arabic Church Assistant, native: a port of public/settings.html (its layout, words, rows,
//! rules and saving). It talks to the app's own server over 127.0.0.1 exactly as the page did (`aca-client`), and asks
//! the desktop program for what the page asked Electron through a `Shell`.
//!
//! The program: `let (settings, boot) = Settings::new(client, shell);` then `update`, `view` (or `view_with` to put
//! the native display's preview in its place) and `subscription`. The preview reads `values()` and `replays()`.
pub mod logic;
pub mod qr;
pub mod shell;
mod icons;
mod parts;
#[allow(dead_code)]
mod snap;
mod style;
mod tops;
mod view;

pub use shell::{Screen, Shell, StandIn};
pub use snap::{Seen, set_scale};
pub use tops::Tops;
pub use view::{Row, rows};

use aca_client::{Client, Event, NO_ANSWER, said};
use aca_ui::i18n::{self, Lang};
use iced::widget::{image, scrollable, text_editor};
use iced::{Subscription, Task};
use logic::*;
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The parts of the page, in its order (each with its tab): the middle column, then the right.
pub const MAIN_PARTS: [&str; 8] = ["language", "engine", "english", "detection", "videos", "display", "screens", "about"];
pub const SIDE_PARTS: [&str; 4] = ["preview", "feedback", "remote", "viewer"];
/// Groups a link into the page may point at (the console's "change in Settings").
pub const GROUPS: [&str; 9] = ["speech", "sttBox", "modelGroup", "record", "keysGroup", "phrases", "castGroup", "updatesRow", "enRow"];

/// The page's wait before saving what was changed (`setTimeout(save, 250)`).
pub const SAVE_DELAY: Duration = Duration::from_millis(250);
const FOLD_KEY: &str = "vf-settings-folded";
const EMAIL_KEY: &str = "vf-feedback-email";

pub type Answer = Result<Value, String>;

#[derive(Debug, Clone)]
pub enum Message {
    // what the server answered
    Loaded(Answer),
    Status(Answer),
    Pin(Answer),
    Speech(Answer),
    Model(Answer),
    Phrases(Answer),
    PhrasesSent(Answer),
    Update(Answer),
    UpdateChecked(Answer),
    UpdateRestarted(Answer),
    Tunnel(Answer),
    TunnelDone(Answer),
    EnList(Answer),
    Saved(Answer),
    SttSaved(Answer),
    KeySaved(usize, Answer),
    KeyTested(usize, Answer),
    PlAdded(Answer),
    FbSent(Answer),
    ViewerShown(Answer),
    /// an answer nobody reads (the page did not either)
    Done(Answer),
    Displays(Vec<Screen>),
    Event(Event),
    Tick,
    /// the window's first event, or the scale of the screen it is on (borders are whole points of that screen)
    Seen(snap::Seen),
    /// Settings' own window opened (the first that opens after Settings was made)
    Window(iced::window::Id),
    /// the window has the focus again (the page asked for the devices again: something may have been plugged in)
    Focused,
    // settings
    Toggle(&'static str, bool),
    Range(&'static str, f64),
    Choose(&'static str, String),
    UiLang(String),
    WeeksBy(i64),
    WeeksTyped(String),
    WeeksDone,
    DisplayId(String),
    CardOnlyClear,
    Input(String, String),
    // keys: Soniox, then ESV (0) and API.Bible (1)
    SttChange,
    SttKey(String),
    SttSave,
    KeyChange(usize),
    KeyCancel(usize),
    KeyInput(usize, String),
    KeySave(usize),
    KeyTest(usize),
    /// a phone as the microphone: its page's QR code opened or closed, its link, tried again
    PhoneMic,
    PhoneLink(Answer),
    PhoneAgain,
    // English on screen
    EnPick,
    EnSearch(String),
    EnEscape,
    EnChoose(usize),
    EnRefresh,
    // set prayers
    PhText(usize, String),
    PhRef(usize, String),
    PhAction(usize, String),
    PhOff(usize),
    PhDel(usize),
    PhAdd,
    PhSave,
    PhReset,
    // playlists
    PlInput(String),
    PlAdd,
    PlRefresh(String),
    PlRemove(String, String),
    /// YouTube's own sign-in (true) or sign-out (false)
    YoutubeAccount(bool),
    SoundPanel,
    // the speech engine
    EngRestart,
    EngLog,
    // updates, links
    UpdateCheck,
    UpdateRestart,
    Link(String),
    // display
    TransitionTry,
    CastOpen,
    OpenFolder(&'static str),
    Tutorial,
    SonioxHelp,
    Close,
    // ideas and problems
    FbOpen,
    FbKind(&'static str),
    FbText(text_editor::Action),
    FbEmail(String),
    FbCancel,
    FbSend,
    /// the Soniox steps' "Write to the developer" (from the program)
    WriteToDeveloper,
    // phone remote, viewer
    TunnelToggle(bool),
    TunnelNew,
    TunnelCopy,
    ViewerCopy,
    ViewerShow,
    // the page itself
    Tab(&'static str),
    Fold(&'static str),
    FoldAll,
    Search(String),
    SearchEscape,
    Scrolled(usize, scrollable::Viewport),
    Measured(Tops),
    JumpTo(String, Tops),
    ConfirmYes,
    ConfirmNo,
    /// a link into a part of the page (the old `#hash`: "engine" opens the log, "feedback" writes to the developer)
    GoTo(String),
}

/// Words shown under a key, a test or the form: "ok" (green), "bad" (red) or plain.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Said {
    pub kind: &'static str,
    pub text: String,
}
impl Said {
    fn ok(t: impl Into<String>) -> Said {
        Said { kind: "ok", text: t.into() }
    }
    fn bad(t: impl Into<String>) -> Said {
        Said { kind: "bad", text: t.into() }
    }
    fn plain(t: impl Into<String>) -> Said {
        Said { kind: "", text: t.into() }
    }
}

#[derive(Debug, Default)]
struct KeyBox {
    editing: bool,
    input: String,
    status: Said,
    test_at: Option<Instant>,
}

/// What waits for a save to finish.
#[derive(Debug, Clone, PartialEq)]
enum After {
    Lang(String),
    Test(usize),
    Tutorial,
}

/// What a confirmation leads to (the page's `confirm(...)`).
#[derive(Debug, Clone, PartialEq)]
enum Then {
    PhReset,
    PlRemove(String),
}

pub struct Settings {
    client: Client,
    shell: Arc<dyn Shell>,
    s: Map<String, Value>,
    loaded: bool,
    pending: Map<String, Value>,
    save_at: Option<Instant>,
    after_save: Vec<After>,
    banner: Option<String>,
    saved_until: Option<Instant>,
    version: String,
    status: Value,
    pin: String,
    eng: Value,
    devices: Value,
    level: (f64, f64),
    lvl: f64,
    level_at: Option<Instant>,
    last_tick: Option<Instant>,
    log: String,
    log_open: bool,
    restart_until: Option<Instant>,
    model: Option<Value>,
    auto_note: Option<String>,
    mac: bool,
    usage: String,
    stt_editing: bool,
    stt_key: String,
    keys: [KeyBox; 2],
    en_list: Option<Value>,
    en_loading: bool,
    en_open: bool,
    en_search: String,
    en_error: Option<String>,
    en_asking: bool,
    phrases: Vec<Map<String, Value>>,
    phrases_custom: bool,
    phrase_status: String,
    phrase_status_until: Option<Instant>,
    playlists: Value,
    pl_input: String,
    pl_adding: bool,
    pl_refreshing: HashSet<String>,
    update: Option<Value>,
    update_override: Option<String>,
    update_checking: bool,
    update_poll_at: Option<Instant>,
    displays: Vec<Screen>,
    weeks_edit: Option<String>,
    fb_open: bool,
    fb_kind: &'static str,
    fb_text: text_editor::Content,
    fb_email: String,
    fb_status: Said,
    fb_sending: bool,
    fb_flash_until: Option<Instant>,
    phone: PhoneMic,
    tunnel: Option<Value>,
    tunnel_qr: Option<(String, image::Handle)>,
    /// the remote's code for a phone on this network (its address with the PIN)
    lan_qr: Option<(String, image::Handle)>,
    /// "New link" was pressed: said for a while
    tunnel_new_until: Option<Instant>,
    viewer_qr: Option<(String, image::Handle)>,
    lan_viewer: String,
    web_viewer: String,
    tunnel_copied_until: Option<Instant>,
    viewer_copied_until: Option<Instant>,
    viewer_shown_until: Option<Instant>,
    viewer_busy: bool,
    search: String,
    folded: BTreeSet<&'static str>,
    cur: [String; 2],
    hold_until: Option<Instant>,
    tops: Tops,
    confirm: Option<(String, Then)>,
    replays: u64,
    window: Option<iced::window::Id>,
    /// how large that window is inside, and the scale of its screen, once they are known
    size: Option<iced::Size>,
    scale: Option<f32>,
}

/// "A phone's microphone" in the list of what to listen to: open or not, its page's link (/api/mic/link) and its QR code
#[derive(Default)]
struct PhoneMic {
    open: bool,
    state: String,
    message: String,
    url: String,
    qr: Option<(String, image::Handle)>,
}

/// A blocking call on its own thread, its answer as a future (the interface thread never waits).
fn off<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> impl std::future::Future<Output = Option<T>> {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    let _ = std::thread::Builder::new().name("aca-settings-call".into()).spawn(move || {
        let _ = tx.send(f());
    });
    async move { rx.await.ok() }
}
fn lost() -> Answer {
    Err(NO_ANSWER.to_string())
}

/// JS numbers in JSON: 1 not 1.0
pub fn jsn(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 9.0e15 { Value::from(v as i64) } else { Value::from(v) }
}

impl Settings {
    /// The screen and what it asks first (the page's loads): the update, the set prayers, /api/status, the PIN, the
    /// tunnel, the speech model and engine, the settings, and the devices looked at again.
    pub fn new(client: Client, shell: Arc<dyn Shell>) -> (Settings, Task<Message>) {
        let folded = shell
            .get_local(FOLD_KEY)
            .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|k| MAIN_PARTS.iter().copied().find(|p| *p == k))
            .collect();
        let mac = shell.platform() == "darwin";
        let st = Settings {
            client,
            shell,
            s: Map::new(),
            loaded: false,
            pending: Map::new(),
            save_at: None,
            after_save: Vec::new(),
            banner: None,
            saved_until: None,
            version: String::new(),
            status: Value::Null,
            pin: String::new(),
            eng: json!({}),
            devices: json!({ "mics": [], "speakers": [] }),
            level: (-100.0, 0.0),
            lvl: 0.0,
            level_at: None,
            last_tick: None,
            log: String::new(),
            log_open: false,
            restart_until: None,
            model: None,
            auto_note: None,
            mac,
            usage: String::new(),
            stt_editing: false,
            stt_key: String::new(),
            keys: [KeyBox::default(), KeyBox::default()],
            en_list: None,
            en_loading: false,
            en_open: false,
            en_search: String::new(),
            en_error: None,
            en_asking: false,
            phrases: Vec::new(),
            phrases_custom: false,
            phrase_status: String::new(),
            phrase_status_until: None,
            playlists: Value::Null,
            pl_input: String::new(),
            pl_adding: false,
            pl_refreshing: HashSet::new(),
            update: None,
            update_override: None,
            update_checking: false,
            update_poll_at: None,
            displays: Vec::new(),
            weeks_edit: None,
            fb_open: false,
            fb_kind: "problem",
            fb_text: text_editor::Content::new(),
            fb_email: String::new(),
            fb_status: Said::default(),
            fb_sending: false,
            fb_flash_until: None,
            phone: PhoneMic::default(),
            tunnel: None,
            tunnel_qr: None,
            lan_qr: None,
            tunnel_new_until: None,
            viewer_qr: None,
            lan_viewer: String::new(),
            web_viewer: String::new(),
            tunnel_copied_until: None,
            viewer_copied_until: None,
            viewer_shown_until: None,
            viewer_busy: false,
            search: String::new(),
            folded,
            cur: [MAIN_PARTS[0].to_string(), SIDE_PARTS[0].to_string()],
            hold_until: None,
            tops: Tops::default(),
            confirm: None,
            replays: 0,
            window: None,
            size: None,
            scale: None,
        };
        let boot = Task::batch([
            st.get("/api/update", Message::Update),
            st.get("/api/phrases", Message::Phrases),
            st.get("/api/status", Message::Status),
            st.get("/api/remote/pin", Message::Pin),
            st.get("/api/tunnel", Message::Tunnel),
            st.get("/api/model", Message::Model),
            st.get("/api/speech", Message::Speech),
            st.get("/api/settings", Message::Loaded),
            st.post("/api/speech/devices", Value::Null, Message::Done),
        ]);
        (st, boot)
    }

    // ---- the calls ----

    fn get(&self, path: &str, then: fn(Answer) -> Message) -> Task<Message> {
        let (c, p) = (self.client.clone(), path.to_string());
        Task::perform(off(move || c.get(&p)), move |r| then(r.unwrap_or_else(lost)))
    }
    fn post(&self, path: &str, body: Value, then: impl Fn(Answer) -> Message + Send + 'static) -> Task<Message> {
        let (c, p) = (self.client.clone(), path.to_string());
        Task::perform(off(move || c.post(&p, &body)), move |r| then(r.unwrap_or_else(lost)))
    }

    // ---- what the program reads ----

    /// The settings as they are on this screen now (what the preview shows: the page's `vfSettings`).
    pub fn values(&self) -> &Map<String, Value> {
        &self.s
    }
    /// "Try it in the preview" (and a new effect chosen) counts up: the preview plays the change again.
    pub fn replays(&self) -> u64 {
        self.replays
    }
    /// The language the screen speaks (it changes when "Menus and help" is changed and saved).
    pub fn lang(&self) -> Lang {
        i18n::lang()
    }
    /// What is waiting to be saved.
    pub fn pending(&self) -> &Map<String, Value> {
        &self.pending
    }
    /// The question waiting for OK or Cancel (the page's `confirm()`), if any.
    pub fn question(&self) -> Option<&str> {
        self.confirm.as_ref().map(|c| c.0.as_str())
    }
    /// The red line at the top (the page's banner), if any.
    pub fn banner(&self) -> Option<&str> {
        self.banner.as_deref()
    }

    /// What each control shows now (for the tests and the notes): (setting or control, what it shows).
    pub fn controls(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for k in TOGGLES {
            out.push((k.to_string(), if is_on(&self.s, k) { "on".into() } else { "off".into() }));
        }
        for (k, ..) in RANGES {
            if k == "recordKeepWeeks" {
                continue;
            }
            let (v, w) = range_value(&self.s, k);
            out.push((k.to_string(), format!("{} | {w}", js_num(v))));
        }
        let mark = |k: &str, d: &str| str_or(&self.s, k, d);
        let font = mark("font", "");
        out.push(("font".into(), if font == "amiri" { "naskh".into() } else { font }));
        out.push(("slideLook".into(), mark("slideLook", "own")));
        out.push(("layout".into(), str_of(self.s.get("layout"))));
        out.push(("background".into(), str_of(self.s.get("background"))));
        out.push(("transition".into(), mark("transition", "rise")));
        out.push(("listenLang".into(), mark("listenLang", "ar")));
        out.push(("uiLang".into(), mark("uiLang", "en")));
        out.push(("speechProvider".into(), mark("speechProvider", "google")));
        let w = weeks(&self.s);
        out.push(("recordKeepWeeks".into(), format!("{w} {}", weeks_unit(w))));
        let id = str_of(self.s.get("displayId"));
        let label = self.displays.iter().find(|d| d.id == id).map_or("Automatic: the second screen (projector)".to_string(), |d| d.label.clone());
        out.push(("displayId".into(), label));
        out.push(("englishVersion".into(), en_current(&self.s, self.en_list.as_ref()).1));
        out.push(("modelGroup".into(), if on_pc(&self.s, self.model.as_ref()) { "shown".into() } else { "hidden".into() }));
        out.push(("sttBox".into(), if str_of(self.s.get("speechProvider")) == "soniox" { "shown".into() } else { "hidden".into() }));
        out.push(("cardOnly".into(), card_only_names(&self.s).join(", ")));
        out.push(("noRaw".into(), if self.no_raw() { "shown".into() } else { "hidden".into() }));
        out
    }
    /// "A phone's microphone" (tests): open, its link's state, the link
    pub fn phone(&self) -> (bool, &str, &str) {
        (self.phone.open, &self.phone.state, &self.phone.url)
    }
    /// The microphone is open and its driver has no raw sound, though it is asked for: only Windows' own settings can
    /// turn the driver's effects off.
    fn no_raw(&self) -> bool {
        let inp = &self.eng["inputState"];
        is_on(&self.s, "micRaw") && inp["kind"] == "mic" && inp["ok"] == true && inp["raw"] == false
    }

    // ---- set and save (the page's set() and save()) ----

    fn set(&mut self, k: &str, v: Value) {
        self.s.insert(k.to_string(), v.clone());
        self.pending.insert(k.to_string(), v);
        self.save_at = Some(Instant::now() + SAVE_DELAY);
    }
    fn save(&mut self) -> Task<Message> {
        self.save_at = None;
        let body = Value::Object(std::mem::take(&mut self.pending));
        self.post("/api/settings", body, Message::Saved)
    }

    fn fold_save(&self) {
        let list: Vec<&str> = MAIN_PARTS.iter().copied().filter(|p| self.folded.contains(p)).collect();
        self.shell.set_local(FOLD_KEY, &serde_json::to_string(&list).unwrap_or_else(|_| "[]".into()));
    }

    fn measure(&self, then: impl Fn(Tops) -> Message + Send + 'static) -> Task<Message> {
        iced::advanced::widget::operate(tops::Measure::new(&[&MAIN_PARTS[..], &SIDE_PARTS[..]].concat(), &GROUPS)).map(then)
    }

    /// spy(): the tab of the part in view lights up (the last part whose top is near the column's top; the last part
    /// at the very end).
    fn spy(&mut self) {
        if self.hold_until.is_some_and(|h| Instant::now() < h) {
            return;
        }
        for col in 0..2 {
            let names: &[&str] = if col == 0 { &MAIN_PARTS } else { &SIDE_PARTS };
            let parts: Vec<(&str, f32)> =
                names.iter().filter_map(|n| self.tops.of(n).filter(|p| p.0 == col && p.2 > 0.0).map(|p| (*n, p.1))).collect();
            let Some(first) = parts.first() else { continue };
            let (view_h, content_h, off) = self.tops.cols[col];
            let mut cur = first.0;
            for p in &parts {
                if p.1 - off <= 110.0 {
                    cur = p.0;
                }
            }
            if off > 0.0 && off + view_h >= content_h - 4.0 {
                cur = parts[parts.len() - 1].0;
            }
            self.cur[col] = cur.to_string();
        }
    }

    fn jump(&mut self, id: &str) -> Task<Message> {
        let Some(id) = MAIN_PARTS.iter().chain(SIDE_PARTS.iter()).copied().find(|p| *p == id) else { return Task::none() };
        if self.folded.remove(id) {
            self.fold_save();
        }
        self.hold_until = Some(Instant::now() + Duration::from_millis(900));
        let col = usize::from(SIDE_PARTS.contains(&id));
        self.cur[col] = id.to_string();
        let id = id.to_string();
        self.measure(move |t| Message::JumpTo(id.clone(), t))
    }

    fn after_saved(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for a in std::mem::take(&mut self.after_save) {
            match a {
                After::Lang(l) => i18n::set_lang(i18n::lang_of(&l)),
                After::Test(p) => tasks.push(self.update(Message::KeyTest(p))),
                After::Tutorial => self.shell.show_tutorial(),
            }
        }
        Task::batch(tasks)
    }

    fn en_load(&mut self, refresh: bool) -> Task<Message> {
        self.en_loading = true;
        self.get(if refresh { "/api/english/list?refresh=1" } else { "/api/english/list" }, Message::EnList)
    }

    fn phone_link(&mut self) -> Task<Message> {
        self.phone.state.clear();
        self.post("/api/mic/link", json!({ "action": "open" }), Message::PhoneLink)
    }
    fn tunnel_paint(&mut self, st: Value) {
        let v = tunnel_view(&st);
        self.web_viewer = v.web_viewer.clone();
        if let Some(u) = &v.url {
            if self.tunnel_qr.as_ref().is_none_or(|q| &q.0 != u) {
                self.tunnel_qr = qr::picture(u, 2, 4).map(|h| (u.clone(), h));
            }
        }
        self.tunnel = Some(st);
        self.viewer_paint();
    }
    /// The remote's code for a phone on this network (30 Dec 2026, the user: "right away I tried to use my phone as a remote. It took
    /// 30 seconds to create a QR code"): there at once, whatever Cloudflare does
    fn lan_paint(&mut self) {
        let page = lan_remote(&self.status);
        let url = if page.is_empty() || self.pin.is_empty() { String::new() } else { format!("{page}#p={}", self.pin) };
        if self.lan_qr.as_ref().is_none_or(|q| q.0 != url) {
            self.lan_qr = Some(&url).filter(|u| !u.is_empty()).and_then(|u| qr::picture(u, 2, 4)).map(|h| (url, h));
        }
    }
    fn viewer_paint(&mut self) {
        let url = self.viewer_url();
        if !url.is_empty() && self.viewer_qr.as_ref().is_none_or(|q| q.0 != url) {
            self.viewer_qr = qr::picture(&url, 2, 4).map(|h| (url.clone(), h));
        }
    }
    /// The viewer's link now (`webViewer || lanViewer`).
    fn viewer_url(&self) -> String {
        if self.web_viewer.is_empty() { self.lan_viewer.clone() } else { self.web_viewer.clone() }
    }

    fn add_log(&mut self, lines: &[String]) {
        let joined = lines.join("\n");
        if self.log.is_empty() || self.log == "(nothing yet)" {
            self.log = joined;
        } else {
            self.log = format!("{}\n{joined}", self.log);
        }
        let n = self.log.chars().count();
        if n > 60000 {
            self.log = self.log.chars().skip(n - 50000).collect();
        }
    }

    fn weeks_commit(&mut self) {
        if let Some(t) = self.weeks_edit.take() {
            self.set("recordKeepWeeks", Value::from(weeks_typed(&t)));
        }
    }

    /// Something is due later (a save, words to take back, the meter): the screen ticks.
    fn ticking(&self) -> bool {
        let now = Instant::now();
        self.save_at.is_some()
            || self.saved_until.is_some()
            || self.phrase_status_until.is_some()
            || self.restart_until.is_some()
            || self.update_poll_at.is_some()
            || self.keys.iter().any(|k| k.test_at.is_some())
            || self.tunnel_copied_until.is_some()
            || self.tunnel_new_until.is_some()
            || self.viewer_copied_until.is_some()
            || self.viewer_shown_until.is_some()
            || self.fb_flash_until.is_some()
            || self.level_at.is_some_and(|t| now.duration_since(t) < Duration::from_secs(2))
            || self.lvl > 0.01
    }

    /// The event stream (as the page's EventSource) and, while something is due, a tick.
    pub fn subscription(&self) -> Subscription<Message> {
        let mut all = vec![Subscription::run_with(Feed(self.client.clone()), feed).map(Message::Event)];
        if self.ticking() {
            all.push(iced::time::every(Duration::from_millis(50)).map(|_| Message::Tick));
        }
        if self.window.is_none() {
            all.push(iced::event::listen_with(|e, _, id| matches!(e, iced::Event::Window(iced::window::Event::Opened { .. })).then_some(Message::Window(id))));
        }
        Subscription::batch(all)
    }

    pub fn update(&mut self, m: Message) -> Task<Message> {
        // (a number of weeks typed and left: the page's "change" came when the field lost the focus)
        if self.weeks_edit.is_some()
            && !matches!(m, Message::WeeksTyped(_) | Message::Tick | Message::Event(_) | Message::Scrolled(..) | Message::Measured(_) | Message::Seen(_) | Message::Window(_))
        {
            self.weeks_commit();
            if matches!(m, Message::WeeksDone) {
                return Task::none();
            }
        }
        match m {
            Message::Loaded(Ok(j)) => {
                self.s = match j {
                    Value::Object(o) => o,
                    _ => Map::new(),
                };
                self.loaded = true;
                i18n::set_lang(i18n::lang_of(&str_of(self.s.get("uiLang"))));
                let mut t = vec![self.en_load(false), self.measure(Message::Measured)];
                if self.shell.desktop() {
                    let sh = self.shell.clone();
                    t.push(Task::perform(off(move || sh.displays()), |d| Message::Displays(d.unwrap_or_default())));
                }
                return Task::batch(t);
            }
            Message::Loaded(Err(_)) => self.banner = Some("Arabic Church Assistant's server is not reachable.".into()),
            Message::Status(Ok(st)) => {
                self.version = str_of(st.get("version"));
                self.lan_viewer = lan_viewer(&st);
                self.status = st;
                self.viewer_paint();
                self.lan_paint();
            }
            Message::Pin(Ok(j)) => {
                if truthy(j.get("pin")) {
                    self.pin = str_of(j.get("pin"));
                    self.lan_paint();
                }
            }
            Message::Speech(Ok(j)) => {
                if let Some(h) = j.get("hardware") {
                    if h.get("platform").and_then(Value::as_str) == Some("darwin") && truthy(h.get("checked")) {
                        self.mac = true;
                    }
                    if let Some(n) = hardware_note(h, self.model.as_ref()) {
                        self.auto_note = Some(n);
                    }
                }
                if truthy(j.get("devices")) {
                    self.devices = j["devices"].clone();
                }
                let lines: Vec<String> =
                    j.get("log").and_then(Value::as_array).map(|a| a.iter().map(|l| str_of(Some(l))).collect()).unwrap_or_default();
                let lines = if lines.is_empty() { vec!["(nothing yet)".to_string()] } else { lines };
                self.add_log(&lines);
                if let Some(u) = j.get("usage").and_then(usage_text) {
                    self.usage = u;
                }
                self.eng = j;
            }
            Message::Model(Ok(j)) => self.model = Some(j),
            Message::Phrases(Ok(j)) => {
                self.phrases = phrase_list(&j);
                self.phrases_custom = truthy(j.get("custom"));
            }
            Message::Phrases(Err(_)) => self.phrase_status = "Could not read the list.".into(),
            Message::PhrasesSent(r) => match r {
                Ok(j) => {
                    self.phrases = phrase_list(&j);
                    self.phrases_custom = truthy(j.get("custom"));
                    self.phrase_status = "✓ Saved".into();
                    self.phrase_status_until = Some(Instant::now() + Duration::from_millis(2500));
                }
                Err(e) => {
                    self.phrase_status = e;
                    self.phrase_status_until = None;
                }
            },
            Message::Update(Ok(u)) => {
                self.update_override = None;
                if update_busy(&u) {
                    self.update_poll_at = Some(Instant::now() + Duration::from_secs(3));
                }
                self.update = Some(u);
            }
            Message::UpdateChecked(r) => {
                if let Ok(u) = r {
                    self.update_override = None;
                    self.update = Some(u);
                }
                self.update_checking = false;
                self.update_poll_at = None;
                return self.get("/api/update", Message::Update);
            }
            Message::UpdateRestarted(r) => match r {
                Ok(_) => self.update_override = Some("Restarting…".into()),
                Err(e) => self.banner = Some(said(&e).unwrap_or("Could not restart").to_string()),
            },
            Message::Tunnel(Ok(j)) => self.tunnel_paint(j),
            Message::TunnelDone(r) => {
                let st = r.unwrap_or_else(|e| json!({ "state": "error", "message": e }));
                self.tunnel_paint(st);
            }
            Message::EnList(r) => {
                self.en_loading = false;
                self.en_asking = false;
                match r {
                    Ok(j) => {
                        self.en_error = None;
                        let stale = en_list_stale(&self.s, &j);
                        self.en_list = Some(j);
                        if stale && self.loaded {
                            return self.en_load(false);
                        }
                    }
                    Err(e) => {
                        if self.en_list.is_none() {
                            self.en_error = Some(format!("Could not get the list ({e})."));
                        }
                    }
                }
            }
            Message::Saved(r) => {
                match r {
                    Ok(_) => {
                        self.banner = None;
                        self.saved_until = Some(Instant::now() + Duration::from_millis(1500));
                    }
                    Err(e) => {
                        self.banner = Some(format!("Could not save: {e}"));
                        self.after_save.retain(|a| !matches!(a, After::Lang(_)));
                    }
                }
                return self.after_saved();
            }
            Message::SttSaved(Ok(j)) => {
                merge(&mut self.s, &j);
                self.stt_editing = false;
                self.stt_key.clear();
            }
            Message::KeySaved(p, r) => {
                let p = p.min(1);
                match r {
                    Err(e) if e == NO_ANSWER => return Task::none(),
                    Ok(j) => {
                        self.keys[p].editing = false;
                        merge(&mut self.s, &j);
                        self.keys[p].status = Said::ok("✓ Key saved.");
                    }
                    Err(e) => self.keys[p].status = Said::bad(said(&e).unwrap_or("Could not save the key")),
                }
                self.keys[p].input.clear();
                return self.en_load(false);
            }
            Message::KeyTested(p, r) => {
                let p = p.min(1);
                self.keys[p].status = match r {
                    Ok(j) if truthy(j.get("ok")) => {
                        let text: String = str_of(j.get("text")).chars().take(90).collect();
                        Said::ok(format!("✓ Works — John 3:16 ({}): “{text}…”", str_of(j.get("version"))))
                    }
                    Ok(j) => Said::bad(format!("✗ {}", str_of(j.get("error")))),
                    Err(e) if e == NO_ANSWER => return Task::none(),
                    Err(e) => Said::bad(format!("✗ {}", said(&e).unwrap_or("no answer"))),
                };
            }
            Message::PlAdded(r) => {
                self.pl_adding = false;
                match r {
                    Ok(_) => {
                        self.pl_input.clear();
                        self.banner = None;
                    }
                    Err(e) if e == NO_ANSWER => {}
                    Err(e) => self.banner = Some(said(&e).unwrap_or("Could not add it").to_string()),
                }
            }
            Message::FbSent(r) => {
                self.fb_sending = false;
                match r {
                    Ok(_) => {
                        self.shell.set_local(EMAIL_KEY, self.fb_email.trim());
                        self.fb_text = text_editor::Content::new();
                        self.fb_open = false;
                        self.fb_status = Said::ok("✓ Sent. Thank you!");
                    }
                    Err(e) => self.fb_status = Said::bad(e),
                }
            }
            Message::ViewerShown(r) => {
                self.viewer_busy = false;
                match r {
                    Ok(_) => self.viewer_shown_until = Some(Instant::now() + Duration::from_secs(2)),
                    Err(e) => self.banner = Some(e),
                }
            }
            Message::Status(Err(_))
            | Message::Pin(Err(_))
            | Message::Speech(Err(_))
            | Message::Model(Err(_))
            | Message::Update(Err(_))
            | Message::Tunnel(Err(_))
            | Message::SttSaved(Err(_))
            | Message::Done(_) => {}
            Message::Seen(Seen::First) => {
                return match self.window {
                    Some(id) => iced::window::scale_factor(id).map(|s| Message::Seen(Seen::Scale(s))),
                    None => iced::window::latest().and_then(iced::window::scale_factor).map(|s| Message::Seen(Seen::Scale(s))),
                };
            }
            Message::Seen(Seen::Scale(s)) => self.scale = Some(s),
            Message::Seen(Seen::Size(s)) => {
                self.size = Some(s);
                // (its parts stand elsewhere now)
                return self.measure(Message::Measured);
            }
            Message::Window(id) => {
                if self.window.is_none() {
                    self.window = Some(id);
                    return iced::window::scale_factor(id).map(|s| Message::Seen(Seen::Scale(s)));
                }
            }
            Message::Displays(d) => self.displays = d,
            Message::Event(e) => return self.event(e),
            Message::Focused => return self.post("/api/speech/devices", Value::Null, Message::Done),
            Message::Tick => return self.tick(),

            // ---- settings ----
            Message::Toggle(k, on) => self.set(k, Value::Bool(on)),
            Message::Range(k, v) => {
                let (lo, hi, step, _) = range_of(k);
                let v = on_step(v, lo, hi, step);
                let v = if k == "transitionMs" { v.trunc() } else { v };
                self.set(k, jsn(v));
            }
            Message::Choose(k, v) => {
                self.set(k, Value::from(v));
                if k == "transition" {
                    self.replays += 1;
                }
            }
            Message::UiLang(v) => {
                if v == str_or(&self.s, "uiLang", "en") {
                    return Task::none();
                }
                self.set("uiLang", Value::from(v.clone()));
                self.after_save.push(After::Lang(v));
                return self.save();
            }
            Message::WeeksBy(d) => {
                let base = weeks(&self.s);
                self.set("recordKeepWeeks", Value::from((base + d).clamp(1, 52)));
            }
            Message::WeeksTyped(t) => self.weeks_edit = Some(t),
            Message::WeeksDone => self.weeks_commit(),
            Message::DisplayId(id) => self.set("displayId", Value::from(id)),
            Message::CardOnlyClear => self.set("cardOnly", json!([])),
            Message::Input(kind, name) => {
                let key = if kind == "mic" { "micName" } else { "speakerName" };
                self.s.insert("inputKind".into(), Value::from(kind.clone()));
                self.s.insert(key.into(), Value::from(name.clone()));
                return self.post("/api/speech/input", json!({ "kind": kind, "name": name }), Message::Done);
            }

            Message::PhoneMic => {
                self.phone.open = !self.phone.open;
                if self.phone.open {
                    return self.phone_link();
                }
            }
            Message::PhoneAgain => return self.phone_link(),
            Message::PhoneLink(r) => {
                let l = r.unwrap_or_else(|_| json!({ "state": "error" }));
                (self.phone.state, self.phone.message, self.phone.url) = (str_of(l.get("state")), str_of(l.get("message")), str_of(l.get("url")));
                let url = &self.phone.url;
                if !url.is_empty() && self.phone.qr.as_ref().is_none_or(|q| &q.0 != url) {
                    self.phone.qr = qr::picture(url, 0, 6).map(|h| (url.clone(), h));
                }
            }

            // ---- keys ----
            Message::SttChange => {
                self.stt_editing = true;
                return iced::widget::operation::focus(view::STT_KEY_ID);
            }
            Message::SttKey(v) => self.stt_key = v,
            Message::SttSave => {
                let v = self.stt_key.trim().to_string();
                if self.s.get("speechProvider").and_then(Value::as_str) != Some("soniox") || v.is_empty() {
                    return Task::none();
                }
                return self.post("/api/english/keys", json!({ "sonioxKey": v }), Message::SttSaved);
            }
            Message::KeyChange(p) => {
                let p = p.min(1);
                self.keys[p].editing = true;
                return iced::widget::operation::focus(view::KEY_IDS[p]);
            }
            Message::KeyCancel(p) => {
                let p = p.min(1);
                self.keys[p].editing = false;
                self.keys[p].input.clear();
            }
            Message::KeyInput(p, v) => self.keys[p.min(1)].input = v,
            Message::KeySave(p) => {
                let p = p.min(1);
                let v = self.keys[p].input.trim().to_string();
                if v.is_empty() {
                    return Task::none();
                }
                let field = if p == 0 { "esvKey" } else { "apiBibleKey" };
                let mut body = Map::new();
                body.insert(field.into(), Value::from(v));
                return self.post("/api/english/keys", Value::Object(body), move |r| Message::KeySaved(p, r));
            }
            Message::KeyTest(p) => {
                let p = p.min(1);
                self.keys[p].status = Said::plain("Testing…");
                // (let a just-changed choice reach the server)
                self.keys[p].test_at = Some(Instant::now() + Duration::from_millis(400));
            }

            // ---- English on screen ----
            Message::EnPick => {
                self.en_open = !self.en_open;
                if self.en_open {
                    // (the chosen one in view: `box.scrollTop = chosenRow.offsetTop - 60`)
                    let at = self.en_list.as_ref().and_then(|l| en_rows(&self.s, l, &self.en_search).iter().position(|r| r.on)).unwrap_or(0);
                    let y = (at as f32 * view::EN_ROW_H - 60.0).max(0.0).round();
                    return Task::batch([
                        iced::widget::operation::focus(view::EN_SEARCH_ID),
                        iced::widget::operation::scroll_to(view::EN_LIST_ID, scrollable::AbsoluteOffset { x: None, y: Some(y) }),
                    ]);
                }
            }
            Message::EnSearch(q) => self.en_search = q,
            Message::EnEscape => {
                if self.en_search.is_empty() {
                    self.en_open = false;
                } else {
                    self.en_search.clear();
                }
            }
            Message::EnChoose(i) => {
                let Some(it) = self.en_list.as_ref().and_then(|l| l.get("items")).and_then(|v| v.get(i)).cloned() else {
                    return Task::none();
                };
                for (k, v) in en_pick(&it) {
                    self.s.insert(k.clone(), v.clone());
                    self.pending.insert(k, v);
                }
                self.en_open = false;
                let v = it.get("v").and_then(Value::as_str).unwrap_or("");
                if v == "esv" && truthy(self.s.get("esvKeySet")) {
                    self.after_save.push(After::Test(0));
                }
                if v == "apibible" {
                    self.after_save.push(After::Test(1));
                }
                return self.save();
            }
            Message::EnRefresh => {
                self.en_asking = true;
                return self.en_load(true);
            }

            // ---- set prayers ----
            Message::PhText(i, v) => set_field(&mut self.phrases, i, "text", Value::from(v)),
            Message::PhRef(i, v) => set_field(&mut self.phrases, i, "ref", Value::from(v)),
            Message::PhAction(i, v) => set_field(&mut self.phrases, i, "action", Value::from(v)),
            Message::PhOff(i) => {
                if let Some(p) = self.phrases.get_mut(i) {
                    let off = truthy(p.get("off"));
                    p.insert("off".into(), Value::Bool(!off));
                }
            }
            Message::PhDel(i) => {
                if i < self.phrases.len() {
                    self.phrases.remove(i);
                }
            }
            Message::PhAdd => {
                let mut p = Map::new();
                p.insert("text".into(), Value::from(""));
                p.insert("action".into(), Value::from("ignore"));
                self.phrases.push(p);
                return iced::widget::operation::focus(view::PH_NEW_ID);
            }
            Message::PhSave => {
                let list: Vec<Value> = self.phrases.iter().cloned().map(Value::Object).collect();
                return self.post("/api/phrases", json!({ "phrases": list }), Message::PhrasesSent);
            }
            Message::PhReset => {
                self.confirm =
                    Some(("Go back to the built-in list of set prayers? Your changes to the list are removed.".into(), Then::PhReset));
            }

            // ---- playlists ----
            Message::PlInput(v) => self.pl_input = v,
            Message::PlAdd => {
                let url = self.pl_input.trim().to_string();
                if url.is_empty() || self.pl_adding {
                    return Task::none();
                }
                self.pl_adding = true;
                return self.post("/api/videos/add", json!({ "url": url }), Message::PlAdded);
            }
            Message::PlRefresh(id) => {
                self.pl_refreshing.insert(id);
                return self.post("/api/videos/refresh", Value::Null, Message::Done);
            }
            Message::PlRemove(id, title) => self.confirm = Some((format!("Remove the playlist “{title}”?"), Then::PlRemove(id))),

            Message::YoutubeAccount(sign_in) => self.shell.youtube_account(sign_in),
            Message::SoundPanel => self.shell.sound_panel(),

            // ---- the speech engine ----
            Message::EngRestart => {
                self.restart_until = Some(Instant::now() + Duration::from_secs(3));
                return self.post("/api/speech/restart", Value::Null, Message::Done);
            }
            Message::EngLog => self.log_open = !self.log_open,

            // ---- updates ----
            Message::UpdateCheck => {
                self.update_checking = true;
                self.update_override = Some("Looking for a new version…".into());
                return self.post("/api/update/check", Value::Null, Message::UpdateChecked);
            }
            Message::UpdateRestart => return self.post("/api/update/restart", Value::Null, Message::UpdateRestarted),
            Message::Link(u) => self.shell.open_external(&u),

            // ---- display, screens ----
            Message::TransitionTry => self.replays += 1,
            Message::CastOpen => self.shell.open_in_browser("/cast"),
            Message::OpenFolder(which) => {
                if self.shell.desktop() {
                    self.shell.open_folder(which);
                } else {
                    self.banner = Some(format!("It is the data\\{which} folder inside the Arabic Church Assistant folder."));
                }
            }
            Message::Tutorial => {
                if !self.pending.is_empty() {
                    self.after_save.push(After::Tutorial);
                    return self.save();
                }
                self.shell.show_tutorial();
            }
            Message::SonioxHelp => self.shell.soniox_steps(i18n::lang()),
            Message::Close => self.shell.close(),

            // ---- ideas and problems ----
            Message::FbOpen => {
                self.fb_open = true;
                self.fb_status = Said::default();
                if self.fb_email.is_empty() {
                    self.fb_email = self.shell.get_local(EMAIL_KEY).unwrap_or_default();
                }
            }
            Message::FbKind(k) => self.fb_kind = k,
            Message::FbText(a) => self.fb_text.perform(a),
            Message::FbEmail(e) => self.fb_email = e,
            Message::FbCancel => {
                self.fb_open = false;
                self.fb_status = Said::default();
            }
            Message::FbSend => {
                let text = self.fb_text.text().trim().to_string();
                let email = self.fb_email.trim().to_string();
                if text.is_empty() {
                    self.fb_status = Said::plain("Write what happened, or your idea.");
                    return Task::none();
                }
                if !email_ok(&email) {
                    self.fb_status = Said::plain("Write your email address, so the developer can answer.");
                    return Task::none();
                }
                self.fb_sending = true;
                self.fb_status = Said::plain("Sending…");
                return self.post("/api/feedback", json!({ "kind": self.fb_kind, "text": text, "email": email }), Message::FbSent);
            }
            Message::WriteToDeveloper => {
                let _ = self.update(Message::FbOpen);
                self.fb_flash_until = Some(Instant::now() + Duration::from_millis(1800));
                return self.jump("feedback");
            }

            // ---- phone remote, viewer ----
            Message::TunnelToggle(on) => return self.tunnel_do(if on { "start" } else { "stop" }, "Starting…"),
            Message::TunnelNew => {
                self.tunnel_new_until = Some(Instant::now() + Duration::from_secs(12));
                return self.tunnel_do("renew", "Making a new link…");
            }
            Message::TunnelCopy => {
                let url = self.tunnel.as_ref().and_then(|t| tunnel_view(t).url).unwrap_or_default();
                if self.shell.copy(&url) {
                    self.tunnel_copied_until = Some(Instant::now() + Duration::from_millis(1500));
                }
            }
            Message::ViewerCopy => {
                if self.shell.copy(&self.viewer_url()) {
                    self.viewer_copied_until = Some(Instant::now() + Duration::from_millis(1500));
                }
            }
            Message::ViewerShow => {
                self.viewer_busy = true;
                return self.post("/api/links/show", json!({ "kind": "viewer" }), Message::ViewerShown);
            }

            // ---- the page ----
            Message::Tab(id) => return self.jump(id),
            Message::Fold(id) => {
                if !self.folded.remove(id) {
                    self.folded.insert(id);
                }
                self.fold_save();
                return self.measure(Message::Measured);
            }
            Message::FoldAll => {
                let fold = !MAIN_PARTS.iter().all(|p| self.folded.contains(p));
                self.folded = if fold { MAIN_PARTS.iter().copied().collect() } else { BTreeSet::new() };
                self.fold_save();
                return self.measure(Message::Measured);
            }
            Message::Search(q) => {
                self.search = q;
                return self.after_search();
            }
            Message::SearchEscape => {
                self.search.clear();
                return self.after_search();
            }
            Message::Scrolled(col, vp) => {
                if col < 2 {
                    let b = vp.bounds();
                    self.tops.cols[col] = (b.height, vp.content_bounds().height, vp.absolute_offset().y);
                }
                return self.measure(Message::Measured);
            }
            Message::Measured(t) => {
                self.tops = t;
                self.spy();
            }
            Message::JumpTo(id, t) => {
                self.tops = t;
                let Some((col, top, _)) = self.tops.of(&id) else { return Task::none() };
                let names: &[&str] = if col == 0 { &MAIN_PARTS } else { &SIDE_PARTS };
                let first = names.iter().find(|n| self.tops.of(n).is_some_and(|p| p.2 > 0.0)).is_some_and(|n| **n == id);
                let y = if first { 0.0 } else { (top - 18.0).max(0.0) };
                let target = if col == 0 { tops::MAIN_ID } else { tops::SIDE_ID };
                return iced::widget::operation::scroll_to(target, scrollable::AbsoluteOffset { x: None, y: Some(y) });
            }
            Message::ConfirmYes => match self.confirm.take() {
                Some((_, Then::PhReset)) => return self.post("/api/phrases", json!({ "reset": true }), Message::PhrasesSent),
                Some((_, Then::PlRemove(id))) => return self.post("/api/videos/remove", json!({ "id": id }), Message::Done),
                None => {}
            },
            Message::ConfirmNo => self.confirm = None,
            Message::GoTo(hash) => return self.go_to(&hash),
        }
        Task::none()
    }

    fn tunnel_do(&mut self, action: &str, note: &str) -> Task<Message> {
        self.tunnel_paint(json!({ "state": if action == "stop" { "off" } else { "starting" }, "message": note }));
        self.post("/api/tunnel", json!({ "action": action }), Message::TunnelDone)
    }

    /// findSettings() after the words change: the middle column back to its top, the right one at the first part
    /// that matches.
    fn after_search(&mut self) -> Task<Message> {
        let words = words_of(self.search.trim());
        let side = view::side_found(&words);
        let mut t = vec![iced::widget::operation::scroll_to(tops::MAIN_ID, scrollable::AbsoluteOffset { x: None, y: Some(0.0) })];
        if let Some(first) = side.first() {
            let id = first.to_string();
            t.push(self.measure(move |tp| Message::JumpTo(id.clone(), tp)));
        } else {
            t.push(self.measure(Message::Measured));
        }
        Task::batch(t)
    }

    fn go_to(&mut self, hash: &str) -> Task<Message> {
        if hash == "feedback" {
            return self.update(Message::WriteToDeveloper);
        }
        if hash == "engine" {
            self.log_open = true;
        }
        if MAIN_PARTS.contains(&hash) {
            return self.jump(hash);
        }
        let Some(g) = GROUPS.iter().copied().find(|g| *g == hash) else { return Task::none() };
        let sec = view::group_part(g);
        if self.folded.remove(sec) {
            self.fold_save();
        }
        self.hold_until = Some(Instant::now() + Duration::from_millis(900));
        self.cur[0] = sec.to_string();
        let key = format!("grp-{g}");
        self.measure(move |t| Message::JumpTo(key.clone(), t))
    }

    fn event(&mut self, e: Event) -> Task<Message> {
        match e.name.as_str() {
            "tunnel" => {
                let link = if self.phone.open { self.get("/api/mic/link", Message::PhoneLink) } else { Task::none() };
                return Task::batch([self.get("/api/tunnel", Message::Tunnel), link]);
            }
            // (a phone began: its code has done its work)
            "mic" => self.phone.open &= !(truthy(e.data.get("phone")) && e.data.get("muted").is_none()),
            "settings" => {
                if self.pending.is_empty() {
                    merge(&mut self.s, &e.data);
                    // (render() asked for the list again when a key came or went)
                    if !self.en_loading && self.en_list.as_ref().is_some_and(|l| en_list_stale(&self.s, l)) {
                        return self.en_load(false);
                    }
                }
            }
            "speech" => self.eng = e.data,
            "model" => self.model = Some(e.data),
            "speech-log" => {
                let lines: Vec<String> = e.data.as_array().map(|a| a.iter().map(|l| str_of(Some(l))).collect()).unwrap_or_default();
                self.add_log(&lines);
            }
            "devices" => {
                if truthy(Some(&e.data)) {
                    self.devices = e.data;
                }
            }
            "level" => {
                let db = e.data.get("db").map_or(-100.0, |v| num_of(Some(v)));
                self.level = (if db.is_nan() { -100.0 } else { db }, num_of(e.data.get("speech")));
                self.level_at = Some(Instant::now());
            }
            "videos" => {
                self.playlists = e.data;
                self.pl_refreshing.clear();
            }
            _ => {}
        }
        Task::none()
    }

    fn tick(&mut self) -> Task<Message> {
        let now = Instant::now();
        let gone = |t: &mut Option<Instant>| {
            if t.is_some_and(|x| now >= x) {
                *t = None;
            }
        };
        gone(&mut self.saved_until);
        gone(&mut self.restart_until);
        gone(&mut self.tunnel_copied_until);
        gone(&mut self.tunnel_new_until);
        gone(&mut self.viewer_copied_until);
        gone(&mut self.viewer_shown_until);
        gone(&mut self.fb_flash_until);
        if self.phrase_status_until.is_some_and(|x| now >= x) {
            self.phrase_status_until = None;
            self.phrase_status.clear();
        }
        // the meter: up at once, down slowly (the page's `lvl = lvl * 0.9 + pct * 0.1` a frame)
        let frames = self.last_tick.map_or(1.0, |t| now.duration_since(t).as_secs_f64() * 60.0).clamp(0.0, 60.0);
        self.last_tick = Some(now);
        if self.level_at.is_some_and(|t| now.duration_since(t) > Duration::from_secs(2)) {
            self.level = (-100.0, 0.0);
        }
        let pct = ((self.level.0 + 60.0) / 54.0).clamp(0.0, 1.0);
        self.lvl = if pct > self.lvl { pct } else { pct + (self.lvl - pct) * 0.9f64.powf(frames) };
        let mut tasks = Vec::new();
        if self.save_at.is_some_and(|x| now >= x) {
            tasks.push(self.save());
        }
        if self.update_poll_at.is_some_and(|x| now >= x) {
            self.update_poll_at = None;
            tasks.push(self.get("/api/update", Message::Update));
        }
        for p in 0..2 {
            if self.keys[p].test_at.is_some_and(|x| now >= x) {
                self.keys[p].test_at = None;
                tasks.push(self.post("/api/english/test", Value::Null, move |r| Message::KeyTested(p, r)));
            }
        }
        Task::batch(tasks)
    }
}

fn merge(s: &mut Map<String, Value>, j: &Value) {
    if let Some(o) = j.as_object() {
        for (k, v) in o {
            s.insert(k.clone(), v.clone());
        }
    }
}
fn phrase_list(j: &Value) -> Vec<Map<String, Value>> {
    j.get("phrases").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_object().cloned()).collect()).unwrap_or_default()
}
fn set_field(list: &mut [Map<String, Value>], i: usize, k: &str, v: Value) {
    if let Some(p) = list.get_mut(i) {
        p.insert(k.into(), v);
    }
}

/// The client, to start the event stream once per server.
struct Feed(Client);
impl std::hash::Hash for Feed {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.0.base().hash(h);
    }
}
fn feed(f: &Feed) -> impl iced::futures::Stream<Item = Event> + use<> {
    use iced::futures::SinkExt;
    let rx = f.0.events();
    let (mut tx, out) = iced::futures::channel::mpsc::channel(256);
    let _ = std::thread::Builder::new().name("aca-settings-events".into()).spawn(move || {
        while let Ok(e) = rx.recv() {
            if iced::futures::executor::block_on(tx.send(e)).is_err() {
                break;
            }
        }
    });
    out
}

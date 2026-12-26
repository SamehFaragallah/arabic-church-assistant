//! The window's frame: the top bar (listening, what it listens to, Automatic, Hold, search, Display options, Settings),
//! the banner, the test-recording bar, the rail, the menus and dialogs, the speech engine's state, the keys.
use crate::model::{self, fmt_time, s, truthy};
use crate::ui::*;
use crate::{Banner, Console, DisplayInfo, Message, Timer, View};
use aca_ui::Align;
use aca_ui::i18n::{is_rtl, t};
use aca_ui::theme::{self as th, Btn, Tb, Tone};
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::{Space, button, column, container, mouse_area, opaque, row, stack};
use iced::{Alignment, Border, Color, Element, Length, Padding, Task};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Menu {
    Input,
    Auto,
    Display,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ListenBtn {
    #[default]
    Off,
    On,
    Wait,
}

/// the files that are recordings, by their names' ends (what crates/speech reads)
pub(crate) const RECORDINGS: [&str; 11] = ["mp3", "m4a", "wav", "mp4", "mkv", "mov", "aac", "ogg", "opus", "webm", "flac"];
/// a path's file name
fn file_name(p: &str) -> String {
    p.rsplit(['/', '\\']).next().unwrap_or(p).to_string()
}

#[derive(Default)]
pub(crate) struct FrameUi {
    pub menu: Option<Menu>,
    pub speech: Value,
    pub devices: Value,
    pub listening: bool,
    pub button: ListenBtn,
    /// the listen button waits for the Bible (it is disabled in the page until then)
    pub ready: bool,
    pub last_latency: Option<f64>,
    pub level: (f64, f64),
    pub shown_level: f32,
    /// the list under "Listen to": (value, words, disabled)
    pub inputs: Vec<(String, String, bool)>,
    pub input_value: String,
    pub input_name: String,
    pub engine_name: String,
    pub chip: String,
    pub file: Option<Value>,
    pub seeking: bool,
    pub seek: f32,
    /// the name of the recording tested with now, or last
    pub tested: Option<String>,
    pub display_open: bool,
    /// it fills its screen (else it is a window)
    pub display_full: bool,
    pub displays: Vec<DisplayInfo>,
    pub dm_summary: String,
    pub quit: Option<bool>,
    pub confirm: Option<(String, Box<Message>)>,
    pub dl: Option<Value>,
    pub dl_hidden: bool,
    pub dl_was: String,
    pub dl_done_at: Option<Instant>,
    /// a slider of the Automatic menu while it is dragged: its setting, and where it is
    pub slide: Option<(&'static str, f32)>,
    pub lan_note: String,
    /// the Arabic Bible has its tashkeel (the status line's "Van Dyke (with tashkeel)")
    pub tashkeel: bool,
}

#[derive(Debug, Clone)]
pub enum FrameMsg {
    Model(Option<Value>),
    Status(Option<Value>),
    Lost,
    /// banner(prefix + error, 'error', key)
    Fail(String, String, String),
    /// banner(text, 'info', key, ms)
    Info(String, String, u64),
    Listen,
    ListenFailed,
    MenuToggle(Menu),
    MenusClose,
    Input(String),
    Lang(String),
    Auto(&'static str, bool),
    /// a slider of the Automatic menu (its setting), and let go
    Slide(&'static str, f32),
    SlideDone,
    Hold(bool),
    View(View),
    BannerClose,
    TestPause,
    /// on or back, in seconds; and a place in a recording by its name (a sentence of the transcript)
    TestSkip(f64),
    TestAt(String, f64),
    TestStop,
    TestSeek(f32),
    TestSeekDone,
    TestPicked(Option<PathBuf>),
    DmOpen,
    /// the display full screen, or a window again
    DmFull,
    DmNumbers,
    DmMode(String),
    DmModeDone(bool),
    DmConsole(i64),
    DmDisplay(i64),
    Displays(Vec<DisplayInfo>, bool, bool),
    Settings(String),
    Quit(bool),
    Confirm(bool),
    DlHide,
    DlRetry,
    PeekHover(u64, bool),
    PeekX(u64),
    PeekOpen(u64),
    PeekAct(u64),
    Restart,
    NoticeAct(Value, String),
    NoticeDone(String, Result<Value, String>),
}

pub(crate) const AUTO_BOXES: [(&str, &str, &str); 6] = [
    ("autoShow", "References", "A verse named aloud, «يوحنا ٣: ١٦», goes up"),
    ("autoShowQuotes", "Clear quotes", "A clear quote of a verse goes up"),
    ("catchQuotes", "Look for quotes", "Quoted verses are found and listed"),
    ("readAlong", "Follow the reading", "The next verse goes up as it is read"),
    ("songFollow", "Follow the song", "The slide being sung goes up"),
    ("videoAutoPlay", "Announced hymns", "A hymn from our playlists plays when it is announced"),
];

/// how exact a quote must be to go up by itself (quoteMatch, 1 to 5; the same words as in Settings)
fn exact_text(v: f32) -> &'static str {
    ["Loose", "Fairly loose", "Normal", "Fairly exact", "Exact"][(v.round() as usize).clamp(1, 5) - 1]
}
/// earlyText: how long before (or after) the next slide's first words are sung it goes up (1: as they are)
pub(crate) fn early_text(v: f32) -> String {
    let v = v - 1.0;
    let n = |x: f32| if x.fract() == 0.0 { format!("{}", x as i64) } else { format!("{x}") };
    if v > 0.0 {
        format!("{} s before", n(v))
    } else if v < 0.0 {
        format!("{} s after", n(-v))
    } else {
        "as it is sung".into()
    }
}

impl Console {
    // ------------------------------------------------------------------ banner / status (app.js 39-63)
    pub(crate) fn banner(&mut self, parts: Vec<(String, bool)>, info: bool, key: Option<&str>, ms: Option<u64>, button: Option<(String, Message)>) {
        self.banner = Some(Banner { parts, info, key: key.map(str::to_string), button: button.map(|(l, m)| (l, Box::new(m))), second: None, link: None });
        self.cancel(Timer::Banner);
        if let Some(ms) = ms {
            self.after(ms, Timer::Banner);
        }
    }
    pub(crate) fn info(&mut self, text: impl Into<String>, key: &str, ms: Option<u64>) {
        self.banner(vec![(text.into(), false)], true, Some(key), ms, None);
    }
    pub(crate) fn error(&mut self, text: impl Into<String>, key: &str, ms: Option<u64>) {
        self.banner(vec![(text.into(), false)], false, Some(key), ms, None);
    }
    pub(crate) fn clear_banner(&mut self, key: Option<&str>) {
        if let Some(k) = key {
            if self.banner.as_ref().and_then(|b| b.key.as_deref()) != Some(k) {
                return;
            }
        }
        self.banner = None;
    }
    pub(crate) fn lost(&mut self) {
        self.error("Lost the connection to Arabic Church Assistant's server. If this keeps happening, close Arabic Church Assistant and open it again.", "conn", None);
    }

    pub(crate) fn frame_update(&mut self, m: FrameMsg) -> Task<Message> {
        use FrameMsg as F;
        match m {
            F::Model(v) => {
                self.render_dl(v);
                Task::none()
            }
            F::Status(v) => {
                let a = v.as_ref().and_then(|v| v.get("addresses")).and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str);
                if let Some(a) = a {
                    self.frame.lan_note = format!("From another PC on this network: {a}/display");
                }
                Task::none()
            }
            F::Lost => {
                self.lost();
                Task::none()
            }
            F::Fail(prefix, e, key) => {
                self.error(format!("{prefix}{e}"), &key, None);
                Task::none()
            }
            F::Info(text, key, ms) => {
                self.info(text, &key, (ms > 0).then_some(ms));
                Task::none()
            }
            F::Listen => {
                if !self.frame.ready {
                    return Task::none();
                }
                let on = !self.frame.listening;
                let phone = if on { self.listen_with_what() } else { Task::none() };
                Task::batch([self.set_listening(on), phone])
            }
            F::ListenFailed => {
                self.lost();
                self.frame.button = if self.frame.listening { ListenBtn::On } else { ListenBtn::Off };
                Task::none()
            }
            F::MenuToggle(menu) => {
                let open = self.frame.menu != Some(menu);
                self.frame.menu = open.then_some(menu);
                // (a device plugged in a moment ago is listed at once)
                if open && menu == Menu::Input {
                    return self.quiet("/api/speech/devices", Value::Null);
                }
                if open && menu == Menu::Display {
                    return self.render_display_menu();
                }
                Task::none()
            }
            F::MenusClose => {
                self.frame.menu = None;
                Task::none()
            }
            F::Input(v) => self.on_input_change(v),
            F::Lang(l) => {
                let t = self.save_settings(json!({ "listenLang": l }));
                self.update_status_line();
                t
            }
            F::Auto(key, on) => self.save_settings(json!({ key: on })),
            F::Slide(k, v) => {
                self.frame.slide = Some((k, v));
                Task::none()
            }
            F::SlideDone => match self.frame.slide.take() {
                Some((k, v)) => self.save_settings(json!({ k: v as f64 })),
                None => Task::none(),
            },
            F::Hold(on) => self.set_hold(on),
            F::View(v) => self.select_view(v),
            F::BannerClose => {
                self.banner = None;
                Task::none()
            }
            F::TestPause => {
                let paused = self.frame.file.as_ref().is_some_and(|f| s(f, "state") == "paused");
                self.or_lost("/api/speech/file", json!({ "action": if paused { "resume" } else { "pause" } }))
            }
            F::TestSkip(by) => {
                let f = self.frame.file.clone().unwrap_or(Value::Null);
                let (t, dur) = (model::fnum(f.get("t")).unwrap_or(0.0), model::fnum(f.get("dur")).unwrap_or(0.0));
                if dur <= 0.0 {
                    return Task::none();
                }
                // (pressed again before it is there: on from where it is going)
                let from = if self.frame.seeking { dur * self.frame.seek as f64 / 100.0 } else { t };
                self.frame.seek = (100.0 * (from + by).clamp(0.0, (dur - 1.0).max(0.0)) / dur) as f32;
                self.frame.seeking = true;
                self.frame_update(F::TestSeekDone)
            }
            F::TestAt(name, at) => {
                let at = (at - 0.3).max(0.0);
                let f = self.frame.file.clone().unwrap_or(Value::Null);
                if s(&f, "name") == name {
                    let dur = model::fnum(f.get("dur")).unwrap_or(0.0);
                    if dur > 0.0 {
                        (self.frame.seek, self.frame.seeking) = ((100.0 * at / dur) as f32, true);
                    }
                    self.after(800, Timer::Seek);
                    let there = self.or_lost("/api/speech/file", json!({ "action": "seek", "t": at }));
                    let play = if s(&f, "state") == "paused" { self.or_lost("/api/speech/file", json!({ "action": "resume" })) } else { Task::none() };
                    return Task::batch([there, play]);
                }
                // (it is over: from there again)
                match self.tests().into_iter().find(|p| file_name(p) == name) {
                    Some(p) => self.start_file(p, at),
                    None => Task::none(),
                }
            }
            F::TestStop => self.or_lost("/api/speech/file", json!({ "action": "stop" })),
            F::TestSeek(v) => {
                self.frame.seeking = true;
                self.frame.seek = v;
                Task::none()
            }
            F::TestSeekDone => {
                let dur = self.frame.file.as_ref().and_then(|f| model::fnum(f.get("dur"))).unwrap_or(0.0);
                self.after(800, Timer::Seek);
                if dur > 0.0 {
                    self.or_lost("/api/speech/file", json!({ "action": "seek", "t": dur * self.frame.seek as f64 / 100.0 }))
                } else {
                    Task::none()
                }
            }
            F::TestPicked(p) => {
                self.refresh_inputs();
                match p {
                    Some(p) => self.start_file(p.to_string_lossy().into_owned(), 0.0),
                    None => Task::none(),
                }
            }
            F::DmOpen => {
                let (sh, open) = (self.shell.clone(), self.frame.display_open);
                crate::net::bg(move || {
                    if open {
                        sh.close_display()
                    } else {
                        sh.open_display()
                    }
                    Message::DisplayState(sh.display_open())
                })
            }
            F::DmFull => {
                // (on the only screen it covers the controls: the menu is not left open under it)
                self.frame.menu = None;
                let sh = self.shell.clone();
                crate::net::bg(move || {
                    sh.toggle_display_full();
                    Message::Noop
                })
            }
            F::DmNumbers => {
                let sh = self.shell.clone();
                crate::net::bg(move || {
                    sh.show_screen_numbers();
                    Message::Noop
                })
            }
            F::DmMode(mode) => {
                let sh = self.shell.clone();
                crate::net::bg(move || Message::Frame(FrameMsg::DmModeDone(sh.screen_mode(&mode))))
            }
            F::DmModeDone(ok) => {
                if ok {
                    self.frame.dm_summary = "Windows is changing the screens…".into();
                    self.after(3000, Timer::DmRender);
                }
                Task::none()
            }
            F::DmConsole(id) => {
                let t = self.save_settings(json!({ "consoleDisplayId": id }));
                let sh = self.shell.clone();
                self.after(700, Timer::DmRender);
                Task::batch([
                    t,
                    crate::net::bg(move || {
                        sh.console_to(id);
                        Message::Noop
                    }),
                ])
            }
            F::DmDisplay(id) => {
                let t = self.save_settings(json!({ "displayId": id }));
                let (sh, open) = (self.shell.clone(), self.frame.display_open);
                self.after(900, Timer::DmRender);
                Task::batch([
                    t,
                    crate::net::bg(move || {
                        if !open {
                            sh.open_display();
                        }
                        Message::Noop
                    }),
                ])
            }
            F::Displays(list, open, full) => {
                self.frame.dm_summary = if list.len() < 2 {
                    "One screen: the projector shows the same as this screen, or it is not plugged in".into()
                } else {
                    format!("{} screens, extended", list.len())
                };
                self.frame.displays = list;
                (self.frame.display_open, self.frame.display_full) = (open, full);
                Task::none()
            }
            F::Settings(part) => {
                let sh = self.shell.clone();
                crate::net::bg(move || {
                    sh.open_settings(&part);
                    Message::Noop
                })
            }
            F::Quit(yes) => {
                self.frame.quit = None;
                let sh = self.shell.clone();
                crate::net::bg(move || {
                    sh.quit_answer(yes);
                    Message::Noop
                })
            }
            F::Confirm(yes) => match self.frame.confirm.take() {
                Some((_, m)) if yes => self.update(*m),
                _ => Task::none(),
            },
            F::DlHide => {
                self.frame.dl_hidden = true;
                Task::none()
            }
            F::DlRetry => self.post("/api/model/install", Value::Null, |r| match r {
                Ok(v) => Message::Frame(FrameMsg::Model(Some(v))),
                Err(e) => Message::Frame(FrameMsg::Fail(String::new(), e, "model".into())),
            }),
            F::PeekHover(id, on) => {
                if let Some(p) = self.peeks.iter_mut().find(|p| p.id == id) {
                    p.hovered = on;
                }
                Task::none()
            }
            F::PeekX(id) => {
                self.peeks.retain(|p| p.id != id);
                Task::none()
            }
            F::PeekOpen(id) => {
                self.peeks.retain(|p| p.id != id);
                self.select_view(View::Live)
            }
            F::PeekAct(id) => {
                let card = self.peeks.iter().find(|p| p.id == id).map(|p| p.card);
                self.peeks.retain(|p| p.id != id);
                match card {
                    Some(c) => self.live_update(crate::LiveMsg::CardShow(c)),
                    None => Task::none(),
                }
            }
            F::Restart => self.or_lost("/api/speech/restart", Value::Null),
            F::NoticeAct(a, key) => {
                if let Some(url) = a.get("open").and_then(Value::as_str) {
                    let (sh, url) = (self.shell.clone(), url.to_string());
                    return crate::net::bg(move || {
                        sh.open_external(&url);
                        Message::Noop
                    });
                }
                let post = s(&a, "post").to_string();
                if !post.starts_with("/api/") {
                    return Task::none();
                }
                if let Some(b) = self.banner.as_mut() {
                    b.button = None;
                }
                let c = self.client.clone();
                crate::net::bg(move || Message::Frame(FrameMsg::NoticeDone(key, c.post(&post, &Value::Null))))
            }
            F::NoticeDone(key, r) => {
                if let Err(e) = r {
                    let e = if e.is_empty() || e == aca_client::NO_ANSWER { "That did not work.".to_string() } else { e };
                    self.info(e, &key, None);
                }
                Task::none()
            }
        }
    }

    pub(crate) fn on_notice(&mut self, n: &Value) {
        let key = s(n, "key").to_string();
        if truthy(n.get("clear")) {
            self.clear_banner(Some(&key));
            return;
        }
        let ms = model::num(n.get("ms")).filter(|&m| m > 0).map(|m| m as u64);
        let button = n.get("action").filter(|a| a.is_object()).map(|a| (s(a, "label").to_string(), Message::Frame(FrameMsg::NoticeAct(a.clone(), key.clone()))));
        self.banner(vec![(s(n, "message").to_string(), false)], true, (!key.is_empty()).then_some(key.as_str()), ms, button);
    }

    // ------------------------------------------------------------------ Hold (app.js 868-878)
    pub(crate) fn set_hold(&mut self, on: bool) -> Task<Message> {
        self.or_lost("/api/hold", json!({ "on": on }))
    }
    pub(crate) fn on_hold(&mut self, on: bool) {
        self.hold = on;
        self.brain.hold(on);
        if on {
            self.banner(
                vec![("Hold is on.".into(), true), (" Verses are still found and listed, but nothing goes on screen by itself. ".into(), false)],
                true,
                Some("hold"),
                None,
                Some(("Turn Hold off".into(), Message::Frame(FrameMsg::Hold(false)))),
            );
        } else {
            self.clear_banner(Some("hold"));
        }
    }

    // ------------------------------------------------------------------ the speech engine (app.js 1371-1476)
    pub(crate) fn on_speech(&mut self, st: Value) {
        let st = if st.is_object() { st } else { json!({}) };
        self.frame.listening = truthy(st.get("listening"));
        self.frame.button = if self.frame.listening { ListenBtn::On } else { ListenBtn::Off };
        let state = s(&st, "state").to_string();
        let msg = s(&st, "message").to_string();
        if state == "not-installed" {
            self.banner(
                vec![
                    ("The speech engine isn't installed yet. Close Arabic Church Assistant and double-click ".into(), false),
                    ("Setup.bat".into(), true),
                    (" in its folder (one time, about 10 minutes).".into(), false),
                ],
                false,
                Some("speech"),
                None,
                None,
            );
        } else if state == "no-model" || state == "error" {
            let m = if msg.is_empty() { t("a problem") } else { t(&msg) };
            self.banner(vec![(either(format!("Speech engine: {m} "), format!("محرك الكلام: {m} ")), false)], false, Some("speech"), None, Some(("Restart it".into(), Message::Frame(FrameMsg::Restart))));
            if let Some(b) = self.banner.as_mut() {
                b.link = Some(("Show the log".into(), "engine".into()));
            }
        } else if (state == "loading" || state == "starting") && self.frame.listening {
            let m = if msg.is_empty() { t("Starting the speech engine…") } else { t(&msg) };
            self.info(either(format!("{m} You can start listening now; it begins as soon as the model is ready."), format!("{m} يمكنك بدء الاستماع الآن، ويعمل فور جاهزية النموذج.")), "speech", None);
        } else {
            self.clear_banner(Some("speech"));
        }
        // the sound desk's feed is muted or unplugged: said for as long as it lasts
        let inp = st.get("inputState").cloned().unwrap_or(Value::Null);
        if self.frame.listening && truthy(inp.get("silent")) && s(&inp, "kind") == "phone" {
            self.phone_silent();
        } else if self.frame.listening && truthy(inp.get("silent")) && state != "error" && state != "no-model" {
            let name = if s(&inp, "name").is_empty() { t("the microphone") } else { s(&inp, "name").to_string() };
            self.banner(
                vec![
                    (either(format!("No sound is coming from “{name}”."), format!("لا يصل صوت من «{name}».")), true),
                    (" Is the sound desk’s feed to this PC muted or unplugged? Listening carries on by itself when the sound is back.".into(), false),
                ],
                false,
                Some("silent"),
                None,
                None,
            );
        } else {
            self.clear_banner(Some("silent"));
        }
        // a paid service closed for a long silence: said until it opens again
        if self.frame.listening && msg.starts_with("Paused — ") {
            self.info(msg.clone(), "doze", None);
        } else {
            self.clear_banner(Some("doze"));
        }
        if let Some(f) = st.get("file").filter(|f| matches!(s(f, "state"), "playing" | "paused" | "starting")).cloned() {
            self.on_file(Some(&f));
        }
        self.brain.speech_model(s(&st, "model"));
        self.frame.speech = st;
        self.refresh_inputs();
        self.update_status_line();
    }
    pub(crate) fn set_listening(&mut self, on: bool) -> Task<Message> {
        self.frame.button = if on { ListenBtn::Wait } else { ListenBtn::Off };
        self.post("/api/listening", json!({ "on": on }), |r| match r {
            Ok(_) => Message::Noop,
            Err(_) => Message::Frame(FrameMsg::ListenFailed),
        })
    }
    pub(crate) fn update_status_line(&mut self) {
        if self.bible.is_none() {
            return;
        }
        let st = &self.frame.speech;
        let (dev, wh, state) = (s(st, "device"), s(st, "where"), s(st, "state"));
        let place = match dev {
            "cpu" => {
                if wh.starts_with("Apple chip") {
                    "Apple chip".to_string()
                } else {
                    "processor".to_string()
                }
            }
            "cloud" => {
                if wh.is_empty() {
                    "online".into()
                } else {
                    wh.to_string()
                }
            }
            _ => String::new(),
        };
        let word = match state {
            "not-installed" => "not installed".to_string(),
            "stopped" => "stopped".into(),
            "starting" => "starting…".into(),
            "loading" => {
                if dev == "cloud" {
                    "connecting…".into()
                } else {
                    "loading the model…".into()
                }
            }
            "ready" => "ready".into(),
            "listening" => "listening".into(),
            "error" => "problem".into(),
            "no-model" => "no speech model".into(),
            x => x.to_string(),
        };
        let lang = match self.ss("listenLang").as_str() {
            "auto" => "Arabic + English",
            "en" => "English",
            _ => "Arabic",
        };
        let listening = self.frame.listening;
        let mut line = format!(
            "Speech: {lang}{} · {}",
            if place.is_empty() { String::new() } else { format!(" · {place}") },
            if listening && state == "ready" { "listening".to_string() } else { word }
        );
        let inp = st.get("inputState").cloned().unwrap_or(Value::Null);
        if !s(&inp, "name").is_empty() {
            let kind = match s(&inp, "kind") {
                "file" => "testing: ",
                "loopback" => "PC sound: ",
                _ => "",
            };
            line += &format!(" · {kind}{}{}", s(&inp, "name"), if truthy(inp.get("silent")) && listening { " — NO SOUND" } else { "" });
        }
        if truthy(st.get("recording")) {
            line += " · recording";
        }
        self.frame.engine_name = match dev {
            "cloud" if wh.is_empty() => "an online service".into(),
            "cloud" => wh.into(),
            "cpu" if s(st, "model").is_empty() => "the model on this computer".into(),
            "cpu" => s(st, "model").into(),
            _ if wh.is_empty() => "…".into(),
            _ => wh.into(),
        };
        line += if self.frame.tashkeel { " · Van Dyke (with tashkeel)" } else { " · Van Dyke" };
        let (quotes, english) = self.brain.ready();
        self.brain_ready = (quotes, english);
        if !quotes {
            line += " · preparing quote search…";
        } else if !english {
            line += " · preparing English quotes…";
        }
        self.frame.chip = if state == "listening" || (listening && state == "ready") {
            format!("● {}{}", if place.is_empty() { "on" } else { &place }, self.frame.last_latency.map(|l| format!(" · {:.1} {}", l / 1000.0, either("s".into(), "ث".into()))).unwrap_or_default())
        } else {
            String::new()
        };
        self.status = line;
    }
    /// input level (from the engine, 10 times a second): the meter in the listen button
    pub(crate) fn on_level(&mut self, d: &Value) {
        let db = model::fnum(d.get("db")).unwrap_or(-100.0);
        self.frame.level = (db, model::fnum(d.get("speech")).unwrap_or(0.0));
        let pct = ((db + 60.0) / 54.0).clamp(0.0, 1.0) as f32;
        // (the page eased it every frame; here at every level: about the same fall in the same time)
        self.frame.shown_level = if pct > self.frame.shown_level { pct } else { self.frame.shown_level * 0.55 + pct * 0.45 };
    }
    /// the list under "Listen to" (refreshInputs, app.js 1489-1519)
    pub(crate) fn refresh_inputs(&mut self) {
        let d = &self.frame.devices;
        let arr = |k: &str| d.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
        let (mics, spk) = (arr("mics"), arr("speakers"));
        let mut opts: Vec<(String, String, bool)> = Vec::new();
        let def_mic = mics.iter().find(|m| truthy(m.get("default")));
        opts.push((
            "mic:".into(),
            format!(
                "{}{}",
                if s(d, "os") == "darwin" { "The Mac's default microphone" } else { "Windows default microphone" },
                def_mic.map(|m| format!(" ({})", s(m, "name"))).unwrap_or_default()
            ),
            false,
        ));
        for m in &mics {
            opts.push((format!("mic:{}", s(m, "name")), s(m, "name").into(), false));
        }
        let mic_name = self.ss("micName");
        if !mic_name.is_empty() && !mics.iter().any(|m| s(m, "name") == mic_name) {
            opts.push((format!("mic:{mic_name}"), either(format!("{mic_name} (not connected)"), format!("{mic_name} (غير متصل)")), false));
        }
        opts.push(("-".into(), "──────────".into(), true));
        if d.get("loopback") != Some(&Value::Bool(false)) {
            let def = spk.iter().find(|x| truthy(x.get("default")));
            let on = def.map(|x| format!(" — {}", s(x, "name"))).unwrap_or_default();
            opts.push(("loop:".into(), either(format!("This PC's sound (a video, YouTube, Zoom…){on}"), format!("صوت هذا الكمبيوتر (فيديو أو يوتيوب أو Zoom…){on}")), false));
            for x in spk.iter().filter(|x| !truthy(x.get("default"))) {
                opts.push((format!("loop:{}", s(x, "name")), either(format!("This PC's sound: {}", s(x, "name")), format!("صوت هذا الكمبيوتر: {}", s(x, "name"))), false));
            }
        }
        opts.push(("phone".into(), crate::phone::NAME.into(), false));
        opts.push(("file".into(), "Test with a recording or video…".into(), false));
        // (and those tested with last: one press)
        for p in self.tests() {
            let name = file_name(&p);
            let name = name.rsplit_once('.').map_or(name.as_str(), |x| x.0);
            opts.push((format!("file:{p}"), either(format!("Test with: {name}"), format!("جرّب بـ: {name}")), false));
        }
        let sp = &self.frame.speech;
        let file = (sp.get("input").map(|i| s(i, "kind")) == Some("file")).then(|| sp.get("file")).flatten();
        let value = if let Some(name) = file.map(|f| s(f, "name")).filter(|n| !n.is_empty()) {
            opts.push(("cur".into(), either(format!("Testing: {name}"), format!("تجربة: {name}")), false));
            "cur".to_string()
        } else if sp.get("input").map(|i| s(i, "kind")) == Some("phone") {
            "phone".to_string()
        } else if self.ss("inputKind") == "loopback" {
            format!("loop:{}", self.ss("speakerName"))
        } else {
            format!("mic:{mic_name}")
        };
        let value = if opts.iter().any(|o| o.0 == value) { value } else { opts[0].0.clone() };
        let cur = opts.iter().find(|o| o.0 == value).cloned().unwrap_or_else(|| opts[0].clone());
        self.frame.input_name = if cur.0 == "mic:" { cur.1.split(" (").next().unwrap_or("").to_string() } else { cur.1.clone() };
        self.frame.input_value = value;
        self.frame.inputs = opts;
    }
    fn on_input_change(&mut self, v: String) -> Task<Message> {
        self.frame.menu = None;
        if v == "file" {
            let sh = self.shell.clone();
            return crate::net::bg(move || Message::Frame(FrameMsg::TestPicked(sh.pick_recording())));
        }
        if let Some(p) = v.strip_prefix("file:") {
            return self.start_file(p.to_string(), 0.0);
        }
        if v == "phone" {
            return self.phone_update(crate::PhoneMsg::Open);
        }
        if v == "cur" || v == "-" {
            return Task::none();
        }
        let kind = if v.starts_with("loop:") { "loopback" } else { "mic" };
        let name = v.split_once(':').map(|x| x.1).unwrap_or("").to_string();
        self.post("/api/speech/input", json!({ "kind": kind, "name": name }), |r| match r {
            Ok(_) => Message::Noop,
            Err(e) => Message::Frame(FrameMsg::Fail(String::new(), e, "input".into())),
        })
    }
    /// the recordings tested with last (their paths), newest first
    fn tests(&self) -> Vec<String> {
        self.settings.get("testFiles").and_then(Value::as_array).into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect()
    }
    /// A recording listened to like the pastor, heard on the speakers, from `t` seconds into it
    pub(crate) fn start_file(&mut self, path: String, t: f64) -> Task<Message> {
        self.frame.tested = Some(file_name(&path));
        let mut last = self.tests();
        last.retain(|p| *p != path);
        last.insert(0, path.clone());
        last.truncate(8);
        let keep = if last == self.tests() { Task::none() } else { self.save_settings(json!({ "testFiles": last })) };
        let start = self.post("/api/speech/input", json!({ "kind": "file", "path": path, "t": t }), |r| match r {
            Ok(_) => Message::Frame(FrameMsg::Info("Testing with the recording: it plays on this PC's speakers and is listened to like the pastor.".into(), "test".into(), 6000)),
            Err(e) => Message::Frame(FrameMsg::Fail("Could not play that file: ".into(), e, "test".into())),
        });
        Task::batch([start, keep])
    }
    /// the test-recording bar (onFile, app.js 1561-1578)
    pub(crate) fn on_file(&mut self, f: Option<&Value>) {
        let st = f.map(|f| s(f, "state")).unwrap_or("");
        if f.is_none() || matches!(st, "ended" | "stopped" | "error") {
            self.frame.file = None;
            if st == "ended" {
                self.info("Finished the recording.", "test", Some(5000));
            }
            if st == "error" {
                let e = f.map(|f| s(f, "message")).unwrap_or("");
                self.error(either(format!("The recording could not be played: {e}"), format!("تعذّر تشغيل التسجيل: {e}")), "test", None);
            }
            self.refresh_inputs();
            return;
        }
        let f = f.cloned().unwrap_or(Value::Null);
        self.frame.tested = Some(s(&f, "name").to_string());
        if !self.frame.seeking {
            let (t, dur) = (model::fnum(f.get("t")).unwrap_or(0.0), model::fnum(f.get("dur")).unwrap_or(0.0));
            if dur > 0.0 {
                self.frame.seek = (100.0 * t / dur) as f32;
            }
        }
        self.frame.file = Some(f);
    }

    // ------------------------------------------------------------------ the display window (app.js 1580-1641)
    pub(crate) fn on_display_state(&mut self, open: bool) -> Task<Message> {
        self.frame.display_open = open;
        if self.frame.menu == Some(Menu::Display) { self.render_display_menu() } else { Task::none() }
    }
    pub(crate) fn render_display_menu(&mut self) -> Task<Message> {
        let sh = self.shell.clone();
        crate::net::bg(move || Message::Frame(FrameMsg::Displays(sh.displays(), sh.display_open(), sh.display_full())))
    }

    // ------------------------------------------------------------------ the views (selectView, app.js 1665-1680)
    pub(crate) fn select_view(&mut self, v: View) -> Task<Message> {
        let was = std::mem::replace(&mut self.view, v);
        let mut t = Vec::new();
        if was == View::Sounds && v != was {
            (self.snd.lifted, self.snd.naming) = (None, None);
            t.push(self.sounds_in_view(false));
        }
        match v {
            View::Live => {
                self.live_new = 0;
                self.peeks.clear();
            }
            View::History => t.push(self.load_history(None, false)),
            View::Images => {
                t.push(self.load_links());
                t.push(self.open_phone_add());
                t.push(self.img_thumbs());
            }
            View::Decks => t.push(self.decks_in_view()),
            View::Plan => t.push(self.plan_pictures()),
            View::Sounds => {
                t.push(self.sounds_in_view(true));
                t.push(self.load_sounds());
            }
            View::Lyrics if self.ly.rows.is_empty() => self.render_lyrics(),
            _ => {}
        }
        Task::batch(t)
    }

    // ------------------------------------------------------------------ the model downloading (renderDl, app.js 3145-3177)
    pub(crate) fn render_dl(&mut self, m: Option<Value>) {
        let Some(m) = m.filter(|m| m.is_object()) else { return };
        let st = s(&m, "state").to_string();
        if st != self.frame.dl_was {
            if st == "done" && self.frame.dl_was == "running" {
                self.frame.dl_done_at = Some(Instant::now());
                self.after(20500, Timer::Redraw);
            }
            self.frame.dl_hidden = false;
            self.frame.dl_was = st;
        }
        self.frame.dl = Some(m);
    }

    // ------------------------------------------------------------------ keys (app.js 2913-2944, 2694-2711, 1650)
    pub(crate) fn on_key(&mut self, k: Key, m: Modifiers, taken: bool) -> Task<Message> {
        let named = match &k {
            Key::Named(n) => Some(*n),
            _ => None,
        };
        // Esc closes a dialog, a menu or the search's list, and does not also clear the screen
        if named == Some(Named::Escape) {
            if self.frame.quit.is_some() {
                return self.frame_update(FrameMsg::Quit(false));
            }
            if self.frame.confirm.take().is_some() {
                return Task::none();
            }
            if self.frame.menu.take().is_some() {
                return Task::none();
            }
            if self.gs.open {
                self.gs.open = false;
                return Task::none();
            }
            if self.live.chosen.is_some() {
                return self.pick_none();
            }
        }
        // (a question is up: Enter presses the button with the ring, no other key does anything)
        if self.frame.confirm.is_some() || self.frame.quit.is_some() {
            return match (named, self.frame.quit) {
                (Some(Named::Enter), Some(listening)) => self.frame_update(FrameMsg::Quit(!listening)),
                (Some(Named::Enter), None) => self.frame_update(FrameMsg::Confirm(true)),
                _ => Task::none(),
            };
        }
        // (the phone's dialog: Esc closes it, no other key does anything)
        if self.phone.open.is_some() {
            return if named == Some(Named::Escape) { self.phone_update(crate::PhoneMsg::Close) } else { Task::none() };
        }
        // (a name is typed on a sound's tile: no key is a shortcut)
        if self.snd.naming.is_some() {
            return Task::none();
        }
        let ch = |c: &str| matches!(&k, Key::Character(x) if x.as_str().eq_ignore_ascii_case(c));
        // Ctrl+K (or /): to the search, from anywhere
        if (m.control() || m.logo()) && ch("k") {
            return self.gs_focus();
        }
        // Ctrl+V outside a box: a picture on the clipboard is added
        if (m.control() || m.logo()) && !taken && ch("v") {
            return self.paste_image();
        }
        // the search's list: ↑ ↓ move
        if self.gs.open && matches!(named, Some(Named::ArrowDown) | Some(Named::ArrowUp)) {
            return self.gs_update(crate::GsMsg::Move(if named == Some(Named::ArrowDown) { 1 } else { -1 }));
        }
        if taken || m.control() || m.alt() || m.logo() {
            return Task::none();
        }
        // the Sounds tab: 1 to 9 press its first nine sounds, F2 names the one whose options are open
        if let Some(m) = self.snd_key(&k) {
            return self.snd_update(m);
        }
        // a slide of a presentation on the screen: the arrows go from slide to slide, and so does a clicker (Page Up, Page Down)
        if self.decks.on.is_some() {
            let d = match named {
                Some(Named::ArrowRight) | Some(Named::ArrowDown) | Some(Named::PageDown) => 1,
                Some(Named::ArrowLeft) | Some(Named::ArrowUp) | Some(Named::PageUp) => -1,
                _ => 0,
            };
            if d != 0 {
                return self.step_deck(d, "arrows");
            }
        }
        // the words of a song on the screen: the arrows go from slide to slide
        if self.scr.ly_on.is_some() {
            let d = match named {
                Some(Named::ArrowRight) | Some(Named::ArrowDown) => 1,
                Some(Named::ArrowLeft) | Some(Named::ArrowUp) => -1,
                _ => 0,
            };
            if d != 0 {
                return self.step_slide(d, "arrows");
            }
        }
        // a picture on the screen: the arrows move the zoomed part, + and − zoom, 0 shows all of it
        if let Some(on) = self.scr.img_on.clone() {
            let pan = match named {
                Some(Named::ArrowLeft) => Some((-1.0, 0.0)),
                Some(Named::ArrowRight) => Some((1.0, 0.0)),
                Some(Named::ArrowUp) => Some((0.0, -1.0)),
                Some(Named::ArrowDown) => Some((0.0, 1.0)),
                _ => None,
            };
            if let Some((dx, dy)) = pan.filter(|_| on.zoom > 1.001) {
                return self.pan_shown(dx, dy);
            }
            if let Key::Character(c) = &k {
                match c.as_str() {
                    "+" | "=" => return self.zoom_shown(1.25),
                    "-" | "_" => return self.zoom_shown(0.8),
                    "0" => return self.change_shown(Some(1.0), Some(0.5), Some(0.5)),
                    _ => {}
                }
            }
        }
        match named {
            Some(Named::Escape) => return self.clear_screen(),
            Some(Named::Backspace) => return self.go_back(),
            Some(Named::ArrowRight) => return self.step(1, "arrows"),
            Some(Named::ArrowLeft) => return self.step(-1, "arrows"),
            // (a verse opened by its reference in the Bible tab is ready: Enter shows it)
            Some(Named::Enter) if self.view == View::Bible && self.picker.found.is_some() => return self.bible_update(crate::BibleMsg::Enter),
            Some(Named::Enter) => return self.show_newest("newest"),
            _ => {}
        }
        if ch("h") {
            let on = !self.hold;
            self.set_hold(on)
        } else if ch("l") {
            self.frame_update(FrameMsg::Listen)
        } else if ch("n") {
            self.plan_update(crate::PlanMsg::Next)
        } else if ch("b") {
            self.select_view(View::Bible)
        } else if ch("/") {
            self.gs_focus()
        } else {
            Task::none()
        }
    }

    // ================================================================== the view
    pub(crate) fn frame_view(&self) -> Element<'_, Message> {
        let mut col = column![self.top_bar()];
        if let Some(b) = &self.scr.sign_in {
            col = col.push(under_top(self.banner_view(b)));
        }
        if let Some(b) = &self.banner {
            col = col.push(under_top(self.banner_view(b)));
        }
        if self.frame.file.is_some() {
            col = col.push(under_top(self.test_bar()));
        }
        let work = match self.view {
            View::Live => self.live_view(),
            View::Bible => self.bible_view(),
            View::Lyrics => self.lyrics_view(),
            View::Hymns => self.videos_view(),
            View::Images => self.images_view(),
            View::Decks => self.decks_view(),
            View::Sounds => self.sounds_view(),
            View::Plan => self.plan_view(),
            View::History => self.history_view(),
        };
        let body = row![
            self.rail(),
            container(work).padding(12).width(Length::Fill).height(Length::Fill),
            container(self.screen_view()).width(th::SCREEN_COL_W).height(Length::Fill).padding(Padding { top: 12.0, right: 12.0, bottom: 12.0, left: 0.0 }),
        ]
        .height(Length::Fill);
        col = col.push(body);
        let base: El = container(col)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style { background: Some(th::BG.into()), text_color: Some(th::TEXT), ..container::Style::default() })
            .into();
        let mut layers: Vec<El> = vec![base];
        if self.gs.open {
            layers.push(mouse_area(container(Space::new()).width(Length::Fill).height(Length::Fill)).on_press(Message::Search(crate::GsMsg::Close)).into());
            layers.push(self.gs_drop());
        }
        if !self.peeks.is_empty() || self.dl_shown() {
            layers.push(self.corner_view());
        }
        if self.phone.open.is_some() {
            layers.push(self.phone_dialog());
        }
        if let Some((q, _)) = &self.frame.confirm {
            layers.push(self.dialog(None, q, "", ("Cancel", "OK", Btn::Primary), FrameMsg::Confirm));
        }
        if let Some(listening) = self.frame.quit {
            let (title, yes) = if listening {
                ("Arabic Church Assistant is listening. Stop listening and quit?", "Stop and quit")
            } else {
                ("Quit Arabic Church Assistant?", "Quit")
            };
            layers.push(self.dialog(Some(listening), title, "The display window and the display links (OBS, other PCs) close too.", ("Cancel", yes, Btn::Quit), FrameMsg::Quit));
        }
        stack(layers).width(Length::Fill).height(Length::Fill).into()
    }

    /// .top: one slim row, 48 px with its line
    fn top_bar(&self) -> El<'_> {
        let fm = |m: FrameMsg| Some(Message::Frame(m));
        let full = Tone::FULL;
        let mark = iced::widget::svg(iced::widget::svg::Handle::from_memory(aca_ui::LOGO)).width(24).height(24);
        let name = container(words("Arabic Church Assistant", 13.0, 600, th::TEXT)).padding(Padding { left: 2.0, right: 4.0, ..Padding::ZERO });
        // listening: the dot, the words, the level
        let b = self.frame.button;
        let tone = if self.frame.ready { full } else { full.fade(0.5, th::BAR) };
        let (label, ink) = match b {
            ListenBtn::On => ("Listening", th::LISTENING),
            ListenBtn::Wait => ("Starting…", th::TEXT),
            ListenBtn::Off => ("Start listening", th::TEXT),
        };
        let round: El = match b {
            ListenBtn::Off => dot(tone.c(th::MUTED), 8.0, 8.0, 4.0),
            ListenBtn::On => Pulse { color: th::RED, back: Color::from_rgb8(0x1e, 0x15, 0x17), d: 8.0, secs: 1.2, own: false }.into(),
            ListenBtn::Wait => Pulse { color: th::GOLD, back: th::RAISED, d: 8.0, secs: 0.6, own: true }.into(),
        };
        let lvl = self.frame.shown_level;
        let meter_c = if lvl > 0.95 {
            th::RED
        } else if self.frame.level.1 > 0.5 && self.frame.listening {
            Color::from_rgb8(0x57, 0xd3, 0x9b)
        } else {
            th::GREEN
        };
        let fill = container(Space::new()).width(38.0 * lvl).height(5).style(move |_| th::boxed(tone.c(meter_c), Color::TRANSPARENT, 1.0));
        let meter = container(fill).width(38).height(5).style(move |_| th::boxed(tone.c(th::CHOSEN), Color::TRANSPARENT, 1.0));
        let listen = tb(
            vec![round, words(t(label), 13.0, 600, tone.c(ink)).into(), meter.into()],
            if b == ListenBtn::On { Tb::Listening } else { Tb::Normal },
            tone,
            12.0,
            self.frame.ready.then_some(Message::Frame(FrameMsg::Listen)),
        );
        let listen = tip(listen, if b == ListenBtn::On { "Listening: click to stop (L)" } else { "Start listening (L)" });
        // the buttons with a menu under them
        let lang = self.listen_lang();
        let (short, lang_name) = match lang.as_str() {
            "auto" => ("AR+EN", "Arabic + English"),
            "en" => ("EN", "English"),
            _ => ("AR", "Arabic"),
        };
        let menu_btn = |m: Menu, parts: Vec<El<'static>>, said: String, end: bool| -> El<'_> {
            let open = self.frame.menu == Some(m);
            let b = tb(parts, if open { Tb::Open } else { Tb::Normal }, full, 10.0, fm(FrameMsg::MenuToggle(m)));
            drop(tip(b, if open { "" } else { &said }), open.then(|| self.menu_view(m)), end, Message::Frame(FrameMsg::MenusClose))
        };
        let caret = || icon("down", 13.0, th::TEXT);
        let input = menu_btn(
            Menu::Input,
            vec![
                icon("mic", 15.0, th::TEXT),
                aca_ui::Para::rich(vec![aca_ui::Span::new(short).letter_spacing(0.03)]).font(ui_font(600)).size(11.5).line_height(th::LINE_HEIGHT).color(th::SOFT).width(Length::Shrink).into(),
                caret(),
            ],
            format!("Listening to: {}, in {}. Click to change.", self.frame.input_name, lang_name),
            false,
        );
        let on = AUTO_BOXES.iter().filter(|(k, _, _)| if *k == "readAlong" { self.sb_not_false(k) } else { self.sb(k) }).count();
        let count = container(words(t(&format!("{on} on")), 11.0, 400, th::SOFT)).padding([1, 6]).style(|_| th::boxed(th::STRONG, Color::TRANSPARENT, 3.0));
        let auto = menu_btn(
            Menu::Auto,
            vec![icon("zap", 15.0, th::TEXT), words(t("Automatic"), 13.0, 400, th::TEXT).into(), count.into(), caret()],
            "What goes on screen without a click".into(),
            false,
        );
        let hold_c = if self.hold { th::RED_TEXT } else { th::SOFT };
        let hold = tb(
            vec![icon("hold", 15.0, hold_c), words(t("Hold"), 13.0, if self.hold { 600 } else { 400 }, hold_c).into(), container(kbd("H")).padding(Padding { left: 2.0, ..Padding::ZERO }).into()],
            Tb::Hold(self.hold),
            full,
            10.0,
            fm(FrameMsg::Hold(!self.hold)),
        );
        let hold = tip(hold, "Hold (H): nothing goes on screen by itself");
        let open = self.frame.display_open;
        let display = menu_btn(
            Menu::Display,
            vec![
                icon("monitor", 15.0, th::TEXT),
                words(t("Display options"), 13.0, 400, th::TEXT).into(),
                dot(if open { th::GREEN } else { Color::from_rgb8(0x4a, 0x4e, 0x55) }, 6.0, 6.0, 3.0),
            ],
            if open { "Display options (the display is open)" } else { "Display options (the display is closed)" }.into(),
            true,
        );
        let settings = button(container(icon("sliders", 15.0, th::SOFT)).center_x(Length::Fill).center_y(Length::Fill))
            .width(32)
            .height(32)
            .padding(0)
            .style(th::tb(Tb::Normal, full))
            .on_press(Message::Frame(FrameMsg::Settings(String::new())));
        let sep = dot(th::LINE_2, 1.0, 20.0, 0.0);
        column![
            // (a window too narrow for all of it: without the app's name)
            container(one_line(vec![mark.into(), name.into(), sep, listen, input, auto, hold, self.gs_box(), display, tip(settings, "Settings")], 7, 1320.0, 1, 8.0))
                .height(th::TOP_H - 1.0)
                .width(Length::Fill)
                .padding([0, 12])
                .style(|_| container::background(th::BAR)),
            rule()
        ]
        .into()
    }
    fn listen_lang(&self) -> String {
        let l = self.ss("listenLang");
        if matches!(l.as_str(), "auto" | "en") { l } else { "ar".into() }
    }

    /// .banner: what is wrong (red), or worth saying (.info: gold, with its ×). YouTube's sign-in has a gold button, one more and a ×.
    fn banner_view<'a>(&'a self, b: &'a Banner) -> El<'a> {
        let parts: Vec<(&str, bool)> = b.parts.iter().map(|(x, bold)| (x.as_str(), *bold)).collect();
        let mut line: Vec<El> = vec![rich(&parts, th::FONT_SIZE, th::TEXT).width(Length::Shrink).into()];
        let sign_in = b.key.as_deref() == Some("sign-in");
        if let Some((label, m)) = &b.button {
            line.push(tbtn(label, if sign_in { Btn::Primary } else { Btn::Normal }, true, Some((**m).clone())));
        }
        if let Some((label, m)) = &b.second {
            line.push(tbtn(label, Btn::Normal, true, Some((**m).clone())));
        }
        if let Some((label, part)) = &b.link {
            line.push(link(label, th::FONT_SIZE, Message::Frame(FrameMsg::Settings(part.clone()))));
        }
        // (an English message of the engine's or the server's begins at the left in the Arabic app too)
        let body = flow(line, is_rtl() && parts.first().is_some_and(|p| starts_rtl(&t(p.0))), [8.0, 4.0]);
        let mut r = row![body].spacing(6).align_y(Alignment::Center);
        let closes = b.info || sign_in;
        if closes {
            let shut = if sign_in { Message::Screen(crate::ScreenMsg::YtNotNow) } else { Message::Frame(FrameMsg::BannerClose) };
            let one = |over: bool| -> El<'a> {
                let c = if over { th::TEXT } else { th::MUTED };
                button(container(words("×", 20.0, 400, c).line_height(1.0)).center_x(Length::Fill).center_y(Length::Fill))
                    .width(28)
                    .height(28)
                    .padding(0)
                    .style(move |_, _| th::plain_button(if over { th::HOVER } else { Color::TRANSPARENT }, Color::TRANSPARENT, th::R, c))
                    .on_press(shut.clone())
                    .into()
            };
            // (it adds no height: position absolute in the page)
            r = r.push(container(tip(hover(one(false), one(true)), "Close")).height(19).center_y(19));
        }
        container(r).width(Length::Fill).padding(Padding { top: 10.0, right: if closes { 7.0 } else { 13.0 }, bottom: 10.0, left: 13.0 }).style(th::banner(b.info)).into()
    }

    /// .testbar: the recording being tested with
    fn test_bar(&self) -> El<'_> {
        let f = self.frame.file.clone().unwrap_or(Value::Null);
        let (tt, dur) = (model::fnum(f.get("t")).unwrap_or(0.0), model::fnum(f.get("dur")).unwrap_or(0.0));
        // (while it is dragged, the time it will be let go at)
        let tt = if self.frame.seeking && dur > 0.0 { dur * self.frame.seek as f64 / 100.0 } else { tt };
        let paused = s(&f, "state") == "paused";
        let skip = |label: &str, by: f64, does: &str| tip(tbtn(label, Btn::Normal, true, Some(Message::Frame(FrameMsg::TestSkip(by)))), does);
        let seek = range(0.0, 100.0, 0.1, self.frame.seek, |v| Message::Frame(FrameMsg::TestSeek(v)), Message::Frame(FrameMsg::TestSeekDone), th::GREEN, Tone::FULL);
        let name = s(&f, "name").to_string();
        container(
            row![
                icon("file", 15.0, th::GREEN),
                container(clamp(name, 1, |x| words(x, 13.0, 500, th::TEXT))).max_width(460),
                skip("−10 s", -10.0, "Back 10 seconds"),
                tbtn(if paused { "Play" } else { "Pause" }, Btn::Normal, true, Some(Message::Frame(FrameMsg::TestPause))),
                skip("+30 s", 30.0, "On 30 seconds"),
                tip(seek, "Drag to jump in the recording"),
                words(format!("{} / {}", fmt_time(tt), fmt_time(dur)), th::SMALL, 400, th::MUTED),
                tbtn("Stop test", Btn::Danger, true, Some(Message::Frame(FrameMsg::TestStop))),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([8, 13])
        .style(|_| th::boxed(Color { a: 0.08, ..th::GREEN }, Color { a: 0.32, ..th::GREEN }, th::R))
        .into()
    }

    /// .rail: the views down the left
    fn rail(&self) -> El<'_> {
        let item = |v: View, ic: &'static str, label: &'static str, badge: String, accent: bool| -> El<'_> {
            let on = self.view == v;
            let one = |over: bool| -> El<'_> {
                let ink = if on { th::TEXT } else if over { th::SOFT } else { th::MUTED };
                // (the Bible's Arabic name takes two lines: the icon gives them the room, as in the page)
                let size = if is_rtl() && v == View::Bible { 15.5 } else { 18.0 };
                // (a long word: whole, a little smaller)
                let tiny = if v == View::Decks && !is_rtl() { 9.6 } else { th::TINY };
                let inner = column![icon(ic, size, if on { th::GOLD } else { ink }), words(t(label), tiny, 500, ink).align(Align::Center).width(Length::Fill)].spacing(5).align_x(Alignment::Center);
                button(container(inner).center_x(Length::Fill).center_y(Length::Fill)).width(th::RAIL_ITEM[0]).height(Length::Fill).padding(0).style(th::tab(on)).on_press(Message::Frame(FrameMsg::View(v))).into()
            };
            let b = hover(one(false), one(true));
            if badge.is_empty() {
                return b;
            }
            let (bg, ink) = if accent { (th::GOLD, th::ON_GOLD) } else { (th::CHOSEN, th::TEXT) };
            let pill = container(at_least(7.0, words(badge, 10.0, 600, ink).line_height(1.5))).height(15).padding([0, 4]).style(move |_| th::boxed(bg, Color::TRANSPARENT, 3.0));
            stack![b, container(pill).width(th::RAIL_ITEM[0]).align_x(Alignment::End).padding(Padding { top: 5.0, right: 8.0, ..Padding::ZERO })].into()
        };
        let plan_n = if self.plan.items.is_empty() { String::new() } else { self.plan.items.len().to_string() };
        let live_n = if self.live_new > 0 { self.live_new.to_string() } else { String::new() };
        let sounds_n = if self.snd_playing() > 0 { self.snd_playing().to_string() } else { String::new() };
        // (the name a word a line)
        let made = column![
            words(t("Made by"), 10.5, 400, Color::from_rgb8(0x8b, 0x91, 0x9a)).line_height(1.3).align(Align::Center).width(66),
            words("Sameh Welson Faragallah", 13.0, 600, th::SOFT).line_height(1.25).align(Align::Center).width(66),
        ]
        .spacing(3)
        .padding(Padding { bottom: 2.0, ..Padding::ZERO });
        let tabs = vec![
            item(View::Live, "live", "Live", live_n, true),
            item(View::Bible, "book", "Bible", String::new(), false),
            item(View::Lyrics, "lyrics", "Lyrics", String::new(), false),
            item(View::Hymns, "video", "Videos", String::new(), false),
            item(View::Images, "image", "Images", String::new(), false),
            item(View::Decks, "slides", "PowerPoint", String::new(), false),
            item(View::Sounds, "volume", "Sounds", sounds_n, true),
            item(View::Plan, "list", "Plan", plan_n, false),
            item(View::History, "clock", "History", String::new(), false),
        ];
        let col = rail(tabs, made, th::RAIL_ITEM, 4.0);
        let line = container(Space::new()).width(1).height(Length::Fill).style(|_| container::background(th::BAR_LINE));
        row![container(col).width(th::RAIL_W - 1.0).height(Length::Fill).center_x(th::RAIL_W - 1.0).padding(Padding { top: 10.0, bottom: 7.0, ..Padding::ZERO }).style(|_| container::background(th::BAR)), line].height(Length::Fill).into()
    }

    // ------------------------------------------------------------------ the menus under the top bar
    fn menu_view(&self, m: Menu) -> El<'_> {
        let title = |a: &str, b: &str| -> El<'_> {
            container(column![snug(words(t(a), 13.0, 600, th::TEXT).width(Length::Fill)), snug(note(b))].spacing(2)).padding(Padding { top: 8.0, right: 8.0, bottom: 6.0, left: 8.0 }).into()
        };
        // .menu-field: its name over it
        let field = |label: &str, body: El<'static>| -> El<'_> { container(column![snug(note(label)), body].spacing(6)).padding([6, 8]).width(Length::Fill).into() };
        let foot = |parts: Vec<El<'static>>| -> El<'_> {
            container(column![rule_in(th::LINE_2), container(flow(parts, is_rtl(), [0.0, 4.0])).padding(Padding { top: 8.0, right: 8.0, bottom: 2.0, left: 8.0 })]).padding(Padding { top: 4.0, ..Padding::ZERO }).into()
        };
        let grey = |x: String| -> El<'static> { muted(x).into() };
        let go = |label: &str, part: &str| -> El<'static> { link(label, th::SMALL, Message::Frame(FrameMsg::Settings(part.into()))) };
        let (body, w): (iced::widget::Column<'_, Message>, f32) = match m {
            Menu::Input => {
                let lang = self.listen_lang();
                let name = LANG_NAMES.iter().find(|l| l.0 == lang).map_or("Arabic", |l| l.1);
                let opts: Vec<InputOpt> = self.frame.inputs.iter().map(|(v, label, _)| InputOpt { v: v.clone(), label: t(label) }).collect();
                let cur = opts.iter().find(|o| o.v == self.frame.input_value).cloned();
                let langs = LANG_NAMES.iter().map(|(k, n)| (t(n), lang == *k, Message::Frame(FrameMsg::Lang(k.to_string())))).collect();
                (
                    column![
                        title("Listen to", &format!("{} · {}", t(&self.frame.input_name), t(name))),
                        field("The pastor's microphone, this PC's own sound, or a recording to test with", select(opts, cur, |o: InputOpt| Message::Frame(FrameMsg::Input(o.v)), Length::Fill, th::FONT_SIZE)),
                        field("Language", choose_full(langs)),
                        foot(vec![grey(format!("{} {} · ", t("Speech recognition:"), t(&self.frame.engine_name))), go("change in Settings", "speech")]),
                    ],
                    360.0,
                )
            }
            Menu::Auto => {
                let mut c = column![title("Automatic", "What goes on screen without a click")];
                // (a slider under its box: its name, what it stands at)
                let slider = |k: &'static str, on: bool, name: &str, (lo, hi, step): (f32, f32, f32), said: fn(f32) -> String, msg: fn(f32) -> Message| -> El<'_> {
                    let v = self.frame.slide.filter(|s| s.0 == k).map(|s| s.1).or_else(|| model::fnum(self.settings.get(k)).map(|v| v as f32));
                    let v = v.unwrap_or(if k == "songEarly" { 1.0 } else { 3.0 });
                    let tone = if on { Tone::FULL } else { Tone::FULL.fade(th::OFF, th::RAISED) };
                    let r = row![
                        words(t(name), th::SMALL, 400, tone.c(th::MUTED)),
                        range(lo, hi, step, v, msg, Message::Frame(FrameMsg::SlideDone), th::GOLD, tone),
                        words(t(&said(v)), th::SMALL, 600, tone.c(th::TEXT)).align(Align::Right).width(92)
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center);
                    container(r).padding(Padding { top: 2.0, right: 8.0, bottom: 8.0, left: 38.0 }).height(30).into()
                };
                for (k, b, small) in AUTO_BOXES {
                    let on = if k == "readAlong" { self.sb_not_false(k) } else { self.sb(k) };
                    c = c.push(check(on, two_lines(words(t(b), 13.0, 500, th::TEXT), muted(t(small)), 1.0), auto_msg(k)));
                    match k {
                        "autoShowQuotes" => {
                            c = c.push(slider("quoteMatch", on, "How exact", (1.0, 5.0, 1.0), |v| exact_text(v).into(), |v| Message::Frame(FrameMsg::Slide("quoteMatch", v))));
                        }
                        "songFollow" => {
                            c = c.push(slider("songEarly", on, "Next slide", (-2.0, 4.0, 0.5), early_text, |v| Message::Frame(FrameMsg::Slide("songEarly", v))));
                        }
                        _ => {}
                    }
                }
                (c.push(foot(vec![kbd("H"), grey(format!(" {}", t("Hold stops all of these until it is turned off.")))])), 360.0)
            }
            Menu::Display => {
                let screens = |console: bool, pick: fn(i64) -> FrameMsg| -> El<'static> {
                    let mut r = row![].spacing(6);
                    for d in &self.frame.displays {
                        let on = if console { d.console } else { d.display };
                        let ink = if on { th::TEXT } else { th::SOFT };
                        let (sq, n) = if on { (th::GOLD, Color::from_rgb8(0x11, 0x11, 0x11)) } else { (th::CHOSEN, th::TEXT) };
                        let inner = row![
                            container(words(d.number.to_string(), 13.0, 700, n)).center_x(24).center_y(24).style(move |_| th::boxed(sq, Color::TRANSPARENT, 6.0)),
                            two_lines(
                                words(format!("{}×{}", d.width, d.height), th::SMALL, 400, ink).line_height(1.3),
                                words(t(if d.primary { "main screen" } else { "second screen" }), th::TINY, 400, th::MUTED).line_height(1.3),
                                0.0
                            )
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center);
                        let (bg, edge) = if on { (th::GOLD_SOFT, th::GOLD_LINE) } else { (Color::TRANSPARENT, th::LINE_2) };
                        let b = button(inner).width(Length::Fill).padding([7, 11]).style(move |_, _| th::plain_button(bg, edge, th::R, ink)).on_press(Message::Frame(pick(d.id)));
                        r = r.push(container(tip(b, &d.label)).width(Length::FillPortion(1)));
                    }
                    r.into()
                };
                let one = self.frame.displays.len() < 2;
                let mut c = column![title("Display options", &self.frame.dm_summary)];
                if self.shell.platform() == "win32" {
                    let modes = choose_full(vec![
                        (t("Extend"), !one, Message::Frame(FrameMsg::DmMode("extend".into()))),
                        (t("Duplicate"), false, Message::Frame(FrameMsg::DmMode("clone".into()))),
                    ]);
                    let said = "Extend: the projector is a screen of its own, and the display goes on it. Duplicate: the projector shows the same as this screen.";
                    c = c.push(field("The screens", column![modes, snug(note(said).size(11.5))].spacing(6).into()));
                }
                c = c.push(field("The controls on", screens(true, FrameMsg::DmConsole))).push(field("The display on", screens(false, FrameMsg::DmDisplay)));
                let mut acts: Vec<El> = vec![tbtn(if self.frame.display_open { "Close the display" } else { "Open the display" }, Btn::Normal, true, Some(Message::Frame(FrameMsg::DmOpen)))];
                if self.frame.display_open {
                    acts.push(tbtn(if self.frame.display_full { "Leave full screen" } else { "Full screen" }, Btn::Normal, true, Some(Message::Frame(FrameMsg::DmFull))));
                }
                acts.push(tbtn("Show each screen's number", Btn::Ghost, true, Some(Message::Frame(FrameMsg::DmNumbers))));
                c = c.push(container(flow(acts, false, [6.0, 6.0])).padding(Padding { top: 6.0, right: 8.0, bottom: 2.0, left: 8.0 }));
                let parts = if self.shell.platform() == "win32" {
                    vec![grey(t("Windows' own:") + " "), kbd("⊞ Win"), grey("+".into()), kbd("P"), grey(" · ".into()), go("more in Settings", "screens")]
                } else {
                    vec![go("more in Settings", "screens")]
                };
                (c.push(foot(parts)), 380.0)
            }
        };
        container(body.spacing(2))
            .width(w)
            .padding(Padding { top: 7.0, right: 9.0, bottom: 9.0, left: 9.0 })
            .style(|_| th::floating(th::RAISED, th::LINE_2, th::RADIUS, th::shadow(12.0, 32.0, 0.45)))
            .into()
    }

    /// .quit-ask: a question over everything, with two buttons (the page's own "Quit?", and in place of its confirm())
    fn dialog(&self, quit: Option<bool>, q: &str, sub: &str, (no, yes, kind): (&str, &str, Btn), answer: fn(bool) -> FrameMsg) -> El<'_> {
        let mut said = column![heavy(words(t(q), 15.5, 650, th::TEXT).line_height(1.4).width(Length::Fill))].spacing(6).padding(Padding { top: 2.0, ..Padding::ZERO });
        if !sub.is_empty() {
            said = said.push(words(t(sub), 13.0, 400, th::MUTED).line_height(1.5).width(Length::Fill));
        }
        let mut top = row![].spacing(14);
        if let Some(listening) = quit {
            let (ink, bg) = if listening { (th::RED_TEXT, th::RED_SOFT) } else { (th::GOLD, th::GOLD_SOFT) };
            top = top.push(container(icon("power", 20.0, ink)).center_x(40).center_y(40).style(move |_| th::boxed(bg, Color::TRANSPARENT, 10.0)));
        }
        // (the ring: the one Enter presses, Cancel while it listens)
        let enter = quit != Some(true);
        let btn = |label: &str, kind: Btn, a: bool| {
            let b = big(kind).h(34.0).px(16.0).of(&[Bit::T(label)], Some(Message::Frame(answer(a))));
            if a == enter { ringed(b, th::GOLD) } else { b }
        };
        let col = column![
            container(top.push(said)).padding(Padding { top: 22.0, right: 22.0, bottom: 4.0, left: 22.0 }),
            container(row![sp(), btn(no, Btn::Normal, false), btn(yes, kind, true)].spacing(8)).padding(Padding { top: 18.0, right: 22.0, bottom: 20.0, left: 22.0 }),
        ];
        let boxed = container(col).width(440).padding(1).style(|_| th::floating(th::PANEL, th::LINE_2, 14.0, th::shadow(24.0, 64.0, 0.55)));
        let back = container(opaque(boxed)).width(Length::Fill).height(Length::Fill).center(Length::Fill).style(|_| container::background(Color::from_rgba8(5, 6, 8, 0.6)));
        crate::cover::cover(opaque(mouse_area(back).on_press(Message::Frame(answer(false)))))
    }

    pub(crate) fn dl_shown(&self) -> bool {
        let Some(m) = &self.frame.dl else { return false };
        let st = s(m, "state");
        !self.frame.dl_hidden
            && (st == "running" || (st == "done" && self.frame.dl_done_at.is_some_and(|d| d.elapsed().as_millis() < 20000)) || (st == "failed" && truthy(m.get("auto"))))
    }

    /// the bottom right: the cards found while another view is open (.peek), the speech model's own card (.model-dl)
    fn corner_view(&self) -> El<'_> {
        // (the newest lowest; the oldest are left out of a low window: each is a card under Live too)
        let mut c: Vec<El> = vec![];
        for p in &self.peeks {
            let id = p.id;
            let title = |over: bool| -> El<'_> {
                let ink = if over { th::GOLD } else { th::TEXT };
                button(aca_ui::para(p.title.clone()).font(ar_font(600)).size(20.0).line_height(1.35).color(ink).align(Align::Right).width(Length::Fill))
                    .padding(0)
                    .width(Length::Fill)
                    .style(|_, _| button::Style::default())
                    .on_press(Message::Frame(FrameMsg::PeekOpen(id)))
                    .into()
            };
            // (its × is the letter, smaller than a card's)
            let x = |over: bool| -> El<'_> {
                let ink = if over { th::TEXT } else { th::MUTED };
                button(container(words("×", 13.0, 400, ink)).center_x(Length::Fill).center_y(Length::Fill)).width(24).height(24).padding(0).style(move |_, _| th::plain_button(if over { th::HOVER } else { Color::TRANSPARENT }, Color::TRANSPARENT, th::R, ink)).on_press(Message::Frame(FrameMsg::PeekX(id))).into()
            };
            let top = row![tip(hover(title(false), title(true)), "Open the card in Live"), tip(hover(x(false), x(true)), "Dismiss")].spacing(8);
            let mut b = column![top].spacing(10);
            let wide = |label: &str, kind: Btn, on: Option<Message>| -> El<'_> { container(small(kind).wide().of(&[Bit::T(label)], on)).width(Length::FillPortion(1)).into() };
            let btns = match self.peek_offer(p.card) {
                // a song's or hymn's card: the video it chose (its picture, a click plays it), Video and PowerPoint; a
                // video's card: Play (peekCard)
                Some((v, title, sid, song)) => {
                    let card = p.card;
                    if !title.trim().is_empty() {
                        b = b.push(self.peek_video(v.as_ref(), title, card));
                    }
                    let play = v.map(|v| Message::Cards(crate::CardMsg::Play(card, v)));
                    if song {
                        let mut r = row![wide("Video", Btn::Normal, Some(play.unwrap_or(Message::Frame(FrameMsg::PeekOpen(id)))))].spacing(8);
                        if let Some(sid) = sid {
                            r = r.push(wide("PowerPoint", Btn::Primary, Some(Message::Cards(crate::CardMsg::PowerPoint(card, sid)))));
                        }
                        r
                    } else {
                        row![wide("Play", Btn::Primary, play)]
                    }
                }
                None => row![wide("Show", Btn::Primary, Some(Message::Frame(FrameMsg::PeekAct(id))))],
            };
            let edge = match p.went_up {
                Some(true) => th::GREEN,
                Some(false) => th::ORANGE,
                None => th::GOLD,
            };
            let boxed = edged(b.push(btns).into(), Padding { top: 10.0, right: 12.0, bottom: 12.0, left: 12.0 }, th::GOLD_LINE, edge, th::shadow(12.0, 32.0, 0.35));
            c.push(mouse_area(boxed).on_enter(Message::Frame(FrameMsg::PeekHover(id, true))).on_exit(Message::Frame(FrameMsg::PeekHover(id, false))).into());
        }
        if self.dl_shown() {
            c.push(self.dl_card());
        }
        // (stack_up fills the height with its cards at the foot: each notes its own place)
        let c = c.into_iter().map(crate::cover::cover).collect();
        container(container(stack_up(c, 10.0)).width(340).height(Length::Fill)).width(Length::Fill).height(Length::Fill).align_right(Length::Fill).padding(Padding { top: th::TOP_H, ..Padding::from(18) }).into()
    }
    /// .peek-vid: the video the card chose, its picture and its title
    fn peek_video<'a>(&'a self, v: Option<&crate::Vid>, title: String, card: u64) -> El<'a> {
        let ink = if v.is_some() { th::TEXT } else { th::MUTED };
        let mut pic = stack![thumb(v.and_then(|v| self.vid.thumbs.get(&v.id)), 96.0, 54.0, 3.0, Tone::FULL)];
        if v.is_some() {
            pic = pic.push(container(icon("playing", 22.0, Color::WHITE)).center_x(96).center_y(54));
        }
        let r = row![pic, clamp(title, 2, move |x| words(x, 13.0, 500, ink).font(plex_ar(500)).dir(aca_ui::Dir::Auto).width(Length::Fill))].spacing(10).align_y(Alignment::Center);
        let can = v.is_some();
        let b = button(r)
            .width(Length::Fill)
            .padding(7)
            .style(move |_, st| {
                let over = can && matches!(st, button::Status::Hovered | button::Status::Pressed);
                th::plain_button(Color::from_rgb8(0x12, 0x13, 0x16), if over { th::GOLD_LINE } else { th::LINE_2 }, th::R, ink)
            })
            .on_press_maybe(v.cloned().map(|v| Message::Cards(crate::CardMsg::Play(card, v))));
        tip(b, if can { "Play this video" } else { "" })
    }
    fn dl_card(&self) -> El<'_> {
        let m = self.frame.dl.clone().unwrap_or(Value::Null);
        let st = s(&m, "state");
        let label = s(&m, "label").to_string();
        let title = match st {
            "done" => "The speech model is ready".to_string(),
            "failed" => "The speech model did not start".into(),
            _ if truthy(m.get("auto")) && truthy(m.get("mac")) => "This Mac can listen by itself".into(),
            _ if truthy(m.get("auto")) => "This PC can listen by itself".into(),
            _ => "Getting the speech model ready".into(),
        };
        let sub = match st {
            "done" => either(
                format!("{label} {}", if self.frame.listening { "takes over when listening stops." } else { "listens from now on." }),
                format!("{} {}", t(&label), if self.frame.listening { "يعمل بعد إيقاف الاستماع." } else { "هو المستمع من الآن." }),
            ),
            "failed" => (if s(&m, "error").is_empty() { "The speech model stopped." } else { s(&m, "error") }).to_string(),
            _ => format!("{label}: free, and no internet needed while listening."),
        };
        let mb = if st == "running" { model::fnum(m.get("modelMB")).unwrap_or(0.0) } else { 0.0 };
        let expect = model::fnum(m.get("expectMB")).unwrap_or(1.0).max(1.0);
        // (.busy: how far is not known yet: a short bar)
        let pct = if st == "done" {
            1.0
        } else if mb > 0.0 {
            (mb / expect).min(0.99) as f32
        } else {
            0.28
        };
        let x = |over: bool| -> El<'_> {
            button(words("✕", 12.0, 400, if over { th::TEXT } else { th::MUTED }).line_height(1.0)).padding([2, 4]).style(|_, _| button::Style::default()).on_press(Message::Frame(FrameMsg::DlHide)).into()
        };
        let mut c = column![
            row![words(t(&title), 14.0, 600, th::TEXT).width(Length::Fill), tip(hover(x(false), x(true)), "Hide")].spacing(8).align_y(Alignment::Center),
            words(t(&sub), 12.5, 400, th::SOFT).width(Length::Fill),
        ]
        .spacing(7);
        if st != "failed" {
            let ink = if st == "done" { th::GREEN } else { th::GOLD };
            let n = (pct * 1000.0) as u16;
            let bar = row![container(Space::new()).width(Length::FillPortion(n.max(1))).height(6).style(move |_| th::boxed(ink, Color::TRANSPARENT, 3.0)), Space::new().width(Length::FillPortion((1000 - n.min(1000)).max(1)))];
            c = c.push(container(bar).width(Length::Fill).height(6).style(|_| th::boxed(th::LINE, Color::TRANSPARENT, 3.0)));
        }
        if st == "running" {
            c = c.push(row![
                muted(t(if mb > 0.0 { "Loading the model" } else { "Getting the speech engine ready" })),
                sp(),
                muted(if mb > 0.0 { t(&format!("{} of {} MB", mb as i64, expect as i64)) } else { String::new() })
            ]);
        }
        let mut acts = row![].spacing(6);
        if st == "failed" {
            acts = acts.push(tbtn("Try again", Btn::Normal, true, Some(Message::Frame(FrameMsg::DlRetry))));
        }
        acts = acts.push(tbtn("Settings", Btn::Ghost, true, Some(Message::Frame(FrameMsg::Settings("engine".into())))));
        c = c.push(container(acts).padding(Padding { top: 2.0, ..Padding::ZERO }));
        let (line, edge) = match st {
            "done" => (Color { a: 0.5, ..th::GREEN }, th::GREEN),
            "failed" => (th::RED_LINE, th::RED),
            _ => (th::GOLD_LINE, th::GOLD),
        };
        edged(c.into(), Padding { top: 12.0, right: 14.0, bottom: 12.0, left: 14.0 }, line, edge, th::shadow(12.0, 32.0, 0.45))
    }
}

/// .banner, .testbar: under the top bar, 10 px from it and 12 px from the sides
fn under_top(e: El<'_>) -> El<'_> {
    container(e).padding(Padding { top: 10.0, right: 12.0, bottom: 0.0, left: 12.0 }).into()
}

/// a box with a 4 px coloured start (border-left) and a 1 px line round the rest, over everything (.peek, .model-dl)
fn edged<'a>(body: El<'a>, pad: Padding, line: Color, edge: Color, shadow: iced::Shadow) -> El<'a> {
    container(started(body, pad, line, edge, th::RAISED, Tone::FULL)).style(move |_| container::Style { shadow, border: Border { radius: th::RADIUS.into(), ..Border::default() }, ..container::Style::default() }).into()
}

/// the languages listened for: the setting, its name
const LANG_NAMES: [(&str, &str); 3] = [("auto", "Arabic + English"), ("ar", "Arabic"), ("en", "English")];

/// a line of the list under "Listen to"
#[derive(Debug, Clone, PartialEq)]
struct InputOpt {
    v: String,
    label: String,
}
impl std::fmt::Display for InputOpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

fn auto_msg(k: &str) -> fn(bool) -> Message {
    match k {
        "autoShow" => |v| Message::Frame(FrameMsg::Auto("autoShow", v)),
        "autoShowQuotes" => |v| Message::Frame(FrameMsg::Auto("autoShowQuotes", v)),
        "catchQuotes" => |v| Message::Frame(FrameMsg::Auto("catchQuotes", v)),
        "readAlong" => |v| Message::Frame(FrameMsg::Auto("readAlong", v)),
        "songFollow" => |v| Message::Frame(FrameMsg::Auto("songFollow", v)),
        _ => |v| Message::Frame(FrameMsg::Auto("videoAutoPlay", v)),
    }
}

//! The self-check (`--window-test <folder>`): the real windows open and are driven through a service in steps (the
//! console; the display as Display options would open it; a verse put up through the phone remote's route; Settings;
//! each window's picture twice, iced's own and the system's (PrintWindow), with what the system says of it; the screens'
//! numbers; quitting), then `windows.json` says what was seen, when, and what did not happen and why.
//! Quitting: through the console's own question (default: the console is sent the close button's message, its
//! question is pictured, then its Quit button's message), or `ACA_WINDOW_TEST_QUIT=route` (`POST /api/app/quit`).
//! Run it on a desktop nobody sees: `examples/hidden.rs` (NOTES.md).
use crate::desk::{Cmd, lk};
use crate::program::{App, Msg, off};
use crate::rules::{self, Kind};
use iced::Task;
use iced::window::{self, Id};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Whatever is missing, the report is written and the program quits this long after the start.
const AT_MOST: Duration = Duration::from_secs(90);
/// After a window first drew: time for placing and full screen to settle.
const SETTLE: Duration = Duration::from_millis(1500);
/// Pictures and reads not back by then are noted as missing.
const PICTURES: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Console,
    /// a new data folder: the welcome over the console, gone through as a person would (Arabic picked, the close
    /// button tried, each page's button pressed once it can be), until it is done and saved
    Welcome,
    Display,
    Verse,
    /// a YouTube video put up through the server (offline: the page says YouTube could not be reached), its view seen
    /// inside the display window, then a verse in its place and the view gone
    Video,
    Settings,
    Pictures,
    Numbers,
    Quit,
    Done,
}

/// One picture: the file, its size, iced's scale (none for PrintWindow's), whether it is one colour only.
#[derive(Debug, Clone)]
struct Pic {
    file: String,
    w: u32,
    h: u32,
    scale: Option<f32>,
    blank: bool,
    rgba: Arc<Vec<u8>>,
}

#[derive(Debug)]
pub(crate) struct Check {
    folder: PathBuf,
    version: String,
    started: Instant,
    step: Step,
    step_at: Instant,
    drew: HashMap<Kind, f64>,
    verse_asked: Option<Instant>,
    verse_seen: Option<Instant>,
    asked: Option<Instant>,
    want: Vec<Id>,
    shots: HashMap<(Id, u8), Pic>,
    prints: HashMap<(Id, u8), Option<Pic>>,
    rows: Vec<Value>,
    notes: Vec<String>,
    steps: Vec<String>,
    quit_how: String,
    n: usize,
    /// the video step: 0 waiting for the view and the page's word, 1 the verse asked and the view to go
    video_phase: u8,
    video_at: Option<Instant>,
    /// the welcome step's stage and when it last did something
    wstage: u8,
    wat: Option<Instant>,
    /// the z-order test: another program's window put over the display, then what the screens' path does
    zphase: u8,
    zat: Option<Instant>,
    zwin: Option<isize>,
}

impl Check {
    pub fn new(folder: PathBuf, version: String) -> Check {
        let _ = std::fs::create_dir_all(&folder);
        let now = Instant::now();
        let quit_how = std::env::var("ACA_WINDOW_TEST_QUIT").unwrap_or_default();
        Check {
            folder,
            version,
            started: now,
            step: Step::Console,
            step_at: now,
            drew: HashMap::new(),
            verse_asked: None,
            verse_seen: None,
            asked: None,
            want: Vec::new(),
            shots: HashMap::new(),
            prints: HashMap::new(),
            rows: Vec::new(),
            notes: Vec::new(),
            steps: Vec::new(),
            quit_how: if quit_how == "route" { quit_how } else { "question".into() },
            n: 0,
            video_phase: 0,
            video_at: None,
            wstage: 0,
            wat: None,
            zphase: 0,
            zat: None,
            zwin: None,
        }
    }
    fn secs(&self, t: Instant) -> f64 {
        (t.saturating_duration_since(self.started).as_secs_f64() * 10.0).round() / 10.0
    }
    pub(crate) fn note(&mut self, n: &str) {
        let t = self.secs(Instant::now());
        self.notes.push(format!("{t} s: {n}"));
    }
    fn go(&mut self, s: Step, now: Instant) {
        let t = self.secs(now);
        self.steps.push(format!("{t} s: {s:?}"));
        (self.step, self.step_at) = (s, now);
    }
    /// a window drew for the first time
    pub(crate) fn drew(&mut self, k: Kind, now: Instant) {
        let t = self.secs(now);
        self.drew.entry(k).or_insert(t);
    }
    /// the server's screen: the check's verse (John 3:16) came back
    pub(crate) fn screen_event(&mut self, d: &Value, now: Instant) {
        let r = d.get("ref");
        let is = |k: &str, n: i64| r.and_then(|r| r.get(k)).and_then(Value::as_i64) == Some(n);
        if self.verse_asked.is_some() && self.verse_seen.is_none() && is("book", 43) && is("chapter", 3) && is("verse", 16) {
            self.verse_seen = Some(now);
            let t = self.secs(now);
            self.steps.push(format!("{t} s: the verse came back as the server's screen (why: {})", d.get("why").and_then(Value::as_str).unwrap_or("?")));
        }
    }
}

/// a window's name in the journal
pub(crate) fn window_name(k: Option<Kind>) -> &'static str {
    name(k)
}

fn name(k: Option<Kind>) -> &'static str {
    match k {
        Some(Kind::Console) => "console",
        Some(Kind::Settings) => "settings",
        Some(Kind::Display) => "display",
        None => "number",
    }
}

/// one colour only (a window that drew nothing)
fn blank(rgba: &[u8]) -> bool {
    let first = rgba.get(..3);
    rgba.chunks_exact(4).step_by(97).all(|p| Some(&p[..3]) == first)
}

/// the mean difference (0-255) between two pictures of the same size, on a grid of points
fn differ(a: &Pic, b: &Pic) -> Option<f64> {
    if (a.w, a.h) != (b.w, b.h) || a.w == 0 || a.h == 0 {
        return None;
    }
    let (mut sum, mut n) = (0u64, 0u64);
    for gy in 0..64u32 {
        for gx in 0..64u32 {
            let (x, y) = (gx * a.w / 64, gy * a.h / 64);
            let i = ((y * a.w + x) * 4) as usize;
            for c in 0..3 {
                sum += (a.rgba[i + c] as i32 - b.rgba[i + c] as i32).unsigned_abs() as u64;
                n += 1;
            }
        }
    }
    Some((sum as f64 / n as f64 * 10.0).round() / 10.0)
}

/// POST /api/app/quit as this computer may (the header): the answer's first line
fn quit_route(base: &str) -> Result<String, String> {
    use std::io::{Read, Write};
    let addr = base.trim_start_matches("http://").trim_end_matches('/').to_string();
    let mut s = std::net::TcpStream::connect(&addr).map_err(|e| e.to_string())?;
    let req = format!("POST /api/app/quit HTTP/1.1\r\nHost: {addr}\r\nx-aca-app: 1\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}");
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut b = String::new();
    let _ = s.read_to_string(&mut b);
    Ok(b.lines().next().unwrap_or("").to_string())
}

impl App {
    fn open_ids(&self) -> Vec<(Id, Option<Kind>, bool)> {
        let mut v: Vec<(Id, Option<Kind>, bool)> = [(self.crec, Kind::Console), (self.srec, Kind::Settings), (self.drec, Kind::Display)]
            .into_iter()
            .filter_map(|(r, k)| r.map(|r| (r.id, Some(k), r.drawn)))
            .collect();
        v.extend(self.numbers.iter().map(|n| (n.0, None, true)));
        v
    }

    /// both pictures of these windows (round `r`) and what the system says of them
    fn pictures(&mut self, ids: Vec<Id>, r: u8, now: Instant) -> Task<Msg> {
        let mut t = Vec::new();
        for id in &ids {
            let id = *id;
            t.push(window::screenshot(id).map(move |s| Msg::Shot(id, s)));
            let p = self.platform.clone();
            t.push(window::run(id, move |w| w.window_handle().ok().and_then(|h| p.window(h.as_raw()))).map(move |win| Msg::Read(id, win)));
            // PrintWindow off the window's own thread (it may send the window a message)
            t.push(
                window::run(id, |w| match w.window_handle().ok().map(|h| h.as_raw()) {
                    Some(raw_window_handle::RawWindowHandle::Win32(h)) => Some(h.hwnd.get()),
                    _ => None,
                })
                .then(move |h| match h {
                    Some(h) => off(move || Msg::Printed(id, r, crate::platform::print_window(h).map(|(w, ht, px)| (w, ht, Arc::new(px))))),
                    None => Task::done(Msg::Printed(id, r, None)),
                }),
            );
        }
        if let Some(c) = self.check.as_mut() {
            (c.asked, c.want) = (Some(now), ids);
        }
        Task::batch(t)
    }
    fn round(&self) -> u8 {
        match self.check.as_ref().map(|c| c.step) {
            Some(Step::Numbers) => 2,
            Some(Step::Quit) | Some(Step::Done) => 3,
            Some(Step::Welcome) => 4,
            _ => 1,
        }
    }
    fn pictures_in(&self) -> bool {
        let r = self.round();
        self.check.as_ref().is_some_and(|c| c.want.iter().all(|id| c.shots.contains_key(&(*id, r)) && c.prints.contains_key(&(*id, r))))
    }

    pub(crate) fn check_tick(&mut self, now: Instant) -> Task<Msg> {
        let Some(c) = self.check.as_ref() else { return Task::none() };
        let (step, since) = (c.step, now.saturating_duration_since(c.step_at));
        if step == Step::Done {
            return Task::none();
        }
        if now.saturating_duration_since(c.started) >= AT_MOST {
            let what = format!("time ran out at the step {step:?} ({})", self.waiting_for());
            if let Some(c) = self.check.as_mut() {
                c.note(&what);
            }
            return self.check_finish("time ran out", true);
        }
        match step {
            Step::Console => {
                if self.crec.is_some_and(|r| r.drawn) && since >= SETTLE && self.welcome.as_ref().is_some_and(|w| w.is_up()) {
                    if let Some(c) = self.check.as_mut() {
                        c.go(Step::Welcome, now);
                    }
                    return Task::none();
                }
                if self.crec.is_some_and(|r| r.drawn) && since >= SETTLE {
                    let no_display = self.no_display;
                    if let Some(c) = self.check.as_mut() {
                        c.go(if no_display { Step::Verse } else { Step::Display }, now);
                    }
                    if !no_display {
                        return self.update(Msg::Cmd(Cmd::OpenDisplay));
                    }
                }
            }
            Step::Display => {
                let drew = self.check.as_ref().and_then(|c| c.drew.get(&Kind::Display)).copied();
                let settled = drew.is_some_and(|t| self.check.as_ref().is_some_and(|c| now.saturating_duration_since(c.started).as_secs_f64() >= t + SETTLE.as_secs_f64()));
                // another program's window over the display (Windows moves windows back onto a returning screen), then
                    // what the path after a change of the screens does (display_on_top), then the order read back
                if settled && self.d_own && self.d_hwnd.is_some() && cfg!(windows) {
                    let (phase, at) = self.check.as_ref().map_or((9, now), |c| (c.zphase, c.zat.unwrap_or(now)));
                    let wait = now.saturating_duration_since(at);
                    match phase {
                        0 => {
                            let rect = self.drec.map(|r| r.win.rect).unwrap_or_default();
                            let w = crate::platform::stand_in(rect);
                            if let Some(c) = self.check.as_mut() {
                                (c.zphase, c.zat, c.zwin) = (1, Some(now), w);
                            }
                            return Task::none();
                        }
                        1 if wait >= Duration::from_millis(400) => {
                            let (d, w) = (self.d_hwnd, self.check.as_ref().and_then(|c| c.zwin));
                            let before = d.zip(w).and_then(|(d, w)| crate::platform::above(d, w));
                            if let Some(c) = self.check.as_mut() {
                                c.note(&format!("another window put over the display: display above it before: {before:?}"));
                                (c.zphase, c.zat) = (2, Some(now));
                            }
                            return self.display_on_top(true);
                        }
                        2 if wait >= Duration::from_millis(600) => {
                            let (d, w) = (self.d_hwnd, self.check.as_ref().and_then(|c| c.zwin));
                            let after = d.zip(w).and_then(|(d, w)| crate::platform::above(d, w));
                            let console = self.focused.is_some() && self.focused == self.crec.map(|r| r.id);
                            if let Some(w) = w {
                                crate::platform::close_window(w);
                            }
                            if let Some(c) = self.check.as_mut() {
                                c.note(&format!("after display_on_top (the screens' path): display above the other window: {after:?}; the console has the keyboard: {console}"));
                                (c.zphase, c.zat) = (3, Some(now));
                            }
                            return Task::none();
                        }
                        // the double-click's toggle, twice: a window with its frame, then full screen again; the
                        // rectangle and the title bar as the system has them after each
                        3 | 4 | 5 if wait >= Duration::from_millis(900) => {
                            if phase > 3 {
                                let f = self.d_hwnd.and_then(crate::platform::frame_of);
                                if let Some(c) = self.check.as_mut() {
                                    c.note(&format!("after the toggle {}: (rect, title bar) {f:?}", phase - 3));
                                }
                            }
                            if let Some(c) = self.check.as_mut() {
                                (c.zphase, c.zat) = (phase + 1, Some(now));
                            }
                            if phase < 5 {
                                return self.update(Msg::Cmd(Cmd::ToggleFullScreen));
                            }
                        }
                        0..=5 => return Task::none(),
                        _ => {}
                    }
                }
                if settled || since >= Duration::from_secs(10) {
                    if !settled {
                        let n = if self.drec.is_none() { "the display window did not open" } else { "the display window did not draw in 10 s" };
                        if let Some(c) = self.check.as_mut() {
                            c.note(n);
                        }
                    }
                    if let Some(c) = self.check.as_mut() {
                        c.go(Step::Verse, now);
                    }
                }
            }
            Step::Verse => {
                let (asked, seen) = self.check.as_ref().map_or((None, None), |c| (c.verse_asked, c.verse_seen));
                if let Some(s) = seen {
                    // the display's change played out, and a moment for the console's preview
                    if now.saturating_duration_since(s) >= Duration::from_millis(1200) && !self.display.moving(now) {
                        if self.drec.is_some() {
                            let rect = self.drec.map(|r| r.win.rect);
                            if let Some(c) = self.check.as_mut() {
                                c.go(Step::Video, now);
                                c.video_at = Some(now);
                                c.note(&format!("the display before the video: {rect:?}"));
                            }
                            let cl = self.client.clone();
                            return off(move || {
                                let r = cl.post("/api/video", &json!({ "action": "play", "id": "M7lc1UVf-VE", "title": "The self-check's video" }));
                                Msg::CheckNote(format!("asked for a video through POST /api/video play: {}", if r.is_ok() { "ok" } else { "failed" }))
                            });
                        }
                        if let Some(c) = self.check.as_mut() {
                            c.go(Step::Settings, now);
                        }
                        return self.update(Msg::Cmd(Cmd::OpenSettings(String::new())));
                    }
                } else if since >= Duration::from_secs(15) {
                    if let Some(c) = self.check.as_mut() {
                        c.note("the verse asked through the phone remote's route never came back as the server's screen in 15 s");
                        c.go(Step::Settings, now);
                    }
                    return self.update(Msg::Cmd(Cmd::OpenSettings(String::new())));
                } else if asked.is_none_or(|a| now.saturating_duration_since(a) >= Duration::from_secs(2)) {
                    // the phone remote's "show-ref" (John 3:16): the server tells the console, the console shows it
                    // (asked again every 2 s: the console drops it until its Bible has loaded)
                    if let Some(c) = self.check.as_mut() {
                        c.verse_asked = Some(now);
                    }
                    let cl = self.client.clone();
                    return off(move || {
                        let r = cl.get("/api/remote/pin").and_then(|p| {
                            cl.post("/api/remote", &json!({ "pin": p.get("pin").cloned().unwrap_or(Value::Null), "action": "show-ref", "book": 43, "chapter": 3, "verse": 16 }))
                        });
                        match r {
                            Ok(v) => Msg::CheckNote(format!("asked for John 3:16 through POST /api/remote show-ref: {}", v.get("message").and_then(Value::as_str).unwrap_or("ok"))),
                            Err(e) => Msg::CheckNote(format!("POST /api/remote show-ref failed: {e}")),
                        }
                    });
                }
            }
            Step::Video => return self.check_video(now, since),
            Step::Welcome => return self.check_welcome(now, since),
            Step::Settings => {
                let drawn = self.srec.is_some_and(|r| r.drawn);
                // the Soniox steps over Settings (pictured with it below)
                if drawn && since >= Duration::from_millis(1000) && self.steps.is_none() {
                    return self.update(Msg::Cmd(Cmd::SonioxSteps(aca_ui::i18n::Lang::En)));
                }
                if (drawn && since >= Duration::from_millis(2500)) || since >= Duration::from_secs(10) {
                    if !drawn {
                        let n = if self.srec.is_none() { "Settings did not open" } else { "Settings did not draw in 10 s" };
                        if let Some(c) = self.check.as_mut() {
                            c.note(n);
                        }
                    }
                    if let Some(c) = self.check.as_mut() {
                        c.go(Step::Pictures, now);
                    }
                    let ids = self.open_ids().into_iter().map(|x| x.0).collect();
                    return self.pictures(ids, 1, now);
                }
            }
            Step::Pictures | Step::Numbers => {
                let asked = self.check.as_ref().and_then(|c| c.asked);
                let late = asked.is_some_and(|a| now.saturating_duration_since(a) >= PICTURES);
                if step == Step::Numbers && asked.is_none() {
                    // the numbers are up for 3 s: their pictures once each has drawn and 300 ms more, else at 1.8 s
                    // with the ones not drawn noted
                    let all = !self.numbers.is_empty() && self.numbers.iter().all(|n| self.numbers_drawn.contains(&n.0));
                    if (all && since >= Duration::from_millis(1000)) || since >= Duration::from_millis(1800) {
                        let not: Vec<String> = self.numbers.iter().filter(|n| !self.numbers_drawn.contains(&n.0)).map(|n| n.1.number.to_string()).collect();
                        if !not.is_empty() {
                            if let Some(c) = self.check.as_mut() {
                                c.note(&format!("screen numbers not drawn after {} ms: {}", since.as_millis(), not.join(", ")));
                            }
                        }
                        // (and the console with the tutorial over it)
                        let ids = self.numbers.iter().map(|n| n.0).chain(self.crec.map(|r| r.id)).collect();
                        return self.pictures(ids, 2, now);
                    }
                    return Task::none();
                }
                if self.pictures_in() || late {
                    if late {
                        let missing = self.waiting_for();
                        if let Some(c) = self.check.as_mut() {
                            c.note(&format!("pictures missing after {} s: {missing}", PICTURES.as_secs()));
                        }
                    }
                    self.check_rows();
                    if step == Step::Pictures {
                        if let Some(c) = self.check.as_mut() {
                            (c.asked, c.want) = (None, Vec::new());
                            c.go(Step::Numbers, now);
                        }
                        // the numbers, and Settings' "Show the tutorial": it closes Settings and plays over the console
                        let n = self.update(Msg::Cmd(Cmd::ScreenNumbers));
                        return Task::batch([n, self.update(Msg::Cmd(Cmd::ShowTutorial))]);
                    }
                    return self.check_quit(now);
                }
            }
            Step::Quit => {
                // the console's question: pictured once it is up, then its Quit button's message
                let asked = self.check.as_ref().and_then(|c| c.asked);
                if asked.is_none() && self.quit.asking() && since >= Duration::from_millis(800) {
                    let ids = self.crec.map(|r| vec![r.id]).unwrap_or_default();
                    return self.pictures(ids, 3, now);
                }
                if asked.is_some() && (self.pictures_in() || asked.is_some_and(|a| now.saturating_duration_since(a) >= PICTURES)) {
                    self.check_rows();
                    let asked_console = self.journal.iter().any(|j| j.starts_with("ask console"));
                    if let Some(c) = self.check.as_mut() {
                        c.note(if asked_console { "the console asked its own question; its Quit button's message is sent" } else { "the console's question was not asked" });
                    }
                    let t = self.check_finish("done", false);
                    if let Some(c) = self.check.as_mut() {
                        c.go(Step::Done, now);
                    }
                    return Task::batch([t, self.update(Msg::Console(aca_console::Message::Frame(aca_console::FrameMsg::Quit(true))))]);
                }
                if since >= Duration::from_secs(6) && asked.is_none() {
                    if let Some(c) = self.check.as_mut() {
                        c.note("the close button's message did not bring the console's question in 6 s");
                    }
                    return self.check_finish("done", true);
                }
            }
            Step::Done => {}
        }
        Task::none()
    }

    /// The video step: the view made inside the display and the page's word (offline: YouTube could not be reached)
    /// in the console's banner; the display's children and place noted; then a verse in its place and the view gone.
    fn check_video(&mut self, now: Instant, since: Duration) -> Task<Msg> {
        let phase = self.check.as_ref().map_or(0, |c| c.video_phase);
        let banner = self.console.as_ref().map(|c| c.probe().get("banner").cloned().unwrap_or_default().to_string()).unwrap_or_default();
        let children = |app: &App, what: &'static str| -> Task<Msg> {
            let Some(r) = app.drec else { return Task::none() };
            window::run(r.id, |w| match w.window_handle().ok().map(|h| h.as_raw()) {
                Some(raw_window_handle::RawWindowHandle::Win32(h)) => Some(h.hwnd.get()),
                _ => None,
            })
            .then(move |h| match h {
                Some(h) => off(move || Msg::CheckNote(format!("the display's child windows {what}: {:?}", crate::platform::child_classes(h)))),
                None => Task::none(),
            })
        };
        if phase == 0 {
            let told = banner.contains("YouTube") || banner.contains("video");
            if (self.video_view.is_some() && self.video_drawn && told && since >= Duration::from_millis(1500)) || since >= Duration::from_secs(15) {
                let (view, drawn, rect) = (self.video_view.is_some(), self.video_drawn, self.drec.map(|r| r.win.rect));
                if let Some(c) = self.check.as_mut() {
                    c.note(&format!("with the video: view {view}, drawn {drawn}; the console's banner: {banner}; the display at {rect:?}"));
                    c.video_phase = 1;
                    c.step_at = now;
                }
                let look = children(self, "with the video");
                let cl = self.client.clone();
                let verse = off(move || {
                    let r = cl.get("/api/remote/pin").and_then(|p| {
                        cl.post("/api/remote", &json!({ "pin": p.get("pin").cloned().unwrap_or(Value::Null), "action": "show-ref", "book": 43, "chapter": 3, "verse": 17 }))
                    });
                    Msg::CheckNote(format!("asked for John 3:17 in the video's place: {}", if r.is_ok() { "ok" } else { "failed" }))
                });
                return Task::batch([look, verse]);
            }
            return Task::none();
        }
        if (self.video_view.is_none() && !self.video && since >= Duration::from_millis(1500)) || since >= Duration::from_secs(8) {
            let (view, rect) = (self.video_view.is_some(), self.drec.map(|r| r.win.rect));
            if let Some(c) = self.check.as_mut() {
                c.note(&format!("after the verse: view {view}; the display at {rect:?}"));
                c.go(Step::Settings, now);
            }
            let look = children(self, "after the verse");
            return Task::batch([look, self.update(Msg::Cmd(Cmd::OpenSettings(String::new())))]);
        }
        Task::none()
    }

    /// The welcome of a new data folder, gone through as a person would: pictured as it opens, Arabic picked and pictured,
    /// the console's close button tried (it must still ask whether to quit: answered No), then each page's main button
    /// pressed once it can be (3 s on each page of explanation) until Start; then what was saved is read back.
    fn check_welcome(&mut self, now: Instant, since: Duration) -> Task<Msg> {
        let Some(c) = self.check.as_ref() else { return Task::none() };
        let (stage, wat) = (c.wstage, c.wat.unwrap_or(c.step_at));
        let cid = self.crec.map(|r| r.id);
        let page = self.welcome.as_ref().map(|w| (w.is_up(), format!("{:?}", w.page()), w.closable(), w.waiting()));
        let set = |app: &mut App, stage: u8| {
            if let Some(c) = app.check.as_mut() {
                (c.wstage, c.wat) = (stage, Some(now));
            }
        };
        let again = |app: &mut App| -> Task<Msg> {
            if let (Some(c), Some(id)) = (app.check.as_mut(), cid) {
                c.shots.remove(&(id, 4));
                c.prints.remove(&(id, 4));
            }
            app.pictures(cid.into_iter().collect(), 4, now)
        };
        if since >= Duration::from_secs(45) {
            if let Some(c) = self.check.as_mut() {
                c.note(&format!("the welcome did not finish in 45 s ({page:?})"));
            }
            return self.welcome_done(now);
        }
        match stage {
            0 => {
                if let Some(c) = self.check.as_mut() {
                    c.note(&format!("the welcome is up over the console: {page:?} (up, page, closable, seconds on its button)"));
                }
                set(self, 1);
                again(self)
            }
            1 if self.pictures_in() => {
                set(self, 2);
                self.update(Msg::Welcome(aca_welcome::Message::Act(aca_welcome::Act::Pick(aca_ui::i18n::Lang::Ar))))
            }
            2 if now.saturating_duration_since(wat) >= Duration::from_millis(800) => {
                if let Some(c) = self.check.as_mut() {
                    c.note(&format!("Arabic picked: {page:?}"));
                }
                set(self, 3);
                again(self)
            }
            3 if self.pictures_in() => {
                set(self, 4);
                // the console's close button, as the button does (WM_CLOSE)
                #[cfg(windows)]
                if let Some(h) = lk(&self.desk.snap).console_hwnd {
                    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
                    unsafe { PostMessageW(h as _, WM_CLOSE, 0, 0) };
                }
                Task::none()
            }
            4 if self.quit.asking() || now.saturating_duration_since(wat) >= Duration::from_secs(3) => {
                let asked = self.quit.asking();
                if let Some(c) = self.check.as_mut() {
                    c.note(if asked { "the close button asked whether to quit while the welcome was up: answered No" } else { "the close button did not ask whether to quit while the welcome was up" });
                }
                set(self, 5);
                if asked { self.update(Msg::Console(aca_console::Message::Frame(aca_console::FrameMsg::Quit(false)))) } else { Task::none() }
            }
            5 => match page {
                Some((true, _, _, 0)) if now.saturating_duration_since(wat) >= Duration::from_millis(500) => {
                    set(self, 5);
                    self.update(Msg::Welcome(aca_welcome::Message::Act(aca_welcome::Act::Go)))
                }
                Some((true, ..)) => Task::none(),
                _ => {
                    if let Some(c) = self.check.as_mut() {
                        c.note(&format!("the welcome finished after {:.1} s of pages", since.as_secs_f64()));
                    }
                    let cl = self.client.clone();
                    let read = off(move || {
                        let v = cl.get("/api/settings").ok().and_then(|s| s.get("welcomeSeen").cloned());
                        Msg::CheckNote(format!("settings.json's welcomeSeen after it: {v:?}"))
                    });
                    Task::batch([read, self.welcome_done(now)])
                }
            },
            _ => Task::none(),
        }
    }
    /// on to the display, as from the console's step
    fn welcome_done(&mut self, now: Instant) -> Task<Msg> {
        let no_display = self.no_display;
        if let Some(c) = self.check.as_mut() {
            c.go(if no_display { Step::Verse } else { Step::Display }, now);
        }
        if no_display { Task::none() } else { self.update(Msg::Cmd(Cmd::OpenDisplay)) }
    }

    /// what is still awaited, in words
    fn waiting_for(&self) -> String {
        let Some(c) = self.check.as_ref() else { return String::new() };
        let mut w = Vec::new();
        for (id, k, drawn) in self.open_ids() {
            if !drawn {
                w.push(format!("{} not drawn", name(k)));
            }
            if c.want.contains(&id) {
                let r = self.round();
                if !c.shots.contains_key(&(id, r)) {
                    w.push(format!("{}: iced's picture", name(k)));
                }
                if !c.prints.contains_key(&(id, r)) {
                    w.push(format!("{}: the system's picture", name(k)));
                }
            }
        }
        if c.step == Step::Console && self.crec.is_none() {
            w.push("the console never opened (no settings event from the server, and the 3 s fallback)".into());
        }
        if w.is_empty() { "nothing".into() } else { w.join(", ") }
    }

    /// quitting, as the check was asked (windows.json is written first: the quit may end the program at once)
    fn check_quit(&mut self, now: Instant) -> Task<Msg> {
        let how = self.check.as_ref().map(|c| c.quit_how.clone()).unwrap_or_default();
        if let Some(c) = self.check.as_mut() {
            (c.asked, c.want) = (None, Vec::new());
            c.go(Step::Quit, now);
        }
        if how == "route" {
            let t = self.check_finish("done (quitting through POST /api/app/quit)", false);
            if let Some(c) = self.check.as_mut() {
                c.go(Step::Done, now);
            }
            let base = self.desk.base.clone();
            return Task::batch([t, off(move || Msg::CheckNote(format!("POST /api/app/quit: {}", quit_route(&base).unwrap_or_else(|e| e))))]);
        }
        // the console's close button: the window is sent WM_CLOSE, as the button does
        let hwnd = lk(&self.desk.snap).console_hwnd;
        #[cfg(windows)]
        if let Some(h) = hwnd {
            use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
            unsafe { PostMessageW(h as _, WM_CLOSE, 0, 0) };
            return Task::none();
        }
        let _ = hwnd;
        if let Some(c) = self.check.as_mut() {
            c.note("no window handle for the console: quitting without its question");
        }
        self.check_finish("done", true)
    }

    pub(crate) fn shot(&mut self, id: Id, s: window::Screenshot) -> Task<Msg> {
        let (k, r) = (self.kind_of(id), self.round());
        let Some(c) = self.check.as_mut() else { return Task::none() };
        c.n += 1;
        let file = format!("{}-{}{}.png", name(k), c.n, match r { 3 => "-quit", 4 => "-welcome", _ => "" });
        let (w, h) = (s.size.width, s.size.height);
        let rgba = Arc::new(s.rgba.to_vec());
        let saved = image::RgbaImage::from_raw(w, h, rgba.to_vec()).is_some_and(|img| img.save(c.folder.join(&file)).is_ok());
        c.shots.insert((id, r), Pic { file: if saved { file } else { String::new() }, w, h, scale: Some(s.scale_factor), blank: blank(&rgba), rgba });
        Task::none()
    }
    pub(crate) fn printed(&mut self, id: Id, r: u8, p: Option<(u32, u32, Arc<Vec<u8>>)>) -> Task<Msg> {
        let k = self.kind_of(id);
        let Some(c) = self.check.as_mut() else { return Task::none() };
        let pic = p.map(|(w, h, rgba)| {
            c.n += 1;
            let file = format!("{}-{}-system{}.png", name(k), c.n, match r { 3 => "-quit", 4 => "-welcome", _ => "" });
            let saved = image::RgbaImage::from_raw(w, h, rgba.to_vec()).is_some_and(|img| img.save(c.folder.join(&file)).is_ok());
            Pic { file: if saved { file } else { String::new() }, w, h, scale: None, blank: blank(&rgba), rgba }
        });
        c.prints.insert((id, r), pic);
        Task::none()
    }

    /// a row for each window pictured in this round
    fn check_rows(&mut self) {
        let r = self.round();
        let want = self.check.as_ref().map(|c| c.want.clone()).unwrap_or_default();
        let mut rows = Vec::new();
        for id in want {
            let k = self.kind_of(id);
            let win = match k {
                Some(Kind::Console) => self.crec.map(|r| r.win),
                Some(Kind::Settings) => self.srec.map(|r| r.win),
                Some(Kind::Display) => self.drec.map(|r| r.win),
                None => self.numbers.iter().find(|n| n.0 == id).map(|n| rules::Win { rect: n.1.rect, ..rules::Win::default() }),
            }
            .unwrap_or_default();
            let on = rules::matching(&self.screens, &win.rect);
            let Some(c) = self.check.as_ref() else { return };
            let (shot, print) = (c.shots.get(&(id, r)), c.prints.get(&(id, r)).cloned().flatten());
            let pic = |p: Option<&Pic>| p.map(|p| json!({ "file": p.file, "size": [p.w, p.h], "scale": p.scale, "blank": p.blank }));
            let number = self.numbers.iter().find(|n| n.0 == id).map(|n| json!({ "number": n.1.number, "screen": n.1.screen, "wanted": [n.1.rect.x, n.1.rect.y, n.1.rect.width, n.1.rect.height] }));
            rows.push(json!({
                "round": match r { 1 => "windows", 2 => "numbers", _ => "the quit question" },
                "window": name(k),
                "title": self.title(id),
                "rect": { "x": win.rect.x, "y": win.rect.y, "width": win.rect.width, "height": win.rect.height },
                "screen": on.map(|s| json!({ "id": s.id, "name": s.name, "primary": s.primary,
                    "bounds": [s.bounds.x, s.bounds.y, s.bounds.width, s.bounds.height], "workArea": [s.work_area.x, s.work_area.y, s.work_area.width, s.work_area.height] })),
                "fullScreen": if k == Some(Kind::Display) { self.d_full } else { win.full_screen },
                "ownScreen": (k == Some(Kind::Display)).then_some(self.d_own),
                "maximized": win.maximized,
                "minimized": win.minimized,
                "drewAfter": k.and_then(|k| c.drew.get(&k)),
                "picture": pic(shot),
                "systemPicture": pic(print.as_ref()),
                "difference": shot.zip(print.as_ref()).and_then(|(a, b)| differ(a, b)),
                "number": number,
            }));
        }
        if let Some(c) = self.check.as_mut() {
            c.rows.extend(rows);
        }
    }

    /// windows.json; then quit (when `quit`) without asking
    fn check_finish(&mut self, how: &str, quit: bool) -> Task<Msg> {
        let screens = self.world(|w| w.displays());
        let opened: Vec<Value> = self.open_ids().into_iter().map(|(_, k, drawn)| json!({ "window": name(k), "drawn": drawn })).collect();
        let console = self.console.as_ref().map(|c| {
            let p = c.probe();
            json!({ "current": p.get("current"), "cards": p.get("cards").and_then(Value::as_array).map(|a| a.len()), "status": p.get("status"), "banner": p.get("banner") })
        });
        let Some(c) = self.check.as_mut() else { return Task::none() };
        if c.step != Step::Quit {
            c.go(Step::Done, Instant::now());
        }
        let mut drew: Vec<(String, f64)> = c.drew.iter().map(|(k, t)| (name(Some(*k)).to_string(), *t)).collect();
        drew.sort_by(|a, b| a.1.total_cmp(&b.1));
        let report = json!({
            "version": c.version,
            "how": how,
            "seconds": c.started.elapsed().as_secs_f64(),
            "quit": c.quit_how,
            "steps": c.steps,
            "drew": drew.into_iter().map(|(k, t)| json!({ "window": k, "after": t })).collect::<Vec<_>>(),
            "notes": c.notes,
            "screens": screens.iter().map(|r| json!({ "id": r.id, "number": r.number, "label": r.label, "primary": r.primary,
                "bounds": { "x": r.bounds.x, "y": r.bounds.y, "width": r.bounds.width, "height": r.bounds.height },
                "console": r.console, "display": r.display })).collect::<Vec<_>>(),
            "open": opened,
            "consoleState": console,
            "windows": c.rows,
            "journal": self.journal,
            "timeline": self.timeline,
            "graphics": crate::graphics::chosen().map(|g| g.line()),
            "displayWindow": self.way.name(),
            "keptFromKeyboard": self.platform.kept_from_keyboard(),
            "console": { "belongsOn": self.keeper.console() },
            "welcome": self.welcome.as_ref().map(|w| json!({ "up": w.is_up(), "kind": format!("{:?}", w.kind()), "page": format!("{:?}", w.page()), "closable": w.closable() })),
            "sonioxSteps": self.steps.as_ref().map(|w| json!({ "up": w.is_up(), "page": format!("{:?}", w.page()) })),
        });
        let text = serde_json::to_string_pretty(&report).unwrap_or_default();
        let _ = std::fs::write(c.folder.join("windows.json"), text);
        let line = format!("The window test wrote {} ({how}).", c.folder.join("windows.json").display());
        (self.log)(&line);
        if quit {
            if let Some(c) = self.check.as_mut() {
                c.go(Step::Done, Instant::now());
            }
            return self.update(Msg::Cmd(Cmd::Quit("the window test is over".into())));
        }
        Task::none()
    }
}

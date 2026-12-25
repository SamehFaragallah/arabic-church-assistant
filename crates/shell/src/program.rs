//! The program: one iced daemon with the console, Settings, the display and the screens' numbers (electron/main.js).
use crate::desk::{Cmd, Desk, lk};
use crate::live::{self, Spot};
use crate::platform::{AppAsk, Platform, Tray};
use crate::rules::{
    self, Act, Awake, DisplayWay, DisplayWin, Keeper, Kind, Leaving, NumberWin, QuitAct, QuitFlow, Rect, Screen, ScreenWatch, Settled, TrayItem, Watch,
    Win, World,
};
use crate::shown::{ConsolePreview, SettingsPreview, Shown};
use aca_client::{Client, Event};
use aca_console::Console;
use aca_settings::Settings;
use iced::futures::channel::mpsc;
use iced::keyboard::key::Named;
use iced::keyboard::{self, Key};
use iced::widget::{Space, button, column, container, mouse_area, row, stack, text};
use iced::window::{self, Id, Mode};
use iced::{Color, Element, Size, Subscription, Task, Theme};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod sound;

/// What `app` tells the windows (its own signals and the server's): bridged into the daemon.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// another copy was started: the console to the front
    SecondInstance,
    /// quit without asking (Ctrl+C, the quit route, Restart now)
    Quit(String),
    /// POST /api/app/display {action}
    OpenDisplay,
    CloseDisplay,
}

pub struct Options {
    /// the app's own server, as the windows reach it: http://127.0.0.1:<port>
    pub base: String,
    /// the app's folder (engine\ for "Open folder") and the data folder (pictures, local-storage.json, history …)
    pub root: PathBuf,
    pub data: PathBuf,
    pub version: String,
    /// the automatic part (aca-brain), given to the console
    pub brain: Box<dyn aca_console::Brain>,
    /// called once, after the windows have gone (app: Backend::stop)
    pub on_quit: Option<Box<dyn FnOnce() + Send>>,
    /// the same, for a Mac that shuts down or logs out: it waits for this, and the windows do not close first (`run`)
    on_end: Option<Arc<dyn Fn() + Send + Sync>>,
    /// the app's log (the day's log, 'app' lines); eprintln when None
    pub log: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    /// the PC goes to sleep: listening stops (app: server.listen_off_for_sleep)
    pub on_sleep: Option<Arc<dyn Fn() + Send + Sync>>,
    /// app's signals: a second copy, quitting asked, the display route
    pub commands: Option<std::sync::mpsc::Receiver<Command>>,
    /// the system (tests: a `platform::Fake`)
    pub platform: Option<Arc<dyn Platform>>,
    /// switches for tests: the display window never opens; no tray icon; no YouTube pictures; no event stream
    pub no_display: bool,
    pub no_tray: bool,
    pub offline: bool,
    pub no_events: bool,
    /// the self-check: pictures of the windows and what the system says of them into this folder, then quit
    pub window_test: Option<PathBuf>,
    /// how the display fills a screen of its own (None: `ACA_DISPLAY_WINDOW`, else full screen)
    pub display_way: Option<DisplayWay>,
}

impl Options {
    pub fn new(base: &str, root: PathBuf, data: PathBuf, brain: Box<dyn aca_console::Brain>) -> Options {
        Options {
            base: base.to_string(),
            root,
            data,
            version: String::new(),
            brain,
            on_quit: None,
            on_end: None,
            log: None,
            on_sleep: None,
            commands: None,
            platform: None,
            no_display: false,
            no_tray: false,
            offline: false,
            no_events: false,
            window_test: None,
            display_way: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Console(aca_console::Message),
    Settings(aca_settings::Message),
    Cmd(Cmd),
    Event(Event),
    Win(Id, window::Event),
    Opened(Kind, Id),
    NumberOpened(Id),
    Tick(Instant),
    Frame,
    Moved,
    /// the display's own full-screen button, and its keys: F11 (true), Esc (false)
    Full,
    DisplayKey(Id, bool),
    /// what the system says of a window, read back after placing or moving it
    Read(Id, Option<Win>),
    Mode(Id, Mode),
    Hwnd(Option<isize>),
    QuitBox(usize),
    Shot(Id, window::Screenshot),
    /// the self-check: a window's picture as the system has it (PrintWindow), and the step it was taken for
    Printed(Id, u8, Option<(u32, u32, Arc<Vec<u8>>)>),
    /// the self-check: something done on another thread (the verse asked for, the quit route)
    CheckNote(String),
    /// the display window was (true) or could not be kept from the keyboard
    Guarded(Id, bool, Option<isize>),
    /// the video's view made inside the display window, or the operator's line why not
    VideoOpened(Result<aca_video::Held, String>),
    /// YouTube's sign-in: its window is there; its page is being made in it, or why not
    SignInOpened(Id),
    SignInView(Result<aca_video::Held, String>),
    /// a sound out of a YouTube video: the same (program/sound.rs)
    SoundOpened(Id),
    SoundView(Result<aca_video::Held, String>),
    /// SEAM(welcome): the welcome or the tutorial over the console, the Soniox steps over Settings
    Welcome(aca_welcome::Message),
    Steps(aca_welcome::Message),
    Noop,
}

#[derive(Debug, Clone, Copy)]
pub struct Rec {
    pub id: Id,
    pub win: Win,
    pub drawn: bool,
}

pub struct App {
    pub(crate) client: Client,
    pub(crate) desk: Arc<Desk>,
    pub(crate) platform: Arc<dyn Platform>,
    pub(crate) log: Arc<dyn Fn(&str) + Send + Sync>,
    brain: Option<Box<dyn aca_console::Brain>>,
    images: PathBuf,
    pub console: Option<Console>,
    pub crec: Option<Rec>,
    pub settings: Option<Settings>,
    pub srec: Option<Rec>,
    /// YouTube's sign-in: its window, the page in it, and whether it signs in (else out)
    sign_in: Option<(Id, Option<aca_video::Held>, bool)>,
    sound: Option<sound::SoundWin>,
    spreview: SettingsPreview,
    settings_part: Option<(Instant, String)>,
    pub drec: Option<Rec>,
    pub d_own: bool,
    pub d_full: bool,
    pub display: Shown,
    /// reads the pictures that go on the screen aside (the display's and the preview's)
    read_picture: crate::shown::Reader,
    /// what of it the platform was told to draw at once (`draw_while_moving`)
    d_told: u64,
    cursor_until: Option<Instant>,
    pub numbers: Vec<(Id, NumberWin)>,
    /// the numbers that have drawn (the self-check waits for them: 21 Dec 2026, two visible runs pictured the main
    /// screen's number before it had drawn)
    pub numbers_drawn: Vec<Id>,
    /// the composed display's extra pixel, kept out of what it draws (logical pixels: top, right, bottom, left)
    display_pad: iced::Padding,
    numbers_until: Option<Instant>,
    pub screens: Vec<Screen>,
    watch: ScreenWatch,
    pub quit: QuitFlow,
    awake: Awake,
    leaving: Vec<(Id, Leaving)>,
    tray: Option<Box<dyn Tray>>,
    pub settings_json: Value,
    pub listening: bool,
    pub(crate) video: bool,
    pub booted: bool,
    boot_at: Instant,
    auto_open_at: Option<Instant>,
    pub(crate) focused: Option<Id>,
    pub(crate) no_display: bool,
    on_sleep: Option<Arc<dyn Fn() + Send + Sync>>,
    pub(crate) check: Option<crate::check::Check>,
    /// what was done, in short (tests read it)
    pub journal: Vec<String>,
    /// the journal with the seconds since the start, and the windows' focus (the self-check's windows.json)
    pub timeline: Vec<String>,
    started: Instant,
    /// how the display fills a screen of its own
    pub way: DisplayWay,
    /// the display is kept from the keyboard (`ACA_DISPLAY_KEYBOARD=allow` lets it take it as before: for comparing
    /// on real screens whether the taskbar needs the display to have been active once to go under it)
    keep_keys: bool,
    /// the console's own screen and the screens it was arranged for; a screen that drops out for a moment
    pub keeper: Keeper,
    /// a Mac: the console filled its screen's whole room while the screens were as they are
    console_fills: bool,
    /// until then a move of the console off this screen is Windows', still putting windows back after a change
    settling: Option<(Instant, i64)>,
    /// the smallest size the console's and Settings' windows were told (`least_sizes`)
    least: [Option<(Id, Size, f64)>; 2],
    /// the console's (`console_zoom`)
    zoom: f32,
    /// the display window has been shown (it is made hidden: shown once kept from the keyboard and placed)
    d_shown: bool,
    /// the display window has opened (iced made it): until then nothing is done to it (iced drops what is asked of a
    /// window it has not made yet; the self-check's run of 21 Dec 2026, 8 PM: the display auto-opened, Display options
    /// asked again before it had opened, the placing was dropped and the full screen landed on the main screen)
    d_opened: bool,
    /// what the acts did, in words, while a change of the screens is being followed (the app log)
    saying: Option<Vec<String>>,
    /// SEAM(video): the web view inside the display window while a video is up (dropping it destroys it), its making
    /// in flight, made again 800 ms after a crash or a failed load (main.js reloaded after 800 ms)
    pub video_view: Option<aca_video::Held>,
    video_opening: bool,
    video_again_at: Option<Instant>,
    /// when the view was made, whether it drew, whether it was made again for not drawing in 8 s (seen once in the
    /// video crate's runs: a first view whose page never began loading)
    video_made: Option<Instant>,
    pub video_drawn: bool,
    video_retried: bool,
    /// the video on the screen (its YouTube id), for the error a view that cannot be made reports
    video_id: String,
    /// the display's own handle (Windows), and when it is raised once more after being placed again
    pub d_hwnd: Option<isize>,
    raise_at: Option<Instant>,
    /// when the pictures that are no longer on the screen are let go of
    forget_at: Option<Instant>,
    /// the display has its frame (a window), and the rectangle it last had as a window (composed way)
    pub d_framed: bool,
    d_window_rect: Option<Rect>,
    /// it was asked for by hand (else it opened by itself), and when it was last made full screen or a window again
    d_asked: bool,
    full_at: Option<Instant>,
    /// the display live in the console's preview (`live.rs`)
    pub spot: Rc<Spot>,
    /// what the full-screen button over a video was told to say (none: not told yet; `Some(None)`: no button)
    pill: Option<Option<String>>,
    /// the keyboard back to the console after a kept display was activated (a click on the video), once a double-click
    /// could no longer be under way (the double-click time and 200 ms: the page must get its dblclick)
    handback_at: Option<Instant>,
    /// SEAM(welcome): the welcome (first start) or the tutorial over the console; the Soniox steps over Settings
    pub welcome: Option<aca_welcome::Welcome>,
    pub steps: Option<aca_welcome::Welcome>,
}

fn icon() -> Option<window::Icon> {
    // (read with the shell's own image crate: iced's from_file_data needs iced's "image" feature, which brings every
    // picture codec there is; 21 Dec 2026, the program takes only png, jpg, gif, webp and bmp)
    let png = image::load_from_memory_with_format(include_bytes!("../assets/icon.png"), image::ImageFormat::Png).ok()?.into_rgba8();
    let (w, h) = png.dimensions();
    window::icon::from_rgba(png.into_raw(), w, h).ok()
}

/// String(x || '')
fn id_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) if n.as_f64().is_some_and(|f| f != 0.0) => n.as_i64().map_or_else(|| n.to_string(), |i| i.to_string()),
        _ => String::new(),
    }
}

/// `ACA_VIDEO_MUTED=1`: the video's view without sound (a real-screen check with the sound off).
fn video_muted() -> bool {
    std::env::var("ACA_VIDEO_MUTED").is_ok_and(|v| v.trim() == "1")
}

/// A video's view that has not drawn by then is made again, once.
const VIDEO_DRAWS: Duration = Duration::from_secs(8);

/// tasks one after the other (a window placed before it goes full screen)
fn seq(tasks: Vec<Task<Msg>>) -> Task<Msg> {
    tasks.into_iter().fold(Task::none(), |acc, t| acc.chain(t))
}

/// a thread's answer as a message
pub(crate) fn off(f: impl FnOnce() -> Msg + Send + 'static) -> Task<Msg> {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    if std::thread::Builder::new()
        .name("aca-shell-call".into())
        .spawn(move || {
            let _ = tx.send(f());
        })
        .is_err()
    {
        return Task::none();
    }
    Task::perform(async move { rx.await.ok() }, |m| m.unwrap_or(Msg::Noop))
}

/// a std channel as a stream (a thread waits on it)
fn bridge<T: Send + 'static>(rx: std::sync::mpsc::Receiver<T>) -> mpsc::UnboundedReceiver<T> {
    let (tx, out) = mpsc::unbounded();
    let _ = std::thread::Builder::new().name("aca-shell-bridge".into()).spawn(move || {
        while let Ok(x) = rx.recv() {
            if tx.unbounded_send(x).is_err() {
                break;
            }
        }
    });
    out
}

impl App {
    /// The state and its first tasks (the event stream, app's commands, the tray, sleep notices).
    pub fn new(o: Options) -> (App, Task<Msg>) {
        let platform = o.platform.clone().unwrap_or_else(crate::platform::system);
        let log: Arc<dyn Fn(&str) + Send + Sync> = o.log.clone().unwrap_or_else(|| Arc::new(|m: &str| eprintln!("{m}")));
        let (tx, rx) = mpsc::unbounded();
        let desk = Arc::new(Desk::new(platform.clone(), tx.clone(), &o.base, &o.data, &o.root, o.offline, log.clone()));
        let client = Client::new(&o.base);
        let came = tx.clone();
        let read_picture = crate::shown::reader(move || {
            let _ = came.unbounded_send(Cmd::PreviewPicture);
        });
        let screens = screens(&*platform);
        let mut app = App {
            client: client.clone(),
            desk,
            platform: platform.clone(),
            log,
            brain: Some(o.brain),
            images: o.data.join("images"),
            console: None,
            crec: None,
            settings: None,
            srec: None,
            sign_in: None,
            sound: None,
            spreview: SettingsPreview::new(),
            settings_part: None,
            drec: None,
            d_own: false,
            d_full: false,
            display: Shown::new(Some(o.data.join("images"))).with_reader(read_picture.clone()),
            read_picture,
            d_told: 0,
            cursor_until: None,
            numbers: Vec::new(),
            numbers_until: None,
            numbers_drawn: Vec::new(),
            display_pad: iced::Padding::ZERO,
            watch: ScreenWatch::new(&screens),
            screens,
            quit: QuitFlow::default(),
            awake: Awake::default(),
            leaving: Vec::new(),
            tray: None,
            settings_json: Value::Null,
            listening: false,
            video: false,
            booted: false,
            boot_at: Instant::now(),
            auto_open_at: None,
            focused: None,
            no_display: o.no_display,
            on_sleep: o.on_sleep,
            check: o.window_test.clone().map(|f| crate::check::Check::new(f, o.version.clone())),
            journal: Vec::new(),
            timeline: Vec::new(),
            started: Instant::now(),
            way: o.display_way.unwrap_or_else(|| DisplayWay::from_env(std::env::var("ACA_DISPLAY_WINDOW").ok().as_deref())),
            keeper: Keeper::new(),
            console_fills: false,
            settling: None,
            least: [None, None],
            zoom: 1.0,
            keep_keys: !std::env::var("ACA_DISPLAY_KEYBOARD").is_ok_and(|v| v.trim().eq_ignore_ascii_case("allow")),
            d_shown: false,
            d_opened: false,
            saying: None,
            video_view: None,
            video_opening: false,
            video_again_at: None,
            video_made: None,
            video_drawn: false,
            video_retried: false,
            video_id: String::new(),
            welcome: None,
            steps: None,
            d_hwnd: None,
            raise_at: None,
            forget_at: None,
            d_framed: false,
            d_window_rect: None,
            d_asked: false,
            full_at: None,
            spot: Rc::default(),
            pill: None,
            handback_at: None,
        };
        (app.log)(&format!(
            "The display window: {} ({}){}. The screens: {}.",
            app.way.name(),
            if std::env::var_os("ACA_DISPLAY_WINDOW").is_some() && o.display_way.is_none() { "ACA_DISPLAY_WINDOW" } else { "the default" },
            if app.keep_keys { "" } else { "; it may take the keyboard (ACA_DISPLAY_KEYBOARD=allow)" },
            rules::describe(&app.screens)
        ));
        if video_muted() {
            (app.log)("Videos play without sound (ACA_VIDEO_MUTED=1).");
        }
        app.refresh();
        let mut tasks = vec![Task::run(rx, Msg::Cmd)];
        if let Some(c) = o.commands {
            tasks.push(Task::run(bridge(c), |c| {
                Msg::Cmd(match c {
                    Command::SecondInstance => Cmd::ShowConsole,
                    Command::Quit(why) => Cmd::Quit(why),
                    Command::OpenDisplay => Cmd::OpenDisplay,
                    Command::CloseDisplay => Cmd::CloseDisplay,
                })
            }));
        }
        if !o.no_events {
            tasks.push(Task::run(bridge(client.events()), Msg::Event));
        }
        // (the self-check makes no tray icon: it comes and goes in seconds)
        if !o.no_tray && o.window_test.is_none() {
            let t = tx.clone();
            let on: Arc<dyn Fn(TrayItem) + Send + Sync> = Arc::new(move |item| {
                let c = match item {
                    TrayItem::ShowConsole => Cmd::ShowConsole,
                    TrayItem::Display(open) => {
                        if open {
                            Cmd::CloseDisplay
                        } else {
                            Cmd::OpenDisplay
                        }
                    }
                    TrayItem::Listen(l) => Cmd::Listen(!l),
                    TrayItem::Quit => Cmd::Quit("the tray's Quit".into()),
                    TrayItem::Separator => return,
                };
                let _ = t.unbounded_send(c);
            });
            app.tray = platform.tray(rules::tray_menu(false, false), on);
        }
        let t = tx.clone();
        platform.on_kept(Arc::new(move |k| {
            let _ = t.unbounded_send(Cmd::Kept(k));
        }));
        let t = tx.clone();
        platform.on_sleep(Arc::new(move |s| {
            let _ = t.unbounded_send(Cmd::Sleep(s));
        }));
        let (t, end) = (tx.clone(), o.on_end.clone());
        platform.on_app(Arc::new(move |a| {
            let _ = t.unbounded_send(match a {
                AppAsk::Quit => Cmd::CloseAsked,
                AppAsk::Show => Cmd::ShowConsole,
                AppAsk::Settings => Cmd::OpenSettings(String::new()),
                AppAsk::Ending => {
                    if let Some(f) = &end {
                        f();
                    }
                    return;
                }
            });
        }));
        // the screens read every 1.5 s on a thread of its own, a message only when they changed (no wake-ups at rest)
        if let Some(mut last) = platform.screens_mark() {
            // (a Mac: only a mark of them is read here; themselves on the interface thread, as AppKit wants. Three times
            // after a change: AppKit has them a moment later)
            let p = platform.clone();
            let _ = std::thread::Builder::new().name("aca-screens".into()).spawn(move || {
                let mut again = 0;
                while !tx.is_closed() {
                    std::thread::sleep(Duration::from_millis(1500));
                    let now = p.screens_mark().unwrap_or_default();
                    if now != last {
                        (last, again) = (now, 3);
                    }
                    if again > 0 {
                        again -= 1;
                        let _ = tx.unbounded_send(Cmd::LookAtScreens);
                    }
                }
            });
        } else {
            let (p, mut last) = (platform.clone(), app.screens.clone());
            // (Windows' own word, WM_DISPLAYCHANGE, wakes it at once: the journal then has the change's real time)
            let (wake, woken) = std::sync::mpsc::channel::<String>();
            let said = platform.screen_messages(Arc::new(move |m| {
                let _ = wake.send(m);
            }));
            let every = Duration::from_millis(if test_screens().is_some() { 3 } else { 1500 });
            let _ = std::thread::Builder::new().name("aca-screens".into()).spawn(move || {
                while !tx.is_closed() {
                    match woken.recv_timeout(every) {
                        Ok(m) => {
                            let _ = tx.unbounded_send(Cmd::ScreenMessage(m));
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                            if said {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(1500));
                        }
                    }
                    let now = self::screens(&*p);
                    if !now.is_empty() && now != last {
                        last = now.clone();
                        let _ = tx.unbounded_send(Cmd::Screens(now));
                    }
                }
            });
        }
        (app, Task::batch(tasks))
    }

    /// what the console and Settings call (their `Shell`)
    pub fn desk(&self) -> Arc<Desk> {
        self.desk.clone()
    }
    fn note(&mut self, m: &str) {
        (self.log)(m);
        self.jot(format!("note {m}"));
    }
    /// into the journal (and the self-check's timeline, with the seconds since the start)
    pub(crate) fn jot(&mut self, m: String) {
        self.tl(&m);
        self.journal.push(m);
    }
    /// into the self-check's timeline only
    fn tl(&mut self, m: &str) {
        if self.check.is_some() {
            let t = self.started.elapsed().as_secs_f64();
            self.timeline.push(format!("{t:.2} s: {m}"));
        }
    }

    fn setting(&self, k: &str) -> String {
        id_text(self.settings_json.get(k))
    }
    pub fn world<R>(&self, f: impl FnOnce(&World) -> R) -> R {
        let (did, cid) = (self.setting("displayId"), self.setting("consoleDisplayId"));
        let w = World {
            screens: &self.screens,
            console: self.crec.map(|r| r.win),
            display: self.drec.filter(|_| self.d_opened).map(|r| DisplayWin { win: Win { full_screen: self.d_full, ..r.win }, own: self.d_own }),
            display_id: &did,
            console_display_id: &cid,
            video: self.video,
        };
        f(&w)
    }
    /// what the other threads read: the screens' list, the display open
    fn refresh(&self) {
        let rows = self.world(|w| w.displays());
        let mut s = lk(&self.desk.snap);
        s.rows = rows;
        s.display_open = self.drec.is_some();
        s.display_full = self.d_full;
    }
    fn rec(&mut self, k: Kind) -> Option<&mut Rec> {
        match k {
            Kind::Console => self.crec.as_mut(),
            Kind::Settings => self.srec.as_mut(),
            Kind::Display => self.drec.as_mut(),
        }
    }
    pub fn kind_of(&self, id: Id) -> Option<Kind> {
        [(self.crec, Kind::Console), (self.srec, Kind::Settings), (self.drec, Kind::Display)]
            .into_iter()
            .find(|(r, _)| r.is_some_and(|r| r.id == id))
            .map(|x| x.1)
    }

    // ------------------------------------------------------------------ acts
    fn place(&self, id: Id, r: Rect) -> Task<Msg> {
        let p = self.platform.clone();
        window::run(id, move |w| {
            let h = w.window_handle().ok().map(|h| h.as_raw())?;
            p.place(h, r);
            p.window(h)
        })
        .map(move |win| Msg::Read(id, win))
    }
    fn read(&self, id: Id) -> Task<Msg> {
        let p = self.platform.clone();
        window::run(id, move |w| w.window_handle().ok().and_then(|h| p.window(h.as_raw()))).map(move |win| Msg::Read(id, win))
    }
    /// What the rules said, done in order.
    pub fn acts(&mut self, acts: Vec<Act>) -> Task<Msg> {
        let mut tasks = Vec::new();
        let composed = self.way == DisplayWay::Composed;
        let mut acts = acts.into_iter().peekable();
        while let Some(a) = acts.next() {
            self.jot(format!("{a:?}"));
            if let Some(w) = self.saying.as_mut() {
                w.push(a.to_string());
            }
            match a {
                // composed: the display goes straight to its composed rectangle, never exactly the screen's for a moment
                Act::Bounds(Kind::Display, r) if composed && acts.peek() == Some(&Act::FullScreen(Kind::Display, true)) => {
                    if let Some(rec) = self.drec.as_mut() {
                        rec.win.rect = r;
                    }
                }
                Act::FullScreen(Kind::Display, on) if composed => tasks.push(self.compose(on)),
                Act::LeaveFullScreen(Kind::Display, then) if composed => {
                    // (to another screen, or its own in another size: straight there, never a framed window in between)
                    if !then.contains(&Act::FullScreen(Kind::Display, true)) {
                        tasks.push(self.compose(false));
                    }
                    tasks.push(self.acts(then));
                }
                Act::Bounds(k, r) => {
                    if let Some(rec) = self.rec(k) {
                        rec.win.rect = r;
                        let id = rec.id;
                        tasks.push(self.place(id, r));
                    }
                }
                Act::FullScreen(k, on) => {
                    if let Some(rec) = self.rec(k) {
                        let id = rec.id;
                        rec.win.full_screen = on;
                        tasks.push(window::set_mode(id, if on { Mode::Fullscreen } else { Mode::Windowed }));
                        if k == Kind::Display {
                            self.d_full = on;
                            // (iced shows a window it makes full screen)
                            self.d_shown |= on;
                            tasks.push(self.notify());
                        }
                    }
                }
                Act::LeaveFullScreen(k, then) => {
                    if let Some(rec) = self.rec(k) {
                        let id = rec.id;
                        rec.win.full_screen = false;
                        if k == Kind::Display {
                            self.d_full = false;
                        }
                        self.leaving.push((id, Leaving::new(k, then, Instant::now())));
                        tasks.push(window::set_mode(id, Mode::Windowed));
                    }
                }
                // (a Mac's own way goes to and fro between two sizes it remembers, and did nothing for a window as large as its
                // screen already: the window is given its screen's whole room, 24 Dec 2026)
                Act::Maximize(k, on) if self.platform.name() == "darwin" => {
                    let Some(r) = self.rec(k).map(|r| r.win.rect) else { continue };
                    let room = rules::matching(&self.screens, &r).map(|s| s.work_area).filter(|_| on);
                    if let Some(rec) = self.rec(k) {
                        rec.win.maximized = on;
                        if let Some(room) = room {
                            rec.win.rect = room;
                            let id = rec.id;
                            tasks.push(self.place(id, room));
                        }
                    }
                }
                Act::Maximize(k, on) => {
                    if let Some(rec) = self.rec(k) {
                        rec.win.maximized = on;
                        tasks.push(window::maximize(rec.id, on));
                    }
                }
                Act::Restore(k) => {
                    if let Some(rec) = self.rec(k) {
                        rec.win.minimized = false;
                        tasks.push(window::minimize(rec.id, false));
                    }
                }
                Act::Focus(k) => {
                    if let Some(id) = self.rec(k).map(|r| r.id) {
                        tasks.push(self.bring_forward(id));
                    }
                }
                Act::ShowInactive(k) => {
                    if let Some(rec) = self.rec(k).filter(|r| r.win.minimized) {
                        rec.win.minimized = false;
                        tasks.push(window::minimize(rec.id, false));
                    }
                }
                Act::RemakeDisplay => tasks.push(self.remake_display()),
                Act::PlaceDisplay => {
                    let more = self.world(|w| w.place_display());
                    tasks.push(self.acts(more));
                }
            }
        }
        self.refresh();
        seq(tasks)
    }

    /// The composed display (`ACA_DISPLAY_WINDOW=composed`): its screen filled without winit's full screen, at the
    /// composed rectangle (a pixel past a free side: `rules::composed_rect`), marked full screen for the taskbar; or
    /// that mark taken off (the window stays where it is).
    fn compose(&mut self, on: bool) -> Task<Msg> {
        let Some(rec) = self.drec else { return Task::none() };
        let (id, p) = (rec.id, self.platform.clone());
        self.d_full = on;
        if let Some(r) = self.drec.as_mut() {
            r.win.full_screen = on;
        }
        let told = self.notify();
        let Some(screen) = rules::matching(&self.screens, &rec.win.rect).cloned() else { return told };
        if !on {
            // a real window, as the old display's double-click made it (main.js setFullScreen(false)): its frame back,
            // the rectangle it had as a window on this screen (else 60 % of the screen, centred), not marked, free to
            // take the keyboard like any window
            self.display_pad = iced::Padding::ZERO;
            let wa = screen.work_area;
            let r = self.d_window_rect.filter(|r| rules::matching(&self.screens, r).is_some_and(|s| s.id == screen.id)).unwrap_or_else(|| {
                let (w, h) = (rules::js_round(wa.width as f64 * 0.6), rules::js_round(wa.height as f64 * 0.6));
                Rect::new(wa.x + (wa.width - w) / 2, wa.y + (wa.height - h) / 2, w, h)
            });
            let frame = if self.d_framed { Task::none() } else { window::toggle_decorations(id) };
            self.d_framed = true;
            if let Some(d) = self.drec.as_mut() {
                d.win.rect = r;
            }
            self.jot(format!("windowed {r:?}"));
            let place = window::run(id, move |w| {
                let h = w.window_handle().ok().map(|h| h.as_raw())?;
                p.mark_full_screen(h, false, false);
                p.keep_from_keyboard(h, false);
                p.place(h, r);
                p.window(h)
            })
            .map(move |win| Msg::Read(id, win));
            return seq(vec![frame, place, told]);
        }
        // full screen again: the frame off (the window's rectangle kept for the next time), composed, marked, kept from
        // the keyboard when it fills a screen of its own
        let frame = if self.d_framed {
            // (not the rectangle of a maximized or a minimized window: it comes back as the window it was)
            if rec.win.rect.width != 0 && !rec.win.maximized && !rec.win.minimized {
                self.d_window_rect = Some(rec.win.rect);
            }
            window::toggle_decorations(id)
        } else {
            Task::none()
        };
        self.d_framed = false;
        let (keep, own) = (self.keep_keys && self.d_own, self.d_own);
        // (on a Mac exactly the screen: nothing there takes a window for a full-screen program)
        let r = if self.platform.name() == "darwin" { screen.bounds } else { rules::composed_rect(&screen, &self.screens) };
        // (the pixel past the screen's edge shows nowhere: the picture is laid out on the screen's own rectangle)
        let (b, d) = (screen.bounds, if screen.scale > 0.0 { screen.scale as f32 } else { 1.0 });
        self.display_pad = iced::Padding {
            top: (b.y - r.y).max(0) as f32 / d,
            left: (b.x - r.x).max(0) as f32 / d,
            bottom: ((r.y + r.height) - (b.y + b.height)).max(0) as f32 / d,
            right: ((r.x + r.width) - (b.x + b.width)).max(0) as f32 / d,
        };
        if let Some(d) = self.drec.as_mut() {
            d.win.rect = r;
        }
        self.jot(format!("composed {r:?}"));
        let place = window::run(id, move |w| {
            let h = w.window_handle().ok().map(|h| h.as_raw())?;
            p.place(h, r);
            p.mark_full_screen(h, true, own);
            p.keep_from_keyboard(h, keep);
            p.window(h)
        })
        .map(move |win| Msg::Read(id, win));
        // (full screen on a screen of its own: the keyboard back to the console, as after a click on the video; over the
        // console on the only screen: in front of it, with the keyboard, so that Esc is heard)
        let front = match self.crec {
            Some(c) if keep => self.bring_forward(c.id),
            _ if !self.d_own => self.bring_forward(id),
            _ => Task::none(),
        };
        seq(vec![frame, place, told, front])
    }

    /// The display fills its screen, title bar and taskbar gone, or is a window again (`on`: none for the other of the
    /// two). `how`: what asked for it, for the log.
    fn full_screen(&mut self, on: Option<bool>, how: &str) -> Task<Msg> {
        let Some(r) = self.drec.filter(|_| self.d_opened) else { return Task::none() };
        let on = on.unwrap_or(!self.d_full);
        if on == self.d_full {
            return Task::none();
        }
        self.full_at = Some(Instant::now());
        // (an ordinary window first)
        let plain = if r.win.maximized {
            window::maximize(r.id, false)
        } else if r.win.minimized {
            window::minimize(r.id, false)
        } else {
            Task::none()
        };
        let t = self.acts(vec![Act::FullScreen(Kind::Display, on)]);
        let r = self.drec.map(|r| r.win.rect).unwrap_or_default();
        (self.log)(&if on {
            format!("The display is full screen ({how}).")
        } else {
            format!("The display left full screen ({how}): a window at {},{} {}×{}.", r.x, r.y, r.width, r.height)
        });
        seq(vec![plain, t])
    }
    /// The display has a button for it: not where it fills a projector (the church would see it when the mouse strays there).
    fn full_button(&self) -> bool {
        !(self.d_full && self.d_own)
    }
    fn full_words(&self) -> String {
        aca_ui::i18n::t(if self.d_full { "Leave full screen" } else { "Full screen" })
    }
    /// A video's page lies over the display and its button: the page draws the same one (crates/video, `acaFull`).
    fn tell_video_page(&mut self) {
        let Some(v) = self.video_view.as_ref().filter(|_| self.video_drawn) else { return };
        let words = self.full_button().then(|| self.full_words());
        if self.pill.as_ref() != Some(&words) {
            let js = format!("window.acaFull && window.acaFull({}, {})", json!(words), self.d_full);
            v.with(|v| v.eval(&js, |_| {}));
            self.pill = Some(words);
        }
    }
    /// The display live in the console's preview while a video plays there (`live.rs`): the two windows joined once the
    /// video's view has drawn; parted when it is gone, the display is minimized or the welcome is over the console.
    fn live_follow(&mut self) {
        let up = self.video && self.video_drawn && self.drec.is_some_and(|r| !r.win.minimized) && self.welcome.as_ref().is_none_or(|w| !w.is_up());
        let console = lk(&self.desk.snap).console_hwnd;
        let pair = self.d_hwnd.filter(|_| up).zip(console);
        if pair != self.spot.pair() {
            let mirror = pair.and_then(|(d, c)| self.platform.mirror(d, c));
            if pair.is_some() {
                (self.log)(if mirror.is_some() { "The preview shows the display live." } else { "The preview keeps the video's picture: the system gave no live one." });
            }
            self.spot.set(pair, mirror);
        }
        if let (Some(_), Some(c), Some(d)) = (pair, self.crec, self.drec) {
            let dip = rules::matching(&self.screens, &c.win.rect).map_or(1.0, |s| if s.dip > 0.0 { s.dip } else { 1.0 });
            self.spot.measures(dip as f32 * self.zoom, d.win.inside);
        }
    }

    // ------------------------------------------------------------------ the console
    fn open_console(&mut self) -> Task<Msg> {
        self.booted = true;
        if self.crec.is_some() {
            return Task::none();
        }
        let rect = self.world(|w| w.console_start()).unwrap_or_default();
        // the console belongs on this screen (rules::Keeper: a screen that drops out for a moment changes nothing)
        let (on, screens) = (rules::matching(&self.screens, &rect).map(|s| s.id), self.screens.clone());
        self.keeper.made(on, &screens);
        let (id, open) = window::open(window::Settings {
            size: Size::new(rules::CONSOLE_MAX.0 as f32, rules::CONSOLE_MAX.1 as f32),
            min_size: Some(smallest(rules::matching(&screens, &rect), rules::CONSOLE_MIN)),
            icon: icon(),
            exit_on_close_request: false,
            ..window::Settings::default()
        });
        self.crec = Some(Rec { id, win: Win { rect, ..Win::default() }, drawn: false });
        let brain = self.brain.take().unwrap_or_else(|| Box::new(aca_console::NoBrain));
        let mut c = Console::new(self.client.clone(), self.desk.clone(), brain);
        let d = self.desk.clone();
        let thumbs: Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync> = Arc::new(move |id: &str| aca_console::Shell::video_thumb(&*d, id));
        let tx = self.desk.tx.clone();
        let preview = ConsolePreview::new(Some(self.images.clone()), self.spot.clone(), Some(self.read_picture.clone())).with_thumbs(thumbs, move || {
            let _ = tx.unbounded_send(Cmd::PreviewPicture);
        });
        c.set_preview(Box::new(preview));
        let start = c.start().map(Msg::Console);
        self.console = Some(c);
        self.jot("open console".into());
        if self.settings_json.get("displayAutoOpen").and_then(Value::as_bool) == Some(true) {
            self.auto_open_at = Some(Instant::now() + rules::AUTO_OPEN_AFTER);
        }
        self.refresh();
        let mut tasks = vec![open.map(|id| Msg::Opened(Kind::Console, id)), start];
        // the first start: the welcome, until it was read to the end (app.js: settings.welcomeSeen === false)
        if aca_welcome::owed(&self.settings_json) {
            let (mut w, t) = aca_welcome::Welcome::first(self.client.clone(), self.desk.clone());
            w.in_window(id);
            self.welcome = Some(w);
            self.jot("welcome up".into());
            tasks.push(t.map(Msg::Welcome));
        }
        Task::batch(tasks)
    }
    fn to_console(&mut self, m: aca_console::Message) -> Task<Msg> {
        let Some(c) = self.console.as_mut() else { return Task::none() };
        let t = c.update(m).map(Msg::Console);
        // (the picture on the screen as it is moved: at once, not when the server says it: 24 Dec 2026)
        if let Some(f) = c.take_framing() {
            self.display.framing(&f, Instant::now());
        }
        t
    }
    /// notify(): the console and the tray told whether the display is open
    fn notify(&mut self) -> Task<Msg> {
        let open = self.drec.is_some();
        self.refresh();
        if let Some(t) = &self.tray {
            t.set(rules::tray_menu(open, self.listening));
        }
        self.to_console(aca_console::Message::DisplayState(open))
    }

    // ------------------------------------------------------------------ the display
    fn open_display(&mut self) -> Task<Msg> {
        if self.no_display {
            return Task::none();
        }
        // (asked again while it is being made: it is placed and shown when it opens)
        if self.drec.is_some() && !self.d_opened {
            return Task::none();
        }
        if let Some(acts) = self.world(|w| w.reopen_display()) {
            return self.acts(acts);
        }
        let (own, note) = self.world(|w| w.open_display_spec());
        // made hidden: shown once it is kept from the keyboard and placed (`opened`)
        let (id, open) =
            window::open(window::Settings { size: Size::new(960.0, 540.0), decorations: !own, icon: icon(), visible: false, ..window::Settings::default() });
        self.drec = Some(Rec { id, win: Win::default(), drawn: false });
        (self.d_shown, self.d_opened) = (false, false);
        (self.d_framed, self.d_window_rect) = (!own, None);
        self.d_own = own;
        self.d_full = false;
        self.note(note);
        let n = self.notify();
        Task::batch([open.map(|id| Msg::Opened(Kind::Display, id)), n])
    }
    fn close_display(&mut self) -> Task<Msg> {
        match self.drec {
            Some(r) => window::close(r.id),
            None => Task::none(),
        }
    }
    fn remake_display(&mut self) -> Task<Msg> {
        let Some(old) = self.drec.take() else { return Task::none() };
        self.platform.display_gone();
        (self.d_full, self.d_opened) = (false, false);
        // (the video's view goes with the old window, now, while that window is still there)
        self.video_drop();
        let reopen = self.open_display();
        Task::batch([window::close(old.id), reopen])
    }

    // ------------------------------------------------------------------ Settings
    fn open_settings(&mut self, part: String) -> Task<Msg> {
        // Settings opens once: pressed again, the window already open comes to the front (1 Dec 2026)
        if let Some(r) = self.srec {
            let mut t = vec![window::minimize(r.id, false), self.bring_forward(r.id)];
            if !part.is_empty() {
                t.push(self.to_settings(aca_settings::Message::GoTo(part)));
            }
            return Task::batch(t);
        }
        let least = self.world(|w| smallest(w.console_screen(), rules::SETTINGS_MIN));
        let (id, open) = window::open(window::Settings {
            size: Size::new(rules::SETTINGS_SIZE.0, rules::SETTINGS_SIZE.1),
            min_size: Some(least),
            icon: icon(),
            ..window::Settings::default()
        });
        let (s, boot) = Settings::new(self.client.clone(), self.desk.clone());
        self.settings = Some(s);
        self.srec = Some(Rec { id, win: Win::default(), drawn: false });
        self.spreview = SettingsPreview::new();
        if let Some(s) = &self.settings {
            self.spreview.follow(s.values(), s.replays(), Instant::now());
        }
        if !part.is_empty() {
            // (after its first loads, as the page scrolled to its #part once loaded)
            self.settings_part = Some((Instant::now() + Duration::from_millis(700), part));
        }
        self.jot("open settings".into());
        Task::batch([open.map(|id| Msg::Opened(Kind::Settings, id)), boot.map(Msg::Settings)])
    }
    /// YouTube's own sign-in in a window of its own (22 Dec 2026: YouTube asked the user's computer to "sign in to
    /// confirm you're not a bot" before it played anything). It is Google's page in the display's browser profile: the
    /// person signs in there, the program sees nothing of it, and the window closes by itself once YouTube comes up.
    fn open_sign_in(&mut self, sign_in: bool) -> Task<Msg> {
        if let Some((id, ..)) = &self.sign_in {
            let id = *id;
            return Task::batch([window::minimize(id, false), self.bring_forward(id)]);
        }
        let least = self.world(|w| smallest(w.console_screen(), rules::SIGN_IN_MIN));
        let (id, open) = window::open(window::Settings {
            size: Size::new(rules::SIGN_IN_SIZE.0 as f32, rules::SIGN_IN_SIZE.1 as f32),
            min_size: Some(least),
            icon: icon(),
            ..window::Settings::default()
        });
        self.sign_in = Some((id, None, sign_in));
        self.platform.edit_menu(true);
        self.note(if sign_in { "YouTube's sign-in was opened." } else { "YouTube: signing out on this computer." });
        open.map(Msg::SignInOpened)
    }
    fn sign_in_opened(&mut self, id: Id) -> Task<Msg> {
        let Some((_, _, sign_in)) = self.sign_in.as_ref().filter(|s| s.0 == id) else { return Task::none() };
        let mut o = if *sign_in { aca_video::VideoOptions::sign_in(&self.desk.data) } else { aca_video::VideoOptions::sign_out(&self.desk.data) };
        o.offline = self.desk.offline;
        let tx = self.desk.tx.clone();
        let view = window::run(id, move |w| {
            aca_video::open(w, o, move |e| {
                let _ = tx.unbounded_send(Cmd::SignIn(e));
            })
            .map_err(|e| e.to_string())
        })
        .map(Msg::SignInView);
        // in the middle of the console's screen, never larger than it
        match self.world(|w| w.console_screen().map(|s| rules::middle(s, rules::SIGN_IN_SIZE))) {
            Some(r) => seq(vec![self.place(id, r), view]),
            None => view,
        }
    }
    fn sign_in_view(&mut self, r: Result<aca_video::Held, String>) -> Task<Msg> {
        match (r, self.sign_in.as_mut()) {
            (Ok(h), Some(s)) => {
                s.1 = Some(h);
                Task::none()
            }
            (Ok(_), None) => Task::none(),
            (Err(line), _) => self.sign_in_failed(&line),
        }
    }
    fn sign_in_failed(&mut self, line: &str) -> Task<Msg> {
        self.note(&format!("YouTube's sign-in could not be shown: {line}"));
        self.sign_in.as_ref().map_or(Task::none(), |s| window::close(s.0))
    }
    fn sign_in_event(&mut self, e: aca_video::VideoEvent) -> Task<Msg> {
        match e {
            aca_video::VideoEvent::SignedIn => {
                let Some((id, _, sign_in)) = &self.sign_in else { return Task::none() };
                let (id, sign_in) = (*id, *sign_in);
                self.note(if sign_in { "YouTube: signed in on this computer." } else { "YouTube: signed out on this computer." });
                window::close(id)
            }
            aca_video::VideoEvent::Failed(e) => self.sign_in_failed(&e.to_string()),
            aca_video::VideoEvent::Crashed(m) => self.sign_in_failed(&m),
            aca_video::VideoEvent::Note(m) => {
                self.note(&format!("YouTube's sign-in: {m}."));
                Task::none()
            }
            _ => Task::none(),
        }
    }
    /// The sign-in's window has gone (signed in, or closed by hand): a video that waited for it is asked for again.
    fn sign_in_closed(&mut self) {
        self.sign_in = None;
        self.platform.edit_menu(self.sound.is_some());
        self.sound_again();
        if self.video && !self.quit.quitting {
            self.video_drop();
            self.video_again_at = Some(Instant::now() + Duration::from_millis(400));
        }
    }

    fn to_settings(&mut self, m: aca_settings::Message) -> Task<Msg> {
        let Some(s) = self.settings.as_mut() else { return Task::none() };
        let t = s.update(m).map(Msg::Settings);
        self.spreview.follow(s.values(), s.replays(), Instant::now());
        t
    }

    // ------------------------------------------------------------------ the screens' numbers
    fn screen_numbers(&mut self) -> Task<Msg> {
        self.numbers_drawn.clear();
        let mut t: Vec<Task<Msg>> = self.numbers.drain(..).map(|(id, _)| window::close(id)).collect();
        for n in self.world(|w| w.screen_numbers()) {
            let (id, open) = window::open(window::Settings {
                size: Size::new(rules::NUMBER_SIZE as f32, rules::NUMBER_SIZE as f32),
                decorations: false,
                transparent: true,
                resizable: false,
                // (shown once kept from the keyboard: main.js made them focusable: false and showed them inactive)
                visible: false,
                level: window::Level::AlwaysOnTop,
                #[cfg(windows)]
                platform_specific: window::settings::PlatformSpecific { skip_taskbar: true, ..Default::default() },
                ..window::Settings::default()
            });
            self.jot(format!("number {} at {:?}", n.number, n.rect));
            self.numbers.push((id, n));
            t.push(open.map(Msg::NumberOpened));
        }
        self.numbers_until = Some(Instant::now() + rules::NUMBERS_FOR);
        Task::batch(t)
    }

    // ------------------------------------------------------------------ quitting
    fn quit_act(&mut self, a: QuitAct) -> Task<Msg> {
        match a {
            QuitAct::Nothing => Task::none(),
            QuitAct::AskConsole(l) => {
                self.jot(format!("ask console {l}"));
                let t = self.to_console(aca_console::Message::AskQuit(l));
                // (the console's question is up as soon as it has the message: vf:quit-ack)
                if self.console.is_some() {
                    self.quit.ack();
                }
                t
            }
            QuitAct::NativeBox(l) => {
                self.jot(format!("native box {l}"));
                let (p, owner) = (self.platform.clone(), lk(&self.desk.snap).console_hwnd);
                off(move || Msg::QuitBox(p.ask_quit(owner, &rules::native_box(l))))
            }
            QuitAct::Close => self.quit_all(),
        }
    }
    fn quit_all(&mut self) -> Task<Msg> {
        self.quit.quit_now();
        self.video_drop();
        self.jot("quit".into());
        self.tray = None;
        if self.awake.speech(false).is_some() {
            self.platform.keep_awake(false);
        }
        let mut ids: Vec<Id> = [self.crec, self.srec, self.drec].iter().flatten().map(|r| r.id).chain(self.numbers.iter().map(|n| n.0)).collect();
        ids.extend(self.sign_in.take().map(|s| s.0));
        ids.extend(self.sound.take().map(|s| s.id));
        let mut t: Vec<Task<Msg>> = ids.into_iter().map(window::close).collect();
        t.push(iced::exit());
        Task::batch(t)
    }

    // ------------------------------------------------------------------ update
    pub fn update(&mut self, m: Msg) -> Task<Msg> {
        let t = self.step(m);
        self.live_follow();
        self.tell_video_page();
        // (something new on the display, or a change under way: drawn also while the mouse is moving in the console)
        let new = self.display.version();
        if self.drec.is_some() && (new != self.d_told || self.display.moving(Instant::now())) {
            self.d_told = new;
            self.platform.draw_while_moving(Duration::from_millis(600));
        }
        t
    }
    fn step(&mut self, m: Msg) -> Task<Msg> {
        let now = Instant::now();
        match m {
            Msg::Noop | Msg::Frame => Task::none(),
            Msg::Console(m) => {
                // keys reach every window's listeners: the console's shortcuts only while it has the focus
                // (and while the display has it, as when it fills the only screen: they do there what they do here, but for
                // its own two)
                let key = matches!(m, aca_console::Message::Key(..) | aca_console::Message::Modifiers(_));
                let on_display = self.focused.is_some() && self.focused == self.drec.map(|r| r.id);
                let its_own = on_display && matches!(m, aca_console::Message::Key(Key::Named(Named::Escape | Named::F11), ..));
                if its_own || (key && self.focused.is_some() && !on_display && self.focused != self.crec.map(|r| r.id)) {
                    return Task::none();
                }
                // (nothing behind the welcome works, but the console's own Quit? does)
                if key && self.welcome.as_ref().is_some_and(|w| w.is_up()) && !self.quit.asking() {
                    return Task::none();
                }
                self.to_console(m)
            }
            Msg::Settings(m) => self.to_settings(m),
            Msg::Cmd(c) => self.command(c),
            Msg::Event(e) => self.event(e, now),
            Msg::Opened(k, id) => self.opened(k, id),
            Msg::SignInOpened(id) => self.sign_in_opened(id),
            Msg::SignInView(r) => self.sign_in_view(r),
            Msg::SoundOpened(id) => self.sound_opened(id),
            Msg::SoundView(r) => self.sound_view(r),
            Msg::NumberOpened(id) => {
                let Some((_, n)) = self.numbers.iter().find(|n| n.0 == id).cloned() else { return Task::none() };
                let p = self.platform.clone();
                let keep = window::run(id, move |w| {
                    w.window_handle().ok().is_some_and(|h| {
                        p.over_all(h.as_raw());
                        p.keep_from_keyboard(h.as_raw(), true)
                    })
                });
                // (where a window cannot be kept from it, the console is given the keyboard back, as before)
                let refocus = match self.crec {
                    Some(r) if self.platform.name() != "win32" => self.bring_forward(r.id),
                    _ => Task::none(),
                };
                // (shown, then asked to draw: a number that had not drawn was pictured blank on the 150 % screen)
                let p = self.platform.clone();
                let draw = window::run(id, move |w| {
                    if let Ok(h) = w.window_handle() {
                        p.redraw(h.as_raw());
                    }
                });
                // (the pointer passes through it only once it has drawn: see RedrawRequested)
                seq(vec![keep.map(|_| Msg::Noop), self.place(id, n.rect), window::set_mode(id, Mode::Windowed), draw.map(|_| Msg::Noop), refocus])
            }
            Msg::Win(id, e) => self.window_event(id, e, now),
            Msg::Tick(now) => self.tick(now),
            Msg::Moved => {
                self.cursor_until = Some(now + Duration::from_secs(2));
                Task::none()
            }
            Msg::Full => self.full_screen(None, "its button"),
            Msg::DisplayKey(id, toggle) => match self.drec {
                Some(r) if r.id == id && toggle => self.full_screen(None, "F11"),
                Some(r) if r.id == id => self.full_screen(Some(false), "Esc"),
                _ => Task::none(),
            },
            Msg::Read(id, Some(w)) => {
                let (full, k) = (self.d_full, self.kind_of(id));
                // (a Mac's own full screen, its green button's; the display has only ours)
                let mac = self.platform.name() == "darwin";
                if let Some(rec) = k.and_then(|k| self.rec(k)) {
                    rec.win = Win { full_screen: if k == Some(Kind::Display) { full } else if mac { w.full_screen } else { rec.win.full_screen }, ..w };
                }
                if k == Some(Kind::Console) {
                    // (what the Mac makes of the window while its screens change is not what a person made of it)
                    if mac && self.watch.due().is_none() && rules::screens_key(&screens(&*self.platform)) == rules::screens_key(&self.screens) {
                        self.console_fills = rules::matching(&self.screens, &w.rect).is_some_and(|s| rules::fills(&w.rect, &s.work_area));
                    }
                    let back = self.console_moved(w);
                    self.console_zoom(w);
                    if let Some(acts) = back {
                        return self.acts(acts);
                    }
                }
                self.refresh();
                if k == Some(Kind::Display) && self.d_framed && !full {
                    if w.maximized {
                        // (dragged to the top of the screen, or Win and the up arrow: what its maximize button does)
                        return self.full_screen(Some(true), "maximized");
                    }
                    if !w.minimized {
                        self.d_window_rect = Some(w.rect);
                    }
                }
                self.least_sizes()
            }
            Msg::VideoOpened(r) => self.video_opened(r, now),
            Msg::Welcome(m) => {
                let Some(w) = self.welcome.as_mut() else { return Task::none() };
                let (t, outs) = w.update(m);
                let mut tasks = vec![t.map(Msg::Welcome)];
                for o in outs {
                    tasks.push(match o {
                        aca_welcome::Outcome::Done => {
                            self.jot("welcome done".into());
                            Task::none()
                        }
                        // (the page's window.open('/settings#feedback'))
                        aca_welcome::Outcome::WriteToDeveloper => self.command(Cmd::OpenSettings("feedback".into())),
                        aca_welcome::Outcome::NotSaved(e) => self.to_console(aca_console::Message::Frame(aca_console::FrameMsg::Fail(
                            "Could not save the setting: ".into(),
                            e,
                            "save".into(),
                        ))),
                    });
                }
                Task::batch(tasks)
            }
            Msg::Steps(m) => {
                let Some(w) = self.steps.as_mut() else { return Task::none() };
                let (t, outs) = w.update(m);
                let mut tasks = vec![t.map(Msg::Steps)];
                if outs.contains(&aca_welcome::Outcome::WriteToDeveloper) {
                    tasks.push(self.to_settings(aca_settings::Message::WriteToDeveloper));
                }
                Task::batch(tasks)
            }
            Msg::Guarded(id, kept, hwnd) => {
                if self.drec.is_some_and(|r| r.id == id) {
                    self.d_hwnd = hwnd;
                    crate::tv::display_is(hwnd);
                    self.jot(format!("display kept from the keyboard: {kept}"));
                    if !kept && self.keep_keys && self.d_own && self.platform.name() == "win32" {
                        (self.log)("The display window could not be kept from the keyboard: it may take it as it opens.");
                    }
                }
                Task::none()
            }
            Msg::Read(_, None) => Task::none(),
            Msg::Mode(id, mode) => {
                if mode == Mode::Windowed {
                    return self.left_full_screen(Some(id), now);
                }
                Task::none()
            }
            Msg::Hwnd(h) => {
                lk(&self.desk.snap).console_hwnd = h;
                Task::none()
            }
            Msg::QuitBox(choice) => {
                if self.crec.is_none() {
                    return Task::none();
                }
                let a = self.quit.native_answer(choice);
                self.quit_act(a)
            }
            Msg::Shot(id, shot) => self.shot(id, shot),
            Msg::Printed(id, round, p) => self.printed(id, round, p),
            Msg::CheckNote(n) => {
                if let Some(c) = self.check.as_mut() {
                    c.note(&n);
                }
                Task::none()
            }
        }
    }

    fn command(&mut self, c: Cmd) -> Task<Msg> {
        self.jot(format!("cmd {c:?}"));
        match c {
            Cmd::OpenDisplay => {
                self.d_asked |= self.drec.is_none();
                self.open_display()
            }
            Cmd::CloseDisplay => self.close_display(),
            Cmd::ToggleFullScreen => self.full_screen(None, "double-click"),
            Cmd::DisplayFull => self.full_screen(None, "Display options"),
            // (a video's picture for the preview, or a picture that goes on the screen)
            Cmd::PreviewPicture => {
                if self.display.picture_came(Instant::now()) {
                    self.forget_at = Some(Instant::now() + Duration::from_secs(2));
                }
                if let Some(c) = self.console.as_mut() {
                    c.preview_changed();
                }
                Task::none()
            }
            Cmd::Kept(k) => match k {
                // a double-click on a display kept from the keyboard (seen by the window itself: MA_NOACTIVATE)
                crate::platform::KeptEvent::DoubleClick => {
                    self.jot("double-click on the display".into());
                    // (not the second press of one on its own button, which has done it already)
                    if self.full_at.is_some_and(|t| t.elapsed() < Duration::from_millis(600)) {
                        return Task::none();
                    }
                    self.command(Cmd::ToggleFullScreen)
                }
                crate::platform::KeptEvent::Maximize => self.full_screen(Some(true), "its maximize button"),
                // something activated the kept display (a click on the video's view): the keyboard back to the console
                crate::platform::KeptEvent::Activated => {
                    self.jot("display activated: the keyboard back to the console after the double-click time".into());
                    self.handback_at = Some(Instant::now() + Duration::from_millis(self.platform.double_click_ms() + 200));
                    Task::none()
                }
            },
            Cmd::ConsoleTo(id) => match self.world(|w| w.place_console(&id.to_string())) {
                Some(acts) => {
                    let screens = self.screens.clone();
                    self.keeper.made(Some(id), &screens);
                    self.acts(acts)
                }
                None => Task::none(),
            },
            Cmd::ScreenNumbers => self.screen_numbers(),
            Cmd::OpenSettings(part) => self.open_settings(part),
            Cmd::YoutubeAccount(sign_in) => self.open_sign_in(sign_in),
            Cmd::SignIn(e) => self.sign_in_event(e),
            Cmd::YoutubeSound(v) => self.open_sound(v),
            Cmd::SoundPage(e) => self.sound_event(e),
            Cmd::CloseSettings => self.srec.map_or(Task::none(), |r| window::close(r.id)),
            Cmd::ShowTutorial => {
                // Settings closes and the tutorial plays over the console (7 Dec 2026); not again while it is up
                self.note("The tutorial was asked for.");
                let mut t = vec![self.command(Cmd::ShowConsole)];
                if let Some(r) = self.srec {
                    t.push(window::close(r.id));
                }
                if self.welcome.as_ref().is_none_or(|w| !w.is_up()) {
                    let (mut w, wt) = aca_welcome::Welcome::replay(self.client.clone(), self.desk.clone());
                    if let Some(r) = self.crec {
                        w.in_window(r.id);
                    }
                    self.welcome = Some(w);
                    t.push(wt.map(Msg::Welcome));
                }
                Task::batch(t)
            }
            Cmd::SonioxSteps(lang) => {
                // the Soniox steps over Settings (their "Write to the developer" goes to Settings' form)
                self.note(&format!("The Soniox steps were asked for ({lang:?})."));
                if let Some(r) = self.srec
                    && self.steps.as_ref().is_none_or(|w| !w.is_up())
                {
                    let (mut w, t) = aca_welcome::Welcome::soniox(self.client.clone(), self.desk.clone(), lang);
                    w.in_window(r.id);
                    self.steps = Some(w);
                    return t.map(Msg::Steps);
                }
                Task::none()
            }
            Cmd::QuitAnswer(yes) => {
                let a = self.quit.answer(yes);
                self.quit_act(a)
            }
            Cmd::ShowConsole => self.show_console(),
            // (a Mac's menu bar or Dock: the question is the console's, so the console comes to the front with it)
            Cmd::CloseAsked if self.crec.is_none() => self.quit_all(),
            Cmd::CloseAsked => {
                let ready = self.console.is_some() && self.crec.is_some_and(|r| r.drawn);
                let a = self.quit.close_asked(Instant::now(), ready, self.listening);
                let ask = self.quit_act(a);
                Task::batch([self.show_console(), ask])
            }
            Cmd::LookAtScreens => self.poll(Instant::now()),
            Cmd::Listen(on) => {
                let c = self.client.clone();
                off(move || {
                    let _ = c.post("/api/listening", &json!({ "on": on }));
                    Msg::Noop
                })
            }
            Cmd::Quit(why) => {
                self.note(&format!("Quitting ({why})."));
                self.quit_all()
            }
            Cmd::Screens(list) => self.screens_now(list, Instant::now()),
            Cmd::Video(e) => self.video_event(e),
            Cmd::ScreenMessage(m) => {
                (self.log)(&format!("Windows said the screens changed: {m}."));
                // (looked at once it has settled, also when the screens are as they were by then: `astray`)
                self.watch.report(Instant::now(), &m);
                Task::none()
            }
            Cmd::Sleep(going) => {
                let mac = self.platform.name() == "darwin";
                if going {
                    self.note(if mac { "The Mac is going to sleep." } else { "Windows is going to sleep." });
                    if let Some(f) = &self.on_sleep {
                        f();
                    }
                } else {
                    self.note(if mac { "The Mac woke up." } else { "Windows woke up." });
                }
                Task::none()
            }
        }
    }

    fn event(&mut self, e: Event, now: Instant) -> Task<Msg> {
        match e.name.as_str() {
            "settings" if e.data.is_object() => {
                let before = self.settings_json.get("displayId").cloned();
                self.settings_json = e.data.clone();
                self.display.settings(&e.data);
                if !self.booted {
                    return self.open_console();
                }
                if before != self.settings_json.get("displayId").cloned() {
                    return self.acts(vec![Act::PlaceDisplay]);
                }
                Task::none()
            }
            "screen" => {
                if let Some(c) = self.check.as_mut() {
                    c.screen_event(&e.data, now);
                }
                self.video = e.data.get("type").and_then(Value::as_str) == Some("video");
                if self.video {
                    self.video_id = e.data.get("video").and_then(|v| v.get("id")).and_then(Value::as_str).unwrap_or("").to_string();
                }
                // (the picture that was up is not kept in memory: 60 MB for a phone's photograph)
                if self.display.picture().is_some() {
                    self.forget_at = Some(now + Duration::from_secs(2));
                }
                self.display.screen(&e.data, now);
                // SEAM(video): a web view inside the display window plays the YouTube video while one is up; the native
                // display draws black underneath
                self.video_follow()
            }
            "speech" => {
                let l = e.data.get("listening").and_then(Value::as_bool) == Some(true);
                self.listening = l;
                if let Some(on) = self.awake.speech(l) {
                    self.platform.keep_awake(on);
                    self.jot(format!("keep awake {on}"));
                }
                if let Some(t) = &self.tray {
                    t.set(rules::tray_menu(self.drec.is_some(), l));
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn opened(&mut self, k: Kind, id: Id) -> Task<Msg> {
        if self.rec(k).is_none_or(|r| r.id != id) {
            return Task::none();
        }
        match k {
            Kind::Console => {
                let rect = self.crec.map(|r| r.win.rect).unwrap_or_default();
                let hwnd = window::run(id, |w| w.window_handle().ok().and_then(|h| crate::platform::number_of(h.as_raw()))).map(Msg::Hwnd);
                let place = self.acts(vec![Act::Bounds(Kind::Console, rect), Act::Maximize(Kind::Console, true)]);
                Task::batch([place, hwnd])
            }
            Kind::Display => {
                // ready-to-show: kept from the keyboard (whatever winit does to show it or make it full screen), placed,
                // shown; the console keeps the keyboard (main.js: showInactive, then consoleWin.focus())
                // (only a display that fills a screen of its own: one that is an ordinary window on the only screen is
                // clicked, moved, sized and closed like any window)
                let (p, keep) = (self.platform.clone(), self.keep_keys && self.d_own);
                let guard = window::run(id, move |w| match w.window_handle() {
                    Ok(h) => {
                        let kept = p.keep_from_keyboard(h.as_raw(), keep) && keep;
                        p.plain_edges(h.as_raw());
                        (kept, crate::platform::number_of(h.as_raw()))
                    }
                    Err(_) => (false, None),
                })
                .map(move |(kept, hwnd)| Msg::Guarded(id, kept, hwnd));
                self.d_opened = true;
                let acts = self.world(|w| w.place_display());
                let placed = self.acts(acts);
                // The screens changed while it was being made, and the rules had it made again: the rest is for the new one,
                // when that opens. (It went on here for the old one and noted the new one as shown: it stayed hidden for
                // good, the projector dark and the console as if all were well. 4.0.0; seen on 24 Dec 2026, 2:14 AM, when
                // this PC's two screens came back one half a second after the other.)
                if self.drec.is_none_or(|r| r.id != id) {
                    return placed;
                }
                let show = if self.d_shown {
                    Task::none()
                } else {
                    self.d_shown = true;
                    self.jot(format!("display shown {id:?}"));
                    window::set_mode(id, Mode::Windowed)
                };
                let focus = self.acts(vec![Act::Focus(Kind::Console)]);
                // (on the only screen, asked for by hand: over the console, or it would seem that nothing opened; the
                // console keeps the keyboard. Not when a video opened it: the preview shows that, and its buttons are there)
                let over = if !self.d_own && self.d_asked && !self.video { self.raise_display(id) } else { Task::none() };
                self.d_asked = false;
                // a display made again (Display options, a projector plugged in) while a video is up gets its view
                let video = self.video_follow();
                let top = self.display_on_top(true);
                seq(vec![guard, placed, show, top, focus, over, video])
            }
            Kind::Settings => {
                // in the middle of the console's screen
                let r = self.world(|w| w.console_screen().map(|s| rules::middle(s, (rules::SETTINGS_SIZE.0 as f64, rules::SETTINGS_SIZE.1 as f64))));
                match r {
                    Some(r) => self.acts(vec![Act::Bounds(Kind::Settings, r)]),
                    None => Task::none(),
                }
            }
        }
    }

    fn window_event(&mut self, id: Id, e: window::Event, now: Instant) -> Task<Msg> {
        let k = self.kind_of(id);
        match e {
            window::Event::RedrawRequested(_) => {
                if k.is_none() && self.numbers.iter().any(|n| n.0 == id) && !self.numbers_drawn.contains(&id) {
                    self.numbers_drawn.push(id);
                    self.tl("a number drew");
                    // the pointer through it only now: winit's pass-through makes it a layered window, and a layered
                    // window that had not drawn yet never did (the main screen's number pictured blank in two of the
                    // visible runs of 21 Dec 2026, and in every hidden run once the numbers were made hidden). (Drawn on
                    // the processor, tiny-skia, the numbers get no paint at all, with or without this and see-through:
                    // not found yet, NOTES.md)
                    return window::enable_mouse_passthrough(id);
                }
                if let Some(r) = k.and_then(|k| self.rec(k)).filter(|r| !r.drawn) {
                    r.drawn = true;
                    if let (Some(c), Some(k)) = (self.check.as_mut(), k) {
                        c.drew(k, now);
                    }
                }
                Task::none()
            }
            window::Event::Moved(_) | window::Event::Resized(_) if k.is_some() => self.read(id),
            window::Event::Focused => {
                self.focused = Some(id);
                let n = crate::check::window_name(k);
                self.tl(&format!("focus {n}"));
                if k == Some(Kind::Settings) {
                    // (the page asked for the microphones again when it got the focus back)
                    return self.to_settings(aca_settings::Message::Focused);
                }
                Task::none()
            }
            window::Event::Unfocused => {
                let n = crate::check::window_name(k);
                self.tl(&format!("focus left {n}"));
                if self.focused == Some(id) {
                    self.focused = None;
                }
                Task::none()
            }
            window::Event::CloseRequested if k == Some(Kind::Console) => {
                let ready = self.console.is_some() && self.crec.is_some_and(|r| r.drawn);
                let a = self.quit.close_asked(now, ready, self.listening);
                self.quit_act(a)
            }
            window::Event::Closed => {
                if self.focused == Some(id) {
                    self.focused = None;
                }
                self.closed(k, id)
            }
            _ => Task::none(),
        }
    }
    fn closed(&mut self, k: Option<Kind>, id: Id) -> Task<Msg> {
        match k {
            Some(Kind::Display) => {
                self.drec = None;
                self.d_full = false;
                self.d_hwnd = None;
                self.platform.display_gone();
                crate::tv::display_is(None);
                (self.d_shown, self.d_opened) = (false, false);
                self.video_drop();
                if !self.quit.quitting {
                    self.note("The display window was closed.");
                }
                self.notify()
            }
            Some(Kind::Settings) => {
                self.settings = None;
                self.srec = None;
                self.steps = None;
                self.settings_part = None;
                Task::none()
            }
            Some(Kind::Console) => {
                self.crec = None;
                self.console = None;
                if self.quit.quitting { Task::none() } else { self.quit_all() }
            }
            None => {
                if self.sign_in.as_ref().is_some_and(|s| s.0 == id) {
                    self.sign_in_closed();
                }
                if self.sound.take_if(|s| s.id == id).is_some() {
                    self.platform.edit_menu(self.sign_in.is_some());
                }
                self.numbers.retain(|n| n.0 != id);
                Task::none()
            }
        }
    }

    fn left_full_screen(&mut self, id: Option<Id>, now: Instant) -> Task<Msg> {
        let mut ready = Vec::new();
        self.leaving.retain(|(lid, l)| {
            let go = l.ready(now, id == Some(*lid));
            if go {
                ready.extend(l.then.clone());
            }
            !go
        });
        if ready.is_empty() { Task::none() } else { self.acts(ready) }
    }

    /// the timers: the screens settled, the console's "Quit?" unanswered, full screen left, the numbers' 3 s, the
    /// display opened by itself, the console opened without the server's settings, Settings' part, the self-check
    fn tick(&mut self, now: Instant) -> Task<Msg> {
        let mut t = Vec::new();
        if self.watch.due().is_some_and(|d| d <= now) {
            let screens = self.screens.clone();
            match self.watch.fire(now, &screens) {
                Watch::Changed(note) => {
                    self.note(&note);
                    let on = self.console_on();
                    let s = self.keeper.settled(now, &screens, on);
                    t.push(self.settled(s));
                    t.push(self.notify());
                    // (Display options, if open, shows the screens as they are now)
                    t.push(self.to_console(aca_console::Message::ScreensChanged));
                }
                Watch::Settling(note) => {
                    if let Some(n) = note {
                        self.note(&n);
                    }
                    t.push(self.notify());
                }
                // (a screen that was gone and back within the second: the windows may have been moved off it)
                Watch::Nothing if self.astray() && self.watch.put_back(now) => {
                    let on = self.console_on();
                    let s = self.keeper.settled(now, &screens, on);
                    t.push(self.settled(s));
                    t.push(self.notify());
                }
                Watch::Nothing => {}
            }
        }
        if self.keeper.due().is_some_and(|d| d <= now) {
            let screens = self.screens.clone();
            if let Some(s) = self.keeper.expired(now, &screens) {
                if self.watch.storming(now) {
                    self.note("The screens keep changing: the display is left where it is until they settle.");
                    self.watch.again(now);
                } else {
                    t.push(self.settled(s));
                    t.push(self.notify());
                    t.push(self.to_console(aca_console::Message::ScreensChanged));
                }
            }
        }
        if self.handback_at.is_some_and(|a| a <= now) {
            self.handback_at = None;
            // (only if it still fills its own screen: a double-click in between made it a window, which keeps it)
            if self.d_full && self.d_own && self.keep_keys && !self.d_framed {
                if let Some(c) = self.crec {
                    t.push(self.bring_forward(c.id));
                }
            }
        }
        if self.forget_at.is_some_and(|a| a <= now) {
            self.forget_at = None;
            aca_display::widgets::keep_only(self.display.picture().as_deref());
        }
        if self.raise_at.is_some_and(|a| a <= now) {
            self.raise_at = None;
            t.push(self.display_on_top(false));
        }
        if self.video_again_at.is_some_and(|a| a <= now) {
            self.video_again_at = None;
            t.push(self.video_follow());
        }
        if self.video_view.is_some() && !self.video_drawn && !self.video_retried && self.video_made.is_some_and(|m| now.saturating_duration_since(m) >= VIDEO_DRAWS) {
            self.note("The video's view did not draw in 8 s: it is made again.");
            self.video_view = None;
            (self.video_made, self.video_retried) = (None, true);
            t.push(self.video_follow());
        }
        let q = self.quit.tick(now);
        t.push(self.quit_act(q));
        if !self.leaving.is_empty() {
            t.push(self.left_full_screen(None, now));
            for (id, _) in &self.leaving {
                let id = *id;
                t.push(window::mode(id).map(move |m| Msg::Mode(id, m)));
            }
        }
        if self.numbers_until.is_some_and(|u| u <= now) {
            self.numbers_until = None;
            t.extend(self.numbers.drain(..).map(|(id, _)| window::close(id)));
        }
        if self.auto_open_at.is_some_and(|a| a <= now) {
            self.auto_open_at = None;
            t.push(self.open_display());
        }
        if !self.booted && now.saturating_duration_since(self.boot_at) >= Duration::from_secs(3) {
            // the server's settings never came: the console all the same
            t.push(self.open_console());
        }
        if let Some((at, part)) = self.settings_part.clone() {
            if at <= now {
                self.settings_part = None;
                t.push(self.to_settings(aca_settings::Message::GoTo(part)));
            }
        }
        if self.cursor_until.is_some_and(|c| c <= now) {
            self.cursor_until = None;
        }
        t.push(self.check_tick(now));
        Task::batch(t)
    }

    /// A window to the front with the keyboard: on Windows the platform's own way (no made-up Alt press: winit's
    /// `focus_window` taps Alt through SendInput, which woke the developer's sleeping screens, 21 Dec 2026), and a Mac's
    /// (only while this program is in front); elsewhere iced's `gain_focus`.
    fn bring_forward(&self, id: Id) -> Task<Msg> {
        if !matches!(self.platform.name(), "win32" | "darwin") {
            return window::gain_focus(id);
        }
        let p = self.platform.clone();
        window::run(id, move |w| {
            if let Ok(h) = w.window_handle() {
                p.bring_forward(h.as_raw());
            }
        })
        .map(|_| Msg::Noop)
    }
    /// The console in front, asked for by a person (the tray, a second copy, a Mac's Dock): the program with it.
    fn show_console(&self) -> Task<Msg> {
        let Some(r) = self.crec else { return Task::none() };
        let front = if self.platform.name() == "darwin" { window::gain_focus(r.id) } else { self.bring_forward(r.id) };
        seq(vec![window::minimize(r.id, false), front])
    }
    /// The display on its own screen to the top of the ordinary windows, without the keyboard: after the screens
    /// changed and it was placed again, and whenever it is made; `again`: once more 1.5 s later (Windows puts other
    /// programs' windows back on a returning screen a moment after it returns: 21 Dec 2026, 10:03 PM). Not always on top
    /// (main.js: placeDisplay(); showInactive()).
    pub(crate) fn display_on_top(&mut self, again: bool) -> Task<Msg> {
        let Some(r) = self.drec.filter(|_| self.d_opened && self.d_own) else { return Task::none() };
        if again {
            self.raise_at = Some(Instant::now() + Duration::from_millis(1500));
        }
        self.raise_display(r.id)
    }
    fn raise_display(&mut self, id: Id) -> Task<Msg> {
        self.jot("display raised".into());
        let (p, log) = (self.platform.clone(), self.log.clone());
        window::run(id, move |w| {
            if let Ok(h) = w.window_handle() {
                // (never seen to happen since 4.0.1: but nothing is worse than a display that is open and hidden)
                if p.seen(h.as_raw()) == Some(false) {
                    log("The display window was hidden: it is shown.");
                }
                p.raise(h.as_raw());
            }
        })
        .map(|_| Msg::Noop)
    }

    // ------------------------------------------------------------------ SEAM(video): the YouTube video's web view
    /// The view exists only while the screen's state is a video and the display window is open (crates/video/NOTES.md).
    fn video_follow(&mut self) -> Task<Msg> {
        let want = self.video && self.drec.is_some() && self.d_opened && !self.no_display;
        if !want {
            self.video_drop();
            self.video_retried = false;
            return Task::none();
        }
        if self.video_view.is_some() || self.video_opening {
            return Task::none();
        }
        let Some(r) = self.drec else { return Task::none() };
        self.video_opening = true;
        let mut o = aca_video::VideoOptions::new(&self.desk.base, &self.desk.data);
        // (--offline: only 127.0.0.1 is reached, so a test never reaches YouTube; the self-check makes no sound)
        o.offline = self.desk.offline;
        o.muted = self.check.is_some() || video_muted();
        let (tx, log) = (self.desk.tx.clone(), self.log.clone());
        self.jot("video view asked".into());
        (self.log)("The video's view is being made in the display window.");
        window::run(r.id, move |w| {
            let t = Instant::now();
            let r = aca_video::open(w, o, move |e| {
                let _ = tx.unbounded_send(Cmd::Video(e));
            })
            .map_err(|e| e.to_string());
            log(&format!("The video's view: made in {} ms{}.", t.elapsed().as_millis(), if r.is_ok() { "" } else { " (failed)" }));
            r
        })
        .map(Msg::VideoOpened)
    }
    /// The view destroyed now (on the interface thread), if there is one.
    fn video_drop(&mut self) {
        self.video_opening = false;
        self.video_made = None;
        self.video_drawn = false;
        self.pill = None;
        if self.video_view.take().is_some() {
            self.jot("video view dropped".into());
        }
    }
    fn video_opened(&mut self, r: Result<aca_video::Held, String>, now: Instant) -> Task<Msg> {
        self.video_opening = false;
        match r {
            // kept only if a video is still up in an open display (else dropped here and now)
            Ok(h) if self.video && self.drec.is_some() && self.d_opened => {
                self.video_view = Some(h);
                (self.video_made, self.video_drawn) = (Some(now), false);
                self.jot("video view made".into());
                Task::none()
            }
            Ok(_) => Task::none(),
            Err(line) => {
                // told as the page tells its own errors: the server's video-status, shown by the console and the phone
                self.note(&format!("The video's view could not be made: {line}"));
                let (c, id) = (self.client.clone(), self.video_id.clone());
                off(move || {
                    let _ = c.post("/api/video/status", &json!({ "id": id, "state": "error", "message": line }));
                    Msg::Noop
                })
            }
        }
    }
    fn video_event(&mut self, e: aca_video::VideoEvent) -> Task<Msg> {
        use aca_video::VideoEvent as V;
        match e {
            V::Shown { ms, video } => {
                self.video_drawn = true;
                self.note(&format!("The video's view drew after {ms} ms{}.", if video { "" } else { " (without the video box)" }));
                Task::none()
            }
            // a double-click on the video: what a double-click on the display does
            V::ToggleFullScreen => self.command(Cmd::ToggleFullScreen),
            V::LeaveFullScreen => self.full_screen(Some(false), "Esc"),
            V::LoadFailed(m) | V::Crashed(m) => {
                self.note(&format!("Display page crashed ({m}); reloading it."));
                self.video_drop();
                self.video_again_at = Some(Instant::now() + Duration::from_millis(800));
                Task::none()
            }
            V::Note(m) => {
                (self.log)(&format!("The video's view: {m}"));
                Task::none()
            }
            // (the view could not be made after all, `open` having answered already): told as a failed making is
            V::Failed(e) => {
                let line = e.to_string();
                self.note(&format!("The video's view could not be made: {line}"));
                self.video_drop();
                let (c, id) = (self.client.clone(), self.video_id.clone());
                off(move || {
                    let _ = c.post("/api/video/status", &json!({ "id": id, "state": "error", "message": line }));
                    Msg::Noop
                })
            }
            V::Page(_) | V::SignedIn => Task::none(),
        }
    }

    /// What a settled change of the screens comes to (rules::Keeper): held, or the console back on its own screen
    /// when the change left it elsewhere and then placeDisplay as before; what was done goes into the log.
    fn settled(&mut self, s: Settled) -> Task<Msg> {
        match s {
            Settled::Hold { note, .. } => {
                self.note(&note);
                Task::none()
            }
            Settled::Place { console_to, note } => {
                self.note(&note);
                let mut acts = Vec::new();
                self.settling = self.keeper.console().map(|own| (Instant::now() + Duration::from_secs(3), own));
                // (a Mac leaves a window as it is when its screen takes another resolution)
                let again = self.keeper.console().filter(|_| self.console_fills);
                if let Some(id) = console_to.or(again) {
                    acts.extend(self.world(|w| w.return_console(id)).unwrap_or_default());
                }
                acts.push(Act::PlaceDisplay);
                self.saying = Some(Vec::new());
                let t = self.acts(acts);
                let said: Vec<String> = self.saying.take().unwrap_or_default().into_iter().filter(|w| w != "the display placed").collect();
                (self.log)(&format!("The screens followed: {}.", if said.is_empty() { "nothing moved".to_string() } else { said.join("; ") }));
                Task::batch([t, self.display_on_top(true)])
            }
        }
    }
    /// The screens are as they were, but the console is not on the screen it belongs on, or a display that filled the
    /// projector no longer does: the system moves the windows off a screen that goes, also when it is back within the second.
    fn astray(&self) -> bool {
        let home = self.keeper.console().filter(|id| self.screens.iter().any(|s| s.id == *id));
        self.console_on().zip(home).is_some_and(|(on, home)| on != home)
            || (self.d_full && self.d_own && self.world(|w| !w.place_display().is_empty()))
    }
    /// the screen the console is on now (none: not open, or minimized)
    fn console_on(&self) -> Option<i64> {
        self.crec.filter(|r| !r.win.minimized).and_then(|r| rules::matching(&self.screens, &r.win.rect)).map(|s| s.id)
    }
    /// The operator moved the console to another screen while the screens were steady: it belongs there now. (Windows
    /// moves the windows of a screen that drops out before the screens are read again: a move counts only when the
    /// screens are as they were.)
    /// Some: what puts it back. (23 Dec 2026, as this PC's screens woke up: Windows moved it off its screen 0.4 s after it had
    /// been put back there.)
    fn console_moved(&mut self, w: Win) -> Option<Vec<Act>> {
        if w.minimized || self.keeper.waiting() || self.watch.due().is_some() {
            return None;
        }
        let on = rules::matching(&self.screens, &w.rect).map(|s| s.id)?;
        if Some(on) == self.keeper.console() || rules::screens_key(&screens(&*self.platform)) != rules::screens_key(&self.screens) {
            return None;
        }
        // (once: a second time it is somebody's hand)
        if let Some((_, own)) = self.settling.take().filter(|(until, own)| Instant::now() < *until && on != *own) {
            self.note(if self.platform.name() == "darwin" { "The Mac moved the console after the screens changed: it goes back." } else { "Windows moved the console after the screens changed: it goes back." });
            return self.world(|w| w.return_console(own));
        }
        let screens = self.screens.clone();
        self.keeper.made(Some(on), &screens);
        let name = screens.iter().find(|s| s.id == on).map(|s| s.name.clone()).unwrap_or_default();
        self.note(&format!("The console was moved to {}: it stays there when the screens change.", if name.is_empty() { "another screen" } else { &name }));
        None
    }

    /// The screens as the system has them now (a Mac: read here, on the interface thread, when their mark changed)
    fn poll(&mut self, now: Instant) -> Task<Msg> {
        let new = screens(&*self.platform);
        self.screens_now(new, now)
    }
    fn screens_now(&mut self, new: Vec<Screen>, now: Instant) -> Task<Msg> {
        if new == self.screens || new.is_empty() {
            return Task::none();
        }
        let why = rules::reports(&self.screens, &new);
        (self.log)(&format!(
            "The screens changed ({}): they were {}; now {}.",
            if why.is_empty() { "names or the main one".to_string() } else { why.join(", ") },
            rules::describe(&self.screens),
            rules::describe(&new)
        ));
        for why in why {
            self.watch.report(now, &why);
        }
        self.screens = new;
        self.refresh();
        self.least_sizes()
    }
    /// The console in a small window (a laptop at 175 or 200 %) is the one of a larger window, drawn a little smaller
    /// (`aca_console::zoom`): worked out when the window is resized or comes to a screen with another scaling.
    fn console_zoom(&mut self, w: Win) {
        if w.minimized || w.inside.0 <= 0 || w.inside.1 <= 0 {
            return;
        }
        let on = rules::matching(&self.screens, &w.rect);
        let k = on.map_or(1.0, |s| if s.dip > 0.0 { s.dip } else { 1.0 }) as f32;
        let px = on.map_or(1.0, |s| if s.scale > 0.0 { s.scale } else { 1.0 }) as f32;
        let z = aca_console::zoom(w.inside.0 as f32 / k, w.inside.1 as f32 / k);
        if (z - self.zoom).abs() > 0.002 {
            self.jot(format!("console zoom {z:.3}"));
            self.zoom = z;
        }
        if let Some(c) = self.console.as_mut() {
            c.drawn(px * self.zoom);
        }
    }
    /// How much larger or smaller than its screen's scaling a window is drawn (iced's `scale_factor`).
    fn drawn_at(&self, id: Id) -> f32 {
        if self.crec.is_some_and(|r| r.id == id) { self.zoom } else { 1.0 }
    }
    /// The console and Settings may be made as small as `rules::*_MIN`, but a small screen (or a large scaling) has less
    /// room than that: told to the window when it comes to another screen, or its screen changes.
    fn least_sizes(&mut self) -> Task<Msg> {
        let mut t = Vec::new();
        for (rec, min, told) in [(self.crec, rules::CONSOLE_MIN, 0), (self.srec, rules::SETTINGS_MIN, 1)] {
            let Some(r) = rec else {
                self.least[told] = None;
                continue;
            };
            let on = rules::matching(&self.screens, &r.win.rect);
            let (want, dip) = (smallest(on, min), on.map_or(1.0, |s| s.dip));
            // (told again on a screen with another scaling too: the window keeps it in that screen's own pixels)
            if self.least[told].is_some_and(|l| l != (r.id, want, dip)) {
                t.push(window::set_min_size(r.id, Some(want * (1.0 / self.drawn_at(r.id)))));
            }
            self.least[told] = Some((r.id, want, dip));
        }
        Task::batch(t)
    }

    fn due(&self) -> bool {
        self.watch.due().is_some()
            || self.keeper.due().is_some()
            || self.raise_at.is_some()
            || self.forget_at.is_some()
            || self.handback_at.is_some()
            || self.video_again_at.is_some()
            || (self.video_view.is_some() && !self.video_drawn && !self.video_retried)
            || self.quit.due().is_some()
            || !self.leaving.is_empty()
            || self.numbers_until.is_some()
            || self.auto_open_at.is_some()
            || !self.booted
            || self.settings_part.is_some()
            || self.cursor_until.is_some()
            || self.check.is_some()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        // (never a message for each frame drawn: each message draws every window again)
        let mut s = vec![window::events().filter_map(|(id, e)| match e {
            window::Event::RedrawRequested(_) => None,
            e => Some(Msg::Win(id, e)),
        })];
        // (iced's window::events() is built on event::listen_with, which drops every RedrawRequested: listening to it
        // the windows never counted as drawn, so the self-check found nothing drawn and the console's own "Quit?" was
        // never asked, 21 Dec 2026. listen_raw keeps them.)
        if [self.crec, self.srec, self.drec].iter().flatten().any(|r| !r.drawn) || self.numbers.iter().any(|n| !self.numbers_drawn.contains(&n.0)) {
            s.push(iced::event::listen_raw(|e, _, id| match e {
                iced::Event::Window(e @ window::Event::RedrawRequested(_)) => Some(Msg::Win(id, e)),
                _ => None,
            }));
        }
        if let Some(c) = &self.console {
            s.push(c.subscription().map(Msg::Console));
        }
        if self.drec.is_some() {
            s.push(iced::event::listen_with(|e, _, id| match e {
                iced::Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(Named::F11), .. }) => Some(Msg::DisplayKey(id, true)),
                iced::Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(Named::Escape), .. }) => Some(Msg::DisplayKey(id, false)),
                _ => None,
            }));
        }
        if let Some(st) = &self.settings {
            s.push(st.subscription().map(Msg::Settings));
        }
        if let Some(w) = &self.welcome {
            s.push(w.subscription().map(Msg::Welcome));
        }
        if let Some(w) = &self.steps {
            s.push(w.subscription().map(Msg::Steps));
        }
        if self.due() {
            s.push(iced::time::every(Duration::from_millis(250)).map(Msg::Tick));
        }
        let now = Instant::now();
        if self.display.moving(now) || self.spreview.shown.moving(now) {
            s.push(window::frames().map(|_| Msg::Frame));
        }
        Subscription::batch(s)
    }

    pub fn title(&self, id: Id) -> String {
        match self.kind_of(id) {
            Some(Kind::Settings) => rules::SETTINGS_TITLE.into(),
            Some(Kind::Display) => rules::DISPLAY_TITLE.into(),
            None if self.sign_in.as_ref().is_some_and(|s| s.0 == id) => aca_ui::i18n::t(if self.sign_in.as_ref().is_some_and(|s| s.2) { "Sign in to YouTube" } else { "Sign out of YouTube" }),
            None if self.sound.as_ref().is_some_and(|s| s.id == id) => aca_ui::i18n::t("A sound from YouTube"),
            _ => rules::TITLE.into(),
        }
    }

    pub fn theme(&self, id: Id) -> Theme {
        if self.numbers.iter().any(|n| n.0 == id) {
            // (a see-through window: only the rounded box shows)
            return Theme::custom("numbers".to_string(), iced::theme::Palette { background: Color::TRANSPARENT, ..Theme::Dark.palette() });
        }
        aca_ui::theme::theme()
    }

    pub fn view(&self, id: Id) -> Element<'_, Msg> {
        let now = Instant::now();
        match self.kind_of(id) {
            // the welcome and the tutorial over the console (left out while the console's own Quit? is asked: the
            // page's dialog was in the top layer); the Soniox steps over Settings
            Some(Kind::Console) => match &self.console {
                Some(c) => {
                    let v = live::window(c.view().map(Msg::Console), &self.spot);
                    match self.welcome.as_ref().filter(|_| !self.quit.asking()) {
                        Some(w) => w.over(v, Msg::Welcome),
                        None => v,
                    }
                }
                None => text("").into(),
            },
            Some(Kind::Settings) => match &self.settings {
                Some(s) => {
                    let v = s.view_with(self.spreview.shown.view(now)).map(Msg::Settings);
                    match &self.steps {
                        Some(w) => w.over(v, Msg::Steps),
                        None => v,
                    }
                }
                None => text("").into(),
            },
            // opened as its own window: double-click toggles full screen; the pointer hidden after 2 s still
            // (on Windows the double-click is seen by the window itself, kept or a window: iced's did not fire for a real
            // one, 21 Dec 2026; elsewhere iced's)
            // (its full-screen button at its lower right, while the mouse moves over it)
            Some(Kind::Display) => mouse_area(stack![
                container(self.display.view(now)).padding(self.display_pad),
                if self.cursor_until.is_some() && self.full_button() { full_button(self.d_full, self.full_words()) } else { Space::new().into() }
            ])
                .on_double_click(if cfg!(windows) { Msg::Noop } else { Msg::Cmd(Cmd::ToggleFullScreen) })
                .on_move(|_| Msg::Moved)
                .interaction(if self.cursor_until.is_some() { iced::mouse::Interaction::Idle } else { iced::mouse::Interaction::Hidden })
                .into(),
            None => match self.numbers.iter().find(|n| n.0 == id) {
                Some((_, n)) => number_view(n),
                None => text("").into(),
            },
        }
    }
}

/// The display's own button: full screen, or a window again. (The same over a video: crates/video, `acaFull`.)
fn full_button<'a>(full: bool, words: String) -> Element<'a, Msg> {
    use aca_ui::fonts::{PLEX, PLEX_ARABIC, font};
    let ar = aca_ui::i18n::is_rtl();
    let sign = aca_console::ui::icon(if full { "unfull" } else { "full" }, 16.0, Color::WHITE).map(|_| Msg::Noop);
    let words: Element<'a, Msg> = aca_ui::para(words).font(font(if ar { PLEX_ARABIC } else { PLEX }, 500)).size(14.0).color(Color::WHITE).width(iced::Length::Shrink).into();
    let parts = if ar { row![words, sign] } else { row![sign, words] };
    let b = button(parts.spacing(9).align_y(iced::Alignment::Center)).padding([10, 15]).on_press(Msg::Full).style(|_, st| button::Style {
        background: Some(if matches!(st, button::Status::Hovered | button::Status::Pressed) { Color::from_rgba8(58, 62, 72, 0.95) } else { Color::from_rgba8(24, 26, 32, 0.88) }.into()),
        text_color: Color::WHITE,
        border: iced::Border { color: Color::from_rgba8(255, 255, 255, 0.24), width: 1.0, radius: 8.0.into() },
        ..button::Style::default()
    });
    container(b).align_right(iced::Length::Fill).align_bottom(iced::Length::Fill).padding(20).into()
}

/// Each screen's number, big in its middle (showScreenNumbers' page)
pub fn number_view<'a>(n: &NumberWin) -> Element<'a, Msg> {
    let gold = Color::from_rgb8(0xd9, 0xb2, 0x6a);
    container(
        column![
            text(n.number.to_string()).size(170).font(aca_ui::fonts::font("IBM Plex Sans", 600)).color(gold).line_height(1.0),
            text(n.size.clone()).size(20).color(Color::from_rgb8(0xdd, 0xdd, 0xdd)),
        ]
        .align_x(iced::Alignment::Center),
    )
    .center(iced::Length::Fill)
    .style(move |_| container::Style {
        background: Some(Color::from_rgba8(15, 17, 21, 0.9).into()),
        border: iced::Border { color: gold, width: 3.0, radius: 32.0.into() },
        ..container::Style::default()
    })
    .into()
}

/// `rules::min_inside` for a window on this screen.
fn smallest(s: Option<&Screen>, min: (f32, f32)) -> Size {
    let (w, h) = s.map_or(min, |s| rules::min_inside(s, min));
    Size::new(w, h)
}

/// 1, but for a test that wants another screen's scale: `ACA_TEST_SCALE=1.25` draws every window as on a screen at 125 %
/// when the screen it is on has 150 % (`ACA_TEST_SCALE=1.25/1.5`).
/// The rules take the screens to have it as well (`screens`), so a window's size and its least size go by it.
fn test_scale() -> f32 {
    static K: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *K.get_or_init(|| {
        let n = |s: &str| s.trim().parse::<f32>().ok().filter(|v| *v > 0.2 && *v < 5.0);
        let k = std::env::var("ACA_TEST_SCALE").ok().and_then(|v| match v.split_once('/') {
            Some((a, b)) => Some(n(a)? / n(b)?),
            None => n(&v),
        });
        k.unwrap_or(1.0)
    })
}
/// For a test of screens that come and go (tools/screens-go.py): `ACA_TEST_SCREENS=<file>`, a file with the numbers of the
/// screens, as the system lists them ("1 2"), that are taken to be plugged in.
fn test_screens() -> Option<&'static std::path::Path> {
    static F: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    F.get_or_init(|| std::env::var_os("ACA_TEST_SCREENS").map(Into::into)).as_deref()
}
/// The system's screens (with `test_scale` and `test_screens`).
fn screens(p: &dyn crate::platform::Platform) -> Vec<Screen> {
    let k = test_scale() as f64;
    let mut s = p.screens();
    if let Some(f) = test_screens() {
        let on = std::fs::read_to_string(f).unwrap_or_default();
        let mut n = 0;
        s.retain(|_| {
            n += 1;
            on.split_whitespace().any(|x| x.parse() == Ok(n))
        });
    }
    if k != 1.0 {
        s.iter_mut().for_each(|s| (s.scale, s.dip) = (s.scale * k, s.dip * k));
    }
    s
}

/// Runs the windows until the app quits (blocks). `on_quit` is called once the windows have gone.
pub fn run(mut o: Options) -> Result<(), String> {
    // (`main` should have chosen first, before any thread: then this only reads the choice)
    let g = crate::graphics::choose(&crate::graphics::Ask::default()).line();
    match &o.log {
        Some(log) => log(&g),
        None => eprintln!("{g}"),
    }
    aca_ui::fonts::load().map_err(|e| format!("fonts: {e}"))?;
    // (once, whichever comes first: the windows gone, or a Mac that shuts down)
    let last = std::sync::Mutex::new(o.on_quit.take());
    let end: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let f = lk(&last).take();
        if let Some(f) = f {
            f();
        }
    });
    o.on_end = Some(end.clone());
    let slot = std::cell::RefCell::new(Some(o));
    let r = iced::daemon(
        move || match slot.borrow_mut().take() {
            Some(o) => App::new(o),
            None => {
                let mut o = Options::new("http://127.0.0.1:9", PathBuf::new(), PathBuf::new(), Box::new(aca_console::NoBrain));
                (o.no_tray, o.no_events) = (true, true);
                (App::new(o).0, iced::exit())
            }
        },
        App::update,
        App::view,
    )
    .title(App::title)
    .theme(App::theme)
    .scale_factor(|app: &App, id| test_scale() * app.drawn_at(id))
    .subscription(App::subscription)
    .run()
    .map_err(|e| format!("the windows: {e}"));
    end();
    r
}

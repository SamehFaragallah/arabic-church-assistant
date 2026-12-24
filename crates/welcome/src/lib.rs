//! The welcome at the first start, the tutorial played again over the console, and the Soniox steps over Settings:
//! the old public/welcome.js (6-13 Dec 2026) with its part of styles.css, native on iced 0.14.
//!
//! - **The first start** (`Welcome::first`, while the server's settings say `welcomeSeen: false`): the app's language,
//!   what the app does, searching from the top bar, images, the phone remote and where to ask for help, with pictures
//!   of each. It cannot be closed or skipped: no ✕, Esc and clicks outside do nothing, and each page of explanation
//!   keeps its button off for 3 seconds (the user, 13 Dec 2026; 5 before). It comes back at the next start until it was
//!   read to the end. The language is saved when it is picked (`uiLang`), `welcomeSeen: true` at the end.
//! - **The tutorial again** (`Welcome::replay`; Settings → Language → Show the tutorial again, 7 Dec 2026): over the
//!   console, with a ✕; Esc closes it and its buttons don't wait.
//! - **The Soniox steps** (`Welcome::soniox`; Settings → Speech recognition: "Need help setting up Soniox? Press here",
//!   7 Dec 2026): real pictures of Soniox's pages (the account's details blurred), one step a page, over Settings. They
//!   also open from the welcome's last page.
//!
//! It talks to the app's own server as the page did (`POST /api/settings`, `GET /api/model`), asks the program only
//! to open a link (`Shell`), and tells it what it wants of the console and Settings as `Outcome`s. It is drawn as a
//! layer over the screen below it (`over`): that screen is darkened and takes no click. See NOTES.md for the joins.
//!
//! Changed in the rewrite (21 Dec 2026): no Google listening and no Chrome, and the speech model comes with the app:
//! the welcome says nothing about a download (welcome.js' nanoGet is gone), the Soniox note no longer compares it with
//! Google, and the drawn Settings of the last step shows On this PC, Automatic and Soniox.
pub mod text;
mod icons;
mod look;
mod pics;
#[path = "../../settings/src/snap.rs"]
mod snap;
mod view;
mod widgets;

use aca_client::Client;
use aca_ui::i18n::Lang;
pub use snap::{Seen, set_scale};
pub use widgets::IntoView;
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::widget;
use iced::{Element, Subscription, Task, window};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long each page of explanation keeps its button off at the first start (the user, 13 Dec 2026: 3 s; 5 before)
pub const WAIT: Duration = Duration::from_secs(3);
/// The site the first Soniox step opens
pub const SONIOX_SITE: &str = "https://soniox.com";
/// The Soniox steps: five pictures of Soniox's site, then Settings drawn
pub const GUIDE_STEPS: usize = 6;

/// What the welcome asks of the desktop program (the page's `vfDesktop.openExternal`).
pub trait Shell: Send + Sync {
    /// A link in the computer's browser (https only): soniox.com, from the first Soniox step.
    fn open_external(&self, url: &str);
}

/// Answers as the program would, and notes every call (tests).
#[derive(Default)]
pub struct StandIn {
    pub calls: Mutex<Vec<String>>,
}
impl StandIn {
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().map(|c| c.clone()).unwrap_or_default()
    }
}
impl Shell for StandIn {
    fn open_external(&self, url: &str) {
        if let Ok(mut c) = self.calls.lock() {
            c.push(format!("open_external {url}"));
        }
    }
}

/// Which of the three it is
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// the first start: it cannot be closed or skipped; each page's button waits 3 s
    First,
    /// Settings → Show the tutorial again: a ✕, Esc closes it, the buttons don't wait
    Replay,
    /// the Soniox steps by themselves, over Settings, in Settings' language
    Soniox,
}

/// The pages, in their order: the language, five of explanation, then (from the last) the Soniox steps
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Language,
    What,
    Search,
    Images,
    Remote,
    Help,
    /// a Soniox step, 0 to 5
    Guide(usize),
}
impl Page {
    /// the tutorial's six pages, as the dots at their top count them
    pub const TOUR: [Page; 6] = [Page::Language, Page::What, Page::Search, Page::Images, Page::Remote, Page::Help];
    /// the next page of the tutorial (Continue)
    fn next(self) -> Option<Page> {
        match self {
            Page::What => Some(Page::Search),
            Page::Search => Some(Page::Images),
            Page::Images => Some(Page::Remote),
            Page::Remote => Some(Page::Help),
            _ => None,
        }
    }
    /// its place among the six (1 to 6) for the dots
    pub fn number(self) -> usize {
        Page::TOUR.iter().position(|p| *p == self).map_or(0, |i| i + 1)
    }
}

/// What a button (or a key) does: the page's buttons in their order are its keyboard's stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// the ✕ (opened again, or the Soniox steps)
    Close,
    /// the first page's two languages
    Pick(Lang),
    /// the page's main button: Continue, Start, Next, Done, Back to the tutorial (the last step)
    Go,
    /// Help's "Need help setting up Soniox? Press here", and the steps' bar
    Guide(usize),
    /// the steps' Back
    Prev,
    /// the steps' "Back to the tutorial" at the top
    Tour,
    /// "Open soniox.com"
    Site,
    /// "Write to the developer"
    Write,
}

#[derive(Debug, Clone)]
pub enum Message {
    Act(Act),
    /// the clock of the button's wait
    Tick(Instant),
    /// a key pressed in a window
    Key(window::Id, Key, Modifiers),
    /// the pointer came onto a button, or left it
    Hover(Act, bool),
    /// the server's answer to a setting saved
    Saved(Result<Value, String>),
    /// what the speech model is doing (`GET /api/model`): the line about the model on this computer
    Model(Result<Value, String>),
    /// its window is there, or came onto a screen of another scale: a line is one point of that screen
    Seen(Seen),
}

/// What the program does for it
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// It is finished and gone from the screen (`over` draws only what is below it now). What it saved goes on.
    Done,
    /// "Write to the developer" (the Soniox steps): over the console, Settings opens at its form (the page's
    /// `window.open('/settings#feedback')`); over Settings, Settings opens its form (`WriteToDeveloper`). The steps
    /// alone close first (`Done` comes with it).
    WriteToDeveloper,
    /// A setting could not be saved: the console says so in its banner ("Could not save the setting: …", as the page's
    /// saveSettings did).
    NotSaved(String),
}

pub struct Welcome {
    client: Client,
    shell: Arc<dyn Shell>,
    kind: Kind,
    lang: Option<Lang>,
    page: Page,
    /// the main button is off until then (and shows the seconds left)
    wait_until: Option<Instant>,
    left: u64,
    /// the Soniox steps were opened from Help: Start does not wait when Help comes back
    help_read: bool,
    model: Option<Value>,
    /// The button the keyboard is on, and whether that shows (a gold ring: `:focus-visible`). As the browser had it: each
    /// page puts the keyboard on its button by itself, and the ring stays as it was; a click on another button hides it, one
    /// on the button that has it does not; a key shows it. So it is there at the first start (nothing was clicked before),
    /// until another button than the one waiting is clicked.
    focus: Option<Act>,
    ring: bool,
    /// the button under the pointer (its :hover look)
    hover: Option<Act>,
    window: Option<window::Id>,
    /// the scale of its window's screen, once it is known
    scale: Option<f32>,
    up: bool,
    saved: Vec<Value>,
    /// the Soniox step's picture, decoded when its page opens (and let go when the welcome is finished)
    shot: Option<(usize, iced::widget::image::Handle)>,
}

/// A blocking call on its own thread, its answer as a future (the interface thread never waits).
fn off<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> impl std::future::Future<Output = Option<T>> {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    let _ = std::thread::Builder::new().name("aca-welcome-call".into()).spawn(move || {
        let _ = tx.send(f());
    });
    async move { rx.await.ok() }
}

/// The settings say the welcome was not read to the end yet (app.js: `settings.welcomeSeen === false`).
pub fn owed(settings: &Value) -> bool {
    settings.get("welcomeSeen") == Some(&Value::Bool(false))
}

impl Welcome {
    /// The first start's welcome, from the language page; and its one request (the speech model's state).
    pub fn first(client: Client, shell: Arc<dyn Shell>) -> (Welcome, Task<Message>) {
        Welcome::open(Kind::First, None, client, shell)
    }
    /// The tutorial again (Settings → Show the tutorial again): from the language page, with a ✕, no waits.
    pub fn replay(client: Client, shell: Arc<dyn Shell>) -> (Welcome, Task<Message>) {
        Welcome::open(Kind::Replay, None, client, shell)
    }
    /// The Soniox steps alone, in Settings' language.
    pub fn soniox(client: Client, shell: Arc<dyn Shell>, lang: Lang) -> (Welcome, Task<Message>) {
        Welcome::open(Kind::Soniox, Some(lang), client, shell)
    }

    fn open(kind: Kind, lang: Option<Lang>, client: Client, shell: Arc<dyn Shell>) -> (Welcome, Task<Message>) {
        let mut w = Welcome {
            client,
            shell,
            kind,
            lang,
            page: Page::Language,
            wait_until: None,
            left: 0,
            help_read: false,
            model: None,
            focus: None,
            ring: kind == Kind::First,
            hover: None,
            window: None,
            scale: None,
            up: true,
            saved: Vec::new(),
            shot: None,
        };
        if kind == Kind::Soniox {
            w.go_to(Page::Guide(0));
            return (w, Task::none());
        }
        w.go_to(Page::Language);
        let c = w.client.clone();
        let t = Task::perform(off(move || c.get("/api/model")), |r| Message::Model(r.unwrap_or_else(|| Err(aca_client::NO_ANSWER.into()))));
        (w, t)
    }

    /// Keys from this window only (the program's windows share one stream of keys).
    pub fn in_window(&mut self, id: window::Id) {
        self.window = Some(id);
    }

    // ---- what the program and the tests read ----

    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn page(&self) -> Page {
        self.page
    }
    /// the language picked (None on the first page of the tutorial)
    pub fn lang(&self) -> Option<Lang> {
        self.lang
    }
    /// It is on the screen (not finished)
    pub fn is_up(&self) -> bool {
        self.up
    }
    /// It has a ✕ and Esc closes it (opened again from Settings, or the Soniox steps)
    pub fn closable(&self) -> bool {
        self.kind != Kind::First
    }
    /// The seconds still shown on the main button (0: it can be pressed)
    pub fn waiting(&self) -> u64 {
        if self.wait_until.is_some() { self.left } else { 0 }
    }
    /// What was sent to /api/settings, in order (tests)
    pub fn saved(&self) -> &[Value] {
        &self.saved
    }
    /// The button the keyboard is on
    pub fn focused(&self) -> Option<Act> {
        self.focus
    }
    /// …and it shows (a gold ring, or the button lit)
    pub fn ring_shows(&self) -> bool {
        self.ring && self.focus.is_some()
    }

    /// The page's buttons that can be pressed now, in their order (the keyboard goes through them with Tab).
    pub fn acts(&self) -> Vec<Act> {
        let mut v = Vec::new();
        let x = self.closable();
        match self.page {
            Page::Language => {
                if x {
                    v.push(Act::Close);
                }
                v.extend([Act::Pick(Lang::En), Act::Pick(Lang::Ar)]);
            }
            Page::Guide(i) => {
                if self.kind != Kind::Soniox {
                    v.push(Act::Tour);
                }
                if x {
                    v.push(Act::Close);
                }
                v.extend((0..GUIDE_STEPS).map(Act::Guide));
                v.push(Act::Write);
                v.push(if i == 0 { Act::Site } else { Act::Prev });
                v.push(Act::Go);
            }
            p => {
                if x {
                    v.push(Act::Close);
                }
                if p == Page::Help {
                    v.push(Act::Guide(0));
                }
                if self.wait_until.is_none() {
                    v.push(Act::Go);
                }
            }
        }
        v
    }

    fn arabic(&self) -> bool {
        self.lang == Some(Lang::Ar)
    }

    /// The scrolled page's name (the tutorial over the console and the Soniox steps over Settings can both be up)
    pub(crate) fn sheet_id(&self) -> widget::Id {
        widget::Id::new(if self.kind == Kind::Soniox { "welcome-steps" } else { "welcome-page" })
    }
    /// A page higher than its window: from its top (`top`), or down to its end.
    fn scrolled(&self, top: bool) -> Task<Message> {
        iced::advanced::widget::operate(widgets::IntoView { id: self.sheet_id(), top })
    }
    /// Where on its page the keyboard's button is: at the top (true), at the end, or on the last line, which is always there
    fn focus_is_at_top(&self) -> Option<bool> {
        match self.focus {
            Some(Act::Close | Act::Tour | Act::Pick(_)) => Some(true),
            Some(Act::Guide(_)) => Some(matches!(self.page, Page::Guide(_))),
            _ => None,
        }
    }

    // ---- moving between pages ----

    fn go_to(&mut self, p: Page) {
        if let Some(s) = self.scale {
            set_scale(s);
        }
        self.page = p;
        self.shot = match p {
            Page::Guide(i) => view::shot(i).map(|h| (i, h)),
            _ => None,
        };
        // (each page of explanation waits at the first start; opened again it does not; Start does not wait after the
        // Soniox steps were opened from it)
        let wait = self.kind == Kind::First
            && matches!(p, Page::What | Page::Search | Page::Images | Page::Remote | Page::Help)
            && !(p == Page::Help && self.help_read);
        if wait {
            self.wait_until = Some(Instant::now() + WAIT);
            self.left = WAIT.as_secs();
            self.focus = None;
        } else {
            self.wait_until = None;
            self.left = 0;
            self.focus = Some(if p == Page::Language { Act::Pick(Lang::En) } else { Act::Go });
        }
        // (a button that is still there under the pointer keeps its look: Back, clicked again and again)
        let acts = self.acts();
        self.hover = self.hover.filter(|h| acts.contains(h));
    }

    fn save(&mut self, key: &str, value: Value) -> Task<Message> {
        let body = json!({ key: value });
        self.saved.push(body.clone());
        let c = self.client.clone();
        Task::perform(off(move || c.post("/api/settings", &body)), |r| Message::Saved(r.unwrap_or_else(|| Err(aca_client::NO_ANSWER.into()))))
    }

    /// finish(): gone at once; at the first start `welcomeSeen` is saved (the language was saved when it was picked)
    fn finish(&mut self) -> (Task<Message>, Vec<Outcome>) {
        self.up = false;
        self.shot = None;
        self.wait_until = None;
        self.focus = None;
        let t = if self.kind == Kind::First { self.save("welcomeSeen", Value::Bool(true)) } else { Task::none() };
        (t, vec![Outcome::Done])
    }

    fn act(&mut self, a: Act) -> (Task<Message>, Vec<Outcome>) {
        let none = (Task::none(), Vec::new());
        match a {
            Act::Close if self.closable() => self.finish(),
            Act::Pick(l) if self.page == Page::Language => {
                // (the console behind follows the saved uiLang at once: the server's 'settings' event)
                self.lang = Some(l);
                let t = self.save("uiLang", json!(if l == Lang::Ar { "ar" } else { "en" }));
                self.go_to(Page::What);
                (t, Vec::new())
            }
            Act::Go if self.wait_until.is_none() => match self.page {
                Page::Help => self.finish(),
                Page::Guide(i) if i + 1 < GUIDE_STEPS => {
                    self.go_to(Page::Guide(i + 1));
                    none
                }
                Page::Guide(_) if self.kind == Kind::Soniox => self.finish(),
                Page::Guide(_) => {
                    self.go_to(Page::Help);
                    none
                }
                p => {
                    if let Some(n) = p.next() {
                        self.go_to(n);
                    }
                    none
                }
            },
            Act::Guide(k) if k < GUIDE_STEPS && matches!(self.page, Page::Help | Page::Guide(_)) => {
                self.help_read = true;
                self.go_to(Page::Guide(k));
                none
            }
            Act::Prev => {
                if let Page::Guide(i) = self.page
                    && i > 0
                {
                    self.go_to(Page::Guide(i - 1));
                }
                none
            }
            Act::Tour if matches!(self.page, Page::Guide(_)) && self.kind != Kind::Soniox => {
                self.go_to(Page::Help);
                none
            }
            Act::Site if self.page == Page::Guide(0) => {
                self.shell.open_external(SONIOX_SITE);
                none
            }
            Act::Write if matches!(self.page, Page::Guide(_)) => {
                if self.kind == Kind::Soniox {
                    let (t, mut out) = self.finish();
                    out.push(Outcome::WriteToDeveloper);
                    (t, out)
                } else {
                    (Task::none(), vec![Outcome::WriteToDeveloper])
                }
            }
            _ => none,
        }
    }

    fn key(&mut self, id: window::Id, k: Key, m: Modifiers) -> (Task<Message>, Vec<Outcome>) {
        if self.window.is_some_and(|w| w != id) {
            return (Task::none(), Vec::new());
        }
        match k {
            Key::Named(Named::Escape) if self.closable() => self.finish(),
            Key::Named(Named::Tab) => {
                // (the keyboard stays in the box: from the last button back to the first)
                self.ring = true;
                let acts = self.acts();
                if !acts.is_empty() {
                    let at = self.focus.and_then(|f| acts.iter().position(|a| *a == f));
                    let i = match (at, m.shift()) {
                        (Some(i), false) => (i + 1) % acts.len(),
                        (Some(i), true) => (i + acts.len() - 1) % acts.len(),
                        (None, false) => 0,
                        (None, true) => acts.len() - 1,
                    };
                    self.focus = Some(acts[i]);
                }
                (Task::none(), Vec::new())
            }
            Key::Named(Named::Enter | Named::Space) => match self.focus.filter(|f| self.acts().contains(f)) {
                Some(a) => {
                    self.ring = true;
                    self.act(a)
                }
                None => (Task::none(), Vec::new()),
            },
            _ => (Task::none(), Vec::new()),
        }
    }

    pub fn update(&mut self, m: Message) -> (Task<Message>, Vec<Outcome>) {
        let (page, focus) = (self.page, self.focus);
        let (mut t, out) = self.on(m);
        if self.up && self.page != page {
            t = Task::batch([t, self.scrolled(true)]);
        }
        if let Some(top) = self.focus_is_at_top()
            && self.up
            && self.page == page
            && self.focus != focus
        {
            t = Task::batch([t, self.scrolled(top)]);
        }
        (t, out)
    }

    fn on(&mut self, m: Message) -> (Task<Message>, Vec<Outcome>) {
        let none = (Task::none(), Vec::new());
        match m {
            Message::Saved(Err(e)) => (Task::none(), vec![Outcome::NotSaved(e)]),
            Message::Saved(Ok(_)) => none,
            Message::Model(r) => {
                self.model = r.ok();
                none
            }
            _ if !self.up => none,
            Message::Seen(Seen::First) => {
                let ask = |id: window::Id| window::scale_factor(id).map(|s| Message::Seen(Seen::Scale(s)));
                (self.window.map_or_else(|| window::latest().and_then(window::scale_factor).map(|s| Message::Seen(Seen::Scale(s))), ask), Vec::new())
            }
            Message::Seen(Seen::Scale(s)) => {
                if self.scale.replace(s) != Some(s) {
                    // (as many points as this screen shows of the step's picture)
                    set_scale(s);
                    self.shot = self.shot.take().and_then(|(i, _)| view::shot(i).map(|h| (i, h)));
                }
                none
            }
            Message::Seen(Seen::Size(_)) => none,
            Message::Act(a) => {
                if self.focus != Some(a) && self.acts().contains(&a) {
                    self.focus = Some(a);
                    self.ring = false;
                }
                let r = self.act(a);
                if self.up && self.focus.is_none() && self.wait_until.is_none() {
                    self.focus = Some(Act::Go);
                }
                r
            }
            Message::Tick(now) => {
                if let Some(u) = self.wait_until {
                    if now >= u {
                        // (the button on, and the keyboard on it: btn.focus())
                        self.wait_until = None;
                        self.left = 0;
                        self.focus = Some(Act::Go);
                    } else {
                        self.left = (u - now).as_secs_f64().ceil() as u64;
                    }
                }
                none
            }
            Message::Key(id, k, mods) => self.key(id, k, mods),
            Message::Hover(a, on) => {
                if on {
                    self.hover = Some(a);
                } else if self.hover == Some(a) {
                    self.hover = None;
                }
                none
            }
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        if !self.up {
            return Subscription::none();
        }
        let keys = iced::event::listen_with(|e, _, id| match e {
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => Some(Message::Key(id, key, modifiers)),
            _ => None,
        });
        if self.wait_until.is_some() {
            Subscription::batch([keys, iced::time::every(Duration::from_millis(200)).map(Message::Tick)])
        } else {
            keys
        }
    }

    /// The screen below with the welcome over it (darkened, no click reaches it), or the screen alone once finished.
    pub fn over<'a, M: 'a>(&'a self, below: Element<'a, M>, f: impl Fn(Message) -> M + 'a) -> Element<'a, M> {
        if !self.up {
            return below;
        }
        iced::widget::stack![below, self.view().map(f)].into()
    }

    /// The model on this computer listens (Automatic or On this PC, with the model here): the line that says so
    /// (nanoNote; the line about a download is gone: the model comes with the app).
    pub fn model_line(&self) -> bool {
        let Some(m) = self.model.as_ref() else { return false };
        let nano_auto = m.get("nano").and_then(|n| n.get("auto")).is_some_and(|v| v.as_bool() == Some(true));
        let provider = m.get("provider").and_then(Value::as_str).unwrap_or("");
        let ready = m.get("ready").and_then(Value::as_bool) == Some(true) || m.get("state").and_then(Value::as_str) == Some("done");
        nano_auto && m.get("which").and_then(Value::as_str) == Some("nano") && matches!(provider, "auto" | "local") && ready
    }
}

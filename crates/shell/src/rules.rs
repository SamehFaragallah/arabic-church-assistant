//! The screen rules of the old electron/main.js as plain functions: given the screens, the settings and what is open,
//! they answer with what to do (`Act`). No windows and no calls to the system here: the program does what they say.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// JS Math.round (halves go up)
pub fn js_round(x: f64) -> i32 {
    (x + 0.5).floor() as i32
}

/// A rectangle in the platform's window units (Windows: physical pixels; a Mac: points).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect { x, y, width, height }
    }
    fn area_with(&self, o: &Rect) -> i64 {
        let w = (self.x + self.width).min(o.x + o.width) - self.x.max(o.x);
        let h = (self.y + self.height).min(o.y + o.height) - self.y.max(o.y);
        if w <= 0 || h <= 0 { 0 } else { w as i64 * h as i64 }
    }
    fn distance(&self, px: f64, py: f64) -> f64 {
        let dx = (self.x as f64 - px).max(0.0).max(px - (self.x + self.width) as f64);
        let dy = (self.y as f64 - py).max(0.0).max(py - (self.y + self.height) as f64);
        (dx * dx + dy * dy).sqrt()
    }
}

/// A screen of this computer (Electron's Display).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Screen {
    /// the system's lasting id for it (settings.displayId)
    pub id: i64,
    /// the monitor's own name ("" when not known): Electron's label
    pub name: String,
    pub bounds: Rect,
    /// without the taskbar / the menu bar and the Dock
    pub work_area: Rect,
    /// its scale factor (Windows: its DPI / 96; a Mac: its backing scale)
    pub scale: f64,
    /// window units to a CSS pixel (Windows: the scale; a Mac: 1)
    pub dip: f64,
    pub primary: bool,
}

impl Screen {
    /// Its size in CSS pixels (Electron's d.size): what the labels and the number windows say.
    pub fn size(&self) -> (i64, i64) {
        let d = if self.dip > 0.0 { self.dip } else { 1.0 };
        ((self.bounds.width as f64 / d).round() as i64, (self.bounds.height as f64 / d).round() as i64)
    }
    /// CSS pixels to window units on this screen
    pub fn px(&self, css: f64) -> i32 {
        js_round(css * if self.dip > 0.0 { self.dip } else { 1.0 })
    }
}

/// The main screen (screen.getPrimaryDisplay()), else the first.
pub fn primary(screens: &[Screen]) -> Option<&Screen> {
    screens.iter().find(|s| s.primary).or(screens.first())
}

/// screen.getDisplayMatching(rect): the screen the rectangle overlaps most, else the nearest to its middle.
pub fn matching<'a>(screens: &'a [Screen], r: &Rect) -> Option<&'a Screen> {
    let mut best: Option<(&Screen, i64)> = None;
    for s in screens {
        let a = s.bounds.area_with(r);
        if a > 0 && best.is_none_or(|(_, b)| a > b) {
            best = Some((s, a));
        }
    }
    if let Some((s, _)) = best {
        return Some(s);
    }
    let (cx, cy) = (r.x as f64 + r.width as f64 / 2.0, r.y as f64 + r.height as f64 / 2.0);
    let mut near: Option<(&Screen, f64)> = None;
    for s in screens {
        let d = s.bounds.distance(cx, cy);
        if near.is_none_or(|(_, b)| d < b) {
            near = Some((s, d));
        }
    }
    near.map(|(s, _)| s)
}

/// A window as the rules see it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Win {
    pub rect: Rect,
    pub full_screen: bool,
    pub minimized: bool,
    pub maximized: bool,
    /// its inside, without its frame, in window units (0 x 0: not known)
    pub inside: (i32, i32),
}

/// The display's window: and whether it was made for a screen of its own (frameless, full screen) or not (vfOwn).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DisplayWin {
    pub win: Win,
    pub own: bool,
}

/// The app's windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Console,
    Settings,
    Display,
}

/// What the rules ask the program to do, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// win.setBounds(rect)
    Bounds(Kind, Rect),
    /// win.setFullScreen(on)
    FullScreen(Kind, bool),
    /// leaveFullScreen(win, then): out of full screen, then the rest once the window says it left (a Mac takes its
    /// time: an animation, out of the window's own Space), at most 1.5 s later
    LeaveFullScreen(Kind, Vec<Act>),
    /// maximize() / unmaximize()
    Maximize(Kind, bool),
    /// restore() a minimized window
    Restore(Kind),
    Focus(Kind),
    /// showInactive()
    ShowInactive(Kind),
    /// the projector was plugged in or out: the display's window is made again (framed or not)
    RemakeDisplay,
    /// placeDisplay() again (after the console moved)
    PlaceDisplay,
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Kind::Console => "the console",
            Kind::Settings => "Settings",
            Kind::Display => "the display",
        })
    }
}

/// What an act did, in words (the app log).
impl std::fmt::Display for Act {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Act::Bounds(k, r) => write!(f, "{k} to {},{} {}×{}", r.x, r.y, r.width, r.height),
            Act::FullScreen(k, on) => write!(f, "{k} {}", if *on { "full screen" } else { "out of full screen" }),
            Act::LeaveFullScreen(k, then) => {
                write!(f, "{k} out of full screen")?;
                for a in then {
                    write!(f, ", then {a}")?;
                }
                Ok(())
            }
            Act::Maximize(k, on) => write!(f, "{k} {}", if *on { "maximized" } else { "not maximized" }),
            Act::Restore(k) => write!(f, "{k} restored"),
            Act::Focus(k) => write!(f, "{k} given the keyboard"),
            Act::ShowInactive(k) => write!(f, "{k} shown"),
            Act::RemakeDisplay => f.write_str("the display made again"),
            Act::PlaceDisplay => f.write_str("the display placed"),
        }
    }
}

/// How long a Mac is given to leave full screen before the window is moved all the same.
pub const LEAVE_FULL_SCREEN: Duration = Duration::from_millis(1500);

/// A window leaving full screen, and what waits for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Leaving {
    pub kind: Kind,
    pub then: Vec<Act>,
    pub until: Instant,
}
impl Leaving {
    pub fn new(kind: Kind, then: Vec<Act>, now: Instant) -> Leaving {
        Leaving { kind, then, until: now + LEAVE_FULL_SCREEN }
    }
    /// The rest can go: the window said it left, or 1.5 s went by.
    pub fn ready(&self, now: Instant, left: bool) -> bool {
        left || now >= self.until
    }
}

/// A screen as Display options and Settings list them (main.js displays()).
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenRow {
    pub id: i64,
    /// numbered from the left, as "Show each screen's number" shows them
    pub number: u32,
    pub primary: bool,
    pub width: i64,
    pub height: i64,
    /// "<name or Screen n> — 1920×1080 (main screen)"
    pub label: String,
    pub bounds: Rect,
    /// the controls are on it / the display is on it (or goes there when it opens)
    pub console: bool,
    pub display: bool,
}

/// The windows' sizes and words (main.js)
pub const TITLE: &str = "Arabic Church Assistant";
pub const SETTINGS_TITLE: &str = "Arabic Church Assistant — Settings";
pub const DISPLAY_TITLE: &str = "Arabic Church Assistant — Display";
/// the console: at most this big (CSS px), centred on its screen, then maximized; never smaller than the minimum
pub const CONSOLE_MAX: (f64, f64) = (1560.0, 980.0);
/// (980 x 640 in the old app. A 1080p laptop at 200 %, or 1366 x 768 at 125 %, has less height than that: the window was
/// taller than its screen. 22 Dec 2026: the narrow layouts work from here up)
pub const CONSOLE_MIN: (f32, f32) = (900.0, 480.0);
pub const SETTINGS_SIZE: (f32, f32) = (1280.0, 900.0);
pub const SETTINGS_MIN: (f32, f32) = (860.0, 480.0);
/// YouTube's sign-in: Google's page
pub const SIGN_IN_SIZE: (f64, f64) = (960.0, 760.0);
pub const SIGN_IN_MIN: (f32, f32) = (520.0, 420.0);
/// the window that searches YouTube for a sound: what it found at the side, the video that is heard beside it
pub const SOUND_SIZE: (f64, f64) = (1240.0, 780.0);
pub const SOUND_MIN: (f32, f32) = (720.0, 460.0);
/// a window's own frame, at most (CSS px): its edges, its title
const FRAME: (f64, f64) = (16.0, 40.0);

/// The smallest a window's inside may be made on this screen: `min`, but never more than the screen has room for.
pub fn min_inside(s: &Screen, min: (f32, f32)) -> (f32, f32) {
    let k = if s.dip > 0.0 { s.dip } else { 1.0 };
    let room = |px: i32, frame: f64| ((px as f64 / k - frame) as f32).max(200.0);
    (min.0.min(room(s.work_area.width, FRAME.0)), min.1.min(room(s.work_area.height, FRAME.1)))
}
/// A window of this size (CSS px) in the middle of a screen, never larger than the screen has room for.
pub fn middle(s: &Screen, size: (f64, f64)) -> Rect {
    let wa = s.work_area;
    let (w, h) = (s.px(size.0).min(wa.width), s.px(size.1).min(wa.height));
    Rect::new(wa.x + js_round((wa.width - w) as f64 / 2.0), wa.y + js_round((wa.height - h) as f64 / 2.0), w, h)
}
/// each screen's number: 300 x 300, for three seconds
pub const NUMBER_SIZE: f64 = 300.0;
pub const NUMBERS_FOR: Duration = Duration::from_secs(3);
/// displayAutoOpen: the display opens a second and a half after the console
pub const AUTO_OPEN_AFTER: Duration = Duration::from_millis(1500);

/// What is open and chosen, as the rules need it.
#[derive(Debug, Clone, Copy)]
pub struct World<'a> {
    pub screens: &'a [Screen],
    pub console: Option<Win>,
    pub display: Option<DisplayWin>,
    /// settings.displayId and settings.consoleDisplayId ("" for Automatic)
    pub display_id: &'a str,
    pub console_display_id: &'a str,
    /// the server's screen is a video (the window is not made again under it)
    pub video: bool,
}

impl<'a> World<'a> {
    fn find(&self, id: &str) -> Option<&'a Screen> {
        if id.is_empty() {
            return None;
        }
        self.screens.iter().find(|d| d.id.to_string() == id)
    }
    /// The screen the console is on (the main screen while it is not open).
    pub fn console_screen(&self) -> Option<&'a Screen> {
        match &self.console {
            Some(w) => matching(self.screens, &w.rect).or_else(|| primary(self.screens)),
            None => primary(self.screens),
        }
    }
    /// targetDisplay(): the screen chosen in Settings, else the projector (a screen that isn't the main one or the
    /// console's), else one that isn't the console's, else the main one.
    pub fn target_display(&self) -> Option<&'a Screen> {
        if let Some(d) = self.find(self.display_id) {
            return Some(d);
        }
        let prim = primary(self.screens)?;
        let cons = self.console_screen().unwrap_or(prim);
        self.screens
            .iter()
            .find(|d| d.id != cons.id && d.id != prim.id)
            .or_else(|| self.screens.iter().find(|d| d.id != cons.id))
            .or(Some(prim))
    }
    /// displayOwnScreen(): the display's screen, and whether it is one of its own (the projector: full screen without
    /// a frame) or the console's (a normal window with a title bar, so it can be moved and resized).
    pub fn display_own_screen(&self) -> Option<(&'a Screen, bool)> {
        let d = self.target_display()?;
        let cons = self.console_screen()?;
        Some((d, d.id != cons.id))
    }
    /// displays(): the screens numbered from the left (then from the top), with where the controls and the display are.
    pub fn displays(&self) -> Vec<ScreenRow> {
        let Some(prim) = primary(self.screens) else { return vec![] };
        let mut all: Vec<&Screen> = self.screens.iter().collect();
        all.sort_by(|a, b| a.bounds.x.cmp(&b.bounds.x).then(a.bounds.y.cmp(&b.bounds.y)));
        let cons = self.console_screen().map_or(prim.id, |s| s.id);
        let disp = self
            .display
            .and_then(|d| matching(self.screens, &d.win.rect))
            .or_else(|| self.target_display())
            .map_or(prim.id, |s| s.id);
        all.iter()
            .enumerate()
            .map(|(i, d)| {
                let (w, h) = d.size();
                let name = if d.name.is_empty() { format!("Screen {}", i + 1) } else { d.name.clone() };
                let main = d.id == prim.id;
                ScreenRow {
                    id: d.id,
                    number: i as u32 + 1,
                    primary: main,
                    width: w,
                    height: h,
                    label: format!("{name} — {w}×{h}{}", if main { " (main screen)" } else { "" }),
                    bounds: d.bounds,
                    console: d.id == cons,
                    display: d.id == disp,
                }
            })
            .collect()
    }
    /// The console's size on a screen: at most 1560 x 980, in the middle of its work area (it is then maximized).
    pub fn console_rect(s: &Screen) -> Rect {
        middle(s, CONSOLE_MAX)
    }
    /// createConsole(): on the screen chosen for the controls (Display options) when it is there, else the main one.
    pub fn console_start(&self) -> Option<Rect> {
        let on = self.find(self.console_display_id).or_else(|| primary(self.screens))?;
        Some(World::console_rect(on))
    }
    /// placeConsole(id): the controls to another screen, maximized there (the display then goes where it should). None
    /// when the console is not open or the screen is not there (the page was told false).
    pub fn place_console(&self, id: &str) -> Option<Vec<Act>> {
        let c = self.console?;
        let d = self.find(id)?;
        let mut acts = Vec::new();
        if c.full_screen {
            acts.push(Act::FullScreen(Kind::Console, false));
        }
        if c.minimized {
            acts.push(Act::Restore(Kind::Console));
        }
        acts.push(Act::Maximize(Kind::Console, false));
        acts.push(Act::Bounds(Kind::Console, World::console_rect(d)));
        acts.push(Act::Maximize(Kind::Console, true));
        acts.push(Act::Focus(Kind::Console));
        acts.push(Act::PlaceDisplay);
        Some(acts)
    }
    /// The console back on its own screen after a change of the screens moved it (Windows moves the windows of a screen
    /// that drops out): maximized there, without taking the keyboard from whatever has it. None: not open, minimized
    /// (left to Windows), or the screen is not there.
    pub fn return_console(&self, id: i64) -> Option<Vec<Act>> {
        let c = self.console?;
        let d = self.screens.iter().find(|s| s.id == id)?;
        if c.minimized {
            return None;
        }
        let mut acts = Vec::new();
        if c.full_screen {
            acts.push(Act::FullScreen(Kind::Console, false));
        }
        acts.push(Act::Maximize(Kind::Console, false));
        acts.push(Act::Bounds(Kind::Console, World::console_rect(d)));
        acts.push(Act::Maximize(Kind::Console, true));
        Some(acts)
    }
    /// placeDisplay(): the display where it should be.
    pub fn place_display(&self) -> Vec<Act> {
        let Some(dw) = self.display else { return vec![] };
        let Some((d, own)) = self.display_own_screen() else { return vec![] };
        // projector plugged in or out: make the window again (not under a video: it would start again)
        if own != dw.own && !self.video {
            return vec![Act::RemakeDisplay];
        }
        let win = dw.win;
        let here = matching(self.screens, &win.rect).is_some_and(|s| s.id == d.id);
        let go = if own {
            // Full screen on its own screen already: left as it is. (This used to leave full screen and go back in every
            // time. On a Mac that takes the window out of its own Space and back, which the Mac then tells as a change of
            // the screens, which placed the display again: 3.4.28 on a Mac with a projector went round that every second
            // and the console was stuck, 13 Dec 2026.) But not one that no longer fills it: a projector that took another
            // resolution, or was moved in the system's arrangement (24 Dec 2026).
            if here && win.full_screen && fills(&win.rect, &d.bounds) {
                return vec![];
            }
            vec![Act::Bounds(Kind::Display, d.bounds), Act::FullScreen(Kind::Display, true)]
        } else {
            let wa = d.work_area;
            let w = js_round(wa.width as f64 * 0.5);
            let h = js_round(w as f64 * 9.0 / 16.0);
            vec![Act::Bounds(Kind::Display, Rect::new(wa.x + wa.width - w - d.px(20.0), wa.y + d.px(20.0), w, h))]
        };
        if win.full_screen { vec![Act::LeaveFullScreen(Kind::Display, go)] } else { go }
    }
    /// openDisplay(): already open: placed and shown (without taking the focus). Else None: a new window, framed when it
    /// shares the console's screen (`open_display_spec`).
    pub fn reopen_display(&self) -> Option<Vec<Act>> {
        self.display?;
        let mut a = self.place_display();
        a.push(Act::ShowInactive(Kind::Display));
        Some(a)
    }
    /// A new display window: whether it is on a screen of its own (no frame) and the note for the log.
    pub fn open_display_spec(&self) -> (bool, &'static str) {
        let own = self.display_own_screen().is_some_and(|(_, o)| o);
        (
            own,
            if own {
                "The display window was opened (full screen on its own screen)."
            } else {
                "The display window was opened (in a window: there is one screen)."
            },
        )
    }
    /// showScreenNumbers(): a 300 x 300 window in the middle of each screen.
    pub fn screen_numbers(&self) -> Vec<NumberWin> {
        self.displays()
            .into_iter()
            .filter_map(|row| {
                let d = self.screens.iter().find(|s| s.id == row.id)?;
                let (w, h) = (d.px(NUMBER_SIZE), d.px(NUMBER_SIZE));
                let b = d.bounds;
                Some(NumberWin {
                    screen: d.id,
                    number: row.number,
                    rect: Rect::new(b.x + js_round((b.width - w) as f64 / 2.0), b.y + js_round((b.height - h) as f64 / 2.0), w, h),
                    size: format!("{}×{}", row.width, row.height),
                })
            })
            .collect()
    }
}

/// One screen's number window.
#[derive(Debug, Clone, PartialEq)]
pub struct NumberWin {
    pub screen: i64,
    pub number: u32,
    pub rect: Rect,
    /// "1920×1080"
    pub size: String,
}

// ------------------------------------------------------------------ screens coming, going and changing

/// screensKey(): what counts as a change of the screens (ids, places, sizes, scales; not work areas).
pub fn screens_key(screens: &[Screen]) -> String {
    let mut k: Vec<String> = screens
        .iter()
        .map(|d| format!("{}:{},{},{}x{}@{}", d.id, d.bounds.x, d.bounds.y, d.bounds.width, d.bounds.height, d.scale))
        .collect();
    k.sort();
    k.join("|")
}

/// What the system would have said between two lists of the screens (Electron's display-added, display-removed and
/// display-metrics-changed with what changed): one reason each.
pub fn reports(old: &[Screen], new: &[Screen]) -> Vec<String> {
    let mut out = Vec::new();
    for d in new {
        if !old.iter().any(|o| o.id == d.id) {
            out.push("one plugged in".to_string());
        }
    }
    for o in old {
        if !new.iter().any(|d| d.id == o.id) {
            out.push("one taken out".to_string());
        }
    }
    for d in new {
        let Some(o) = old.iter().find(|o| o.id == d.id) else { continue };
        let mut changed = Vec::new();
        if o.bounds != d.bounds {
            changed.push("bounds");
        }
        if o.work_area != d.work_area {
            changed.push("workArea");
        }
        if o.scale != d.scale {
            changed.push("scaleFactor");
        }
        if !changed.is_empty() || o.primary != d.primary || o.name != d.name {
            out.push(if changed.is_empty() { "its size".to_string() } else { changed.join(", ") });
        }
    }
    out
}

/// Reports that come within this of each other are taken as one.
pub const SETTLE: Duration = Duration::from_millis(800);
/// More than `MOST_CHANGES` changes in this: the display is left where it is until they settle.
pub const CHANGES_WINDOW: Duration = Duration::from_secs(20);
pub const MOST_CHANGES: usize = 4;
/// Quiet for this long after them, and they have settled: the display is placed once more (24 Dec 2026: nothing did, and it
/// stayed where the last change had left it until the next one; the old app's rule too).
pub const CALM: Duration = Duration::from_secs(5);

/// The display follows the projector being plugged in or out, only when the screens themselves changed: one plugged in
/// or out, moved, or another size or scale. A Mac also tells of a change when only a screen's work area changes, as
/// when a full-screen window hides that screen's menu bar: the display's own full screen then set this going round
/// every second (13 Dec 2026). Reports that come together are taken as one; and if the screens still change over and
/// over (more than four times in 20 seconds), the display is left where it is until they settle: `CALM` after the last.
#[derive(Debug, Clone)]
pub struct ScreenWatch {
    last: String,
    due: Option<(Instant, String)>,
    placed: Vec<Instant>,
    /// after many changes: when they count as settled
    calm: Option<Instant>,
}

/// What a settled report comes to.
#[derive(Debug, Clone, PartialEq)]
pub enum Watch {
    /// nothing changed but a work area (the menu bar or the Dock), or nothing was due
    Nothing,
    /// the screens keep changing: the display is left where it is (the note once), the console told the state
    Settling(Option<String>),
    /// placeDisplay(), the console told the state and the screens as they are now; the note for the log
    Changed(String),
}

impl ScreenWatch {
    pub fn new(screens: &[Screen]) -> ScreenWatch {
        ScreenWatch { last: screens_key(screens), due: None, placed: Vec::new(), calm: None }
    }
    /// replace(why): clearTimeout + setTimeout(800 ms)
    pub fn report(&mut self, now: Instant, why: &str) {
        self.due = Some((now + SETTLE, why.to_string()));
    }
    pub fn due(&self) -> Option<Instant> {
        self.due.as_ref().map(|d| d.0).or(self.calm)
    }
    /// Something else was left because of them (the console's screen given up on): looked at again once they have settled.
    pub fn again(&mut self, now: Instant) {
        self.calm = Some(now + CALM);
    }
    /// The screens are as they were, but a window is not where it belongs: whether it is put back now, or once they have
    /// settled. (Counted like a change: whatever moves it, this does not go round.)
    pub fn put_back(&mut self, now: Instant) -> bool {
        self.placed.push(now);
        let still = !self.storming(now);
        if !still {
            self.again(now);
        }
        still
    }
    /// The screens are changing over and over (more than four times in 20 s): things are left where they are.
    pub fn storming(&self, now: Instant) -> bool {
        self.placed.iter().filter(|t| now.saturating_duration_since(**t) < CHANGES_WINDOW).count() > MOST_CHANGES
    }
    /// The timer: once due, the screens as they are now.
    pub fn fire(&mut self, now: Instant, screens: &[Screen]) -> Watch {
        let Some((at, why)) = self.due.clone() else {
            if self.calm.is_some_and(|c| c <= now) {
                self.calm = None;
                return Watch::Changed("The screens have settled: the display goes where it should.".to_string());
            }
            return Watch::Nothing;
        };
        if now < at {
            return Watch::Nothing;
        }
        self.due = None;
        let k = screens_key(screens);
        if k == self.last {
            return Watch::Nothing;
        }
        self.last = k;
        self.placed.retain(|t| now.saturating_duration_since(*t) < CHANGES_WINDOW);
        self.placed.push(now);
        self.calm = None;
        if self.placed.len() > MOST_CHANGES {
            self.again(now);
            let note = (self.placed.len() == MOST_CHANGES + 1)
                .then(|| "The screens keep changing: the display is left where it is until they settle.".to_string());
            return Watch::Settling(note);
        }
        Watch::Changed(format!("The screens changed ({why}): the display goes where it should."))
    }
}

// ------------------------------------------------------------------ a screen that drops out for a moment

/// How long a change that took the console's own screen away is held back. 21 Dec 2026, 5:30 PM: as the display went
/// full screen on the second screen, Windows reported the main screen (the console's) gone for about 3 s and moved the
/// console to the second screen; when the main screen came back, the old rule (the display goes to a screen that is not
/// the console's) put the display full screen on the operator's screen and left the console on the projector.
pub const HOLD: Duration = Duration::from_secs(8);

/// What a settled change of the screens comes to (after `ScreenWatch` said `Changed`).
#[derive(Debug, Clone, PartialEq)]
pub enum Settled {
    /// placeDisplay(), as before; first the console back on its own screen (that id) when a change left it elsewhere
    Place { console_to: Option<i64>, note: String },
    /// the console's own screen is gone: nothing is moved until `until`, or until that screen is back
    Hold { until: Instant, note: String },
}

/// The arrangement made on purpose, and the screens it was made for: the screen the console belongs on (chosen at the
/// start, in Display options, or by the operator moving it while the screens were steady). A change of the screens that
/// takes that screen away is held for `HOLD` (a blip changes nothing); while it is there, the console is kept on it and
/// the display placed by the old rule, so a projector plugged in or out is followed as before.
#[derive(Debug, Clone, Default)]
pub struct Keeper {
    console: Option<i64>,
    screens: Vec<Screen>,
    /// the console's screen gone: when the hold ends, and whether the old rule has been let run since
    hold: Option<(Instant, bool)>,
}

/// a screen's name for the log ("Screen <id>" when it has none)
fn screen_name(screens: &[Screen], id: i64) -> String {
    match screens.iter().find(|s| s.id == id) {
        Some(s) if !s.name.is_empty() => s.name.clone(),
        _ => format!("screen {id}"),
    }
}

impl Keeper {
    pub fn new() -> Keeper {
        Keeper::default()
    }
    /// The console was put on this screen on purpose, with the screens as they are.
    pub fn made(&mut self, console: Option<i64>, screens: &[Screen]) {
        self.console = console;
        self.screens = screens.to_vec();
        self.hold = None;
    }
    /// The screen the console belongs on.
    pub fn console(&self) -> Option<i64> {
        self.console
    }
    /// The screens the arrangement was made for.
    pub fn screens(&self) -> &[Screen] {
        &self.screens
    }
    /// The console's screen is gone (held, or held and given up on).
    pub fn waiting(&self) -> bool {
        self.hold.is_some()
    }
    /// When the running hold ends (the timer).
    pub fn due(&self) -> Option<Instant> {
        self.hold.filter(|h| !h.1).map(|h| h.0)
    }
    /// A settled change of the screens. `console_on`: the screen the console is on now (None: not open or minimized).
    pub fn settled(&mut self, now: Instant, screens: &[Screen], console_on: Option<i64>) -> Settled {
        let Some(id) = self.console else {
            return Settled::Place { console_to: None, note: "The display goes where it should.".into() };
        };
        let name = screen_name(&self.screens, id);
        if !screens.iter().any(|s| s.id == id) {
            let (until, gave_up) = *self.hold.get_or_insert((now + HOLD, false));
            if now < until && !gave_up {
                return Settled::Hold {
                    until,
                    note: format!("{name}, the console's screen, is gone: nothing is moved for {} s, in case it comes back.", HOLD.as_secs()),
                };
            }
            self.hold = Some((until, true));
            return Settled::Place { console_to: None, note: format!("{name}, the console's screen, is still gone: the display goes where it should.") };
        }
        let back = self.hold.take().is_some();
        // the arrangement is now for these screens (a projector plugged in or out with the console's screen still there)
        self.screens = screens.to_vec();
        let console_to = console_on.filter(|on| *on != id).map(|_| id);
        let note = match (back, console_to.is_some()) {
            (true, true) => format!("{name}, the console's screen, is back: the console goes back on it, the display where it should."),
            (true, false) => format!("{name}, the console's screen, is back: the display goes where it should."),
            (false, true) => format!("The console was moved off {name} by the change: it goes back; the display where it should."),
            (false, false) => "The display goes where it should.".into(),
        };
        Settled::Place { console_to, note }
    }
    /// The hold ran out with the console's screen still gone: the old rule now (once).
    pub fn expired(&mut self, now: Instant, screens: &[Screen]) -> Option<Settled> {
        let (until, gave_up) = self.hold?;
        if gave_up || now < until {
            return None;
        }
        let id = self.console?;
        if screens.iter().any(|s| s.id == id) {
            return None;
        }
        self.hold = Some((until, true));
        let name = screen_name(&self.screens, id);
        Some(Settled::Place {
            console_to: None,
            note: format!("{name}, the console's screen, has not come back in {} s: the display goes where it should.", HOLD.as_secs()),
        })
    }
}

/// The screens in words for the log: "MAG321UX OLED 3840×2160 at 0,0 150 % main; VG259QM 1920×1080 at 3840,535 100 %".
pub fn describe(screens: &[Screen]) -> String {
    if screens.is_empty() {
        return "none".into();
    }
    screens
        .iter()
        .map(|s| {
            let b = s.bounds;
            let name = if s.name.is_empty() { format!("screen {}", s.id) } else { s.name.clone() };
            format!("{name} {}×{} at {},{} {} %{}", b.width, b.height, b.x, b.y, (s.scale * 100.0).round(), if s.primary { " main" } else { "" })
        })
        .collect::<Vec<_>>()
        .join("; ")
}

// ------------------------------------------------------------------ how the display fills a screen of its own

/// How the display fills a screen of its own. Composed is the way on Windows (the most tested; the screen drops once
/// blamed on winit's full screen were the screens waking from sleep at a made-up key press, 21 Dec 2026, NOTES.md);
/// `ACA_DISPLAY_WINDOW=fullscreen` brings the other back to compare. And on a Mac, where winit's full screen is the Mac's
/// own (a Space: platform/mac.rs has why not).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayWay {
    /// winit's full screen: borderless, exactly the screen's rectangle, marked full screen for the taskbar
    FullScreen,
    /// a borderless window that is not winit's full screen and not exactly the screen's rectangle (`composed_rect`),
    /// marked full screen for the taskbar: neither Windows' compositor nor the graphics driver sees a full-screen program
    Composed,
}

impl Default for DisplayWay {
    /// Windows and a Mac: composed; elsewhere: full screen
    fn default() -> DisplayWay {
        if cfg!(any(windows, target_os = "macos")) { DisplayWay::Composed } else { DisplayWay::FullScreen }
    }
}

impl DisplayWay {
    /// `ACA_DISPLAY_WINDOW`: "composed" or "fullscreen"; else (unset, anything else) this system's own way
    pub fn from_env(v: Option<&str>) -> DisplayWay {
        match v.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("composed") => DisplayWay::Composed,
            Some("fullscreen") => DisplayWay::FullScreen,
            _ => DisplayWay::default(),
        }
    }
    pub fn name(&self) -> &'static str {
        match self {
            DisplayWay::FullScreen => "fullscreen",
            DisplayWay::Composed => "composed",
        }
    }
}

/// The window fills the screen (a pixel more or less on a side: `composed_rect`).
pub(crate) fn fills(w: &Rect, screen: &Rect) -> bool {
    let near = |a: i32, b: i32| (a - b).abs() <= 1;
    near(w.x, screen.x) && near(w.y, screen.y) && near(w.x + w.width, screen.x + screen.width) && near(w.y + w.height, screen.y + screen.height)
}

/// The composed display's rectangle: one pixel larger than the screen on a side where no other screen is (the bottom,
/// else the right, the left, the top; that pixel shows nowhere), so it covers the whole screen without being exactly
/// it; when every side touches another screen, one pixel short at the bottom.
pub fn composed_rect(s: &Screen, screens: &[Screen]) -> Rect {
    let b = s.bounds;
    let free = |strip: Rect| !screens.iter().any(|o| o.id != s.id && o.bounds.area_with(&strip) > 0);
    if free(Rect::new(b.x, b.y + b.height, b.width, 1)) {
        return Rect::new(b.x, b.y, b.width, b.height + 1);
    }
    if free(Rect::new(b.x + b.width, b.y, 1, b.height)) {
        return Rect::new(b.x, b.y, b.width + 1, b.height);
    }
    if free(Rect::new(b.x - 1, b.y, 1, b.height)) {
        return Rect::new(b.x - 1, b.y, b.width + 1, b.height);
    }
    if free(Rect::new(b.x, b.y - 1, b.width, 1)) {
        return Rect::new(b.x, b.y - 1, b.width, b.height + 1);
    }
    Rect::new(b.x, b.y, b.width, b.height - 1)
}

// ------------------------------------------------------------------ Display options

/// screenMode(mode): Windows' own Extend / Duplicate (what Win+P does) by its DisplaySwitch program: its argument, or
/// None (another mode, or not Windows).
pub fn screen_mode_arg(mode: &str, platform: &str) -> Option<&'static str> {
    if platform != "win32" {
        return None;
    }
    match mode {
        "extend" => Some("/extend"),
        "clone" => Some("/clone"),
        _ => None,
    }
}
pub fn screen_mode_note(mode: &str, arg: &str) -> String {
    format!("Screens: {} (Windows' DisplaySwitch {arg}).", if mode == "extend" { "Extend" } else { "Duplicate" })
}

// ------------------------------------------------------------------ quitting

/// How long the console's own "Quit?" has to say it is up before Windows' box is shown.
pub const QUIT_ACK: Duration = Duration::from_millis(1500);

/// What closing the console comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitAct {
    Nothing,
    /// the console's own question (the console is told whether it is listening)
    AskConsole(bool),
    /// the system's box (the console's page did not answer)
    NativeBox(bool),
    /// the console closes: the app quits
    Close,
}

/// Closing the console asks first, in the console's own look (8 Dec 2026, the user: "change the "Quit Arabic Church
/// Assistant" to something that looks better and built in"); Windows' own box only when the console does not answer.
#[derive(Debug, Clone, Default)]
pub struct QuitFlow {
    /// the console's question is up: when it was asked, whether it said so, listening
    asked: Option<(Instant, bool, bool)>,
    pub quitting: bool,
}

impl QuitFlow {
    /// The console's window is being closed (its close button, Alt+F4, the system).
    pub fn close_asked(&mut self, now: Instant, console_ready: bool, listening: bool) -> QuitAct {
        if self.quitting {
            return QuitAct::Close;
        }
        if !console_ready {
            return QuitAct::NativeBox(listening);
        }
        self.asked = Some((now, false, listening));
        QuitAct::AskConsole(listening)
    }
    /// vf:quit-ack: the console's question is up.
    pub fn ack(&mut self) {
        if let Some(a) = &mut self.asked {
            a.1 = true;
        }
    }
    pub fn due(&self) -> Option<Instant> {
        self.asked.filter(|a| !a.1).map(|a| a.0 + QUIT_ACK)
    }
    /// After 1.5 s without the console saying its question is up: the system's box.
    pub fn tick(&mut self, now: Instant) -> QuitAct {
        match self.asked {
            Some((at, false, listening)) if now >= at + QUIT_ACK => {
                self.asked = None;
                QuitAct::NativeBox(listening)
            }
            _ => QuitAct::Nothing,
        }
    }
    /// vf:quit-answer from the console.
    pub fn answer(&mut self, yes: bool) -> QuitAct {
        self.asked = None;
        if yes {
            self.quitting = true;
            QuitAct::Close
        } else {
            QuitAct::Nothing
        }
    }
    /// The system's box answered: 0 = "Quit Arabic Church Assistant".
    pub fn native_answer(&mut self, choice: usize) -> QuitAct {
        if choice == 0 {
            self.quitting = true;
            QuitAct::Close
        } else {
            QuitAct::Nothing
        }
    }
    /// Windows shutting down or signing out, the tray's Quit, a quit asked from this computer: no question.
    pub fn quit_now(&mut self) {
        self.quitting = true;
        self.asked = None;
    }
    pub fn asking(&self) -> bool {
        self.asked.is_some()
    }
}

/// The system's "Quit?" box (nativeAskQuit).
#[derive(Debug, Clone, PartialEq)]
pub struct NativeBox {
    pub title: &'static str,
    pub message: &'static str,
    pub detail: &'static str,
    pub buttons: [&'static str; 2],
    pub default_id: usize,
    pub cancel_id: usize,
}
pub fn native_box(listening: bool) -> NativeBox {
    NativeBox {
        title: TITLE,
        message: if listening { "Arabic Church Assistant is listening. Stop listening and quit?" } else { "Quit Arabic Church Assistant?" },
        detail: "The display window and the display links (OBS, other PCs) close too.",
        buttons: ["Quit Arabic Church Assistant", "Cancel"],
        default_id: if listening { 1 } else { 0 },
        cancel_id: 1,
    }
}

// ------------------------------------------------------------------ the PC kept awake, the tray

/// The PC must not go to sleep (or blank the projector) during a service: on while listening.
#[derive(Debug, Clone, Default)]
pub struct Awake {
    on: bool,
}
impl Awake {
    /// The speech engine's state: Some(on) when the blocker must start or stop.
    pub fn speech(&mut self, listening: bool) -> Option<bool> {
        if listening == self.on {
            return None;
        }
        self.on = listening;
        Some(listening)
    }
    pub fn on(&self) -> bool {
        self.on
    }
}

/// An item of the tray's menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayItem {
    ShowConsole,
    /// open or close the display (it is open)
    Display(bool),
    /// start or stop listening (it is listening)
    Listen(bool),
    Separator,
    Quit,
}
#[derive(Debug, Clone, PartialEq)]
pub struct TrayMenu {
    pub tooltip: String,
    pub items: Vec<(TrayItem, &'static str)>,
}
/// updateTray()
pub fn tray_menu(display_open: bool, listening: bool) -> TrayMenu {
    TrayMenu {
        tooltip: format!("{TITLE}{}", if listening { " — listening" } else { "" }),
        items: vec![
            (TrayItem::ShowConsole, "Show the console"),
            (TrayItem::Display(display_open), if display_open { "Close the display" } else { "Open the display" }),
            (TrayItem::Listen(listening), if listening { "Stop listening" } else { "Start listening" }),
            (TrayItem::Separator, ""),
            (TrayItem::Quit, "Quit Arabic Church Assistant"),
        ],
    }
}

// ------------------------------------------------------------------ what the pages may ask

/// vf:open-external: https links only.
pub fn external_ok(url: &str) -> bool {
    url.starts_with("https://")
}
/// vf:open-in-browser: one of the app's own pages (/^\/[\w\-/?=&.]*$/, not "//...").
pub fn app_path_ok(p: &str) -> bool {
    p.starts_with('/') && !p.starts_with("//") && p.chars().skip(1).all(|c| c.is_ascii_alphanumeric() || "_-/?=&.".contains(c))
}
/// vf:open-folder: history, logs, recordings (in the data folder), app, engine; else the app's folder.
pub fn folder(which: &str, data: &Path, root: &Path) -> PathBuf {
    match which {
        "history" => data.join("history"),
        "logs" => data.join("logs"),
        "recordings" => data.join("recordings"),
        "engine" => root.join("engine"),
        _ => root.to_path_buf(),
    }
}

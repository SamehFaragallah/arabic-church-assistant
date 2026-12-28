//! What the windows need of the system (Electron's `screen`, `dialog`, `shell`, `clipboard`, `powerSaveBlocker`,
//! `powerMonitor`, `Tray`), behind one trait: Windows (`windows.rs`), a Mac (`mac.rs`), and `Fake` for the tests (it
//! notes every call and shows nothing).
use crate::rules::{NativeBox, Rect, Screen, TrayItem, TrayMenu, Win};
use raw_window_handle::RawWindowHandle;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Grab, above, child_classes, close_window, frame_of, print_window, stand_in};
/// The self-check's other window, its order and closing: Windows only.
#[cfg(not(windows))]
pub fn stand_in(_r: Rect) -> Option<isize> {
    None
}
#[cfg(not(windows))]
pub fn close_window(_h: isize) {}
#[cfg(not(windows))]
pub fn frame_of(_h: isize) -> Option<(Rect, bool)> {
    None
}
#[cfg(not(windows))]
pub fn above(_a: isize, _b: isize) -> Option<bool> {
    None
}
/// A window's child windows' classes (the self-check: the video's view inside the display): none elsewhere.
#[cfg(not(windows))]
pub fn child_classes(_hwnd: isize) -> Vec<String> {
    vec![]
}
/// A window's client area as the system has it (Windows' PrintWindow), RGBA: none elsewhere.
#[cfg(not(windows))]
pub fn print_window(_hwnd: isize) -> Option<(u32, u32, Vec<u8>)> {
    None
}
/// The same, again and again (tv.rs): none elsewhere.
#[cfg(not(any(windows, target_os = "macos")))]
#[derive(Default)]
pub struct Grab;
#[cfg(not(any(windows, target_os = "macos")))]
impl Grab {
    pub fn take(&mut self, _hwnd: isize) -> Option<(u32, u32, &[u8])> {
        None
    }
}
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
mod mac_picture;
#[cfg(target_os = "macos")]
pub use mac_picture::Grab;

/// A window's number, for the calls that take one (Windows: its HWND; a Mac: its content view).
pub fn number_of(h: RawWindowHandle) -> Option<isize> {
    match h {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        RawWindowHandle::AppKit(h) => Some(h.ns_view.as_ptr() as isize),
        _ => None,
    }
}

/// What a window kept from the keyboard tells the program (Windows: seen by the window itself).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptEvent {
    /// two clicks within the system's double-click time and distance
    DoubleClick,
    /// it was activated all the same (a click on a child of another process: the video's view)
    Activated,
    /// its maximize button was pressed (23 Dec 2026: the display then fills its screen, taskbar and title bar gone, not
    /// only the room Windows gives a maximized window)
    Maximize,
}

/// What the system asks of the whole program (a Mac: its menu bar, the Dock, the Mac shutting down).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppAsk {
    /// Quit from the menu bar (⌘Q) or the Dock: as the console's close button (it asks first)
    Quit,
    /// the app's icon in the Dock was clicked
    Show,
    /// Settings… in the menu bar (⌘,)
    Settings,
    /// the Mac is shutting down, or its person is logging out: everything is shut when this returns
    Ending,
}

/// One window shown live inside another by the system (`Platform::mirror`; dropping it takes it away).
pub trait Mirror {
    /// Where in the other window's inside, and which part of the shown one's inside (both in points); none: not seen.
    fn show(&self, at: Option<(Rect, Rect)>);
}

/// What a file dialog is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// Test with a recording or video (one file)
    Recording,
    /// the Images tab's Upload (several)
    Images,
    /// the Sounds tab's Add files (several; a video for its sound)
    Sounds,
    /// the Sounds tab's Import (what its Export made; a Mac: the folder its browser unpacked that into, too)
    SoundSet,
    /// Lyrics → Song database… (songs.db or a tasbe7na_db_….sqlite)
    SongDb,
}

/// What a "Save as" dialog is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveAs {
    /// History → Save as text…
    Text,
    /// the Sounds tab's Export
    Sounds,
}

/// The tray's icon while it is there (dropping it takes the icon away).
pub trait Tray: Send {
    /// the menu and the tooltip as they are now (updateTray)
    fn set(&self, menu: TrayMenu);
}

pub trait Platform: Send + Sync {
    /// "win32", "darwin" or "linux"
    fn name(&self) -> &'static str;
    /// Every screen, with its bounds, work area, scale and which is the main one.
    fn screens(&self) -> Vec<Screen>;
    /// A window exactly on `rect` (window units: physical pixels on Windows, where iced's logical positions go wrong
    /// with screens of different scales), without taking the focus.
    fn place(&self, window: RawWindowHandle, rect: Rect) -> bool;
    /// What the system says of a window: where it is, minimized, maximized (full screen is the program's own).
    fn window(&self, window: RawWindowHandle) -> Option<Win>;
    /// Windows' DisplaySwitch.exe with /extend or /clone (what Win+P does): false when it could not be started.
    fn display_switch(&self, arg: &str) -> bool;
    /// Keep the PC and its screens awake (powerSaveBlocker 'prevent-display-sleep'), or let them sleep again.
    fn keep_awake(&self, on: bool);
    /// A file dialog over the console (`owner`: its window's handle as a number): the files chosen, none if cancelled.
    fn pick(&self, owner: Option<isize>, what: Pick) -> Vec<PathBuf>;
    /// "Save as" with a name offered: where to (none: not now).
    fn save_as(&self, owner: Option<isize>, what: SaveAs, name: &str) -> Option<PathBuf>;
    /// A picture on the clipboard, as PNG.
    fn clipboard_png(&self) -> Option<Vec<u8>>;
    /// Text to the clipboard.
    fn copy_text(&self, text: &str) -> bool;
    /// A folder in Explorer / Finder, or a link in the PC's browser.
    fn open(&self, target: &str) -> bool;
    /// The system's "Quit?" box (blocks until answered): the button pressed (0 = quit).
    fn ask_quit(&self, owner: Option<isize>, b: &NativeBox) -> usize;
    /// The tray's icon with its menu; `on` gets what was chosen (a click on the icon: `ShowConsole`).
    fn tray(&self, menu: TrayMenu, on: Arc<dyn Fn(TrayItem) + Send + Sync>) -> Option<Box<dyn Tray>>;
    /// `on(true)` as the PC goes to sleep, `on(false)` as it wakes (powerMonitor 'suspend' / 'resume').
    fn on_sleep(&self, on: Arc<dyn Fn(bool) + Send + Sync>);
    /// A second copy lets the first bring its console to the front (Windows only lets the program in front do that).
    fn allow_foreground(&self) {}
    /// The window never takes the keyboard (`on`; Windows: its activation is refused however asked: shown, moved, full
    /// screen, clicked), or takes it again like any window (`!on`). On the window's own thread (`window::run`).
    /// False: not done.
    fn keep_from_keyboard(&self, _window: RawWindowHandle, _on: bool) -> bool {
        false
    }
    /// How many times a window kept from the keyboard was refused it (the journal).
    fn kept_from_keyboard(&self) -> usize {
        0
    }
    /// Tell the taskbar that a window fills its screen (the taskbar goes under it), or no longer does. A Mac: the window
    /// over that screen's menu bar and Dock; `own`: a screen of its own (else the only one, the console's). On its thread.
    fn mark_full_screen(&self, _window: RawWindowHandle, _on: bool, _own: bool) -> bool {
        false
    }
    /// The display's window, just made. Windows 11: no rounded corners and no border line drawn by the system around it; a
    /// Mac: its green button makes it large, as our own full screen, not one of the Mac's. On its thread.
    fn plain_edges(&self, _window: RawWindowHandle) {}
    /// The display's window is gone (a Mac: its menu bar and Dock back).
    fn display_gone(&self) {}
    /// A window over everything else of the program's, the full display too (the screens' numbers). On its thread.
    fn over_all(&self, _window: RawWindowHandle) {}
    /// What the system asks of the whole program; `on` may be called on the interface thread.
    fn on_app(&self, _on: Arc<dyn Fn(AppAsk) + Send + Sync>) {}
    /// A window with a web page a person types in is open (or no more): a Mac has cut, copy and paste there only from the
    /// menu bar's Edit.
    fn edit_menu(&self, _on: bool) {}
    /// The window `source` shown live in the window `dest` (`number_of`; both the program's own): Windows' own picture of
    /// a window (the taskbar's), drawn by the desktop over what `dest` draws; a Mac: the video's page in it. None: it could
    /// not.
    fn mirror(&self, _source: isize, _dest: isize) -> Option<Box<dyn Mirror>> {
        None
    }
    /// The system's double-click time in milliseconds.
    fn double_click_ms(&self) -> u64 {
        500
    }
    /// What windows kept from the keyboard tell (`on` from the window's own thread).
    fn on_kept(&self, _on: Arc<dyn Fn(KeptEvent) + Send + Sync>) {}
    /// The window asked to draw (Windows: its whole client area made invalid, so a paint comes).
    fn redraw(&self, _window: RawWindowHandle) {}
    /// For so long from now every window of the program is drawn although the mouse keeps moving in one of them (Windows
    /// would let the others wait until it rests). On the interface thread.
    fn draw_while_moving(&self, _long: std::time::Duration) {}
    /// The window to the front with the keyboard, the system's own way, never with made-up input (Windows: restored if
    /// minimized, SetForegroundWindow; refused when this program is not in front: left so). False: not done here (the
    /// program then uses iced's `gain_focus`, as on a Mac).
    fn bring_forward(&self, _window: RawWindowHandle) -> bool {
        false
    }
    /// The window to the top of the ordinary windows without the keyboard (Windows: HWND_TOP, SWP_NOACTIVATE), shown if it
    /// was hidden.
    fn raise(&self, _window: RawWindowHandle) -> bool {
        false
    }
    /// Whether the window is there to be seen, not hidden (a covered or a minimized one is there). None: not known.
    fn seen(&self, _window: RawWindowHandle) -> Option<bool> {
        None
    }
    /// The system's own word that the screens changed (Windows: WM_DISPLAYCHANGE, a work area changed), as it comes,
    /// from a thread of its own. False: none (the screens are still read every 1.5 s).
    fn screen_messages(&self, _on: Arc<dyn Fn(String) + Send + Sync>) -> bool {
        false
    }
    /// The screens in a few characters that are another when they changed, from any thread, where `screens` may only be
    /// read on the interface thread (a Mac). None: `screens` may be read anywhere.
    fn screens_mark(&self) -> Option<String> {
        None
    }
}

/// The system this program runs on.
pub fn system() -> Arc<dyn Platform> {
    #[cfg(windows)]
    {
        Arc::new(windows::Windows::default())
    }
    #[cfg(target_os = "macos")]
    {
        Arc::new(mac::Mac::default())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Arc::new(Fake::default())
    }
}

/// For tests: the screens it is given, every call noted ("place 1920,0 1280x720"), nothing shown.
#[derive(Default)]
pub struct Fake {
    pub screens: Mutex<Vec<Screen>>,
    pub calls: Mutex<Vec<String>>,
    /// what the file dialogs give
    pub picks: Mutex<Vec<PathBuf>>,
    /// the button the "Quit?" box answers with
    pub quit_choice: Mutex<usize>,
    pub clipboard: Mutex<Option<Vec<u8>>>,
    pub tray_menus: Arc<Mutex<Vec<TrayMenu>>>,
    /// what was done with the display's live picture
    pub mirrors: Arc<Mutex<Vec<String>>>,
    /// a Mac (else Windows)
    pub mac: bool,
}

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Fake {
    pub fn with(screens: Vec<Screen>) -> Fake {
        Fake { screens: Mutex::new(screens), ..Fake::default() }
    }
    pub fn set_screens(&self, s: Vec<Screen>) {
        *lk(&self.screens) = s;
    }
    pub fn calls(&self) -> Vec<String> {
        lk(&self.calls).clone()
    }
    pub fn take_calls(&self) -> Vec<String> {
        std::mem::take(&mut *lk(&self.calls))
    }
    fn note(&self, s: String) {
        lk(&self.calls).push(s);
    }
}

struct FakeMirror(Arc<Mutex<Vec<String>>>);
impl Mirror for FakeMirror {
    fn show(&self, at: Option<(Rect, Rect)>) {
        let r = |r: Rect| format!("{},{} {}x{}", r.x, r.y, r.width, r.height);
        lk(&self.0).push(at.map_or("mirror not seen".into(), |(a, b)| format!("mirror at {} of {}", r(a), r(b))));
    }
}
impl Drop for FakeMirror {
    fn drop(&mut self) {
        lk(&self.0).push("mirror gone".into());
    }
}
struct FakeTray(Arc<Mutex<Vec<TrayMenu>>>);
impl Tray for FakeTray {
    fn set(&self, menu: TrayMenu) {
        lk(&self.0).push(menu);
    }
}

impl Platform for Fake {
    fn name(&self) -> &'static str {
        if self.mac { "darwin" } else { "win32" }
    }
    fn screens(&self) -> Vec<Screen> {
        lk(&self.screens).clone()
    }
    fn place(&self, _w: RawWindowHandle, r: Rect) -> bool {
        self.note(format!("place {},{} {}x{}", r.x, r.y, r.width, r.height));
        true
    }
    fn window(&self, _w: RawWindowHandle) -> Option<Win> {
        None
    }
    fn display_switch(&self, arg: &str) -> bool {
        self.note(format!("DisplaySwitch {arg}"));
        true
    }
    fn keep_awake(&self, on: bool) {
        self.note(format!("keep_awake {on}"));
    }
    fn pick(&self, _o: Option<isize>, what: Pick) -> Vec<PathBuf> {
        self.note(format!("pick {what:?}"));
        lk(&self.picks).clone()
    }
    fn save_as(&self, _o: Option<isize>, what: SaveAs, name: &str) -> Option<PathBuf> {
        self.note(format!("save {what:?} {name}"));
        lk(&self.picks).first().cloned()
    }
    fn clipboard_png(&self) -> Option<Vec<u8>> {
        lk(&self.clipboard).clone()
    }
    fn copy_text(&self, text: &str) -> bool {
        self.note(format!("copy {text}"));
        true
    }
    fn open(&self, target: &str) -> bool {
        self.note(format!("open {target}"));
        true
    }
    fn ask_quit(&self, _o: Option<isize>, b: &NativeBox) -> usize {
        self.note(format!("ask_quit {}", b.message));
        *lk(&self.quit_choice)
    }
    fn tray(&self, menu: TrayMenu, _on: Arc<dyn Fn(TrayItem) + Send + Sync>) -> Option<Box<dyn Tray>> {
        lk(&self.tray_menus).push(menu);
        Some(Box::new(FakeTray(self.tray_menus.clone())))
    }
    fn on_sleep(&self, _on: Arc<dyn Fn(bool) + Send + Sync>) {
        self.note("on_sleep".into());
    }
    fn keep_from_keyboard(&self, _w: RawWindowHandle, on: bool) -> bool {
        self.note(format!("keep_from_keyboard {on}"));
        true
    }
    fn mark_full_screen(&self, _w: RawWindowHandle, on: bool, _own: bool) -> bool {
        self.note(format!("mark_full_screen {on}"));
        true
    }
    fn mirror(&self, source: isize, dest: isize) -> Option<Box<dyn Mirror>> {
        lk(&self.mirrors).push(format!("mirror {source} in {dest}"));
        Some(Box::new(FakeMirror(self.mirrors.clone())))
    }
}

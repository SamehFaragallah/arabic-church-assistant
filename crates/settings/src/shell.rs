//! What Settings asks of the desktop program and of the window it is in: the old page's `window.vfDesktop` (served by
//! electron/main.js), `window.close()`, the clipboard, `localStorage` and the welcome's Soniox steps. The program
//! implements `Shell`; `StandIn` answers plausibly for tests.
use aca_ui::i18n::Lang;
use std::collections::HashMap;
use std::sync::Mutex;

/// A screen of this computer, as main.js `displays()` gave it (left to right).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Screen {
    /// the system's id, as a string (settings.displayId)
    pub id: String,
    /// 1, 2, ... from the left
    pub number: u32,
    pub primary: bool,
    /// "<name or Screen n> — 1920×1080 (main screen)"
    pub label: String,
    /// the console (the controls) is on it
    pub console: bool,
    /// the display is on it, or goes there when it opens
    pub display: bool,
}

pub trait Shell: Send + Sync {
    /// The desktop program (the old `window.vfDesktop` was there). Off (a page in a browser): "Show the display on" and
    /// "Open the display when the app starts" are left out, the button says "← Back to the console", and a folder
    /// button says where the folder is.
    fn desktop(&self) -> bool {
        true
    }
    /// `vfDesktop.displays()`: every screen, left to right.
    fn displays(&self) -> Vec<Screen>;
    /// `vfDesktop.openFolder(which)`: "history", "logs" or "recordings" in the data folder (made if missing), shown in
    /// Explorer / Finder.
    fn open_folder(&self, which: &str);
    /// `vfDesktop.openInBrowser(path)`: one of the app's own pages ("/cast") in the computer's browser, at the app's
    /// own address (main.js let through only paths of `[\w\-/?=&.]`).
    fn open_in_browser(&self, path: &str);
    /// A link in the computer's browser (`<a target=_blank>`, `vfDesktop.openExternal`: https only): Soniox's console,
    /// api.esv.org, api.bible, the app's page on GitHub, a new version's download page.
    fn open_external(&self, url: &str);
    /// `navigator.clipboard.writeText`; false when it could not.
    fn copy(&self, text: &str) -> bool;
    /// `vfDesktop.showTutorial()`: Settings closes and the tutorial plays over the console.
    fn show_tutorial(&self);
    /// `ACAWelcome.show({ guide: 'soniox', lang })`: the Soniox steps, with pictures of Soniox's site, over Settings.
    /// Its "Write to the developer" sends `Message::WriteToDeveloper` to this screen.
    fn soniox_steps(&self, lang: Lang);
    /// YouTube's own sign-in (true) or sign-out (false), in a window of the program
    fn youtube_account(&self, _sign_in: bool) {}
    /// Windows' own sound settings, at its microphones (a driver's effects are turned off there)
    fn sound_panel(&self) {}
    /// `window.close()`: "Close settings" (the window Settings is in goes).
    fn close(&self);
    /// `localStorage.getItem` / `setItem` of this computer (the folded parts "vf-settings-folded", the email for an
    /// answer "vf-feedback-email").
    fn get_local(&self, key: &str) -> Option<String>;
    fn set_local(&self, key: &str, value: &str);
    /// The computer's system as the page saw it in its user agent: "darwin" for a Mac, else "win32".
    fn platform(&self) -> &'static str {
        if cfg!(target_os = "macos") { "darwin" } else { "win32" }
    }
}

/// Answers as a desktop program would, and notes every call ("open_folder logs", ...).
#[derive(Default)]
pub struct StandIn {
    pub calls: Mutex<Vec<String>>,
    pub screens: Vec<Screen>,
    pub browser: bool,
    pub mac: bool,
    pub local: Mutex<HashMap<String, String>>,
}

impl StandIn {
    /// Two screens: the laptop's and a projector.
    pub fn new() -> StandIn {
        let screen = |id: &str, n: u32, primary: bool, w: u32, h: u32| Screen {
            id: id.into(),
            number: n,
            primary,
            label: format!("Screen {n} — {w}×{h}{}", if primary { " (main screen)" } else { "" }),
            console: primary,
            display: !primary,
        };
        StandIn { screens: vec![screen("2528732444", 1, true, 1920, 1080), screen("2779098405", 2, false, 1280, 720)], ..Default::default() }
    }
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().map(|c| c.clone()).unwrap_or_default()
    }
    fn note(&self, s: String) {
        if let Ok(mut c) = self.calls.lock() {
            c.push(s);
        }
    }
}

impl Shell for StandIn {
    fn desktop(&self) -> bool {
        !self.browser
    }
    fn displays(&self) -> Vec<Screen> {
        self.note("displays".into());
        self.screens.clone()
    }
    fn open_folder(&self, which: &str) {
        self.note(format!("open_folder {which}"));
    }
    fn open_in_browser(&self, path: &str) {
        self.note(format!("open_in_browser {path}"));
    }
    fn open_external(&self, url: &str) {
        self.note(format!("open_external {url}"));
    }
    fn copy(&self, text: &str) -> bool {
        self.note(format!("copy {text}"));
        true
    }
    fn show_tutorial(&self) {
        self.note("show_tutorial".into());
    }
    fn soniox_steps(&self, lang: Lang) {
        self.note(format!("soniox_steps {}", if lang == Lang::Ar { "ar" } else { "en" }));
    }
    fn youtube_account(&self, sign_in: bool) {
        self.note(format!("youtube_account {}", if sign_in { "sign in" } else { "sign out" }));
    }
    fn sound_panel(&self) {
        self.note("sound_panel".into());
    }
    fn close(&self) {
        self.note("close".into());
    }
    fn get_local(&self, key: &str) -> Option<String> {
        self.local.lock().ok().and_then(|l| l.get(key).cloned())
    }
    fn set_local(&self, key: &str, value: &str) {
        self.note(format!("set_local {key} {value}"));
        if let Ok(mut l) = self.local.lock() {
            l.insert(key.into(), value.into());
        }
    }
    fn platform(&self) -> &'static str {
        if self.mac { "darwin" } else { "win32" }
    }
}

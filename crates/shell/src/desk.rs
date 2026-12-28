//! What the console and Settings ask of the program (their `Shell` traits: the old window.vfDesktop, window.open,
//! window.close, localStorage, the clipboard, file inputs). Called from any thread: what is quick is done here, the
//! rest goes to the program's interface thread as a `Cmd`.
use crate::platform::{Pick, Platform, SaveAs};
use crate::rules::{self, ScreenRow};
use aca_ui::i18n::Lang;
use iced::futures::channel::mpsc::UnboundedSender;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub(crate) fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the other threads ask of the interface thread.
#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    OpenDisplay,
    CloseDisplay,
    /// a double-click on the display (vf:display-fullscreen)
    ToggleFullScreen,
    /// the console's Display options: the display full screen, or a window again
    DisplayFull,
    /// a video's picture has come for the console's preview
    PreviewPicture,
    ConsoleTo(i64),
    ScreenNumbers,
    OpenSettings(String),
    CloseSettings,
    ShowTutorial,
    SonioxSteps(Lang),
    QuitAnswer(bool),
    /// the tray's click, a second copy started, a Mac's Dock
    ShowConsole,
    /// Quit from a Mac's menu bar or Dock: as the console's close button
    CloseAsked,
    /// the screens may have changed: read on the interface thread (a Mac)
    LookAtScreens,
    Listen(bool),
    /// quit without asking (the tray, a quit asked from this computer)
    Quit(String),
    /// the PC goes to sleep (true) or woke up
    Sleep(bool),
    /// the screens as they are now (only sent when they changed)
    Screens(Vec<crate::rules::Screen>),
    /// the system's own word that the screens changed (WM_DISPLAYCHANGE …), for the log
    ScreenMessage(String),
    /// what the video's view says (SEAM(video))
    Video(aca_video::VideoEvent),
    /// the console's "Sign in to YouTube", Settings' too and its "Sign out" (false), and what the page in that window says
    YoutubeAccount(bool),
    SignIn(aca_video::VideoEvent),
    /// the Sounds tab's "From YouTube": this video in a window of its own, and what the page in it says
    YoutubeSound(aca_console::SoundAsk),
    SoundPage(aca_video::VideoEvent),
    /// what a window kept from the keyboard says (a double-click, being activated)
    Kept(crate::platform::KeptEvent),
}

/// What the program keeps up to date for the other threads.
#[derive(Debug, Clone, Default)]
pub(crate) struct Snap {
    pub rows: Vec<ScreenRow>,
    pub display_open: bool,
    pub display_full: bool,
    pub console_hwnd: Option<isize>,
}

pub struct Desk {
    pub platform: Arc<dyn Platform>,
    pub tx: UnboundedSender<Cmd>,
    pub(crate) snap: Mutex<Snap>,
    pub base: String,
    pub data: PathBuf,
    pub root: PathBuf,
    pub offline: bool,
    pub log: Arc<dyn Fn(&str) + Send + Sync>,
    local: Mutex<Map<String, Value>>,
    thumbs: Mutex<HashMap<String, Option<Vec<u8>>>>,
}

/// the page-local values (localStorage), kept in the data folder
pub const LOCAL_FILE: &str = "local-storage.json";

impl Desk {
    pub fn new(platform: Arc<dyn Platform>, tx: UnboundedSender<Cmd>, base: &str, data: &Path, root: &Path, offline: bool, log: Arc<dyn Fn(&str) + Send + Sync>) -> Desk {
        let local = std::fs::read_to_string(data.join(LOCAL_FILE))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        Desk {
            platform,
            tx,
            snap: Mutex::new(Snap::default()),
            base: base.trim_end_matches('/').to_string(),
            data: data.to_path_buf(),
            root: root.to_path_buf(),
            offline,
            log,
            local: Mutex::new(local),
            thumbs: Mutex::new(HashMap::new()),
        }
    }
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.unbounded_send(c);
    }
    fn owner(&self) -> Option<isize> {
        lk(&self.snap).console_hwnd
    }
    fn folder(&self, which: &str) {
        let d = rules::folder(which, &self.data, &self.root);
        let _ = std::fs::create_dir_all(&d);
        self.platform.open(&d.to_string_lossy());
    }
    fn browser(&self, path: &str) {
        if rules::app_path_ok(path) {
            self.platform.open(&format!("{}{path}", self.base));
        }
    }
    fn external(&self, url: &str) {
        if rules::external_ok(url) {
            self.platform.open(url);
        }
    }
    fn save_local(&self, m: &Map<String, Value>) {
        let path = self.data.join(LOCAL_FILE);
        let tmp = self.data.join(format!("{LOCAL_FILE}.tmp"));
        let text = serde_json::to_string_pretty(&Value::Object(m.clone())).unwrap_or_default();
        if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// YouTube's pictures (at most this many kept in memory)
const THUMBS: usize = 400;

#[allow(deprecated)] // (ring's provider, as media and net)
fn agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        ureq::Agent::config_builder().http_status_as_error(false).proxy(None).tls_config(tls).timeout_global(Some(Duration::from_secs(8))).build().into()
    })
}

impl aca_console::Shell for Desk {
    fn platform(&self) -> &'static str {
        self.platform.name()
    }
    fn open_external(&self, url: &str) {
        self.external(url);
    }
    fn open_in_browser(&self, path: &str) {
        self.browser(path);
    }
    fn open_settings(&self, part: &str) {
        self.send(Cmd::OpenSettings(part.trim_start_matches('#').to_string()));
    }
    fn open_display(&self) {
        lk(&self.snap).display_open = true;
        self.send(Cmd::OpenDisplay);
    }
    fn close_display(&self) {
        lk(&self.snap).display_open = false;
        self.send(Cmd::CloseDisplay);
    }
    fn display_open(&self) -> bool {
        lk(&self.snap).display_open
    }
    fn display_full(&self) -> bool {
        lk(&self.snap).display_full
    }
    fn toggle_display_full(&self) {
        self.send(Cmd::DisplayFull);
    }
    fn displays(&self) -> Vec<aca_console::DisplayInfo> {
        lk(&self.snap)
            .rows
            .iter()
            .map(|r| aca_console::DisplayInfo {
                id: r.id,
                number: r.number as i64,
                label: r.label.clone(),
                width: r.width,
                height: r.height,
                primary: r.primary,
                console: r.console,
                display: r.display,
            })
            .collect()
    }
    fn console_to(&self, id: i64) {
        self.send(Cmd::ConsoleTo(id));
    }
    fn screen_mode(&self, mode: &str) -> bool {
        let Some(arg) = rules::screen_mode_arg(mode, self.platform.name()) else { return false };
        if !self.platform.display_switch(arg) {
            (self.log)(&format!("Screens: DisplaySwitch did not run ({arg})."));
        }
        (self.log)(&rules::screen_mode_note(mode, arg));
        true
    }
    fn show_screen_numbers(&self) {
        self.send(Cmd::ScreenNumbers);
    }
    fn open_folder(&self, which: &str) {
        self.folder(which);
    }
    fn pick_recording(&self) -> Option<PathBuf> {
        self.platform.pick(self.owner(), Pick::Recording).into_iter().next()
    }
    fn pick_images(&self) -> Vec<PathBuf> {
        self.platform.pick(self.owner(), Pick::Images)
    }
    fn pick_sounds(&self) -> Vec<PathBuf> {
        self.platform.pick(self.owner(), Pick::Sounds)
    }
    fn youtube_sound(&self, ask: aca_console::SoundAsk) {
        self.send(Cmd::YoutubeSound(ask));
    }
    fn pick_song_db(&self) -> Option<PathBuf> {
        self.platform.pick(self.owner(), Pick::SongDb).into_iter().next()
    }
    fn save_file(&self, name: &str, bytes: &[u8]) -> bool {
        self.platform.save_as(self.owner(), SaveAs::Text, name).is_some_and(|p| std::fs::write(p, bytes).is_ok())
    }
    fn place_for_sounds(&self, name: &str) -> Option<PathBuf> {
        self.platform.save_as(self.owner(), SaveAs::Sounds, name)
    }
    fn pick_sound_set(&self) -> Option<PathBuf> {
        self.platform.pick(self.owner(), Pick::SoundSet).into_iter().next()
    }
    fn clipboard_image(&self) -> Option<(String, Vec<u8>)> {
        // (a browser named a pasted picture "image.png")
        self.platform.clipboard_png().map(|png| ("image.png".to_string(), png))
    }
    fn video_thumb(&self, id: &str) -> Option<Vec<u8>> {
        if self.offline || id.is_empty() || id.len() > 20 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return None;
        }
        if let Some(t) = lk(&self.thumbs).get(id) {
            return t.clone();
        }
        let got = agent()
            .get(&format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
            .call()
            .ok()
            .filter(|r| r.status().as_u16() == 200)
            .and_then(|mut r| r.body_mut().with_config().limit(2 * 1024 * 1024).read_to_vec().ok());
        let mut t = lk(&self.thumbs);
        if t.len() >= THUMBS {
            t.clear();
        }
        t.insert(id.to_string(), got.clone());
        got
    }
    fn youtube_sign_in(&self) {
        self.send(Cmd::YoutubeAccount(true));
    }
    fn quit_answer(&self, yes: bool) {
        self.send(Cmd::QuitAnswer(yes));
    }
}

impl aca_settings::Shell for Desk {
    fn displays(&self) -> Vec<aca_settings::Screen> {
        lk(&self.snap)
            .rows
            .iter()
            .map(|r| aca_settings::Screen { id: r.id.to_string(), number: r.number, primary: r.primary, label: r.label.clone(), console: r.console, display: r.display })
            .collect()
    }
    fn open_folder(&self, which: &str) {
        self.folder(which);
    }
    fn open_in_browser(&self, path: &str) {
        self.browser(path);
    }
    fn open_external(&self, url: &str) {
        self.external(url);
    }
    fn copy(&self, text: &str) -> bool {
        self.platform.copy_text(text)
    }
    fn show_tutorial(&self) {
        self.send(Cmd::ShowTutorial);
    }
    fn youtube_account(&self, sign_in: bool) {
        self.send(Cmd::YoutubeAccount(sign_in));
    }
    fn sound_panel(&self) {
        // (the Recording page of Windows' Sound window: double-click the microphone, then Enhancements or Advanced)
        #[cfg(windows)]
        let _ = std::process::Command::new("rundll32.exe").args(["shell32.dll,Control_RunDLL", "mmsys.cpl,,1"]).spawn();
    }
    fn soniox_steps(&self, lang: Lang) {
        self.send(Cmd::SonioxSteps(lang));
    }
    fn close(&self) {
        self.send(Cmd::CloseSettings);
    }
    fn get_local(&self, key: &str) -> Option<String> {
        lk(&self.local).get(key).and_then(|v| v.as_str()).map(str::to_string)
    }
    fn set_local(&self, key: &str, value: &str) {
        let mut m = lk(&self.local);
        m.insert(key.to_string(), Value::String(value.to_string()));
        self.save_local(&m);
    }
    fn platform(&self) -> &'static str {
        if self.platform.name() == "darwin" { "darwin" } else { "win32" }
    }
}

/// What the welcome asks of the program: a link in the PC's browser (https only).
impl aca_welcome::Shell for Desk {
    fn open_external(&self, url: &str) {
        if rules::external_ok(url) {
            self.platform.open(url);
        }
    }
}

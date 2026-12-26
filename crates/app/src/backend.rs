//! The app without its windows: the parts started in the old order (settings, the speech engine, media, net, the parts
//! the server calls, then listening) and stopped cleanly. `--headless` runs one; the windowed program (`desktop`) runs the same.
use crate::folders::Folders;
use crate::instance::{self, APP_HEADER, Claim, Instance};
use crate::net::{Net, NetServices};
use crate::quiet::Quiet;
use crate::wiring;
use aca_host::{Host, Module, Request, Response};
use aca_media::{Media, Services};
use aca_server::{AppEvent, Server, StartOptions, Started};
use aca_speech_api::SpeechEngine;
use serde_json::{Value, json};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

pub(crate) fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Which speech engine listens.
pub enum SpeechChoice {
    /// The real one: this computer's microphones, the model in `engine\models`, Soniox.
    System,
    /// One that hears nothing (`--speech off`).
    Off,
    /// The real one with no sound devices (`--speech silent`): the model and the detectors on test recordings only;
    /// a microphone of silence, nothing played.
    Silent,
    /// The same without even that microphone (`--speech none`).
    NoMicrophone,
    /// One given by the caller (tests).
    Given(Arc<dyn SpeechEngine>),
}

pub struct Options {
    pub folders: Folders,
    /// Where to listen: every network (`0.0.0.0`: phones, OBS, other PCs), as the old app; `127.0.0.1` for tests.
    pub host: IpAddr,
    /// `PORT` (5050); 0: a free port
    pub port: u16,
    /// the next ports tried when it is in use or refused, before a free port from the system (10)
    pub port_tries: u16,
    /// the phone remote's HTTPS port (the port + 393: 5443)
    pub https: bool,
    /// the tunnel's own port (on 127.0.0.1, for cloudflared)
    pub tunnel: bool,
    pub speech: SpeechChoice,
    /// where media reaches YouTube, Google Fonts, the ESV and API.Bible
    pub services: Services,
    /// where net reaches Google's translator, the developer's server, GitHub and Cloudflare
    pub net: NetServices,
    /// this program may put updates in: it is the app folder's own (`Folders::updatable`), not a build
    pub updates: bool,
    /// run by the desktop program (the pages are told so)
    pub desktop: bool,
    /// one running copy for the data folder
    pub single: bool,
    /// The windowed program runs over this backend: it keeps the PC awake and opens the display itself (the backend
    /// then neither keeps awake nor notes the display's events as "running without windows").
    pub windows: bool,
    /// A second copy, just before it tells the first: the windowed program lets the first bring its console forward
    /// (Windows lets only the program in front do that).
    pub second_copy: Option<Box<dyn FnOnce() + Send>>,
}

/// A service address that answers nothing (nothing listens on port 9 of this computer): `--offline`.
pub const OFFLINE: &str = "http://127.0.0.1:9";

/// The lasting notice when the data folder cannot be written (the app unpacked into Program Files).
pub const READ_ONLY_NOTICE: &str = "The data folder can't be written to: nothing will be kept. Move the app out of Program Files.";

/// Soniox's address with `--offline` (21 Dec 2026: --offline pointed only media and net at nothing, so a test copy with
/// Soniox chosen and a key still reached the real, paid service).
pub const OFFLINE_SONIOX: &str = "ws://127.0.0.1:9/transcribe-websocket";

/// `--offline`: Soniox pointed at nothing as well (the engine says it is not answering, as with no internet), unless
/// `VF_SONIOX_URL` was set by hand. True when it set it. Call it before any other thread exists (it sets the environment).
pub fn soniox_offline() -> bool {
    if std::env::var_os("VF_SONIOX_URL").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    // SAFETY: called by main before any other thread runs (and by a test that is alone in its own process)
    unsafe { std::env::set_var("VF_SONIOX_URL", OFFLINE_SONIOX) };
    true
}

impl Options {
    /// As the old app started: `PORT` (5050) on every network (`ACA_HOST` for one address), the phone remote's https
    /// port, the tunnel's port, the real speech engine and services, one running copy.
    pub fn new(folders: Folders) -> Options {
        let host = std::env::var("ACA_HOST").ok().and_then(|h| h.trim().parse().ok()).unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
        let port = std::env::var("PORT").ok().and_then(|p| p.trim().parse().ok()).unwrap_or(5050);
        let updates = folders.updatable();
        Options { folders, host, port, port_tries: 10, https: true, tunnel: true, speech: SpeechChoice::System, services: Services::default(),
            net: NetServices::default(), updates, desktop: false, single: true, windows: false, second_copy: None }
    }
}

/// What the app's own routes and the program tell the windows (or the headless loop).
#[derive(Clone, Debug, PartialEq)]
pub enum Signal {
    /// Another copy was started on this data folder: this one comes to the front.
    SecondInstance,
    /// Quitting was asked (why).
    Quit(String),
}

#[derive(Default)]
pub(crate) struct Shared {
    quit: Mutex<Option<String>>,
    restart: AtomicBool,
    cv: Condvar,
    subs: Mutex<Vec<Sender<Signal>>>,
}
impl Shared {
    fn tell(&self, s: Signal) {
        lk(&self.subs).retain(|tx| tx.send(s.clone()).is_ok());
    }
    pub(crate) fn ask_quit(&self, why: &str) {
        let mut q = lk(&self.quit);
        if q.is_none() {
            *q = Some(why.to_string());
            drop(q);
            self.cv.notify_all();
            self.tell(Signal::Quit(why.to_string()));
        }
    }
}

/// Restart now (an update is ready; the old hub's `restart`): the app closes as usual and opens again, which puts the
/// update in. Only a program that may put updates in restarts (`Folders::updatable`).
fn restart_action(shared: &Arc<Shared>, server: &Arc<Server>, updates: bool) -> Arc<dyn Fn() + Send + Sync> {
    let (shared, server) = (Arc::downgrade(shared), Arc::downgrade(server));
    Arc::new(move || {
        let s = server.upgrade();
        if !updates {
            if let Some(s) = &s {
                s.log_line("app", "An update can't be put in by this program (not the app folder's own): not restarting.");
            }
            return;
        }
        if let Some(s) = &s {
            s.log_line("app", "Restarting to put the update in.");
        }
        if let Some(sh) = shared.upgrade() {
            sh.restart.store(true, Ordering::SeqCst);
            sh.ask_quit("restarting to put the update in");
        }
    })
}

/// The app's own routes: quitting, and a second copy saying it was started. Only from this computer, on its own port,
/// with the app's header (a page of another site cannot send that without asking first).
struct AppRoutes {
    shared: Arc<Shared>,
    server: Weak<Server>,
}
impl Module for AppRoutes {
    fn name(&self) -> &'static str {
        "app"
    }
    fn handle(&self, req: &Request) -> Option<Response> {
        let quit = match (req.method.as_str(), req.path.as_str()) {
            ("POST", "/api/app/quit") => true,
            ("POST", "/api/app/second-instance") => false,
            _ => return None,
        };
        let local = !req.outside && matches!(req.remote.as_str(), "127.0.0.1" | "::1" | "::ffff:127.0.0.1");
        if !local || req.header(APP_HEADER) != Some("1") {
            return Some(Response::error(403, "Only Arabic Church Assistant on this computer may ask that."));
        }
        if let Some(s) = self.server.upgrade() {
            s.log_line("app", if quit { "Quit was asked from this computer." } else { "Arabic Church Assistant was started again: it is already running." });
        }
        if quit {
            self.shared.ask_quit("asked from this computer");
        } else {
            self.shared.tell(Signal::SecondInstance);
        }
        Some(Response::ok(&json!({ "ok": true })))
    }
}

pub struct Backend {
    pub folders: Folders,
    pub server: Arc<Server>,
    /// The running app as its parts see it (the server).
    pub host: Arc<dyn Host>,
    pub speech: Arc<dyn SpeechEngine>,
    pub media: Arc<Media>,
    /// Translation, reports, the tunnel, updates (aca-net).
    pub net: Arc<Net>,
    /// The ports it listens on (the HTTP port may not be the one asked for: see `Options::port_tries`).
    pub ports: Started,
    pub listen_host: IpAddr,
    shared: Arc<Shared>,
    instance: Mutex<Option<Instance>>,
    stopped: Arc<AtomicBool>,
    /// held while stopping: a second caller (Windows ending the session as the windows close) waits until it is done
    stop_lock: Mutex<()>,
    windows: bool,
}

pub enum Start {
    Running(Backend),
    /// Another copy runs on this data folder (on this port): it was told, and this one ends.
    AlreadyRunning(Option<u16>),
}

impl Backend {
    pub fn start(o: Options) -> Result<Start, String> {
        let Options { folders, host, port, port_tries, https, tunnel, speech, services, net, updates, desktop, single, windows, second_copy } = o;
        let instance = if single {
            match instance::claim(&folders.data) {
                Ok(Claim::Mine(i)) => Some(i),
                Ok(Claim::Taken(p)) => {
                    if let Some(p) = p {
                        if let Some(f) = second_copy {
                            f();
                        }
                        instance::call_app(p, "/api/app/second-instance");
                    }
                    return Ok(Start::AlreadyRunning(p));
                }
                Err(e) => return Err(format!("Could not use the data folder {}: {e}", folders.data.display())),
            }
        } else {
            None
        };
        // (a run without sound devices opens no speakers either)
        let devices = matches!(speech, SpeechChoice::System);
        // the speech engine (the server gives it the settings as it starts it)
        let speech: Arc<dyn SpeechEngine> = match speech {
            SpeechChoice::System => {
                let mut parts = aca_speech::engine::Parts::system();
                parts.engine_dir = folders.root.join("engine");
                Arc::new(aca_speech::Speech::new(parts, aca_speech::speech::Waits::default()))
            }
            SpeechChoice::Off => Arc::new(Quiet::default()),
            choice @ (SpeechChoice::Silent | SpeechChoice::NoMicrophone) => {
                let mut parts = aca_speech::engine::Parts::system();
                parts.host = if matches!(choice, SpeechChoice::Silent) { Arc::new(crate::quiet::NoDevices) } else { Arc::new(crate::quiet::NoMicrophone) };
                parts.engine_dir = folders.root.join("engine");
                Arc::new(aca_speech::Speech::new(parts, aca_speech::speech::Waits::default()))
            }
            SpeechChoice::Given(s) => s,
        };
        // the settings (read, and written back cleaned), the plan, the month's paid listening
        let server = Server::new(&folders.root, &folders.data, speech.clone(), Vec::new());
        server.set_desktop(desktop);
        if instance.as_ref().is_some_and(Instance::read_only) {
            // (the server keeps the settings in memory when it cannot write them; logs, history and the rest are lost)
            server.log_line("app", &format!("The data folder {} can't be written to: nothing will be kept (the running lock is in {}).",
                folders.data.display(), instance::stand_in(&folders.data).display()));
            server.notice_with("data-folder", READ_ONLY_NOTICE, None, 0);
        }
        // media: the playlists, the video database, English, the song database, the fonts
        let media = Arc::new(Media::with(Arc::new(wiring::MediaHost(server.clone())), services));
        server.add_module(media.clone());
        // the sounds of the Sounds tab, and their speakers
        server.add_module(aca_sounds::Sounds::new(server.clone(), aca_sounds::Where::of(devices)));
        // the display's picture, for a TV
        server.add_module(Arc::new(crate::tv::Tv::default()));
        let shared = Arc::new(Shared::default());
        server.add_module(Arc::new(AppRoutes { shared: shared.clone(), server: Arc::downgrade(&server) }));
        // net: translation for the phones, reports, the tunnel, updates (an update was put in by `main` already)
        let net = Arc::new(Net::new(&server, &net, desktop, updates, restart_action(&shared, &server, updates)));
        server.add_module(net.clone());
        server.set_parts(wiring::parts(&media, &net));
        // listening; then, as the old server once it listened: the speech engine and the modules started
        let ports = server
            .start(StartOptions { host, port, port_tries, https_port: https.then(|| port.wrapping_add(393)), tunnel, speech: true })
            .map_err(|e| format!("Arabic Church Assistant could not start: {e}"))?;
        if let Some(i) = &instance {
            i.running_on(ports.port);
        }
        let stopped = Arc::new(AtomicBool::new(false));
        if !windows {
            keep_awake(server.subscribe_app(), stopped.clone(), Arc::downgrade(&server));
        }
        Ok(Start::Running(Backend { folders, host: server.clone(), server, speech, media, net, ports, listen_host: host, shared,
            instance: Mutex::new(instance), stopped, stop_lock: Mutex::new(()), windows }))
    }

    /// `http://localhost:<port>`: the console's address on this computer.
    pub fn url(&self) -> String {
        format!("http://localhost:{}", self.ports.port)
    }

    /// The lines the old `node server.js` printed once it listened.
    pub fn banner(&self) -> String {
        let url = self.url();
        let mut s = format!("\n==============================================\n  Arabic Church Assistant {}{}\n==============================================\n",
            aca_server::VERSION, if self.windows { "" } else { " (no windows)" });
        // (the old console's web page is only in the developer's folder, web-dev\; the program people get answers its bare
        // address with the phone remote)
        if self.folders.root.join("web-dev").join("index.html").is_file() {
            s += &format!("  Operator console : {url}\n");
        }
        s += &format!("  Display / OBS    : {url}/display\n  Phone remote     : {url}/remote\n");
        if self.listen_host.is_unspecified() {
            if let Some(ip) = aca_server::lan_addresses().first() {
                s += &format!("  From another PC  : http://{ip}:{}/display\n", self.ports.port);
            }
        }
        s += &format!("  Data folder      : {}\n", self.folders.data.display());
        s
    }

    /// Quitting asked (Ctrl+C, the app's quit route, the window).
    pub fn ask_quit(&self, why: &str) {
        self.shared.ask_quit(why);
    }
    /// Why quitting was asked, once it is (waits at most `d`).
    pub fn quit_asked(&self, d: Duration) -> Option<String> {
        let q = lk(&self.shared.quit);
        let (q, _) = self.shared.cv.wait_timeout_while(q, d, |q| q.is_none()).unwrap_or_else(|e| e.into_inner());
        q.clone()
    }
    /// Stopped (or stopping).
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }
    /// Quitting was asked to put an update in: the program starts again once stopped (`main`).
    pub fn restart_asked(&self) -> bool {
        self.shared.restart.load(Ordering::SeqCst)
    }
    /// A second copy started, quitting asked: for the windows.
    pub fn signals(&self) -> Receiver<Signal> {
        let (tx, rx) = channel();
        lk(&self.shared.subs).push(tx);
        rx
    }

    /// `shutdown()`, in the old order: the reports' last sender started (it waits for this program to end), the parts
    /// stopped (media writes what was waiting; net: the tunnel closed, no more update checks), the speech engine stopped
    /// and waited for (its recording closed), the ports closed, the translations kept, the log and the history written,
    /// the data folder let go.
    pub fn stop(&self) {
        let _one = lk(&self.stop_lock);
        if self.stopped.swap(true, Ordering::SeqCst) {
            return;
        }
        self.server.log_line("app", "Arabic Church Assistant is closing.");
        self.net.closing();
        self.server.stop();
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(4) && self.speech.status().get("running").and_then(Value::as_bool) == Some(true) {
            std::thread::sleep(Duration::from_millis(50));
        }
        self.net.translator.flush();
        self.server.flush();
        lk(&self.instance).take();
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The PC must not go to sleep (or blank the projector) while listening (Electron's `powerSaveBlocker`); the display's
/// window and the tray are the windowed program's.
fn keep_awake(rx: Receiver<AppEvent>, stopped: Arc<AtomicBool>, server: Weak<Server>) {
    std::thread::spawn(move || {
        let mut awake = false;
        loop {
            match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(AppEvent::Speech(st)) => {
                    let on = st.get("listening").and_then(Value::as_bool) == Some(true);
                    if on != awake {
                        awake = on;
                        stay_awake(on);
                    }
                }
                Ok(AppEvent::Display { action, .. }) => {
                    if let Some(s) = server.upgrade() {
                        s.log_line("app", &format!("The display ({action}) is the windowed program's: running without windows."));
                    }
                }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if stopped.load(Ordering::SeqCst) {
                break;
            }
        }
        if awake {
            stay_awake(false);
        }
    });
}

#[cfg(windows)]
fn stay_awake(on: bool) {
    use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
    // (kept while this thread lives, until it says otherwise)
    unsafe {
        SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS });
    }
}
#[cfg(not(windows))]
fn stay_awake(_on: bool) {
    // A Mac: `caffeinate`, or IOPMAssertion, when the windowed program comes.
}

//! The windowed program (electron/main.js's part over the server): the backend started as the desktop program, the
//! console's automatic part (aca-brain) over a client of the program's own server, and what the windows (aca-shell)
//! are given: the commands from the backend's signals and the display route, the log, sleep, quitting. Nothing here
//! opens a window: `main` hands `shell_options` to `aca_shell::run`.
use crate::backend::{Backend, Options, Signal};
use aca_server::AppEvent;
use aca_shell::Command;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// The windows' own switches from the command line.
#[derive(Debug, Clone, Default)]
pub struct Windowed {
    /// `--window-test <folder>`: the shell's self-check (pictures of the windows and windows.json there, then quit)
    pub window_test: Option<PathBuf>,
    /// `--no-display`: the display window never opens
    pub no_display: bool,
    /// `--offline`: no YouTube pictures either
    pub offline: bool,
}

/// What listening says when the PC goes to sleep (main.js `listenOffForSleep`).
pub const SLEEP_MESSAGE: &str = if cfg!(target_os = "macos") {
    "Listening stopped when the Mac went to sleep. Press Listen to start again."
} else {
    "Listening stopped when the PC went to sleep. Press Listen to start again."
};

/// The backend's options for the windowed program: `desktop` (the pages are told; an update found is downloaded and
/// staged, and put in by `main` at the next start: only by the app folder's own program, `Folders::updatable`, never
/// one cargo built), the PC kept awake and the display opened by the windows, and a second copy on the same data
/// folder lets the first bring its console forward before telling it.
pub fn backend_options(mut o: Options) -> Options {
    o.desktop = true;
    o.windows = true;
    o.second_copy = Some(Box::new(|| aca_shell::platform::system().allow_foreground()));
    o
}

/// The backend's signals as the windows' commands: another copy started -> the console forward; quitting asked (the
/// quit route, Ctrl+C in a terminal, Restart now, Windows ending the session) -> the windows close without asking.
pub fn signal_command(s: Signal) -> Command {
    match s {
        Signal::SecondInstance => Command::SecondInstance,
        Signal::Quit(why) => Command::Quit(why),
    }
}

/// main.js hub 'display' (`POST /api/app/display {action}`): close closes it, anything else opens it.
pub fn display_command(e: &AppEvent) -> Option<Command> {
    match e {
        AppEvent::Display { action, .. } => Some(if action == "close" { Command::CloseDisplay } else { Command::OpenDisplay }),
        _ => None,
    }
}

fn forward<T: Send + 'static>(rx: Receiver<T>, tx: Sender<Command>, f: impl Fn(T) -> Option<Command> + Send + 'static) {
    std::thread::spawn(move || {
        for x in rx {
            if let Some(c) = f(x) {
                if tx.send(c).is_err() {
                    break;
                }
            }
        }
    });
}

/// What the windows are given (the shell's notes, "What `app` needs").
pub fn shell_options(b: &Arc<Backend>, w: &Windowed) -> aca_shell::Options {
    // (127.0.0.1, not localhost: localhost may try IPv6 first)
    let base = format!("http://127.0.0.1:{}", b.ports.port);
    let source: Arc<dyn aca_brain::Source> = Arc::new(aca_client::Client::new(&base));
    let brain = aca_brain::AutoBrain::new(Some(source));
    let mut o = aca_shell::Options::new(&base, b.folders.root.clone(), b.folders.data.clone(), Box::new(brain));
    o.version = aca_server::VERSION.to_string();
    let (tx, rx) = channel();
    forward(b.signals(), tx.clone(), |s| Some(signal_command(s)));
    forward(b.server.subscribe_app(), tx, |e| display_command(&e));
    o.commands = Some(rx);
    let s = b.server.clone();
    o.log = Some(Arc::new(move |m: &str| s.log_line("app", m)));
    let s = b.server.clone();
    o.on_sleep = Some(Arc::new(move || {
        s.listen_off_for_sleep(Some(SLEEP_MESSAGE));
    }));
    let bq = b.clone();
    o.on_quit = Some(Box::new(move || bq.stop()));
    o.window_test = w.window_test.clone();
    o.no_display = w.no_display;
    o.offline = w.offline;
    o
}

/// Ctrl+C or the terminal closing (a program started from a terminal joins its console): quitting asked, as with
/// `--headless`. Ends once quitting is asked or the backend has stopped.
pub fn watch_ctrl_c(b: &Arc<Backend>) {
    let w = Arc::downgrade(b);
    std::thread::spawn(move || {
        while let Some(b) = w.upgrade() {
            if b.is_stopped() || b.quit_asked(Duration::from_millis(200)).is_some() {
                break;
            }
            if let Some(why) = crate::signals::asked() {
                b.ask_quit(why);
            }
        }
    });
}

/// Windows signing out or shutting down (main.js: 'session-end', quit without asking): the windows are told to close
/// and the app is stopped before Windows ends the program (it waits for this). Keep the watch while the windows run.
pub fn watch_session_end(b: &Arc<Backend>) -> Option<crate::session::Watch> {
    let w = Arc::downgrade(b);
    crate::session::watch(Arc::new(move |why: &'static str| {
        if let Some(b) = w.upgrade() {
            b.server.log_line("app", &format!("{why}: Arabic Church Assistant closes."));
            b.ask_quit(why);
            b.stop();
        }
    }))
}

/// main.js `dialog.showErrorBox`: the windowed program could not start (it has no console to say so in).
pub fn error_box(text: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW};
        let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let (t, c) = (w(text), w("Arabic Church Assistant"));
        unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONERROR | MB_SETFOREGROUND) };
    }
    #[cfg(target_os = "macos")]
    {
        // (not checked on a Mac)
        let q = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!("display alert \"Arabic Church Assistant\" message \"{}\" as critical", q(text));
        let _ = std::process::Command::new("osascript").arg("-e").arg(script).status();
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    eprintln!("{text}");
}

#![cfg_attr(windows, windows_subsystem = "windows")]
//! Arabic Church Assistant: the console, the display on the projector and Settings (aca-shell) over the backend; or
//! without windows (`--headless`) until Ctrl+C, the console closing or the app's own quit route (`POST /api/app/quit`
//! from this computer with the header `x-aca-app: 1`).
//!
//!   arabic-church-assistant [--headless] [--data <folder>] [--root <folder>] [--port <n>] [--host <address>]
//!                           [--speech off|silent|none] [--offline] [--window-test <folder>] [--no-display]
//!
//! --data: the data folder (as `VF_DATA_DIR`); --root: the app's folder (as `ACA_ROOT`); --port: as `PORT` (5050);
//! --host: the address to listen on (as `ACA_HOST`; every network by default, as the old app); --speech off: a speech
//! engine that hears nothing (no microphone, no model); --speech silent: the real engine (the model, the detectors)
//! with no sound devices (a microphone of silence; test recordings read, never played); --speech none: that, as on a
//! computer without any microphone; --offline: no service on the internet is reached (YouTube,
//! Google Fonts, the ESV, API.Bible, Google's translator, the developer's server, GitHub, Cloudflare).
//!
//! --window-test: the windows' self-check (pictures of each window and windows.json into the folder, then it quits);
//! --no-display: the display window never opens. (Both are the windows' own: not with --headless.)
//!
//! On Windows it is a Windows program: a double click opens no console window; started from a terminal it prints there
//! (`terminal`).
//!
//! Started again by the running app as the reports' sender (`--send-reports <data folder> ...`, detached), it only
//! sends and ends: nothing else is opened.
use aca_app::{Backend, Folders, NetServices, OFFLINE, Options, SpeechChoice, Start, Terminal, desktop, signals, terminal};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const USE: &str = "Use: arabic-church-assistant [--headless] [--data <folder>] [--root <folder>] [--port <n>] [--host <address>] [--speech off|silent|none] [--offline] [--window-test <folder>] [--no-display]";

struct Args {
    headless: bool,
    data: Option<PathBuf>,
    root: Option<PathBuf>,
    port: Option<u16>,
    host: Option<std::net::IpAddr>,
    speech_off: bool,
    speech_silent: bool,
    no_microphone: bool,
    offline: bool,
    window_test: Option<PathBuf>,
    no_display: bool,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args { headless: false, data: None, root: None, port: None, host: None, speech_off: false, speech_silent: false, no_microphone: false, offline: false, window_test: None,
        no_display: false };
    let mut it = args.iter();
    while let Some(k) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| format!("{k} needs a value"));
        match k.as_str() {
            "--headless" => a.headless = true,
            "--offline" => a.offline = true,
            "--no-display" => a.no_display = true,
            "--window-test" => a.window_test = Some(value()?.into()),
            "--data" => a.data = Some(value()?.into()),
            "--root" => a.root = Some(value()?.into()),
            "--port" => a.port = Some(value()?.parse().map_err(|_| "--port needs a number".to_string())?),
            "--host" => a.host = Some(value()?.parse().map_err(|_| "--host needs an address, like 127.0.0.1".to_string())?),
            "--speech" => match value()?.as_str() {
                "off" => a.speech_off = true,
                "silent" => a.speech_silent = true,
                "none" => a.no_microphone = true,
                "on" => a.speech_off = false,
                _ => return Err("--speech is on, off, silent or none".into()),
            },
            // (some versions of macOS give an app opened from the Finder its process number)
            _ if k.starts_with("-psn_") => {}
            _ => return Err(format!("unknown option {k}")),
        }
    }
    Ok(a)
}

/// The same program started again with the same arguments (an update was put in: it opens on the new files).
fn start_again(exe: &Path, args: &[String]) -> bool {
    match std::process::Command::new(exe).args(args).spawn() {
        Ok(_) => true,
        Err(e) => {
            eprintln!("Could not start Arabic Church Assistant again ({e}): start it by hand.");
            false
        }
    }
}

/// An update downloaded while the app last ran goes in now, before anything else is opened (no lock, port, engine or
/// model yet); then the program starts again on the new files and this one ends (electron/main.js). Only a program
/// that is the app folder's own (`Folders::updatable`: never one cargo built, never in the developer's workspace).
fn put_update_in(folders: &Folders, args: &[String]) {
    if !folders.updatable() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    if cfg!(target_os = "macos") {
        // (a Mac's new app takes this one's place, then it is opened again)
        if aca_net::updater::mac_staged(&folders.data, aca_server::VERSION) {
            let bundle = aca_net::updater::mac_bundle(&exe);
            aca_net::updater::apply_staged_mac(&folders.root, &folders.data, aca_server::VERSION, None);
            if let Some(b) = bundle {
                let _ = std::process::Command::new("open").arg("-n").arg(b).spawn();
            }
            std::process::exit(0);
        }
        return;
    }
    if let Some(put) = aca_net::updater::apply_staged(&folders.root, &folders.data, aca_server::VERSION) {
        if put.relaunch && start_again(&exe, args) {
            println!("Updated from {} to {}: starting again.", put.from, put.to);
            std::process::exit(0);
        }
    }
}

/// A Mac: a new app downloaded while this one ran takes its place as it closes (main.js 'will-quit'), and with Restart
/// now the new app is opened. Only the app's own program (never a build).
fn mac_update_at_quit(folders: &Folders, exe: Option<&Path>, restart: bool) -> bool {
    if !cfg!(target_os = "macos") || !folders.updatable() || !aca_net::updater::mac_staged(&folders.data, aca_server::VERSION) {
        return false;
    }
    let bundle = exe.and_then(aca_net::updater::mac_bundle);
    println!("Putting the new version in.");
    aca_net::updater::apply_staged_mac(&folders.root, &folders.data, aca_server::VERSION, None);
    if restart {
        if let Some(b) = bundle {
            let _ = std::process::Command::new("open").arg("-n").arg(b).spawn();
        }
    }
    true
}

/// A Mac lets a program have 256 files and connections open (2,560 with windows) unless it asks for more; every phone that
/// follows takes two at least.
#[cfg(unix)]
fn more_open_files() {
    // SAFETY: both only read and write the one structure given
    unsafe {
        let mut l: libc::rlimit = std::mem::zeroed();
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut l) == 0 && l.rlim_cur < 10_240 {
            l.rlim_cur = l.rlim_max.min(10_240);
            libc::setrlimit(libc::RLIMIT_NOFILE, &l);
        }
    }
}

fn main() {
    #[cfg(unix)]
    more_open_files();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // the reports' sender, first thing (the running app starts this program again for it, detached and hidden)
    if args.iter().any(|a| a == "--send-reports") {
        std::process::exit(aca_net::reports::run_sender(&args));
    }
    // the graphics card's test picture, in this process of its own (the starting app waits for its answer)
    if args.first().is_some_and(|a| a == aca_shell::graphics::SWITCH) {
        std::process::exit(aca_shell::graphics::check_process(&args[1..]));
    }
    let term = terminal::attach(args.iter().any(|a| a == "--headless"));
    let a = match parse(&args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}\n{USE}");
            if term == Terminal::None {
                desktop::error_box(&format!("{e}\n\n{USE}"));
            }
            std::process::exit(2);
        }
    };
    let folders = Folders::find(a.root.clone(), a.data.clone());
    // a Mac app's files are in Contents/Resources/app: the windows' fonts (aca-ui) are looked for through ACA_ROOT
    // (still no other thread)
    #[cfg(target_os = "macos")]
    if std::env::var_os("ACA_ROOT").is_none() {
        unsafe { std::env::set_var("ACA_ROOT", &folders.root) };
    }
    put_update_in(&folders, &args);
    let exe = std::env::current_exe().ok();
    // who draws the windows, the graphics card or the processor: before any thread exists (it sets a variable for iced)
    if !a.headless {
        let ask = aca_shell::graphics::Ask { data: Some(folders.data.clone()), version: aca_server::VERSION.to_string(), exe: exe.clone() };
        aca_shell::graphics::choose(&ask);
    }
    let mut o = Options::new(folders);
    if let Some(p) = a.port {
        o.port = p;
    }
    if let Some(h) = a.host {
        o.host = h;
    }
    // (for this computer alone, as when it is tried out: no way in from the internet by itself)
    o.net.tunnel_at_start &= !o.host.is_loopback();
    if a.speech_off {
        o.speech = SpeechChoice::Off;
    } else if a.speech_silent {
        o.speech = SpeechChoice::Silent;
    } else if a.no_microphone {
        o.speech = SpeechChoice::NoMicrophone;
    }
    if a.offline {
        o.services = aca_media::Services::all_at(OFFLINE);
        o.net = NetServices::offline(OFFLINE);
        // and Soniox, unless VF_SONIOX_URL was set by hand (still no other thread)
        aca_app::soniox_offline();
    }
    signals::install();
    if a.headless {
        headless(o, &args, exe.as_deref());
    } else {
        let w = desktop::Windowed { window_test: a.window_test.clone(), no_display: a.no_display, offline: a.offline };
        windowed(o, &w, &args, exe.as_deref());
    }
}

fn headless(o: Options, args: &[String], exe: Option<&Path>) {
    match Backend::start(o) {
        Ok(Start::AlreadyRunning(p)) => {
            println!("Arabic Church Assistant is already running with this data folder{}.", p.map(|p| format!(" (port {p})")).unwrap_or_default());
        }
        Ok(Start::Running(b)) => {
            println!("{}", b.banner());
            println!("  Press Ctrl+C to quit.\n");
            let why = loop {
                if let Some(why) = b.quit_asked(Duration::from_millis(200)) {
                    break why;
                }
                if let Some(why) = signals::asked() {
                    b.ask_quit(why);
                }
            };
            println!("Quitting ({why})…");
            b.stop();
            signals::done();
            println!("Arabic Church Assistant has closed.");
            // Restart now: opened again, which puts the update in
            if b.restart_asked() {
                if let Some(exe) = exe {
                    start_again(exe, args);
                }
            }
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

/// The windows over the backend (electron/main.js): one copy for the data folder (a second brings the first's console
/// forward and ends), the windows until they quit, then a clean stop; Restart now opens the program again.
fn windowed(o: Options, w: &desktop::Windowed, args: &[String], exe: Option<&Path>) {
    match Backend::start(desktop::backend_options(o)) {
        Ok(Start::AlreadyRunning(p)) => {
            println!("Arabic Church Assistant is already running with this data folder{}: its console comes to the front.",
                p.map(|p| format!(" (port {p})")).unwrap_or_default());
        }
        Ok(Start::Running(b)) => {
            let b = Arc::new(b);
            println!("{}", b.banner());
            let shell = desktop::shell_options(&b, w);
            desktop::watch_ctrl_c(&b);
            let session = desktop::watch_session_end(&b);
            let r = aca_shell::run(shell);
            b.stop();
            signals::done();
            drop(session);
            if let Err(e) = r {
                let e = format!("Arabic Church Assistant could not open its windows: {e}");
                eprintln!("{e}");
                desktop::error_box(&e);
                std::process::exit(1);
            }
            println!("Arabic Church Assistant has closed.");
            let mac = mac_update_at_quit(&b.folders, exe, b.restart_asked());
            if b.restart_asked() && !mac {
                if let Some(exe) = exe {
                    start_again(exe, args);
                }
            }
        }
        Err(e) => {
            eprintln!("{e}");
            desktop::error_box(&e);
            std::process::exit(1);
        }
    }
}

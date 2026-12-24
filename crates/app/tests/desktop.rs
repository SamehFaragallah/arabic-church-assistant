//! The windowed program without its windows: what `main` hands the shell (`desktop::shell_options`, checked field by
//! field and driven through the routes), one copy (a second start against a running copy, in this process and against
//! the headless program), the staged-update rule, where the program prints (a Windows program: no console window of its
//! own), and Windows ending the session (a window that is never shown). `aca_shell::run` is never called here.
mod common;
use aca_app::desktop::{self, Windowed};
use aca_app::{Backend, Folders, Options, SpeechChoice, Start, Terminal, terminal};
use aca_shell::Command;
use common::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn running(data: &Path) -> Option<u16> {
    let j: Value = serde_json::from_str(&std::fs::read_to_string(data.join("running.json")).ok()?).ok()?;
    j["port"].as_u64().map(|p| p as u16)
}

fn next(rx: &Receiver<Command>) -> Option<Command> {
    rx.recv_timeout(Duration::from_secs(5)).ok()
}

/// The windowed program's backend options, its second-copy hook counted (the real one still runs: it only lets another
/// program bring a window forward).
fn windowed_options(data: &Path, net: &Internet, told: &Arc<AtomicUsize>) -> Options {
    let mut o = desktop::backend_options(options(data, net, SpeechChoice::Off));
    let real = o.second_copy.take().expect("the second copy's hook");
    let t = told.clone();
    o.second_copy = Some(Box::new(move || {
        real();
        t.fetch_add(1, Ordering::SeqCst);
    }));
    o
}

#[test]
fn the_windows_are_given_what_the_shell_asks_for() {
    let net = internet();
    let data = scratch("windowed");
    let told = Arc::new(AtomicUsize::new(0));
    let o = windowed_options(&data, &net, &told);
    // the desktop program; a cargo-built program never puts an update in (the workspace is a cargo folder)
    assert!(o.desktop && o.windows && !o.updates);
    let b = Arc::new(start(o));
    let port = b.ports.port;
    assert!(!b.banner().contains("(no windows)"), "{}", b.banner());
    let st = get(port, "/api/status").json();
    assert_eq!(st["desktop"], json!(true), "{st}");
    assert_eq!(get(port, "/api/update").json()["canApply"], json!(false));
    let w = Windowed { window_test: Some(data.join("window-test")), no_display: true, offline: true };
    let mut so = desktop::shell_options(&b, &w);
    assert_eq!(so.base, format!("http://127.0.0.1:{port}"));
    assert_eq!((so.root.as_path(), so.data.as_path()), (root().as_path(), data.as_path()));
    assert_eq!(so.version, aca_server::VERSION);
    assert_eq!(so.window_test.as_deref(), Some(data.join("window-test").as_path()));
    assert!(so.no_display && so.offline && !so.no_tray && !so.no_events && so.platform.is_none());
    assert!(so.log.is_some() && so.on_sleep.is_some() && so.on_quit.is_some());
    let rx = so.commands.take().expect("commands");
    // the display route (main.js hub 'display'): close closes, anything else opens
    for (action, c) in [("open", Command::OpenDisplay), ("close", Command::CloseDisplay), ("move", Command::OpenDisplay)] {
        assert_eq!(post(port, "/api/app/display", &json!({ "action": action })).json()["desktop"], json!(true));
        assert_eq!(next(&rx), Some(c), "{action}");
    }
    // a second copy on the same data folder: the first's console comes forward, the second ends
    let second = windowed_options(&data, &net, &told);
    match Backend::start(second) {
        Ok(Start::AlreadyRunning(p)) => assert_eq!(p, Some(port)),
        _ => panic!("a second copy started"),
    }
    assert_eq!(told.load(Ordering::SeqCst), 1, "the second copy let the first come forward before telling it");
    assert_eq!(next(&rx), Some(Command::SecondInstance));
    // the windows' lines in the day's log
    (so.log.as_ref().expect("log"))("The console opened.");
    // the PC going to sleep: listening stops, the consoles are told
    assert_eq!(post(port, "/api/listening", &json!({ "on": true })).json()["listening"], json!(true));
    let ev = events(port);
    (so.on_sleep.as_ref().expect("on_sleep"))();
    assert_eq!(get(port, "/api/speech").json()["listening"], json!(false));
    let n = ev.wait("notice", 5.0, |n| n["key"] == json!("sleep")).expect("the sleep notice");
    assert_eq!(n["message"], json!(desktop::SLEEP_MESSAGE));
    // quitting from this computer: the windows close without asking
    assert_eq!(call(port, "POST", "/api/app/quit", None, &[("x-aca-app", "1")]).status, 200);
    assert_eq!(next(&rx), Some(Command::Quit("asked from this computer".into())));
    // the windows gone: on_quit stops the app (a second stop at the same time waits until it is done)
    let on_quit = so.on_quit.take().expect("on_quit");
    let t = std::thread::spawn(on_quit);
    std::thread::sleep(Duration::from_millis(5));
    b.stop();
    assert!(b.is_stopped() && !data.join("running.json").exists());
    t.join().expect("on_quit");
    drop(so);
    let log = log_text(&data);
    assert!(log.contains("The console opened.") && log.contains("Arabic Church Assistant was started again: it is already running."), "{log}");
    assert!(log.contains("Arabic Church Assistant is closing.") && !log.contains("running without windows"), "{log}");
}

/// The program started in a test, ended if the test fails.
struct Program(Child);
impl Drop for Program {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[test]
fn a_second_start_tells_the_headless_program_and_ends_and_headless_still_prints() {
    let data = scratch("second-exe");
    let mut p = Program(std::process::Command::new(exe())
        .args(["--headless", "--data"]).arg(&data).args(["--port", "0", "--host", "127.0.0.1", "--offline", "--speech", "off"])
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("started"));
    let out = Arc::new(Mutex::new(String::new()));
    for r in [p.0.stdout.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>), p.0.stderr.take().map(|s| Box::new(s) as _)].into_iter().flatten() {
        let o = out.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(r).lines().map_while(Result::ok) {
                let mut o = o.lock().unwrap();
                o.push_str(&line);
                o.push('\n');
            }
        });
    }
    assert!(until(60.0, || running(&data).is_some()), "{}", out.lock().unwrap());
    let port = running(&data).unwrap_or(0);
    // the windowed program started on the same data folder: it tells the first (allowed to come forward) and ends
    let net = internet();
    let told = Arc::new(AtomicUsize::new(0));
    match Backend::start(windowed_options(&data, &net, &told)) {
        Ok(Start::AlreadyRunning(p)) => assert_eq!(p, Some(port)),
        _ => panic!("a second copy started"),
    }
    assert_eq!(told.load(Ordering::SeqCst), 1);
    assert_eq!(call(port, "POST", "/api/app/quit", None, &[("x-aca-app", "1")]).status, 200);
    assert!(until(20.0, || p.0.try_wait().ok().flatten().is_some()), "the program did not end");
    assert_eq!(p.0.wait().ok().and_then(|s| s.code()), Some(0));
    // what --headless prints through a pipe, as before it became a Windows program
    std::thread::sleep(Duration::from_millis(200));
    let text = out.lock().unwrap().clone();
    for line in [format!("Arabic Church Assistant {} (no windows)", aca_server::VERSION), "Press Ctrl+C to quit.".into(),
        "Quitting (asked from this computer)…".into(), "Arabic Church Assistant has closed.".into()] {
        assert!(text.contains(&line), "{line:?} not in {text}");
    }
    let log = log_text(&data);
    assert!(log.contains("Arabic Church Assistant was started again: it is already running."), "{log}");
}

#[cfg(windows)]
#[test]
fn the_program_is_a_windows_program_so_a_double_click_opens_no_console() {
    use std::io::Read;
    let mut head = vec![0u8; 4096];
    std::fs::File::open(exe()).and_then(|mut f| f.read_exact(&mut head)).expect("the program");
    let pe = u32::from_le_bytes([head[0x3c], head[0x3d], head[0x3e], head[0x3f]]) as usize;
    assert_eq!(&head[pe..pe + 4], b"PE\0\0");
    // the optional header's Subsystem (the same place in PE32 and PE32+): 2 = Windows GUI, 3 = console
    let at = pe + 24 + 68;
    assert_eq!(u16::from_le_bytes([head[at], head[at + 1]]), 2);
}

#[test]
fn where_the_program_prints() {
    // (parent console joined, output given, --headless) -> what it does
    for (parent, given, headless, t) in [
        (true, false, false, Terminal::Parent), (true, true, true, Terminal::Parent), (true, false, true, Terminal::Parent),
        (false, true, false, Terminal::Given), (false, true, true, Terminal::Given),
        (false, false, true, Terminal::Own), (false, false, false, Terminal::None),
    ] {
        assert_eq!(terminal::choose(parent, given, headless), t, "{parent} {given} {headless}");
    }
}

#[test]
fn updates_are_staged_by_the_desktop_program_and_never_put_in_by_a_build() {
    // the workspace (a cargo folder) and a scratch app folder this test program is not in: neither may put one in
    for root in [root(), scratch("not-the-programs-folder")] {
        let f = Folders { root: root.clone(), data: scratch("update-rule") };
        assert!(!f.updatable(), "{}", root.display());
        let o = desktop::backend_options(Options::new(f));
        assert!(o.desktop && !o.updates);
    }
}

#[cfg(windows)]
#[test]
fn windows_ending_the_session_closes_the_windows_and_stops_the_app() {
    use aca_app::session;
    use windows_sys::Win32::UI::WindowsAndMessaging::{ENDSESSION_LOGOFF, SendMessageW, WM_ENDSESSION, WM_QUERYENDSESSION};
    assert_eq!(session::reason(0), "Windows is shutting down");
    assert_eq!(session::reason(ENDSESSION_LOGOFF), "Windows is signing out");
    assert_eq!(session::reason(1), "Windows asked the app to close");
    let net = internet();
    let data = scratch("session-end");
    let b = Arc::new(start(desktop::backend_options(options(&data, &net, SpeechChoice::Off))));
    let mut so = desktop::shell_options(&b, &Windowed::default());
    let rx = so.commands.take().expect("commands");
    let watch = desktop::watch_session_end(&b).expect("the session's window");
    let hwnd = watch.hwnd() as *mut core::ffi::c_void;
    unsafe {
        // asked whether the session may end: yes, and nothing stops
        assert_eq!(SendMessageW(hwnd, WM_QUERYENDSESSION, 0, 0), 1);
        // the session goes on after all: nothing
        SendMessageW(hwnd, WM_ENDSESSION, 0, 0);
    }
    std::thread::sleep(Duration::from_millis(300));
    assert!(!b.is_stopped() && rx.try_recv().is_err());
    // it ends: Windows waits for this answer, so the app has stopped by then
    unsafe { SendMessageW(hwnd, WM_ENDSESSION, 1, ENDSESSION_LOGOFF as isize) };
    assert!(b.is_stopped() && !data.join("running.json").exists());
    assert_eq!(next(&rx), Some(Command::Quit("Windows is signing out".into())));
    (so.on_quit.take().expect("on_quit"))();
    drop(watch);
    let log = log_text(&data);
    assert!(log.contains("Windows is signing out: Arabic Church Assistant closes.") && log.contains("Arabic Church Assistant is closing."), "{log}");
}

//! Ctrl+C, Ctrl+Break and the console window closing (Windows), SIGINT and SIGTERM (a Mac): quitting is asked, and the
//! app stops cleanly. The program polls `asked()`; `done()` once it has stopped (Windows ends the program when the
//! handler returns for a closing console, so the handler waits for that, up to 4.5 s).
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// 0: nothing; else what was pressed or sent, + 1
static ASKED: AtomicU32 = AtomicU32::new(0);
static DONE: AtomicBool = AtomicBool::new(false);

/// What asked the app to quit, once something did.
pub fn asked() -> Option<&'static str> {
    match ASKED.load(Ordering::SeqCst) {
        0 => None,
        1 => Some("Ctrl+C"),
        2 => Some("Ctrl+Break"),
        3 => Some("the console window was closed"),
        _ => Some("the computer is signing out or shutting down"),
    }
}

/// The app has stopped: a closing console may end it now.
pub fn done() {
    DONE.store(true, Ordering::SeqCst);
}

#[cfg(windows)]
pub fn install() {
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler};
    unsafe extern "system" fn handler(kind: u32) -> windows_sys::core::BOOL {
        let n = match kind {
            CTRL_C_EVENT => 1,
            CTRL_BREAK_EVENT => 2,
            2 => 3, // CTRL_CLOSE_EVENT
            _ => 4, // CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT
        };
        ASKED.store(n, Ordering::SeqCst);
        if n >= 3 {
            let t0 = std::time::Instant::now();
            while !DONE.load(Ordering::SeqCst) && t0.elapsed() < std::time::Duration::from_millis(4500) {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        1
    }
    unsafe {
        SetConsoleCtrlHandler(Some(handler), 1);
    }
}

#[cfg(unix)]
pub fn install() {
    extern "C" fn handler(sig: libc::c_int) {
        ASKED.store(if sig == libc::SIGINT { 1 } else { 4 }, Ordering::SeqCst);
    }
    unsafe {
        libc::signal(libc::SIGINT, handler as extern "C" fn(libc::c_int) as libc::sighandler_t);
        libc::signal(libc::SIGTERM, handler as extern "C" fn(libc::c_int) as libc::sighandler_t);
    }
}

#[cfg(not(any(windows, unix)))]
pub fn install() {}

//! Windows signing out, shutting down or restarting (Electron's `session-end`: the old app then quit without asking and
//! shut down cleanly). Windows tells only top-level windows (WM_QUERYENDSESSION, WM_ENDSESSION), winit does nothing
//! with them, and a console's Ctrl handler is not told in a program that has windows: so a window of its own that is
//! never shown, on a thread of its own. Windows waits for its WM_ENDSESSION to return before it ends the program, so
//! `on_end` (the app stopped cleanly: log, history, recording) runs there.
//!
//! A Mac: nothing yet (logging out quits the app through the system's menu; not checked).

/// Why the session ends, from WM_ENDSESSION's lParam.
pub fn reason(lparam: u32) -> &'static str {
    if lparam & 0x1 != 0 {
        // ENDSESSION_CLOSEAPP: an installer or Windows Update asked the app to close (the Restart Manager)
        "Windows asked the app to close"
    } else if lparam & 0x8000_0000 != 0 {
        // ENDSESSION_LOGOFF
        "Windows is signing out"
    } else {
        "Windows is shutting down"
    }
}

#[cfg(windows)]
mod imp {
    use std::cell::RefCell;
    use std::ptr::{null, null_mut};
    use std::sync::Arc;
    use std::sync::mpsc::channel;
    use std::thread::JoinHandle;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
        TranslateMessage, WM_CLOSE, WM_DESTROY, WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
    };

    pub type Hook = Arc<dyn Fn(&'static str) + Send + Sync>;

    thread_local! {
        static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match msg {
            // the session may end (the old app never held it up)
            WM_QUERYENDSESSION => 1,
            WM_ENDSESSION => {
                if w != 0 {
                    let why = super::reason(l as u32);
                    if let Some(f) = HOOK.with(|h| h.borrow().clone()) {
                        f(why);
                    }
                }
                0
            }
            WM_CLOSE => {
                unsafe { DestroyWindow(hwnd) };
                0
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
        }
    }

    /// The window that hears the session end (never shown); dropping it closes it.
    pub struct Watch {
        hwnd: isize,
        thread: Option<JoinHandle<()>>,
    }

    impl Watch {
        /// Its handle (tests send it the session's messages).
        pub fn hwnd(&self) -> isize {
            self.hwnd
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            unsafe { PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0) };
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    /// `on_end(why)` when Windows ends the session; None when the window could not be made.
    pub fn watch(on_end: Hook) -> Option<Watch> {
        let (tx, rx) = channel();
        let thread = std::thread::Builder::new()
            .name("session-end".into())
            .spawn(move || {
                HOOK.with(|h| *h.borrow_mut() = Some(on_end));
                let class = wide("ArabicChurchAssistantSession");
                let hwnd = unsafe {
                    let inst = GetModuleHandleW(null());
                    let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
                    // (a second watcher in the same program finds the class there already)
                    RegisterClassW(&wc);
                    // a top-level window (only those are told), never shown, never on the taskbar
                    CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), wide("Arabic Church Assistant").as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0,
                        null_mut(), null_mut(), inst, null())
                };
                let _ = tx.send(hwnd as isize);
                if hwnd.is_null() {
                    return;
                }
                let mut msg: MSG = unsafe { std::mem::zeroed() };
                while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
                    unsafe {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            })
            .ok()?;
        match rx.recv() {
            Ok(h) if h != 0 => Some(Watch { hwnd: h, thread: Some(thread) }),
            _ => {
                let _ = thread.join();
                None
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::sync::Arc;
    pub type Hook = Arc<dyn Fn(&'static str) + Send + Sync>;
    pub struct Watch;
    pub fn watch(_on_end: Hook) -> Option<Watch> {
        None
    }
}

pub use imp::{Hook, Watch, watch};

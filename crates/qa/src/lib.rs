//! The robot's hook (loaded into the program under test by `SetWindowsHookExW(WH_GETMESSAGE)` on its window thread,
//! only on the hidden desktop of a test run):
//! - drops `WM_MOUSELEAVE`: on a desktop nobody sees, Windows posts it at once after every `TrackMouseEvent` (the real
//!   mouse is never over the window), so iced would take the cursor as gone before each posted click arrived;
//! - applies the robot's modifier keys (the registered message "aca-qa-mods", wParam bit 1 Shift, bit 2 Ctrl) to the
//!   window thread's own key state, which winit reads with GetKeyboardState (posted keys never change it);
//! - counts, on each window, the mouse moves it has read ("aca-qa-moves") and the times it was drawn ("aca-qa-paints"),
//!   for `/hand` (a mouse moved by a hand: how often each window is drawn meanwhile).
#![allow(clippy::missing_safety_doc)]

#[cfg(windows)]
mod win {
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState, VK_CONTROL, VK_LCONTROL, VK_LSHIFT, VK_SHIFT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CWPSTRUCT, CallNextHookEx, GetPropW, MSG, PM_REMOVE, RegisterWindowMessageW, SetPropW, WM_MOUSEMOVE, WM_NULL, WM_PAINT,
    };

    const WM_MOUSELEAVE: u32 = 0x02A3;
    static MODS_MSG: AtomicU32 = AtomicU32::new(0);

    fn mods_msg() -> u32 {
        let m = MODS_MSG.load(Ordering::Relaxed);
        if m != 0 {
            return m;
        }
        let name: Vec<u16> = "aca-qa-mods".encode_utf16().chain(Some(0)).collect();
        let m = unsafe { RegisterWindowMessageW(name.as_ptr()) };
        MODS_MSG.store(m, Ordering::Relaxed);
        m
    }

    /// one more on the window, under this name
    unsafe fn count(h: HWND, name: &str) {
        let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        unsafe { SetPropW(h, name.as_ptr(), (GetPropW(h, name.as_ptr()) as usize + 1) as HANDLE) };
    }

    /// (a paint the system sends at once, not through the queue)
    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn qa_callwnd(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && lparam != 0 {
            let c = lparam as *const CWPSTRUCT;
            if unsafe { (*c).message } == WM_PAINT {
                unsafe { count((*c).hwnd, "aca-qa-paints") };
            }
        }
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn qa_getmsg(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && lparam != 0 {
            let msg = lparam as *mut MSG;
            let m = unsafe { (*msg).message };
            if wparam as u32 == PM_REMOVE && (m == WM_MOUSEMOVE || m == WM_PAINT) {
                unsafe { count((*msg).hwnd, if m == WM_PAINT { "aca-qa-paints" } else { "aca-qa-moves" }) };
            }
            if m == WM_MOUSELEAVE {
                unsafe { (*msg).message = WM_NULL };
            } else if m != 0 && m == mods_msg() {
                let bits = unsafe { (*msg).wParam };
                let mut ks = [0u8; 256];
                unsafe { GetKeyboardState(ks.as_mut_ptr()) };
                let set = |ks: &mut [u8; 256], vk: u16, on: bool| ks[vk as usize] = if on { 0x80 } else { 0 };
                set(&mut ks, VK_SHIFT, bits & 1 != 0);
                set(&mut ks, VK_LSHIFT, bits & 1 != 0);
                set(&mut ks, VK_CONTROL, bits & 2 != 0);
                set(&mut ks, VK_LCONTROL, bits & 2 != 0);
                unsafe {
                    SetKeyboardState(ks.as_ptr());
                    (*msg).message = WM_NULL;
                }
            }
        }
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }
}

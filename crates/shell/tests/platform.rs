//! The platform pieces. Only what shows nothing and changes nothing on this computer runs here: the fake, and the
//! real list of screens (read only). Dialogs, the tray, DisplaySwitch, the clipboard and the sleep blocker are only
//! compiled (the user is working at this computer).
use aca_shell::platform::{Fake, Pick, Platform};
use aca_shell::rules::{self, Rect, Screen, TrayItem};
use std::sync::Arc;

#[test]
fn the_fake_notes_every_call() {
    let s = Screen { id: 1, bounds: Rect::new(0, 0, 1920, 1080), work_area: Rect::new(0, 0, 1920, 1040), scale: 1.0, dip: 1.0, primary: true, ..Screen::default() };
    let f = Fake::with(vec![s.clone()]);
    assert_eq!(f.screens(), vec![s]);
    assert!(f.display_switch("/extend"));
    f.keep_awake(true);
    assert!(f.pick(None, Pick::Recording).is_empty());
    assert!(f.open("C:\\data\\logs"));
    assert_eq!(f.ask_quit(None, &rules::native_box(true)), 0);
    let t = f.tray(rules::tray_menu(false, false), Arc::new(|_: TrayItem| {})).expect("a tray");
    t.set(rules::tray_menu(true, true));
    assert_eq!(f.tray_menus.lock().map(|m| m.len()).unwrap_or(0), 2);
    assert_eq!(
        f.calls(),
        vec!["DisplaySwitch /extend", "keep_awake true", "pick Recording", "open C:\\data\\logs", "ask_quit Arabic Church Assistant is listening. Stop listening and quit?"]
    );
}

/// This computer's screens, as the program will see them (reading them shows nothing).
#[cfg(windows)]
#[test]
fn this_computers_screens() {
    let p = aca_shell::platform::system();
    let screens = p.screens();
    assert!(!screens.is_empty(), "no screens");
    assert_eq!(screens.iter().filter(|s| s.primary).count(), 1);
    let mut ids: Vec<i64> = screens.iter().map(|s| s.id).collect();
    ids.dedup();
    assert_eq!(ids.len(), screens.len(), "ids differ");
    for s in &screens {
        assert!(s.scale >= 1.0 && s.dip == s.scale, "{s:?}");
        assert!(s.bounds.width > 0 && s.work_area.width <= s.bounds.width && s.work_area.height <= s.bounds.height, "{s:?}");
    }
    let w = rules::World { screens: &screens, console: None, display: None, display_id: "", console_display_id: "", video: false };
    for row in w.displays() {
        println!("{} (id {}, {:?})", row.label, row.id, row.bounds);
    }
    // the same ids again
    assert_eq!(p.screens().iter().map(|s| s.id).collect::<Vec<_>>(), screens.iter().map(|s| s.id).collect::<Vec<_>>());
}

/// While the mouse moves in the window on top, which asks to be drawn again with each move, the window under it is drawn
/// too (24 Dec 2026: the display waited until the mouse rested). Two plain windows far off the screens, on this test's own
/// thread, with the messages taken as the windows' loop takes them: all that wait, up to a paint.
#[cfg(windows)]
#[test]
fn the_window_under_is_drawn_while_the_mouse_moves() {
    use std::cell::RefCell;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{RDW_INTERNALPAINT, RedrawWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    thread_local! {
        static DRAWN: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
    }
    unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_PAINT {
            DRAWN.with(|d| d.borrow_mut().push(h as isize));
        }
        unsafe { DefWindowProcW(h, msg, wp, lp) }
    }
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let class = wide("AcaDrawnTest");
    let c = WNDCLASSW { lpfnWndProc: Some(proc_), lpszClassName: class.as_ptr(), ..unsafe { std::mem::zeroed() } };
    unsafe { RegisterClassW(&c) };
    let make = || unsafe {
        let h = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, -31000, -31000, 60, 60, null_mut(), null_mut(), null_mut(), null());
        ShowWindow(h, SW_SHOWNOACTIVATE);
        h
    };
    // (the one made last lies on top)
    let (under, top) = (make(), make());
    let moves = || {
        DRAWN.with(|d| d.borrow_mut().clear());
        for i in 0..150 {
            unsafe {
                RedrawWindow(under, null(), null_mut(), RDW_INTERNALPAINT);
                RedrawWindow(top, null(), null_mut(), RDW_INTERNALPAINT);
                PostMessageW(top, WM_MOUSEMOVE, 0, i as LPARAM);
                let mut m: MSG = std::mem::zeroed();
                while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&m);
                    if m.message == WM_PAINT {
                        break;
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let n = |h: HWND| DRAWN.with(|d| d.borrow().iter().filter(|x| **x == h as isize).count());
        (n(top), n(under))
    };
    let (t, u) = moves();
    assert!(t > 100 && u < 5, "Windows as it is: the one on top {t}, the one under it {u}");
    let p = aca_shell::platform::system();
    p.draw_while_moving(std::time::Duration::from_secs(60));
    let (t, u) = moves();
    println!("on top {t}, under {u}");
    assert!(t > 50 && u >= 5, "the one on top {t}, the one under it {u}");
    // nothing new to show for a while: as Windows has it
    p.draw_while_moving(std::time::Duration::ZERO);
    let (_, u) = moves();
    assert!(u < 5, "the one under it {u}");
    unsafe {
        DestroyWindow(top);
        DestroyWindow(under);
    }
}

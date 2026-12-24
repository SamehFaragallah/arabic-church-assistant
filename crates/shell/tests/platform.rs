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

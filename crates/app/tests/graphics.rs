//! The graphics card's check as the program does it (22 Dec 2026): started once more in a process of its own, a driver
//! that crashes or hangs, and the answer kept in the data folder. One test, in order: the faults are asked for through
//! this process's environment, which the check's process inherits.
#![cfg(windows)]
use aca_shell::graphics::{Ask, FILE, check_in, check_within};
use std::path::PathBuf;
use std::time::Duration;

fn exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_arabic-church-assistant"))
}
fn fault(f: &str) {
    // SAFETY: this test program has one test, and Windows' SetEnvironmentVariableW is thread-safe
    unsafe { std::env::set_var("ACA_GRAPHICS_FAULT", f) };
}

#[test]
fn the_check_and_its_kept_answer() {
    let dir = std::env::temp_dir().join(format!("aca-graphics-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let ask = |version: &str| Ask { data: Some(dir.clone()), version: version.into(), exe: Some(exe()) };

    // this PC's card draws right; the answer is kept, and the next start does not check again
    let v = ask("4.0.0").verdict("this card", "This card");
    assert!(v.ok && v.sure && !v.kept, "{v:?}");
    assert!(!v.card.is_empty() && v.ms < 15000, "{v:?}");
    eprintln!("the check took {} ms", v.ms);
    fault("double-text");
    let v = ask("4.0.0").verdict("this card", "This card");
    assert!(v.ok && v.kept, "kept, so the fault is not even seen: {v:?}");

    // a new version of the app checks again: texts twice as large are noticed, and that answer is kept
    let v = ask("4.0.1").verdict("this card", "This card");
    assert!(!v.ok && v.sure && v.why.contains("wrong"), "{v:?}");
    fault("");
    let v = ask("4.0.1").verdict("this card", "This card");
    assert!(!v.ok && v.kept, "{v:?}");
    let kept = std::fs::read_to_string(dir.join(FILE)).unwrap();
    assert!(!kept.contains("4.0.0"), "the old version's answer is gone: {kept}");

    // a driver that crashes: tried again at the next two starts, then believed
    fault("crash");
    for n in 1..=3 {
        let v = ask("4.0.1").verdict("another card", "Another card");
        assert!(!v.ok && !v.kept && v.why.contains("ended the test picture's program"), "start {n}: {v:?}");
    }
    fault("");
    let v = ask("4.0.1").verdict("another card", "Another card");
    assert!(!v.ok && v.kept, "{v:?}");
    // … and one that hangs is ended in time
    fault("hang");
    let v = check_within(&exe(), Duration::from_millis(1500));
    assert!(!v.ok && !v.sure && v.why.contains("not done after") && v.ms < 4000, "{v:?}");
    fault("");
    assert!(check_in(&exe()).ok);
    let _ = std::fs::remove_dir_all(&dir);
}

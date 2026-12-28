//! With this computer's real speakers, given silence (nothing is heard): how long a press takes, what playing costs.
//! By hand: cargo test --profile fast -p aca-sounds --test speakers -- --ignored --nocapture
mod common;
use aca_sounds::{Sounds, Where};
use common::*;
use std::time::{Duration, Instant};

/// the processor time this program has used (s)
#[cfg(windows)]
fn used() -> f64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
    let [a, b, c, d] = &mut t;
    unsafe { GetProcessTimes(GetCurrentProcess(), a, b, c, d) };
    [t[2], t[3]].iter().map(|t| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7).sum()
}

#[cfg(windows)]
#[test]
#[ignore]
fn a_press_and_what_it_costs() {
    let d = folder("speakers");
    let app = App::new(d.clone());
    let s = Sounds::new(app.clone(), Where::Silent);
    let files = ["tone.mp3", "tone.m4a", "tone.opus"].map(|f| s.add_file(&data(f)).expect(f).id);
    until("all is ready", || s.list()["sounds"].as_array().is_some_and(|a| a.iter().all(|s| s["wave"] == true)));
    std::thread::sleep(Duration::from_millis(200));
    let press = |id: &str| {
        let t = Instant::now();
        s.press(id).expect("plays");
        until("it is heard", || s.heard(id).is_some_and(|h| h > t));
        s.heard(id).map_or(0.0, |h| (h - t).as_secs_f64() * 1000.0)
    };
    // the speakers closed before each of these (a press from the phone, no tab in view)
    let mut cold = vec![];
    for k in 0..4 {
        cold.push(press(&files[k % 3]));
        s.stop(None, Some(0.0)).expect("stops");
        std::thread::sleep(Duration::from_millis(2100));
    }
    // the tab in view: they wait
    s.ready(true);
    std::thread::sleep(Duration::from_millis(600));
    let mut wait = vec![];
    for k in 0..6 {
        wait.push(press(&files[k % 3]));
        s.stop(None, Some(0.0)).expect("stops");
        std::thread::sleep(Duration::from_millis(2100));
    }
    // and while something plays
    press(&files[0]);
    let mut warm = vec![];
    for k in 1..9 {
        std::thread::sleep(Duration::from_millis(150));
        warm.push(press(&files[k % 3]));
    }
    println!("press to the first frame given to the speakers, ms: closed before {cold:.1?}, the tab in view {wait:.1?}, playing already {warm:.1?}");
    // three at once, over and over
    s.options(&serde_json::json!({ "solo": false })).expect("set");
    for f in &files {
        s.change(&serde_json::json!({ "id": f, "repeat": true })).expect("set");
        s.play(f, None).expect("plays");
    }
    std::thread::sleep(Duration::from_secs(1));
    let (a, t) = (used(), Instant::now());
    std::thread::sleep(Duration::from_secs(10));
    println!("three at once: {:.2} % of one core", (used() - a) / t.elapsed().as_secs_f64() * 100.0);
    s.stop(None, Some(0.0)).expect("stops");
    std::thread::sleep(Duration::from_secs(2));
    let (a, t) = (used(), Instant::now());
    std::thread::sleep(Duration::from_secs(5));
    println!("nothing playing, the tab in view: {:.3} %", (used() - a) / t.elapsed().as_secs_f64() * 100.0);
    s.ready(false);
    println!("{}", app.log.lock().expect("log").iter().filter(|l| !l.starts_with("Played")).cloned().collect::<Vec<_>>().join("\n"));
}

/// A hand that goes over the wave of a sound that plays: how long until each place is heard, one playing all the while.
#[test]
#[ignore]
fn a_jump_and_a_volume() {
    let app = App::new(folder("speakers-jump"));
    let s = Sounds::new(app.clone(), Where::Silent);
    for f in ["tone.mp3", "tone.m4a", "tone.opus", "tone.flac"] {
        let x = s.add_file(&data(f)).expect(f);
        let heard = |t: Instant| until("it is heard", || s.heard(&x.id).is_some_and(|h| h > t));
        let t = Instant::now();
        s.play(&x.id, None).expect("plays");
        heard(t);
        let mut ms = vec![];
        for k in 0..25 {
            let (t, at) = (Instant::now(), 0.1 + (k * 7 % 25) as f64 * 0.04 * x.length / 1.1);
            s.seek(&serde_json::json!({ "id": x.id, "at": at })).expect("heard there");
            s.live(&serde_json::json!({ "id": x.id, "volume": 100 - k }));
            heard(t);
            ms.push(s.heard(&x.id).map_or(0.0, |h| (h - t).as_secs_f64() * 1000.0));
            std::thread::sleep(Duration::from_millis(40));
            assert_eq!(s.list()["playing"].as_array().map(Vec::len), Some(1));
        }
        ms.sort_by(f64::total_cmp);
        println!("{f}: a jump is heard after {:.1} ms (the slowest {:.1})", ms[12], ms[24]);
        s.stop(None, Some(0.0)).expect("stops");
        until("quiet", || s.list()["playing"].as_array().is_some_and(Vec::is_empty));
    }
    println!("{}", app.log.lock().expect("log").iter().filter(|l| l.starts_with("The speakers") || l.starts_with("Over")).cloned().collect::<Vec<_>>().join("\n"));
}

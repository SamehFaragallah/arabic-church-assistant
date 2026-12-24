//! The recording of the service (Ogg Opus, 16 kHz mono, 24 kb/s), decoded by the old app's Python (PyAV, as the
//! developer's report tools read them) against the sound that went in and against the old engine's own Recorder given
//! the same sound (tests/py/check_recording.py). Skipped without the old app's Python. Written under the system's temp
//! folder and removed.
#![cfg(church_recording)]
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use aca_speech::engine::RecShared;
use aca_speech::recorder::Recorder;
use serde_json::Value;

#[test]
fn a_recording_plays_back_as_the_sound_that_went_in() {
    let wav = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("data").join("church_cut.wav");
    let audio = aca_speech::wav::read_16k_mono(&wav).expect("church_cut.wav");
    let dir = std::env::temp_dir().join(format!("aca-rec-test-{}", std::process::id()));
    let mut r = Recorder::start(&dir, Arc::new(|_: &str| {})).expect("recorder");
    // (about 30 times as fast as it is heard: the recorder keeps up, nothing is dropped)
    let t0 = std::time::Instant::now();
    for f in audio.chunks(512) {
        r.write(f);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let (path, pos, name) = (r.path.clone(), r.pos(), r.name.clone());
    r.close();
    println!("80 s recorded in {:.2} s", t0.elapsed().as_secs_f64());
    assert_eq!(pos, audio.len() as f64 / 16000.0);
    assert!(name.len() == "2026-12-21_103000.ogg".len() && name.ends_with(".ogg") && name.as_bytes()[10] == b'_', "{name}");
    let py = std::path::PathBuf::from(r"C:\Users\sameh\Downloads\Arabic Church Tool 3\engine\python\python.exe");
    if !py.is_file() {
        println!("skipped the check with PyAV: the old app's Python is not here");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let script = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("py").join("check_recording.py");
    let o = std::process::Command::new(&py)
        .arg("-s")
        .arg(&script)
        .arg(&path)
        .arg(&wav)
        .arg(dir.join("old"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("python");
    let _ = std::fs::remove_dir_all(&dir);
    let text = String::from_utf8_lossy(&o.stdout);
    let j: Value = serde_json::from_str(text.lines().last().unwrap_or("")).unwrap_or_else(|_| panic!("{text}\n{}", String::from_utf8_lossy(&o.stderr)));
    println!("{j}");
    // the same length as the sound that went in, in step with it, and as close to it as the old engine's file
    assert!((j["rust_s"].as_f64().unwrap_or(0.0) - j["input_s"].as_f64().unwrap_or(-1.0)).abs() < 0.005, "{j}");
    assert_eq!(j["rust"]["lag"], 0, "{j}");
    assert!(j["rust"]["corr"].as_f64().unwrap_or(0.0) >= j["old"]["corr"].as_f64().unwrap_or(1.0) - 0.01, "{j}");
    assert!(j["rust"]["snr"].as_f64().unwrap_or(0.0) >= j["old"]["snr"].as_f64().unwrap_or(99.0) - 1.0, "{j}");
    assert_eq!(j["rust_info"]["codec"], "opus");
}

#[test]
fn a_sentence_says_where_it_is_in_the_recording() {
    // 4 s recorded; a sentence that began 1.5 s ago is 1.5 s before the end of it
    let rec = RecShared::default();
    assert!(rec.at(aca_speech::wall() - 1.5).is_none());
    rec.set(Some(("2026-12-21_103000.ogg".into(), Arc::new(AtomicU64::new(4 * 16000)))));
    let (name, at) = rec.at(aca_speech::wall() - 1.5).expect("in the recording");
    assert_eq!(name, "2026-12-21_103000.ogg");
    assert!((at - 2.5).abs() < 0.05, "{at}");
}

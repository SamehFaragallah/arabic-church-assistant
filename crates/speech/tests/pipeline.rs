//! The pipeline's sentence cuts on 80 s of church sound (singing, a reading, singing) are the old engine's: the voice
//! detector, the sound kind and engine.py's rules for singing give the same cut points (no model needed: the cuts are
//! logged as they are made, as VF_SEG_LOG did). The finals with the model: the five recordings (tests/py/compare.py).
#![cfg(church_recording)]
use std::sync::mpsc::channel;

use aca_speech::pipeline::{Config, Pipeline};
use aca_speech::{FRAME, RATE};
use aca_speech_api::SpeechEvent;
use serde_json::Value;

#[test]
fn same_cuts_as_engine_py() {
    let data = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("data");
    let audio = aca_speech::wav::read_16k_mono(&data.join("church_cut.wav")).expect("church_cut.wav");
    let j: Value = serde_json::from_str(&std::fs::read_to_string(data.join("detectors_expected.json")).expect("expected")).expect("json");
    let (tx, rx) = channel();
    let cfg = Config { seg_log: true, auto_gain: false, ..Config::default() };
    let mut p = Pipeline::new(cfg, &aca_speech::engine_dir(), None, aca_speech::pipeline::emit_to(tx)).expect("pipeline");
    p.file_input = true;
    p.set_phrases(vec!["a song's line".into()], vec![]);
    let mut t = 0.0;
    for fr in audio.chunks(FRAME) {
        t += FRAME as f64 / RATE as f64;
        p.push(fr, t);
    }
    p.flush();
    drop(p);
    let mut got = vec![];
    let mut music = 0;
    let mut singing = vec![];
    for ev in rx.try_iter() {
        match ev {
            SpeechEvent::Log(s) if s.starts_with("sentence ") => got.push(s),
            SpeechEvent::Log(s) if s.contains("song's lines") => singing.push(s),
            SpeechEvent::Music(_) => music += 1,
            _ => {}
        }
    }
    let want: Vec<String> = j["segments"]["default"]
        .as_array()
        .expect("segments")
        .iter()
        .filter(|e| e[0] == "final")
        .map(|e| format!("sentence {}: {:.2} s of sound", e[1], e[2].as_f64().unwrap_or(0.0) / RATE as f64))
        .collect();
    let got_short: Vec<String> = got.iter().map(|s| s.split(", at").next().unwrap_or("").to_string()).collect();
    println!("{} sentences (python {}), {music} music looks, singing changes: {}", got.len(), want.len(), singing.len());
    assert_eq!(got_short, want);
    assert_eq!(singing.len(), j["songs"].as_array().map(|a| a.len()).unwrap_or(0));
    assert_eq!(music, j["music"].as_array().map(|a| a.len()).unwrap_or(0));
}

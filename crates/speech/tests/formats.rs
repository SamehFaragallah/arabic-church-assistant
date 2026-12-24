//! Sound files other than 16 kHz WAV: what phones send for a spoken command (WebM Opus as Chrome records it, Ogg Opus,
//! M4A AAC), MP3, FLAC, 44.1 kHz stereo WAV (made by tests/py/make_fixtures.py with PyAV from church_cut.wav, 50-53 s),
//! read as PyAV read them; a test recording played on the speakers while it is read (digital silence: nothing is
//! heard); and a spoken command in WebM through the real model (skipped when it is not on this computer).
#![cfg(church_recording)]
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use aca_speech::input::{FileInput, FrameQueue, Input, InputSpec};
use aca_speech_api::{SpeechEngine, SpeechEvent};
use serde_json::{Value, json};

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("data").join(name)
}

#[test]
fn phones_and_other_files_read_as_pyav_read_them() {
    let x = aca_speech::wav::read_16k_mono(&data("church_cut.wav")).expect("church_cut.wav");
    let seg = &x[50 * 16000..53 * 16000];
    let exp: Value = serde_json::from_str(&std::fs::read_to_string(data("formats_expected.json")).expect("expected")).expect("json");
    for (name, e) in exp.as_object().expect("files") {
        let y = aca_speech::decode::read_16k_mono(&data(name)).unwrap_or_else(|err| panic!("{name}: {err}"));
        let r: Vec<f32> = if name.contains("stereo") { seg[..8000].iter().map(|v| v * 0.75).collect() } else { seg.to_vec() };
        let n = r.len().min(y.len());
        let dot = |d: i64| -> f64 {
            let (a0, b0) = (d.max(0) as usize, (-d).max(0) as usize);
            (0..n - d.unsigned_abs() as usize).map(|i| r[a0 + i] as f64 * y[b0 + i] as f64).sum()
        };
        let lag = (-800i64..=800).max_by(|a, b| dot(*a).total_cmp(&dot(*b))).unwrap_or(0);
        let (a0, b0, m) = (lag.max(0) as usize, (-lag).max(0) as usize, n - lag.unsigned_abs() as usize);
        let (a, b) = (&r[a0..a0 + m], &y[b0..b0 + m]);
        let mean = |v: &[f32]| v.iter().map(|x| *x as f64).sum::<f64>() / v.len() as f64;
        let (ma, mb) = (mean(a), mean(b));
        let cov: f64 = a.iter().zip(b).map(|(p, q)| (*p as f64 - ma) * (*q as f64 - mb)).sum();
        let va: f64 = a.iter().map(|p| (*p as f64 - ma).powi(2)).sum();
        let vb: f64 = b.iter().map(|q| (*q as f64 - mb).powi(2)).sum();
        let corr = cov / (va * vb).sqrt();
        println!("{name}: {} samples (PyAV {}), {lag} late (PyAV {}), alike {corr:.4} (PyAV {})", y.len(), e["n"], e["lag"], e["corr"]);
        // (M4A: symphonia 0.5 does not read MP4's edit list, so AAC's encoder delay stays: 1024 samples of ffmpeg's
        // encoder (23 ms), 2112 of Apple's (48 ms); nothing for a spoken command or a test recording)
        let aac = name.ends_with(".m4a");
        assert!(corr >= e["corr"].as_f64().unwrap_or(1.0) - if aac { 0.02 } else { 0.01 }, "{name}");
        assert!((lag - e["lag"].as_i64().unwrap_or(0)).abs() <= if aac { 770 } else { 2 }, "{name}");
        assert!((y.len() as i64 - e["n"].as_i64().unwrap_or(0)).abs() <= 800, "{name}");
    }
}

#[test]
fn a_test_recording_is_played_while_it_is_read() {
    // one second of digital silence, 44.1 kHz stereo: played on the speakers, nothing is heard
    let dir = std::env::temp_dir().join(format!("aca-play-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let wav = dir.join("silence.wav");
    let spec = hound::WavSpec { channels: 2, sample_rate: 44100, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(&wav, spec).expect("wav");
    for _ in 0..44100 * 2 {
        w.write_sample(0i16).expect("sample");
    }
    w.finalize().expect("wav");
    let (tx, rx) = channel();
    let q = FrameQueue::new(2000);
    let spec = InputSpec::from_json(&json!({"kind": "file", "path": wav.to_string_lossy(), "play": true, "realtime": true}));
    let t0 = Instant::now();
    let f = FileInput::start(&spec, q.clone(), aca_speech::pipeline::emit_to(tx), aca_speech::decode::open, Some(aca_speech::play::opener())).expect("file");
    let ended = (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        f.core().finished.load(std::sync::atomic::Ordering::Relaxed)
    });
    let took = t0.elapsed().as_secs_f64();
    let _ = std::fs::remove_dir_all(&dir);
    let evs: Vec<SpeechEvent> = rx.try_iter().collect();
    let warned: Vec<&String> = evs.iter().filter_map(|e| if let SpeechEvent::Warn(m) = e { Some(m) } else { None }).collect();
    if !warned.is_empty() {
        println!("skipped the speakers: {warned:?}");
    }
    assert!(ended);
    // 1 s of sound = 31.25 frames, the last piece made whole, 40 silent frames after it
    assert_eq!(q.len(), 32 + 40);
    let last = evs.iter().rev().find_map(|e| if let SpeechEvent::File(v) = e { Some(v.clone()) } else { None }).unwrap_or_default();
    assert_eq!((last["state"].clone(), last["dur"].clone()), (json!("ended"), json!(1.0)));
    println!("1 s played in {took:.2} s");
    if warned.is_empty() {
        assert!(took > 0.8, "played as fast as it was heard: {took}");
    }
}

#[test]
fn a_spoken_command_from_a_phone() {
    let model = aca_speech::engine::model_path(&aca_speech::engine::EngineConfig::default());
    if !model.is_file() {
        println!("skipped: the model is not at {}", model.display());
        return;
    }
    struct NoDevices;
    impl aca_speech::input::AudioHost for NoDevices {
        fn list(&self) -> Value {
            aca_speech::devices::list_json(&[], &[], "")
        }
        fn open(&self, _: &InputSpec, _: Arc<FrameQueue>, _: aca_speech::pipeline::Emit) -> Result<Box<dyn Input>, String> {
            Err("no devices in this test".into())
        }
    }
    let s = aca_speech::Speech::new(aca_speech::engine::Parts { host: Arc::new(NoDevices), ..aca_speech::engine::Parts::system() }, Default::default());
    s.start();
    let t0 = Instant::now();
    while s.status()["state"] != "ready" && t0.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(50));
    }
    for f in ["voice.webm", "voice.m4a", "voice.ogg"] {
        let t = s.transcribe_once(&data(f)).expect("text");
        println!("{f}: {t}");
        assert!(t.chars().filter(|c| ('\u{600}'..='\u{6ff}').contains(c)).count() >= 5, "{f}: {t}");
    }
    s.stop();
}

//! The whole backend with the real speech engine and the model (Sameh's AI Speech Model v3, in-process): the test
//! recording church_cut.wav as the input through the server's own route, listening on, sentences on the event stream in
//! the old shape, history lines written, then a clean stop. No microphone (a stand-in that gives silence) and nothing
//! through the speakers (the recording is read without a player). Skipped when the model file is not there.
mod common;
use aca_app::SpeechChoice;
use aca_speech::input::{AudioHost, FileInput, FrameQueue, Input, InputCore, InputSpec, ThreadInput};
use aca_speech::pipeline::Emit;
use common::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// This computer's sound devices stood in for: a "microphone" of digital silence; a test recording read from its file
/// with no player.
struct NoDevices;
impl AudioHost for NoDevices {
    fn list(&self) -> Value {
        json!({ "mics": [{ "name": "Stand-in microphone", "default": true }], "speakers": [], "error": null, "loopback": false, "os": std::env::consts::OS })
    }
    fn open(&self, spec: &InputSpec, q: Arc<FrameQueue>, emit: Emit) -> Result<Box<dyn Input>, String> {
        if spec.kind == "file" {
            return Ok(Box::new(FileInput::start(spec, q, emit, aca_speech::system::open_sound, None)?));
        }
        let core = InputCore::new("mic", "Stand-in microphone", q);
        Ok(Box::new(ThreadInput::spawn(core, |c| {
            while !c.stopped() {
                c.put(vec![vec![0.0; aca_speech::FRAME]]);
                std::thread::sleep(Duration::from_millis(32));
            }
            Ok(())
        })?))
    }
}

#[test]
fn church_recording_through_the_whole_app() {
    let root = root();
    let model = root.join("engine").join("models").join("sameh-speech-model-v3").join("model-q4_k.gguf");
    if !model.is_file() {
        eprintln!("(no model at {}: skipped)", model.display());
        return;
    }
    let wav = root.join("crates").join("speech").join("tests").join("data").join("church_cut.wav");
    if !wav.is_file() {
        eprintln!("(no recording at {}: skipped)", wav.display());
        return;
    }
    let mut parts = aca_speech::engine::Parts::system();
    parts.host = Arc::new(NoDevices);
    parts.engine_dir = root.join("engine");
    let speech = Arc::new(aca_speech::Speech::new(parts, aca_speech::speech::Waits::default()));
    let net = internet();
    let data = scratch("engine");
    let b = start(options(&data, &net, SpeechChoice::Given(speech)));
    let port = b.ports.port;
    let ev = events(port);
    // the model loaded on this computer (graphics card, else the processor)
    let ready = ev.wait("speech", 180.0, |s| s["state"] == json!("ready"));
    assert!(ready.is_some(), "never ready: {:?}", ev.all("speech").last());
    let st = get(port, "/api/speech").json();
    assert!(st.is_object(), "{st}");
    // the test recording as the input, through the server's route (the console's "Test with a recording")
    let a = post(port, "/api/speech/input", &json!({ "kind": "file", "path": wav.to_string_lossy(), "play": false }));
    assert_eq!(a.status, 200, "{}", a.text());
    assert!(ev.wait("speech", 20.0, |s| s["listening"] == json!(true)).is_some(), "not listening");
    assert!(ev.wait("file", 20.0, |f| f["state"] == json!("playing")).is_some(), "no file events: {:?}", ev.names());
    // sentences, in the old shape: { text, final, lang, seg, start, dur, ms, ... } and the words before them
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(100) && ev.all("transcript").iter().filter(|t| t["final"] == json!(true)).count() < 3 {
        std::thread::sleep(Duration::from_millis(200));
    }
    let finals: Vec<Value> = ev.all("transcript").into_iter().filter(|t| t["final"] == json!(true)).collect();
    assert!(finals.len() >= 3, "sentences: {finals:?}\nlog: {:?}", get(port, "/api/speech").json());
    for f in &finals {
        assert!(f["text"].as_str().is_some_and(|t| !t.is_empty()), "{f}");
        for k in ["lang", "seg", "start", "dur", "ms"] {
            assert!(f.get(k).is_some_and(|v| !v.is_null()), "{k} missing in {f}");
        }
        assert!(f["start"].as_f64().is_some() && f["dur"].as_f64().is_some() && f["ms"].as_f64().is_some(), "{f}");
    }
    assert!(ev.all("transcript").iter().any(|t| t["final"] == json!(false)), "no words while being said");
    for f in &finals {
        eprintln!("heard: {} [{} s, {} ms]", f["text"], f["dur"], f["ms"]);
    }
    // the history: a line for each sentence, written a moment later
    let t0 = Instant::now();
    let heard = || -> usize {
        std::fs::read_dir(data.join("history")).into_iter().flatten().flatten()
            .map(|e| std::fs::read_to_string(e.path()).unwrap_or_default().lines().filter(|l| l.contains("\"type\":\"heard\"")).count()).sum()
    };
    while heard() < finals.len() && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(heard() >= finals.len(), "history: {} lines for {} sentences", heard(), finals.len());
    // a clean stop: the engine stopped, the log written, the data folder let go
    b.stop();
    assert_ne!(b.speech.status()["running"], json!(true), "{}", b.speech.status());
    let log = log_text(&data);
    assert!(log.contains("heard") && log.contains("Arabic Church Assistant is closing."), "{log}");
    assert!(!data.join("running.json").exists());
    // (nothing went to the internet's stand-in that should not have: only the media parts ask it, and never for speech)
    assert!(net.asked.lock().unwrap().iter().all(|l| !l.contains("soniox")), "{:?}", net.asked.lock().unwrap());
}

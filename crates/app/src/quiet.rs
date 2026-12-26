//! A speech engine that hears nothing (`--speech off`): to try the pages on this computer without opening a microphone
//! or loading the model. It keeps what it is told (listening, the input, the settings) and says so, as the real one does.
//!
//! `NoDevices` (`--speech silent`): the sound devices of the real engine replaced by none, so the real engine (the model,
//! the voice and singing detectors) can be tried or measured on a test recording without hearing the room or playing a
//! sound: its microphone is digital silence, and test recordings are read but never played. `NoMicrophone` (`--speech none`):
//! the same, as on a computer without any microphone.
use aca_speech::input::{AudioHost, FileInput, FrameQueue, Input, InputCore, InputSpec, ThreadInput};
use aca_speech::pipeline::Emit;
use aca_speech_api::{SpeechEngine, SpeechEvent};
use std::sync::Arc;
use std::time::Duration;
use serde_json::{Value, json};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, MutexGuard};

/// No sound devices (`--speech silent`): one "microphone" of silence; a test recording is read with no player.
pub struct NoDevices;
impl AudioHost for NoDevices {
    fn list(&self) -> Value {
        json!({ "mics": [{ "name": "Silence (no microphone)", "default": true }], "speakers": [], "error": null, "loopback": false, "os": std::env::consts::OS })
    }
    fn open(&self, spec: &InputSpec, q: Arc<FrameQueue>, emit: Emit) -> Result<Box<dyn Input>, String> {
        if spec.kind == "file" {
            // (no player: nothing is heard, whatever `play` says)
            return Ok(Box::new(FileInput::start(spec, q, emit, aca_speech::system::open_sound, None)?));
        }
        let core = InputCore::new("mic", "Silence (no microphone)", q);
        Ok(Box::new(ThreadInput::spawn(core, |c| {
            while !c.stopped() {
                c.put(vec![vec![0.0; aca_speech::FRAME]]);
                std::thread::sleep(Duration::from_millis(32));
            }
            Ok(())
        })?))
    }
}

/// A computer without a microphone (`--speech none`): the list is read, and nothing is in it.
pub struct NoMicrophone;
impl AudioHost for NoMicrophone {
    fn list(&self) -> Value {
        aca_speech::devices::list_json(&[], &[("Speakers".into(), true)], "")
    }
    fn open(&self, spec: &InputSpec, q: Arc<FrameQueue>, emit: Emit) -> Result<Box<dyn Input>, String> {
        if spec.kind == "mic" { Err("no microphone".into()) } else { NoDevices.open(spec, q, emit) }
    }
}

#[derive(Default)]
pub struct Quiet {
    on: Mutex<bool>,
    running: Mutex<bool>,
    cfg: Mutex<Value>,
    input: Mutex<Value>,
    log: Mutex<Vec<String>>,
    subs: Mutex<Vec<Sender<SpeechEvent>>>,
}

fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Quiet {
    fn tell(&self, e: SpeechEvent) {
        lk(&self.subs).retain(|s| s.send(e.clone()).is_ok());
    }
    fn tell_status(&self) {
        self.tell(SpeechEvent::Status(self.status()));
    }
}

impl SpeechEngine for Quiet {
    fn status(&self) -> Value {
        let (on, running) = (*lk(&self.on), *lk(&self.running));
        let state = if !running { "stopped" } else if on { "listening" } else { "ready" };
        json!({ "state": state, "message": if running { "Not listening on this computer (started with --speech off)." } else { "" },
            "installed": true, "listening": on && running, "running": running, "input": self.input(), "inputState": null, "file": null,
            "backlog": 0, "speed": null, "recording": null, "device": "none", "where": "nowhere", "gpu": "", "model": "", "test": null })
    }
    fn devices(&self) -> Value {
        json!({ "mics": [], "speakers": [], "error": "not looked at (--speech off)", "loopback": false, "os": std::env::consts::OS })
    }
    fn log(&self) -> Vec<String> {
        lk(&self.log).clone()
    }
    fn add_log(&self, line: &str) {
        let mut l = lk(&self.log);
        l.push(line.to_string());
        if l.len() > 400 {
            l.remove(0);
        }
    }
    fn listening(&self) -> bool {
        *lk(&self.on)
    }
    fn set_listening(&self, on: bool) {
        *lk(&self.on) = on;
        self.tell_status();
    }
    fn set_config(&self, patch: Value) {
        let mut c = lk(&self.cfg);
        if !c.is_object() {
            *c = json!({});
        }
        if let (Some(c), Value::Object(p)) = (c.as_object_mut(), patch) {
            c.extend(p);
        }
    }
    fn config(&self) -> Value {
        lk(&self.cfg).clone()
    }
    fn set_input(&self, spec: Value) {
        *lk(&self.input) = spec;
        self.tell_status();
    }
    fn input(&self) -> Value {
        let i = lk(&self.input).clone();
        if i.is_object() { i } else { json!({ "kind": "mic", "name": "" }) }
    }
    fn file_control(&self, _action: &str, _t: Option<f64>) {}
    fn set_phrases(&self, _songs: Vec<String>, _verses: Vec<String>) {}
    fn transcribe_once(&self, _file: &std::path::Path) -> Result<String, String> {
        Err("the speech engine is not running".into())
    }
    fn refresh_devices(&self) {
        self.tell(SpeechEvent::Devices(self.devices()));
    }
    fn set_cloud_key(&self, _key: &str) {}
    fn start(&self) {
        *lk(&self.running) = true;
        self.add_log("Speech engine started with --speech off: it hears nothing.");
        self.tell_status();
    }
    fn stop(&self) {
        *lk(&self.running) = false;
        self.tell_status();
    }
    fn restart(&self) {
        self.start();
    }
    fn subscribe(&self) -> Receiver<SpeechEvent> {
        let (tx, rx) = channel();
        lk(&self.subs).push(tx);
        rx
    }
}

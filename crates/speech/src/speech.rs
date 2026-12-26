//! The speech engine as the app sees it ([`aca_speech_api::SpeechEngine`]): the old `speech.js`, which ran the Python
//! engine as a child process and kept it running. Here the engine is a thread ([`crate::engine::Engine`]); "the engine
//! died" is a panic on it (caught, and started again after 1.5 s, 8 s or 30 s, as the child was), "the model sat on one
//! sentence for ever" is the engine leaving that sentence's worker behind and starting afresh with the model on the
//! processor, and "the engine stopped answering" is no word from it for 20 s (4 minutes while it starts): it is left
//! and a new one started. The state, the log and what the operator asked for (listening, the input, the settings, the
//! lines on the screen) live here and are given to each new engine.
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use aca_speech_api::{SpeechEngine, SpeechEvent};
use regex::Regex;
use serde_json::{Map, Value, json};

use crate::engine::{Cmd, Engine, EngineConfig, EngineOut, Exit, Init, Parts};
use crate::lock;

/// Waits of the engine object (speech.js's; tests make them shorter).
#[derive(Clone, Debug)]
pub struct Waits {
    /// after the engine stopped unexpectedly: the first two times in 2 minutes, up to five, more (s)
    pub restart: [f64; 3],
    /// after the model was stuck (s)
    pub stuck: f64,
    /// no word from the engine for this long: it is started again (s); while it starts or loads
    pub answer: f64,
    pub answer_loading: f64,
    /// how often that is looked at (s)
    pub watch: f64,
    /// a test recording's state is kept this long after it is over (s)
    pub file_kept: f64,
    /// a spoken command waits this long (s)
    pub command: f64,
}

impl Default for Waits {
    fn default() -> Self {
        Waits { restart: [1.5, 8.0, 30.0], stuck: 0.8, answer: 20.0, answer_loading: 240.0, watch: 3.0, file_kept: 4.0, command: 25.0 }
    }
}

struct St {
    state: String,
    message: String,
    /// device, where, gpu, model, test
    info: Map<String, Value>,
    log: VecDeque<String>,
    devices: Value,
    /// what the operator wants
    listening: bool,
    input: Value,
    config: Value,
    last_event: Instant,
    restarts: Vec<Instant>,
    stopping: bool,
    /// start again once the engine has stopped (restart)
    then_start: bool,
    input_state: Value,
    /// the test recording that is playing
    file: Value,
    hb: Value,
    phrases: (Vec<String>, Vec<String>),
    cloud_key: String,
    prev_input: Option<Value>,
    listen_before_file: Option<bool>,
    /// the engine running now (a number given to each; 0: none yet)
    run: u64,
    cmd: Option<Sender<Cmd>>,
    /// a pending start (restart after a crash): cancelled by a newer number
    timer: u64,
    /// the model was stuck: the next engine loads it on the processor
    force_cpu: bool,
    watched_at: Option<Instant>,
}

struct Inner {
    parts: Parts,
    waits: Waits,
    st: Mutex<St>,
    subs: Mutex<Vec<Sender<SpeechEvent>>>,
}

/// The speech engine object the app holds.
pub struct Speech {
    inner: Arc<Inner>,
}

impl Speech {
    /// The computer's devices and the model beside the engine.
    pub fn system() -> Speech {
        Speech::new(Parts::system(), Waits::default())
    }

    pub fn new(parts: Parts, waits: Waits) -> Speech {
        let inner = Arc::new(Inner {
            parts,
            waits,
            st: Mutex::new(St {
                state: "stopped".into(),
                message: String::new(),
                info: Map::new(),
                log: VecDeque::new(),
                devices: json!({"mics": [], "speakers": []}),
                listening: false,
                input: json!({"kind": "mic", "name": ""}),
                config: json!({"language": "auto", "pause": 0.5, "maxLen": 15, "sensitivity": 0.5, "device": "auto"}),
                last_event: Instant::now(),
                restarts: vec![],
                stopping: false,
                then_start: false,
                input_state: Value::Null,
                file: Value::Null,
                hb: json!({}),
                phrases: (vec![], vec![]),
                cloud_key: String::new(),
                prev_input: None,
                listen_before_file: None,
                run: 0,
                cmd: None,
                timer: 0,
                force_cpu: false,
                watched_at: None,
            }),
            subs: Mutex::new(vec![]),
        });
        let w = Arc::downgrade(&inner);
        let every = inner.waits.watch;
        let _ = std::thread::Builder::new().name("speech-watch".into()).spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs_f64(every));
                let Some(i) = w.upgrade() else { return };
                i.watch();
            }
        });
        Speech { inner }
    }
}

impl Drop for Speech {
    fn drop(&mut self) {
        self.inner.stop();
    }
}

static LOG_SKIP: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"Loading weights|it/s\]|Redirects are currently not supported").expect("pattern"));

fn base_name(p: &str) -> String {
    Path::new(p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

impl Inner {
    fn broadcast(&self, ev: SpeechEvent) {
        lock(&self.subs).retain(|s| s.send(ev.clone()).is_ok());
    }

    fn status_json(st: &St) -> Value {
        let mut v = json!({"state": st.state, "message": st.message, "installed": true, "listening": st.listening, "running": st.cmd.is_some(),
            "input": st.input, "inputState": st.input_state, "file": st.file, "backlog": st.hb["backlog"].as_u64().unwrap_or(0),
            "speed": st.hb["speed"], "recording": st.hb["recording"].as_bool().unwrap_or(false)});
        for (k, x) in &st.info {
            if !x.is_null() {
                v[k] = x.clone();
            }
        }
        v
    }

    fn emit_status(&self, st: &St) {
        self.broadcast(SpeechEvent::Status(Self::status_json(st)));
    }

    fn set_state(&self, st: &mut St, state: Option<&str>, message: Option<&str>) {
        if let Some(s) = state {
            st.state = s.into();
        }
        if let Some(m) = message {
            st.message = m.into();
        }
        self.emit_status(st);
    }

    fn add_log(&self, st: &mut St, line: &str) {
        let line = line.trim_end();
        if line.is_empty() || LOG_SKIP.is_match(line) {
            return;
        }
        st.log.push_back(line.to_string());
        while st.log.len() > 400 {
            st.log.pop_front();
        }
        self.broadcast(SpeechEvent::Log(line.to_string()));
    }

    fn send(st: &St, c: Cmd) -> bool {
        st.cmd.as_ref().is_some_and(|t| t.send(c).is_ok())
    }

    /// Runs `f` after `wait` seconds unless another start was planned or cancelled meanwhile.
    fn later(self: &Arc<Self>, st: &mut St, wait: f64, f: fn(&Arc<Inner>)) {
        st.timer += 1;
        let (token, w) = (st.timer, Arc::downgrade(self));
        let _ = std::thread::Builder::new().name("speech-timer".into()).spawn(move || {
            std::thread::sleep(Duration::from_secs_f64(wait));
            if let Some(i) = w.upgrade() {
                if lock(&i.st).timer == token {
                    f(&i);
                }
            }
        });
    }

    fn start(self: &Arc<Self>) {
        let mut st = lock(&self.st);
        self.start_locked(&mut st);
    }

    fn start_locked(self: &Arc<Self>, st: &mut St) {
        if st.cmd.is_some() {
            return;
        }
        st.stopping = false;
        st.run += 1;
        st.timer += 1; // (a restart planned before is not needed now)
        let run = st.run;
        self.set_state(st, Some("starting"), Some("Starting the speech engine…"));
        let (tx, rx) = channel();
        st.cmd = Some(tx.clone());
        st.last_event = Instant::now();
        let init = Init {
            cfg: EngineConfig::from_json(&st.config),
            phrases: st.phrases.clone(),
            input: st.input.clone(),
            listening: st.listening,
            key: st.cloud_key.clone(),
            force_cpu: st.force_cpu,
        };
        let out: Arc<dyn EngineOut> = Arc::new(GenOut { inner: Arc::downgrade(self), run });
        let (parts, w) = (self.parts.clone(), Arc::downgrade(self));
        let spawned = std::thread::Builder::new().name("speech-engine".into()).spawn(move || {
            let r = catch_unwind(AssertUnwindSafe(|| Engine::new(init, parts, out, tx).map(|e| e.run(rx))));
            let r = match r {
                Ok(r) => r,
                Err(e) => Err(crate::pipeline::panic_text(e)),
            };
            if let Some(i) = w.upgrade() {
                i.exited(run, r);
            }
        });
        if let Err(e) = spawned {
            st.cmd = None;
            self.set_state(st, Some("error"), Some(&format!("Could not start the speech engine: {e}")));
        }
    }

    /// The engine's thread ended (speech.js `child.on('exit')`).
    fn exited(self: &Arc<Self>, run: u64, r: Result<Exit, String>) {
        let mut st = lock(&self.st);
        if run != st.run {
            return; // (one that was left behind)
        }
        self.gone(&mut st, r);
    }

    fn gone(self: &Arc<Self>, st: &mut St, r: Result<Exit, String>) {
        st.cmd = None;
        st.hb = json!({});
        match &r {
            Ok(Exit::Stuck) => self.add_log(st, "(speech engine exited, code 43)"),
            Ok(_) => self.add_log(st, "(speech engine exited, code 0)"),
            Err(e) => {
                let line = format!("(speech engine stopped: {e})");
                self.add_log(st, &line);
            }
        }
        if st.stopping {
            self.set_state(st, Some("stopped"), Some("Stopped"));
            if std::mem::take(&mut st.then_start) {
                st.stopping = false;
                self.later(st, 0.3, |i| i.start());
            }
            return;
        }
        // It stopped itself on purpose, to be started afresh: the model sat on one sentence for ever. That is not a crash.
        if r == Ok(Exit::Stuck) {
            st.force_cpu = true;
            self.set_state(st, Some("error"), Some("The speech model was stuck. Restarting the speech engine…"));
            let w = self.waits.stuck;
            self.later(st, w, |i| i.start());
            return;
        }
        // it should never stop on its own: start it again, waiting longer if it keeps failing
        let now = Instant::now();
        st.restarts.retain(|t| now.duration_since(*t) < Duration::from_secs(120));
        st.restarts.push(now);
        let n = st.restarts.len();
        let wait = if n <= 2 { self.waits.restart[0] } else if n <= 5 { self.waits.restart[1] } else { self.waits.restart[2] };
        let msg = format!("The speech engine stopped unexpectedly. Restarting it in {} s… (Settings → Speech engine shows the log)", (wait + 0.5).floor());
        self.set_state(st, Some("error"), Some(&msg));
        self.later(st, wait, |i| i.start());
    }

    fn stop(self: &Arc<Self>) {
        let mut st = lock(&self.st);
        st.stopping = true;
        st.timer += 1;
        if st.cmd.is_none() {
            return;
        }
        Self::send(&st, Cmd::Quit);
        let (run, w) = (st.run, Arc::downgrade(self));
        let _ = std::thread::Builder::new().name("speech-stop".into()).spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            if let Some(i) = w.upgrade() {
                let mut st = lock(&i.st);
                if st.run == run && st.cmd.is_some() {
                    // (it did not stop: it is left, as the old engine's process was killed)
                    st.run += 1;
                    i.gone(&mut st, Ok(Exit::Quit));
                }
            }
        });
    }

    fn restart(self: &Arc<Self>) {
        let mut st = lock(&self.st);
        st.restarts.clear();
        if st.cmd.is_none() {
            return self.start_locked(&mut st);
        }
        st.then_start = true;
        drop(st);
        self.stop();
    }

    /// A stuck engine (no word from it for a while) is started again; while it starts it can be quiet longer. Not when
    /// this watch was itself held up (it comes 3 s apart).
    fn watch(self: &Arc<Self>) {
        let mut st = lock(&self.st);
        let now = Instant::now();
        let held = st.watched_at.is_some_and(|t| now.duration_since(t).as_secs_f64() > self.waits.watch + 5.0);
        st.watched_at = Some(now);
        if st.cmd.is_none() || held {
            return;
        }
        let quiet = now.duration_since(st.last_event).as_secs_f64();
        let limit = if st.state == "loading" || st.state == "starting" { self.waits.answer_loading } else { self.waits.answer };
        if quiet > limit {
            let line = format!("(no answer from the speech engine for {} s: restarting it)", quiet.round());
            self.add_log(&mut st, &line);
            st.run += 1; // (that one is left behind; what it still says is not listened to)
            st.cmd = None;
            st.hb = json!({});
            self.set_state(&mut st, Some("error"), Some("The speech engine stopped answering. Restarting it…"));
            self.later(&mut st, 1.0, |i| i.start());
        }
    }

    /// An event from engine number `run` (speech.js `onEvent`).
    fn event(self: &Arc<Self>, run: u64, ev: SpeechEvent) {
        let mut st = lock(&self.st);
        if run != st.run {
            return;
        }
        st.last_event = Instant::now();
        match ev {
            SpeechEvent::Status(v) => {
                let mut info = Map::new();
                for k in ["device", "where", "gpu", "model", "test"] {
                    info.insert(k.into(), v[k].clone());
                }
                st.info = info;
                let mut s = v["state"].as_str().unwrap_or("").to_string();
                if s == "ready" && st.listening {
                    s = "listening".into();
                }
                let m = v["message"].as_str().map(String::from);
                self.set_state(&mut st, Some(&s), m.as_deref());
                if s == "ready" || s == "listening" {
                    st.restarts.clear();
                }
            }
            SpeechEvent::Devices(d) => {
                st.devices = json!({"mics": d["mics"].as_array().cloned().unwrap_or_default(), "speakers": d["speakers"].as_array().cloned().unwrap_or_default(),
                                    "loopback": d["loopback"], "os": d["os"], "error": d["error"]});
                self.broadcast(SpeechEvent::Devices(st.devices.clone()));
            }
            SpeechEvent::Transcript(v) => {
                if v["final"] != json!(true) {
                    self.broadcast(SpeechEvent::Transcript(json!({"text": v["text"], "final": false, "lang": v["lang"], "seg": v["seg"]})));
                    return;
                }
                // rec, at: the sound file this sentence is in and how many seconds into it (when the service is recorded)
                let mut t = json!({"text": v["text"], "final": true, "lang": v["lang"], "seg": v["seg"], "start": v["start"], "dur": v["dur"], "ms": v["ms"]});
                if v["late"].as_bool().unwrap_or(false) {
                    t["late"] = json!(true);
                }
                if v["rec"].as_str().is_some_and(|r| !r.is_empty()) {
                    t["rec"] = v["rec"].clone();
                    t["at"] = v["at"].clone();
                }
                if v["score"].as_f64().is_some_and(|s| s != 0.0) {
                    t["score"] = v["score"].clone();
                }
                self.broadcast(SpeechEvent::Transcript(t));
                if v["billed"].as_f64().is_some_and(|b| b != 0.0) {
                    self.broadcast(SpeechEvent::Billed(json!({"seconds": v["billed"], "provider": v["provider"]})));
                }
            }
            SpeechEvent::File(f) => {
                let mut f = f;
                if let Some(o) = f.as_object_mut() {
                    o.remove("ev");
                }
                st.file = f.clone();
                let state = f["state"].as_str().unwrap_or("");
                let path = st.input["path"].as_str().unwrap_or("").to_string();
                if ["ended", "stopped", "error"].contains(&state) && st.input["kind"] == "file" && f["name"].as_str() == Some(base_name(&path).as_str()) {
                    st.input = st.prev_input.clone().unwrap_or_else(|| json!({"kind": "mic", "name": ""}));
                    // a test recording: afterwards, listening is as it was before the test
                    if st.listen_before_file == Some(false) && st.listening {
                        st.listen_before_file = None;
                        self.listen(&mut st, false);
                    }
                    let (wait, w) = (self.waits.file_kept, Arc::downgrade(self));
                    let _ = std::thread::Builder::new().name("speech-file".into()).spawn(move || {
                        std::thread::sleep(Duration::from_secs_f64(wait));
                        if let Some(i) = w.upgrade() {
                            let mut st = lock(&i.st);
                            let s = st.file["state"].as_str().unwrap_or("").to_string();
                            if !st.file.is_null() && s != "playing" && s != "paused" {
                                st.file = Value::Null;
                                i.broadcast(SpeechEvent::File(Value::Null));
                            }
                            i.emit_status(&st);
                        }
                    });
                }
                self.broadcast(SpeechEvent::File(f));
            }
            SpeechEvent::Warn(m) => {
                let line = format!("!! {m}");
                self.add_log(&mut st, &line);
                self.broadcast(SpeechEvent::Warn(m));
            }
            SpeechEvent::Log(m) => {
                let line = format!("{} {m}", chrono::Local::now().format("%H:%M:%S"));
                self.add_log(&mut st, &line);
            }
            SpeechEvent::Recording(r) => {
                let mut v = json!({"file": r["file"], "on": r["on"].as_bool().unwrap_or(false)});
                for k in ["began", "seconds"] {
                    if !r[k].is_null() {
                        v[k] = r[k].clone();
                    }
                }
                self.broadcast(SpeechEvent::Recording(v));
            }
            ev @ (SpeechEvent::Level(_) | SpeechEvent::Music(_) | SpeechEvent::Billed(_)) => self.broadcast(ev),
        }
    }

    fn input_state(&self, run: u64, v: Value) {
        let mut st = lock(&self.st);
        if run != st.run {
            return;
        }
        st.last_event = Instant::now();
        let ok = v["ok"].as_bool().unwrap_or(false);
        let message = v["message"].as_str().unwrap_or("").to_string();
        st.input_state = json!({"kind": v["kind"], "name": v["name"], "ok": ok, "message": message, "silent": v["silent"].as_bool().unwrap_or(false)});
        if let Some(raw) = v["raw"].as_bool() {
            st.input_state["raw"] = json!(raw); // (a microphone, once it is open: whether this is its raw sound)
        }
        if !ok && !message.is_empty() {
            self.add_log(&mut st, &format!("Input problem: {message}"));
        }
        self.emit_status(&st);
    }

    fn heartbeat(&self, run: u64, v: Value) {
        let mut st = lock(&self.st);
        if run == st.run {
            st.last_event = Instant::now();
            st.hb = v;
        }
    }

    fn listen(self: &Arc<Self>, st: &mut St, on: bool) {
        st.listening = on;
        if st.cmd.is_none() && on {
            self.start_locked(st);
        }
        Self::send(st, Cmd::Listen(on));
        if st.state == "ready" && on {
            self.set_state(st, Some("listening"), None);
        } else if st.state == "listening" && !on {
            self.set_state(st, Some("ready"), None);
        } else {
            self.emit_status(st);
        }
    }
}

/// What an engine says, to the engine object, marked with its number.
struct GenOut {
    inner: Weak<Inner>,
    run: u64,
}

impl EngineOut for GenOut {
    fn event(&self, ev: SpeechEvent) {
        if let Some(i) = self.inner.upgrade() {
            i.event(self.run, ev);
        }
    }
    fn input_state(&self, v: Value) {
        if let Some(i) = self.inner.upgrade() {
            i.input_state(self.run, v);
        }
    }
    fn heartbeat(&self, v: Value) {
        if let Some(i) = self.inner.upgrade() {
            i.heartbeat(self.run, v);
        }
    }
}

impl SpeechEngine for Speech {
    fn status(&self) -> Value {
        Inner::status_json(&lock(&self.inner.st))
    }
    fn devices(&self) -> Value {
        lock(&self.inner.st).devices.clone()
    }
    fn log(&self) -> Vec<String> {
        lock(&self.inner.st).log.iter().cloned().collect()
    }
    fn add_log(&self, line: &str) {
        let mut st = lock(&self.inner.st);
        self.inner.add_log(&mut st, line);
    }
    fn listening(&self) -> bool {
        lock(&self.inner.st).listening
    }
    fn set_listening(&self, on: bool) {
        let mut st = lock(&self.inner.st);
        self.inner.listen(&mut st, on);
    }
    fn set_config(&self, patch: Value) {
        let mut st = lock(&self.inner.st);
        let before = EngineConfig::from_json(&st.config);
        if let (Some(c), Some(p)) = (st.config.as_object_mut(), patch.as_object()) {
            for (k, v) in p {
                c.insert(k.clone(), v.clone());
            }
        }
        let now = EngineConfig::from_json(&st.config);
        let running = st.cmd.is_some();
        // (another service, model folder or device: the engine starts again with it, as the app restarted it)
        if running && (now.provider != before.provider || now.model_dir != before.model_dir || now.device != before.device) {
            drop(st);
            return self.restart();
        }
        Inner::send(&st, Cmd::Config(now));
    }
    fn config(&self) -> Value {
        lock(&self.inner.st).config.clone()
    }
    fn set_input(&self, spec: Value) {
        let mut st = lock(&self.inner.st);
        if spec["kind"] == "file" {
            if st.input["kind"] != "file" {
                st.prev_input = Some(st.input.clone());
                st.listen_before_file = Some(st.listening);
            }
            st.file = json!({"state": "starting", "t": 0, "dur": 0, "name": base_name(spec["path"].as_str().unwrap_or(""))});
        } else {
            st.prev_input = None;
        }
        st.input = spec.clone();
        if st.cmd.is_none() {
            self.inner.start_locked(&mut st);
        } else {
            Inner::send(&st, Cmd::Input(spec));
        }
        self.inner.emit_status(&st);
    }
    fn input(&self) -> Value {
        lock(&self.inner.st).input.clone()
    }
    fn file_control(&self, action: &str, t: Option<f64>) {
        Inner::send(&lock(&self.inner.st), Cmd::File(action.to_string(), t));
    }
    fn phone_sound(&self, pcm: &[i16], late: f64, lost: usize) {
        let st = lock(&self.inner.st);
        if st.input["kind"] == "phone" {
            Inner::send(&st, Cmd::Phone(pcm.to_vec(), late, lost));
        }
    }
    fn set_phrases(&self, songs: Vec<String>, verses: Vec<String>) {
        let mut st = lock(&self.inner.st);
        st.phrases = (songs.clone(), verses.clone());
        Inner::send(&st, Cmd::Phrases(songs, verses));
    }
    fn transcribe_once(&self, file: &Path) -> Result<String, String> {
        let audio = crate::decode::read_16k_mono(file)?;
        let (tx, rx) = channel();
        if !Inner::send(&lock(&self.inner.st), Cmd::Transcribe(audio, tx)) {
            return Err("the speech engine is not running".into());
        }
        match rx.recv_timeout(Duration::from_secs_f64(self.inner.waits.command)) {
            Ok(r) => r,
            Err(_) => Err("the speech engine took too long".into()),
        }
    }
    fn refresh_devices(&self) {
        Inner::send(&lock(&self.inner.st), Cmd::Devices);
    }
    fn set_cloud_key(&self, key: &str) {
        let mut st = lock(&self.inner.st);
        if st.cloud_key == key {
            return;
        }
        st.cloud_key = key.to_string();
        let running = st.cmd.is_some();
        drop(st);
        if running {
            self.restart();
        }
    }
    fn start(&self) {
        self.inner.start();
    }
    fn stop(&self) {
        self.inner.stop();
    }
    fn restart(&self) {
        self.inner.restart();
    }
    fn subscribe(&self) -> Receiver<SpeechEvent> {
        let (tx, rx) = channel();
        lock(&self.inner.subs).push(tx);
        rx
    }
}

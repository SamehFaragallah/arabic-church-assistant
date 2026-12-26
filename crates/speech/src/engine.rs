//! The engine's own thread: the old `engine.py` `Engine` around the [`Pipeline`]. It takes the app's commands, keeps an
//! input open (reopened when it dies or goes quiet, moved when devices are plugged in or out), feeds the frames to the
//! pipeline or to a live service, keeps the recording, warns of a silent feed, retries a model that would not load, falls
//! back from a live service to the model on this computer, and notices a model stuck on one sentence. It runs until it
//! is told to quit; `speech::Speech` (the old speech.js) starts it and starts it again.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aca_speech_api::SpeechEvent;
use serde_json::{Value, json};

use crate::asr::{AsrInfo, ModelLoader};
use crate::devices::{Sig, device_sig, has_device};
use crate::input::{AudioHost, FrameQueue, Input, InputSpec, PhoneInput};
use crate::live::{LiveContext, LiveError, LiveFactory, LiveOptions, LiveService, is_live};
use crate::model::Device;
use crate::pipeline::{Config, Emit, Pipeline};
use crate::recorder::Recorder;
use crate::{lock, py_round, wall};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The engine's settings (engine.py `cfg`, and what speech.js passed on its command line).
#[derive(Clone, Debug, PartialEq)]
pub struct EngineConfig {
    pub language: String,
    pub pause: f64,
    pub max_len: f64,
    pub sensitivity: f64,
    /// "local" (the model on this computer) or a live service ("soniox")
    pub provider: String,
    pub keyterms: Vec<String>,
    /// the folder for recordings of the service ("" for none)
    pub record: String,
    pub auto_gain: bool,
    /// a microphone's raw sound, past its driver's noise removal, when the driver has one (Windows: src/wasapi.rs)
    pub raw_mic: bool,
    /// how strongly the lines on the screen are preferred (None: the model's default)
    pub boost: Option<f64>,
    /// the model's folder ("" for the one beside the engine)
    pub model_dir: String,
    pub device: Device,
}

impl Default for EngineConfig {
    fn default() -> Self {
        EngineConfig::from_json(&json!({}))
    }
}

impl EngineConfig {
    /// From speech.js's `config` (`{ language, pause, maxLen, sensitivity, provider, modelDir, keyterms, record,
    /// autoGain, rawMic, boost, device }`).
    pub fn from_json(c: &Value) -> EngineConfig {
        let num = |k: &str, d: f64| c[k].as_f64().filter(|v| v.is_finite()).unwrap_or(d);
        EngineConfig {
            language: c["language"].as_str().filter(|l| ["auto", "ar", "en"].contains(l)).unwrap_or("auto").into(),
            pause: num("pause", 0.5),
            max_len: num("maxLen", 15.0),
            sensitivity: num("sensitivity", 0.5),
            provider: c["provider"].as_str().filter(|p| !p.is_empty()).unwrap_or("local").into(),
            keyterms: c["keyterms"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default(),
            record: c["record"].as_str().unwrap_or("").into(),
            auto_gain: c["autoGain"].as_bool().unwrap_or(true),
            raw_mic: c["rawMic"].as_bool().unwrap_or(true),
            boost: c["boost"].as_f64(),
            model_dir: c["modelDir"].as_str().unwrap_or("").into(),
            device: c["device"].as_str().and_then(Device::parse).unwrap_or(Device::Auto),
        }
    }
}

/// Waits and thresholds (the old engine's; tests make them shorter).
#[derive(Clone, Debug)]
pub struct Timing {
    /// a model or service that could not be started is tried again after these (s)
    pub retry: Vec<f64>,
    /// digital silence for this long, or next to nothing for `quiet`: the feed is muted (s)
    pub silent: f64,
    pub quiet: f64,
    /// the input is opened afresh for silence at most this often (s)
    pub reopen_silent: f64,
    /// a live input with no sound for this long has stopped (s)
    pub no_data: f64,
    /// … but its first sound may take this long after it is open, and opening it this long (slow drivers) (s)
    pub first_data: f64,
    pub opening: f64,
    /// the device lists are read this often (s)
    pub devices_every: f64,
    /// the chosen microphone is looked for after this long on the default one, and then 15 s, 30 s, ... 10 min (s)
    pub chosen_every: f64,
    /// one sentence taking longer than max(this, `stuck_per_s` times its length): the model is stuck (s)
    pub stuck: f64,
    pub stuck_per_s: f64,
    /// the heartbeat (s)
    pub heartbeat: f64,
}

impl Default for Timing {
    fn default() -> Self {
        Timing { retry: vec![30.0, 120.0, 300.0], silent: 20.0, quiet: 60.0, reopen_silent: 300.0, no_data: 2.5, first_data: 6.0, opening: 20.0, devices_every: 2.0, chosen_every: 15.0, stuck: 90.0, stuck_per_s: 8.0, heartbeat: 2.0 }
    }
}

/// Makes the model's loader for a configuration.
pub type LoaderFor = Arc<dyn Fn(&EngineConfig) -> Arc<dyn ModelLoader> + Send + Sync>;

/// The parts of the engine that tests replace: the sound devices, the model, the live services; and the waits.
#[derive(Clone)]
pub struct Parts {
    pub host: Arc<dyn AudioHost>,
    pub loader: LoaderFor,
    pub live: Option<Arc<dyn LiveFactory>>,
    /// silero_vad.onnx and sound_kind.onnx
    pub engine_dir: PathBuf,
    pub timing: Timing,
    /// the model's threads (None: about half the processor's)
    pub threads: Option<usize>,
}

impl Parts {
    /// The real ones: the computer's devices, the model from its folder, Soniox (its address from `VF_SONIOX_URL` if set).
    pub fn system() -> Parts {
        Parts {
            host: Arc::new(crate::system::SystemAudio::default()),
            loader: Arc::new(|c: &EngineConfig| -> Arc<dyn ModelLoader> { Arc::new(crate::asr::GgufLoader(model_path(c))) }),
            live: Some(Arc::new(crate::soniox::SonioxFactory::default())),
            engine_dir: crate::engine_dir(),
            timing: Timing::default(),
            threads: None,
        }
    }
}

/// The model's file for a configuration: `<modelDir>/model-q4_k.gguf`, or the one beside the engine.
pub fn model_path(c: &EngineConfig) -> PathBuf {
    let dir = if c.model_dir.is_empty() { crate::engine_dir().join("models").join(crate::model::MODEL_NAME) } else { PathBuf::from(&c.model_dir) };
    dir.join(crate::model::MODEL_FILE)
}

/// What the engine tells the engine object besides the app's events (speech.js's "input" and "hb").
pub trait EngineOut: Send + Sync {
    fn event(&self, ev: SpeechEvent);
    /// `{ kind, name, ok, message, silent }`
    fn input_state(&self, v: Value);
    /// `{ uptime, backlog, listening, input, inputKind, busy, oldest, silent, recording, speed }`
    fn heartbeat(&self, v: Value);
}

/// The app's commands (engine.py `command`).
pub enum Cmd {
    Listen(bool),
    Config(EngineConfig),
    Phrases(Vec<String>, Vec<String>),
    Input(Value),
    /// sound from the phone that is the microphone (`SpeechEngine::phone_sound`)
    Phone(Vec<i16>, f64, usize),
    File(String, Option<f64>),
    /// a spoken command: 16 kHz mono sound -> its text
    Transcribe(Vec<f32>, Sender<Result<String, String>>),
    Devices,
    LiveReady(String),
    LiveTrouble(String, bool),
    Quit,
}

/// Why the engine's thread ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Exit {
    Quit,
    /// the model sat on one sentence for ever: to be started afresh (the old exit code 43)
    Stuck,
    /// the engine object is gone
    Gone,
}

/// What the engine starts with (speech.js sent these the moment the engine started).
pub struct Init {
    pub cfg: EngineConfig,
    pub phrases: (Vec<String>, Vec<String>),
    pub input: Value,
    pub listening: bool,
    pub key: String,
    /// the graphics card failed before: the processor from the start
    pub force_cpu: bool,
}

/// The recording's name and how much sound it holds, for `rec`/`at` on sentences.
#[derive(Clone, Default)]
pub struct RecShared {
    rec: Arc<Mutex<Option<(String, Arc<AtomicU64>)>>>,
    /// the test recording played last: its name, and where in it each moment was
    test: Arc<Mutex<Option<(String, Arc<crate::input::Places>)>>>,
    /// when the newest sound was heard (wall clock)
    heard: Arc<AtomicU64>,
}

impl RecShared {
    /// Where in the recording a sound that began at `started` (wall clock) is: (file name, seconds into it). Worked out
    /// from how much sound the file holds now, so it stays right over a long service. (Now: when its newest sound was heard; a
    /// phone's may be a while ago.)
    pub fn at(&self, started: f64) -> Option<(String, f64)> {
        if let Some((name, places)) = lock(&self.test).as_ref() {
            if let Some(at) = places.at(started) {
                return Some((name.clone(), py_round(at, 2)));
            }
        }
        let g = lock(&self.rec);
        let (name, samples) = g.as_ref()?;
        let pos = samples.load(Ordering::Relaxed) as f64 / crate::RATE as f64;
        let now = Some(f64::from_bits(self.heard.load(Ordering::Relaxed))).filter(|t| *t > 0.0).unwrap_or_else(wall);
        Some((name.clone(), py_round((pos - (now - started)).max(0.0), 2)))
    }
    /// The newest frame is in the file.
    fn heard(&self, at: f64) {
        self.heard.store(at.to_bits(), Ordering::Relaxed);
    }
    pub fn set(&self, v: Option<(String, Arc<AtomicU64>)>) {
        *lock(&self.rec) = v;
    }
    pub fn set_test(&self, name: String, places: Arc<crate::input::Places>) {
        *lock(&self.test) = Some((name, places));
    }
}

/// Adds `rec`/`at` to a finished sentence while the service is being recorded, so the sound of any line in the log can
/// be found again.
fn with_rec(ev: SpeechEvent, rec: &RecShared) -> SpeechEvent {
    match ev {
        SpeechEvent::Transcript(mut v) if v["final"] == json!(true) && v.get("rec").is_none() => {
            let start = v["start"].as_f64().unwrap_or(0.0);
            if start != 0.0 {
                if let Some((name, at)) = rec.at(start) {
                    v["rec"] = json!(name);
                    v["at"] = json!(at);
                }
            }
            SpeechEvent::Transcript(v)
        }
        ev => ev,
    }
}

pub struct Engine {
    parts: Parts,
    out: Arc<dyn EngineOut>,
    emit: Emit,
    me: Sender<Cmd>,
    cfg: EngineConfig,
    key: String,
    /// what the app asked for (a fallback to "local" ends when listening stops)
    chosen: String,
    pipe: Pipeline,
    live: Option<Arc<dyn LiveService>>,
    listening: bool,
    frames: Arc<FrameQueue>,
    input: Option<Box<dyn Input>>,
    want_input: Value,
    input_fail: u32,
    input_retry_at: f64,
    devices_at: f64,
    devices_last: Option<Sig>,
    devices_seen: Option<Sig>,
    /// the list was read, and there is no microphone in it: none is opened until one is plugged in
    no_mics: bool,
    /// the newest list the devices' own thread read, and whether it is reading now
    devices_new: Arc<(Mutex<Option<Value>>, AtomicBool)>,
    chosen_at: f64,
    chosen_tries: u32,
    /// failed tries to start the model or service (tried again after 30 s, 2 min, 5 min)
    load_tries: usize,
    retry_at: Option<f64>,
    /// listening stopped after a fallback: going back to the chosen service once the last sentences are done
    switch_back_at: Option<f64>,
    /// when the input last gave anything but digital silence, and anything above -65 dB
    last_sound: f64,
    last_loud: f64,
    silent: bool,
    silence_reopened: f64,
    recorder: Option<Recorder>,
    /// whether the input gives a microphone's raw sound, as the app was told (None: it is still being opened)
    raw_told: Option<bool>,
    /// why an input could not be opened, as it was last written down
    open_told: String,
    /// how the sound was while it was recorded, a line for the log
    check: crate::check::SoundCheck,
    /// nothing comes from the phone
    gap: bool,
    rec: RecShared,
    last_hb: f64,
    started: f64,
}

impl Engine {
    pub fn new(init: Init, parts: Parts, out: Arc<dyn EngineOut>, me: Sender<Cmd>) -> Result<Engine, String> {
        let rec = RecShared::default();
        let emit: Emit = {
            let (o, rec) = (out.clone(), rec.clone());
            Arc::new(move |ev| o.event(with_rec(ev, &rec)))
        };
        let cfg = init.cfg;
        let local = !is_live(&cfg.provider);
        let pc = Config {
            language: cfg.language.clone(),
            pause: cfg.pause,
            max_len: if local { cfg.max_len } else { 10.0 },
            sensitivity: cfg.sensitivity,
            boost: cfg.boost,
            auto_gain: cfg.auto_gain,
            device: if init.force_cpu { Device::Cpu } else { cfg.device },
            threads: parts.threads,
            ..Config::default()
        };
        let loader = (parts.loader)(&cfg);
        let mut pipe = Pipeline::new(pc, &parts.engine_dir, None, emit.clone())?;
        pipe.set_loader(Some(loader));
        pipe.listening = init.listening;
        pipe.set_phrases(init.phrases.0, init.phrases.1);
        let now = wall();
        Ok(Engine {
            chosen: cfg.provider.clone(),
            key: init.key,
            cfg,
            parts,
            out,
            emit,
            me,
            pipe,
            live: None,
            listening: init.listening,
            frames: FrameQueue::new(2000),
            input: None,
            want_input: init.input,
            input_fail: 0,
            input_retry_at: 0.0,
            devices_at: 0.0,
            devices_last: None,
            devices_seen: None,
            no_mics: false,
            devices_new: Arc::default(),
            chosen_at: 0.0,
            chosen_tries: 0,
            load_tries: 0,
            retry_at: None,
            switch_back_at: None,
            last_sound: now,
            last_loud: now,
            silent: false,
            silence_reopened: 0.0,
            recorder: None,
            raw_told: None,
            open_told: String::new(),
            check: Default::default(),
            gap: false,
            rec,
            last_hb: 0.0,
            started: now,
        })
    }

    fn log(&self, s: &str) {
        (self.emit)(SpeechEvent::Log(s.to_string()));
    }

    fn warn(&self, s: &str) {
        (self.emit)(SpeechEvent::Warn(s.to_string()));
    }

    fn local(&self) -> bool {
        !is_live(&self.cfg.provider)
    }

    /// The live service in use, if the chosen one is live.
    fn live_now(&self) -> Option<&Arc<dyn LiveService>> {
        if self.local() { None } else { self.live.as_ref() }
    }

    fn live_info(l: &Arc<dyn LiveService>) -> AsrInfo {
        AsrInfo { device: "cloud".into(), place: l.describe(), gpu: String::new(), label: l.label(), test: None }
    }

    // ---------------------------------------------------------------- the model or the service
    fn load_model(&mut self) {
        if !self.local() {
            return self.load_live();
        }
        self.pipe.live = false;
        self.pipe.load();
    }

    /// The model or the service could not be started: it is tried again after 30 seconds, 2 minutes and 5 minutes.
    fn retry_load(&mut self, now: f64) {
        let Some(&wait) = self.parts.timing.retry.get(self.load_tries) else { return };
        self.load_tries += 1;
        self.log(&format!("It will be tried again in {} s.", crate::fmt_g(wait)));
        self.retry_at = Some(now + wait);
    }

    fn check_load(&mut self, now: f64) {
        match self.pipe.take_load_note() {
            Some(Ok(())) => self.load_tries = 0,
            Some(Err(_)) => self.retry_load(now),
            None => {}
        }
        if self.retry_at.is_some_and(|t| now >= t) {
            self.retry_at = None;
            let none = if self.local() { !self.pipe.has_model() } else { self.live.is_none() };
            if none && self.pipe.state() == "error" {
                self.load_model();
            }
        }
        if let Some(t0) = self.switch_back_at {
            // (the last sentences are finished first)
            if self.pipe.backlog() > 0 && now - t0 < 15.0 {
                return;
            }
            self.switch_back_at = None;
            if self.listening || self.cfg.provider == self.chosen || !is_live(&self.chosen) {
                return;
            }
            self.log(&format!("Listening stopped: going back to the chosen speech service ({}).", self.chosen));
            self.cfg.provider = self.chosen.clone();
            self.pipe.unload();
            self.load_model();
        }
    }

    /// The online service could not be started. A lasting reason (no key, key refused, out of credit): the model on
    /// this computer takes over if it is there. Anything else is tried again.
    fn service_failed(&mut self, e: LiveError, now: f64) {
        if e.permanent && self.fall_back_to_local(&e.message, true) {
            return;
        }
        self.pipe.status("error", &e.message, None);
        if !e.permanent {
            self.retry_load(now);
        }
    }

    /// A service that is sent the sound as it is heard (Soniox).
    fn load_live(&mut self) {
        let name = self.cfg.provider.clone();
        let now = wall();
        let Some(f) = self.parts.live.clone() else {
            return self.service_failed(LiveError::new(format!("The speech service “{name}” is not in this version."), true), now);
        };
        self.pipe.status("loading", &format!("Starting {}…", f.label(&name)), None);
        let ctx = {
            let (r, t) = (self.me.clone(), self.me.clone());
            LiveContext {
                emit: self.emit.clone(),
                ready: Arc::new(move |m| {
                    let _ = r.send(Cmd::LiveReady(m));
                }),
                trouble: Arc::new(move |m, p| {
                    let _ = t.send(Cmd::LiveTrouble(m, p));
                }),
            }
        };
        let opts = LiveOptions { language: self.cfg.language.clone(), sensitivity: self.cfg.sensitivity, pause: self.cfg.pause, key: self.key.clone(), keyterms: self.cfg.keyterms.clone() };
        match f.start(&name, opts, ctx) {
            Ok(svc) => {
                if self.listening {
                    svc.set_listening(true);
                }
                self.live = Some(svc);
                self.pipe.live = true;
            }
            Err(e) => self.service_failed(e, now),
        }
    }

    fn live_ready(&mut self, message: &str) {
        self.load_tries = 0;
        let info = self.live.as_ref().map(Self::live_info);
        self.pipe.status("ready", message, info.as_ref());
    }

    fn live_trouble(&mut self, message: &str, permanent: bool) {
        if self.local() {
            return; // it has already been replaced by the model on this computer
        }
        if !self.fall_back_to_local(message, permanent) && permanent {
            self.pipe.status("error", message, None);
        }
    }

    /// The online service keeps failing (no internet?): the model on this computer, if it is there, until listening
    /// stops (then the chosen service is tried again: switch_back). permanent: the service refuses (key, credit), so it
    /// is not tried again until the engine is started again (which a new key in Settings does). -> true if it switched.
    fn fall_back_to_local(&mut self, why: &str, permanent: bool) -> bool {
        let mut why = why.trim().to_string();
        if !why.ends_with(['.', '?', '!']) {
            why.push('.');
        }
        if !self.pipe.has_loader() {
            // (the old app had Google listen through Chrome then; the Rust app has no Google)
            if !permanent {
                self.warn(&format!("{why} Retrying…"));
            }
            return false;
        }
        self.warn(&format!(
            "{why} Using the speech model on this PC {}",
            if permanent { "instead. (Settings → Listening has the service's key.)" } else { "for now; the chosen service is tried again when listening is stopped." }
        ));
        self.cfg.provider = "local".into();
        if permanent {
            self.chosen = "local".into();
        }
        if let Some(old) = self.live.take() {
            // (not on this thread: it may be waiting on the network)
            std::thread::spawn(move || old.close());
        }
        self.apply_config();
        self.load_model();
        true
    }

    // ---------------------------------------------------------------- inputs
    fn open_input(&mut self) {
        self.pipe.new_input(); // (another microphone: its own level)
        self.raw_told = None;
        if let Some(old) = self.input.take() {
            if old.core().kind == "phone" {
                self.pipe.flush(); // (what was being said may still wait for its rest)
            }
            old.stop();
        }
        let spec = InputSpec { raw: self.cfg.raw_mic, ..InputSpec::from_json(&self.want_input) };
        let opened = if spec.kind == "phone" {
            // (no device of this computer: its sound comes in as Cmd::Phone)
            PhoneInput::start(self.frames.clone()).map(|p| Box::new(p) as Box<dyn Input>)
        } else if spec.kind == "mic" && self.no_mics {
            // (the console asks for a phone's; one plugged in is opened as soon as it is listed: watch_devices)
            Err("no microphone".into())
        } else {
            self.parts.host.open(&spec, self.frames.clone(), self.emit.clone())
        };
        match opened {
            Ok(inp) => {
                self.open_told.clear();
                self.pipe.file_input = inp.core().kind == "file";
                if self.pipe.file_input {
                    self.rec.set_test(inp.core().label(), inp.core().places.clone());
                }
                std::thread::sleep(Duration::from_millis(150));
                let (label, err) = (inp.core().label(), inp.core().error());
                self.out.input_state(json!({"kind": inp.core().kind, "name": if label.is_empty() { spec.name.clone() } else { label },
                                            "ok": err.is_empty(), "message": err}));
                self.input = Some(inp);
            }
            Err(e) => {
                self.out.input_state(json!({"kind": spec.kind, "name": spec.name, "ok": false, "message": e}));
                if self.open_told != e {
                    self.log(&format!("Could not open the input: {e}"));
                    self.open_told = e;
                    self.say_no_mic();
                }
            }
        }
    }

    /// Listening, on a computer without a microphone.
    fn say_no_mic(&self) {
        if self.listening && self.no_mics && self.input.is_none() && self.want_input["kind"] == "mic" {
            self.warn("There is no microphone on this computer. Plug one in, or use a phone's (Listen to → A phone's microphone).");
        }
    }

    /// Once a microphone is open: whether it gives its raw sound (Settings says so when its driver has none).
    fn tell_raw(&mut self) {
        let Some(c) = self.input.as_ref().map(|i| i.core()).filter(|c| c.kind == "mic" && !c.is_opening() && c.error().is_empty()) else { return };
        let raw = c.is_raw();
        if self.raw_told != Some(raw) {
            let label = c.label();
            self.raw_told = Some(raw);
            self.out.input_state(json!({"kind": "mic", "name": label, "ok": true, "silent": self.silent, "message": "", "raw": raw}));
        }
    }

    /// Never stop listening: an input that died or went quiet is reopened.
    fn check_input(&mut self, now: f64) {
        let Some(inp) = self.input.as_ref() else {
            if now >= self.input_retry_at {
                self.open_input();
                if self.input.is_none() {
                    // (no at once, as a Mac says to "this PC's sound" in settings that came from Windows: not asked, and not
                    // written down, twenty times a second; nor at all while there is no microphone)
                    self.input_retry_at = now + if self.no_mics { 3600.0 } else { 5.0 };
                }
            }
            return;
        };
        let c = inp.core();
        if c.kind == "file" {
            let err = c.error();
            if (c.finished.load(Ordering::Relaxed) && self.frames.is_empty()) || !err.is_empty() {
                if !err.is_empty() {
                    (self.emit)(SpeechEvent::File(json!({"state": "error", "message": err, "name": c.label()})));
                }
                self.input = None;
                let after = self.want_input.get("after").cloned().filter(|a| a.is_object()).unwrap_or_else(|| json!({"kind": "mic", "name": ""}));
                self.want_input = after;
                self.input_retry_at = now + 0.5;
            }
            return;
        }
        let t = &self.parts.timing;
        let (quiet, most) = if c.is_opening() { (now - c.started, t.opening) } else { (now - c.last_data(), if c.waits_for_first() { t.first_data } else { t.no_data }) };
        let err = c.error();
        if !err.is_empty() || !c.running() || quiet > most {
            let why = if !err.is_empty() {
                err
            } else if !c.running() {
                "it stopped".into()
            } else if c.is_opening() {
                "it did not open".into()
            } else {
                "no sound for a few seconds".into()
            };
            self.input_fail += 1;
            let label = c.label();
            self.log(&format!("Input '{}' problem ({why}); reopening (attempt {}).", if label.is_empty() { c.kind } else { &label }, self.input_fail));
            if self.input_fail == 1 || self.input_fail == 3 || self.input_fail % 10 == 0 {
                // (a Mac's person has to let the app hear the microphone: said as it is, src/mac.rs)
                let said = why.strip_prefix("this Mac ").map(|w| format!("This Mac {w}."));
                self.warn(&said.unwrap_or_else(|| format!("The input stopped ({why}). Reconnecting…")));
            }
            inp.stop();
            self.input = None;
            self.input_retry_at = now + (0.3 * self.input_fail as f64).min(5.0);
        } else if c.fallback.load(Ordering::Relaxed) {
            self.chosen_back(now);
        } else if now - c.started > 5.0 {
            if quiet < 0.5 && self.input_fail > 0 {
                self.input_fail = 0;
            }
            self.chosen_tries = 0; // (the chosen microphone is open)
        }
    }

    /// On the default microphone because the chosen one was not there: it is opened again when the computer lists the
    /// chosen one (the list the device watch reads every 2 s), not every 15 s whatever the list says, as until 3.4.17
    /// (3-4 Dec: the chosen microphone, not plugged in, was tried every 15 s all day). Listed but still not opened: tried
    /// again less and less often (15 s, 30 s, 1 min ... 10 min).
    fn chosen_back(&mut self, now: f64) {
        let name = self.want_input["name"].as_str().unwrap_or("").to_string();
        let Some(inp) = self.input.as_ref() else { return };
        let every = self.parts.timing.chosen_every;
        if name.is_empty() || now - inp.core().started < every || now < self.chosen_at {
            return;
        }
        self.chosen_at = now + every;
        let listed = self.devices_last.as_ref().is_some_and(|s| has_device(&s.mics, &name));
        if !listed {
            return;
        }
        self.chosen_tries += 1;
        self.chosen_at = now + (every * 2f64.powi(self.chosen_tries as i32 - 1)).min(every * 40.0);
        self.log(&format!("The microphone “{name}” is listed by Windows: opening it (try {}).", self.chosen_tries));
        inp.stop();
        self.input = None;
        self.input_retry_at = now;
    }

    // ---------------------------------------------------------------- devices plugged in or out
    fn send_devices(&mut self, d: Option<Value>) {
        let d = d.unwrap_or_else(|| self.parts.host.list());
        let sig = device_sig(&d);
        self.no_mics = sig.mics.is_empty() && d["error"].as_str().unwrap_or("").is_empty();
        self.devices_last = Some(sig);
        (self.emit)(SpeechEvent::Devices(d));
    }

    /// A device plugged in or out while the app is open: the lists go to the app again, and the input moves when it
    /// has to: to the chosen microphone when it comes back, to the new default, away from a device that is gone.
    fn watch_devices(&mut self, now: f64) {
        if self.input.as_ref().is_some_and(|i| i.core().kind == "file") {
            return; // (a test recording: looked at again when it is over)
        }
        // (read on a thread of its own: with a slow driver, or while a device is being plugged in, Windows takes its time,
        // and until 22 Dec 2026 the engine heard nothing meanwhile, every 2 seconds)
        if now - self.devices_at >= self.parts.timing.devices_every && !self.devices_new.1.swap(true, Ordering::AcqRel) {
            self.devices_at = now;
            let (host, new) = (self.parts.host.clone(), self.devices_new.clone());
            let read = std::thread::Builder::new().name("sound-devices".into()).spawn(move || {
                let d = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| host.list())).ok();
                *lock(&new.0) = d;
                new.1.store(false, Ordering::Release);
            });
            if read.is_err() {
                self.devices_new.1.store(false, Ordering::Release);
            }
        }
        let Some(d) = lock(&self.devices_new.0).take() else { return };
        let sig = device_sig(&d);
        let failed = !d["error"].as_str().unwrap_or("").is_empty() && sig.mics.is_empty() && sig.speakers.is_empty();
        let Some(old) = self.devices_last.clone().filter(|o| *o != sig && !failed) else {
            if self.devices_last.is_none() {
                self.devices_last = Some(sig);
            }
            return;
        };
        if Some(&sig) != self.devices_seen.as_ref() {
            // (a device plugged in shows up in steps: act on a list read the same twice)
            self.devices_seen = Some(sig);
            return;
        }
        self.devices_seen = None;
        self.send_devices(Some(d));
        let came: Vec<String> = sig.mics.iter().filter(|n| !old.mics.contains(n)).cloned().collect();
        let went: Vec<String> = old.mics.iter().filter(|n| !sig.mics.contains(n)).cloned().collect();
        let mut said = vec![];
        if !came.is_empty() {
            said.push(format!("plugged in: {}", came.join(", ")));
        }
        if !went.is_empty() {
            said.push(format!("unplugged: {}", went.join(", ")));
        }
        if sig.mic != old.mic {
            said.push(format!("default microphone now: {}", if sig.mic.is_empty() { "(none)" } else { &sig.mic }));
        }
        if sig.speakers != old.speakers || sig.speaker != old.speaker {
            said.push("speakers changed".into());
        }
        self.log(&format!("Sound devices changed: {}", if said.is_empty() { "(names only)".to_string() } else { said.join("; ") }));
        let kind = self.want_input["kind"].as_str().unwrap_or("mic").to_string();
        let name = self.want_input["name"].as_str().unwrap_or("").to_string();
        let label = self.input.as_ref().map(|i| i.core().label()).unwrap_or_default();
        let fallback = self.input.as_ref().is_some_and(|i| i.core().fallback.load(Ordering::Relaxed));
        let mv = match kind.as_str() {
            // the default microphone: follow it, as the computer does
            "mic" if name.is_empty() => sig.mic != old.mic || has_device(&went, &label),
            "mic" => has_device(&came, &name) || has_device(&went, &name) || (fallback && sig.mic != old.mic),
            "loopback" if name.is_empty() => sig.speaker != old.speaker,
            "loopback" => has_device(&sig.speakers, &name) != has_device(&old.speakers, &name),
            _ => false,
        };
        if mv || self.input.is_none() {
            self.log("Opening the input again on the devices there now.");
            self.input_fail = 0;
            self.open_input();
        }
    }

    /// A microphone that gives digital silence for 20 s, or next to nothing for a minute, while listening: the sound
    /// desk's feed is muted or unplugged, and the app would sit there "listening" to nothing. The input is opened afresh
    /// once (some drivers go quiet after a device change); if it stays silent, the app is told, until the sound is back.
    fn check_silence(&mut self, now: f64) {
        let kind = self.input.as_ref().map_or("", |i| i.core().kind);
        if !self.listening || !["mic", "phone"].contains(&kind) {
            (self.last_sound, self.last_loud) = (now, now);
            if self.silent {
                self.set_silent(false);
            }
            return;
        }
        let t = &self.parts.timing;
        if now - self.last_sound <= t.silent && now - self.last_loud <= t.quiet {
            if self.silent && now - self.last_loud < 2.0 {
                self.set_silent(false);
            }
            return;
        }
        if kind == "mic" && now - self.silence_reopened > t.reopen_silent {
            self.silence_reopened = now;
            (self.last_sound, self.last_loud) = (now, now); // (the fresh input gets its 20 s / 60 s)
            if let Some(inp) = self.input.take() {
                let label = inp.core().label();
                self.log(&format!("No sound from '{}' for a while: opening it afresh.", if label.is_empty() { inp.core().kind } else { &label }));
                inp.stop();
            }
            self.input_retry_at = now;
        } else if !self.silent {
            self.set_silent(true);
        }
    }

    /// Nothing comes from the phone just now: the level shown falls, and the live words hold all that was heard. The sentence
    /// stays open: its rest comes late, or silence in its place (`PhoneLine`), and a sentence cut in two loses words.
    fn phone_gap(&mut self) {
        let gap = self.input.as_ref().is_some_and(|i| i.core().in_gap());
        if gap && !self.gap {
            self.pipe.no_sound();
        }
        self.gap = gap;
    }

    fn set_silent(&mut self, on: bool) {
        self.silent = on;
        let label = self.input.as_ref().map(|i| i.core().label()).unwrap_or_default();
        let name = if !label.is_empty() { label } else { self.want_input["name"].as_str().filter(|n| !n.is_empty()).unwrap_or("the microphone").to_string() };
        let kind = self.input.as_ref().map(|i| i.core().kind).unwrap_or("mic");
        if on && kind == "phone" {
            self.warn("No sound is coming from the phone. Is its page still open?");
        } else if on {
            let msg = format!("No sound is coming from “{name}”. Is the sound desk's feed to this PC muted or unplugged?");
            self.warn(&msg);
        } else {
            self.log("Sound is coming from the input again.");
        }
        self.out.input_state(json!({"kind": kind, "name": name, "ok": true, "silent": on, "message": "", "raw": self.raw_told}));
    }

    // ---------------------------------------------------------------- the recording
    /// Keeps what is listened to as a sound file, when that is turned on (never a test recording being played). One file
    /// for each stretch of listening: the microphone opened again in the middle of it (unplugged, plugged in, the chosen
    /// one tried again, a stream that stopped) goes on in the same file. Until 3.4.17 the file ended whenever the input
    /// was opened again: on 3 and 4 Dec the chosen microphone was not plugged in, the default one was opened again every
    /// 15 s, and every recording, and every report to the developer, was 15 s long.
    fn record(&mut self) {
        let file = self.input.as_ref().is_some_and(|i| i.core().kind == "file");
        if self.cfg.record.is_empty() || !self.listening || file {
            if self.recorder.is_some() {
                self.close_recorder();
            }
            return;
        }
        if self.recorder.is_none() {
            let log = {
                let e = self.emit.clone();
                Arc::new(move |s: &str| e(SpeechEvent::Log(s.to_string()))) as crate::model::Logger
            };
            match Recorder::start(std::path::Path::new(&self.cfg.record), log) {
                Ok(r) => {
                    self.log(&format!("Recording what is listened to: {}", r.path.display()));
                    (self.emit)(SpeechEvent::Recording(json!({"file": r.name, "on": true, "began": py_round(r.began, 3)})));
                    self.rec.set(Some((r.name.clone(), r.samples.clone())));
                    self.recorder = Some(r);
                }
                Err(e) => {
                    self.log(&format!("Could not start the recording: {e}"));
                    self.cfg.record.clear();
                    return;
                }
            }
        }
        if let Some(r) = self.recorder.as_mut() {
            r.write(self.pipe.frame());
        }
    }

    fn close_recorder(&mut self) {
        self.rec.set(None);
        if let Some(r) = self.recorder.take() {
            if let Some(l) = std::mem::take(&mut self.check).line() {
                self.log(&l);
            }
            (self.emit)(SpeechEvent::Recording(json!({"file": r.name, "on": false, "seconds": py_round(r.pos(), 1)})));
            r.close();
        }
    }

    // ---------------------------------------------------------------- commands
    fn apply_config(&mut self) {
        let c = &self.cfg;
        let max_len = if self.local() { c.max_len } else { 10.0 };
        self.pipe.configure(&c.language, c.pause, max_len, c.sensitivity, c.auto_gain, c.boost);
        if let Some(l) = self.live_now() {
            l.configure(&c.language, c.sensitivity, c.pause, &c.keyterms);
        }
    }

    /// -> false when told to quit
    fn command(&mut self, c: Cmd, now: f64) -> bool {
        match c {
            Cmd::Listen(on) => {
                if on != self.listening {
                    self.listening = on;
                    self.pipe.set_listening(on);
                    if let Some(l) = self.live_now() {
                        l.set_listening(on);
                    }
                    if !on && self.cfg.provider != self.chosen {
                        self.switch_back_at = Some(now);
                    }
                    if !on {
                        self.close_recorder();
                    }
                    self.say_no_mic();
                }
            }
            Cmd::Config(c) => {
                // (the service, the model's folder and the device need the engine started again: speech::Speech does it)
                let (provider, model_dir, device) = (self.cfg.provider.clone(), self.cfg.model_dir.clone(), self.cfg.device);
                let raw = self.cfg.raw_mic;
                self.cfg = EngineConfig { provider, model_dir, device, ..c };
                self.apply_config();
                if self.cfg.raw_mic != raw && self.input.as_ref().is_some_and(|i| i.core().kind == "mic") {
                    self.input_fail = 0;
                    self.open_input();
                }
            }
            Cmd::Phrases(songs, verses) => {
                // the lines likely to be said now (the verses on the screen and the next ones, and the songs shown lately)
                let clean = |xs: Vec<String>| -> Vec<String> { xs.into_iter().filter(|x| !crate::py_strip(x).is_empty()).map(|x| x.chars().take(300).collect()).take(400).collect() };
                self.pipe.set_phrases(clean(songs), clean(verses));
            }
            Cmd::Input(mut spec) => {
                if spec["kind"] == "file" {
                    let prev = if self.want_input["kind"] != "file" { Some(self.want_input.clone()) } else { self.want_input.get("after").cloned() };
                    spec["after"] = prev.filter(|p| p.is_object()).unwrap_or_else(|| json!({"kind": "mic", "name": ""}));
                }
                let fallback = self.input.as_ref().is_some_and(|i| i.core().fallback.load(Ordering::Relaxed));
                if spec != self.want_input || self.input.is_none() || fallback {
                    self.want_input = spec;
                    self.input_fail = 0;
                    self.open_input();
                }
            }
            Cmd::Phone(pcm, late, lost) => {
                if let Some(i) = &self.input {
                    i.sound(&pcm, late, lost);
                }
            }
            Cmd::File(action, t) => {
                if let Some(i) = self.input.as_ref().filter(|i| i.core().kind == "file") {
                    i.control(&action, t);
                    if action == "seek" {
                        self.frames.skip(self.frames.len()); // (what was read of the place before)
                        self.pipe.cut_afresh();
                    }
                }
            }
            Cmd::Transcribe(audio, reply) => {
                let lang = self.cfg.language.clone();
                if let Some(l) = self.live_now().cloned() {
                    std::thread::spawn(move || {
                        let _ = reply.send(l.transcribe(&audio, &lang).map(|h| h.text));
                    });
                } else {
                    let h = self.pipe.handle();
                    std::thread::spawn(move || {
                        let _ = reply.send(h.transcribe_once(&audio).map(|h| h.text));
                    });
                }
            }
            Cmd::Devices => self.send_devices(None),
            Cmd::LiveReady(m) => self.live_ready(&m),
            Cmd::LiveTrouble(m, p) => self.live_trouble(&m, p),
            Cmd::Quit => return false,
        }
        true
    }

    fn heartbeat(&mut self, now: f64) {
        if now - self.last_hb < self.parts.timing.heartbeat {
            return;
        }
        self.last_hb = now;
        let (busy, _) = self.pipe.busy();
        let speed = if self.local() { self.pipe.speed() } else { self.live.as_ref().and_then(|l| l.speed()) };
        let (label, kind) = self.input.as_ref().map(|i| (i.core().label(), i.core().kind)).unwrap_or_default();
        self.out.heartbeat(json!({"uptime": (now - self.started) as i64, "backlog": self.pipe.backlog(), "listening": self.listening,
            "input": label, "inputKind": kind, "busy": py_round(busy, 1), "oldest": py_round(self.pipe.oldest(), 1), "silent": self.silent,
            "recording": self.recorder.is_some(), "raw": self.input.as_ref().is_some_and(|i| i.core().is_raw()), "speed": speed.map(|s| py_round(s, 3))}));
    }

    /// Runs until told to quit (or the engine object is gone, or the model is stuck).
    pub fn run(mut self, cmds: Receiver<Cmd>) -> Exit {
        self.log(&format!("Speech engine {VERSION} started."));
        self.load_model();
        self.send_devices(None);
        if self.input.is_none() {
            self.open_input();
        }
        let exit = loop {
            let now = wall();
            let mut quit = None;
            loop {
                match cmds.try_recv() {
                    Ok(c) => {
                        if !self.command(c, now) {
                            quit = Some(Exit::Quit);
                            break;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        quit = Some(Exit::Gone);
                        break;
                    }
                }
            }
            if let Some(q) = quit {
                break q;
            }
            self.check_load(now);
            self.check_input(now);
            self.tell_raw();
            self.watch_devices(now);
            let fast_file = self.input.as_ref().is_some_and(|i| i.core().kind == "file" && !i.realtime());
            self.phone_gap();
            let frame = if fast_file && self.pipe.backlog() >= 2 {
                std::thread::sleep(Duration::from_millis(20)); // testing a file at full speed: let the model catch up
                None
            } else {
                self.frames.pop_late(Duration::from_millis(50))
            };
            if let Some((frame, late)) = frame {
                let raw = self.input.as_ref().is_some_and(|i| i.core().is_raw());
                let power = if frame.is_empty() { 0.0 } else { frame.iter().map(|&x| x as f64 * x as f64).sum::<f64>() / frame.len() as f64 };
                if power > 0.0 {
                    self.last_sound = now;
                    if power > if raw { 1e-8 } else { 3.2e-7 } {
                        self.last_loud = now; // above -65 dB (a raw microphone, which is quieter: -80 dB)
                    }
                }
                if self.recorder.is_some() {
                    self.check.feed(&frame);
                }
                self.pipe.raw_input(raw);
                // (a phone's sound that was held up on the way: heard when it was said)
                let heard = now - late;
                let p = self.pipe.push(&frame, heard);
                self.record();
                self.rec.heard(heard);
                if let (Some(l), Some(p)) = (self.live_now(), p) {
                    l.set_level(power); // (its pause in silence goes by the sound as it came in)
                    l.feed(self.pipe.frame(), p, heard);
                }
                if self.listening && self.frames.len() > 600 && !fast_file {
                    // 20 s waiting: the computer is overloaded
                    self.log("Audio is piling up; skipping some to catch up.");
                    self.frames.skip(300);
                }
            }
            if let Some(l) = self.live_now() {
                l.tick(now);
            }
            self.check_silence(now);
            // the transcribing thread must be there, and must not sit on one sentence for ever
            let (busy, busy_len) = self.pipe.busy();
            if !self.pipe.worker_alive() {
                self.log("The transcribing thread had stopped: starting it again.");
                self.warn("The speech engine had a problem and put itself right.");
                if let Err(e) = self.pipe.restart_worker() {
                    self.log(&format!("Could not start it: {e}"));
                }
            } else if busy > self.parts.timing.stuck.max(self.parts.timing.stuck_per_s * busy_len) {
                self.log(&format!("One sentence has taken {busy:.0} s: the speech model is stuck. Starting the speech engine afresh."));
                break Exit::Stuck;
            }
            self.heartbeat(now);
        };
        self.close_recorder();
        if let Some(i) = self.input.take() {
            i.stop();
        }
        if let Some(l) = self.live.take() {
            l.close();
        }
        if exit == Exit::Stuck {
            self.pipe.abandon();
        }
        exit
    }
}

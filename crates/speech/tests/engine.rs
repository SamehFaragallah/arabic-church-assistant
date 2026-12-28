//! The engine and the engine object with stand-ins for the model, the devices and a live service: the scenarios of the
//! old `test/engine_faults.py` that concern them (a model that fails to load, one bad sentence, a model stuck on a
//! sentence, a muted feed, devices plugged in or out, the chosen microphone coming back, a paid service that refuses or
//! drops, the engine thread crashing), test recordings with their controls, spoken commands, and one real run of the
//! model on church_cut.wav (skipped when the model is not on this computer).
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use aca_speech::asr::{Asr, AsrInfo, ModelLoader};
use aca_speech::devices::{choose_mic, list_json};
use aca_speech::engine::{Cmd, Engine, EngineConfig, EngineOut, Exit, Init, Parts, Timing};
use aca_speech::input::{AudioHost, FileInput, FrameQueue, Input, InputCore, InputSpec, ThreadInput, WavSource};
use aca_speech::live::{LiveContext, LiveError, LiveFactory, LiveOptions, LiveService};
use aca_speech::model::{Device, Logger};
use aca_speech::pipeline::{Config, Emit, Pipeline, emit_to};
use aca_speech::rules::{Decoder, Heard};
use aca_speech::speech::{Speech, Waits};
use aca_speech::soniox::{KEY_REFUSED, SonioxFactory, SonioxSettings};
use aca_speech::{FRAME, RATE};
use aca_speech_api::{SpeechEngine, SpeechEvent};
use serde_json::{Value, json};

mod common;

#[cfg(church_recording)]
fn church() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("data").join("church_cut.wav")
}

fn wait_for(secs: f64, mut f: impl FnMut() -> bool) -> bool {
    let t0 = Instant::now();
    while t0.elapsed().as_secs_f64() < secs {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    f()
}

// ------------------------------------------------------------------------------------------- a stand-in for the model
#[derive(Default)]
struct Script {
    calls: AtomicUsize,
    fail_on: Vec<usize>,
    panic_on: Vec<usize>,
    /// every call from this one on never returns (a stuck model)
    hang_from: Option<usize>,
}

struct FakeModel {
    s: Arc<Script>,
    speed: f64,
    device: &'static str,
}

impl Decoder for FakeModel {
    fn decode(&mut self, _audio: &[f32], _lang: Option<&str>, _beams: usize) -> Result<(String, f64), String> {
        let n = self.s.calls.fetch_add(1, Ordering::SeqCst) + 1;
        if self.s.hang_from.is_some_and(|h| n >= h) {
            loop {
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        if self.s.panic_on.contains(&n) {
            panic!("the model broke");
        }
        if self.s.fail_on.contains(&n) {
            return Err("one bad sentence".into());
        }
        Ok((format!("جملة رقم {n}"), -0.1))
    }
    fn speed_mut(&mut self) -> &mut f64 {
        &mut self.speed
    }
}

impl Asr for FakeModel {
    fn info(&self) -> AsrInfo {
        AsrInfo { device: self.device.into(), place: "test bench".into(), gpu: String::new(), label: "Fake model".into(), test: Some(0.01) }
    }
    fn set_decoding(&mut self, _: usize, _: &[String], _: Option<f64>) {}
}

struct FakeLoader {
    s: Arc<Script>,
    fails: usize,
    there: bool,
    tries: Mutex<Vec<Device>>,
}

impl FakeLoader {
    fn new(s: Script, fails: usize) -> Arc<FakeLoader> {
        Arc::new(FakeLoader { s: Arc::new(s), fails, there: true, tries: Mutex::new(vec![]) })
    }
    fn tries(&self) -> Vec<Device> {
        self.tries.lock().unwrap().clone()
    }
}

impl ModelLoader for FakeLoader {
    fn available(&self) -> bool {
        self.there
    }
    fn load(&self, device: Device, _: Option<usize>, _: Logger) -> Result<Box<dyn Asr>, String> {
        let mut t = self.tries.lock().unwrap();
        t.push(device);
        if t.len() <= self.fails {
            return Err("the disk was busy".into());
        }
        Ok(Box::new(FakeModel { s: self.s.clone(), speed: 0.1, device: if device == Device::Cpu { "cpu" } else { "gpu" } }))
    }
}

// ------------------------------------------------------------------------------------------- stand-ins for devices
#[derive(Default)]
struct FakeHost {
    mics: Mutex<Vec<(String, bool)>>,
    /// what the next look at the devices finds, that one time
    once: Mutex<Option<Vec<(String, bool)>>>,
    /// (kind, the device opened, fallback)
    opened: Mutex<Vec<(String, String, bool)>>,
    /// the microphones give sound (else digital silence)
    loud: Arc<AtomicBool>,
    /// the next open panics (a bug in a driver)
    panic_next: AtomicBool,
    /// the next open never comes back (a driver that hangs)
    hang_next: AtomicBool,
    /// whether each one opened was asked for its raw sound
    raws: Mutex<Vec<bool>>,
}

impl FakeHost {
    fn with(mics: &[(&str, bool)]) -> Arc<FakeHost> {
        let h = FakeHost::default();
        *h.mics.lock().unwrap() = mics.iter().map(|(n, d)| (n.to_string(), *d)).collect();
        Arc::new(h)
    }
    fn set(&self, mics: &[(&str, bool)]) {
        *self.mics.lock().unwrap() = mics.iter().map(|(n, d)| (n.to_string(), *d)).collect();
    }
    fn opens(&self) -> usize {
        self.opened.lock().unwrap().len()
    }
}

impl AudioHost for FakeHost {
    fn list(&self) -> Value {
        match self.once.lock().unwrap().take() {
            Some(m) => list_json(&m, &[], ""),
            None => list_json(&self.mics.lock().unwrap(), &[], ""),
        }
    }
    fn open(&self, spec: &InputSpec, q: Arc<FrameQueue>, emit: Emit) -> Result<Box<dyn Input>, String> {
        if self.hang_next.swap(false, Ordering::SeqCst) {
            std::thread::sleep(Duration::from_secs(60));
        }
        if self.panic_next.swap(false, Ordering::SeqCst) {
            panic!("the sound driver broke");
        }
        if spec.kind == "file" {
            self.opened.lock().unwrap().push(("file".into(), spec.path.clone(), false));
            return Ok(Box::new(FileInput::start(spec, q, emit, WavSource::open, None)?));
        }
        let mics = self.mics.lock().unwrap().clone();
        let e = emit.clone();
        let (name, fallback) = choose_mic(&mics, &spec.name, &|m| e(SpeechEvent::Warn(m))).ok_or("no microphone")?;
        self.opened.lock().unwrap().push((spec.kind.clone(), name.clone(), fallback));
        self.raws.lock().unwrap().push(spec.raw);
        let core = InputCore::new("mic", &name, q);
        core.fallback.store(fallback, Ordering::Relaxed);
        core.set_raw(spec.raw);
        let loud = self.loud.clone();
        let t = ThreadInput::spawn(core, move |c| {
            let mut x: u32 = 1;
            while !c.stopped() {
                let f: Vec<f32> = (0..FRAME)
                    .map(|_| {
                        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                        if loud.load(Ordering::Relaxed) { (x >> 8) as f32 / (1u32 << 24) as f32 * 0.1 - 0.05 } else { 0.0 }
                    })
                    .collect();
                c.put(vec![f]);
                std::thread::sleep(Duration::from_millis(32));
            }
            Ok(())
        })?;
        Ok(Box::new(t))
    }
}

// ------------------------------------------------------------------------------------------- a stand-in for Soniox
struct FakeLive {
    ctx: LiveContext,
    closed: AtomicBool,
    /// frames it was given: with sound, and of silence
    fed: [AtomicUsize; 2],
}

impl LiveService for FakeLive {
    fn name(&self) -> String {
        "soniox".into()
    }
    fn label(&self) -> String {
        "Soniox (test)".into()
    }
    fn set_listening(&self, _: bool) {}
    fn feed(&self, f: &[f32], _: f64, _: f64) {
        self.fed[f.iter().all(|x| *x == 0.0) as usize].fetch_add(1, Ordering::SeqCst);
    }
    fn configure(&self, _: &str, _: f64, _: f64, _: &[String]) {}
    fn transcribe(&self, _: &[f32], _: &str) -> Result<Heard, String> {
        Ok(Heard { text: "from the service".into(), lang: "en", score: 0.0, took: 0.0 })
    }
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct FakeLiveFactory {
    /// Some: starting fails with it
    refuse: Option<LiveError>,
    started: Mutex<Vec<Arc<FakeLive>>>,
}

impl LiveFactory for FakeLiveFactory {
    fn label(&self, _: &str) -> String {
        "Soniox (test)".into()
    }
    fn start(&self, _: &str, _: LiveOptions, ctx: LiveContext) -> Result<Arc<dyn LiveService>, LiveError> {
        if let Some(e) = &self.refuse {
            return Err(e.clone());
        }
        let l = Arc::new(FakeLive { ctx: ctx.clone(), closed: AtomicBool::new(false), fed: Default::default() });
        self.started.lock().unwrap().push(l.clone());
        (ctx.ready)("Ready — Soniox (test) is listening.".into());
        Ok(l)
    }
}

// ------------------------------------------------------------------------------------------- running the engine
#[derive(Default)]
struct Out {
    ev: Mutex<Vec<SpeechEvent>>,
    inputs: Mutex<Vec<Value>>,
    hb: Mutex<Vec<Value>>,
}

impl EngineOut for Out {
    fn event(&self, ev: SpeechEvent) {
        self.ev.lock().unwrap().push(ev);
    }
    fn input_state(&self, v: Value) {
        self.inputs.lock().unwrap().push(v);
    }
    fn heartbeat(&self, v: Value) {
        self.hb.lock().unwrap().push(v);
    }
}

impl Out {
    fn logs(&self) -> Vec<String> {
        self.ev.lock().unwrap().iter().filter_map(|e| if let SpeechEvent::Log(s) = e { Some(s.clone()) } else { None }).collect()
    }
    fn warns(&self) -> Vec<String> {
        self.ev.lock().unwrap().iter().filter_map(|e| if let SpeechEvent::Warn(s) = e { Some(s.clone()) } else { None }).collect()
    }
    fn states(&self) -> Vec<String> {
        self.ev.lock().unwrap().iter().filter_map(|e| if let SpeechEvent::Status(v) = e { v["state"].as_str().map(String::from) } else { None }).collect()
    }
    #[allow(dead_code)]
    fn finals(&self) -> Vec<Value> {
        self.ev.lock().unwrap().iter().filter_map(|e| if let SpeechEvent::Transcript(v) = e { (v["final"] == json!(true)).then(|| v.clone()) } else { None }).collect()
    }
    fn devices(&self) -> usize {
        self.ev.lock().unwrap().iter().filter(|e| matches!(e, SpeechEvent::Devices(_))).count()
    }
}

fn parts(host: Arc<FakeHost>, loader: Arc<FakeLoader>, live: Option<Arc<FakeLiveFactory>>, timing: Timing) -> Parts {
    parts_with(host, loader, live.map(|l| l as Arc<dyn LiveFactory>), timing)
}

fn parts_with(host: Arc<FakeHost>, loader: Arc<FakeLoader>, live: Option<Arc<dyn LiveFactory>>, timing: Timing) -> Parts {
    Parts {
        host,
        loader: Arc::new(move |_c: &EngineConfig| -> Arc<dyn ModelLoader> { loader.clone() }),
        live,
        engine_dir: aca_speech::engine_dir(),
        timing,
        threads: Some(2),
    }
}

fn init(cfg: Value, input: Value, listening: bool) -> Init {
    Init { cfg: EngineConfig::from_json(&cfg), phrases: (vec![], vec![]), input, listening, key: String::new(), force_cpu: false }
}

fn start(init: Init, parts: Parts) -> (Arc<Out>, Sender<Cmd>, JoinHandle<Exit>) {
    let out = Arc::new(Out::default());
    let (tx, rx) = channel();
    let e = Engine::new(init, parts, out.clone(), tx.clone()).expect("engine");
    (out, tx, std::thread::spawn(move || e.run(rx)))
}

fn quit(tx: Sender<Cmd>, h: JoinHandle<Exit>) {
    let _ = tx.send(Cmd::Quit);
    assert_eq!(h.join().expect("engine thread"), Exit::Quit);
}

fn mic() -> Value {
    json!({"kind": "mic", "name": ""})
}

// ------------------------------------------------------------------------------------------- the model
#[test]
fn a_failed_load_is_tried_again_then_on_the_processor() {
    let loader = FakeLoader::new(Script::default(), 3);
    let t = Timing { retry: vec![0.3, 0.4, 0.5], ..Timing::default() };
    let (out, tx, h) = start(init(json!({}), mic(), false), parts(FakeHost::with(&[("Laptop mic", true)]), loader.clone(), None, t));
    assert!(wait_for(5.0, || out.states().contains(&"ready".to_string())), "{:?}", out.states());
    let logs = out.logs();
    let waits: Vec<&String> = logs.iter().filter(|l| l.starts_with("It will be tried again")).collect();
    assert_eq!(waits, ["It will be tried again in 0.3 s.", "It will be tried again in 0.4 s."]);
    // the first try on the graphics card, then on the processor at once, and on it from then on
    assert_eq!(loader.tries(), [Device::Auto, Device::Cpu, Device::Cpu, Device::Cpu]);
    assert!(logs.iter().any(|l| l.starts_with("The graphics card could not be used (the disk was busy)")));
    assert!(out.states().ends_with(&["loading".to_string(), "ready".to_string()]));
    quit(tx, h);
}

#[test]
fn no_model_on_this_computer() {
    let loader = Arc::new(FakeLoader { s: Arc::new(Script::default()), fails: 0, there: false, tries: Mutex::new(vec![]) });
    let (out, tx, h) = start(init(json!({}), mic(), false), parts(FakeHost::with(&[("Laptop mic", true)]), loader.clone(), None, Timing::default()));
    assert!(wait_for(3.0, || out.states().contains(&"no-model".to_string())));
    let said = statuses(&out).iter().find(|v| v["state"] == "no-model").map(|v| v["message"].as_str().unwrap_or("").to_string()).unwrap_or_default();
    assert!(said.contains("Install the app again, or choose Soniox") && !said.contains("downloads"), "what the operator can do: {said}");
    std::thread::sleep(Duration::from_millis(300));
    assert!(loader.tries().is_empty() && !out.logs().iter().any(|l| l.starts_with("It will be tried again")));
    quit(tx, h);
}

#[test]
#[cfg(church_recording)]
fn one_bad_sentence_does_not_stop_the_next() {
    // (partials off: each call of the model is one sentence)
    let loader = FakeLoader::new(Script { fail_on: vec![2], panic_on: vec![4], ..Script::default() }, 0);
    let (tx, rx) = channel();
    let cfg = Config { partials: false, auto_gain: false, ..Config::default() };
    let mut p = Pipeline::new(cfg, &aca_speech::engine_dir(), Some(loader.clone() as Arc<dyn ModelLoader>), emit_to(tx)).expect("pipeline");
    p.file_input = true;
    p.wait_ready(Duration::from_secs(5)).expect("ready");
    let audio = aca_speech::wav::read_16k_mono(&church()).expect("church_cut.wav");
    let mut t = 0.0;
    for fr in audio.chunks(FRAME) {
        t += FRAME as f64 / RATE as f64;
        p.push(fr, t);
    }
    p.flush();
    assert!(wait_for(10.0, || p.idle()));
    assert!(p.worker_alive());
    drop(p);
    let evs: Vec<SpeechEvent> = rx.try_iter().collect();
    let finals: Vec<String> = evs.iter().filter_map(|e| if let SpeechEvent::Transcript(v) = e { v["text"].as_str().map(String::from) } else { None }).collect();
    let calls = loader.s.calls.load(Ordering::SeqCst);
    println!("{calls} sentences, {} written", finals.len());
    assert!(calls >= 6, "{calls}");
    assert_eq!(finals.len(), calls - 2);
    assert!(!finals.iter().any(|f| f.ends_with(" 2") || f.ends_with(" 4")));
    let logs: Vec<String> = evs.iter().filter_map(|e| if let SpeechEvent::Log(s) = e { Some(s.clone()) } else { None }).collect();
    assert!(logs.iter().any(|l| l == "Could not transcribe a sentence: the model broke"), "{logs:?}");
}

// ------------------------------------------------------------------------------------------- inputs
#[test]
fn a_muted_feed_is_opened_afresh_then_reported() {
    let host = FakeHost::with(&[("Desk feed (test)", true)]);
    let t = Timing { silent: 0.6, quiet: 1.2, ..Timing::default() };
    let (out, tx, h) = start(init(json!({}), mic(), true), parts(host.clone(), FakeLoader::new(Script::default(), 0), None, t));
    let silent = |on: bool| out.inputs.lock().unwrap().iter().any(|v| v["silent"] == json!(on));
    assert!(wait_for(6.0, || silent(true)));
    assert_eq!(host.opens(), 2, "opened afresh once");
    assert!(out.warns().iter().any(|w| w == "No sound is coming from “Desk feed (test)”. Is the sound desk's feed to this PC muted or unplugged?"));
    host.loud.store(true, Ordering::SeqCst);
    assert!(wait_for(3.0, || silent(false)), "the sound comes back: the app is told");
    quit(tx, h);
}

#[test]
fn devices_plugged_in_or_out() {
    let host = FakeHost::with(&[("Laptop mic", true)]);
    host.loud.store(true, Ordering::SeqCst);
    let t = Timing { devices_every: 0.1, ..Timing::default() };
    let (out, tx, h) = start(init(json!({}), mic(), false), parts(host.clone(), FakeLoader::new(Script::default(), 0), None, t));
    assert!(wait_for(2.0, || host.opens() == 1));
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(out.devices(), 1, "nothing plugged in: nothing sent");
    // a device there for a moment only (seen once): nothing is done
    *host.once.lock().unwrap() = Some(vec![("Laptop mic".into(), true), ("Phone (Bluetooth)".into(), false)]);
    assert!(wait_for(2.0, || host.once.lock().unwrap().is_none()));
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!((out.devices(), host.opens()), (1, 1));
    host.set(&[("Laptop mic", true), ("USB Audio CODEC", false)]);
    assert!(wait_for(2.0, || out.devices() == 2), "a device plugged in: the list goes to the app");
    assert_eq!(host.opens(), 1, "the default did not change: the input is left alone");
    host.set(&[("Laptop mic", false), ("USB Audio CODEC", true)]);
    assert!(wait_for(2.0, || host.opens() == 2), "the new default: the input follows it");
    assert_eq!(host.opened.lock().unwrap()[1].1, "USB Audio CODEC");
    let logs = out.logs();
    assert!(logs.iter().any(|l| l == "Sound devices changed: plugged in: USB Audio CODEC"), "{logs:?}");
    assert!(logs.iter().any(|l| l == "Sound devices changed: default microphone now: USB Audio CODEC"), "{logs:?}");
    quit(tx, h);
}

#[test]
fn the_chosen_microphone_comes_back() {
    let host = FakeHost::with(&[("Laptop mic", true)]);
    host.loud.store(true, Ordering::SeqCst);
    let t = Timing { devices_every: 0.1, chosen_every: 0.3, ..Timing::default() };
    let want = json!({"kind": "mic", "name": "Microphone (UMC204HD 192k)"});
    let (out, tx, h) = start(init(json!({}), want, false), parts(host.clone(), FakeLoader::new(Script::default(), 0), None, t));
    assert!(wait_for(2.0, || host.opens() == 1));
    assert!(out.warns().iter().any(|w| w == "The microphone “Microphone (UMC204HD 192k)” isn't connected. Using the Windows default microphone until it is back."
        || w.contains("isn't connected. Using the Mac's default microphone")));
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(host.opens(), 1, "not listed: the default one stays open");
    // Windows lists it again, numbered
    host.set(&[("Laptop mic", true), ("Microphone (2- UMC204HD 192k)", false)]);
    assert!(wait_for(3.0, || host.opened.lock().unwrap().last().is_some_and(|o| o.1 == "Microphone (2- UMC204HD 192k)" && !o.2)));
    assert!(out.logs().iter().any(|l| l.starts_with("The microphone “Microphone (UMC204HD 192k)” is listed by Windows: opening it (try 1)")
        || l.starts_with("Opening the input again")));
    quit(tx, h);
}

// ------------------------------------------------------------------------------------------- a live service
#[test]
fn a_service_that_refuses_hands_over_to_the_model() {
    let live = Arc::new(FakeLiveFactory { refuse: Some(LiveError::new("No API key for Soniox", true)), ..Default::default() });
    let loader = FakeLoader::new(Script::default(), 0);
    let (out, tx, h) = start(init(json!({"provider": "soniox"}), mic(), false), parts(FakeHost::with(&[("Laptop mic", true)]), loader.clone(), Some(live), Timing::default()));
    assert!(wait_for(3.0, || out.states().contains(&"ready".to_string())), "{:?}", out.states());
    assert!(out.warns().iter().any(|w| w == "No API key for Soniox. Using the speech model on this PC instead. (Settings → Listening has the service's key.)"));
    quit(tx, h);
    // … and with no model on this computer either: the refusal is the error
    let live = Arc::new(FakeLiveFactory { refuse: Some(LiveError::new("No API key for Soniox.", true)), ..Default::default() });
    let none = Arc::new(FakeLoader { s: Arc::new(Script::default()), fails: 0, there: false, tries: Mutex::new(vec![]) });
    let (out, tx, h) = start(init(json!({"provider": "soniox"}), mic(), false), parts(FakeHost::with(&[("Laptop mic", true)]), none, Some(live), Timing::default()));
    assert!(wait_for(3.0, || out.states().last().is_some_and(|s| s == "error")));
    quit(tx, h);
}

#[test]
fn a_service_that_drops_is_replaced_until_listening_stops() {
    let live = Arc::new(FakeLiveFactory::default());
    let loader = FakeLoader::new(Script::default(), 0);
    let host = FakeHost::with(&[("Laptop mic", true)]);
    host.loud.store(true, Ordering::SeqCst);
    let (out, tx, h) = start(init(json!({"provider": "soniox"}), mic(), true), parts(host, loader.clone(), Some(live.clone()), Timing::default()));
    assert!(wait_for(3.0, || out.states().contains(&"ready".to_string())));
    assert!(loader.tries().is_empty(), "the model is not loaded while the service listens");
    let first = live.started.lock().unwrap()[0].clone();
    (first.ctx.trouble)("The connection to Soniox keeps dropping".into(), false);
    assert!(wait_for(3.0, || loader.tries().len() == 1 && out.states().iter().filter(|s| *s == "ready").count() == 2));
    assert!(out.warns().iter().any(|w| w == "The connection to Soniox keeps dropping. Using the speech model on this PC for now; the chosen service is tried again when listening is stopped."));
    assert!(wait_for(2.0, || first.closed.load(Ordering::SeqCst)));
    tx.send(Cmd::Listen(false)).unwrap();
    assert!(wait_for(3.0, || live.started.lock().unwrap().len() == 2), "listening stopped: back to the chosen service");
    assert!(out.logs().iter().any(|l| l == "Listening stopped: going back to the chosen speech service (soniox)."));
    quit(tx, h);
}

#[test]
#[cfg(church_recording)]
fn the_service_is_recorded_only_while_listening() {
    let dir = std::env::temp_dir().join(format!("aca-rec-engine-{}", std::process::id()));
    let files = || std::fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0);
    let host = FakeHost::with(&[("Laptop mic", true)]);
    host.loud.store(true, Ordering::SeqCst);
    let cfg = json!({"record": dir.to_string_lossy()});
    let (out, tx, h) = start(init(cfg, mic(), false), parts(host, FakeLoader::new(Script::default(), 0), None, Timing::default()));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(files(), 0, "nothing is recorded while listening is off");
    let recs = || -> Vec<Value> { out.ev.lock().unwrap().iter().filter_map(|e| if let SpeechEvent::Recording(v) = e { Some(v.clone()) } else { None }).collect() };
    tx.send(Cmd::Listen(true)).unwrap();
    assert!(wait_for(2.0, || recs().len() == 1));
    std::thread::sleep(Duration::from_millis(1500));
    tx.send(Cmd::Listen(false)).unwrap();
    assert!(wait_for(2.0, || recs().len() == 2));
    let r = recs();
    assert_eq!((r[0]["on"].clone(), r[1]["on"].clone(), r[0]["file"].clone()), (json!(true), json!(false), r[1]["file"].clone()));
    let secs = r[1]["seconds"].as_f64().unwrap_or(0.0);
    assert!((1.2..2.5).contains(&secs), "{secs}");
    assert_eq!(files(), 1);
    // a test recording being played is not recorded again
    tx.send(Cmd::Listen(true)).unwrap();
    tx.send(Cmd::Input(json!({"kind": "file", "path": church().to_string_lossy(), "play": false, "realtime": true}))).unwrap();
    std::thread::sleep(Duration::from_millis(1000));
    let n = recs().len();
    assert!(n == 2 || (n == 4 && files() == 2), "{n}");
    quit(tx, h);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_live_service_words_and_spoken_commands() {
    // the words coming back, as live.py's Live made events of them: the newest partial at most 5 times a second, finals
    // numbered, cleaned, with the service's name
    let (tx, rx) = channel();
    let t = aca_speech::live::LiveText::new("soniox", emit_to(tx));
    t.partial("Hello");
    t.partial("Hello there");
    std::thread::sleep(Duration::from_millis(250));
    t.tick(aca_speech::wall());
    t.final_("Hello there, friends.", Some(300), None);
    t.partial("السلام"); // (held: within 0.2 s of the last partial; the next tick gives it)
    std::thread::sleep(Duration::from_millis(250));
    t.tick(aca_speech::wall());
    let ev: Vec<Value> = rx.try_iter().filter_map(|e| if let SpeechEvent::Transcript(v) = e { Some(v) } else { None }).collect();
    assert_eq!(ev.len(), 4, "{ev:?}");
    assert_eq!((ev[0]["text"].clone(), ev[1]["text"].clone(), ev[1]["seg"].clone()), (json!("Hello"), json!("Hello there"), json!(1)));
    assert_eq!((ev[2]["final"].clone(), ev[2]["seg"].clone(), ev[2]["lang"].clone(), ev[2]["provider"].clone(), ev[2]["ms"].clone()),
               (json!(true), json!(1), json!("en"), json!("soniox"), json!(300)));
    assert_eq!((ev[3]["seg"].clone(), ev[3]["lang"].clone()), (json!(2), json!("ar")));
    // a spoken command goes to the service while it listens
    let live = Arc::new(FakeLiveFactory::default());
    let (out, tx, h) = start(init(json!({"provider": "soniox"}), mic(), false), parts(FakeHost::with(&[("Laptop mic", true)]), FakeLoader::new(Script::default(), 0), Some(live), Timing::default()));
    assert!(wait_for(3.0, || out.states().contains(&"ready".to_string())));
    let (rtx, rrx) = channel();
    tx.send(Cmd::Transcribe(vec![0.1; 16000], rtx)).unwrap();
    assert_eq!(rrx.recv_timeout(Duration::from_secs(3)).expect("answer"), Ok("from the service".to_string()));
    quit(tx, h);
}

// ------------------------------------------------------------------------------------------- the engine object
fn speech(host: Arc<FakeHost>, loader: Arc<FakeLoader>, timing: Timing, waits: Waits) -> Speech {
    Speech::new(parts(host, loader, None, timing), waits)
}

fn collect(rx: &std::sync::mpsc::Receiver<SpeechEvent>, into: &mut Vec<SpeechEvent>) {
    into.extend(rx.try_iter());
}

#[test]
fn the_engine_object_restarts_a_crashed_engine() {
    let host = FakeHost::with(&[("Laptop mic", true)]);
    host.loud.store(true, Ordering::SeqCst);
    host.panic_next.store(true, Ordering::SeqCst);
    let s = speech(host.clone(), FakeLoader::new(Script::default(), 0), Timing::default(), Waits { restart: [0.3, 1.0, 2.0], ..Waits::default() });
    let (a, b) = (s.subscribe(), s.subscribe());
    s.set_listening(true);
    let mut ev = vec![];
    assert!(wait_for(6.0, || {
        collect(&a, &mut ev);
        s.status()["state"] == "listening" && host.opens() >= 1
    }), "{}", s.status());
    let msgs: Vec<String> = ev.iter().filter_map(|e| if let SpeechEvent::Status(v) = e { v["message"].as_str().map(String::from) } else { None }).collect();
    assert!(msgs.iter().any(|m| m == "The speech engine stopped unexpectedly. Restarting it in 0 s… (Settings → Speech engine shows the log)"), "{msgs:?}");
    assert!(s.log().iter().any(|l| l == "(speech engine stopped: the sound driver broke)"), "{:?}", s.log());
    let st = s.status();
    assert_eq!((st["running"].clone(), st["listening"].clone(), st["model"].clone(), st["device"].clone()), (json!(true), json!(true), json!("Fake model"), json!("gpu")));
    // a second listener got the same events
    let n_b = b.try_iter().count();
    assert!(n_b >= ev.len().min(5), "{n_b}");
    s.set_listening(false);
    assert_eq!(s.status()["state"], "ready");
    s.stop();
    assert!(wait_for(3.0, || s.status()["state"] == "stopped"));
}

#[test]
#[cfg(church_recording)]
fn a_stuck_model_starts_the_engine_afresh_on_the_processor() {
    let loader = FakeLoader::new(Script { hang_from: Some(1), ..Script::default() }, 0);
    let t = Timing { stuck: 0.5, stuck_per_s: 0.0, ..Timing::default() };
    let s = speech(FakeHost::with(&[("Laptop mic", true)]), loader.clone(), t, Waits { stuck: 0.2, ..Waits::default() });
    let rx = s.subscribe();
    s.set_listening(true);
    s.set_input(json!({"kind": "file", "path": church().to_string_lossy(), "play": false, "realtime": false}));
    let mut ev = vec![];
    assert!(wait_for(20.0, || {
        collect(&rx, &mut ev);
        loader.tries().len() >= 2
    }), "{:?}", loader.tries());
    assert_eq!(loader.tries()[..2], [Device::Auto, Device::Cpu]);
    assert!(ev.iter().any(|e| matches!(e, SpeechEvent::Status(v) if v["message"] == "The speech model was stuck. Restarting the speech engine…")));
    assert!(s.log().iter().any(|l| l == "(speech engine exited, code 43)"));
    s.stop();
}

#[test]
#[cfg(church_recording)]
fn a_test_recording_plays_pauses_seeks_and_stops() {
    let s = speech(FakeHost::with(&[("Laptop mic", true)]), FakeLoader::new(Script::default(), 0), Timing::default(), Waits { file_kept: 0.3, ..Waits::default() });
    let rx = s.subscribe();
    s.set_input(json!({"kind": "file", "path": church().to_string_lossy(), "play": false, "realtime": true}));
    assert_eq!(s.status()["file"]["state"], "starting");
    let mut ev = vec![];
    let file = |ev: &Vec<SpeechEvent>| -> Vec<Value> { ev.iter().filter_map(|e| if let SpeechEvent::File(v) = e { Some(v.clone()) } else { None }).collect() };
    assert!(wait_for(5.0, || {
        collect(&rx, &mut ev);
        file(&ev).iter().any(|f| f["state"] == "playing" && f["t"].as_f64().unwrap_or(0.0) > 0.5)
    }));
    let last = file(&ev).last().cloned().unwrap_or_default();
    assert_eq!((last["name"].clone(), last["dur"].clone()), (json!("church_cut.wav"), json!(80.0)), "{last}");
    s.file_control("pause", None);
    assert!(wait_for(2.0, || {
        collect(&rx, &mut ev);
        file(&ev).last().is_some_and(|f| f["state"] == "paused")
    }));
    s.file_control("seek", Some(70.0));
    s.file_control("play", None);
    assert!(wait_for(3.0, || {
        collect(&rx, &mut ev);
        file(&ev).iter().any(|f| f["state"] == "playing" && f["t"].as_f64().unwrap_or(0.0) >= 70.0)
    }));
    s.file_control("stop", None);
    assert!(wait_for(3.0, || {
        collect(&rx, &mut ev);
        file(&ev).iter().any(|f| f["state"] == "stopped")
    }));
    assert_eq!(s.input(), json!({"kind": "mic", "name": ""}), "afterwards: the input as it was");
    assert!(wait_for(2.0, || {
        collect(&rx, &mut ev);
        file(&ev).last().is_some_and(|f| f.is_null())
    }));
    assert!(s.status()["file"].is_null());
    s.stop();
}

#[test]
#[cfg(church_recording)]
fn a_spoken_command() {
    let s = speech(FakeHost::with(&[("Laptop mic", true)]), FakeLoader::new(Script::default(), 0), Timing::default(), Waits { command: 2.0, ..Waits::default() });
    assert_eq!(s.transcribe_once(&church()), Err("the speech engine is not running".into()));
    s.start();
    assert!(wait_for(5.0, || s.status()["state"] == "ready"));
    let t = s.transcribe_once(&church()).expect("text");
    assert!(t.starts_with("جملة رقم"), "{t}");
    s.stop();
    // a model stuck on it: the phone is told in time
    let loader = FakeLoader::new(Script { hang_from: Some(1), ..Script::default() }, 0);
    let s = speech(FakeHost::with(&[("Laptop mic", true)]), loader, Timing::default(), Waits { command: 1.0, ..Waits::default() });
    s.start();
    assert!(wait_for(5.0, || s.status()["state"] == "ready"));
    assert_eq!(s.transcribe_once(&church()), Err("the speech engine took too long".into()));
}

// ------------------------------------------------------------------------------------------- the real model
#[test]
#[cfg(church_recording)]
fn the_real_model_on_church_cut() {
    let model = aca_speech::engine::model_path(&EngineConfig::default());
    if !model.is_file() {
        println!("skipped: the model is not at {}", model.display());
        return;
    }
    let host = FakeHost::with(&[("Laptop mic", true)]);
    let p = Parts { host, ..Parts::system() };
    let s = Speech::new(p, Waits::default());
    // (ACA_TEST_DEVICE=cpu: while a game has the graphics card)
    if let Ok(d) = std::env::var("ACA_TEST_DEVICE") {
        s.set_config(json!({ "device": d }));
    }
    let rx = s.subscribe();
    s.set_listening(true);
    s.set_input(json!({"kind": "file", "path": church().to_string_lossy(), "play": false, "realtime": false}));
    let mut ev = vec![];
    let ended = wait_for(120.0, || {
        collect(&rx, &mut ev);
        ev.iter().any(|e| matches!(e, SpeechEvent::File(v) if v["state"] == "ended"))
    });
    assert!(ended, "{}", s.status());
    wait_for(20.0, || {
        collect(&rx, &mut ev);
        s.status()["backlog"] == 0 && ev.iter().filter(|e| matches!(e, SpeechEvent::Transcript(v) if v["final"] == true)).count() >= 6
    });
    std::thread::sleep(Duration::from_secs(3));
    collect(&rx, &mut ev);
    let finals: Vec<&Value> = ev.iter().filter_map(|e| if let SpeechEvent::Transcript(v) = e { (v["final"] == true).then_some(v) } else { None }).collect();
    for f in &finals {
        println!("{} s: {}", f["dur"], f["text"]);
    }
    println!("{} on the {}", s.status()["model"], s.status()["where"]);
    assert!(finals.len() >= 6, "{} sentences", finals.len());
    assert!(finals.iter().all(|f| f["start"].as_f64().unwrap_or(0.0) > 1.7e9 && f["seg"].as_u64().is_some()));
    assert!(finals.iter().filter(|f| f["text"].as_str().unwrap_or("").chars().any(|c| ('\u{600}'..='\u{6ff}').contains(&c))).count() >= 5);
    s.stop();
}

#[allow(dead_code)]
fn unused(_: &Path) {}

// ------------------------------------------------------------------------------------------- Soniox in the engine
// (the real SonioxLive against tests/common's stand-in server on 127.0.0.1; engine_faults.py's t_service drills)
const SONIOX_READY: &str = "Ready — speech recognized by Soniox (cloud, about $0.12 an hour while listening; words appear as they are spoken).";

fn soniox(url: &str) -> Option<Arc<dyn LiveFactory>> {
    Some(Arc::new(SonioxFactory::new(SonioxSettings { url: url.into(), ..SonioxSettings::default() })))
}

fn soniox_init(key: &str, listening: bool) -> Init {
    Init { key: key.into(), ..init(json!({"provider": "soniox"}), mic(), listening) }
}

fn loud_mic() -> Arc<FakeHost> {
    let host = FakeHost::with(&[("Laptop mic", true)]);
    host.loud.store(true, Ordering::SeqCst);
    host
}

fn statuses(out: &Out) -> Vec<Value> {
    out.ev.lock().unwrap().iter().filter_map(|e| if let SpeechEvent::Status(v) = e { Some(v.clone()) } else { None }).collect()
}

#[test]
fn soniox_listens_through_the_engine() {
    let fake = common::FakeSoniox::start("endpoint");
    let loader = FakeLoader::new(Script::default(), 0);
    let (out, tx, h) = start(soniox_init("good-key", true), parts_with(loud_mic(), loader.clone(), soniox(&fake.url), Timing::default()));
    assert!(wait_for(5.0, || statuses(&out).iter().any(|v| v["message"] == SONIOX_READY)), "{:?}", out.states());
    let st = statuses(&out);
    assert!(st.iter().any(|v| v["state"] == "loading" && v["message"] == "Starting Soniox (live)…"));
    let ready = st.iter().find(|v| v["message"] == SONIOX_READY).cloned().unwrap_or_default();
    assert_eq!((&ready["state"], &ready["model"], &ready["device"], &ready["where"]), (&json!("ready"), &json!("Soniox (live)"), &json!("cloud"), &json!("Soniox (live)")));
    assert!(wait_for(10.0, || !out.finals().is_empty()), "the microphone's sound reaches Soniox and its sentences come back");
    let f = &out.finals()[0];
    assert_eq!((&f["text"], &f["provider"], &f["final"]), (&json!("w1 w2 w3 w4"), &json!("soniox"), &json!(true)));
    assert!(loader.tries().is_empty(), "the model on this computer is not loaded while Soniox listens");
    tx.send(Cmd::Listen(false)).unwrap();
    let billed = || out.ev.lock().unwrap().iter().filter(|e| matches!(e, SpeechEvent::Billed(v) if v["provider"] == "soniox")).count();
    assert!(wait_for(6.0, || billed() >= 1), "listening stopped: the stream is ended and billed");
    assert_eq!(fake.rec().auth[0].as_deref(), Some("Bearer good-key"));
    quit(tx, h);
}

#[test]
fn soniox_refusing_the_key_hands_over_to_the_model() {
    let fake = common::FakeSoniox::start("ok");
    let loader = FakeLoader::new(Script::default(), 0);
    let (out, tx, h) = start(soniox_init("wrong-key", false), parts_with(loud_mic(), loader.clone(), soniox(&fake.url), Timing::default()));
    let want = format!("{KEY_REFUSED} Using the speech model on this PC instead. (Settings → Listening has the service's key.)");
    assert!(wait_for(5.0, || out.warns().contains(&want)), "{:?}", out.warns());
    assert!(wait_for(3.0, || loader.tries().len() == 1 && out.states().last().is_some_and(|s| s == "ready")), "{:?}", out.states());
    let n = fake.rec().configs.len();
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(fake.rec().configs.len(), n, "a refused key is not tried again");
    quit(tx, h);
    // … and with no model on this computer either: the refusal is the error
    let none = Arc::new(FakeLoader { s: Arc::new(Script::default()), fails: 0, there: false, tries: Mutex::new(vec![]) });
    let (out, tx, h) = start(soniox_init("wrong-key", false), parts_with(loud_mic(), none, soniox(&fake.url), Timing::default()));
    assert!(wait_for(5.0, || statuses(&out).last().is_some_and(|v| v["state"] == "error" && v["message"] == KEY_REFUSED)), "{:?}", statuses(&out).last());
    quit(tx, h);
    // no key at all: said at once, the model takes over
    let (out, tx, h) = start(soniox_init("", false), parts_with(loud_mic(), FakeLoader::new(Script::default(), 0), soniox(&fake.url), Timing::default()));
    assert!(wait_for(3.0, || out.warns().iter().any(|w| w.starts_with("No API key for Soniox yet. Add it in Settings"))), "{:?}", out.warns());
    quit(tx, h);
}

#[test]
fn soniox_not_answering_hands_over_until_listening_stops() {
    let loader = FakeLoader::new(Script::default(), 0);
    let (out, tx, h) = start(soniox_init("good-key", true), parts_with(loud_mic(), loader.clone(), soniox(&common::dead_url()), Timing::default()));
    // three failures in a row (1 s and 2 s between): the model on this computer for now
    assert!(wait_for(10.0, || loader.tries().len() == 1), "{:?}", out.logs());
    let w = out.warns();
    assert!(w.iter().any(|w| w.starts_with("Soniox is not answering (ConnectionRefusedError: ")
        && w.ends_with("). Using the speech model on this PC for now; the chosen service is tried again when listening is stopped.")), "{w:?}");
    assert_eq!(out.logs().iter().filter(|l| l.starts_with("Soniox: ConnectionRefusedError: ") && l.ends_with("; connecting again.")).count(), 3);
    tx.send(Cmd::Listen(false)).unwrap();
    assert!(wait_for(5.0, || out.logs().iter().any(|l| l == "Listening stopped: going back to the chosen speech service (soniox).")), "{:?}", out.logs());
    assert!(wait_for(3.0, || statuses(&out).iter().filter(|v| v["message"] == "Starting Soniox (live)…").count() == 2));
    quit(tx, h);
}

#[test]
fn the_key_from_settings_reaches_soniox() {
    let fake = common::FakeSoniox::start("ok");
    let parts = parts_with(loud_mic(), FakeLoader::new(Script::default(), 0), soniox(&fake.url), Timing::default());
    let s = Speech::new(parts, Waits::default());
    s.set_config(json!({"provider": "soniox"}));
    s.set_cloud_key("good-key");
    s.start();
    assert!(wait_for(5.0, || s.status()["message"] == SONIOX_READY && s.status()["model"] == "Soniox (live)"), "{}", s.status());
    assert_eq!(fake.rec().auth[0].as_deref(), Some("Bearer good-key"));
    s.set_cloud_key("wrong-key"); // a new key: the engine starts again with it
    assert!(wait_for(6.0, || fake.rec().auth.iter().any(|a| a.as_deref() == Some("Bearer wrong-key"))));
    assert!(wait_for(6.0, || s.status()["model"] == "Fake model"), "refused: the model on this computer; {}", s.status());
    assert!(!s.log().iter().any(|l| l.contains("good-key") || l.contains("wrong-key")), "the key is never in the log");
    s.stop();
}

// ------------------------------------------------------------------------------------------- the engine object's watch
#[test]
fn an_engine_that_stops_answering_is_replaced() {
    // the engine's thread hangs in a sound driver before its first heartbeat: no word from it for `answer` seconds
    let host = loud_mic();
    host.hang_next.store(true, Ordering::SeqCst);
    let w = Waits { answer: 1.0, answer_loading: 1.0, watch: 0.2, ..Waits::default() };
    let s = speech(host.clone(), FakeLoader::new(Script::default(), 0), Timing::default(), w);
    let rx = s.subscribe();
    s.set_listening(true);
    let mut ev = vec![];
    assert!(wait_for(8.0, || s.log().iter().any(|l| l.starts_with("(no answer from the speech engine for ") && l.ends_with(" s: restarting it)"))), "{:?}", s.log());
    assert!(wait_for(6.0, || {
        collect(&rx, &mut ev);
        s.status()["state"] == "listening" && host.opens() == 1
    }), "a new engine is started and opens the microphone: {}", s.status());
    assert!(ev.iter().any(|e| matches!(e, SpeechEvent::Status(v) if v["message"] == "The speech engine stopped answering. Restarting it…")));
    s.stop();
}

// ------------------------------------------------------------------------------------------- the real Soniox, once
/// The engine's sound for the real run: test recordings only. After a test recording the engine goes back to the
/// microphone; here that is refused, so no microphone is ever opened.
struct FilesOnly(aca_speech::system::SystemAudio);

impl AudioHost for FilesOnly {
    fn list(&self) -> Value {
        self.0.list()
    }
    fn open(&self, spec: &InputSpec, q: Arc<FrameQueue>, emit: Emit) -> Result<Box<dyn Input>, String> {
        if spec.kind == "file" { self.0.open(spec, q, emit) } else { Err("this test opens no microphone".into()) }
    }
}

/// Soniox itself, only when the user allows it (about 62 s billed: a fifth of a US cent). Never run by `cargo test`: it
/// is ignored, and does nothing without ACA_REAL_SONIOX=1 and the key in SONIOX_API_KEY. The first 60 s of
/// church_cut.wav in real time through the whole engine (its voice detector, the pauses, the doze), then a spoken
/// command of 2 s. It prints what came back; the checks are the ones the fake server cannot make. Nothing is heard (the
/// recording is not played) and no microphone is opened (`FilesOnly`).
/// Run (Git Bash, in the workspace folder; the key is read from the old app's settings.json, never printed):
///   export ACA_REAL_SONIOX=1 SONIOX_API_KEY="$(node -e 'process.stdout.write(String(JSON.parse(require("fs").readFileSync(process.argv[1],"utf8").replace(/^\uFEFF/,"")).sonioxKey||""))' "C:/Users/sameh/Downloads/Arabic Church Tool 3/settings.json")"
///   tools/low.sh cargo test --profile fast -p aca-speech --target-dir target/rel --test engine real_soniox -- --ignored --exact --nocapture
#[test]
#[ignore]
#[cfg(church_recording)]
fn real_soniox() {
    let (Ok(on), Ok(key)) = (std::env::var("ACA_REAL_SONIOX"), std::env::var("SONIOX_API_KEY")) else { return };
    if on != "1" || key.trim().is_empty() {
        return;
    }
    let input = json!({"kind": "file", "path": church().to_string_lossy(), "play": false, "realtime": true});
    let i = Init { key: key.trim().into(), ..init(json!({"provider": "soniox", "keyterms": ["إشعياء", "المزامير", "يوحنا"]}), input, true) };
    let mut parts = Parts::system();
    parts.host = Arc::new(FilesOnly(aca_speech::system::SystemAudio));
    let t0 = Instant::now();
    let (out, tx, h) = start(i, parts);
    assert!(wait_for(15.0, || statuses(&out).iter().any(|v| v["message"] == SONIOX_READY)), "{:?}", out.logs());
    println!("ready after {:.1} s", t0.elapsed().as_secs_f64());
    std::thread::sleep(Duration::from_secs(60));
    // sentences closed while it listened (Soniox's own sentence ends, or a pause and a request to confirm): not only at the stop
    let during = out.finals().len();
    tx.send(Cmd::Listen(false)).unwrap();
    let billed = || -> f64 { out.ev.lock().unwrap().iter().filter_map(|e| if let SpeechEvent::Billed(v) = e { v["seconds"].as_f64() } else { None }).sum() };
    assert!(wait_for(10.0, || billed() > 0.0));
    let stream_billed = billed();
    // a spoken command: 3 s of the same recording (the first run, 21 Dec, took 2 s from 50 s: sung over music, cut
    // mid-phrase, and Soniox found no words in them; a phone sends speech)
    let audio = spoken_words();
    let (rtx, rrx) = channel();
    let asked = Instant::now();
    tx.send(Cmd::Transcribe(audio, rtx)).unwrap();
    let said = rrx.recv_timeout(Duration::from_secs(20)).expect("an answer");
    let command_s = asked.elapsed().as_secs_f64();
    let finals = out.finals();
    for f in &finals {
        println!("final {} ms={} start={}: {}", f["seg"], f["ms"], f["start"], f["text"]);
    }
    let text = finals.iter().filter_map(|f| f["text"].as_str()).collect::<Vec<_>>().join(" ");
    let letters = text.chars().filter(|c| c.is_alphabetic()).count().max(1);
    let arabic = text.chars().filter(|c| ('\u{0621}'..='\u{064A}').contains(c)).count();
    let words = text.split_whitespace().count();
    println!("{} sentences ({during} closed while listening), {words} words, {:.0} % of the letters Arabic", finals.len(), 100.0 * arabic as f64 / letters as f64);
    println!("billed {stream_billed:.2} s for the stream, {:.2} s in all; spoken command in {command_s:.1} s: {said:?}", billed());
    let logs = out.logs();
    for l in &logs {
        println!("log: {l}");
    }
    let inputs = out.inputs.lock().unwrap().clone();
    println!("inputs: {inputs:?}");
    let closing = Instant::now();
    quit(tx, h);
    println!("closed in {:.1} s", closing.elapsed().as_secs_f64());

    assert!(logs.iter().any(|l| l.starts_with("Soniox: connected (stt-rt-v6, ")), "the settings were taken");
    assert!(!logs.iter().any(|l| l.contains("(attempt") || l.contains("would not take")), "no failure, nothing refused");
    assert!(out.warns().is_empty(), "{:?}", out.warns());
    assert!(finals.len() >= 3 && finals.iter().all(|f| f["provider"] == "soniox" && f["start"].is_number()));
    assert!(during >= 2, "sentences ended while listening ({during})");
    assert!(words >= 30 && arabic * 10 >= letters * 8, "Arabic words");
    assert!((55.0..66.0).contains(&billed()), "billed {}", billed());
    assert!(said.is_ok_and(|t| t.contains("مجروح") || t.contains("معاصينا")), "the words read");
    assert!(inputs.iter().all(|v| v["kind"] == "file" || v["ok"] == false), "no microphone opened: {inputs:?}");
}

/// 3 s of church_cut.wav from 31.4 s: Isaiah 53:5 read aloud («وهو مجروح لأجل معاصينا»), as a phone sends a spoken command.
#[cfg(church_recording)]
fn spoken_words() -> Vec<f32> {
    let mut r = hound::WavReader::open(church()).expect("church_cut.wav");
    let from = (31.4 * RATE as f64) as usize;
    r.samples::<i16>().skip(from).take(3 * RATE).filter_map(Result::ok).map(|x| x as f32 / 32768.0).collect()
}

/// The phone remote's spoken command through Soniox alone (about 3 s billed; the engine is not listening, so nothing
/// else is streamed). Ignored; nothing without ACA_REAL_SONIOX=1 and SONIOX_API_KEY, as real_soniox. Run it alone:
///   tools/low.sh cargo test --profile fast -p aca-speech --target-dir target/rel --test engine real_soniox_spoken_command -- --ignored --exact --nocapture
#[test]
#[ignore]
#[cfg(church_recording)]
fn real_soniox_spoken_command() {
    let (Ok(on), Ok(key)) = (std::env::var("ACA_REAL_SONIOX"), std::env::var("SONIOX_API_KEY")) else { return };
    if on != "1" || key.trim().is_empty() {
        return;
    }
    let input = json!({"kind": "file", "path": church().to_string_lossy(), "play": false, "realtime": true});
    let i = Init { key: key.trim().into(), ..init(json!({"provider": "soniox"}), input, false) };
    let mut parts = Parts::system();
    parts.host = Arc::new(FilesOnly(aca_speech::system::SystemAudio));
    let (out, tx, h) = start(i, parts);
    assert!(wait_for(15.0, || statuses(&out).iter().any(|v| v["message"] == SONIOX_READY)), "{:?}", out.logs());
    let (rtx, rrx) = channel();
    let asked = Instant::now();
    tx.send(Cmd::Transcribe(spoken_words(), rtx)).unwrap();
    let said = rrx.recv_timeout(Duration::from_secs(20)).expect("an answer");
    let took = asked.elapsed().as_secs_f64();
    std::thread::sleep(Duration::from_millis(300));
    let billed: f64 = out.ev.lock().unwrap().iter().filter_map(|e| if let SpeechEvent::Billed(v) = e { v["seconds"].as_f64() } else { None }).sum();
    println!("spoken command in {took:.1} s: {said:?}; billed {billed:.2} s");
    let logs = out.logs();
    for l in &logs {
        println!("log: {l}");
    }
    let inputs = out.inputs.lock().unwrap().clone();
    quit(tx, h);
    assert!(!logs.iter().any(|l| l.contains("(attempt") || l.contains("would not take")), "no failure, nothing refused");
    assert!(said.is_ok_and(|t| t.contains("مجروح") || t.contains("معاصينا")), "the words read");
    assert!((2.9..3.6).contains(&billed), "billed {billed}");
    assert!(inputs.iter().all(|v| v["kind"] == "file" || v["ok"] == false), "no microphone opened: {inputs:?}");
}

// ------------------------------------------------------------------------------------------- sound going wrong
/// A sound host as the computer's (`system.rs`): test recordings read by the real decoders (`open_sound`), and a
/// microphone that is not there failing on its own thread with the real host's words ("no microphone"), until one is
/// plugged in (then the fake microphones).
struct Room {
    fake: Arc<FakeHost>,
    mic: AtomicBool,
}

impl AudioHost for Room {
    fn list(&self) -> Value {
        if self.mic.load(Ordering::SeqCst) { self.fake.list() } else { list_json(&[], &[], "") }
    }
    fn open(&self, spec: &InputSpec, q: Arc<FrameQueue>, emit: Emit) -> Result<Box<dyn Input>, String> {
        if spec.kind == "file" {
            return Ok(Box::new(FileInput::start(spec, q, emit, aca_speech::system::open_sound, None)?));
        }
        if !self.mic.load(Ordering::SeqCst) {
            return Ok(Box::new(ThreadInput::spawn(InputCore::new("mic", "", q), |_| Err("no microphone".into()))?));
        }
        self.fake.open(spec, q, emit)
    }
}

fn room(mic: bool) -> (Arc<Room>, Speech) {
    let r = Arc::new(Room { fake: FakeHost::with(&[("USB mic", true)]), mic: AtomicBool::new(mic) });
    r.fake.loud.store(true, Ordering::SeqCst);
    let loader = FakeLoader::new(Script::default(), 0);
    let parts = Parts {
        host: r.clone(),
        loader: Arc::new(move |_c: &EngineConfig| -> Arc<dyn ModelLoader> { loader.clone() }),
        live: None,
        engine_dir: aca_speech::engine_dir(),
        timing: Timing::default(),
        threads: Some(2),
    };
    (r, Speech::new(parts, Waits { file_kept: 0.3, ..Waits::default() }))
}

fn files_of(ev: &[SpeechEvent]) -> Vec<Value> {
    ev.iter().filter_map(|e| if let SpeechEvent::File(v) = e { Some(v.clone()) } else { None }).collect()
}

fn scratch_dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sound-wrong").join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("a folder");
    d
}

/// No microphone at all: the operator is told once, nothing is tried again and again (since 26 Dec 2026 the console offers a
/// phone's then), and when one is plugged in listening goes on by itself, with nothing to restart.
#[test]
fn no_microphone_at_all_then_one_is_plugged_in() {
    let (r, s) = room(false);
    let rx = s.subscribe();
    s.set_listening(true);
    let mut ev = vec![];
    std::thread::sleep(Duration::from_secs(4));
    collect(&rx, &mut ev);
    let warns: Vec<String> = ev.iter().filter_map(|e| if let SpeechEvent::Warn(w) = e { Some(w.clone()) } else { None }).collect();
    let tries = ev.iter().filter(|e| matches!(e, SpeechEvent::Log(l) if l.contains("reopening (attempt"))).count();
    assert_eq!((warns.len(), tries), (1, 0), "{warns:?}");
    assert!(warns[0].starts_with("There is no microphone on this computer."));
    s.set_listening(false);
    s.set_listening(true);
    assert!(wait_for(2.0, || {
        collect(&rx, &mut ev);
        ev.iter().filter(|e| matches!(e, SpeechEvent::Warn(_))).count() == 2
    }), "told when listening is turned on");
    r.mic.store(true, Ordering::SeqCst);
    assert!(wait_for(10.0, || r.fake.opened.lock().unwrap().iter().any(|o| o.1 == "USB mic")), "the microphone plugged in is opened");
    assert!(wait_for(5.0, || {
        collect(&rx, &mut ev);
        s.status()["state"] == "listening" && ev.iter().rev().take(20).any(|e| matches!(e, SpeechEvent::Level(_)))
    }), "listening, with sound: {}", s.status());
    s.stop();
}

/// Recordings that cannot be read (an empty file; a .wma renamed .mp3): each is said, with why, the engine goes back to
/// the microphone it had, and a good recording plays straight after (nothing to close or restart).
#[test]
#[cfg(church_recording)]
fn recordings_that_cannot_be_read_are_said_and_listening_goes_on() {
    let dir = scratch_dir("unreadable");
    let empty = dir.join("empty.wav");
    std::fs::write(&empty, b"").unwrap();
    let wma = dir.join("sunday.mp3");
    // (an ASF header object, as a .wma begins, then bytes that are no sound a decoder here knows)
    let mut b = vec![0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C];
    b.extend((0..20_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8));
    std::fs::write(&wma, &b).unwrap();
    let (_r, s) = room(true);
    let rx = s.subscribe();
    s.set_listening(true);
    let mut ev = vec![];
    for f in [&empty, &wma] {
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        s.set_input(json!({"kind": "file", "path": f.to_string_lossy(), "play": false, "realtime": true}));
        assert!(wait_for(5.0, || {
            collect(&rx, &mut ev);
            files_of(&ev).iter().any(|v| v["state"] == "error" && v["name"] == name.as_str())
        }), "{name}: said: {:?}", files_of(&ev));
        let said = files_of(&ev).into_iter().find(|v| v["state"] == "error" && v["name"] == name.as_str()).unwrap_or_default();
        println!("{name}: {}", said["message"]);
        let want = if name == "empty.wav" { "That file is empty: there is no sound in it." } else { "That is not a sound file this app can play (it plays WAV, MP3, M4A, FLAC, Ogg and WebM)." };
        assert_eq!(said["message"], want, "said in words an operator understands");
        assert!(wait_for(3.0, || s.input() == json!({"kind": "mic", "name": ""})), "back on the microphone: {}", s.input());
    }
    s.set_input(json!({"kind": "file", "path": church().to_string_lossy(), "play": false, "realtime": true}));
    assert!(wait_for(5.0, || {
        collect(&rx, &mut ev);
        files_of(&ev).iter().any(|f| f["state"] == "playing" && f["t"].as_f64().unwrap_or(0.0) > 0.5)
    }), "a good recording plays after them");
    s.file_control("stop", None);
    assert!(wait_for(3.0, || s.input() == json!({"kind": "mic", "name": ""})));
    s.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The working set of this test program (MB), as Windows counts it.
fn working_set_mb() -> f64 {
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &format!("(Get-Process -Id {}).WorkingSet64", std::process::id())])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    out.parse::<f64>().unwrap_or(0.0) / 1_048_576.0
}

/// A 10-hour recording (8 kHz, 8 bits: 288 MB of silence, written here and removed after) is read as it plays: it opens
/// at once with its length, memory does not grow with its size, a seek near its end works and it ends as any other.
#[test]
#[ignore = "measures the whole test process's memory, which the other tests running beside it raise: run it alone with `cargo test -p aca-speech --test engine a_ten_hour -- --ignored` (alone: 31 -> 32 MB)"]
fn a_ten_hour_recording_is_read_as_it_plays() {
    let dir = scratch_dir("ten-hours");
    let path = dir.join("ten-hours.wav");
    let n: u32 = 8000 * 36_000;
    {
        use std::io::Write;
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        let mut h = Vec::new();
        h.extend_from_slice(b"RIFF");
        h.extend_from_slice(&(36 + n).to_le_bytes());
        h.extend_from_slice(b"WAVEfmt ");
        h.extend_from_slice(&16u32.to_le_bytes());
        h.extend_from_slice(&1u16.to_le_bytes());
        h.extend_from_slice(&1u16.to_le_bytes());
        h.extend_from_slice(&8000u32.to_le_bytes());
        h.extend_from_slice(&8000u32.to_le_bytes());
        h.extend_from_slice(&1u16.to_le_bytes());
        h.extend_from_slice(&8u16.to_le_bytes());
        h.extend_from_slice(b"data");
        h.extend_from_slice(&n.to_le_bytes());
        f.write_all(&h).unwrap();
        let mb = vec![0x80u8; 1 << 20];
        let mut left = n as usize;
        while left > 0 {
            let k = left.min(mb.len());
            f.write_all(&mb[..k]).unwrap();
            left -= k;
        }
    }
    let (_r, s) = room(true);
    let rx = s.subscribe();
    s.set_listening(true);
    let mut ev = vec![];
    let before = working_set_mb();
    let t0 = Instant::now();
    s.set_input(json!({"kind": "file", "path": path.to_string_lossy(), "play": false, "realtime": true}));
    assert!(wait_for(10.0, || {
        collect(&rx, &mut ev);
        files_of(&ev).iter().any(|f| f["state"] == "playing" && f["dur"].as_f64().is_some_and(|d| (d - 36_000.0).abs() < 1.0))
    }), "{:?}", files_of(&ev).last());
    let opened = t0.elapsed().as_secs_f64();
    std::thread::sleep(Duration::from_secs(2));
    let during = working_set_mb();
    s.file_control("seek", Some(35_995.0));
    assert!(wait_for(5.0, || {
        collect(&rx, &mut ev);
        files_of(&ev).iter().any(|f| f["state"] == "playing" && f["t"].as_f64().unwrap_or(0.0) >= 35_995.0)
    }), "a seek near the end");
    assert!(wait_for(15.0, || {
        collect(&rx, &mut ev);
        files_of(&ev).iter().any(|f| f["state"] == "ended")
    }), "it ends");
    println!("10 hours (288 MB): playing after {opened:.2} s; working set {before:.0} MB before, {during:.0} MB while playing");
    s.stop();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(opened < 3.0, "opened at once");
    assert!(during - before < 100.0, "not read whole: {before:.0} -> {during:.0} MB");
}

// ------------------------------------------------------------------------------------------- slow sound drivers
/// 22 Dec 2026, an old laptop: its microphone was given up and opened again every few seconds, before Windows had opened
/// it, and the engine stood still while the devices were listed.
struct SlowHost {
    /// seconds: the device opens, its first sound comes, the list is read (after the first, at the start)
    opens_after: f64,
    first_after: f64,
    lists_in: f64,
    opens: AtomicUsize,
    lists: AtomicUsize,
}
impl SlowHost {
    fn new(opens_after: f64, first_after: f64, lists_in: f64) -> Arc<SlowHost> {
        Arc::new(SlowHost { opens_after, first_after, lists_in, opens: AtomicUsize::new(0), lists: AtomicUsize::new(0) })
    }
}
impl AudioHost for SlowHost {
    fn list(&self) -> Value {
        if self.lists.fetch_add(1, Ordering::SeqCst) > 0 {
            std::thread::sleep(Duration::from_secs_f64(self.lists_in));
        }
        list_json(&[("Slow mic".into(), true)], &[], "")
    }
    fn open(&self, _: &InputSpec, q: Arc<FrameQueue>, _: Emit) -> Result<Box<dyn Input>, String> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        let (a, b) = (self.opens_after, self.first_after);
        Ok(Box::new(ThreadInput::spawn(InputCore::new("mic", "Slow mic", q), move |c| {
            let wait = |s: f64| {
                let t = std::time::Instant::now();
                while t.elapsed().as_secs_f64() < s && !c.stopped() {
                    std::thread::sleep(Duration::from_millis(5));
                }
            };
            c.opening();
            wait(a);
            c.open_now();
            wait(b);
            while !c.stopped() {
                c.put(vec![vec![0.01; FRAME]]);
                std::thread::sleep(Duration::from_millis(32));
            }
            Ok(())
        })?))
    }
}
fn slow(host: Arc<SlowHost>, timing: Timing) -> (Arc<Out>, Sender<Cmd>, JoinHandle<Exit>) {
    let loader = FakeLoader::new(Script::default(), 0);
    let p = Parts { host, loader: Arc::new(move |_c: &EngineConfig| -> Arc<dyn ModelLoader> { loader.clone() }), live: None, engine_dir: aca_speech::engine_dir(), timing, threads: Some(2) };
    start(init(json!({}), mic(), false), p)
}
fn problems(out: &Out) -> Vec<String> {
    out.logs().into_iter().filter(|l| l.contains("problem (")).collect()
}

#[test]
fn a_microphone_slow_to_open_gets_its_time() {
    // (a pause of 0.3 s would mean "stopped" for one that works; this one takes 1 s to open and 0.6 s more to sound)
    let host = SlowHost::new(1.0, 0.6, 0.0);
    let (out, tx, h) = slow(host.clone(), Timing { no_data: 0.3, first_data: 1.5, opening: 3.0, devices_every: 0.2, ..Timing::default() });
    std::thread::sleep(Duration::from_millis(2600));
    assert_eq!(problems(&out), Vec::<String>::new());
    assert_eq!(host.opens.load(Ordering::SeqCst), 1, "opened once");
    quit(tx, h);
    // one that never opens is given up, and opened again
    let host = SlowHost::new(60.0, 0.0, 0.0);
    let (out, tx, h) = slow(host.clone(), Timing { no_data: 0.3, first_data: 0.5, opening: 0.6, ..Timing::default() });
    assert!(wait_for(3.0, || host.opens.load(Ordering::SeqCst) >= 2), "{:?}", out.logs());
    assert!(problems(&out)[0].contains("it did not open"), "{:?}", problems(&out));
    quit(tx, h);
    // and one that opened and gives nothing
    let host = SlowHost::new(0.0, 60.0, 0.0);
    let (out, tx, h) = slow(host.clone(), Timing { no_data: 0.2, first_data: 0.7, opening: 3.0, ..Timing::default() });
    assert!(wait_for(3.0, || host.opens.load(Ordering::SeqCst) >= 2), "{:?}", out.logs());
    assert!(problems(&out)[0].contains("no sound for a few seconds"), "{:?}", problems(&out));
    quit(tx, h);
}

#[test]
fn listing_the_devices_does_not_stop_the_engine() {
    let host = SlowHost::new(0.0, 0.0, 1.5);
    let (out, tx, h) = slow(host.clone(), Timing { devices_every: 0.05, heartbeat: 0.05, ..Timing::default() });
    assert!(wait_for(3.0, || host.lists.load(Ordering::SeqCst) >= 2), "the devices are listed again");
    let before = out.hb.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(1000));
    let beats = out.hb.lock().unwrap().len() - before;
    assert!(beats >= 10, "only {beats} heartbeats in the second the devices were being listed");
    quit(tx, h);
}

/// 22 Dec 2026: a microphone's raw sound (past its driver's noise removal) is asked for unless Settings says not to; the
/// switch opens the microphone again, and nothing else does.
#[test]
fn the_raw_sound_of_a_microphone() {
    let host = FakeHost::with(&[("Laptop mic", true)]);
    let (out, tx, h) = start(init(json!({}), mic(), false), parts(host.clone(), FakeLoader::new(Script::default(), 0), None, Timing { heartbeat: 0.1, ..Timing::default() }));
    let raws = || host.raws.lock().unwrap().clone();
    let beat = |want: bool| wait_for(3.0, || out.hb.lock().unwrap().last().is_some_and(|b| b["raw"] == want));
    assert!(wait_for(3.0, || raws() == [true]) && beat(true), "asked for by itself: {:?}", raws());
    let _ = tx.send(Cmd::Config(EngineConfig::from_json(&json!({"rawMic": true, "sensitivity": 0.7}))));
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(raws(), [true], "another setting: not opened again");
    let _ = tx.send(Cmd::Config(EngineConfig::from_json(&json!({"rawMic": false}))));
    assert!(wait_for(3.0, || raws() == [true, false]) && beat(false), "switched off: {:?}", raws());
    let _ = tx.send(Cmd::Config(EngineConfig::from_json(&json!({}))));
    assert!(wait_for(3.0, || raws() == [true, false, true]) && beat(true), "and on: {:?}", raws());
    quit(tx, h);
}

/// Windows' own list names the devices as cpal does (a microphone chosen before is found by its name), and quickly.
#[cfg(windows)]
#[test]
fn this_pcs_devices_have_the_names_cpal_gives() {
    use cpal::traits::{DeviceTrait, HostTrait};
    let t = std::time::Instant::now();
    let (mics, speakers, err) = aca_speech::system::devices();
    eprintln!("{} microphones and {} speakers in {} ms", mics.len(), speakers.len(), t.elapsed().as_millis());
    assert_eq!(err, "");
    let host = cpal::default_host();
    let names = |v: Vec<String>| {
        let mut v = v;
        v.sort();
        v
    };
    let ours = |v: &[(String, bool)]| names(v.iter().map(|m| m.0.clone()).collect());
    // (cpal leaves out a device that answers no format, so its list may be the shorter one)
    for (mine, theirs) in [
        (ours(&mics), names(host.input_devices().unwrap().filter_map(|d| d.name().ok()).collect())),
        (ours(&speakers), names(host.output_devices().unwrap().filter_map(|d| d.name().ok()).collect())),
    ] {
        assert!(theirs.iter().all(|n| mine.contains(n)), "cpal has {theirs:?}, the list {mine:?}");
    }
    let default = host.default_input_device().and_then(|d| d.name().ok());
    assert_eq!(mics.iter().find(|m| m.1).map(|m| m.0.clone()), default);
}

/// 26 Dec 2026: a phone's microphone (its sound comes as `Cmd::Phone`): used like any other, made louder, recorded; a network
/// that stands still cuts no sentence in two, and is not taken for a microphone that died.
#[test]
#[cfg(church_recording)]
fn a_phones_microphone() {
    let host = FakeHost::with(&[("Laptop mic", true)]);
    let dir = scratch_dir("phone");
    let cfg = json!({ "record": dir.to_string_lossy() });
    let (out, tx, h) = start(init(cfg, json!({ "kind": "phone" }), true), parts(host.clone(), FakeLoader::new(Script::default(), 0), None, Timing { no_data: 0.4, silent: 1.5, heartbeat: 0.1, ..Timing::default() }));
    assert!(wait_for(5.0, || out.states().iter().any(|s| s == "ready")));
    // a voice 26 dB quieter than a good microphone's: a phone gives its sound as it is
    let voice = aca_speech::wav::read_16k_mono(&church()).expect("the recording");
    let pcm: Vec<i16> = voice[362 * RATE / 10..].iter().map(|v| (v * 32768.0 * 0.05) as i16).collect();
    // each piece when it was said, or late, all at once
    let t0 = aca_speech::wall();
    let say = |pieces: std::ops::Range<usize>| {
        for (i, x) in pcm.chunks(1600).enumerate().skip(pieces.start).take(pieces.len()) {
            let late = aca_speech::wall() - (t0 + 0.1 * (i + 1) as f64);
            std::thread::sleep(Duration::from_secs_f64((-late).max(0.0)));
            let _ = tx.send(Cmd::Phone(x.to_vec(), late.max(0.0), 0));
        }
    };
    say(0..30);
    let finals = || out.finals().len();
    assert_eq!(finals(), 0, "still being said");
    // nothing for a while: the live words come once more, the level falls, the sentence waits for its rest, and the input stays open
    std::thread::sleep(Duration::from_millis(300));
    let live = || out.ev.lock().unwrap().iter().filter(|e| matches!(e, SpeechEvent::Transcript(t) if t["final"] == false)).count();
    let n = live();
    let level = || out.ev.lock().unwrap().iter().rev().find_map(|e| if let SpeechEvent::Level(l) = e { l["db"].as_f64() } else { None });
    assert!(wait_for(3.0, || level() == Some(-100.0) && live() == n + 1));
    assert!(wait_for(3.0, || out.logs().iter().any(|l| l.contains("No sound is coming from the phone.")) || out.ev.lock().unwrap().iter().any(|e| matches!(e, SpeechEvent::Warn(w) if w.starts_with("No sound is coming from the phone.")))));
    assert_eq!((problems(&out), host.opens()), (vec![], 0));
    assert!(out.inputs.lock().unwrap().iter().all(|i| i["kind"] == "phone" && i["name"] == "A phone's microphone" && i["ok"] == true));
    // the rest comes, late: one sentence with what was heard before, at the time it was said
    assert_eq!(finals(), 0);
    say(30..55);
    assert!(wait_for(4.0, || finals() > 0), "{:?}", out.logs());
    let f = |k: &str| out.finals()[0][k].as_f64().unwrap_or(0.0);
    assert!(f("at") < 1.0 && f("dur") > 3.5 && (f("start") - t0 - f("at")).abs() < 0.3, "{t0} {:?}", out.finals()[0]);
    // another input: what was being said is finished, and the phone's sound is nobody's any more
    let _ = tx.send(Cmd::Input(mic()));
    assert!(wait_for(3.0, || host.opens() == 1));
    std::thread::sleep(Duration::from_millis(300));
    let n = finals();
    say(55..85);
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(finals(), n);
    quit(tx, h);
    let kept = std::fs::read_dir(&dir).map_or(0, |d| d.flatten().filter(|f| f.metadata().is_ok_and(|m| m.len() > 5000)).count());
    assert_eq!(kept, 1, "one recording of it all");
}

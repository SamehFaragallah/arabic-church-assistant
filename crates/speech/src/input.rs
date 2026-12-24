//! Inputs (the old `audio_io.py` Input, LiveInput, FileInput): a microphone, this computer's own sound (loopback), or a
//! test recording. Every input delivers 16 kHz mono frames of 512 samples into a [`FrameQueue`] from a thread (or an
//! audio callback) of its own and never blocks the engine; the engine watches it ([`InputCore`]) and opens it again when
//! it stops. [`AudioHost`] opens them: the real one is [`crate::system::SystemAudio`]; tests put stand-ins in its place.
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use aca_speech_api::SpeechEvent;
use serde_json::{Value, json};

use crate::gain::Framer;
use crate::pipeline::Emit;
use crate::resample::To16k;
use crate::{FRAME, lock, py_round, wall};

/// The frames waiting for the engine: at most `cap` (2000: 64 s). A live input never waits for room (a frame that does
/// not fit is dropped); a test recording read at full speed waits.
pub struct FrameQueue {
    q: Mutex<VecDeque<Vec<f32>>>,
    cv: Condvar,
    cap: usize,
}

impl FrameQueue {
    pub fn new(cap: usize) -> Arc<FrameQueue> {
        Arc::new(FrameQueue { q: Mutex::new(VecDeque::new()), cv: Condvar::new(), cap })
    }
    /// false: full, the frame was dropped
    pub fn push(&self, f: Vec<f32>) -> bool {
        let mut q = lock(&self.q);
        if q.len() >= self.cap {
            return false;
        }
        q.push_back(f);
        drop(q);
        self.cv.notify_all();
        true
    }
    /// Waits for room (until `stop`).
    pub fn push_wait(&self, f: Vec<f32>, stop: &AtomicBool) {
        let mut q = lock(&self.q);
        while q.len() >= self.cap {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            q = self.cv.wait_timeout(q, Duration::from_millis(20)).map(|r| r.0).unwrap_or_else(|e| e.into_inner().0);
        }
        q.push_back(f);
        drop(q);
        self.cv.notify_all();
    }
    pub fn pop(&self, timeout: Duration) -> Option<Vec<f32>> {
        let mut q = lock(&self.q);
        if q.is_empty() {
            q = self.cv.wait_timeout_while(q, timeout, |q| q.is_empty()).map(|r| r.0).unwrap_or_else(|e| e.into_inner().0);
        }
        let f = q.pop_front();
        drop(q);
        if f.is_some() {
            self.cv.notify_all();
        }
        f
    }
    pub fn len(&self) -> usize {
        lock(&self.q).len()
    }
    pub fn is_empty(&self) -> bool {
        lock(&self.q).is_empty()
    }
    /// Drops the oldest `n` frames (the computer fell behind).
    pub fn skip(&self, n: usize) {
        let mut q = lock(&self.q);
        let n = n.min(q.len());
        q.drain(..n);
        drop(q);
        self.cv.notify_all();
    }
}

/// What an input shares with the engine (audio_io.Input's fields).
pub struct InputCore {
    /// "mic", "loopback" or "file"
    pub kind: &'static str,
    pub label: Mutex<String>,
    /// why it stopped ("" while all is well)
    pub error: Mutex<String>,
    pub stop: AtomicBool,
    alive: AtomicBool,
    last_data: AtomicU64,
    /// a microphone still being opened, and one opened that has given no sound yet: both take longer than a pause in
    /// the sound of one that works (22 Dec 2026: on an old laptop the microphone was given up and opened again every few
    /// seconds, before Windows had even opened it)
    opening: AtomicBool,
    first: AtomicBool,
    pub started: f64,
    /// the chosen microphone was not there: the default one is open meanwhile
    pub fallback: AtomicBool,
    /// a test recording read to its end
    pub finished: AtomicBool,
    /// a microphone's raw sound: past its driver's noise removal, and quieter (src/wasapi.rs)
    raw: AtomicBool,
    pub q: Arc<FrameQueue>,
}

impl InputCore {
    pub fn new(kind: &'static str, label: &str, q: Arc<FrameQueue>) -> Arc<InputCore> {
        let now = wall();
        Arc::new(InputCore {
            kind,
            label: Mutex::new(label.to_string()),
            error: Mutex::new(String::new()),
            stop: AtomicBool::new(false),
            alive: AtomicBool::new(true),
            last_data: AtomicU64::new(now.to_bits()),
            opening: AtomicBool::new(false),
            first: AtomicBool::new(false),
            started: now,
            fallback: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            raw: AtomicBool::new(false),
            q,
        })
    }
    pub fn set_raw(&self, on: bool) {
        self.raw.store(on, Ordering::Relaxed);
    }
    pub fn is_raw(&self) -> bool {
        self.raw.load(Ordering::Relaxed)
    }
    pub fn label(&self) -> String {
        lock(&self.label).clone()
    }
    pub fn error(&self) -> String {
        lock(&self.error).clone()
    }
    pub fn set_error(&self, e: &str) {
        *lock(&self.error) = if e.is_empty() { "it stopped".into() } else { e.to_string() };
    }
    pub fn last_data(&self) -> f64 {
        f64::from_bits(self.last_data.load(Ordering::Relaxed))
    }
    /// The device is being opened now (`open_now` when it is open).
    pub fn opening(&self) {
        self.opening.store(true, Ordering::Relaxed);
        self.first.store(true, Ordering::Relaxed);
    }
    pub fn open_now(&self) {
        if self.first.load(Ordering::Relaxed) {
            self.last_data.store(wall().to_bits(), Ordering::Relaxed);
        }
        self.opening.store(false, Ordering::Relaxed);
    }
    pub fn is_opening(&self) -> bool {
        self.opening.load(Ordering::Relaxed)
    }
    /// Open, and no sound from it yet.
    pub fn waits_for_first(&self) -> bool {
        self.first.load(Ordering::Relaxed)
    }
    /// Its thread runs and nothing went wrong.
    pub fn running(&self) -> bool {
        self.alive.load(Ordering::Relaxed) && lock(&self.error).is_empty()
    }
    pub fn set_alive(&self, on: bool) {
        self.alive.store(on, Ordering::Relaxed);
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    /// Frames from a live input (never waits).
    pub fn put(&self, frames: Vec<Vec<f32>>) {
        if !frames.is_empty() {
            self.last_data.store(wall().to_bits(), Ordering::Relaxed);
            self.opening.store(false, Ordering::Relaxed);
            self.first.store(false, Ordering::Relaxed);
            for f in frames {
                self.q.push(f);
            }
        }
    }
    /// Frames from a test recording (waits for room).
    pub fn put_wait(&self, frames: Vec<Vec<f32>>) {
        if !frames.is_empty() {
            self.last_data.store(wall().to_bits(), Ordering::Relaxed);
            for f in frames {
                self.q.push_wait(f, &self.stop);
            }
        }
    }
}

/// An input as the engine sees it.
pub trait Input: Send {
    fn core(&self) -> &InputCore;
    fn stop(&self) {
        self.core().stop.store(true, Ordering::Relaxed);
    }
    /// Waits for its thread to finish (its stream closed), 2 s at most.
    fn join(&self) {}
    /// A test recording: play (resume), pause, seek (t: seconds), stop.
    fn control(&self, _action: &str, _t: Option<f64>) {}
    /// A test recording paced as it plays (false: read as fast as the model goes).
    fn realtime(&self) -> bool {
        true
    }
}

/// What to listen to: `{ kind: "mic"|"loopback", name }` or `{ kind: "file", path, play, realtime, t }`.
#[derive(Clone, Debug, PartialEq)]
pub struct InputSpec {
    pub kind: String,
    pub name: String,
    pub path: String,
    pub play: bool,
    pub realtime: bool,
    pub t: f64,
    /// a microphone: its raw sound, when its driver has one (Settings; the engine fills it in)
    pub raw: bool,
}

impl InputSpec {
    pub fn from_json(v: &Value) -> InputSpec {
        InputSpec {
            kind: v["kind"].as_str().unwrap_or("mic").to_string(),
            name: v["name"].as_str().unwrap_or("").to_string(),
            path: v["path"].as_str().unwrap_or("").to_string(),
            play: v["play"].as_bool().unwrap_or(true),
            realtime: v["realtime"].as_bool().unwrap_or(true),
            t: v["t"].as_f64().unwrap_or(0.0),
            raw: false,
        }
    }
}

/// Opens inputs and lists the devices (the real one: [`crate::system::SystemAudio`]).
pub trait AudioHost: Send + Sync {
    /// `{ mics: [{name, default}], speakers: [...], error, loopback, os }`
    fn list(&self) -> Value;
    fn open(&self, spec: &InputSpec, q: Arc<FrameQueue>, emit: Emit) -> Result<Box<dyn Input>, String>;
}

/// An input whose work runs on a thread of its own.
pub struct ThreadInput {
    pub core: Arc<InputCore>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl ThreadInput {
    /// Runs `body` on a thread named `input-<kind>`; an error or a panic in it is the input's error.
    pub fn spawn(core: Arc<InputCore>, body: impl FnOnce(&Arc<InputCore>) -> Result<(), String> + Send + 'static) -> Result<ThreadInput, String> {
        let c = core.clone();
        let t = std::thread::Builder::new()
            .name(format!("input-{}", core.kind))
            .spawn(move || {
                let r = catch_unwind(AssertUnwindSafe(|| body(&c))).unwrap_or_else(|e| Err(crate::pipeline::panic_text(e)));
                if let Err(e) = r {
                    c.set_error(&e);
                }
                c.set_alive(false);
            })
            .map_err(|e| e.to_string())?;
        Ok(ThreadInput { core, thread: Mutex::new(Some(t)) })
    }
    pub fn join_for(&self, wait: Duration) {
        let t = lock(&self.thread).take();
        if let Some(t) = t {
            let t0 = Instant::now();
            while !t.is_finished() && t0.elapsed() < wait {
                std::thread::sleep(Duration::from_millis(5));
            }
            if t.is_finished() {
                let _ = t.join();
            }
        }
    }
}

impl Input for ThreadInput {
    fn core(&self) -> &InputCore {
        &self.core
    }
    fn join(&self) {
        self.join_for(Duration::from_secs(2));
    }
}

// ------------------------------------------------------------------------------------------------- test recordings

/// A sound file being read: its sound as it is, a piece at a time.
pub trait SoundSource: Send {
    fn rate(&self) -> u32;
    fn channels(&self) -> usize;
    /// seconds (0 when not known)
    fn duration(&self) -> f64;
    /// The next piece: (its time in seconds, samples interleaved), None at the end.
    fn next(&mut self) -> Result<Option<(f64, Vec<f32>)>, String>;
    /// -> the time it is at now
    fn seek(&mut self, t: f64) -> Result<f64, String>;
}

/// Where a test recording is played for the operator to hear (the speakers). `write` blocks while the device's buffer is
/// full: that keeps the reading in real time.
pub trait Player: Send {
    fn rate(&self) -> u32;
    /// stereo, interleaved
    fn write(&mut self, stereo: &[f32]) -> Result<(), String>;
}

/// Opens the player for a test recording (None: nowhere to play it, or not wanted).
pub type OpenPlayer = Arc<dyn Fn() -> Result<Box<dyn Player>, String> + Send + Sync>;

/// Opens a sound file.
pub type OpenSource = fn(&Path) -> Result<Box<dyn SoundSource>, String>;

struct FileState {
    paused: AtomicBool,
    seek_to: Mutex<Option<f64>>,
    position: AtomicU64,
    duration: AtomicU64,
    last_report: Mutex<Option<Instant>>,
    name: String,
    emit: Emit,
}

impl FileState {
    fn report(&self, force: bool, state: Option<&str>) {
        {
            let mut last = lock(&self.last_report);
            if !force && last.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
                return;
            }
            *last = Some(Instant::now());
        }
        let st = state.unwrap_or(if self.paused.load(Ordering::Relaxed) { "paused" } else { "playing" });
        let t = f64::from_bits(self.position.load(Ordering::Relaxed));
        let dur = f64::from_bits(self.duration.load(Ordering::Relaxed));
        (self.emit)(SpeechEvent::File(json!({"state": st, "t": py_round(t, 2), "dur": py_round(dur, 2), "name": self.name})));
    }
    fn set_position(&self, t: f64) {
        self.position.store(t.to_bits(), Ordering::Relaxed);
    }
}

/// Plays a sound file (so the operator hears it) and feeds its sound to the engine (audio_io.FileInput).
pub struct FileInput {
    inner: ThreadInput,
    fs: Arc<FileState>,
    realtime: bool,
}

impl FileInput {
    /// `player`: where to play it (None: not played, as `play: false`).
    pub fn start(spec: &InputSpec, q: Arc<FrameQueue>, emit: Emit, open: OpenSource, player: Option<OpenPlayer>) -> Result<FileInput, String> {
        let path = std::path::PathBuf::from(&spec.path);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let core = InputCore::new("file", &name, q);
        let fs = Arc::new(FileState {
            paused: AtomicBool::new(false),
            seek_to: Mutex::new((spec.t > 0.0).then_some(spec.t)),
            position: AtomicU64::new(0f64.to_bits()),
            duration: AtomicU64::new(0f64.to_bits()),
            last_report: Mutex::new(None),
            name,
            emit: emit.clone(),
        });
        let player = if spec.play { player } else { None };
        let realtime = spec.realtime || spec.play;
        let f2 = fs.clone();
        let inner = ThreadInput::spawn(core, move |c| run_file(c, &f2, &path, open, player, realtime, emit))?;
        Ok(FileInput { inner, fs, realtime })
    }
}

impl Input for FileInput {
    fn core(&self) -> &InputCore {
        &self.inner.core
    }
    fn join(&self) {
        self.inner.join();
    }
    fn realtime(&self) -> bool {
        self.realtime
    }
    fn control(&self, action: &str, t: Option<f64>) {
        match action {
            "pause" => self.fs.paused.store(true, Ordering::Relaxed),
            "resume" | "play" => self.fs.paused.store(false, Ordering::Relaxed),
            "seek" => {
                if let Some(t) = t {
                    *lock(&self.fs.seek_to) = Some(t.max(0.0));
                }
            }
            "stop" => self.inner.core.stop.store(true, Ordering::Relaxed),
            _ => {}
        }
        self.fs.report(true, None);
    }
}

fn mono(x: &[f32], ch: usize) -> Vec<f32> {
    if ch <= 1 {
        return x.to_vec();
    }
    x.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect()
}

fn run_file(c: &InputCore, fs: &FileState, path: &Path, open: OpenSource, player: Option<OpenPlayer>, realtime: bool, emit: Emit) -> Result<(), String> {
    let mut src = open(path)?;
    if src.channels() == 0 {
        return Err("That file has no sound in it.".into());
    }
    fs.duration.store(src.duration().to_bits(), Ordering::Relaxed);
    let mut out = match player {
        Some(p) => match p() {
            Ok(o) => Some(o),
            Err(e) => {
                emit(SpeechEvent::Warn(format!("Couldn't play the file's sound on the speakers ({e}). It is still being listened to.")));
                None
            }
        },
        None => None,
    };
    let (rate, ch) = (src.rate(), src.channels());
    let new_rs = |out: &Option<Box<dyn Player>>| -> Result<(To16k, Option<crate::resample::Resampler>), String> {
        Ok((To16k::new(rate)?, out.as_ref().map(|o| crate::resample::Resampler::new(rate, o.rate(), 2)).transpose()?))
    };
    let (mut asr_rs, mut play_rs) = new_rs(&out)?;
    let mut framer = Framer::default();
    let mut t0: Option<(Instant, f64)> = None;
    let mut buf16 = Vec::new();
    let mut stereo = Vec::new();
    while !c.stopped() {
        let seek = lock(&fs.seek_to).take();
        if let Some(t) = seek {
            let at = src.seek(t)?;
            (asr_rs, play_rs) = new_rs(&out)?;
            framer = Framer::default();
            t0 = None;
            fs.set_position(at);
        }
        let mut decoded_any = false;
        while let Some((t, x)) = src.next()? {
            decoded_any = true;
            if c.stopped() || lock(&fs.seek_to).is_some() {
                break;
            }
            while fs.paused.load(Ordering::Relaxed) && !c.stopped() && lock(&fs.seek_to).is_none() {
                fs.report(false, None);
                std::thread::sleep(Duration::from_millis(50));
                t0 = None;
            }
            fs.set_position(t);
            buf16.clear();
            asr_rs.push(&mono(&x, ch), &mut buf16);
            c.put_wait(framer.push(&buf16));
            if let (Some(o), Some(rs)) = (out.as_mut(), play_rs.as_mut()) {
                stereo.clear();
                let two: Vec<f32> = if ch == 2 { x.clone() } else { mono(&x, ch).iter().flat_map(|v| [*v, *v]).collect() };
                rs.push(&two, &mut stereo);
                if let Err(e) = o.write(&stereo) {
                    emit(SpeechEvent::Warn(format!("Couldn't play the file's sound on the speakers ({e}). It is still being listened to.")));
                    out = None;
                    play_rs = None;
                }
            } else if realtime {
                let (w, m) = *t0.get_or_insert((Instant::now(), t));
                let ahead = (t - m) - w.elapsed().as_secs_f64();
                if ahead > 0.02 {
                    std::thread::sleep(Duration::from_secs_f64(ahead.min(0.5)));
                }
            }
            fs.report(false, None);
        }
        if lock(&fs.seek_to).is_some() && !c.stopped() {
            continue;
        }
        if !decoded_any || !c.stopped() {
            break;
        }
    }
    buf16.clear();
    asr_rs.finish(&mut buf16);
    c.put_wait(framer.push(&buf16));
    if !framer.buf.is_empty() {
        let mut last = std::mem::take(&mut framer.buf);
        last.resize(FRAME, 0.0);
        c.put_wait(vec![last]);
    }
    // a little silence so the last sentence is finished off
    c.put_wait(vec![vec![0f32; FRAME]; 40]);
    c.finished.store(true, Ordering::Relaxed);
    fs.report(true, Some(if c.stopped() { "stopped" } else { "ended" }));
    Ok(())
}

/// A WAV file (16-bit, 24/32-bit or float), read a piece at a time.
pub struct WavSource {
    r: hound::WavReader<std::io::BufReader<std::fs::File>>,
    spec: hound::WavSpec,
    at: u64,
    total: u64,
}

impl WavSource {
    pub fn open(path: &Path) -> Result<Box<dyn SoundSource>, String> {
        let r = hound::WavReader::open(path).map_err(|e| e.to_string())?;
        let spec = r.spec();
        let total = r.duration() as u64;
        Ok(Box::new(WavSource { r, spec, at: 0, total }))
    }
}

impl SoundSource for WavSource {
    fn rate(&self) -> u32 {
        self.spec.sample_rate
    }
    fn channels(&self) -> usize {
        self.spec.channels as usize
    }
    fn duration(&self) -> f64 {
        self.total as f64 / self.spec.sample_rate.max(1) as f64
    }
    fn next(&mut self) -> Result<Option<(f64, Vec<f32>)>, String> {
        const N: u64 = 2048;
        if self.at >= self.total {
            return Ok(None);
        }
        let n = N.min(self.total - self.at) as usize * self.spec.channels as usize;
        let t = self.at as f64 / self.spec.sample_rate.max(1) as f64;
        let s = &mut self.r;
        let x: Vec<f32> = match (self.spec.sample_format, self.spec.bits_per_sample) {
            (hound::SampleFormat::Float, 32) => s.samples::<f32>().take(n).collect::<Result<_, _>>(),
            (hound::SampleFormat::Int, 16) => s.samples::<i16>().take(n).map(|v| v.map(|v| v as f32 / 32768.0)).collect::<Result<_, _>>(),
            (hound::SampleFormat::Int, b) if b <= 32 => {
                let scale = (1u64 << (b - 1)) as f32;
                s.samples::<i32>().take(n).map(|v| v.map(|v| v as f32 / scale)).collect::<Result<_, _>>()
            }
            (f, b) => return Err(format!("not a sound format this reads ({f:?}, {b} bits)")),
        }
        .map_err(|e| e.to_string())?;
        if x.is_empty() {
            return Ok(None);
        }
        self.at += (x.len() / self.spec.channels.max(1) as usize) as u64;
        Ok(Some((t, x)))
    }
    fn seek(&mut self, t: f64) -> Result<f64, String> {
        let at = ((t * self.spec.sample_rate as f64) as u64).min(self.total);
        self.r.seek(at as u32).map_err(|e| e.to_string())?;
        self.at = at;
        Ok(at as f64 / self.spec.sample_rate.max(1) as f64)
    }
}

//! From frames of sound to the engine's events: everything the old `engine.py` did between "a frame arrives" and
//! `self.out(...)` for the model on this computer. Gain, the voice detector, the sound kind (singing counts as voice;
//! the songs' lines only while singing is heard, the verses' always), the music meter twice a second, sentence cutting,
//! partials and finals, a worker thread that runs the model one sentence at a time, and the interpreter notice.
//! Frames are 512 samples at 16 kHz; `push` takes each with `now`, the caller's clock (the wall clock live; a test file
//! read at full speed may give the sound's own clock): sentences' `start` is on it, as engine.py's was on time.time().
use std::collections::{BTreeSet, VecDeque};
use std::path::Path;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use aca_speech_api::SpeechEvent;
use serde_json::json;

use crate::asr::{Asr, AsrInfo, ModelLoader};
use crate::gain::AutoGain;
use crate::kind::SoundKind;
use crate::model::{Device, LABEL, Logger};
use crate::music::MusicMeter;
use crate::rules::{Heard, latin_share, transcribe, two_languages};
use crate::segmenter::{Kind, Piece, Segmenter};
use crate::vad::VoiceDetector;
use crate::{RATE, fmt_g, py_round};

/// seconds after singing was last heard that the songs' lines are still listened for
pub const SONG_HOLD: f64 = 10.0;

/// Where the engine's events go (a channel, or the engine object's own handler).
pub type Emit = Arc<dyn Fn(SpeechEvent) + Send + Sync>;

/// Events into a channel.
pub fn emit_to(tx: Sender<SpeechEvent>) -> Emit {
    let tx = Mutex::new(tx);
    Arc::new(move |ev| {
        let _ = lock(&tx).send(ev);
    })
}

/// The engine's settings that matter here, with engine.py's defaults.
#[derive(Clone, Debug)]
pub struct Config {
    /// "auto", "ar" or "en"
    pub language: String,
    /// the silence that ends a sentence (s)
    pub pause: f64,
    /// a sentence is cut after this long without a pause (s)
    pub max_len: f64,
    /// 0.1 to 0.9: how easily a sound counts as voice
    pub sensitivity: f64,
    /// the words still being said (a partial every second while the model is loaded)
    pub partials: bool,
    /// listening for the words on the screen (Settings, on by default since 3.4.30)
    pub phrases: bool,
    /// how strongly they are preferred (None: 1.5)
    pub boost: Option<f64>,
    pub device: Device,
    /// evens out a quiet microphone (never a test recording played in)
    pub auto_gain: bool,
    /// the model's threads (None: about half the processor's)
    pub threads: Option<usize>,
    /// (tests: VF_SEG_LOG) a line for each sentence: how much sound goes to the model
    pub seg_log: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            language: "auto".into(),
            pause: 0.5,
            max_len: 15.0,
            sensitivity: 0.5,
            partials: true,
            phrases: true,
            boost: None,
            device: Device::Auto,
            auto_gain: true,
            threads: None,
            seg_log: std::env::var("VF_SEG_LOG").map(|v| !v.is_empty()).unwrap_or(false),
        }
    }
}

struct Job {
    sid: u64,
    audio: Vec<f32>,
    started: f64,
    queued: Instant,
    no_model: bool,
    /// the lines to listen out for as they were when the sentence was cut (the same as when it is decoded, live; a test
    /// file read at full speed runs ahead of the model, and engine.py then used the lines of a later moment)
    phrases: Arc<Vec<String>>,
    /// a song's lines are among them
    sung: bool,
}

#[derive(Default)]
struct State {
    finals: VecDeque<Job>,
    partial: Option<Job>,
    done_ids: BTreeSet<u64>,
    /// the lines the model listens out for now, and whether a song's are among them
    phrases: Arc<Vec<String>>,
    sung: bool,
    said_in: Vec<&'static str>,
    busy: bool,
    /// Some(Ok(where)) once the model is loaded, Some(Err) when it could not be
    ready: Option<Result<String, String>>,
    stop: bool,
    behind_warned: bool,
    /// the model is to be loaded (at the start, a retry, a fallback from a live service)
    load_req: bool,
    /// how the last load went, for the engine (retry_load), taken once
    load_note: Option<Result<(), String>>,
    /// when the worker started the sentence it is on, and how long that sentence is (s): a model stuck on one
    busy_since: Option<Instant>,
    busy_len: f64,
}

struct Shared {
    st: Mutex<State>,
    cv: Condvar,
    /// the live worker and spoken commands take turns with the model
    model: Mutex<Option<Box<dyn Asr>>>,
    loader: Mutex<Option<Arc<dyn ModelLoader>>>,
    /// the graphics card failed: the model runs on the processor from then on
    force_cpu: AtomicBool,
    /// the model's speed (seconds of work for a second of sound, f64 bits; NaN: none yet)
    speed: AtomicU64,
    /// the last state told (`status`)
    state: Mutex<String>,
    cfg: Mutex<Config>,
    /// the loaded model's info (read without waiting for the model)
    info: Mutex<Option<AsrInfo>>,
    /// a model is loaded (read without waiting for the model, which the worker holds while it decodes)
    loaded: AtomicBool,
    interp: AtomicBool,
    language: Mutex<String>,
    boost: Mutex<Option<f64>>,
    emit: Emit,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    fn send(&self, ev: SpeechEvent) {
        (self.emit)(ev);
    }
    fn log(&self, s: &str) {
        self.send(SpeechEvent::Log(s.to_string()));
    }
}

pub struct Pipeline {
    sh: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
    cfg: Config,
    gain: AutoGain,
    vad: VoiceDetector,
    kind: Option<SoundKind>,
    music: MusicMeter,
    seg: Segmenter,
    /// the sound's own clock: seconds of sound taken in
    pub audio_t: f64,
    music_at: f64,
    music_off_at: f64,
    music_on: bool,
    sing_p: f64,
    sing_at: f64,
    kind_now: &'static str,
    songs_on: bool,
    phrase_songs: Vec<String>,
    phrase_verses: Vec<String>,
    speech_p: f64,
    rms_acc: f64,
    n_acc: usize,
    last_level: f64,
    interp_seen: bool,
    partials_set: bool,
    /// the sound comes from a test recording (no auto gain)
    pub file_input: bool,
    raw_input: bool,
    pub listening: bool,
    /// a live service gets the sound (the engine feeds it): no sentences are cut here
    pub live: bool,
    /// the last frame as it went on (after the gain): for the recording and a live service
    out_frame: Vec<f32>,
}

impl Pipeline {
    /// The detectors from `engine_dir` (silero_vad.onnx, sound_kind.onnx), and the model loaded on the worker thread
    /// (`loader`; None: no model is wanted now, as while a live service listens). Events go to `emit`.
    pub fn new(cfg: Config, engine_dir: &Path, loader: Option<Arc<dyn ModelLoader>>, emit: Emit) -> Result<Pipeline, String> {
        let vad = VoiceDetector::load(&engine_dir.join("silero_vad.onnx"))?;
        let sh = Arc::new(Shared {
            st: Mutex::new(State { load_req: loader.is_some(), ..State::default() }),
            cv: Condvar::new(),
            model: Mutex::new(None),
            loader: Mutex::new(loader),
            force_cpu: AtomicBool::new(cfg.device == Device::Cpu),
            speed: AtomicU64::new(f64::NAN.to_bits()),
            state: Mutex::new("loading".into()),
            cfg: Mutex::new(cfg.clone()),
            info: Mutex::new(None),
            loaded: AtomicBool::new(false),
            interp: AtomicBool::new(false),
            language: Mutex::new(cfg.language.clone()),
            boost: Mutex::new(cfg.boost),
            emit,
        });
        // what is heard, twice a second (sound_kind.onnx; since 3.4.30): singing over a band, which the voice detector
        // mostly takes for no voice, counts as voice, so the songs reach the model on this computer, and a band playing
        // alone does not (21 Dec 2026, against letting every sound over the music through: our church's singing 45.9 ->
        // 19.9 % word errors, song videos 70.9 -> 24.6 %, a band before the singing 200 -> 30 %)
        let kind = match SoundKind::load(&engine_dir.join("sound_kind.onnx")) {
            Ok(k) => Some(k),
            Err(e) => {
                sh.log(&format!("Sound kind: {e}"));
                None
            }
        };
        let w = spawn_worker(&sh)?;
        let seg = Segmenter::new(cfg.pause, cfg.max_len, cfg.sensitivity, 0.7);
        Ok(Pipeline {
            sh,
            worker: Some(w),
            cfg,
            gain: AutoGain::default(),
            vad,
            kind,
            music: MusicMeter::default(),
            seg,
            audio_t: 0.0,
            music_at: -1e9,
            music_off_at: -1e9,
            music_on: false,
            sing_p: 0.0,
            sing_at: -1e9,
            kind_now: "quiet",
            songs_on: false,
            phrase_songs: vec![],
            phrase_verses: vec![],
            speech_p: 0.0,
            rms_acc: 0.0,
            n_acc: 0,
            last_level: f64::NEG_INFINITY,
            interp_seen: false,
            partials_set: false,
            file_input: false,
            raw_input: false,
            listening: true,
            live: false,
            out_frame: Vec::new(),
        })
    }

    /// Waits for the model (at most `timeout`): Ok(where it runs) or why it could not be loaded.
    pub fn wait_ready(&self, timeout: Duration) -> Result<String, String> {
        let t0 = Instant::now();
        loop {
            if let Some(r) = lock(&self.sh.st).ready.clone() {
                return r;
            }
            if t0.elapsed() > timeout {
                return Err("the model did not load in time".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Sentences waiting for the model (not counting the one it is on).
    pub fn backlog(&self) -> usize {
        lock(&self.sh.st).finals.len()
    }

    /// Nothing waits for the model and it is not working.
    pub fn idle(&self) -> bool {
        let st = lock(&self.sh.st);
        st.finals.is_empty() && !st.busy
    }

    pub fn in_sentence(&self) -> bool {
        self.seg.in_speech()
    }

    pub fn interpreting(&self) -> bool {
        self.sh.interp.load(Ordering::Relaxed)
    }

    /// The lines likely to be said now: the songs' (used while singing is heard) and the verses' (always).
    pub fn set_phrases(&mut self, songs: Vec<String>, verses: Vec<String>) {
        self.phrase_songs = songs.into_iter().take(400).collect();
        self.phrase_verses = verses.into_iter().take(400).collect();
        self.use_phrases();
    }

    pub fn set_language(&mut self, lang: &str) {
        self.cfg.language = lang.to_string();
        *lock(&self.sh.language) = lang.to_string();
    }

    /// The lines the model listens out for now: the verses' always, the songs' while singing is heard (and for
    /// SONG_HOLD seconds after).
    fn use_phrases(&mut self) {
        let mut p: Vec<String> = self.phrase_verses.clone();
        if self.songs_on {
            p.extend(self.phrase_songs.iter().cloned());
        }
        p.truncate(400);
        if !self.cfg.phrases {
            p.clear();
        }
        let mut st = lock(&self.sh.st);
        (st.phrases, st.sung) = (Arc::new(p), self.songs_on && !self.phrase_songs.is_empty());
    }

    /// Singing started or stopped being heard (with SONG_HOLD after): the songs' lines are listened for, or set aside.
    fn singing_now(&mut self, on: bool) {
        if on == self.songs_on {
            return;
        }
        self.songs_on = on;
        if !self.phrase_songs.is_empty() {
            self.sh.log(&if on { "Singing heard: the song's lines are listened for too.".to_string() } else { format!("No singing for {} s: the song's lines are set aside.", fmt_g(SONG_HOLD)) });
        }
        self.use_phrases();
    }

    /// The silence that ends a sentence. With an interpreter it is short (0.3 s at most), so that the pastor's sentence
    /// and the interpreter's fall into sentences of their own: the model writes one language at a time best.
    fn pause(&self) -> f64 {
        if self.interpreting() { self.cfg.pause.min(0.3) } else { self.cfg.pause }
    }

    fn schedule(&mut self, p: Piece) {
        if p.kind == Kind::Final && self.cfg.seg_log {
            self.sh.log(&format!("sentence {}: {:.2} s of sound, at {:.2} s", p.id, p.audio.len() as f64 / RATE as f64, self.audio_t));
        }
        let no_model = !self.sh.loaded.load(Ordering::Relaxed);
        {
            let mut st = lock(&self.sh.st);
            let job = Job { sid: p.id, audio: p.audio, started: p.started, queued: Instant::now(), no_model, phrases: st.phrases.clone(), sung: st.sung };
            if p.kind == Kind::Final {
                st.finals.push_back(job);
                if st.partial.as_ref().is_some_and(|j| j.sid == p.id) {
                    st.partial = None;
                }
            } else if !st.done_ids.contains(&p.id) {
                st.partial = Some(job);
            }
        }
        self.sh.cv.notify_all();
    }

    /// One frame of 512 samples at 16 kHz, heard at `now` (the caller's clock, in seconds). -> the voice detector's
    /// chance of a voice in it, while listening (for a live service). The frame as it went on: [`Pipeline::frame`].
    pub fn push(&mut self, frame: &[f32], now: f64) -> Option<f64> {
        let mut heard = None;
        // (the model is loaded: the words still being said every second)
        if !self.partials_set && matches!(lock(&self.sh.st).ready, Some(Ok(_))) {
            self.partials_set = true;
            self.seg.configure(None, None, None, Some(if self.cfg.partials { 1.0 } else { 1e9 }));
        }
        let interp = self.interpreting();
        if interp != self.interp_seen {
            self.interp_seen = interp;
            self.seg.configure(Some(self.pause()), None, None, None);
        }
        self.audio_t += frame.len() as f64 / RATE as f64;
        let raw = frame;
        let gained;
        let frame: &[f32] = if self.cfg.auto_gain && !self.file_input {
            gained = self.gain.process(raw);
            &gained
        } else {
            raw
        };
        // (a raw microphone's sound is quiet: the level shown, the singing detector and the music meter get it as loud
        // as the rest does; a microphone of the usual kind goes to them as it came, as before)
        let raw = if self.raw_input { frame } else { raw };
        let power = if raw.is_empty() { 0.0 } else { raw.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>() / raw.len() as f64 };
        self.rms_acc += power;
        self.n_acc += 1;
        self.music.feed(raw, now);
        if let Some(k) = self.kind.as_mut() {
            match k.feed(raw) {
                Ok(Some(l)) => {
                    self.sing_p = l.p[2];
                    self.kind_now = l.kind;
                    if l.kind == "singing" {
                        self.sing_at = self.audio_t;
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    self.sh.log(&format!("Sound kind: {e}"));
                    self.kind = None;
                    self.sing_p = 0.0;
                }
            }
        }
        // the songs' lines while singing is heard, and SONG_HOLD seconds after
        if self.kind.is_some() {
            self.singing_now(self.audio_t - self.sing_at < SONG_HOLD);
        } else {
            self.singing_now(self.music_on || self.audio_t - self.music_off_at < SONG_HOLD);
        }
        if self.listening {
            let p = match self.vad.prob(frame) {
                Ok(p) => p as f64,
                Err(e) => {
                    self.sh.log(&format!("Voice detector: {e}"));
                    0.0
                }
            };
            self.speech_p = p.max(self.speech_p * 0.8);
            heard = Some(p);
            let p_seg = if self.live {
                None // (a live service cuts its own sentences)
            } else if self.kind.is_some() {
                // singing counts as voice (else the songs never reach the model), and the band playing between the
                // lines of a song keeps the sentence open for 3 s, so a sung line reaches the model whole
                Some(if self.sing_p >= 0.5 {
                    p.max(self.sing_p)
                } else if self.audio_t - self.sing_at < 3.0 && matches!(self.kind_now, "singing" | "music") {
                    p.max(0.6)
                } else {
                    p
                })
            } else {
                Some(p)
            };
            if let Some(p_seg) = p_seg {
                for piece in self.seg.feed(frame, p_seg, now) {
                    self.schedule(piece);
                }
            }
        }
        self.out_frame.clear();
        self.out_frame.extend_from_slice(frame);
        if now - self.last_level >= 0.1 && self.n_acc > 0 {
            let rms = (self.rms_acc / self.n_acc as f64).sqrt();
            let db = if rms > 1e-9 { 20.0 * rms.log10() } else { -100.0 };
            self.sh.send(SpeechEvent::Level(json!({"db": py_round(db, 1), "speech": py_round(self.speech_p, 2)})));
            (self.rms_acc, self.n_acc, self.last_level) = (0.0, 0, now);
            self.speech_p *= 0.5;
        }
        // (every half second of sound, by the sound's own clock: a test recording read at full speed is looked at as
        // often as live sound)
        if self.audio_t - self.music_at >= 0.5 && self.listening {
            self.music_at = self.audio_t;
            if let Some(m) = self.music.analyze() {
                let level = py_round(m.music, 2); // (as music.py gave it)
                let on = level >= 0.5 || (self.music_on && level >= 0.3);
                if on != self.music_on {
                    self.music_on = on;
                    if !on {
                        self.music_off_at = self.audio_t;
                    }
                }
                self.sh.send(SpeechEvent::Music(json!({"music": level, "bpm": py_round(m.bpm.unwrap_or(0.0), 1).round_ties_even() as i64})));
            }
        }
        heard
    }

    /// The last frame pushed, as it went on (after the gain).
    pub fn frame(&self) -> &[f32] {
        &self.out_frame
    }

    /// The sentence being heard, finished now (when listening stops).
    pub fn flush(&mut self) {
        for p in self.seg.flush() {
            self.schedule(p);
        }
    }
    /// The sound stopped coming (a phone's, held up on the way): the level shown falls, and the live words are brought up to it.
    pub fn no_sound(&mut self) {
        if let Some(p) = self.seg.so_far() {
            self.schedule(p);
        }
        self.speech_p = 0.0;
        self.sh.send(SpeechEvent::Level(json!({"db": -100.0, "speech": 0.0})));
    }
    /// One short recording to text (a spoken command from the phone), between the live sentences: made louder when
    /// quiet (phone recordings can be), at most 30 s.
    pub fn transcribe_once(&self, audio: &[f32]) -> Result<Heard, String> {
        transcribe_once(&self.sh, audio)
    }

    /// For other threads: spoken commands, and the state.
    pub fn handle(&self) -> PipelineHandle {
        PipelineHandle(self.sh.clone())
    }

    /// The engine's settings changed while it runs (engine.py `command` "config"): the pause, the longest sentence
    /// and the sensitivity at once; the language and the lines' strength from the next sentence on.
    pub fn configure(&mut self, language: &str, pause: f64, max_len: f64, sensitivity: f64, auto_gain: bool, boost: Option<f64>) {
        (self.cfg.pause, self.cfg.max_len, self.cfg.sensitivity, self.cfg.auto_gain, self.cfg.boost) = (pause, max_len, sensitivity, auto_gain, boost);
        self.seg.configure(Some(self.pause()), Some(max_len), Some(sensitivity), None);
        self.set_language(language);
        *lock(&self.sh.boost) = boost;
        *lock(&self.sh.cfg) = self.cfg.clone();
    }

    /// Listening turned on or off (engine.py "listen"): off finishes the sentence being heard.
    pub fn set_listening(&mut self, on: bool) {
        if on == self.listening {
            return;
        }
        self.listening = on;
        if !on {
            self.flush();
        }
        self.seg.reset();
        self.vad.reset();
    }

    /// The sound jumped (a test recording sought): the sentence being heard is dropped.
    pub fn cut_afresh(&mut self) {
        self.seg.reset();
    }

    /// Another input was opened: its own level.
    pub fn new_input(&mut self) {
        self.gain = AutoGain::default();
        self.raw_input = false;
    }
    /// The input gives a microphone's raw sound (or not): `gain.rs`.
    pub fn raw_input(&mut self, on: bool) {
        if on != self.raw_input {
            self.raw_input = on;
            self.gain.raw(on);
        }
    }

    /// Loads the model (again) on the worker thread: a retry, or the fallback from a live service.
    pub fn load(&self) {
        lock(&self.sh.st).load_req = true;
        self.sh.cv.notify_all();
    }

    /// Puts the model away (going back to a live service).
    pub fn unload(&self) {
        *lock(&self.sh.model) = None;
        *lock(&self.sh.info) = None;
        self.sh.loaded.store(false, Ordering::Relaxed);
        lock(&self.sh.st).ready = None;
    }

    pub fn has_model(&self) -> bool {
        self.sh.loaded.load(Ordering::Relaxed)
    }

    pub fn has_loader(&self) -> bool {
        lock(&self.sh.loader).as_ref().is_some_and(|l| l.available())
    }

    /// The model to load when asked (`load`), without loading it now.
    pub fn set_loader(&self, loader: Option<Arc<dyn ModelLoader>>) {
        *lock(&self.sh.loader) = loader;
    }

    /// How the last load went (once): Ok, or the message of a failure.
    pub fn take_load_note(&self) -> Option<Result<(), String>> {
        lock(&self.sh.st).load_note.take()
    }

    /// (seconds the worker has been on its sentence, 0 when waiting; that sentence's length in seconds)
    pub fn busy(&self) -> (f64, f64) {
        let st = lock(&self.sh.st);
        (st.busy_since.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0), st.busy_len)
    }

    /// Seconds the oldest waiting sentence has waited.
    pub fn oldest(&self) -> f64 {
        lock(&self.sh.st).finals.front().map(|j| j.queued.elapsed().as_secs_f64()).unwrap_or(0.0)
    }

    /// Seconds of work for a second of sound, smoothed (None before the first sentence).
    pub fn speed(&self) -> Option<f64> {
        let v = f64::from_bits(self.sh.speed.load(Ordering::Relaxed));
        (!v.is_nan()).then_some(v)
    }

    pub fn info(&self) -> Option<AsrInfo> {
        lock(&self.sh.info).clone()
    }

    pub fn state(&self) -> String {
        lock(&self.sh.state).clone()
    }

    /// A status of the engine's own (a live service's), with its info.
    pub fn status(&self, state: &str, message: &str, info: Option<&AsrInfo>) {
        status(&self.sh, state, message, info)
    }

    pub fn worker_alive(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }

    /// The transcribing thread ended (it never should): a new one, with the same model.
    pub fn restart_worker(&mut self) -> Result<(), String> {
        lock(&self.sh.st).busy = false;
        self.worker = Some(spawn_worker(&self.sh)?);
        Ok(())
    }

    /// Leaves the worker where it is (a model stuck on a sentence): it ends by itself if the model ever answers.
    pub fn abandon(mut self) {
        lock(&self.sh.st).stop = true;
        self.sh.cv.notify_all();
        self.worker = None;
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        lock(&self.sh.st).stop = true;
        self.sh.cv.notify_all();
        // (a sentence the model is on is waited for, 3 s at most: the old engine was stopped after 3 s too)
        if let Some(w) = self.worker.take() {
            let t0 = Instant::now();
            while !w.is_finished() && t0.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(10));
            }
            if w.is_finished() {
                let _ = w.join();
            }
        }
    }
}

/// The pipeline's model and state, for other threads.
#[derive(Clone)]
pub struct PipelineHandle(Arc<Shared>);

impl PipelineHandle {
    pub fn transcribe_once(&self, audio: &[f32]) -> Result<Heard, String> {
        transcribe_once(&self.0, audio)
    }
    pub fn has_model(&self) -> bool {
        self.0.loaded.load(Ordering::Relaxed)
    }
}

fn transcribe_once(sh: &Shared, audio: &[f32]) -> Result<Heard, String> {
    let audio = &audio[..audio.len().min(RATE * 30)];
    if (audio.len() as f64) < RATE as f64 * 0.3 {
        return Err("the recording was empty".into());
    }
    let peak = audio.iter().fold(0f32, |a, v| a.max(v.abs()));
    let peak = if peak > 0.0 { peak } else { 1.0 };
    let g = 10f32.min(0.5 / peak);
    let a: Vec<f32> = audio.iter().map(|v| v * g).collect();
    let lang = lock(&sh.language).clone();
    let mut m = lock(&sh.model);
    let model = m.as_mut().ok_or("the speech model is still loading")?;
    catch_unwind(AssertUnwindSafe(|| transcribe(model.as_mut(), &a, &lang, true, false))).unwrap_or_else(|e| Err(panic_text(e)))
}

pub(crate) fn panic_text(e: Box<dyn std::any::Any + Send>) -> String {
    e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "it stopped".into())
}

fn status(sh: &Shared, state: &str, message: &str, info: Option<&AsrInfo>) {
    *lock(&sh.state) = state.to_string();
    let mut v = json!({"state": state, "message": message});
    if let Some(i) = info {
        v["device"] = json!(i.device);
        v["where"] = json!(i.place);
        v["gpu"] = json!(i.gpu);
        v["model"] = json!(i.label);
        if let Some(t) = i.test {
            v["test"] = json!(t);
        }
    }
    if !message.is_empty() {
        sh.log(message);
    }
    sh.send(SpeechEvent::Status(v));
}

fn load_model(sh: &Arc<Shared>) {
    let Some(loader) = lock(&sh.loader).clone() else { return };
    let cfg = lock(&sh.cfg).clone();
    if !loader.available() {
        // (the old engine sent the operator to a download; this app has none: the model's file comes with the app)
        let msg = format!("{LABEL} is not in this copy of the app (its file is missing). Install the app again, or choose Soniox in Settings → Listening.");
        status(sh, "no-model", &msg, None);
        lock(&sh.st).ready = Some(Err(msg));
        return;
    }
    status(sh, "loading", &format!("Loading {LABEL}… (a few seconds)"), None);
    let log: Logger = {
        let emit = sh.emit.clone();
        Arc::new(move |s: &str| emit(SpeechEvent::Log(s.to_string())))
    };
    let cpu = sh.force_cpu.load(Ordering::Relaxed);
    let made = catch_unwind(AssertUnwindSafe(|| match loader.load(if cpu { Device::Cpu } else { cfg.device }, cfg.threads, log.clone()) {
        Err(e) if !cpu => {
            // (the graphics card could not be used: the processor, from now on)
            log(&format!("The graphics card could not be used ({e}); loading the model on the processor."));
            sh.force_cpu.store(true, Ordering::Relaxed);
            loader.load(Device::Cpu, cfg.threads, log.clone())
        }
        r => r,
    }))
    .unwrap_or_else(|e| Err(panic_text(e)));
    match made {
        Ok(mut m) => {
            let (phrases, sung) = {
                let st = lock(&sh.st);
                (st.phrases.clone(), st.sung)
            };
            m.set_decoding(1, &phrases, *lock(&sh.boost));
            m.set_sung(sung);
            let info = m.info();
            let msg = format!("Ready — {} running on the {}.", info.label, info.place);
            *lock(&sh.info) = Some(info.clone());
            *lock(&sh.model) = Some(m);
            sh.loaded.store(true, Ordering::Relaxed);
            status(sh, "ready", &msg, Some(&info));
            let mut st = lock(&sh.st);
            st.ready = Some(Ok(info.place));
            st.load_note = Some(Ok(()));
        }
        Err(e) => {
            let msg = format!("Could not load the speech model: {e}");
            status(sh, "error", &msg, None);
            let mut st = lock(&sh.st);
            st.ready = Some(Err(msg.clone()));
            st.load_note = Some(Err(msg));
        }
    }
}

fn spawn_worker(sh: &Arc<Shared>) -> Result<JoinHandle<()>, String> {
    let sh = sh.clone();
    std::thread::Builder::new().name("asr".into()).spawn(move || worker(sh)).map_err(|e| e.to_string())
}

/// Turns the waiting sentences into text, one at a time, for as long as the pipeline runs. Nothing that goes wrong with
/// one sentence may stop it.
fn worker(sh: Arc<Shared>) {
    loop {
        match catch_unwind(AssertUnwindSafe(|| work(&sh))) {
            Ok(()) => return,
            Err(e) => {
                sh.log(&format!("The transcribing thread had a problem ({}); it goes on.", panic_text(e)));
                let mut st = lock(&sh.st);
                st.busy = false;
                st.busy_since = None;
            }
        }
    }
}

fn work(sh: &Arc<Shared>) {
    let mut errors_in_row = 0;
    loop {
        // the model to load (at the start, a retry, the fallback from a live service)
        let load = std::mem::take(&mut lock(&sh.st).load_req);
        if load {
            load_model(sh);
        }
        {
            let st = lock(&sh.st);
            let (st, _) = sh.cv.wait_timeout_while(st, Duration::from_millis(200), |s| !s.stop && !s.load_req && s.finals.is_empty() && s.partial.is_none()).unwrap_or_else(|e| e.into_inner());
            if st.stop {
                return;
            }
        }
        loop {
            let have_model = lock(&sh.model).is_some();
            let (job, is_final, backlog) = {
                let mut st = lock(&sh.st);
                if st.stop {
                    return;
                }
                if !have_model {
                    // No model at the moment (it is loading, or being changed): the sentences wait for it, 40 s at most.
                    while st.finals.front().is_some_and(|j| j.queued.elapsed() > Duration::from_secs(40)) {
                        st.finals.pop_front();
                    }
                    st.partial = None;
                    let waiting = !st.finals.is_empty() && !st.load_req;
                    drop(st);
                    if waiting {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    break;
                }
                let (job, f) = if let Some(j) = st.finals.pop_front() {
                    (j, true)
                } else if let Some(j) = st.partial.take() {
                    (j, false)
                } else {
                    break;
                };
                let backlog = st.finals.len();
                if !f && (st.done_ids.contains(&job.sid) || backlog > 0) {
                    continue;
                }
                st.busy = true;
                st.busy_since = Some(Instant::now());
                st.busy_len = job.audio.len() as f64 / RATE as f64;
                (job, f, backlog)
            };
            let dur = job.audio.len() as f64 / RATE as f64;
            let late = is_final && job.no_model && job.queued.elapsed() > Duration::from_secs(3); // it waited for a model to load
            let (phrases, sung) = (job.phrases.clone(), job.sung);
            let lang = lock(&sh.language).clone();
            let both = sh.interp.load(Ordering::Relaxed);
            let res = {
                let mut m = lock(&sh.model);
                match m.as_mut() {
                    Some(model) => {
                        let r = catch_unwind(AssertUnwindSafe(|| {
                            model.set_decoding(1, &phrases, *lock(&sh.boost));
                            model.set_sung(sung);
                            let r = transcribe(model.as_mut(), &job.audio, &lang, is_final, both);
                            (r, *model.speed_mut())
                        }));
                        Some(match r {
                            Ok((r, speed)) => {
                                sh.speed.store(speed.to_bits(), Ordering::Relaxed);
                                r
                            }
                            Err(e) => Err(panic_text(e)),
                        })
                    }
                    None => None,
                }
            };
            {
                let mut st = lock(&sh.st);
                st.busy = false;
                st.busy_since = None;
            }
            let h = match res {
                None => {
                    if is_final {
                        lock(&sh.st).finals.push_front(job); // the model was changed while this sentence waited its turn
                    }
                    continue;
                }
                Some(Err(e)) => {
                    errors_in_row += 1;
                    sh.log(&format!("Could not transcribe a sentence: {e}"));
                    if errors_in_row >= 3 {
                        errors_in_row = 0;
                        recover(sh, &e);
                    }
                    continue;
                }
                Some(Ok(h)) => h,
            };
            errors_in_row = 0;
            if is_final {
                {
                    let mut st = lock(&sh.st);
                    st.done_ids.insert(job.sid);
                    if st.done_ids.len() > 500 {
                        let keep: BTreeSet<u64> = st.done_ids.iter().rev().take(200).copied().collect();
                        st.done_ids = keep;
                    }
                }
                if !h.text.is_empty() {
                    note_language(sh, &h.text, h.score);
                    let mut ev = json!({"text": h.text, "final": true, "lang": h.lang, "seg": job.sid, "start": py_round(job.started, 2),
                                        "dur": py_round(dur, 2), "ms": (h.took * 1000.0) as i64, "score": py_round(h.score, 3), "billed": 0,
                                        "provider": "local"});
                    if late {
                        ev["late"] = json!(true); // heard a while ago: for the transcript, not for the screen
                    }
                    sh.send(SpeechEvent::Transcript(ev));
                }
                let mut st = lock(&sh.st);
                if backlog >= 4 && !st.behind_warned {
                    st.behind_warned = true;
                    drop(st);
                    sh.send(SpeechEvent::Warn(format!("The speech model is {backlog} sentences behind — this PC is struggling to keep up.")));
                } else if backlog == 0 {
                    st.behind_warned = false;
                }
            } else if !h.text.is_empty() {
                sh.send(SpeechEvent::Transcript(json!({"text": h.text, "final": false, "lang": h.lang, "seg": job.sid})));
            }
        }
    }
}

/// Notices an interpreter: of the last ten sentences, the language changed three times or more (a sentence holding both
/// counts double). It is over when ten sentences in a row were in one language. (Not a sentence the model is unsure of: over
/// music and noise it writes bits of English, and four times on 24 Dec 2026 that was taken for an interpreter, each sentence
/// then taking four times as long.)
fn note_language(sh: &Shared, text: &str, sure: f64) {
    if text.chars().count() < 8 || sure < -0.5 {
        return;
    }
    let mut st = lock(&sh.st);
    let k = if two_languages(text) { "both" } else if latin_share(text) > 0.5 { "en" } else { "ar" };
    st.said_in.push(k);
    let n = st.said_in.len();
    if n > 10 {
        st.said_in.drain(..n - 10);
    }
    let h = &st.said_in;
    let changes = h.windows(2).filter(|w| w[0] != w[1]).count() + h.iter().filter(|&&x| x == "both").count();
    let interp = sh.interp.load(Ordering::Relaxed);
    let on = if !interp { changes >= 3 } else { !(h.len() >= 10 && changes == 0) };
    if on != interp {
        sh.interp.store(on, Ordering::Relaxed);
        drop(st);
        sh.log(if on {
            "English and Arabic by turns: an interpreter is at work. Sentences are now cut at shorter pauses and asked for in both languages."
        } else {
            "One language again: sentences are cut as usual."
        });
    }
}

/// The model failed three sentences in a row: it is loaded again, on the processor if it was on the graphics card (a
/// card that fails once in a service tends to fail again).
fn recover(sh: &Arc<Shared>, err: &str) {
    let was_gpu = lock(&sh.info).as_ref().is_some_and(|i| i.device == "gpu");
    if was_gpu {
        sh.force_cpu.store(true, Ordering::Relaxed);
    }
    sh.send(SpeechEvent::Warn(format!("The speech model had a problem ({err}). Starting it again{}", if was_gpu { " on the processor." } else { "." })));
    *lock(&sh.model) = None;
    *lock(&sh.info) = None;
    sh.loaded.store(false, Ordering::Relaxed);
    lock(&sh.st).ready = None;
    load_model(sh);
}

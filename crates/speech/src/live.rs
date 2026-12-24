//! The seam for a service that is sent the sound as it is heard (the old `live.py`): Soniox (`soniox.rs`) plugs in here
//! ([`LiveFactory`] makes one, [`LiveService`] is one running). The engine feeds it the frames and the voice detector's
//! chance instead of cutting sentences itself, and switches to the model on this computer when it fails
//! (`engine::Engine`: load_live, live_ready, live_trouble, fall_back_to_local, switch_back). [`LiveText`] is the shared
//! part of live.py's `Live` class: the words as they come back, turned into the engine's partial and final events.
use std::sync::Arc;

use aca_speech_api::SpeechEvent;
use serde_json::json;

use crate::lock;
use crate::pipeline::Emit;
use crate::rules::{Heard, clean_text, latin_share};
use crate::{py_round, wall};

/// The services that are sent the sound as it is heard; anything else is the model on this computer. (Google, which
/// listened through Chrome, is not in the Rust app.)
pub const LIVE_NAMES: &[&str] = &["soniox"];

pub fn is_live(provider: &str) -> bool {
    LIVE_NAMES.contains(&provider)
}

/// The service could not be started. `permanent`: a lasting reason (no key, key refused, out of credit).
#[derive(Clone, Debug)]
pub struct LiveError {
    pub message: String,
    pub permanent: bool,
}

impl LiveError {
    pub fn new(message: impl Into<String>, permanent: bool) -> LiveError {
        LiveError { message: message.into(), permanent }
    }
}

/// What the service is started with.
#[derive(Clone, Debug, Default)]
pub struct LiveOptions {
    pub language: String,
    pub sensitivity: f64,
    pub pause: f64,
    /// the service's key (Settings)
    pub key: String,
    /// words to listen out for (hymn titles, the books of the Bible)
    pub keyterms: Vec<String>,
}

/// How a service talks to the engine (live.py's emit, log, ready, trouble).
#[derive(Clone)]
pub struct LiveContext {
    /// Transcripts (partial and final, `provider` = the service's name), Billed, Warn, Log
    pub emit: Emit,
    /// connected and listening: the status message
    pub ready: Arc<dyn Fn(String) + Send + Sync>,
    /// it keeps failing (message, permanent): the engine falls back to the model on this computer
    pub trouble: Arc<dyn Fn(String, bool) + Send + Sync>,
}

impl LiveContext {
    pub fn log(&self, s: &str) {
        (self.emit)(SpeechEvent::Log(s.to_string()));
    }
}

/// A running service. Its methods are called from the engine's thread (feed, tick, set_listening, configure) and from
/// spoken commands' threads (transcribe); it does its network work on threads of its own.
pub trait LiveService: Send + Sync {
    fn name(&self) -> String;
    fn label(&self) -> String;
    fn describe(&self) -> String {
        self.label()
    }
    fn speed(&self) -> Option<f64> {
        None
    }
    fn set_listening(&self, on: bool);
    /// A frame as it went on (16 kHz mono, after the gain), the voice detector's chance of a voice in it, the wall clock.
    fn feed(&self, frame: &[f32], prob: f64, now: f64);
    /// The frame's power as it came in (its pause in silence goes by the sound as it came in).
    fn set_level(&self, _power: f64) {}
    fn tick(&self, _now: f64) {}
    fn configure(&self, language: &str, sensitivity: f64, pause: f64, keyterms: &[String]);
    /// One short recording (a spoken command from the phone).
    fn transcribe(&self, audio: &[f32], mode: &str) -> Result<Heard, String>;
    fn close(&self);
}

/// Starts the services by name.
pub trait LiveFactory: Send + Sync {
    fn label(&self, name: &str) -> String;
    fn start(&self, name: &str, opts: LiveOptions, ctx: LiveContext) -> Result<Arc<dyn LiveService>, LiveError>;
}

struct Pending {
    pending: Option<String>,
    last_partial: String,
    last_partial_at: f64,
    seg: u64,
    seg_from: f64,
}

/// The words coming back from a service, as live.py's `Live` turned them into events: the newest partial at most five
/// times a second, finals numbered, cleaned (clean_text), in Arabic or English by their letters.
pub struct LiveText {
    name: String,
    emit: Emit,
    p: std::sync::Mutex<Pending>,
}

impl LiveText {
    pub fn new(name: &str, emit: Emit) -> LiveText {
        LiveText { name: name.into(), emit, p: std::sync::Mutex::new(Pending { pending: None, last_partial: String::new(), last_partial_at: 0.0, seg: 0, seg_from: wall() }) }
    }

    pub fn partial(&self, text: &str) {
        lock(&self.p).pending = Some(text.to_string());
        self.flush_partial(wall());
    }

    pub fn flush_partial(&self, now: f64) {
        let (text, seg) = {
            let mut p = lock(&self.p);
            if p.pending.is_none() || now - p.last_partial_at < 0.2 {
                return;
            }
            let text = clean_text(&p.pending.take().unwrap_or_default());
            if text == p.last_partial {
                return;
            }
            p.last_partial = text.clone();
            p.last_partial_at = now;
            (text, p.seg + 1)
        };
        if !text.is_empty() {
            let lang = if latin_share(&text) > 0.5 { "en" } else { "ar" };
            (self.emit)(SpeechEvent::Transcript(json!({"seg": seg, "text": text, "final": false, "lang": lang})));
        }
    }

    /// A finished sentence: `ms` how long the service took, `start` when it began (wall clock; None: after the last).
    pub fn final_(&self, text: &str, ms: Option<i64>, start: Option<f64>) {
        let text = clean_text(text);
        let now = wall();
        let (seg, start) = {
            let mut p = lock(&self.p);
            p.pending = None;
            p.last_partial.clear();
            if text.is_empty() {
                return;
            }
            p.seg += 1;
            let start = start.unwrap_or(p.seg_from);
            p.seg_from = now;
            (p.seg, start)
        };
        let lang = if latin_share(&text) > 0.5 { "en" } else { "ar" };
        (self.emit)(SpeechEvent::Transcript(json!({"seg": seg, "text": text, "final": true, "lang": lang, "start": py_round(start, 2),
            "dur": py_round((now - start).max(0.0), 2), "ms": ms, "score": 0.0, "billed": 0, "provider": self.name})));
    }

    pub fn tick(&self, now: f64) {
        self.flush_partial(now);
    }

    /// When what is being said now began (a stream opened again after a long silence: 2 s before the voice).
    pub fn set_seg_from(&self, t: f64) {
        lock(&self.p).seg_from = t;
    }
}

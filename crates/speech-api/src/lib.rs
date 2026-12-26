//! The speech engine as the rest of the app sees it: what the old app's `speech.js` (the `Speech` class that ran the
//! Python engine) gave `server.js`. `aca-speech` implements it; `aca-server` only knows this.
//!
//! Payloads are JSON values with the field names the old events had, because the web pages that stay (phone remote,
//! viewer, web display) and the files on disk use those names.
use serde_json::Value;
use std::path::Path;
use std::sync::mpsc::Receiver;

/// What the engine tells the app. Field names are the old ones.
#[derive(Debug, Clone)]
pub enum SpeechEvent {
    /// `status()` changed: `{ state, message, installed, listening, running, input, inputState, file, backlog, speed,
    /// recording, device, where, gpu, model, test }`. `state` is one of
    /// `stopped | starting | loading | ready | listening | error | no-model | not-installed`.
    Status(Value),
    /// `{ mics: [{name, default}], speakers: [{name, default}], loopback: bool, os }`
    Devices(Value),
    /// The sound level, ten times a second: `{ db, speech }` (speech: the voice detector's chance, 0 to 1).
    Level(Value),
    /// Twice a second while listening: `{ music, bpm }` (music 0 to 1).
    Music(Value),
    /// Words: `{ text, final, lang, seg }`, and for a finished sentence also
    /// `{ start, dur, ms, late?, rec?, at?, score? }` (rec/at: the recording's file and the seconds into it).
    Transcript(Value),
    /// Paid listening used: `{ seconds, provider }`.
    Billed(Value),
    /// A test recording being played: `{ state, t, dur, name }`, or `null` when it is over.
    File(Value),
    /// Something the operator should see.
    Warn(String),
    /// A line for the engine's log (Settings shows it).
    Log(String),
    /// A recording of the service started or ended: `{ file, on, began?, seconds? }`.
    Recording(Value),
}

/// The speech engine. Every method returns at once (work happens on the engine's own threads), except
/// `transcribe_once`.
pub trait SpeechEngine: Send + Sync {
    /// As the old `speech.status()`.
    fn status(&self) -> Value;
    /// `{ mics, speakers, loopback, os }` as last seen.
    fn devices(&self) -> Value;
    /// The last 400 lines of the engine's log.
    fn log(&self) -> Vec<String>;
    fn add_log(&self, line: &str);

    fn listening(&self) -> bool;
    fn set_listening(&self, on: bool);

    /// The engine's settings, merged into what it has: `{ language: "auto"|"ar"|"en", pause, maxLen, sensitivity,
    /// provider: "local"|"soniox", modelDir, keyterms: [..], record: "<folder>"|"", autoGain, boost }`.
    fn set_config(&self, patch: Value);
    fn config(&self) -> Value;

    /// `{ kind: "mic"|"loopback", name }` or `{ kind: "file", path, play, realtime, t }`.
    fn set_input(&self, spec: Value);
    fn input(&self) -> Value;
    /// A test recording: `play | pause | stop | seek` (t: seconds).
    fn file_control(&self, action: &str, t: Option<f64>);
    /// A piece of the sound of the phone that is the microphone (the input `{ kind: "phone" }`): 16 kHz mono, 16 bits.
    /// `late`: it came this many seconds later than it should have (a network that stood still); `lost`: so many samples
    /// before it never came.
    fn phone_sound(&self, _pcm: &[i16], _late: f64, _lost: usize) {}

    /// The lines likely to be said now: the songs' (used while singing is heard) and the verses' (always).
    fn set_phrases(&self, songs: Vec<String>, verses: Vec<String>);

    /// One short recording to text (a spoken command from the phone). Waits up to 25 seconds.
    fn transcribe_once(&self, file: &Path) -> Result<String, String>;

    fn refresh_devices(&self);
    /// The key of the paid service (Soniox); a change restarts listening with it.
    fn set_cloud_key(&self, key: &str);

    fn start(&self);
    fn stop(&self);
    fn restart(&self);

    /// A new stream of the engine's events (each subscriber gets every event from now on).
    fn subscribe(&self) -> Receiver<SpeechEvent>;
}

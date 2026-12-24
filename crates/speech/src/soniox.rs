//! Soniox real-time speech-to-text (stt-rt-v6) over their WebSocket API: the old `live.py` SonioxLive, with the `Cutter`
//! and the doze of its `Live` base class. The sound goes out as it is heard. The words come back as tokens: first as a
//! guess that may still change, then confirmed, and a confirmed word never changes. A sentence is closed where Soniox
//! hears the speaker finish (its endpoint detection: an "<end>" token), or at the pause the engine's own voice detector
//! finds (then Soniox is asked to confirm what it has: "<fin>"), whichever comes first. About $0.12 an hour; the whole
//! time a stream is open is charged, so it is open only while listening.
//!
//! Sync, no tokio: a thread of its own ("soniox-live") holds the WebSocket (tungstenite; TLS by rustls with ring). The
//! engine's thread only puts sound in a queue (`feed`) and sets flags: nothing it calls waits on the network. Events go
//! out with no lock held.
use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use aca_speech_api::SpeechEvent;
use serde_json::{Value, json};
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::HandshakeError;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Connector, Message, WebSocket};

use crate::live::{LiveContext, LiveError, LiveFactory, LiveOptions, LiveService, LiveText};
use crate::rules::{Heard, clean_text, latin_share};
use crate::{FRAME_S, RATE, lock, py_round, py_split, py_strip, wall};

pub const NAME: &str = "soniox";
pub const LABEL: &str = "Soniox (live)";
pub const URL: &str = "wss://stt-rt.soniox.com/transcribe-websocket";
pub const MODEL: &str = "stt-rt-v6";
const PRICE_PER_HOUR: f64 = 0.12;
/// frames per message: 96 ms
const CHUNK: usize = 3;
/// one second of the sound as it is sent (16-bit)
const BYTES_S: usize = 2 * RATE;
/// Soniox ends a stream at 300 minutes: a new one before that
const MAX_STREAM: f64 = 280.0 * 60.0;
/// everyday words: a hint adds nothing
const COMMON: [&str; 6] = ["العدد", "الخروج", "الأمثال", "الجامعة", "القضاة", "الرؤيا"];
pub const NO_KEY: &str = "No API key for Soniox yet. Add it in Settings → Listening → Speech recognition.";
pub const KEY_REFUSED: &str = "Soniox did not accept the API key. Check it in Settings → Listening → Speech recognition.";
pub const NO_CREDIT: &str = "The Soniox account is out of credit (or its monthly budget is used up). Add funds at console.soniox.com, \
                             or switch to another option in Settings → Listening.";
/// As Python's json.dumps wrote them (the bytes the old engine sent).
const FINALIZE: &str = r#"{"type": "finalize"}"#;
const KEEPALIVE: &str = r#"{"type": "keepalive"}"#;

/// A paid stream in silence (29 Nov: Soniox was paid for 4 minutes of silence before anyone spoke). With no voice and
/// next to no sound for this long while listening, the stream is closed, so nothing is charged. The last 2 s of sound
/// are kept meanwhile; when a voice or sound comes back (talking, singing, music), the stream opens again and those 2 s
/// go first, so the first words are not lost (connecting takes about a second).
pub const DOZE_AFTER: f64 = 120.0;
/// a frame's power above about -40 dB: a voice, singing, music
const LOUD: f64 = 1e-4;

fn permanent_message(kind: &str) -> Option<&'static str> {
    match kind {
        "unauthenticated" | "permission_denied" | "temp_api_key_session_expired" => Some(KEY_REFUSED),
        "organization_balance_exhausted" | "organization_monthly_budget_exhausted" | "project_monthly_budget_exhausted" => Some(NO_CREDIT),
        _ => None,
    }
}

// ------------------------------------------------------------------------------------------- small pieces
/// The sound as Soniox takes it: 16-bit little-endian, clipped (live.py's pcm16).
pub fn pcm16(audio: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(audio.len() * 2);
    put_pcm16(&mut out, audio);
    out
}

fn put_pcm16(out: &mut Vec<u8>, audio: &[f32]) {
    for &x in audio {
        out.extend_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
}

fn pcm16_frames<'a>(frames: impl IntoIterator<Item = &'a Vec<f32>>) -> Vec<u8> {
    let mut out = Vec::new();
    for f in frames {
        put_pcm16(&mut out, f);
    }
    out
}

/// Python's `json.dumps(v)`: ", " and ": " between items, everything outside printable ASCII as \u escapes (non-BMP as
/// two), keys in their order. The settings go out as the old engine sent them, byte for byte.
pub fn py_dumps(v: &Value) -> String {
    let mut s = String::new();
    dump(v, &mut s);
    s
}

fn dump(v: &Value, s: &mut String) {
    match v {
        Value::Null => s.push_str("null"),
        Value::Bool(b) => s.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => s.push_str(&i.to_string()),
            (_, Some(u), _) => s.push_str(&u.to_string()),
            (_, _, Some(f)) if f.fract() == 0.0 && f.abs() < 1e16 => s.push_str(&format!("{f:.1}")),
            _ => s.push_str(&n.to_string()),
        },
        Value::String(t) => dump_str(t, s),
        Value::Array(a) => {
            s.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    s.push_str(", ");
                }
                dump(x, s);
            }
            s.push(']');
        }
        Value::Object(o) => {
            s.push('{');
            for (i, (k, x)) in o.iter().enumerate() {
                if i > 0 {
                    s.push_str(", ");
                }
                dump_str(k, s);
                s.push_str(": ");
                dump(x, s);
            }
            s.push('}');
        }
    }
}

fn dump_str(t: &str, s: &mut String) {
    s.push('"');
    for c in t.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            '\u{8}' => s.push_str("\\b"),
            '\u{c}' => s.push_str("\\f"),
            ' '..='~' => s.push(c),
            _ => {
                let mut b = [0u16; 2];
                for u in c.encode_utf16(&mut b) {
                    s.push_str(&format!("\\u{u:04x}"));
                }
            }
        }
    }
    s.push('"');
}

/// Python's truth of a JSON value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Python's `str(x)` of a JSON value (None for a missing one).
fn py_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => (if *b { "True" } else { "False" }).into(),
        Some(v) => v.to_string(),
    }
}

/// The names Soniox should expect and spell our way: the books of the Bible (and «مزمور»), then the titles of the
/// hymns in the playlists. Short terms only; a long list is fine.
pub fn pick_terms(terms: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in terms {
        let t = py_split(t).join(" ");
        if t.is_empty() || COMMON.contains(&t.as_str()) || t.chars().count() > 40 || out.contains(&t) {
            continue;
        }
        let psalms = t == "المزامير";
        out.push(t);
        if psalms && !out.iter().any(|x| x == "مزمور") {
            out.push("مزمور".into());
        }
    }
    out.truncate(300);
    out
}

// ------------------------------------------------------------------------------------------- where to close a sentence
/// Says when to close off what has been said so far: at a pause once min_len seconds have been said; after soft_after
/// seconds a short dip between two words will do; after max_len seconds it closes anyway.
#[derive(Clone, Debug)]
pub struct Cutter {
    min_f: i64,
    soft_f: i64,
    max_f: i64,
    soft_pause_f: i64,
    pause_f: i64,
    cont_p: f64,
    /// frames since the first speech after the last cut
    age: i64,
    speech: i64,
    silence: i64,
}

impl Default for Cutter {
    fn default() -> Self {
        Cutter::new(4.0, 0.3, 15.0, 0.15, 18.0, 0.5)
    }
}

impl Cutter {
    pub fn new(min_len: f64, pause: f64, soft_after: f64, soft_pause: f64, max_len: f64, sensitivity: f64) -> Cutter {
        let mut c = Cutter {
            min_f: (min_len / FRAME_S) as i64,
            soft_f: (soft_after / FRAME_S) as i64,
            max_f: (max_len / FRAME_S) as i64,
            soft_pause_f: 2.max((soft_pause / FRAME_S).round_ties_even() as i64),
            pause_f: 3.max((pause / FRAME_S).round_ties_even() as i64),
            cont_p: 0.0,
            age: 0,
            speech: 0,
            silence: 0,
        };
        c.configure(Some(sensitivity), None, None);
        c
    }

    pub fn configure(&mut self, sensitivity: Option<f64>, pause: Option<f64>, min_len: Option<f64>) {
        if let Some(s) = sensitivity {
            let s = s.clamp(0.1, 0.9);
            self.cont_p = 0.15f64.max((1.0 - s) - 0.15); // as asr.Segmenter: speech goes on while above this
        }
        if let Some(p) = pause {
            self.pause_f = 3.max((p / FRAME_S).round_ties_even() as i64);
        }
        if let Some(m) = min_len {
            self.min_f = (m / FRAME_S) as i64;
        }
    }

    pub fn reset(&mut self) {
        self.age = 0;
        self.speech = 0;
        self.silence = 0;
    }

    pub fn feed(&mut self, prob: f64) -> bool {
        let talking = prob >= self.cont_p;
        if self.speech == 0 && !talking {
            return false; // nothing said since the last cut: nothing to close
        }
        self.age += 1;
        if talking {
            self.speech += 1;
            self.silence = 0;
        } else {
            self.silence += 1;
        }
        if self.speech < 8 {
            // under 0.25 s of speech: a cough or a click
            if self.silence >= self.pause_f {
                self.reset(); // (and the time since doesn't count)
            }
            return false;
        }
        if (self.age >= self.min_f && self.silence >= self.pause_f)
            || (self.age >= self.soft_f && self.silence >= self.soft_pause_f)
            || self.age >= self.max_f
        {
            self.reset();
            return true;
        }
        false
    }

    /// Something was said, and then a pause long enough to end a sentence (however short the sentence is).
    pub fn paused(&self) -> bool {
        self.speech >= 8 && self.silence >= self.pause_f
    }
}

// ------------------------------------------------------------------------------------------- settings and the factory
/// Where and how Soniox is reached (the old code's environment variables and class constants).
#[derive(Clone, Debug)]
pub struct SonioxSettings {
    /// the service's address (`VF_SONIOX_URL`: a stand-in server on this PC, for the drills)
    pub url: String,
    /// Soniox's own sentence ends (`VF_SONIOX_ENDPOINTS=0` turns them off)
    pub endpoints: bool,
    /// no voice or sound for this long while listening: the stream is closed until there is (s)
    pub doze_after: f64,
    /// connecting may take this long (s; websockets' open_timeout)
    pub open_timeout: f64,
    /// a ping this often, and the connection is given up when its answer takes longer than ping_timeout (s; the
    /// keepalive of the old engine's websockets library)
    pub ping_interval: f64,
    pub ping_timeout: f64,
}

impl Default for SonioxSettings {
    fn default() -> Self {
        SonioxSettings { url: URL.into(), endpoints: true, doze_after: DOZE_AFTER, open_timeout: 15.0, ping_interval: 20.0, ping_timeout: 20.0 }
    }
}

impl SonioxSettings {
    /// The real service, unless `VF_SONIOX_URL` / `VF_SONIOX_ENDPOINTS` say otherwise.
    pub fn from_env() -> SonioxSettings {
        let mut s = SonioxSettings::default();
        if let Ok(u) = std::env::var("VF_SONIOX_URL") {
            if !u.is_empty() {
                s.url = u;
            }
        }
        if let Ok(e) = std::env::var("VF_SONIOX_ENDPOINTS") {
            s.endpoints = e != "0";
        }
        s
    }
}

/// Starts Soniox for the engine (`Parts::live`). `settings`: None reads them from the environment at each start.
#[derive(Default)]
pub struct SonioxFactory {
    pub settings: Option<SonioxSettings>,
}

impl SonioxFactory {
    pub fn new(settings: SonioxSettings) -> SonioxFactory {
        SonioxFactory { settings: Some(settings) }
    }
}

impl LiveFactory for SonioxFactory {
    fn label(&self, name: &str) -> String {
        if name == NAME { LABEL.into() } else { name.into() }
    }
    fn start(&self, name: &str, opts: LiveOptions, ctx: LiveContext) -> Result<Arc<dyn LiveService>, LiveError> {
        if name != NAME {
            return Err(LiveError::new(format!("The speech service “{name}” is not in this version."), true));
        }
        let set = self.settings.clone().unwrap_or_else(SonioxSettings::from_env);
        Ok(SonioxLive::start(opts, ctx, set)?)
    }
}

// ------------------------------------------------------------------------------------------- the service
enum Out {
    Audio(Vec<u8>),
    Cut,
}

/// Why a stream ended: `Permanent` (a wrong key, no credit, settings refused: live.py's _Permanent), or `Failed` with
/// what went wrong ("Kind: message", as the old code logged an exception).
#[derive(Debug, PartialEq)]
enum Stop {
    Permanent(String),
    Failed(String),
}

impl Stop {
    fn text(self) -> String {
        match self {
            Stop::Permanent(s) | Stop::Failed(s) => s,
        }
    }
}

/// What a step decided, done once the lock is let go (events, the log, the engine's status).
#[derive(Debug, PartialEq)]
enum Act {
    Final { text: String, ms: Option<i64>, start: Option<f64> },
    Partial(String),
    Log(String),
    Ready(String),
    SegFrom(f64),
}

struct St {
    language: String,
    terms: Vec<String>,
    use_terms: bool,
    strict: bool,
    cutter: Cutter,
    frames: Vec<Vec<f32>>,
    /// sound and "cut here" marks, in order
    out: VecDeque<Out>,
    woken: bool,
    listening: bool,
    closed: bool,
    /// why it gave up (a wrong key, no credit); tried again at the next listen
    stopped: String,
    /// the language or the hints changed: a new stream
    reconnect: bool,
    /// the thread that holds the stream is there
    running: bool,
    unbilled: f64,
    last_sent: f64,
    fails: i32,
    // the sentence being said: its confirmed words so far, and when its first and last confirmed words were said
    words: Vec<String>,
    first_ms: Option<f64>,
    last_ms: f64,
    // this stream: the clock time of its first sound, how much sound has gone out, and the sound not confirmed yet
    t0: f64,
    sent_ms: f64,
    kept: VecDeque<(f64, Vec<u8>)>,
    /// an answer to "confirm what you have" is awaited since; when it was last asked
    asked_at: f64,
    last_ask: f64,
    /// the words of the sentence that may still change
    guess: String,
    finished: bool,
    // the doze
    dozing: bool,
    alive_at: f64,
    /// about 2 s of frames (32 ms each)
    pre: VecDeque<Vec<f32>>,
    /// the last frames: voice or sound in each?
    lively: VecDeque<bool>,
    /// the engine's: the frame's power before the microphone was evened out
    level: Option<f64>,
}

impl St {
    fn new(o: &LiveOptions) -> St {
        St {
            language: o.language.clone(),
            terms: pick_terms(&o.keyterms),
            use_terms: true,
            strict: true,
            // the engine's own cut: at a pause once 4 s have been said; after 12 s a short dip will do; at 20 s anyway
            cutter: Cutter::new(4.0, o.pause, 12.0, 0.15, 20.0, o.sensitivity),
            frames: vec![],
            out: VecDeque::new(),
            woken: false,
            listening: false,
            closed: false,
            stopped: String::new(),
            reconnect: false,
            running: false,
            unbilled: 0.0,
            last_sent: 0.0,
            fails: 0,
            words: vec![],
            first_ms: None,
            last_ms: 0.0,
            t0: 0.0,
            sent_ms: 0.0,
            kept: VecDeque::new(),
            asked_at: 0.0,
            last_ask: 0.0,
            guess: String::new(),
            finished: false,
            dozing: false,
            alive_at: wall(),
            pre: VecDeque::new(),
            lively: VecDeque::new(),
            level: None,
        }
    }

    fn doze_reset(&mut self) {
        self.dozing = false;
        self.alive_at = wall();
        self.pre.clear();
        self.lively.clear();
    }
}

struct Inner {
    st: Mutex<St>,
    cv: Condvar,
    text: LiveText,
    ctx: LiveContext,
    set: SonioxSettings,
    key: String,
    ready_msg: String,
}

/// Soniox, running: a [`LiveService`] for the engine.
pub struct SonioxLive {
    inner: Arc<Inner>,
}

impl SonioxLive {
    /// Starts the thread that connects (and checks the key: a wrong key or an empty balance is answered at once).
    pub fn start(opts: LiveOptions, ctx: LiveContext, set: SonioxSettings) -> Result<Arc<SonioxLive>, LiveError> {
        let inner = Arc::new(Inner::new(opts, ctx, set)?);
        lock(&inner.st).running = true;
        if let Err(e) = Inner::spawn(&inner) {
            lock(&inner.st).running = false;
            return Err(LiveError::new(format!("Could not start {LABEL}: {e}"), false));
        }
        Ok(Arc::new(SonioxLive { inner }))
    }

    /// The stream is closed for a long silence.
    pub fn dozing(&self) -> bool {
        lock(&self.inner.st).dozing
    }
}

impl LiveService for SonioxLive {
    fn name(&self) -> String {
        NAME.into()
    }
    fn label(&self) -> String {
        LABEL.into()
    }
    fn describe(&self) -> String {
        LABEL.into()
    }

    fn set_listening(&self, on: bool) {
        let i = &self.inner;
        let mut acts = vec![];
        let mut spawn = false;
        {
            let mut st = lock(&i.st);
            if on == st.listening {
                return;
            }
            st.listening = on;
            st.cutter.reset();
            st.doze_reset();
            if !st.frames.is_empty() && !on {
                // the last few hundredths of a second
                let f = std::mem::take(&mut st.frames);
                st.out.push_back(Out::Audio(pcm16_frames(&f)));
            }
            st.frames.clear();
            if on {
                st.out.clear();
                acts.push(Act::SegFrom(wall()));
                if !st.stopped.is_empty() && !st.closed {
                    // it gave up earlier (a wrong key, no credit): try again
                    st.stopped.clear();
                    if !st.running {
                        st.running = true;
                        spawn = true;
                    }
                }
            }
            i.wake(&mut st);
        }
        i.perform(acts);
        if spawn && let Err(e) = Inner::spawn(i) {
            lock(&i.st).running = false;
            i.ctx.log(&format!("Soniox: could not start its thread: {e}"));
        }
    }

    fn feed(&self, frame: &[f32], prob: f64, now: f64) {
        self.inner.feed(frame, prob, now);
    }

    fn set_level(&self, power: f64) {
        lock(&self.inner.st).level = Some(power);
    }

    fn tick(&self, now: f64) {
        self.inner.text.tick(now);
    }

    fn configure(&self, language: &str, sensitivity: f64, pause: f64, keyterms: &[String]) {
        let mut st = lock(&self.inner.st);
        let mut changed = !language.is_empty() && language != st.language;
        if !language.is_empty() {
            st.language = language.to_string();
        }
        st.cutter.configure(Some(sensitivity), Some(pause), None);
        let terms = pick_terms(keyterms);
        if terms != st.terms {
            st.terms = terms;
            changed = true;
        }
        if changed {
            st.reconnect = true; // the language and the hints are fixed per stream: a new one
        }
    }

    fn transcribe(&self, audio: &[f32], mode: &str) -> Result<Heard, String> {
        self.inner.transcribe(audio, mode)
    }

    fn close(&self) {
        let mut st = lock(&self.inner.st);
        st.closed = true;
        st.listening = false;
        self.inner.wake(&mut st);
    }
}

impl Inner {
    fn new(opts: LiveOptions, ctx: LiveContext, set: SonioxSettings) -> Result<Inner, LiveError> {
        if opts.key.is_empty() {
            return Err(LiveError::new(NO_KEY, true));
        }
        let ready_msg =
            format!("Ready — speech recognized by Soniox (cloud, about ${PRICE_PER_HOUR:.2} an hour while listening; words appear as they are spoken).");
        Ok(Inner { st: Mutex::new(St::new(&opts)), cv: Condvar::new(), text: LiveText::new(NAME, ctx.emit.clone()), ctx, set, key: opts.key, ready_msg })
    }

    fn spawn(me: &Arc<Inner>) -> std::io::Result<()> {
        let i = me.clone();
        std::thread::Builder::new().name("soniox-live".into()).spawn(move || i.run()).map(|_| ())
    }

    fn wake(&self, st: &mut St) {
        st.woken = true;
        self.cv.notify_all();
    }

    fn wait<'a>(&self, g: MutexGuard<'a, St>, d: Duration) -> MutexGuard<'a, St> {
        match self.cv.wait_timeout(g, d) {
            Ok((g, _)) => g,
            Err(e) => e.into_inner().0,
        }
    }

    fn perform(&self, acts: Vec<Act>) {
        for a in acts {
            match a {
                Act::Final { text, ms, start } => self.text.final_(&text, ms, start),
                Act::Partial(t) => self.text.partial(&t),
                Act::Log(s) => self.ctx.log(&s),
                Act::Ready(m) => (self.ctx.ready)(m),
                Act::SegFrom(t) => self.text.set_seg_from(t),
            }
        }
    }

    fn config(&self, st: &St, endpoints: Option<bool>) -> Value {
        let one = st.language == "ar" || st.language == "en";
        let mut c = json!({"model": MODEL, "audio_format": "pcm_s16le", "sample_rate": RATE, "num_channels": 1,
            "language_hints": if one { json!([st.language]) } else { json!(["ar", "en"]) }, "enable_language_identification": true,
            "enable_endpoint_detection": endpoints.unwrap_or(self.set.endpoints), "client_reference_id": "arabic-church-assistant"});
        if st.strict {
            c["language_hints_strict"] = json!(true); // Arabic and English only: no stray words in another alphabet
        }
        if st.use_terms && !st.terms.is_empty() {
            c["context"] = json!({"general": [{"key": "domain", "value": "Arabic church service"},
                                              {"key": "topic", "value": "sermon, Bible readings with book, chapter and verse, hymns"}],
                                  "terms": st.terms});
        }
        c
    }

    // ---- from the engine
    fn feed(&self, frame: &[f32], prob: f64, now: f64) {
        let mut acts = vec![];
        {
            let mut st = lock(&self.st);
            if !st.listening || self.doze_feed(&mut st, frame, prob, now, &mut acts) {
                drop(st);
                self.perform(acts);
                return;
            }
            st.frames.push(frame.to_vec());
            let cut = st.cutter.feed(prob);
            if st.frames.len() >= CHUNK || cut {
                let f = std::mem::take(&mut st.frames);
                st.out.push_back(Out::Audio(pcm16_frames(&f)));
            }
            if cut {
                st.out.push_back(Out::Cut);
            }
            while st.out.len() > 400 {
                st.out.pop_front(); // about 40 s piled up while the connection is down: keep the newest
            }
        }
        self.perform(acts);
    }

    /// Every frame heard while listening. -> true while the stream is closed for the silence (the frame is kept aside,
    /// not sent).
    fn doze_feed(&self, st: &mut St, frame: &[f32], prob: f64, now: f64, acts: &mut Vec<Act>) -> bool {
        let level = st.level.unwrap_or_else(|| frame.iter().map(|&x| x as f64 * x as f64).sum::<f64>() / frame.len() as f64);
        let alive = prob >= 0.5 || level >= LOUD;
        st.lively.push_back(alive);
        if st.lively.len() > 10 {
            st.lively.pop_front();
        }
        if alive {
            st.alive_at = now;
        }
        if st.dozing {
            st.pre.push_back(frame.to_vec());
            if st.pre.len() > 64 {
                st.pre.pop_front();
            }
            if st.lively.iter().filter(|&&a| a).count() >= 3 {
                // a tenth of a second of voice or sound in the last third
                st.dozing = false;
                st.out.clear();
                let pre = std::mem::take(&mut st.pre);
                st.out.push_back(Out::Audio(pcm16_frames(&pre)));
                st.frames.clear();
                st.cutter.reset();
                acts.push(Act::SegFrom(now - 2.0));
                acts.push(Act::Log(format!("{LABEL}: a voice or sound again: the stream opens again.")));
                acts.push(Act::Ready(self.ready_msg.clone()));
                self.wake(st);
                // (this frame went out with those 2 s: the old code sent it a second time)
            }
            return true;
        }
        if now - st.alive_at > self.set.doze_after {
            st.dozing = true;
            let mins = (self.set.doze_after / 60.0).round_ties_even() as i64;
            acts.push(Act::Log(format!(
                "{LABEL}: no voice or sound for {mins} minutes: the stream is closed until there is (nothing is charged meanwhile)."
            )));
            acts.push(Act::Ready(format!(
                "Paused — no voice for {mins} minutes, so Soniox is not charging. It starts again by itself when someone speaks."
            )));
            self.wake(st);
        }
        false
    }

    // ---- the stream
    fn run(self: Arc<Self>) {
        let mut checked = false;
        loop {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.turn(&mut checked))) {
                Ok(true) => {}
                Ok(false) => return,
                Err(p) => {
                    // (a bug: it is taken as a failed stream, and tried again)
                    let why = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_default();
                    if !lock(&self.st).closed {
                        self.failed(&format!("panic: {why}"));
                    }
                }
            }
        }
    }

    /// One turn of live.py's `_run` loop. -> false when it is over (closed, or given up).
    fn turn(&self, checked: &mut bool) -> bool {
        {
            let mut st = lock(&self.st);
            if st.closed || !st.stopped.is_empty() {
                st.running = false;
                return false;
            }
            if *checked && (!st.listening || st.dozing) {
                // (dozing: a long silence, the stream closed)
                if !st.woken {
                    st = self.wait(st, Duration::from_millis(500));
                }
                st.woken = false;
                return true;
            }
            st.reconnect = false; // the settings sent below are the newest
        }
        let mut conn = None;
        let r = self.session(&mut conn, checked);
        if let Some(c) = conn.take() {
            c.close();
        }
        match r {
            Ok(()) => {}
            Err(Stop::Permanent(m)) => self.stop(m),
            Err(Stop::Failed(why)) => {
                if !lock(&self.st).closed {
                    self.failed(&why);
                }
            }
        }
        self.requeue();
        self.bill(true);
        true
    }

    fn session(&self, conn: &mut Option<Conn>, checked: &mut bool) -> Result<(), Stop> {
        let config = py_dumps(&self.config(&lock(&self.st), None));
        let ws = conn.insert(Conn::open(&self.set, &self.key)?);
        ws.text(&config)?;
        {
            let mut st = lock(&self.st);
            st.finished = false;
            st.t0 = 0.0;
            st.sent_ms = 0.0;
            st.asked_at = 0.0;
            st.kept.clear();
        }
        // a wrong key, an empty balance or refused settings are answered within about a second
        self.receive(ws, if *checked { 0.05 } else { 1.2 })?;
        if !*checked {
            *checked = true;
            (self.ctx.ready)(self.ready_msg.clone());
            let hints = {
                let st = lock(&self.st);
                if st.use_terms && !st.terms.is_empty() { format!("{} names as hints", st.terms.len()) } else { "no name hints".into() }
            };
            self.ctx.log(&format!("Soniox: connected ({MODEL}, {hints})."));
        }
        let (listening, closed) = {
            let st = lock(&self.st);
            (st.listening, st.closed)
        };
        if listening {
            self.stream(ws)
        } else if !closed {
            ws.text("") // nothing to hear yet: the stream is ended (an open stream is charged)
        } else {
            Ok(())
        }
    }

    /// The stream ended early: the sound whose words were not confirmed yet goes again, first, on the next stream (the
    /// words already confirmed for the sentence being said are kept, so it carries on where it was).
    fn requeue(&self) {
        let line = {
            let mut st = lock(&self.st);
            let mut sound: Vec<u8> = st.kept.drain(..).flat_map(|(_, d)| d).collect();
            if sound.is_empty() || !st.listening || st.closed || !st.stopped.is_empty() {
                return;
            }
            if sound.len() > 60 * BYTES_S {
                sound.drain(..sound.len() - 60 * BYTES_S);
            }
            let secs = sound.len() as f64 / BYTES_S as f64;
            st.out.push_front(Out::Audio(sound));
            format!("Soniox: the stream ended early; the last {secs:.1} s of sound go again on the new one.")
        };
        self.ctx.log(&line);
    }

    fn failed(&self, why: &str) {
        let fails = {
            let mut st = lock(&self.st);
            st.fails += 1;
            st.fails
        };
        self.ctx.log(&format!("Soniox: {why} (attempt {fails}); connecting again."));
        if fails == 3 {
            (self.ctx.trouble)(format!("Soniox is not answering ({why})."), false);
        }
        // (the wait ends early only when it is closed)
        let end = Instant::now() + Duration::from_secs_f64((0.5 * 2f64.powi(fails.min(5))).min(10.0));
        let mut st = lock(&self.st);
        while !st.closed {
            let now = Instant::now();
            if now >= end {
                break;
            }
            st = self.wait(st, end - now);
        }
    }

    fn stop(&self, message: String) {
        lock(&self.st).stopped = message.clone();
        (self.ctx.trouble)(message, true);
    }

    /// Sends the sound as it comes and passes on the words, until listening stops or the settings change (then what was
    /// said last is confirmed first).
    fn stream(&self, ws: &mut Conn) -> Result<(), Stop> {
        loop {
            let stopping = {
                let st = lock(&self.st);
                if st.closed || st.finished {
                    return Ok(());
                }
                !st.listening || st.reconnect || st.dozing
            };
            loop {
                let item = {
                    let mut st = lock(&self.st);
                    match st.out.pop_front() {
                        None => None,
                        Some(Out::Cut) => Some(Out::Cut),
                        Some(Out::Audio(mut data)) => {
                            // sound that piled up (connecting, or sent again after a drop) goes out in pieces of up to 1 s
                            while data.len() < BYTES_S && matches!(st.out.front(), Some(Out::Audio(_))) {
                                if let Some(Out::Audio(d)) = st.out.pop_front() {
                                    data.extend_from_slice(&d);
                                }
                            }
                            if data.len() > BYTES_S {
                                let rest = data.split_off(BYTES_S);
                                st.out.push_front(Out::Audio(rest));
                            }
                            if st.t0 == 0.0 {
                                st.t0 = wall();
                            }
                            // (kept before it is sent: a piece whose sending fails goes again too)
                            let at = st.sent_ms;
                            st.kept.push_back((at, data.clone()));
                            Some(Out::Audio(data))
                        }
                    }
                };
                match item {
                    None => break,
                    Some(Out::Audio(data)) => {
                        let n = data.len();
                        ws.binary(data)?;
                        let more = {
                            let mut st = lock(&self.st);
                            st.sent_ms += n as f64 / BYTES_S as f64 * 1000.0;
                            st.last_sent = wall();
                            st.unbilled += n as f64 / BYTES_S as f64;
                            !st.out.is_empty()
                        };
                        if more && n >= BYTES_S {
                            self.receive(ws, 0.25)?; // catching up: let the answers in between
                        }
                    }
                    Some(Out::Cut) => self.ask(ws, false)?, // a pause: what was said so far is to be confirmed
                }
            }
            let (too_long, listening, last_sent) = {
                let st = lock(&self.st);
                (st.t0 != 0.0 && wall() - st.t0 > MAX_STREAM, st.listening, st.last_sent)
            };
            if stopping || too_long {
                self.ask(ws, true)?;
                let end = wall() + 3.0;
                while self.waiting_answer() && wall() < end {
                    self.receive(ws, 0.1)?;
                }
                let mut acts = vec![];
                self.close_sentence(&mut lock(&self.st), None, &mut acts); // (whatever was confirmed, if the answer did not come)
                self.perform(acts);
                ws.text("")?;
                let end = wall() + 2.0;
                while !lock(&self.st).finished && wall() < end {
                    self.receive(ws, 0.1)?;
                }
                lock(&self.st).kept.clear();
                return Ok(());
            }
            if listening && wall() - last_sent > 8.0 {
                ws.text(KEEPALIVE)?; // no sound is coming in: the stream is kept open
                lock(&self.st).last_sent = wall();
            }
            self.bill(false);
            self.receive(ws, 0.05)?;
        }
    }

    fn waiting_answer(&self) -> bool {
        let st = lock(&self.st);
        st.asked_at != 0.0 && !st.finished
    }

    /// Asks Soniox to confirm everything heard so far (the answer ends with "<fin>"). Not more often than every 2 s,
    /// and not when it has just closed the sentence itself.
    fn ask(&self, ws: &mut Conn, force: bool) -> Result<(), Stop> {
        let now = wall();
        {
            let st = lock(&self.st);
            if st.asked_at != 0.0 && now - st.asked_at < 5.0 {
                return Ok(()); // the answer to the last request is still awaited
            }
            let said = !st.words.is_empty() || !py_strip(&st.guess).is_empty();
            if st.sent_ms == 0.0 || (!force && (now - st.last_ask < 2.0 || !said)) {
                return Ok(());
            }
        }
        ws.text(FINALIZE)?;
        let mut st = lock(&self.st);
        st.asked_at = now;
        st.last_ask = now;
        Ok(())
    }

    fn receive(&self, ws: &mut Conn, timeout: f64) -> Result<(), Stop> {
        match ws.recv(timeout)? {
            Some(raw) => self.on_message(&raw),
            None => Ok(()),
        }
    }

    fn on_message(&self, raw: &str) -> Result<(), Stop> {
        let msg: Value = serde_json::from_str(raw).map_err(|e| Stop::Failed(format!("JSONDecodeError: {e}")))?;
        let mut acts = vec![];
        let r = self.handle(&mut lock(&self.st), &msg, &mut acts);
        self.perform(acts);
        r
    }

    /// One answer from Soniox (live.py's `_receive` once the message is read).
    fn handle(&self, st: &mut St, msg: &Value, acts: &mut Vec<Act>) -> Result<(), Stop> {
        if !msg.is_object() {
            return Err(Stop::Failed("AttributeError: the answer is not a JSON object".into()));
        }
        if truthy(&msg["error_code"]) || truthy(&msg["error_type"]) {
            return Err(self.server_error(st, msg, acts));
        }
        let mut guess = String::new();
        let tokens = msg["tokens"].as_array();
        for tok in tokens.into_iter().flatten() {
            let text = tok.get("text").and_then(Value::as_str).unwrap_or("");
            if text == "<end>" || text == "<fin>" {
                self.close_sentence(st, Some(text), acts);
            } else if truthy(&tok["is_final"]) {
                if st.words.is_empty() {
                    st.first_ms = tok["start_ms"].as_f64();
                }
                st.words.push(text.to_string());
                if let Some(e) = tok["end_ms"].as_f64().filter(|e| *e != 0.0) {
                    st.last_ms = e;
                }
            } else {
                guess.push_str(text);
            }
        }
        if tokens.is_some_and(|t| !t.is_empty()) {
            st.fails = 0; // words are coming back: the stream works
        }
        // sound whose words are confirmed need not be kept for sending again
        if let Some(done) = msg["final_audio_proc_ms"].as_f64() {
            while st.kept.front().is_some_and(|(at, d)| at + d.len() as f64 / BYTES_S as f64 * 1000.0 <= done) {
                st.kept.pop_front();
            }
        }
        st.guess = guess;
        let text = st.words.concat() + &st.guess;
        if !py_strip(&text).is_empty() {
            acts.push(Act::Partial(text));
        }
        if truthy(&msg["finished"]) {
            st.finished = true;
        }
        Ok(())
    }

    fn close_sentence(&self, st: &mut St, mark: Option<&str>, acts: &mut Vec<Act>) {
        if mark.is_none() || mark == Some("<fin>") {
            st.asked_at = 0.0;
        }
        let text = std::mem::take(&mut st.words).concat();
        let (first, last) = (st.first_ms.take(), st.last_ms);
        if py_strip(&text).is_empty() {
            return;
        }
        let start = if st.t0 != 0.0 { first.map(|f| st.t0 + f / 1000.0) } else { None };
        let said = if st.t0 != 0.0 && last != 0.0 { Some(st.t0 + last / 1000.0) } else { None };
        acts.push(Act::Final { text, ms: said.map(|s| ((wall() - s).max(0.0) * 1000.0) as i64), start });
        st.cutter.reset(); // (the engine's own count starts again from here)
    }

    /// An error from Soniox: what it means for this stream (the old `_server_error` always raised).
    fn server_error(&self, st: &mut St, msg: &Value, acts: &mut Vec<Act>) -> Stop {
        let kind = [&msg["error_type"], &msg["error_code"]].into_iter().find(|v| truthy(v)).map(|v| py_str(Some(v))).unwrap_or_default();
        let detail: String = msg.get("error_message").map(|v| py_str(Some(v))).unwrap_or_default().chars().take(200).collect();
        let code = msg["error_code"].as_f64();
        let is = |c: f64| code == Some(c);
        if let Some(m) = permanent_message(&kind) {
            return Stop::Permanent(m.into());
        }
        if is(401.0) || is(402.0) || is(403.0) {
            return Stop::Permanent((if is(402.0) { NO_CREDIT } else { KEY_REFUSED }).into());
        }
        if kind == "invalid_request" || kind == "model_not_available" || is(400.0) {
            if st.use_terms && !st.terms.is_empty() {
                acts.push(Act::Log(format!("Soniox would not take the settings ({detail}); trying without the names as hints.")));
                st.use_terms = false;
            } else if st.strict {
                acts.push(Act::Log(format!("Soniox would not take the settings ({detail}); trying without the language restriction.")));
                st.strict = false;
            } else {
                return Stop::Permanent(format!("Soniox refused the settings: {detail}"));
            }
        } else if kind == "max_duration_reached" {
            acts.push(Act::Log("Soniox: the stream reached its time limit; starting a new one.".into()));
            st.fails = -1; // (straight away)
        } else if kind == "limit_exceeded" || kind == "max_concurrent_connections_reached" || is(429.0) {
            st.fails = st.fails.max(4); // the places held by dropped streams are freed within 20 s: wait
        }
        Stop::Failed(format!("ConnectionError: {kind}: {detail}"))
    }

    fn bill(&self, force: bool) {
        let secs = {
            let mut st = lock(&self.st);
            if st.unbilled >= 30.0 || (force && st.unbilled > 0.0) { Some(std::mem::take(&mut st.unbilled)) } else { None }
        };
        if let Some(s) = secs {
            (self.ctx.emit)(SpeechEvent::Billed(json!({"seconds": py_round(s, 2), "provider": NAME})));
        }
    }

    /// A spoken command from the phone remote: one short recording on a stream of its own.
    fn transcribe(&self, audio: &[f32], mode: &str) -> Result<Heard, String> {
        let t0 = wall();
        let mut cfg = self.config(&lock(&self.st), Some(false));
        if mode == "ar" || mode == "en" {
            cfg["language_hints"] = json!([mode]);
        }
        let mut ws = Conn::open(&self.set, &self.key).map_err(Stop::text)?;
        let r = command(&mut ws, &py_dumps(&cfg), audio);
        ws.close();
        let words = r?;
        (self.ctx.emit)(SpeechEvent::Billed(json!({"seconds": py_round(audio.len() as f64 / RATE as f64, 2), "provider": NAME})));
        let text = clean_text(&words.concat());
        let lang = if latin_share(&text) > 0.5 { "en" } else { "ar" };
        Ok(Heard { text, lang, score: 0.0, took: wall() - t0 })
    }
}

/// A spoken command's stream: the settings, the sound a little faster than it was spoken, the confirmed words.
fn command(ws: &mut Conn, config: &str, audio: &[f32]) -> Result<Vec<String>, String> {
    ws.text(config).map_err(Stop::text)?;
    let data = pcm16(audio);
    let step = (0.2 * RATE as f64) as usize * 2;
    for piece in data.chunks(step) {
        ws.binary(piece.to_vec()).map_err(Stop::text)?;
        std::thread::sleep(Duration::from_millis(40));
    }
    ws.text("").map_err(Stop::text)?;
    let end = wall() + 15.0;
    let mut words = vec![];
    while wall() < end {
        let raw = ws.recv((end - wall()).max(0.1)).map_err(Stop::text)?.ok_or("Soniox did not answer in time")?;
        let msg: Value = serde_json::from_str(&raw).map_err(|e| format!("Soniox: {e}"))?;
        if truthy(&msg["error_code"]) || truthy(&msg["error_type"]) {
            let detail: String = msg.get("error_message").map(|v| py_str(Some(v))).unwrap_or_default().chars().take(160).collect();
            return Err(format!("Soniox: {}: {detail}", py_str(msg.get("error_type"))));
        }
        for t in msg["tokens"].as_array().into_iter().flatten() {
            let text = t.get("text").and_then(Value::as_str);
            if truthy(&t["is_final"]) && text != Some("<end>") && text != Some("<fin>") {
                words.push(text.unwrap_or("").to_string());
            }
        }
        if truthy(&msg["finished"]) {
            break;
        }
    }
    Ok(words)
}

// ------------------------------------------------------------------------------------------- the WebSocket
/// One stream to Soniox: sync tungstenite on a socket with timeouts. `recv` waits at most its timeout (as the old
/// `ws.recv(timeout)`), pings keep it honest (the old websockets library pinged every 20 s and gave the connection up
/// when the answer took 20 s more), `close` waits up to 3 s for the server's close (its close_timeout).
struct Conn {
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
    ping_every: Duration,
    ping_wait: Duration,
    ping_at: Instant,
    pong_due: Option<Instant>,
    /// the connection broke (or went silent): closing it waits for nothing
    dead: bool,
}

/// A send blocked this long (a connection gone dead without a word) is a failed stream.
const WRITE_TIMEOUT: Duration = Duration::from_secs(20);

impl Conn {
    fn open(set: &SonioxSettings, key: &str) -> Result<Conn, Stop> {
        let mut req = set.url.as_str().into_client_request().map_err(|e| Stop::Failed(format!("InvalidURI: {e}")))?;
        let auth = tungstenite::http::HeaderValue::from_str(&format!("Bearer {key}"))
            .map_err(|_| Stop::Failed("InvalidHeader: the API key has letters a request cannot carry".into()))?;
        req.headers_mut().insert(tungstenite::http::header::AUTHORIZATION, auth);
        let tls = match req.uri().scheme_str() {
            Some("wss") => true,
            Some("ws") => false,
            _ => return Err(Stop::Failed(format!("InvalidURI: {} isn't a WebSocket address", set.url))),
        };
        let host = req.uri().host().unwrap_or("").trim_start_matches('[').trim_end_matches(']').to_string();
        let port = req.uri().port_u16().unwrap_or(if tls { 443 } else { 80 });
        let deadline = Instant::now() + Duration::from_secs_f64(set.open_timeout);
        let mut last = None;
        let mut tcp = None;
        for a in (host.as_str(), port).to_socket_addrs().map_err(|e| io_error(&e))? {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match TcpStream::connect_timeout(&a, left) {
                Ok(s) => {
                    tcp = Some(s);
                    break;
                }
                Err(e) => last = Some(e),
            }
        }
        let tcp = match (tcp, last) {
            (Some(t), _) => t,
            (None, Some(e)) => return Err(io_error(&e)),
            (None, None) => return Err(Stop::Failed("TimeoutError: timed out during opening handshake".into())),
        };
        let _ = tcp.set_nodelay(true);
        let left = deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
        tcp.set_read_timeout(Some(left)).map_err(|e| io_error(&e))?;
        tcp.set_write_timeout(Some(left)).map_err(|e| io_error(&e))?;
        let connector = if tls { Connector::Rustls(tls_config()?) } else { Connector::Plain };
        let cfg = WebSocketConfig::default().max_message_size(Some(1 << 22)).max_frame_size(Some(1 << 22));
        let (ws, _) = tungstenite::client_tls_with_config(req, tcp, Some(cfg), Some(connector)).map_err(|e| match e {
            HandshakeError::Interrupted(_) => Stop::Failed("TimeoutError: timed out during opening handshake".into()),
            HandshakeError::Failure(e) => ws_error(e),
        })?;
        let c = Conn {
            ws,
            ping_every: Duration::from_secs_f64(set.ping_interval),
            ping_wait: Duration::from_secs_f64(set.ping_timeout),
            ping_at: Instant::now(),
            pong_due: None,
            dead: false,
        };
        if let Some(t) = c.tcp() {
            t.set_write_timeout(Some(WRITE_TIMEOUT)).map_err(|e| io_error(&e))?;
        }
        Ok(c)
    }

    fn tcp(&self) -> Option<&TcpStream> {
        match self.ws.get_ref() {
            MaybeTlsStream::Plain(s) => Some(s),
            MaybeTlsStream::Rustls(s) => Some(s.get_ref()),
            _ => None,
        }
    }

    fn send(&mut self, m: Message) -> Result<(), Stop> {
        self.ws.send(m).map_err(|e| {
            self.dead = true;
            ws_error(e)
        })
    }

    fn text(&mut self, s: &str) -> Result<(), Stop> {
        self.send(Message::text(s.to_string()))
    }

    fn binary(&mut self, b: Vec<u8>) -> Result<(), Stop> {
        self.send(Message::binary(b))
    }

    fn keepalive(&mut self) -> Result<(), Stop> {
        let now = Instant::now();
        match self.pong_due {
            Some(t) if now >= t => {
                self.dead = true;
                Err(Stop::Failed("ConnectionClosedError: keepalive ping timeout".into()))
            }
            Some(_) => Ok(()),
            None if now.duration_since(self.ping_at) >= self.ping_every => {
                self.ping_at = now;
                self.pong_due = Some(now + self.ping_wait);
                self.send(Message::Ping(Default::default()))
            }
            None => Ok(()),
        }
    }

    /// The next message (text, or binary as text), None when none came in `timeout` seconds.
    fn recv(&mut self, timeout: f64) -> Result<Option<String>, Stop> {
        let end = Instant::now() + Duration::from_secs_f64(timeout.max(0.0));
        loop {
            self.keepalive()?;
            // (the old library pinged from a thread of its own: a long wait here wakes up for the ping, or its answer)
            let ping = self.pong_due.unwrap_or(self.ping_at + self.ping_every);
            let left = end.min(ping).saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
            if let Some(t) = self.tcp() {
                t.set_read_timeout(Some(left)).map_err(|e| io_error(&e))?;
            }
            match self.ws.read() {
                Ok(Message::Text(t)) => return Ok(Some(t.as_str().to_string())),
                Ok(Message::Binary(b)) => return Ok(Some(String::from_utf8_lossy(&b).into_owned())),
                Ok(Message::Pong(_)) => self.pong_due = None,
                Ok(Message::Close(f)) => {
                    return Err(Stop::Failed(match f {
                        Some(f) => {
                            let code = u16::from(f.code);
                            let ok = if code == 1000 || code == 1001 { "ConnectionClosedOK" } else { "ConnectionClosedError" };
                            format!("{ok}: received {code} ({})", f.reason.as_str())
                        }
                        None => "ConnectionClosedError: no close frame received".into(),
                    }));
                }
                Ok(_) => {} // (a ping: its answer goes out with the next read or send)
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(e) => {
                    self.dead = true;
                    return Err(ws_error(e));
                }
            }
            if Instant::now() >= end {
                return Ok(None);
            }
        }
    }

    /// As the old library's close(): a close frame, then up to 3 s for the server's (none when the connection broke).
    fn close(mut self) {
        if self.dead || self.ws.close(None).is_err() {
            return;
        }
        let end = Instant::now() + Duration::from_secs(3);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            if let Some(t) = self.tcp() {
                let _ = t.set_read_timeout(Some(left));
            }
            match self.ws.read() {
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => return,
            }
        }
    }
}

/// The old code logged an exception as "Type: message"; these are the nearest Python names.
fn io_error(e: &std::io::Error) -> Stop {
    let kind = match e.kind() {
        ErrorKind::ConnectionRefused => "ConnectionRefusedError",
        ErrorKind::ConnectionReset => "ConnectionResetError",
        ErrorKind::ConnectionAborted => "ConnectionAbortedError",
        ErrorKind::BrokenPipe => "BrokenPipeError",
        ErrorKind::TimedOut | ErrorKind::WouldBlock => "TimeoutError",
        _ => "OSError",
    };
    Stop::Failed(format!("{kind}: {e}"))
}

fn ws_error(e: tungstenite::Error) -> Stop {
    use tungstenite::Error as E;
    match e {
        E::Io(e) => io_error(&e),
        E::ConnectionClosed | E::AlreadyClosed => Stop::Failed("ConnectionClosedError: the connection is closed".into()),
        E::Http(r) => Stop::Failed(format!("InvalidStatus: server rejected WebSocket connection: HTTP {}", r.status().as_u16())),
        E::Tls(e) => Stop::Failed(format!("SSLError: {e}")),
        e => Stop::Failed(format!("WebSocketException: {e}")),
    }
}

/// TLS for wss://: rustls with ring, the roots of this computer's store (where an antivirus that checks HTTPS puts its
/// own, as Python's ssl found them) and Mozilla's. Made once.
// (ring: rustls now steers to aws-lc-rs for post-quantum key exchange, which needs a C toolchain with cmake/NASM to
// build; Soniox's TLS works with the classic key exchange)
#[allow(deprecated)]
fn tls_config() -> Result<Arc<rustls::ClientConfig>, Stop> {
    static CFG: OnceLock<Result<Arc<rustls::ClientConfig>, String>> = OnceLock::new();
    CFG.get_or_init(|| {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let _ = roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
        rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map(|b| Arc::new(b.with_root_certificates(roots).with_no_client_auth()))
            .map_err(|e| e.to_string())
    })
    .clone()
    .map_err(|e| Stop::Failed(format!("SSLError: {e}")))
}

#[cfg(test)]
#[path = "soniox_tests.rs"]
mod tests;

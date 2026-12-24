//! The loaded models (each with its own threads), whole-recording transcription, and realtime sessions.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};

use crate::boost::Phrases;
use crate::cpu::pool::{with_pool, Pool};
use crate::gguf::Gguf;
use crate::models::{self, fastconformer, Model};

pub struct Loaded {
    pub model: Model,
    pub gguf: Arc<Gguf>,
    pub pool: Arc<Pool>,
    pub backend: &'static str,
    pub name: String,
    /// streaming look-ahead in encoder frames (0, 3, 6, 13: chunks of 0.08, 0.32, 0.56, 1.12 s)
    pub right: usize,
    /// silence fed at the end of a turn, so the last word gets its look-ahead
    pub tail_ms: usize,
}

pub struct Engine {
    pub models: Vec<Loaded>,
    pub default_lang: String,
    pub partial_ms: usize,
    pub gpu: Option<Arc<crate::gpu::Gpu>>,
    /// let go of a sentence model's weights after each use (they come back from the file cache when needed)
    pub low_memory: bool,
    /// live sessions: the streaming model's words as they come, the sentence model's text when a turn ends
    pub two_pass: bool,
    /// --two-pass: the second pass reads a turn from this many seconds before its first streamed word (infinite: the
    /// whole turn); a turn with no streamed word gets no second pass
    pub two_pass_lead: f32,
    /// --two-pass: a stretch of this many seconds with no word written splits a turn's words: the second pass begins at
    /// the first word after the last such stretch (0: never split)
    pub two_pass_gap: f32,
    /// live sessions with beam search: words written after one the likely hypotheses disagree about go up at most this
    /// many seconds after the best hypothesis wrote them (0: they wait until the hypotheses agree)
    pub live_lag: f32,
    /// live sessions: a turn closed while the sound goes on ends before its last word, which begins the next turn
    /// (Session::carry; a session can change it)
    pub carry: bool,
    /// beam widths and phrases unless a request or a session says otherwise (widths 1 and no phrases: greedy
    /// decoding, as without them)
    pub decode: Decode,
    /// how phrase lists given by requests and sessions are boosted
    pub boost: BoostCfg,
}

/// How to decode: beam widths (1: greedy) and the phrases to boost (None: none).
#[derive(Clone)]
pub struct Decode {
    pub beam_stream: usize,
    pub beam_sentence: usize,
    pub phrases: Option<Arc<Phrases>>,
}

impl Default for Decode {
    fn default() -> Decode {
        Decode { beam_stream: 1, beam_sentence: 1, phrases: None }
    }
}

/// A phrase list always runs with a beam of at least this many (without one, boosting forces wrong words: on the
/// churches' songs, v2 got 13.4 % of words wrong boosted greedily against 10.9 % greedy, and 5.2 % with a beam of 4).
pub const BOOST_MIN_BEAM: usize = 4;

impl Decode {
    /// The streaming model's beam width as used (at least BOOST_MIN_BEAM with phrases).
    pub fn stream_width(&self) -> usize {
        if self.phrases.is_some() { self.beam_stream.max(BOOST_MIN_BEAM) } else { self.beam_stream }
    }
    /// The sentence model's.
    pub fn sentence_width(&self) -> usize {
        if self.phrases.is_some() { self.beam_sentence.max(BOOST_MIN_BEAM) } else { self.beam_sentence }
    }

    pub fn describe(&self) -> String {
        let p = match &self.phrases {
            Some(p) => format!("{} phrases at {} a letter", p.count, p.bonus),
            None => "no phrases".into(),
        };
        format!("beam {} (streaming) / {} (sentence), {p}", self.stream_width(), self.sentence_width())
    }
}

/// Phrase boosting's settings: the bonus per matched letter (0: no boosting), the words a match spans before its words
/// keep their bonus (0: only whole phrases), and whether a match may start at any word of a phrase.
#[derive(Clone)]
pub struct BoostCfg {
    pub bonus: f32,
    /// pieces more than this below their step's best (log-probability) get no bonus
    pub floor: f32,
    pub min_words: usize,
    pub suffixes: bool,
}

impl Default for BoostCfg {
    fn default() -> BoostCfg {
        BoostCfg { bonus: 0.6, floor: 1000.0, min_words: 0, suffixes: false }
    }
}

impl BoostCfg {
    /// The automaton for a list (None for an empty list or a bonus of 0).
    pub fn build<S: AsRef<str>>(&self, list: &[S], bonus: Option<f32>) -> Option<Arc<Phrases>> {
        Phrases::new(list, bonus.unwrap_or(self.bonus), self.floor, self.min_words, self.suffixes).map(Arc::new)
    }
}

/// A phrase list as a request or a session gives it: a JSON array of strings, or one phrase a line.
pub fn phrase_list(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().filter_map(|x| x.as_str()).map(|x| x.to_string()).collect(),
        Value::String(s) => {
            let t = s.trim();
            if t.starts_with('[') {
                if let Ok(Value::Array(a)) = serde_json::from_str::<Value>(t) {
                    return a.iter().filter_map(|x| x.as_str()).map(|x| x.to_string()).collect();
                }
            }
            t.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
        }
        _ => vec![],
    }
}

impl Engine {
    pub fn load(path: &Path, threads: usize, right: usize, tail_ms: usize, gpu: Option<&Arc<crate::gpu::Gpu>>) -> Result<Loaded, String> {
        let (g, mut m) = models::load(path)?;
        if let Some(gpu) = gpu {
            match &mut m {
                Model::Rnnt(r) => r.enable_gpu(gpu.clone()),
                Model::Aed(c) => c.enable_gpu(gpu.clone()),
            }
        }
        let backend = match &m {
            Model::Rnnt(_) => "nemotron",
            Model::Aed(_) => "cohere_v2",
        };
        let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        Ok(Loaded { model: m, gguf: g, pool: Pool::new(threads), backend, name, right, tail_ms })
    }

    pub fn describe(&self) -> String {
        let ms: Vec<String> = self.models.iter().map(|m| format!("{} [{}] {} threads", m.name, m.backend, m.pool.threads())).collect();
        let dev = match &self.gpu {
            Some(g) => format!("graphics card {}", g.describe()),
            None => format!("processor ({})", crate::cpu::simd::describe()),
        };
        format!("{}; {}", ms.join(", "), dev)
    }

    pub fn backend_name(&self) -> String {
        self.models.iter().map(|m| m.backend).collect::<Vec<_>>().join("+")
    }

    pub fn models_json(&self) -> Value {
        json!({"object": "list", "data": self.models.iter().map(|m| json!({"id": m.name, "backend": m.backend})).collect::<Vec<_>>()})
    }

    /// The model for whole recordings: the one named, else the sentence model (encoder-decoder), else any.
    pub fn pick_offline(&self, name: Option<&str>) -> Option<&Loaded> {
        if let Some(n) = name.filter(|n| !n.is_empty()) {
            if let Some(m) = self.models.iter().find(|m| m.name == n || m.backend == n) {
                return Some(m);
            }
        }
        self.models.iter().find(|m| matches!(m.model, Model::Aed(_))).or(self.models.first())
    }

    /// The model for live sessions: the streaming one if loaded.
    pub fn pick_stream(&self) -> Option<&Loaded> {
        self.models.iter().find(|m| matches!(m.model, Model::Rnnt(_))).or(self.models.first())
    }

    /// Whole recording: text and (piece, probability) per token.
    pub fn transcribe(&self, m: &Loaded, audio: &[f32], lang: &str, max_tokens: usize, d: &Decode) -> (String, Vec<(String, f32)>) {
        with_pool(&m.pool, || match &m.model {
            Model::Aed(c) => {
                let (t, toks) = c.transcribe(audio, lang, max_tokens, d.sentence_width(), d.phrases.as_deref());
                let v = toks.iter().map(|k| (c.pieces.get(k.id as usize).cloned().unwrap_or_default(), k.p)).collect();
                if self.low_memory {
                    crate::mem::drop_pages(m.gguf.map.as_ptr(), m.gguf.map.len());
                }
                (t, v)
            }
            Model::Rnnt(r) => {
                // (a whole recording ends exactly where its sound ends, as the reference reads a clip; live turns
                // end with the silence tail)
                let mut s = r.new_stream(m.right, lang);
                // (a test: a file's words settled as live ones are, with --block 1 a chunk at a time)
                if std::env::var("SAMEHASR_FILES_AS_LIVE").is_ok() {
                    s.live_margin = Some(live_margin());
                    s.live_lag = self.lag_frames(r);
                }
                r.set_decoding(&mut s, d.stream_width(), d.phrases.clone());
                r.push(&mut s, audio);
                r.finish_exact(&mut s);
                if let Ok(p) = std::env::var("SAMEHASR_DUMP") {
                    // (parity checks: the token ids too)
                    let _ = std::fs::write(format!("{p}_tok.json"), json!({"tokens": s.tokens}).to_string());
                }
                let text = r.detok(&s.tokens);
                let v = s.tokens.iter().zip(&s.token_probs).map(|(&t, &p)| (r.pieces.get(t as usize).cloned().unwrap_or_default(), p)).collect();
                (text, v)
            }
        })
    }
}

/// The second pass's lead when neither --two-pass-lead nor SAMEHASR_TWO_PASS_LEAD gives one, in seconds. The streaming
/// model writes a word about 0.3-1.1 s after it starts; the rest is room for the sentence model to hear it begin.
pub const TWO_PASS_LEAD: f32 = 2.0;

/// --two-pass: a stretch of at least this many seconds in which the streaming model wrote no word splits a turn's words;
/// the second pass reads from just before the first word after the turn's last such stretch, and the words before it
/// keep the streaming model's text. (Over band music before anyone sings or speaks it can write a stray word, such as
/// "amen" or, with a phrase list, a phrase from it; that word made the second pass read all the music after it.)
pub const TWO_PASS_GAP: f32 = 5.0;

/// --two-pass: before a turn's first word goes out, only the last 60 s of its sound (and the lead) are kept: with beam
/// search a word can go out a while after it was written.
const KEEP_BEFORE_WORDS: usize = 60 * 16000;

/// Live turns (`--carry`, SAMEHASR_CARRY; session.update "carry"): a turn closed while the sound goes on ends before its
/// last word, and that word begins the next turn. A client that closes turns at a length limit, or at a short dip, while
/// a song is sung (singing seldom pauses) closes them in the middle of a word: the streaming model, fed silence there,
/// wrote half a word at the end of one turn and the rest as another word at the start of the next, and the second pass
/// heard half a word at each end (in the test copy, closing turns every 8 s while singing took the word errors of
/// church singing from 18.4 to 21.5 %, of song videos from 23.1 to 29.1; every 6 s, to 28.3 and 28.9). Now:
///  * the streaming model is not stopped there (no silence fed: it hears the word go on, as if the turn had not ended);
///    the turn's text ends with the word before (the best hypothesis's pieces up to there are settled) and the carried
///    word is the next turn's first;
///  * --two-pass: the turn's second pass reads its sound to the end and keeps its words that start before the carried
///    word: its words are timed by the sentence model's own word-timing head, and the carried word is the one of them that
///    starts nearest where the streaming model's carried word began (its first piece is written 0.3-1 s after a word
///    begins) and is most like it (without that head: by matching its words to the streaming model's, split3);
///  * the next turn's sound begins 2 s before the carried word's first piece, so its second pass hears that word whole,
///    and drops the turn before's words it hears there: as many as the streaming model wrote there, matched to the end of
///    that turn's final text (the same model's words for the same sound);
///  * a turn that goes on from a carried word splits its words at a stretch of CARRY_GAP with no word, not
///    Engine::two_pass_gap (the streaming model can write nothing for 5-10 s of a line it hears badly).
/// The sound goes on when the turn's last 0.1 s is within CARRY_DB of the loud part of the last 20 s (a held sung vowel
/// counts: the streaming model may have written its word's first piece a second or two before); after a pause it is
/// quiet and the turn ends as before, with every word (the Bible reading and the sermon of the tests: never carried).
pub const CARRY: bool = true;

/// --carry: the sound goes on at a turn's end when its last 0.1 s is within this many dB of the loud part (the 90th
/// percentile of 20 ms levels) of the last 20 s, and over -60 dBFS (SAMEHASR_CARRY_DB to try others).
const CARRY_DB: f32 = 12.0;

/// --carry: the carried word is taken to begin this long (s) before the frame in which the streaming model wrote its
/// first piece, but not before the frame of the word before's last piece (for the turns' sound; --two-pass finds it by
/// the second pass's word times).
const CARRY_BACK: f32 = 0.3;

/// --carry, --two-pass: the next turn's sound begins this long before the frame in which the streaming model wrote the
/// carried word's first piece (it is found to start up to 1.6 s before it: carried_word). Without word times: CARRY_HEAD
/// before the frame of the first piece of the turn's last word that stays, but at most CARRY_HEAD_MAX before where the
/// carried word is taken to begin.
const CARRY_LEAD: f32 = 2.0;
const CARRY_HEAD: f32 = 2.0;
const CARRY_HEAD_MAX: f32 = 5.0;

/// --carry, --two-pass: in a turn that goes on from a carried word (the singing did not stop), only a stretch of at least
/// this many seconds with no word written splits its words (Engine::two_pass_gap): the streaming model can write nothing
/// for 5-10 s of a sung line it hears badly (one of the user's hymns, 20 Dec), and the second pass then skipped the line;
/// the band's long stretches before anyone sings still split (SAMEHASR_CARRY_GAP to try others).
const CARRY_GAP: f32 = 10.0;

/// The sound's level is kept 20 ms a value, for the last 20 s.
const LEVEL_SAMPLES: usize = 320;
const LEVELS_KEEP: usize = 20 * 16000 / LEVEL_SAMPLES;

/// A switch as a flag or a variable gives it: on/off, yes/no, true/false, 1/0.
pub fn parse_switch(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "on" | "yes" | "true" | "1" => Some(true),
        "off" | "no" | "false" | "0" => Some(false),
        _ => None,
    }
}

/// --carry's default: SAMEHASR_CARRY, else CARRY.
pub fn carry_default() -> bool {
    std::env::var("SAMEHASR_CARRY").ok().as_deref().and_then(parse_switch).unwrap_or(CARRY)
}

fn env_secs(k: &str) -> Option<f32> {
    std::env::var(k).ok()?.trim().parse::<f32>().ok().filter(|x| x.is_finite())
}

fn carry_db() -> f32 {
    static V: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *V.get_or_init(|| env_secs("SAMEHASR_CARRY_DB").unwrap_or(CARRY_DB))
}

fn carry_gap() -> f32 {
    static V: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *V.get_or_init(|| env_secs("SAMEHASR_CARRY_GAP").unwrap_or(CARRY_GAP).max(0.0))
}

/// (SAMEHASR_CARRY_TIMES=off: the second pass's words are matched to the streaming model's, not timed, for tests)
fn carry_times() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var("SAMEHASR_CARRY_TIMES").ok().as_deref().and_then(parse_switch).unwrap_or(true))
}

/// --carry: how long after the streaming model wrote the carried word's first piece its start is still looked for among
/// the second pass's word times (SAMEHASR_CARRY_AFTER to try others).
const CARRY_AFTER: f32 = 2.5;

fn carry_after() -> f32 {
    static V: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *V.get_or_init(|| env_secs("SAMEHASR_CARRY_AFTER").unwrap_or(CARRY_AFTER).max(0.0))
}

fn secs(x: f32) -> usize {
    (x.max(0.0) * 16000.0) as usize
}

/// SAMEHASR_COMMIT_LOG: a JSON line per commit (where it came in the session's sound, the levels, what was carried), per
/// split second pass and per session.update, for tests (with SAMEHASR_AUDIO_DUMP, the sound itself: a test can send the
/// same again).
pub(crate) fn commit_log(v: &Value) {
    static F: std::sync::OnceLock<Option<std::sync::Mutex<std::fs::File>>> = std::sync::OnceLock::new();
    let f = F.get_or_init(|| {
        let p = std::env::var("SAMEHASR_COMMIT_LOG").ok()?;
        std::fs::OpenOptions::new().create(true).append(true).open(p).ok().map(std::sync::Mutex::new)
    });
    if let Some(f) = f {
        use std::io::Write;
        let mut g = f.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(g, "{v}");
    }
}

/// --carry: where a turn closed while the sound goes on ends.
struct Carry {
    /// the turn's pieces end here (an index into the stream's tokens): the next turn's begin
    end_tok: usize,
    /// where the carried word is taken to begin (or the turn's sound began, if it had no word), in the stream's samples
    /// (fastconformer::Stream::audio_in)
    at: usize,
    /// the frame in which the carried word's first piece was written, and where it begins in the stream's samples
    frame: Option<u32>,
    first_at: Option<usize>,
    /// --two-pass: the next turn's sound begins here, and the streaming model's words of this turn in that sound
    /// (its second pass drops them)
    head_from: usize,
    head: Vec<String>,
    /// the streaming model's carried word, as heard so far
    tail: Vec<String>,
}

/// A lead as the flag or the variable gives it: seconds (at least 0), or "all" (or a negative number) for the whole turn.
pub fn parse_lead(v: &str) -> Option<f32> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("all") {
        return Some(f32::INFINITY);
    }
    v.parse::<f32>().ok().filter(|x| !x.is_nan()).map(|x| if x < 0.0 { f32::INFINITY } else { x })
}

/// The lead from SAMEHASR_TWO_PASS_LEAD, else TWO_PASS_LEAD.
pub fn two_pass_lead_default() -> f32 {
    std::env::var("SAMEHASR_TWO_PASS_LEAD").ok().as_deref().and_then(parse_lead).unwrap_or(TWO_PASS_LEAD)
}

/// A gap as the flag or the variable gives it: seconds (at least 0), or "off" (0: no splitting).
pub fn parse_gap(v: &str) -> Option<f32> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("off") {
        return Some(0.0);
    }
    v.parse::<f32>().ok().filter(|x| x.is_finite()).map(|x| x.max(0.0))
}

/// The gap from SAMEHASR_TWO_PASS_GAP, else TWO_PASS_GAP.
pub fn two_pass_gap_default() -> f32 {
    std::env::var("SAMEHASR_TWO_PASS_GAP").ok().as_deref().and_then(parse_gap).unwrap_or(TWO_PASS_GAP)
}

/// A turn's second pass, to run off the live connection's thread (--two-pass): the sentence model reads the turn from
/// just before its first streamed word (Engine::two_pass_lead; after a long stretch with no words, Engine::two_pass_gap,
/// the first word after it), and its text replaces the streaming model's in the turn's "completed" event. A turn with no
/// streamed word has none: band music or quiet before anyone sings or speaks made the sentence model write sentences
/// nobody said.
pub struct FinalJob {
    pub audio: Vec<f32>,
    pub lang: String,
    /// the streaming model's text of the turn (sent as `streaming_transcript`)
    pub stream_text: String,
    /// the streaming model's text of the words before the turn's last long stretch with no words (kept before the
    /// second pass's text)
    pub prefix: String,
    /// the session's beam width for the sentence model and its phrases when the turn ended
    pub decode: Decode,
    /// --carry: the sound read may begin with the end of the turn before and end with the start of the next (a word
    /// still being said as the turn closed): the streaming model's words there (`head`, `tail`) and of this turn's sound
    /// in between (`body`). The second pass keeps its words between them (`CARRY`). (Empty `head` and `tail`: all.)
    pub head: Vec<String>,
    pub body: Vec<String>,
    pub tail: Vec<String>,
    /// the session's turn this is (counted from 1), and the turn whose end its sound begins with
    pub turn: u64,
    pub head_turn: Option<u64>,
    /// where its sound begins in the streaming model's samples, and (a turn closed while the sound went on) where the
    /// frame begins in which the streaming model wrote the carried word's first piece
    pub abs_from: usize,
    pub tail_first: Option<usize>,
}

/// --carry: the index of the carried word among a closing turn's second pass's words, by their starts (`starts`, in the
/// streaming model's samples): of those that start from 1.6 s before to CARRY_AFTER after `first` (where the frame begins
/// in which the streaming model wrote the carried word's first piece), the one nearest 0.5 s before it and most like
/// `tail` (the streaming model's text of it); with none there, the first that starts after 0.3 s before it. (The word-timing
/// head can time a long held sung word's start a second or two late: one sung 2 s after the streaming model wrote it.)
fn carried_word(words: &[&str], starts: &[Option<usize>], first: usize, tail: Option<&str>) -> usize {
    let (lo, hi, aim) = (first.saturating_sub(secs(1.6)), first + secs(carry_after()), first.saturating_sub(secs(0.5)));
    let t = tail.map(plain);
    let mut best: Option<(f32, usize)> = None;
    for k in 0..words.len() {
        let Some(st) = starts[k] else { continue };
        if st < lo || st > hi {
            continue;
        }
        let like = t.as_ref().map(|t| unlike(&plain(words[k]), t)).unwrap_or(0.5);
        let score = like + 0.5 * (st as f32 - aim as f32).abs() / 16000.0;
        if best.is_none_or(|b| score < b.0) {
            best = Some((score, k));
        }
    }
    best.map(|b| b.1).unwrap_or_else(|| {
        let b = first.saturating_sub(secs(0.3));
        (0..words.len()).find(|&k| starts[k].is_some_and(|st| st >= b)).unwrap_or(words.len())
    })
}

/// A word as the second pass and the streaming model's words are compared: Arabic without its marks, the alef, yeh and
/// teh marbuta forms as one, letters and digits only, lower case.
fn plain(w: &str) -> Vec<char> {
    w.chars()
        .filter(|c| !matches!(*c as u32, 0x064B..=0x065F | 0x0670 | 0x0640))
        .map(|c| match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' | 'ئ' => 'ي',
            'ة' => 'ه',
            'ؤ' => 'و',
            c => c,
        })
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// How unlike two words are, 0 (the same) to 1: the letters one would change, as a share of the longer word's.
fn unlike(a: &[char], b: &[char]) -> f32 {
    if a == b {
        return 0.0;
    }
    let n = a.len().max(b.len());
    if n == 0 {
        return 0.0;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (diag + (ca != cb) as usize).min(up + 1).min(row[j] + 1);
            diag = up;
        }
    }
    row[b.len()] as f32 / n as f32
}

/// The word edit distance of `a` against `b` for every start of `a` at once: `d[k]` is the distance of `a[..k]` from all
/// of `b` (a word for another costs how unlike they are; a word left out or added, 1).
fn distances(a: &[Vec<char>], b: &[Vec<char>]) -> Vec<f32> {
    let mut row: Vec<f32> = (0..=b.len()).map(|j| j as f32).collect();
    let mut out = vec![row[b.len()]];
    for (i, x) in a.iter().enumerate() {
        let mut diag = row[0];
        row[0] = (i + 1) as f32;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (diag + unlike(x, y)).min(up + 1.0).min(row[j] + 1.0);
            diag = up;
        }
        out.push(row[b.len()]);
    }
    out
}

/// --carry: splits the second pass's words `a` into the three runs (a[..i], a[i..j], a[j..]) that best match the words
/// of the end of the turn before (`head`), of the turn (`body`) and of the start of the next (`tail`); returns (i, j).
/// Of equally good splits, the one that keeps the most.
fn split3(a: &[&str], head: &[String], body: &[String], tail: &[String]) -> (usize, usize) {
    let p = |v: &[&str]| v.iter().map(|w| plain(w)).collect::<Vec<_>>();
    let a: Vec<Vec<char>> = p(a);
    let (h, b, t) = (p(&head.iter().map(|s| s.as_str()).collect::<Vec<_>>()), p(&body.iter().map(|s| s.as_str()).collect::<Vec<_>>()),
                     p(&tail.iter().map(|s| s.as_str()).collect::<Vec<_>>()));
    let n = a.len();
    let pre = distances(&a, &h);
    // (the tail against a[j..]: both reversed)
    let ra: Vec<Vec<char>> = a.iter().rev().cloned().collect();
    let rt: Vec<Vec<char>> = t.iter().rev().cloned().collect();
    let suf_rev = distances(&ra, &rt);
    let suf = |j: usize| suf_rev[n - j];
    let mut best = (f32::INFINITY, 0usize, n);
    for i in 0..=n {
        let mid = distances(&a[i..], &b);
        for j in i..=n {
            let c = pre[i] + mid[j - i] + suf(j);
            // (a split as good that keeps more: an earlier i, a later j)
            if c < best.0 - 1e-6 || (c <= best.0 + 1e-6 && (j - i) > (best.2 - best.1)) {
                best = (c, i, j);
            }
        }
    }
    (best.1, best.2)
}

impl Engine {
    /// The second pass's lead in samples (usize::MAX: the whole turn).
    fn lead_samples(&self) -> usize {
        if self.two_pass_lead.is_finite() { (self.two_pass_lead.max(0.0) * 16000.0).round() as usize } else { usize::MAX }
    }

    /// The second pass's gap in encoder frames of `frame` samples (0: no splitting); `carried`: the turn goes on from a
    /// carried word (CARRY_GAP at least).
    fn gap_frames(&self, frame: usize, carried: bool) -> usize {
        let g = if carried && self.two_pass_gap > 0.0 { self.two_pass_gap.max(carry_gap()) } else { self.two_pass_gap };
        if g > 0.0 { ((g * 16000.0) as usize).div_ceil(frame.max(1)).max(1) } else { 0 }
    }

    /// The second pass of a turn: the first sentence model's text of the turn's sound (after the streaming text of the
    /// words before the turn's last long stretch with no words, if it had one; --carry: without the words of the turns
    /// before and after it that its sound has, FinalJob::head and tail). `before`: the final text of the turn before, if
    /// this turn's sound begins with its end (FinalJob::head_turn): its last words stand for the streaming model's there
    /// (the same model's words for the same sound match far better).
    pub fn final_pass(&self, job: &FinalJob, before: Option<&str>) -> String {
        let Some(sm) = self.models.iter().find(|m| matches!(m.model, Model::Aed(_))) else { return job.stream_text.clone() };
        if job.audio.is_empty() {
            return job.stream_text.clone();
        }
        let (mut text, times) = match (&sm.model, job.tail_first) {
            (Model::Aed(c), Some(_)) if carry_times() => with_pool(&sm.pool, || {
                let r = c.transcribe_timed(&job.audio, &job.lang, 440, job.decode.sentence_width(), job.decode.phrases.as_deref());
                if self.low_memory {
                    crate::mem::drop_pages(sm.gguf.map.as_ptr(), sm.gguf.map.len());
                }
                r
            }),
            _ => (self.transcribe(sm, &job.audio, &job.lang, 440, &job.decode).0, None),
        };
        let head: Vec<String> = match before {
            Some(b) if job.head_turn.is_some() && !job.head.is_empty() => {
                let w: Vec<&str> = b.split_whitespace().collect();
                w[w.len().saturating_sub(job.head.len())..].iter().map(|x| x.to_string()).collect()
            }
            _ => job.head.clone(),
        };
        if !head.is_empty() || !job.tail.is_empty() {
            let words: Vec<&str> = text.split_whitespace().collect();
            let times = times.filter(|t| t.len() == words.len());
            let (i, j) = match (&times, job.tail_first) {
                (Some(tm), Some(f)) => {
                    let starts: Vec<Option<usize>> = tm.iter().map(|x| x.map(|x| job.abs_from + secs(x.0))).collect();
                    let j = carried_word(&words, &starts, f, job.tail.first().map(|t| t.as_str()));
                    (if head.is_empty() { 0 } else { split3(&words[..j], &head, &job.body, &[]).0 }, j)
                }
                _ => split3(&words, &head, &job.body, &job.tail),
            };
            if std::env::var_os("SAMEHASR_COMMIT_LOG").is_some() {
                commit_log(&json!({"turn": job.turn, "final": text, "head": head, "body": job.body, "tail": job.tail, "kept": [i, j],
                                   "times": times.map(|t| t.iter().map(|x| x.map(|x| x.0)).collect::<Vec<_>>()),
                                   "tail_first_s": job.tail_first.map(|f| (f as f64 - job.abs_from as f64) / 16000.0)}));
            }
            text = words[i..j.max(i)].join(" ");
        }
        [job.prefix.trim(), text.trim()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(" ")
    }
}

enum Kind {
    Stream(Box<fastconformer::Stream>),
    Sentence { audio: Vec<f32>, since_partial: usize },
}

/// One realtime connection.
pub struct Session<'a> {
    m: &'a Loaded,
    kind: Kind,
    lang: String,
    turn_from: usize,   // first token of the turn being said
    sent: String,       // text of this turn already sent as deltas
    received: usize,    // samples this turn
    busy_ms: f64,       // processing time this turn
    t_first: Option<Instant>,
    odd: Option<u8>,    // a byte left over from an odd-length PCM16 message
    turn_audio: Vec<f32>, // this turn's sound, for the second pass (before its first word: only its last stretch)
    turn_dropped: usize,  // samples of this turn let go from the front of turn_audio (all before the first word)
    final_job: Option<FinalJob>,
    /// beam widths and phrases for this session
    pub decode: Decode,
    /// the phrase list as last given and its bonus (kept to rebuild when only the bonus changes)
    phrase_text: Vec<String>,
    bonus: Option<f32>,
    /// a turn closed while the sound goes on ends before its last word (Engine::carry; session.update "carry")
    pub carry: bool,
    /// where this turn's sound begins in the streaming model's samples (Stream::audio_in): where the last turn ended,
    /// or where the word carried from it begins
    turn_begin: usize,
    /// the frame in which the word carried into this turn had its first piece written (it is not carried again)
    carried_frame: Option<u32>,
    /// --carry, --two-pass: this turn's sound begins with the end of the turn before (head_len samples of it, with these
    /// words of the streaming model's in it), so the word carried from it is heard whole
    head_words: Vec<String>,
    head_len: usize,
    /// this turn's number (from 1), and the turn whose end its sound begins with (--carry)
    turn_no: u64,
    head_turn: Option<u64>,
    /// the sound's level, 20 ms a value (dB), the last 20 s; and the sum of squares and count of the 20 ms being filled
    levels: std::collections::VecDeque<f32>,
    lev: (f64, usize),
    /// samples this session has been sent (SAMEHASR_COMMIT_LOG)
    total_in: usize,
}

/// The words of the streaming model's pieces (piece, frame): (the index of its first piece, its text, the frames of its
/// first and last pieces). A word begins with a piece that starts with the word mark, or after a language tag or a piece
/// that is only the mark.
fn group_words(r: &fastconformer::FastConformer, pieces: &[(u32, u32)]) -> Vec<(usize, String, u32, u32)> {
    let mut words: Vec<(usize, String, u32, u32)> = vec![];
    let mut new_word = true;
    for (i, &(t, f)) in pieces.iter().enumerate() {
        let p = r.pieces.get(t as usize).map(|p| p.as_str()).unwrap_or("");
        let text = p.replace('\u{2581}', "");
        if fastconformer::is_tag(p) || text.trim().is_empty() {
            new_word = true;
            continue;
        }
        match words.last_mut() {
            Some(w) if !(new_word || p.starts_with('\u{2581}')) => {
                w.1.push_str(&text);
                w.3 = f;
            }
            _ => words.push((i, text, f, f)),
        }
        new_word = p.ends_with('\u{2581}');
    }
    words
}

/// The level of `n` samples whose squares sum to `sum`, in dB (0 dB: full scale).
fn db(sum: f64, n: usize) -> f32 {
    (10.0 * (sum / n.max(1) as f64 + 1e-12).log10()) as f32
}

impl<'a> Session<'a> {
    pub fn new(e: &'a Engine, m: &'a Loaded, lang: &str) -> Session<'a> {
        let _ = e;
        let kind = match &m.model {
            Model::Rnnt(r) => Kind::Stream(Box::new(with_pool(&m.pool, || {
                let mut s = r.new_stream(m.right, lang);
                s.live_margin = Some(live_margin());
                s.live_lag = e.lag_frames(r);
                r.set_decoding(&mut s, e.decode.stream_width(), e.decode.phrases.clone());
                s
            }))),
            Model::Aed(_) => Kind::Sentence { audio: vec![], since_partial: 0 },
        };
        Session { m, kind, lang: lang.to_string(), turn_from: 0, sent: String::new(), received: 0, busy_ms: 0.0, t_first: None, odd: None,
                  turn_audio: vec![], turn_dropped: 0, final_job: None, decode: e.decode.clone(), phrase_text: vec![],
                  bonus: None, carry: e.carry, turn_begin: 0, carried_frame: None, head_words: vec![], head_len: 0, turn_no: 1, head_turn: None,
                  levels: Default::default(), lev: (0.0, 0), total_in: 0 }
    }

    /// Samples this session has been sent.
    pub fn total_in(&self) -> usize {
        self.total_in
    }

    /// Notes the sound's level, 20 ms a value.
    fn note_levels(&mut self, a: &[f32]) {
        for &x in a {
            self.lev.0 += x as f64 * x as f64;
            self.lev.1 += 1;
            if self.lev.1 == LEVEL_SAMPLES {
                self.levels.push_back(db(self.lev.0, LEVEL_SAMPLES));
                if self.levels.len() > LEVELS_KEEP {
                    self.levels.pop_front();
                }
                self.lev = (0.0, 0);
            }
        }
    }

    /// Whether the sound goes on at its end (--carry): its last 0.1 s within CARRY_DB of the loud part of the last 20 s,
    /// and over -60 dBFS. With the last 0.1 s's level and the loud part's (dB).
    fn sound_goes_on(&self) -> (bool, f32, f32) {
        let n = self.levels.len();
        if n < 10 {
            return (false, -120.0, -120.0);
        }
        let end = db(self.levels.iter().rev().take(5).map(|&d| 10f64.powf(d as f64 / 10.0)).sum::<f64>(), 5);
        let mut v: Vec<f32> = self.levels.iter().copied().collect();
        v.sort_by(f32::total_cmp);
        let loud = v[(n * 9 / 10).min(n - 1)];
        (end >= loud - carry_db() && end > -60.0, end, loud)
    }

    /// Changes how this session decodes (None: as it is): beam widths, the phrase list (an empty list: none), the
    /// bonus per letter (0: no boosting). Takes effect at once, mid-turn too.
    pub fn set_decoding(&mut self, e: &Engine, beam_stream: Option<usize>, beam_sentence: Option<usize>, phrases: Option<Vec<String>>,
                        bonus: Option<f32>) {
        let rebuild = phrases.is_some() || bonus.is_some();
        if let Some(w) = beam_stream {
            self.decode.beam_stream = w.clamp(1, 32);
        }
        if let Some(w) = beam_sentence {
            self.decode.beam_sentence = w.clamp(1, 32);
        }
        if bonus.is_some() {
            self.bonus = bonus;
        }
        if let Some(list) = phrases {
            self.phrase_text = list;
        }
        if rebuild {
            self.decode.phrases = e.boost.build(&self.phrase_text, self.bonus);
        }
        if let (Kind::Stream(s), Model::Rnnt(r)) = (&mut self.kind, &self.m.model) {
            let (w, p) = (self.decode.stream_width(), self.decode.phrases.clone());
            with_pool(&self.m.pool, || r.set_decoding(s, w, p));
        }
    }

    pub fn set_language(&mut self, e: &Engine, lang: &str) {
        self.lang = lang.to_string();
        if let (Kind::Stream(s), Model::Rnnt(r)) = (&mut self.kind, &self.m.model) {
            s.prompt = r.prompt_id(lang);
        }
        let _ = e;
    }

    pub fn clear(&mut self, e: &Engine) {
        if let Kind::Sentence { audio, since_partial } = &mut self.kind {
            audio.clear();
            *since_partial = 0;
        }
        let _ = e;
    }

    fn pcm(&mut self, b: &[u8]) -> Vec<f32> {
        let mut bytes = Vec::with_capacity(b.len() + 1);
        if let Some(o) = self.odd.take() {
            bytes.push(o);
        }
        bytes.extend_from_slice(b);
        if bytes.len() % 2 == 1 {
            self.odd = bytes.pop();
        }
        bytes.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect()
    }

    pub fn append_pcm16(&mut self, e: &Engine, b: &[u8]) -> Vec<Value> {
        let a = self.pcm(b);
        if a.is_empty() {
            return vec![];
        }
        self.t_first.get_or_insert_with(Instant::now);
        self.received += a.len();
        self.total_in += a.len();
        self.note_levels(&a);
        if let Some(p) = std::env::var_os("SAMEHASR_AUDIO_DUMP") {
            use std::io::Write;
            let pcm: Vec<u8> = a.iter().flat_map(|&x| ((x * 32768.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes()).collect();
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
                let _ = f.write_all(&pcm);
            }
        }
        if e.two_pass && matches!(self.kind, Kind::Stream(_)) {
            self.turn_audio.extend_from_slice(&a);
        }
        let t = Instant::now();
        let out = match (&mut self.kind, &self.m.model) {
            (Kind::Stream(s), Model::Rnnt(r)) => {
                with_pool(&self.m.pool, || r.push(s, &a));
                let d = self.deltas();
                if e.two_pass && self.sent.is_empty() {
                    self.trim_before_words(e);
                }
                d
            }
            (Kind::Sentence { audio, since_partial }, Model::Aed(_)) => {
                audio.extend_from_slice(&a);
                *since_partial += a.len();
                if e.partial_ms > 0 && *since_partial >= e.partial_ms * 16 {
                    *since_partial = 0;
                    let audio = audio.clone();
                    let (text, _) = e.transcribe(self.m, &audio, &self.lang, 440, &self.decode);
                    vec![json!({"type": "conversation.item.input_audio_transcription.partial", "transcript": text})]
                } else {
                    vec![]
                }
            }
            _ => vec![],
        };
        self.busy_ms += t.elapsed().as_secs_f64() * 1e3;
        out
    }

    /// The last commit's second pass, if it has one: the commit's last event (the turn's "completed") is to be sent
    /// only with that pass's text in it, and nothing of the next turn before it.
    pub fn take_final_job(&mut self) -> Option<FinalJob> {
        self.final_job.take()
    }

    /// --two-pass, while no word of the turn has gone out: only the last KEEP_BEFORE_WORDS (and the lead) of the turn's
    /// sound are kept, so a long stretch of band music or quiet before anyone sings or speaks costs no memory (it is
    /// never read again). Let go in steps of 10 s, not with every message.
    fn trim_before_words(&mut self, e: &Engine) {
        let keep = e.lead_samples().saturating_add(KEEP_BEFORE_WORDS);
        if self.turn_audio.len() > keep.saturating_add(10 * 16000) {
            let cut = self.turn_audio.len() - keep;
            self.turn_audio.drain(..cut);
            self.turn_dropped += cut;
        }
    }

    /// --two-pass, as a turn ends (its words, the stream's tokens before `end_tok`, settled): where its second pass is to
    /// begin, as the sound between that word and `end` (the end of the turn's sound in the streaming model's samples;
    /// when the turn ends with silence fed after it, a little after the turn's sound: the start is then a little early),
    /// and the streaming text of the words before it. That word is the turn's first word, or the first word after the
    /// turn's last stretch of Engine::two_pass_gap with no word written: a stray word written over band music (a word goes
    /// out with beam search only once the likely hypotheses agree on it, and then sometimes holds back the words after it
    /// too) does not make the second pass read all the music after it. With the index of that word's first piece (in
    /// the stream's tokens). None: the turn has no word.
    fn second_pass_start(&self, e: &Engine, end_tok: usize, end: usize) -> Option<(usize, String, usize)> {
        let (Kind::Stream(s), Model::Rnnt(r)) = (&self.kind, &self.m.model) else { return None };
        let end_tok = end_tok.min(s.tokens.len());
        let toks = s.tokens.get(self.turn_from..end_tok).unwrap_or(&[]);
        let frames = s.token_frames.get(self.turn_from..end_tok).unwrap_or(&[]);
        let piece = |t: u32| r.pieces.get(t as usize).map(|p| p.as_str()).unwrap_or("");
        // (token index, frame, whether it begins a word) of each piece of text; a word may begin with a piece of its
        // own that is only the word mark
        let mut words: Vec<(usize, usize, bool)> = vec![];
        let mut new_word = true;
        for (i, (&t, &f)) in toks.iter().zip(frames).enumerate() {
            let p = piece(t);
            if fastconformer::is_tag(p) || p.replace('\u{2581}', "").trim().is_empty() {
                new_word = true;
                continue;
            }
            words.push((i, f as usize, new_word || p.starts_with('\u{2581}')));
            new_word = p.ends_with('\u{2581}');
        }
        let mut start = *words.first()?;
        // (a stretch no longer than the lead is not split: the second pass would hear the words before it again;
        // with the whole turn as the lead, none is)
        let gap = match e.gap_frames(r.frame_samples(), self.carried_frame.is_some()) {
            0 => 0,
            g => g.max((e.lead_samples() / r.frame_samples()).saturating_add(1)),
        };
        if gap > 0 {
            for w in words.windows(2) {
                // (only where a word begins)
                if w[1].2 && w[1].1.saturating_sub(w[0].1) >= gap {
                    start = w[1];
                }
            }
        }
        Some((end.saturating_sub(start.1 * r.frame_samples()), r.detok(&toks[..start.0]), self.turn_from + start.0))
    }

    /// --carry, as a turn closes while the sound goes on: where it ends. Its last word (the best hypothesis's: the
    /// pieces before it are settled here) begins the next turn, and so does the sound from a little before the frame in
    /// which that word's first piece was written; a turn with no word yet passes on all its sound (a word may have begun
    /// just now). None: the turn's last word is the one carried into it, still being said (the turn ends with it).
    fn carry_point(&mut self) -> Option<Carry> {
        let (turn_from, turn_begin, carried) = (self.turn_from, self.turn_begin, self.carried_frame);
        let (Kind::Stream(s), Model::Rnnt(r)) = (&mut self.kind, &self.m.model) else { return None };
        let settled = s.tokens.len() - turn_from;
        let mut pieces: Vec<(u32, u32)> = s.tokens[turn_from..].iter().copied().zip(s.token_frames[turn_from..].iter().copied()).collect();
        pieces.extend(r.beam_best(s));
        let words = group_words(r, &pieces);
        let end = s.audio_in;
        let Some(last) = words.last() else {
            let at = turn_begin.min(end);
            return Some(Carry { end_tok: s.tokens.len(), at, frame: None, first_at: None, head_from: at, head: vec![], tail: vec![] });
        };
        let (b, f) = (last.0, last.2);
        if carried.is_some_and(|c| f <= c) {
            return None;
        }
        if b > settled {
            r.beam_settle_best(s, b - settled);
        }
        let fs = r.frame_samples();
        let first_at = f as usize * fs;
        // the turn's last word that stays (the word before the carried one)
        let stays = words.len().checked_sub(2).map(|k| &words[k]);
        let mut at = first_at.saturating_sub(secs(CARRY_BACK));
        if let Some(w) = stays {
            at = at.max((w.3 as usize * fs).min(first_at));
        }
        let at = at.max(turn_begin).min(end);
        // the next turn's sound (none of the turn: all its sound, as nothing of it would be written twice)
        let head_from = match stays {
            _ if carry_times() => first_at.saturating_sub(secs(CARRY_LEAD)),
            Some(w) => (w.2 as usize * fs).saturating_sub(secs(CARRY_HEAD)).max(at.saturating_sub(secs(CARRY_HEAD_MAX))),
            None => turn_begin,
        }
        .max(turn_begin)
        .min(at);
        let head: Vec<String> = words[..words.len() - 1].iter().filter(|w| (w.3 as usize + 1) * fs > head_from).map(|w| w.1.clone()).collect();
        Some(Carry { end_tok: turn_from + b, at, frame: Some(f), first_at: Some(first_at), head_from, head, tail: vec![last.1.clone()] })
    }

    /// The words of the stream's tokens from..to.
    fn words_of(&self, from: usize, to: usize) -> Vec<String> {
        let (Kind::Stream(s), Model::Rnnt(r)) = (&self.kind, &self.m.model) else { return vec![] };
        let to = to.min(s.tokens.len());
        let pieces: Vec<(u32, u32)> = s.tokens[from.min(to)..to].iter().copied().zip(s.token_frames[from.min(to)..to].iter().copied()).collect();
        group_words(r, &pieces).into_iter().map(|w| w.1).collect()
    }

    /// New text of the turn as delta events (append-only).
    fn deltas(&mut self) -> Vec<Value> {
        self.deltas_upto(usize::MAX)
    }

    /// New text of the turn's pieces before `end` (an index into the stream's tokens) as delta events.
    fn deltas_upto(&mut self, end: usize) -> Vec<Value> {
        let (Kind::Stream(s), Model::Rnnt(r)) = (&self.kind, &self.m.model) else { return vec![] };
        let mut text = String::new();
        for &t in &s.tokens[self.turn_from..end.min(s.tokens.len())] {
            if let Some(p) = r.pieces.get(t as usize) {
                if fastconformer::is_tag(p) {
                    text.push(' ');
                } else {
                    text.push_str(&p.replace('\u{2581}', " "));
                }
            }
        }
        let text = text.trim_start().to_string();
        // spaces at the end wait for the next piece (a tag may end the turn)
        let stable = text.trim_end();
        if stable.len() > self.sent.len() && stable.starts_with(self.sent.as_str()) {
            let d = stable[self.sent.len()..].to_string();
            self.sent = stable.to_string();
            vec![json!({"type": "conversation.item.input_audio_transcription.delta", "delta": d})]
        } else {
            vec![]
        }
    }

    pub fn commit(&mut self, e: &Engine) -> Vec<Value> {
        let t = Instant::now();
        let mut evs = vec![];
        let mut start = None;
        // --carry: the sound goes on as the turn closes (a word may still be being said): the turn ends before its last
        // word, which begins the next turn, and the streaming model is not stopped (no silence is fed: it hears the word
        // go on). Not when nothing came since the last commit (that one's carried word ends here).
        let (goes_on, end_db, loud_db) = self.sound_goes_on();
        let carry = match self.kind {
            Kind::Stream(_) if self.carry && self.received > 0 && goes_on => self.carry_point(),
            _ => None,
        };
        let mut carried = None;
        let mut carry_first = None;
        // (--two-pass: the streaming model's words of the sound the second pass reads, from its first word on)
        let mut body = vec![];
        let audio_in = match &self.kind {
            Kind::Stream(s) => s.audio_in,
            _ => 0,
        };
        let transcript = match (&mut self.kind, &self.m.model, carry.as_ref()) {
            (Kind::Stream(_), Model::Rnnt(_), Some(c)) => {
                evs.extend(self.deltas_upto(c.end_tok));
                if e.two_pass {
                    start = self.second_pass_start(e, c.end_tok, audio_in);
                    if let Some((_, _, first)) = start {
                        body = self.words_of(first, c.end_tok);
                    }
                }
                let (Kind::Stream(s), Model::Rnnt(r)) = (&mut self.kind, &self.m.model) else { unreachable!() };
                let text = r.detok(&s.tokens[self.turn_from..c.end_tok]);
                let mut rest: Vec<u32> = s.tokens[c.end_tok..].to_vec();
                rest.extend(r.beam_best(s).into_iter().map(|x| x.0));
                carried = Some((r.detok(&rest), s.audio_in.saturating_sub(c.at)));
                carry_first = c.first_at.map(|x| (s.audio_in.saturating_sub(x) as f64 / 16.0).round());
                fastconformer::FastConformer::forget_before(s, c.end_tok);
                self.turn_from = 0;
                self.turn_begin = c.head_from;
                self.carried_frame = c.frame;
                text
            }
            (Kind::Stream(s), Model::Rnnt(r), _) => {
                with_pool(&self.m.pool, || r.finish(s, self.m.tail_ms));
                evs.extend(self.deltas());
                let (Kind::Stream(s), Model::Rnnt(r)) = (&self.kind, &self.m.model) else { unreachable!() };
                let end = s.frames * r.frame_samples();
                if e.two_pass {
                    start = self.second_pass_start(e, usize::MAX, end);
                    if let Some((_, _, first)) = start {
                        body = self.words_of(first, usize::MAX);
                    }
                }
                let (Kind::Stream(s), Model::Rnnt(r)) = (&mut self.kind, &self.m.model) else { unreachable!() };
                let text = r.detok(&s.tokens[self.turn_from..]);
                fastconformer::FastConformer::forget_before(s, s.tokens.len());
                self.turn_from = 0;
                self.turn_begin = s.audio_in;
                self.carried_frame = None;
                text
            }
            (Kind::Sentence { audio, since_partial }, Model::Aed(_), _) => {
                let a = std::mem::take(audio);
                *since_partial = 0;
                if a.is_empty() { String::new() } else { e.transcribe(self.m, &a, &self.lang, 440, &self.decode).0 }
            }
            _ => String::new(),
        };
        // the second pass (the sentence model reads the turn from just before its first streamed word, or the first
        // after its last long stretch with no words) is handed to the caller, to run off this thread: the live stream
        // never waits for it (take_final_job). A turn with no streamed word has none, and its "completed" keeps the
        // streaming text (empty).
        let mut two_pass_fields = None;
        if e.two_pass && matches!(self.kind, Kind::Stream(_)) {
            let mut audio = std::mem::take(&mut self.turn_audio);
            let audio_len = audio.len();
            let dropped = std::mem::take(&mut self.turn_dropped);
            // (this turn's sound began with the end of the turn before: that much of it is still at its front)
            let head_words = std::mem::take(&mut self.head_words);
            let head_in = std::mem::take(&mut self.head_len).saturating_sub(dropped);
            let head_turn = self.head_turn.take();
            let mut tail = vec![];
            if let Some(c) = &carry {
                // the next turn's sound: from a little before this turn's last word that stays, so its second pass hears
                // the carried word whole (and drops this turn's words it hears: head)
                let base = audio_in.saturating_sub(audio.len());
                self.turn_audio = audio[c.head_from.saturating_sub(base).min(audio.len())..].to_vec();
                self.head_len = c.at.saturating_sub(c.head_from.max(base));
                self.head_words = c.head.clone();
                self.head_turn = Some(self.turn_no);
                tail = c.tail.clone();
            }
            let sentence_model = e.models.iter().any(|m| matches!(m.model, Model::Aed(_)));
            // (where this turn's sound begins in the streaming model's samples: the sound taken ends where it does)
            let base = audio_in.saturating_sub(audio_len);
            let job = match start {
                Some((back, prefix, _)) if !transcript.is_empty() && sentence_model => {
                    let from = audio.len().saturating_sub(back).saturating_sub(e.lead_samples());
                    (from < audio.len()).then_some((from, prefix))
                }
                _ => None,
            };
            if let Some((from, prefix)) = job {
                audio.drain(..from);
                two_pass_fields = Some(json!({"final_pass_from_ms": ((dropped + from) as f64 / 16.0).round()}));
                let (head, head_turn) = if from < head_in { (head_words, head_turn) } else { (vec![], None) };
                let tail_first = carry.as_ref().and_then(|c| c.first_at);
                self.final_job = Some(FinalJob { audio, lang: self.lang.clone(), stream_text: transcript.clone(), prefix, decode: self.decode.clone(),
                                                 head, body, tail, turn: self.turn_no, head_turn, abs_from: base + from, tail_first });
            } else {
                // the same fields as a turn with a second pass
                two_pass_fields = Some(json!({"streaming_transcript": transcript.clone(), "final_pass_ms": 0}));
            }
        }
        self.busy_ms += t.elapsed().as_secs_f64() * 1e3;
        let dur_ms = self.received as f64 / 16.0;
        let e2e = self.t_first.map(|t| t.elapsed().as_secs_f64() * 1e3).unwrap_or(0.0);
        let mut done = json!({
            "type": "conversation.item.input_audio_transcription.completed",
            "transcript": transcript,
            "audio_duration_ms": dur_ms.round(),
            "audio_received_duration_ms": dur_ms.round(),
            "audio_processed_duration_ms": dur_ms.round(),
            "processing_ms": (self.busy_ms * 10.0).round() / 10.0,
            "end_to_end_processing_ms": (e2e * 10.0).round() / 10.0,
            "commit_processing_ms": (t.elapsed().as_secs_f64() * 1e4).round() / 10.0,
            "queue_backlog_duration_ms": 0,
            "model_queue_wait_ms": 0,
            "realtime_factor": if self.busy_ms > 0.0 { dur_ms / self.busy_ms } else { 0.0 },
        });
        if let Some(Value::Object(f)) = two_pass_fields {
            for (k, v) in f {
                done[k] = v;
            }
        }
        // (--carry: the words the next turn begins with, as heard so far, and how much of this turn's sound goes with them)
        if let Some((text, after)) = &carried {
            done["carried"] = json!(text);
            done["carried_ms"] = json!((*after as f64 / 16.0).round());
        }
        if std::env::var_os("SAMEHASR_COMMIT_LOG").is_some() {
            commit_log(&json!({"at": self.total_in, "turn_ms": (self.received as f64 / 16.0).round(), "goes_on": goes_on,
                               "end_db": (end_db * 10.0).round() / 10.0, "loud_db": (loud_db * 10.0).round() / 10.0,
                               "text": transcript, "carried": carried.as_ref().map(|c| c.0.clone()),
                               "carried_ms": carried.as_ref().map(|c| (c.1 as f64 / 16.0).round()),
                               "first_ms": carry_first}));
        }
        evs.push(done);
        self.turn_no += 1;
        self.sent.clear();
        self.received = 0;
        self.busy_ms = 0.0;
        self.t_first = None;
        evs
    }
}

/// Live sessions: the beam's words go up once the hypotheses within this margin of the best agree (SAMEHASR_LIVE_MARGIN
/// to try others).
fn live_margin() -> f32 {
    static V: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var("SAMEHASR_LIVE_MARGIN").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0))
}

/// Live sessions with beam search: a word the likely hypotheses disagree about may wait, but the best hypothesis's words
/// written after it go up at most this many seconds after it wrote them (--live-lag or SAMEHASR_LIVE_LAG; 0 or off: no
/// limit, they wait until the hypotheses agree).
pub const LIVE_LAG: f32 = 0.5;

/// A lag as the flag or the variable gives it: seconds (at least 0), or "off" (0).
pub fn parse_lag(v: &str) -> Option<f32> {
    parse_gap(v)
}

/// The lag from SAMEHASR_LIVE_LAG, else LIVE_LAG.
pub fn live_lag_default() -> f32 {
    std::env::var("SAMEHASR_LIVE_LAG").ok().as_deref().and_then(parse_lag).unwrap_or(LIVE_LAG)
}

impl Engine {
    /// The live lag in the streaming model's frames (None: no limit).
    fn lag_frames(&self, r: &fastconformer::FastConformer) -> Option<u32> {
        (self.live_lag > 0.0).then(|| ((self.live_lag * 16000.0) as usize).div_ceil(r.frame_samples().max(1)).max(1) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_gap, parse_lead, parse_switch, split3};

    fn w(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn switches() {
        assert_eq!(parse_switch("on"), Some(true));
        assert_eq!(parse_switch(" OFF "), Some(false));
        assert_eq!(parse_switch("1"), Some(true));
        assert_eq!(parse_switch("maybe"), None);
    }

    #[test]
    fn splits() {
        // the second pass heard the end of the turn before and the start of the next: only this turn's words stay
        let a: Vec<&str> = "أشدوا وأنشدوا دعوا الملائكة له التاج".split_whitespace().collect();
        assert_eq!(split3(&a, &w("أشدوا"), &w("وأنشدوا دعوا الملائكة له"), &w("تجد")), (1, 5));
        // a word written differently in the shared sound is still dropped (it stands for the one the streaming model wrote)
        let a: Vec<&str> = "نعم نجد وتسجد".split_whitespace().collect();
        assert_eq!(split3(&a, &w("له"), &w("تجد وتسجد"), &[]), (1, 3));
        // nothing shared: everything stays
        let a: Vec<&str> = "بقوة لاسم يسوع".split_whitespace().collect();
        assert_eq!(split3(&a, &[], &w("بقوة لاسم يسوع"), &[]), (0, 3));
        // marks and letter forms do not count
        let a: Vec<&str> = "بِقُوَّةٍ لإسم يسوع أشدو".split_whitespace().collect();
        assert_eq!(split3(&a, &[], &w("بقوة لاسم يسوع"), &w("اشدوا")), (0, 3));
    }

    #[test]
    fn gaps() {
        assert_eq!(parse_gap("5"), Some(5.0));
        assert_eq!(parse_gap("0"), Some(0.0));
        assert_eq!(parse_gap("off"), Some(0.0));
        assert_eq!(parse_gap("-3"), Some(0.0));
        assert_eq!(parse_gap("inf"), None);
        assert_eq!(parse_gap("x"), None);
    }

    #[test]
    fn leads() {
        assert_eq!(parse_lead("2"), Some(2.0));
        assert_eq!(parse_lead(" 1.5 "), Some(1.5));
        assert_eq!(parse_lead("0"), Some(0.0));
        assert_eq!(parse_lead("all"), Some(f32::INFINITY));
        assert_eq!(parse_lead("ALL"), Some(f32::INFINITY));
        assert_eq!(parse_lead("-1"), Some(f32::INFINITY));
        assert_eq!(parse_lead("two"), None);
        assert_eq!(parse_lead("NaN"), None);
    }
}

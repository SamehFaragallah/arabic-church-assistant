//! Arabic into English for the phone remote (the user, 5 Dec 2026: the song on the screen and what is being said, in
//! English, and how the Arabic words sound, written in English letters). Google's free web translator (no key, no
//! account): the lines of a slide go in one request, each line once, then kept in data\translate-cache.json. The lines
//! are what is on the screen or was said aloud in church; nothing else is sent.
//!
//! Port of translate.js. Sync: `lines` and `together` return when the lines are translated (or could not be); the
//! requests to Google go one at a time from whichever thread asks, and a line two threads ask for at once is asked once.
use crate::js;
use crate::{http_agent, lock};
use aca_host::Host;
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

/// Google's free web translator.
pub const GOOGLE: &str = "https://translate.googleapis.com/translate_a/single";

/// The time now in ms (tests move it by hand).
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

#[derive(Clone)]
pub struct TranslatorOptions {
    /// Where the requests go (a stand-in on 127.0.0.1 in tests).
    pub url: String,
    /// At least this long between two requests, ms.
    pub gap_ms: u64,
    /// A request not answered in this long is given up, ms.
    pub timeout_ms: u64,
    pub now: Clock,
}

impl Default for TranslatorOptions {
    fn default() -> Self {
        TranslatorOptions { url: GOOGLE.into(), gap_ms: 1500, timeout_ms: 12000, now: Arc::new(js::now_ms) }
    }
}

/// A line's translation as it is kept.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tr {
    pub en: String,
    pub roman: String,
}

/// A line as it is given back: its text, its translation and how it sounds; a line not translated has `en` '' and an
/// `error`, and `retryIn` (ms) while Google rests.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TrLine {
    pub text: String,
    pub en: String,
    pub roman: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(rename = "retryIn", skip_serializing_if = "Option::is_none")]
    pub retry_in: Option<u64>,
}

impl TrLine {
    fn of(text: &str, t: &Tr) -> TrLine {
        TrLine { text: text.into(), en: t.en.clone(), roman: t.roman.clone(), error: None, retry_in: None }
    }
    fn not_translated(text: &str) -> TrLine {
        TrLine { text: text.into(), en: String::new(), roman: String::new(), error: Some("not translated".into()), retry_in: None }
    }
}

/// Why a request gave nothing.
#[derive(Clone, Debug)]
pub enum TrError {
    /// Google asked us to wait; asked again from this time (ms).
    Resting(u64),
    /// No answer in 12 s.
    Timeout,
    Other(String),
}

// ---- the words sent and the words given back (pure; checked against the JavaScript in tests/translate_js.rs)

// (the Van Dyke's alef wasla «ٱ» goes as a plain alef, or Google writes it as it is)
// Words that do end in alef maqsura (ى, said "a"). Any other word ending in ى is taken as ending in ي (said "i"): songs
// are written the Egyptian way («فى», «دموعى», «حياتى»), which Google would otherwise say as "faa", "dumueaa".
const MAQSURA_WORDS: &str = "على الى حتى متى لدى سوى مدى موسى عيسى يحيى تعالى اعلى اعطى مضى اتى راى هدى مصطفى اقصى ادنى كبرى \
صغرى اولى اخرى بشرى ذكرى تقوى معنى مستشفى منتهى مستوى بلى انتهى اشتهى تجلى تمنى ارتضى اهتدى سعى جرى رمى بكى مشى قضى \
نادى صلى اشترى التقى ارتقى استغنى اعتنى نجوى شكوى دعوى مرعى ماوى مسعى";

fn maqsura() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| MAQSURA_WORDS.split(' ').collect())
}

fn is_harakah(c: char) -> bool {
    ('\u{064B}'..='\u{0652}').contains(&c)
}
fn is_mark(c: char) -> bool {
    is_harakah(c) || c == '\u{0670}'
}

/// A line as it is sent to Google.
pub fn for_google(line: &str) -> String {
    let line = line.replace('ٱ', "ا");
    let mut out = String::with_capacity(line.len());
    let mut run = String::new();
    for c in line.chars() {
        if ('\u{0621}'..='\u{064A}').contains(&c) || is_mark(c) {
            run.push(c);
            continue;
        }
        if !run.is_empty() {
            out.push_str(&maqsura_word(&run));
            run.clear();
        }
        out.push(c);
    }
    if !run.is_empty() {
        out.push_str(&maqsura_word(&run));
    }
    out
}

fn maqsura_word(w: &str) -> String {
    let chars: Vec<char> = w.chars().collect();
    let mut end = chars.len();
    while end > 0 && is_harakah(chars[end - 1]) {
        end -= 1;
    }
    if end == 0 || chars[end - 1] != 'ى' {
        return w.into();
    }
    let bare: String =
        chars.iter().filter(|c| !is_mark(**c)).map(|&c| if matches!(c, 'أ' | 'إ' | 'آ') { 'ا' } else { c }).collect();
    let no_wa = bare.strip_prefix(['و', 'ف']).unwrap_or(&bare).to_string();
    // ^[وف]?(ال|[بلك])
    let article = |s: &str| -> Option<String> { s.strip_prefix("ال").or_else(|| s.strip_prefix(['ب', 'ل', 'ك'])).map(str::to_string) };
    let no_al = bare.strip_prefix(['و', 'ف']).and_then(article).or_else(|| article(&bare)).unwrap_or_else(|| bare.clone());
    if [&bare, &no_wa, &no_al].iter().any(|s| maqsura().contains(s.as_str())) {
        return w.into();
    }
    let mut out = chars;
    out[end - 1] = 'ي';
    out.into_iter().collect()
}

/// Google writes ع as "e" ("samie", "eindak"); English readers know it as an apostrophe ("sami'", "'indak"). Words that
/// were in English letters already are left as they are.
pub fn friendly(roman: &str, original: &str) -> String {
    let mut latin = HashSet::new();
    let oc: Vec<char> = original.chars().collect();
    let mut i = 0;
    while i < oc.len() {
        if oc[i].is_ascii_alphabetic() {
            let mut j = i + 1;
            while j < oc.len() && (oc[j].is_ascii_alphabetic() || oc[j] == '\'') {
                j += 1;
            }
            latin.insert(oc[i..j].iter().collect::<String>().to_lowercase());
            i = j;
        } else {
            i += 1;
        }
    }
    let mut out = String::with_capacity(roman.len());
    let mut token = String::new();
    let flush = |token: &mut String, out: &mut String| {
        if token.is_empty() {
            return;
        }
        let key: String = token.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || *c == '\'').collect();
        if latin.contains(&key) {
            out.push_str(token);
        } else {
            out.push_str(&no_triples(&token.replace(['e', 'E'], "'")));
        }
        token.clear();
    };
    for c in roman.chars() {
        if js::is_space(c) {
            flush(&mut token, &mut out);
            out.push(c);
        } else {
            token.push(c);
        }
    }
    flush(&mut token, &mut out);
    js::trim(&out).to_string()
}

// /([a-z])\1\1+/gi -> '$1$1' ("allly": "ally")
fn no_triples(t: &str) -> String {
    let c: Vec<char> = t.chars().collect();
    let mut out = String::with_capacity(t.len());
    let mut i = 0;
    while i < c.len() {
        if !c[i].is_ascii_alphabetic() {
            out.push(c[i]);
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < c.len() && c[j].eq_ignore_ascii_case(&c[i]) {
            j += 1;
        }
        if j - i >= 3 {
            out.push(c[i]);
            out.push(c[i]);
        } else {
            out.extend(&c[i..j]);
        }
        i = j;
    }
    out
}

/// The numbers Google kept, «[1]», «【2】», «(3)»: (start, end, number), byte offsets.
fn marks(s: &str) -> Vec<(usize, usize, u32)> {
    let mut out = vec![];
    let b: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 0;
    while i < b.len() {
        if !matches!(b[i].1, '[' | '【' | '(') {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < b.len() && js::is_space(b[j].1) {
            j += 1;
        }
        let d0 = j;
        while j < b.len() && j - d0 < 2 && b[j].1.is_ascii_digit() {
            j += 1;
        }
        let digits: String = b[d0..j].iter().map(|x| x.1).collect();
        let mut k = j;
        while k < b.len() && js::is_space(b[k].1) {
            k += 1;
        }
        if j > d0 && k < b.len() && matches!(b[k].1, ']' | '】' | ')') {
            let end = b[k].0 + b[k].1.len_utf8();
            out.push((b[i].0, end, digits.parse().unwrap_or(0)));
            i = k + 1;
        } else {
            i += 1;
        }
    }
    out
}

fn no_invisibles(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '\u{200B}' | '\u{200C}' | '\u{200E}' | '\u{200F}')).collect()
}

/// «[1] … [2] … [3] …» -> the n pieces, or None when the numbers 1 to n are not all there in order
pub fn cut(s: &str, n: usize) -> Option<Vec<String>> {
    let m = marks(s);
    if m.len() != n || n == 0 || m.iter().enumerate().any(|(i, x)| x.2 as usize != i + 1) || js::len16(&s[..m[0].0]) > 3 {
        return None;
    }
    let mut out = vec![];
    for i in 0..n {
        let piece = no_invisibles(&s[m[i].1..if i + 1 < n { m[i + 1].0 } else { s.len() }]);
        // (a comma Google put after a number belongs to the line before: «[2], my illness»)
        let t = js::trim(&piece);
        let rest = t.trim_start_matches([',', ';', ':', '،', '؛']);
        let t = if rest.len() < t.len() { rest.trim_start_matches(js::is_space) } else { t };
        out.push(t.to_string());
    }
    if out.iter().any(|x| x.is_empty()) { None } else { Some(out) }
}

fn is_start(w: &str) -> bool {
    const STARTS: [&str; 19] = [
        "and", "but", "who", "whom", "whose", "which", "that", "because", "for", "so", "or", "when", "while", "if", "then",
        "until", "as", "before", "after",
    ];
    STARTS.iter().any(|s| s.eq_ignore_ascii_case(w))
}

/// A passage's English (without the numbers Google lost) shared out among its Arabic lines: each line a part as long as
/// its share of the Arabic words, each cut moved a word or two to a comma or a full stop, or to before "and", "who"…,
/// when there is one. words: how the Arabic sounds, word for word, so not moved. -> None when there are no words
pub fn share(s: &str, src: &[String], words: bool) -> Option<Vec<String>> {
    let mut spaced = String::with_capacity(s.len());
    let mut at = 0;
    for (a, b, _) in marks(s) {
        spaced.push_str(&s[at..a]);
        spaced.push(' ');
        at = b;
    }
    spaced.push_str(&s[at..]);
    let clean = no_invisibles(&spaced);
    let w = js::words(&clean);
    if w.is_empty() {
        return None;
    }
    let size: Vec<i64> = src.iter().map(|t| js::words(t).len().max(1) as i64).collect();
    let total: i64 = size.iter().sum();
    let len = w.len() as i64;
    let slice = |a: i64, b: i64| -> String {
        let (a, b) = (a.clamp(0, len) as usize, b.clamp(0, len) as usize);
        if b <= a { String::new() } else { w[a..b].join(" ") }
    };
    let mut out = vec![];
    let (mut from, mut sum) = (0i64, 0i64);
    for i in 0..src.len().saturating_sub(1) {
        sum += size[i];
        let mut at = js::round(len as f64 * sum as f64 / total as f64) as i64;
        if !words {
            let near: Vec<i64> = [0, 1, -1, 2, -2].iter().map(|d| at + d).filter(|k| *k > from && *k < len).collect();
            let ends = |k: i64| w[(k - 1) as usize].ends_with([',', ';', ':', '.', '!', '?', '،']);
            at = near
                .iter()
                .copied()
                .find(|k| ends(*k))
                .or_else(|| near.iter().copied().find(|k| is_start(w[*k as usize])))
                .unwrap_or(at);
        }
        at = at.max(from + 1).min(from.max(len - (src.len() as i64 - 1 - i as i64)));
        out.push(slice(from, at));
        from = at;
    }
    out.push(slice(from, len));
    Some(out)
}

/// `/^[a-z]{2}(-[A-Z]{2})?$/`, else English
pub fn lang(to: &str) -> String {
    let b = to.as_bytes();
    let low = |x: &[u8]| x.iter().all(u8::is_ascii_lowercase);
    let up = |x: &[u8]| x.iter().all(u8::is_ascii_uppercase);
    let ok = (b.len() == 2 && low(b)) || (b.len() == 5 && low(&b[..2]) && b[2] == b'-' && up(&b[3..]));
    if ok { to.into() } else { "en".into() }
}

/// Lines as they are asked for: spaces made one, at most 500 letters a line and 40 lines.
pub fn clean(list: &[String]) -> Vec<String> {
    list.iter()
        .map(|x| js::slice16(js::trim(&js::collapse_spaces(x)), 500).to_string())
        .filter(|s| !s.is_empty())
        .take(40)
        .collect()
}

// ---- the translator

/// Something being asked: others asking for the same wait for it.
struct Job<T> {
    done: Mutex<Option<T>>,
    cv: Condvar,
}

impl<T: Clone> Job<T> {
    fn new() -> Arc<Self> {
        Arc::new(Job { done: Mutex::new(None), cv: Condvar::new() })
    }
    fn finish(&self, v: T) {
        *lock(&self.done) = Some(v);
        self.cv.notify_all();
    }
    fn wait(&self) -> T {
        let mut g = lock(&self.done);
        loop {
            if let Some(v) = g.as_ref() {
                return v.clone();
            }
            g = self.cv.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }
}

type BatchJob = Job<Arc<IndexMap<String, TrLine>>>;
type PassageJob = Job<Result<Option<Vec<Tr>>, TrError>>;

#[derive(Clone)]
enum Cached {
    /// `to|line`
    One(Tr),
    /// `to#lines`: a screen's lines translated together
    Many(Vec<Option<Tr>>),
}

struct State {
    cache: IndexMap<String, Cached>,
    lines_pending: HashMap<String, Arc<BatchJob>>,
    passage_pending: HashMap<String, Arc<PassageJob>>,
    dirty: bool,
    saving: bool,
}

#[derive(Default)]
struct Google {
    rest_until: u64,
    rest: u64,
    last_at: u64,
    /// when each request of the last hour went (for the log)
    sent: VecDeque<u64>,
}

struct Inner {
    host: Arc<dyn Host>,
    opts: TranslatorOptions,
    file: PathBuf,
    agent: ureq::Agent,
    state: Mutex<State>,
    google: Mutex<Google>,
}

/// The old `createTranslator({ dataDir, log })`: `lines` and `together`.
#[derive(Clone)]
pub struct Translator(Arc<Inner>);

fn tr_of(v: &Value) -> Option<Tr> {
    let o = v.as_object()?;
    let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    Some(Tr { en: s("en"), roman: s("roman") })
}

// `Array.isArray(j && j[0]) ? j[0] : []`
fn parts_of(j: &Value) -> Vec<Value> {
    let first = match j {
        Value::Array(a) => a.first(),
        Value::Object(o) => o.get("0"),
        _ => None,
    };
    first.and_then(Value::as_array).cloned().unwrap_or_default()
}

// the piece that says how the words sound: [null, null, null, "roman"]
fn roman_of(parts: &[Value]) -> Option<&str> {
    parts.iter().find_map(|p| {
        let a = p.as_array()?;
        if a.first().is_some_and(|x| !x.is_null()) {
            return None;
        }
        a.get(3)?.as_str()
    })
}

impl Translator {
    pub fn new(host: Arc<dyn Host>, opts: TranslatorOptions) -> Translator {
        let file = host.data().join("translate-cache.json");
        let mut cache = IndexMap::new();
        let kept = std::fs::read_to_string(&file).ok().and_then(|s| serde_json::from_str::<serde_json::Map<String, Value>>(&s).ok());
        for (k, v) in kept.unwrap_or_default() {
            let c = match &v {
                Value::Array(a) => Cached::Many(a.iter().map(tr_of).collect()),
                _ => match tr_of(&v) {
                    Some(t) => Cached::One(t),
                    None => continue,
                },
            };
            cache.insert(k, c);
        }
        let agent = http_agent(Some(Duration::from_millis(opts.timeout_ms)));
        let state = State { cache, lines_pending: HashMap::new(), passage_pending: HashMap::new(), dirty: false, saving: false };
        Translator(Arc::new(Inner { host, opts, file, agent, state: Mutex::new(state), google: Mutex::new(Google::default()) }))
    }

    fn now(&self) -> u64 {
        (self.0.opts.now)()
    }
    fn log(&self, m: &str) {
        self.0.host.log_line("app", m);
    }

    // kept on disk 5 s after the last change, the newest 5,000 lines
    fn save_locked(&self, st: &mut State) {
        st.dirty = true;
        if st.saving {
            return;
        }
        st.saving = true;
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            me.write_cache();
        });
    }

    fn write_cache(&self) {
        let mut st = lock(&self.0.state);
        st.saving = false;
        if !st.dirty {
            return;
        }
        st.dirty = false;
        if st.cache.len() > 5000 {
            let extra = st.cache.len() - 5000;
            st.cache.drain(..extra);
        }
        let tr = |t: &Tr| serde_json::json!({ "en": t.en, "roman": t.roman });
        let mut obj = serde_json::Map::new();
        for (k, v) in &st.cache {
            let v = match v {
                Cached::One(t) => tr(t),
                Cached::Many(list) => Value::Array(list.iter().map(|t| t.as_ref().map(tr).unwrap_or(Value::Null)).collect()),
            };
            obj.insert(k.clone(), v);
        }
        let text = serde_json::to_string(&Value::Object(obj)).unwrap_or_default();
        if let Err(e) = std::fs::write(&self.0.file, text) {
            self.log(&format!("Translations not kept: {e}"));
        }
    }

    /// Writes what is waiting to be kept now (as the app closes; it was kept 5 s after the last change).
    pub fn flush(&self) {
        let dirty = lock(&self.0.state).dirty;
        if dirty {
            self.write_cache();
        }
    }

    /// Until when Google is left alone (ms; 0 or past: it is asked).
    pub fn resting_until(&self) -> u64 {
        lock(&self.0.google).rest_until
    }

    // Google's free translator answers "too many requests" (429) when one network asks it too often. It is then left
    // alone for a while (1 minute, then 2, 4… up to 15 while it keeps refusing), and lines asked for meanwhile come back
    // at once, with when it will be asked again. (5 Dec, the church laptop: "the translator is busy" did not go away. Each
    // refusal was asked again at once, and the phone's Live tab asked again every second, so Google kept refusing.) The
    // requests go one at a time, at least 1.5 s apart.
    fn google(&self, q: &str, to: &str) -> Result<Value, TrError> {
        let mut g = lock(&self.0.google);
        if self.now() < g.rest_until {
            return Err(TrError::Resting(g.rest_until));
        }
        let w = (g.last_at + self.0.opts.gap_ms) as i64 - self.now() as i64;
        if w > 0 {
            std::thread::sleep(Duration::from_millis(w as u64));
        }
        let now = self.now();
        g.last_at = now;
        g.sent.push_back(now);
        let last_at = now as i64;
        while g.sent.front().is_some_and(|t| (*t as i64) < last_at - 3_600_000) {
            g.sent.pop_front();
        }
        let url = format!("{}?client=gtx&sl=auto&tl={}&dt=t&dt=rm&q={}", self.0.opts.url, to, js::encode_uri_component(q));
        let mut r = match self.0.agent.get(&url).header("User-Agent", "Mozilla/5.0").call() {
            Ok(r) => r,
            Err(ureq::Error::Timeout(_)) => return Err(TrError::Timeout),
            Err(_) => return Err(TrError::Other("fetch failed".into())),
        };
        let status = r.status().as_u16();
        let ok = (200..300).contains(&status);
        let after = r.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(js::parse_int);
        let j: Option<Value> = if ok {
            r.body_mut().read_to_vec().ok().and_then(|b| {
                let s = String::from_utf8_lossy(&b);
                serde_json::from_str(s.trim_start_matches('\u{FEFF}')).ok()
            })
        } else {
            None
        };
        // refused: 429 (or 503), or its "unusual traffic" web page where the answer should be
        if status == 429 || status == 503 || (ok && j.is_none()) {
            g.rest = if g.rest > 0 { g.rest * 2 } else { 60_000 }.min(15 * 60_000);
            let after_ms = after.filter(|a| *a > 0).map(|a| a as u64 * 1000).unwrap_or(0);
            g.rest_until = self.now() + g.rest.max(after_ms);
            let in10 = g.sent.iter().filter(|t| **t as i64 > last_at - 600_000).count();
            let mins = js::round((g.rest_until as f64 - self.now() as f64) / 60e3);
            self.log(&format!(
                "Google Translate refused ({status}{}) after {in10} requests in 10 minutes and {} in the hour: not asked again for {mins} min",
                if ok { ", a web page" } else { "" },
                g.sent.len()
            ));
            return Err(TrError::Resting(g.rest_until));
        }
        if !ok {
            return Err(TrError::Other(format!("the translator answered {status}")));
        }
        g.rest = 0;
        Ok(j.unwrap_or(Value::Null))
    }

    // a line not translated: why, and in how long it is asked again (while Google rests)
    fn failure(&self, e: &TrError, text: &str) -> TrLine {
        let (error, retry_in) = match e {
            TrError::Resting(at) => (
                "Google Translate asked us to wait (too many requests)".to_string(),
                Some((*at as i64 - self.now() as i64).max(1000) as u64),
            ),
            TrError::Timeout => ("the translator did not answer".to_string(), None),
            TrError::Other(m) => (m.clone(), None),
        };
        TrLine { text: text.into(), en: String::new(), roman: String::new(), error: Some(error), retry_in }
    }

    // one request: lines -> [{ en, roman }] in the same order (None where Google's answer could not be matched to a line)
    fn ask(&self, texts: &[String], to: &str) -> Result<Vec<Option<Tr>>, TrError> {
        let q = texts.iter().map(|t| for_google(t)).collect::<Vec<_>>().join("\n");
        let j = self.google(&q, to)?;
        let parts = parts_of(&j);
        // each line's English: the pieces up to one that ends the line (a line of two sentences comes in two pieces)
        let mut en = vec![];
        let mut cur = String::new();
        for p in &parts {
            let Some(a) = p.as_array() else { continue };
            let (Some(p0), Some(p1)) = (a.first().and_then(Value::as_str), a.get(1).and_then(Value::as_str)) else { continue };
            cur.push_str(p0);
            if p1[p1.trim_end_matches(js::is_space).len()..].contains('\n') {
                en.push(js::trim(&cur).to_string());
                cur.clear();
            }
        }
        if !js::trim(&cur).is_empty() {
            en.push(js::trim(&cur).to_string());
        }
        let roman: Vec<&str> = roman_of(&parts).map(|r| r.split('\n').collect()).unwrap_or_default();
        let lined_up = en.len() == texts.len();
        Ok(texts
            .iter()
            .enumerate()
            .map(|(i, t)| {
                lined_up.then(|| Tr {
                    en: en[i].clone(),
                    roman: if roman.len() == texts.len() { friendly(roman[i], t) } else { String::new() },
                })
            })
            .collect())
    }

    // some lines in one request (when Google's answer is not lined up with them, each on its own) -> line -> result
    fn batch(&self, list: &[String], to: &str) -> IndexMap<String, TrLine> {
        let mut res = IndexMap::new();
        let fail = |e: TrError, res: &mut IndexMap<String, TrLine>| {
            for t in list {
                if !res.contains_key(t) {
                    res.insert(t.clone(), self.failure(&e, t));
                }
            }
        };
        match self.ask(list, to) {
            Ok(got) if got.iter().all(Option::is_some) => {
                for (t, g) in list.iter().zip(got) {
                    res.insert(t.clone(), TrLine::of(t, &g.unwrap_or_default()));
                }
            }
            Ok(_) => {
                for t in list {
                    match self.ask(std::slice::from_ref(t), to) {
                        Ok(g) => {
                            res.insert(t.clone(), TrLine::of(t, &g.into_iter().next().flatten().unwrap_or_default()));
                        }
                        Err(e) => {
                            fail(e, &mut res);
                            break;
                        }
                    }
                }
            }
            Err(e) => fail(e, &mut res),
        }
        res
    }

    /// lines -> [{ text, en, roman }] (a line that could not be translated: en '' and error, and retryIn while Google rests)
    pub fn lines(&self, list: &[String], to: &str) -> Vec<TrLine> {
        let to = lang(to);
        let texts = clean(list);
        let key = |t: &str| format!("{to}|{t}");
        let mut own = vec![];
        let jobs: Vec<Option<Arc<BatchJob>>> = {
            let mut st = lock(&self.0.state);
            let mut seen = HashSet::new();
            let want: Vec<&String> = texts
                .iter()
                .filter(|t| !st.cache.contains_key(&key(t)) && !st.lines_pending.contains_key(&key(t)) && seen.insert(t.as_str()))
                .collect();
            // the lines not kept yet, up to 20 (and about 1,500 letters) to a request
            let mut i = 0;
            while i < want.len() {
                let mut b = vec![];
                let mut size = 0;
                while i < want.len() && b.len() < 20 && (b.is_empty() || size + js::len16(want[i]) < 1500) {
                    size += js::len16(want[i]) + 1;
                    b.push(want[i].clone());
                    i += 1;
                }
                let job = BatchJob::new();
                for t in &b {
                    st.lines_pending.insert(key(t), job.clone());
                }
                own.push((b, job));
            }
            // (taken now: a request may answer and be let go meanwhile)
            texts.iter().map(|t| st.lines_pending.get(&key(t)).cloned()).collect()
        };
        // Lines asked for by two phones at once are asked of Google once: the request asking for a line is kept in
        // lines_pending until it answers.
        for (b, job) in own {
            let res = self.batch(&b, &to);
            let mut st = lock(&self.0.state);
            let mut kept = 0;
            for (t, r) in &res {
                if r.error.is_none() {
                    st.cache.insert(key(t), Cached::One(Tr { en: r.en.clone(), roman: r.roman.clone() }));
                    kept += 1;
                }
            }
            if kept > 0 {
                self.save_locked(&mut st);
            }
            for t in &b {
                if st.lines_pending.get(&key(t)).is_some_and(|j| Arc::ptr_eq(j, &job)) {
                    st.lines_pending.remove(&key(t));
                }
            }
            drop(st);
            job.finish(Arc::new(res));
        }
        let mut out = vec![];
        for (i, t) in texts.iter().enumerate() {
            let cached = match lock(&self.0.state).cache.get(&key(t)) {
                Some(Cached::One(tr)) => Some(TrLine::of(t, tr)),
                _ => None,
            };
            let r = cached.or_else(|| jobs[i].as_ref().and_then(|j| j.wait().get(t).cloned()));
            out.push(r.unwrap_or_else(|| TrLine::not_translated(t)));
        }
        out
    }

    /// The lines on the screen translated together, as one passage, so each is put into English with the others around
    /// it (the user, 5 Dec: «take the entire thing on screen and translate it all at once so it has context … then split
    /// that result up»; each line on its own lost what it meant). The lines go numbered, «[1] … [2] …», and Google keeps
    /// the numbers in its English and in how the words sound; the answer is cut at them. When it does not keep them all,
    /// the passage's English is shared out among the lines by their length (until 3.4.21 each line went again on its own,
    /// and «ليه السلطان» came back as "Why the Sultan?"). before: the lines just before them (the slide before, the
    /// sentence said before), sent first for their meaning and not given back (the user, 6 Dec: "give it more context
    /// around it so it can translate correctly"). -> [{ text, en, roman }]
    pub fn together(&self, list: &[String], to: &str, before: &[String]) -> Vec<TrLine> {
        let to = lang(to);
        let texts = clean(list);
        let mut before = clean(before);
        if before.len() > 3 {
            before.drain(..before.len() - 3);
        }
        while !before.is_empty() && js::len16(&before.join(" ")) > 600 {
            before.remove(0);
        }
        // (up to about 1,500 letters a passage: a long screen goes in a few, each of lines that follow one another)
        let mut groups: Vec<(Vec<String>, usize)> = vec![];
        for t in texts {
            let n = js::len16(&t);
            match groups.last_mut() {
                Some(g) if g.1 + n < 1500 => {
                    g.0.push(t);
                    g.1 += n + 6;
                }
                _ => groups.push((vec![t], n + 6)),
            }
        }
        let mut out = vec![];
        for gi in 0..groups.len() {
            let g = &groups[gi].0;
            let ctx: Vec<String> = if gi > 0 {
                let p = &groups[gi - 1].0;
                p[p.len().saturating_sub(2)..].to_vec()
            } else {
                before.clone()
            };
            if g.len() < 2 && ctx.is_empty() {
                out.extend(self.lines(g, &to));
                continue;
            }
            let key = format!("{to}#{}", g.join("\n"));
            let (cached, job, own) = {
                let mut st = lock(&self.0.state);
                match st.cache.get(&key) {
                    Some(Cached::Many(v)) => (Some(v.clone()), None, false),
                    _ => match st.passage_pending.get(&key) {
                        Some(j) => (None, Some(j.clone()), false),
                        None => {
                            let j = PassageJob::new();
                            st.passage_pending.insert(key.clone(), j.clone());
                            (None, Some(j), true)
                        }
                    },
                }
            };
            let got: Vec<Option<TrLine>> = match (cached, job) {
                (Some(v), _) => v.iter().zip(g).map(|(t, line)| t.as_ref().map(|t| TrLine::of(line, t))).collect(),
                (None, Some(job)) => {
                    if own {
                        let r = self.ask_together(g, &to, &ctx);
                        let mut st = lock(&self.0.state);
                        if let Ok(Some(v)) = &r {
                            st.cache.insert(key.clone(), Cached::Many(v.iter().cloned().map(Some).collect()));
                            self.save_locked(&mut st);
                        }
                        if st.passage_pending.get(&key).is_some_and(|j| Arc::ptr_eq(j, &job)) {
                            st.passage_pending.remove(&key);
                        }
                        drop(st);
                        job.finish(r);
                    }
                    match job.wait() {
                        Ok(Some(v)) => v.iter().zip(g).map(|(t, line)| Some(TrLine::of(line, t))).collect(),
                        Ok(None) => vec![],
                        Err(e) => g.iter().map(|t| Some(self.failure(&e, t))).collect(),
                    }
                }
                (None, None) => vec![],
            };
            for (k, t) in g.iter().enumerate() {
                out.push(got.get(k).cloned().flatten().unwrap_or_else(|| TrLine::not_translated(t)));
            }
        }
        out
    }

    /// What `together` would give when it is kept already, without asking Google; None when it is not (a song's slides are
    /// translated ahead, 23 Dec 2026: the slide being sung has its translation at once)
    pub fn kept(&self, list: &[String], to: &str) -> Option<Vec<TrLine>> {
        let (to, g) = (lang(to), clean(list));
        let st = lock(&self.0.state);
        if let Some(Cached::Many(v)) = st.cache.get(&format!("{to}#{}", g.join("\n"))) {
            return Some(v.iter().zip(&g).map(|(t, line)| t.as_ref().map_or_else(|| TrLine::not_translated(line), |t| TrLine::of(line, t))).collect());
        }
        let [line] = g.as_slice() else { return None };
        match st.cache.get(&format!("{to}|{line}")) {
            Some(Cached::One(t)) => Some(vec![TrLine::of(line, t)]),
            _ => None,
        }
    }

    // one request: lines (after the lines before them, for their meaning) -> [{ en, roman }], or None when Google gave nothing
    fn ask_together(&self, texts: &[String], to: &str, ctx: &[String]) -> Result<Option<Vec<Tr>>, TrError> {
        let all: Vec<String> = ctx.iter().chain(texts).cloned().collect();
        let n = all.len();
        let k0 = n - texts.len();
        let q = all.iter().enumerate().map(|(i, t)| format!("[{}] {}", i + 1, for_google(t))).collect::<Vec<_>>().join(" ");
        let j = self.google(&q, to)?;
        let parts = parts_of(&j);
        let said: String = parts.iter().filter_map(|p| p.as_array().and_then(|a| a.first()).and_then(Value::as_str)).collect();
        let Some(en) = cut(&said, n).or_else(|| share(&said, &all, false)) else { return Ok(None) };
        let roman = roman_of(&parts).and_then(|r| cut(r, n).or_else(|| share(r, &all, true)));
        let line = |i: usize, t: &String| Tr {
            en: en.get(k0 + i).cloned().unwrap_or_default(),
            roman: match roman.as_ref().and_then(|r| r.get(k0 + i)) {
                Some(x) if !x.is_empty() => friendly(x, t),
                _ => String::new(),
            },
        };
        Ok(Some(texts.iter().enumerate().map(|(i, t)| line(i, t)).collect()))
    }
}

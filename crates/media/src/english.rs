//! English on the screen: built-in translations (KJV, BSB, WEB, ASV), or ESV / API.Bible (NIV, NKJV…) with the church's
//! own free key. The ESV is fetched verse by verse and at most 500 verses are kept in memory, as its terms require;
//! API.Bible a chapter at a time, kept on this PC.
use crate::js::{self, truthy};
use crate::{http, lock, obj, write_file};
use aca_host::{Host, Module, Request, Response};
use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, LazyLock, Mutex, Weak};
use std::time::Duration;

pub const USFM: [&str; 66] = [
    "GEN", "EXO", "LEV", "NUM", "DEU", "JOS", "JDG", "RUT", "1SA", "2SA", "1KI", "2KI", "1CH", "2CH", "EZR", "NEH", "EST", "JOB", "PSA",
    "PRO", "ECC", "SNG", "ISA", "JER", "LAM", "EZK", "DAN", "HOS", "JOL", "AMO", "OBA", "JON", "MIC", "NAM", "HAB", "ZEP", "HAG", "ZEC",
    "MAL", "MAT", "MRK", "LUK", "JHN", "ACT", "ROM", "1CO", "2CO", "GAL", "EPH", "PHP", "COL", "1TH", "2TH", "1TI", "2TI", "TIT", "PHM",
    "HEB", "JAS", "1PE", "2PE", "1JN", "2JN", "3JN", "JUD", "REV",
];
pub const EN_BOOK_NAMES: [&str; 66] = [
    "genesis", "exodus", "leviticus", "numbers", "deuteronomy", "joshua", "judges", "ruth", "1 samuel", "2 samuel", "1 kings", "2 kings",
    "1 chronicles", "2 chronicles", "ezra", "nehemiah", "esther", "job", "psalms", "proverbs", "ecclesiastes", "song of solomon", "isaiah",
    "jeremiah", "lamentations", "ezekiel", "daniel", "hosea", "joel", "amos", "obadiah", "jonah", "micah", "nahum", "habakkuk", "zephaniah",
    "haggai", "zechariah", "malachi", "matthew", "mark", "luke", "john", "acts", "romans", "1 corinthians", "2 corinthians", "galatians",
    "ephesians", "philippians", "colossians", "1 thessalonians", "2 thessalonians", "1 timothy", "2 timothy", "titus", "philemon", "hebrews",
    "james", "1 peter", "2 peter", "1 john", "2 john", "3 john", "jude", "revelation",
];
/// Each book's chapters (the Arabic Van Dyke's, which the old server counted with, and the KJV's are the same: checked).
pub const CHAPTERS: [u32; 66] = [
    50, 40, 27, 36, 34, 24, 21, 4, 31, 24, 22, 25, 29, 36, 10, 13, 10, 42, 150, 31, 12, 8, 66, 52, 5, 48, 12, 14, 3, 9, 1, 4, 7, 3, 3, 3,
    2, 14, 4, 28, 16, 24, 21, 28, 16, 16, 13, 6, 6, 4, 4, 5, 3, 6, 4, 3, 1, 13, 5, 5, 3, 5, 1, 1, 1, 22,
];
const BUILT_IN: [(&str, &str, &str, &str); 4] = [
    ("kjv", "KJV", "King James Version", "en_kjv.json"),
    ("bsb", "BSB", "Berean Standard Bible", "en_bsb.json"),
    ("web", "WEB", "World English Bible", "en_web.json"),
    ("asv", "ASV", "American Standard Version", "en_asv.json"),
];
const FAMOUS: [&str; 10] = ["NIV", "NKJV", "NLT", "NASB", "CSB", "AMP", "MSG", "NRSV", "RSV", "GNT"];
const AB_KEEP_MS: f64 = 28.0 * 24.0 * 3600.0 * 1000.0;
const AB_RUN_MAX: i64 = 450;

static VERSE_MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([0-9]+)\]").expect("a fixed pattern"));
static KEPT_KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)^(.+):([0-9]+)\.([0-9]+)$").expect("a fixed pattern"));

/// "1 samuel" -> "1 Samuel", "song of solomon" -> "Song of Solomon"
pub fn en_title(b: usize) -> String {
    let mut out = String::new();
    let mut prev_word = false;
    for ch in EN_BOOK_NAMES[b - 1].chars() {
        out.push(if !prev_word && ch.is_ascii_lowercase() { ch.to_ascii_uppercase() } else { ch });
        prev_word = ch.is_ascii_alphanumeric() || ch == '_';
    }
    out.replace(" Of ", " of ")
}
fn chapter_count(b: usize) -> u32 {
    CHAPTERS.get(b.wrapping_sub(1)).copied().unwrap_or(150)
}
/// `s.split(/\[(\d+)\]/)`: the text between the marks, with each mark's number in between.
fn split_marks(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut last = 0;
    for c in VERSE_MARK.captures_iter(s) {
        let m = c.get(0).map_or(0..0, |m| m.range());
        out.push(s[last..m.start].to_string());
        out.push(c[1].to_string());
        last = m.end;
    }
    out.push(s[last..].to_string());
    out
}

/// A chapter of API.Bible: when it was fetched, the token of the answer it came in (for FUMS), its last verse, its text.
pub struct Chapter {
    pub at: f64,
    pub f: Value,
    pub n: i64,
    pub text: IndexMap<i64, String>,
}
fn chapter_of(verses: &[Value], f: Value, at: f64) -> Option<Chapter> {
    let mut text = IndexMap::new();
    for v in verses {
        let n = v.get(0).map(js::number).filter(|x| x.is_finite() && x.fract() == 0.0)? as i64;
        text.insert(n, v.get(1).map(js::string).unwrap_or_else(|| "undefined".into()));
    }
    let n = *text.keys().max()?;
    Some(Chapter { at, f, n, text })
}

type Slot = Arc<(Mutex<Option<Result<Arc<Chapter>, String>>>, Condvar)>;

/// The addresses of the services (the real ones unless the environment says otherwise, as the old ESV_API_BASE,
/// APIBIBLE_BASE and FUMS_BASE), and how long the waits are.
#[derive(Clone, Debug)]
pub struct EnglishConfig {
    pub esv: String,
    pub apibible: String,
    pub fums: String,
    /// the kept chapters are written this long after a new one comes (2 s)
    pub save_after: Duration,
    /// views go to FUMS together this long after the first (3 s)
    pub fums_after: Duration,
}
impl Default for EnglishConfig {
    fn default() -> Self {
        let env = |k: &str, d: &str| std::env::var(k).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| d.into());
        EnglishConfig {
            esv: env("ESV_API_BASE", "https://api.esv.org"),
            apibible: env("APIBIBLE_BASE", "https://rest.api.bible"),
            fums: env("FUMS_BASE", "https://fums.api.bible"),
            save_after: Duration::from_secs(2),
            fums_after: Duration::from_secs(3),
        }
    }
}

#[derive(Default)]
struct Fums {
    queue: Vec<String>,
    timer: bool,
    device: String,
    session: String,
}

pub struct English {
    host: Arc<dyn Host>,
    me: Weak<English>,
    pub config: EnglishConfig,
    /// the ESV's verses ("esv:43.3.16"), the latest used last; and the keys they were fetched with
    verses: Mutex<(String, IndexMap<String, String>)>,
    chapters: Mutex<IndexMap<String, Arc<Chapter>>>,
    pending: Mutex<HashMap<String, Slot>>,
    full: Mutex<HashMap<String, Option<Arc<HashMap<String, Arc<Chapter>>>>>>,
    saving: Mutex<bool>,
    fums: Mutex<Fums>,
}

impl English {
    pub fn new(host: Arc<dyn Host>) -> Arc<Self> {
        Self::with(host, EnglishConfig::default())
    }
    pub fn with(host: Arc<dyn Host>, config: EnglishConfig) -> Arc<Self> {
        Arc::new_cyclic(|me| English {
            host,
            me: me.clone(),
            config,
            verses: Mutex::new((String::new(), IndexMap::new())),
            chapters: Mutex::new(IndexMap::new()),
            pending: Mutex::new(HashMap::new()),
            full: Mutex::new(HashMap::new()),
            saving: Mutex::new(false),
            fums: Mutex::new(Fums { session: uuid::Uuid::new_v4().to_string(), ..Fums::default() }),
        })
    }
    fn setting_str(&self, k: &str) -> Option<String> {
        Some(self.host.setting(k)).filter(truthy).map(|v| js::string(&v))
    }

    /// The verses from the English translation online (`GET /api/verse-en`): `{ version, verses: [{ n, text }], fumsToken? }`
    pub fn online(&self, b: usize, c: u32, v1: u32, v2: u32) -> Result<Value, String> {
        match self.setting_str("englishVersion").as_deref() {
            Some("esv") => self.esv_verses(b, c, v1, v2),
            Some("apibible") => self.api_bible_verses(b, c, v1, v2),
            _ => Err("The English translation is built in.".into()),
        }
    }

    /// The ESV's verses are forgotten (its key changed).
    pub fn clear_verse_cache(&self) {
        lock(&self.verses).1.clear();
    }
    /// How many ESV verses are kept (500 at most).
    pub fn esv_kept(&self) -> usize {
        lock(&self.verses).1.len()
    }

    pub fn esv_verses(&self, b: usize, c: u32, v1: u32, v2: u32) -> Result<Value, String> {
        let key = self.host.secret("esvKey");
        if key.is_empty() {
            return Err("No ESV key yet — add it in Settings → English on screen.".into());
        }
        let k = |v: u32| format!("esv:{b}.{c}.{v}");
        {
            // (another key, other verses: as the old server cleared them when the keys changed)
            let mut cache = lock(&self.verses);
            let keys = format!("{key}|{}", self.host.secret("apiBibleKey"));
            if cache.0 != keys {
                cache.0 = keys;
                cache.1.clear();
            }
        }
        if (v1..=v2).any(|v| !lock(&self.verses).1.contains_key(&k(v))) {
            let q = format!("{} {c}:{v1}{}", en_title(b), if v2 > v1 { format!("-{v2}") } else { String::new() });
            let url = format!(
                "{}/v3/passage/text/?q={}&include-passage-references=false&include-verse-numbers=true\
                 &include-first-verse-numbers=true&include-footnotes=false&include-footnote-body=false&include-headings=false\
                 &include-short-copyright=false&include-selahs=true&indent-paragraphs=0&indent-poetry=false&indent-declares=0\
                 &indent-psalm-doxology=0",
                self.config.esv,
                js::encode_uri_component(&q)
            );
            let r = http::get(&url, 8000, &[("Authorization", &format!("Token {key}"))])?;
            if r.status == 401 || r.status == 403 {
                return Err("The ESV key was not accepted. Check it in Settings → English on screen.".into());
            }
            if !r.ok() {
                return Err(format!("The ESV service answered with error {}", r.status));
            }
            let j = r.json()?;
            let joined: Vec<String> = j
                .get("passages")
                .filter(|p| truthy(p))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|p| if p.is_null() { String::new() } else { js::string(p) })
                .collect();
            let parts = split_marks(&joined.join(" ")); // "[16] For God so loved … [17] …"
            if parts.len() == 1 && !js::trim(&parts[0]).is_empty() {
                self.put(k(v1), js::squash(&parts[0]));
            }
            for i in (1..parts.len()).step_by(2) {
                let n = js::number_str(&parts[i]);
                if n >= f64::from(v1) && n <= f64::from(v2) {
                    self.put(k(n as u32), js::squash(&parts[i + 1]));
                }
            }
        }
        let mut verses = Vec::new();
        for v in v1..=v2 {
            if let Some(t) = self.get(&k(v)).filter(|t| !t.is_empty()) {
                verses.push(json!({ "n": v, "text": t }));
            }
        }
        if verses.is_empty() {
            return Err("The ESV service returned no text for that verse.".into());
        }
        Ok(json!({ "version": "ESV", "verses": verses }))
    }
    fn get(&self, k: &str) -> Option<String> {
        let mut c = lock(&self.verses);
        let v = c.1.shift_remove(k)?;
        c.1.insert(k.to_string(), v.clone());
        Some(v)
    }
    fn put(&self, k: String, v: String) {
        let mut c = lock(&self.verses);
        c.1.insert(k, v);
        while c.1.len() > 500 {
            c.1.shift_remove_index(0);
        }
    }

    // ---- API.Bible a chapter at a time, kept on this PC (begin: test/english.test.js runs this part on its own)
    // A whole chapter is fetched at once (no slower than one verse, and the rest of a reading is then at hand) and kept in
    // data\english-cache.json the way API.Bible's terms allow: fetched again after 28 days (they ask for 30 at most), never
    // more than 450 verses in a row (they allow fewer than 500), not more than 2,000 chapters. Each time its text goes on
    // the screen it is reported to API.Bible's Fair Use system (fums_report) with the token of the answer it came in.

    /// A whole translation kept on this PC, downloaded with its publisher's permission (data\english\<bible id>.json, the
    /// same as the Pi's): every verse comes from it, nothing is fetched (views are still reported, with each chapter's
    /// token). Looked for once a run.
    fn full_for(&self, id: &str) -> Option<Arc<HashMap<String, Arc<Chapter>>>> {
        if let Some(m) = lock(&self.full).get(id) {
            return m.clone();
        }
        let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')).collect();
        let file = self.host.data().join("english").join(format!("{safe}.json"));
        let m = std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|j| {
            let mut m = HashMap::new();
            for (k, e) in j.get("chapters")?.as_object()? {
                if let Some(vs) = e.get("verses").and_then(Value::as_array).filter(|v| !v.is_empty()) {
                    let f = e.get("f").filter(|f| truthy(f)).cloned().unwrap_or(Value::Null);
                    if let Some(ch) = chapter_of(vs, f, 0.0) {
                        m.insert(k.clone(), Arc::new(ch));
                    }
                }
            }
            (!m.is_empty()).then(|| Arc::new(m))
        });
        lock(&self.full).insert(id.to_string(), m.clone());
        m
    }
    fn fresh(&self, id: &str, b: usize, c: u32) -> Option<Arc<Chapter>> {
        lock(&self.chapters).get(&format!("{id}:{b}.{c}")).filter(|e| js::now_ms() as f64 - e.at < AB_KEEP_MS).cloned()
    }
    /// Whether a chapter is kept (`"<bible id>:45.8"`).
    pub fn has_chapter(&self, key: &str) -> bool {
        lock(&self.chapters).contains_key(key)
    }
    /// A chapter, kept or fetched (asked for already: the same answer).
    pub fn chapter(&self, id: &str, b: usize, c: u32) -> Result<Arc<Chapter>, String> {
        if let Some(e) = self.fresh(id, b, c) {
            return Ok(e);
        }
        let key = format!("{id}:{b}.{c}");
        let (slot, mine) = {
            let mut p = lock(&self.pending);
            match p.get(&key) {
                Some(s) => (s.clone(), false),
                None => {
                    let s: Slot = Arc::new((Mutex::new(None), Condvar::new()));
                    p.insert(key.clone(), s.clone());
                    (s, true)
                }
            }
        };
        if mine {
            let r = self.fetch(id, b, c);
            lock(&self.pending).remove(&key);
            *lock(&slot.0) = Some(r.clone());
            slot.1.notify_all();
            return r;
        }
        let mut got = lock(&slot.0);
        while got.is_none() {
            got = slot.1.wait(got).unwrap_or_else(|e| e.into_inner());
        }
        got.clone().unwrap_or_else(|| Err("API.Bible gave no answer".into()))
    }
    fn fetch(&self, id: &str, b: usize, c: u32) -> Result<Arc<Chapter>, String> {
        let usfm = USFM.get(b.wrapping_sub(1)).ok_or("API.Bible has no such chapter in this translation.")?;
        let url = format!(
            "{}/v1/bibles/{}/chapters/{usfm}.{c}?content-type=text&include-notes=false&include-titles=false\
             &include-chapter-numbers=false&include-verse-numbers=true&include-verse-spans=false",
            self.config.apibible,
            js::encode_uri_component(id)
        );
        let r = http::get(&url, 8000, &[("api-key", &self.host.secret("apiBibleKey"))])?;
        if r.status == 401 || r.status == 403 {
            return Err("API.Bible did not accept the key, or this translation is not included in your API.Bible plan.".into());
        }
        if r.status == 404 {
            return Err("API.Bible has no such chapter in this translation.".into());
        }
        if !r.ok() {
            return Err(format!("API.Bible answered with error {}", r.status));
        }
        let j = r.json()?;
        let content = j
            .get("data")
            .filter(|d| truthy(d))
            .and_then(|d| d.get("content"))
            .filter(|x| truthy(x))
            .map(js::string)
            .unwrap_or_default();
        let parts = split_marks(&content); // "[1] There is therefore … [2] For …"
        let mut verses = Vec::new();
        for i in (1..parts.len()).step_by(2) {
            let t = js::squash(&parts[i + 1]);
            if !t.is_empty() {
                verses.push(json!([js::num_value(js::number_str(&parts[i])), t]));
            }
        }
        if verses.is_empty() {
            return Err("API.Bible returned no text for that chapter.".into());
        }
        let f = j
            .get("meta")
            .filter(|m| truthy(m))
            .and_then(|m| [m.get("fumsToken"), m.get("fumsId")].into_iter().flatten().find(|x| truthy(x)).cloned());
        let e = self
            .keep(id, b, c, &verses, f.unwrap_or(Value::Null), js::now_ms() as f64)
            .ok_or("API.Bible returned no text for that chapter.")?;
        self.save_soon();
        Ok(e)
    }
    fn keep(&self, id: &str, b: usize, c: u32, verses: &[Value], f: Value, at: f64) -> Option<Arc<Chapter>> {
        let e = Arc::new(chapter_of(verses, f, at)?);
        let mut chs = lock(&self.chapters);
        chs.insert(format!("{id}:{b}.{c}"), e.clone());
        Self::trim(&mut chs, id, b, c);
        Some(e)
    }
    // (the chapters next to each other around this one, across books too, lose the ones at the far end until the run is
    // short enough)
    fn trim(chs: &mut IndexMap<String, Arc<Chapter>>, id: &str, b: usize, c: u32) {
        let key = |x: (usize, u32)| format!("{id}:{}.{}", x.0, x.1);
        let prev = |(x, y): (usize, u32)| {
            if y > 1 {
                Some((x, y - 1))
            } else if x > 1 {
                Some((x - 1, chapter_count(x - 1)))
            } else {
                None
            }
        };
        let next = |(x, y): (usize, u32)| {
            if y < chapter_count(x) {
                Some((x, y + 1))
            } else if x < 66 {
                Some((x + 1, 1))
            } else {
                None
            }
        };
        let mut run = VecDeque::from([(b, c)]);
        let mut p = prev((b, c));
        while let Some(x) = p.filter(|x| chs.contains_key(&key(*x))) {
            run.push_front(x);
            p = prev(x);
        }
        let mut q = next((b, c));
        while let Some(x) = q.filter(|x| chs.contains_key(&key(*x))) {
            run.push_back(x);
            q = next(x);
        }
        let n = |chs: &IndexMap<String, Arc<Chapter>>, x| chs.get(&key(x)).map_or(0, |e| e.n);
        let mut total: i64 = run.iter().map(|x| n(chs, *x)).sum();
        while total > AB_RUN_MAX && run.len() > 1 {
            let at = run.iter().position(|x| *x == (b, c)).unwrap_or(0);
            let drop = if at > run.len() - 1 - at { run.pop_front() } else { run.pop_back() };
            if let Some(d) = drop {
                total -= n(chs, d);
                chs.shift_remove(&key(d));
            }
        }
        if chs.len() > 2000 {
            let mut by_age: Vec<(String, f64)> = chs.iter().map(|(k, e)| (k.clone(), e.at)).collect();
            by_age.sort_by(|x, y| x.1.total_cmp(&y.1));
            for (k, _) in by_age.into_iter().take(200) {
                chs.shift_remove(&k);
            }
        }
    }
    /// The kept chapters, read at the start (those older than 28 days are left out: fetched again when wanted).
    pub fn read_kept(&self) {
        let file = self.host.data().join("english-cache.json");
        let Some(j) = std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return };
        for (key, e) in j.get("chapters").and_then(Value::as_object).into_iter().flatten() {
            let (Some(m), Some(vs)) = (KEPT_KEY.captures(key), e.get("verses").and_then(Value::as_array).filter(|v| !v.is_empty()))
            else {
                continue;
            };
            let at = js::number_at(e, "at");
            if js::now_ms() as f64 - at < AB_KEEP_MS {
                let f = e.get("f").filter(|f| truthy(f)).cloned().unwrap_or(Value::Null);
                self.keep(&m[1], m[2].parse().unwrap_or(0), m[3].parse().unwrap_or(0), vs, f, at);
            }
        }
    }
    fn save_soon(&self) {
        {
            let mut s = lock(&self.saving);
            if *s {
                return;
            }
            *s = true;
        }
        let Some(me) = self.me.upgrade() else { return };
        std::thread::spawn(move || {
            std::thread::sleep(me.config.save_after);
            me.write_kept();
        });
    }
    /// API.Bible's chapters written now if they are waiting to be (as the app closes).
    pub fn flush(&self) {
        if *lock(&self.saving) {
            self.write_kept();
        }
    }
    fn write_kept(&self) {
        {
            let mut s = lock(&self.saving);
            if !*s {
                return;
            }
            *s = false;
        }
        {
            let me = self;
            let now = js::now_ms() as f64;
            let mut chapters = serde_json::Map::new();
            for (k, e) in lock(&me.chapters).iter().filter(|(_, e)| now - e.at < AB_KEEP_MS) {
                let verses: Vec<Value> = e.text.iter().map(|(n, t)| json!([n, t])).collect();
                chapters.insert(k.clone(), json!({ "at": js::num_value(e.at), "f": e.f, "verses": verses }));
            }
            let text = json!({ "v": 1, "chapters": chapters }).to_string();
            let _ = write_file(&me.host.data().join("english-cache.json"), text.as_bytes()); // (else kept in memory only)
        }
    }

    pub fn api_bible_verses(&self, b: usize, c: u32, v1: u32, v2: u32) -> Result<Value, String> {
        let id = self.setting_str("apiBibleId");
        let (Some(id), false) = (id, self.host.secret("apiBibleKey").is_empty()) else {
            return Err("Choose the API.Bible translation in Settings → English on screen.".into());
        };
        let name = self.setting_str("apiBibleAbbr").unwrap_or_else(|| "API.Bible".into());
        let full = self.full_for(&id);
        let e = match full.as_ref().and_then(|m| m.get(&format!("{b}.{c}")).cloned()) {
            Some(e) => e,
            None => self.chapter(&id, b, c)?,
        };
        // (near the end of the chapter, the next one is fetched before it is needed)
        if full.is_none() && i64::from(v2) + 3 > e.n {
            let nx = if c < chapter_count(b) {
                Some((b, c + 1))
            } else if b < 66 {
                Some((b + 1, 1))
            } else {
                None
            };
            if let (Some((nb, nc)), Some(me)) = (nx, self.me.upgrade()) {
                std::thread::spawn(move || drop(me.chapter(&id, nb, nc)));
            }
        }
        let verses: Vec<Value> = (v1..=v2)
            .filter_map(|v| e.text.get(&i64::from(v)).filter(|t| !t.is_empty()).map(|t| json!({ "n": v, "text": t })))
            .collect();
        if verses.is_empty() {
            return Err(format!("The {name} does not have this verse."));
        }
        Ok(json!({ "version": name, "verses": verses, "fumsToken": e.f }))
    }

    /// The first request to API.Bible after a start is the slowest (finding the server, the secure connection): it is
    /// made at the start (the translation's details, no text), not with the first verse.
    pub fn warm(&self) {
        let key = self.host.secret("apiBibleKey");
        let Some(id) = self.setting_str("apiBibleId") else { return };
        if self.setting_str("englishVersion").as_deref() != Some("apibible") || key.is_empty() || self.full_for(&id).is_some() {
            return;
        }
        let url = format!("{}/v1/bibles/{}", self.config.apibible, js::encode_uri_component(&id));
        std::thread::spawn(move || drop(http::get(&url, 10000, &[("api-key", &key)])));
    }

    /// API.Bible's Fair Use reports (FUMS v3): text put on the screen, by the token of the answer it came in, with this
    /// PC's own random id (data\fums-device.txt) and one for this run, no names; a few go together a moment later. The
    /// server calls this when a verse with a `fumsToken` goes on the screen.
    pub fn fums_report(&self, token: &str) {
        if token.is_empty() {
            return;
        }
        let mut f = lock(&self.fums);
        if f.device.is_empty() {
            let file = self.host.data().join("fums-device.txt");
            f.device = std::fs::read_to_string(&file).map(|t| js::trim(&t).to_string()).unwrap_or_default();
            let ok = (8..=64).contains(&f.device.len())
                && f.device.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
            if !ok {
                f.device = uuid::Uuid::new_v4().to_string();
                let _ = std::fs::write(&file, format!("{}\n", f.device)); // (a new one next time)
            }
        }
        f.queue.push(token.to_string());
        if !f.timer {
            f.timer = true;
            if let Some(me) = self.me.upgrade() {
                std::thread::spawn(move || me.fums_send());
            }
        }
    }
    fn fums_send(&self) {
        loop {
            std::thread::sleep(self.config.fums_after);
            let (tokens, device, session) = {
                let mut f = lock(&self.fums);
                f.timer = false;
                let n = f.queue.len().min(25);
                (f.queue.drain(..n).collect::<Vec<_>>(), f.device.clone(), f.session.clone())
            };
            if tokens.is_empty() {
                return;
            }
            let q: Vec<String> = tokens.iter().map(|t| format!("t={}", js::encode_uri_component(t))).collect();
            let url = format!("{}/f3?{}&dId={device}&sId={session}", self.config.fums, q.join("&"));
            let _ = http::get(&url, 8000, &[]); // (offline: not reported)
            let mut f = lock(&self.fums);
            if f.queue.is_empty() || f.timer {
                return;
            }
            f.timer = true;
        }
    }
    // ---- API.Bible (end)

    fn api_bible_list(&self, key: &str) -> Result<Vec<Value>, String> {
        let r = http::get(&format!("{}/v1/bibles?language=eng", self.config.apibible), 12000, &[("api-key", key)])?;
        if r.status == 401 || r.status == 403 {
            return Err("API.Bible did not accept that key.".into());
        }
        if !r.ok() {
            return Err(format!("API.Bible answered with error {}", r.status));
        }
        let j = r.json()?;
        let pick = |x: &Value, a: &str, b: &str| {
            [x.get(a), x.get(b)].into_iter().flatten().find(|v| truthy(v)).map_or_else(String::new, js::string)
        };
        Ok(j.get("data")
            .filter(|d| truthy(d))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|x| {
                obj([
                    ("id", x.get("id").cloned()),
                    ("abbr", Some(json!(pick(x, "abbreviationLocal", "abbreviation")))),
                    ("name", Some(json!(pick(x, "nameLocal", "name")))),
                    ("desc", Some(json!(js::trim(&pick(x, "descriptionLocal", "description"))))),
                ])
            })
            .collect())
    }
    /// The API.Bible list, kept in data\apibible-bibles.json (with a fingerprint of the key, never the key), so it is
    /// there at once and without internet; asked for again when it is a week old or the key has changed.
    /// -> (bibles, when they were asked for, the error)
    fn api_bible_bibles(&self, force: bool) -> (Vec<Value>, Value, String) {
        let key = self.host.secret("apiBibleKey");
        if key.is_empty() {
            return (Vec::new(), Value::Null, String::new());
        }
        let mark: String = Sha256::digest(key.as_bytes()).iter().take(6).map(|b| format!("{b:02x}")).collect();
        let file = self.host.data().join("apibible-bibles.json");
        let saved = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .filter(|s| s.get("key").and_then(Value::as_str) == Some(mark.as_str())); // (another key: another list)
        let list = |s: &Value| s.get("bibles").filter(|b| truthy(b)).and_then(Value::as_array).cloned().unwrap_or_default();
        let age = |s: &Value| js::now_ms() as f64 - s.get("fetchedAt").filter(|x| truthy(x)).map_or(0.0, js::number);
        if let Some(s) = saved.as_ref().filter(|s| !force && age(s) < 7.0 * 864e5) {
            return (list(s), s.get("fetchedAt").cloned().unwrap_or(Value::Null), String::new());
        }
        match self.api_bible_list(&key) {
            Ok(bibles) => {
                let at = js::now_ms();
                let text = js::pretty1(&json!({ "key": mark, "fetchedAt": at, "bibles": bibles }));
                let _ = write_file(&file, text.as_bytes()); // (read-only folder)
                (bibles, json!(at), String::new())
            }
            // no internet, or the key was refused: the list from before
            Err(e) => match saved {
                Some(s) => (list(&s), s.get("fetchedAt").cloned().unwrap_or(Value::Null), e),
                None => (Vec::new(), Value::Null, e),
            },
        }
    }

    /// Every English translation to choose from, in one list (`GET /api/english/list`): the four on this PC, the ESV,
    /// and all that the church's API.Bible key gives.
    pub fn english_list(&self, force: bool) -> Value {
        let (bibles, checked, error) = self.api_bible_bibles(force);
        let mut items: Vec<Value> = BUILT_IN
            .iter()
            .map(|(v, abbr, name, file)| {
                // (plain, or packed as the program ships it: <file>.gz)
                let ready = [file.to_string(), format!("{file}.gz")]
                    .iter()
                    .any(|f| std::fs::metadata(self.host.data().join(f)).is_ok_and(|m| m.len() > 100_000));
                json!({ "v": v, "abbr": abbr, "name": name, "where": "pc", "ready": ready })
            })
            .collect();
        items.push(json!({ "v": "esv", "abbr": "ESV", "name": "English Standard Version", "where": "esv" }));
        let chosen = (self.setting_str("englishVersion").as_deref() == Some("apibible")).then(|| self.host.setting("apiBibleId"));
        let mut online: Vec<Value> = bibles
            .into_iter()
            // (the same text is on this PC)
            .filter(|b| !BUILT_IN.iter().any(|x| x.1 == text_of(b, "abbr").to_uppercase()) || chosen.as_ref().is_some_and(|id| b.get("id") == Some(id)))
            .collect();
        order_bibles(&mut online);
        for b in online {
            items.push(obj([
                ("v", Some(json!("apibible"))),
                ("id", b.get("id").cloned()),
                ("abbr", b.get("abbr").cloned()),
                ("name", b.get("name").cloned()),
                ("desc", b.get("desc").cloned()),
                ("where", Some(json!("apibible"))),
            ]));
        }
        json!({
            "items": items,
            "esvKey": !self.host.secret("esvKey").is_empty(),
            "apiBibleKey": !self.host.secret("apiBibleKey").is_empty(),
            "apiBibleCheckedAt": if truthy(&checked) { checked } else { Value::Null },
            "apiBibleError": error,
        })
    }
}

fn text_of(b: &Value, k: &str) -> String {
    b.get(k).map(js::string).unwrap_or_default()
}
/// The famous translations first (NIV, NKJV, NLT…), then by abbreviation and description as `localeCompare` orders them.
pub fn order_bibles(list: &mut [Value]) {
    let rank = |b: &Value| FAMOUS.iter().position(|f| *f == text_of(b, "abbr").to_uppercase()).unwrap_or(FAMOUS.len());
    list.sort_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            .then_with(|| js::locale_compare(&text_of(a, "abbr"), &text_of(b, "abbr")))
            .then_with(|| js::locale_compare(&text_of(a, "desc"), &text_of(b, "desc")))
    });
}

impl Module for English {
    fn name(&self) -> &'static str {
        "english"
    }
    fn handle(&self, req: &Request) -> Option<Response> {
        Some(match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/api/verse-en") => {
                let q = |k: &str| js::parse_int(req.query(k)).unwrap_or(f64::NAN);
                let (b, c, v) = (q("b"), q("c"), q("v"));
                let e = Some(q("e")).filter(|e| *e != 0.0 && !e.is_nan()).unwrap_or(v).min(v + 7.0);
                if !(b >= 1.0 && b <= 66.0 && c >= 1.0 && v >= 1.0) {
                    return Some(Response::error(400, "bad reference"));
                }
                let big = f64::from(u32::MAX - 8);
                let (c, v, e) = (c.min(big) as u32, v.min(big) as u32, e.min(big) as u32);
                match self.online(b as usize, c, v, v.max(e)) {
                    Ok(r) => Response::ok(&r),
                    Err(err) => Response::error(502, &err),
                }
            }
            ("GET", "/api/english/list") => Response::ok(&self.english_list(req.query("refresh") == Some("1"))),
            ("POST", "/api/english/test") => match self.online(43, 3, 16, 16) {
                Ok(r) => Response::ok(&json!({ "ok": true, "version": r["version"], "text": r["verses"][0]["text"] })),
                Err(e) => Response::ok(&json!({ "ok": false, "error": e })),
            },
            _ => return None,
        })
    }
    /// API.Bible's chapters kept on this PC read; the first request to it made now.
    fn start(&self) {
        self.read_kept();
        self.warm();
    }
}

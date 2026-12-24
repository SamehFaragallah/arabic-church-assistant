//! What the tests share: the Bibles in data/ and their indexes (built once), a console without a screen (`Desk`, the old
//! test's desk()), and JSON compared the way the JS's numbers mean it.
#![allow(dead_code)]

use aca_director::{Card, Director, DirectorOpts, Effect, Finished, Settings, ShowRef, Shown, Slides};
use aca_quotes::{Detector, DetectorOpts, FuzzyQuoteIndex, QuoteIndex, Tokenizer};
use aca_text::{Bible, Passage, ref_label};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

pub fn data(name: &str) -> String {
    format!("{}/../../data/{name}", env!("CARGO_MANIFEST_DIR"))
}
pub fn test_data(name: &str) -> String {
    format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))
}
pub fn bible(name: &str) -> Bible {
    let text = std::fs::read_to_string(data(name)).unwrap_or_else(|e| panic!("data/{name}: {e}"));
    Bible::from_json(&text).unwrap_or_else(|e| panic!("data/{name}: {e}"))
}

/// The Arabic Bible, the English translations on this PC (kjv, bsb, web, asv) and the indexes over them, as the old
/// tests build them
pub struct World {
    pub ar: Arc<Bible>,
    pub en: Vec<Arc<Bible>>,
    pub qi: Arc<QuoteIndex>,
    pub fi: Arc<FuzzyQuoteIndex>,
    pub qe: Arc<QuoteIndex>,
    pub fe: Arc<FuzzyQuoteIndex>,
}
pub static WORLD: LazyLock<World> = LazyLock::new(|| {
    let ar = Arc::new(bible("ar_vandyke.json"));
    let en: Vec<Arc<Bible>> = ["en_kjv", "en_bsb", "en_web", "en_asv"].iter().map(|f| Arc::new(bible(&format!("{f}.json")))).collect();
    let mut qi = QuoteIndex::new(Tokenizer::Arabic);
    qi.build(&[&ar]);
    let mut fi = FuzzyQuoteIndex::new(Tokenizer::Arabic);
    fi.build(&ar);
    let mut qe = QuoteIndex::new(Tokenizer::English);
    let refs: Vec<&Bible> = en.iter().map(|b| b.as_ref()).collect();
    qe.build(&refs);
    let mut fe = FuzzyQuoteIndex::new(Tokenizer::English);
    let mut list = Vec::new();
    for b in &en {
        for bk in 1..=66 {
            for c in 1..=b.chapter_count(bk) {
                for v in 1..=b.verse_count(bk, c) {
                    list.push((bk, c, v, b.verse(bk, c, v).unwrap_or("")));
                }
            }
        }
    }
    fe.build_from(list);
    World { ar, en, qi: Arc::new(qi), fi: Arc::new(fi), qe: Arc::new(qe), fe: Arc::new(fe) }
});

/// The same JSON, numbers compared as the doubles they are (3 and 3.0 are one number), keys in any order.
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

/// The old tests' eq(name, got, want): JSON compared, failures listed, counted.
#[derive(Default)]
pub struct Checks {
    pub pass: usize,
    pub fail: Vec<String>,
}
impl Checks {
    pub fn eq<A: serde::Serialize, B: serde::Serialize>(&mut self, name: &str, got: A, want: B) {
        let (g, w) = (serde_json::to_value(got).unwrap_or(Value::Null), serde_json::to_value(want).unwrap_or(Value::Null));
        if same(&g, &w) {
            self.pass += 1;
        } else {
            self.fail.push(format!("FAIL {name}\n   got:  {g}\n   want: {w}"));
        }
    }
    pub fn done(&self, what: &str) {
        for f in &self.fail {
            eprintln!("{f}");
        }
        eprintln!("{what}: {} passed, {} failed", self.pass, self.fail.len());
        assert!(self.fail.is_empty(), "{what}: {} failed", self.fail.len());
    }
}

/// what the desk saw put up: { label, why, t, ref }
#[derive(Debug, Clone)]
pub struct Sh {
    pub label: String,
    pub why: String,
    pub t: f64,
    pub r: Shown,
}
/// a card the desk listed: { label, source, auto }
#[derive(Debug, Clone)]
pub struct Cd {
    pub label: String,
    pub source: String,
    pub auto: bool,
}

pub fn label_en(r: &Shown) -> String {
    ref_label(&Passage { book: r.book, chapter: Some(r.chapter), verse: Some(r.verse), verse_end: r.verse_end }, true, false)
}

/// A console without a screen: what the rules would show, and the cards they would list (the old test's desk()).
/// Its clock is in seconds (k.t); the rules see k.t * 1000.
pub struct Desk {
    clock: Arc<AtomicU64>,
    pub d: Director,
    pub shows: Vec<Sh>,
    pub cards: Vec<Cd>,
    pub held: Vec<String>,
}
impl Desk {
    pub fn new(over: Value) -> Desk {
        let w = &*WORLD;
        let mut s = json!({ "autoShow": true, "autoShowQuotes": true, "catchQuotes": true, "navFollow": true, "readAlong": true, "readEnd": true,
            "readLead": 0, "cardOnly": [] });
        if let (Some(o), Some(m)) = (s.as_object_mut(), over.as_object()) {
            for (k, v) in m {
                o.insert(k.clone(), v.clone());
            }
        }
        let model = s.get("model").and_then(Value::as_str).unwrap_or("").to_string();
        let quotes = aca_director::types::truthy(s.get("catchQuotes").unwrap_or(&Value::Null));
        let mut o = DetectorOpts { quotes, ..DetectorOpts::default() };
        o.tune(Detector::tuning(&model));
        let mut det = Detector::new(w.ar.clone(), o);
        det.set_quote_index(w.qi.clone());
        det.set_fuzzy_quote_index(w.fi.clone());
        det.set_english_quote_index(w.qe.clone());
        det.set_english_fuzzy_index(w.fe.clone());
        let clock = Arc::new(AtomicU64::new(1000f64.to_bits()));
        let c = clock.clone();
        let now: aca_director::Clock = Arc::new(move || f64::from_bits(c.load(Ordering::Relaxed)) * 1000.0);
        let d = Director::new(w.ar.clone(), det, DirectorOpts { settings: Settings::new(s), english: w.en.clone(), now: Some(now) });
        Desk { clock, d, shows: Vec::new(), cards: Vec::new(), held: Vec::new() }
    }
    pub fn t(&self) -> f64 {
        f64::from_bits(self.clock.load(Ordering::Relaxed))
    }
    pub fn set_t(&self, t: f64) {
        self.clock.store(t.to_bits(), Ordering::Relaxed);
    }
    /// what the rules asked for since the last call
    pub fn pump(&mut self) {
        let t = self.t();
        for e in self.d.drain() {
            match e {
                Effect::Card(c, info) => {
                    self.cards.push(Cd { label: format!("{}{}", c.label_en, if c.probable { "?" } else { "" }), source: c.source.as_str().into(), auto: info.auto });
                    if let Some(h) = info.held.filter(|h| !h.is_empty()) {
                        self.held.push(h);
                    }
                }
                Effect::Show(r, why) => self.shows.push(Sh { label: label_en(&r), why, t, r }),
                Effect::Sighted(_) => {}
            }
        }
    }
    /// time passes (the console looks once a second)
    pub fn go(&mut self, to: f64) {
        let mut t = self.t().floor() + 1.0;
        while t <= to {
            self.set_t(t);
            self.d.tick();
            self.pump();
            t += 1.0;
        }
        self.set_t(to);
    }
    pub fn wait(&mut self, s: f64) {
        self.go(self.t() + s);
    }
    /// a finished sentence, `after` seconds on (the old test's default: 6)
    pub fn say(&mut self, text: &str, after: f64) -> Finished {
        self.go(self.t() + after);
        let r = self.d.final_(text, false, None, None);
        self.pump();
        r
    }
    /// words still being said (the old test's default: 0.4 s on)
    pub fn hear(&mut self, text: &str, after: f64) {
        self.go(self.t() + after);
        self.d.interim(text, None);
        self.pump();
    }
    /// … word by word
    pub fn read(&mut self, text: &str, each: f64) {
        let w: Vec<&str> = text.split(' ').collect();
        for i in 1..=w.len() {
            self.hear(&w[..i].join(" "), each);
        }
    }
    pub fn show(&mut self, r: ShowRef, why: &str) {
        self.d.show(r, Some(why));
        self.pump();
    }
    pub fn on_screen(&mut self, kind: &str, r: Option<ShowRef>, back: bool) {
        self.d.on_screen(kind, r, back);
        self.pump();
    }
    pub fn labels(&self) -> Vec<String> {
        self.shows.iter().map(|s| s.label.clone()).collect()
    }
    pub fn last(&self) -> (Option<String>, Option<String>) {
        self.shows.last().map_or((None, None), |s| (Some(s.label.clone()), Some(s.why.clone())))
    }
    pub fn last_label(&self) -> Option<String> {
        self.shows.last().map(|s| s.label.clone())
    }
    pub fn covered(&self, book: u8, chapter: i64) -> Vec<i64> {
        let mut out = std::collections::BTreeSet::new();
        for s in &self.shows {
            if s.r.book == book && s.r.chapter == chapter {
                for v in s.r.verse..=s.r.end() {
                    out.insert(v);
                }
            }
        }
        out.into_iter().collect()
    }
    pub fn card_labels(&self) -> Vec<String> {
        self.cards.iter().map(|c| c.label.clone()).collect()
    }
    /// replays a fixture: each sentence and the words as they arrived, at their time in the recording
    pub fn replay(file: &str, over: Value, first: impl FnOnce(&mut Desk)) -> Desk {
        let mut k = Desk::new(over);
        first(&mut k);
        let text = std::fs::read_to_string(test_data(&format!("fixtures/{file}"))).unwrap_or_else(|e| panic!("{file}: {e}"));
        for line in text.split('\n').filter(|l| !l.is_empty()) {
            let Ok(it) = serde_json::from_str::<Value>(line) else { continue };
            let t = it.get("t").and_then(Value::as_f64).unwrap_or(0.0);
            let x = it.get("x").and_then(Value::as_str).unwrap_or("");
            let fin = it.get("f").is_some_and(aca_director::types::truthy);
            let seg = it.get("seg").and_then(Value::as_f64);
            k.go(1000.0 + t);
            if fin {
                k.d.final_(x, false, seg, None);
            } else {
                k.d.interim(x, seg);
            }
            k.pump();
        }
        k
    }
}
pub fn found_labels(r: &Finished) -> Vec<String> {
    r.found.iter().map(|c: &Card| c.label_en.clone()).collect()
}

/// a gzipped JSON dump of tests/js/dump.js
pub fn gz(name: &str) -> Value {
    let path = test_data(name);
    let f = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{path} (node crates/director/tests/js/dump.js): {e}"));
    serde_json::from_reader(std::io::BufReader::new(flate2::read::GzDecoder::new(f))).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The songs (1 in 12 of Tasbe7na's, as the dump took them), their titles, and their slides' index as the console builds it
pub struct Songs {
    pub titles: Vec<String>,
    pub slides: Slides,
}
pub static SONGS: LazyLock<Songs> = LazyLock::new(|| {
    let j = gz("songs.json.gz");
    let songs = j["songs"].as_array().cloned().unwrap_or_default();
    let titles = songs.iter().map(|s| s[1].as_str().unwrap_or("").to_string()).collect();
    let mut list: Vec<(i64, i64, i64, String)> = Vec::new();
    for (si, s) in songs.iter().enumerate() {
        let mut k = 0;
        for v in s[3].as_array().into_iter().flatten() {
            for sl in v[1].as_array().into_iter().flatten() {
                let lines: Vec<String> = sl.as_array().into_iter().flatten().map(|l| no_rep(l.as_str().unwrap_or(""))).collect();
                list.push((si as i64, k, 0, lines.join(" ")));
                k += 1;
            }
        }
    }
    Songs { titles, slides: Slides::build(list.iter().map(|(a, b, c, t)| (*a, *b, *c, t.as_str()))) }
});
/// app.js's noRep: a line without its « ×N» at the end
pub fn no_rep(l: &str) -> String {
    if let Some(i) = l.rfind(" ×") {
        let n = &l[i + " ×".len()..];
        if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
            return l[..i].to_string();
        }
    }
    l.to_string()
}

//! What the tests share: the Bibles in data/ and their indexes (built once), a stand-in for the app's server (`Srv`), and
//! a page without a screen (`Page`): it drives the brain as the console does and does what comes back as the console
//! and the server would (a verse or slide sent up comes back as the server's 'screen' event).
#![allow(dead_code)]

use aca_brain::{AutoBrain, Clock, Prebuilt, Source};
use aca_console::model::{Card, Lyrics, Song, VRef, Vid, default_settings};
use aca_console::{Act, Brain, Heard};
use aca_quotes::{FuzzyQuoteIndex, QuoteIndex, SecondLook, Tokenizer};
use aca_text::Bible;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

pub fn data(name: &str) -> String {
    format!("{}/../../data/{name}", env!("CARGO_MANIFEST_DIR"))
}
pub fn bible(name: &str) -> Bible {
    let text = std::fs::read_to_string(data(name)).unwrap_or_else(|e| panic!("data/{name}: {e}"));
    Bible::from_json(&text).unwrap_or_else(|e| panic!("data/{name}: {e:?}"))
}
pub fn fixture(name: &str) -> String {
    format!("{}/../director/tests/data/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// The Arabic Bible, the English translations (kjv, bsb, web, asv) and the indexes over them, as the console and the
/// brain build them
pub struct World {
    pub ar: Arc<Bible>,
    pub fi: Arc<FuzzyQuoteIndex>,
    pub qi: Arc<QuoteIndex>,
    pub second: Arc<SecondLook>,
    pub en: Vec<Arc<Bible>>,
    pub qe: Arc<QuoteIndex>,
    pub fe: Arc<FuzzyQuoteIndex>,
}
pub static WORLD: LazyLock<World> = LazyLock::new(|| {
    let ar = Arc::new(bible("ar_vandyke.json"));
    let mut fi = FuzzyQuoteIndex::new(Tokenizer::Arabic);
    fi.build(&ar);
    let mut qi = QuoteIndex::new(Tokenizer::Arabic);
    qi.build(&[&ar]);
    let second = Arc::new(SecondLook::new(&ar));
    let en: Vec<Arc<Bible>> = aca_brain::BUILT_IN_EN.iter().map(|v| Arc::new(bible(&format!("en_{v}.json")))).collect();
    let (qe, fe, kept) = match aca_brain_english(en.clone()) {
        Some(x) => x,
        None => panic!("english"),
    };
    World { ar, fi: Arc::new(fi), qi: Arc::new(qi), second, en: kept, qe, fe }
});
/// the English indexes as the brain builds them (through its own `english`)
fn aca_brain_english(en: Vec<Arc<Bible>>) -> Option<(Arc<QuoteIndex>, Arc<FuzzyQuoteIndex>, Vec<Arc<Bible>>)> {
    let mut qe = QuoteIndex::new(Tokenizer::English);
    for b in &en {
        qe.add_bible(b);
    }
    qe.set_ready(true);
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
    Some((Arc::new(qe), Arc::new(fe), en))
}

/// The songs' words (lyrics.json made from data/songs.db by aca-media, as the app makes it; kept in cargo's tmp folder)
/// and the slides' index the console builds over them
pub struct Songs {
    pub lyrics: Arc<Lyrics>,
    pub slides: Arc<FuzzyQuoteIndex>,
    pub passes: Value,
}
pub static SONGS: LazyLock<Songs> = LazyLock::new(|| {
    let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("lyrics.json");
    if !out.exists() {
        if let Err(e) = aca_media::lyrics::import(std::path::Path::new(&data("songs.db")), &out) {
            panic!("songs.db: {e}");
        }
    }
    let text = std::fs::read_to_string(&out).unwrap_or_else(|e| panic!("lyrics.json: {e}"));
    let j: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("lyrics.json: {e}"));
    songs_of(&j)
});
pub fn songs_of(j: &Value) -> Songs {
    let songs: Vec<Song> = j.get("songs").and_then(Value::as_array).map(|a| a.iter().filter_map(Song::from_json).collect()).unwrap_or_default();
    let by_id = songs.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
    let lyrics = Lyrics { songs, by_id, text: Vec::new() };
    // (app.js 2244: every slide's words as [song, slide, 0, words], «×N» taken off)
    let mut list: Vec<(i64, i64, i64, String)> = Vec::new();
    for (si, s) in lyrics.songs.iter().enumerate() {
        let mut k = 0;
        for v in &s.verses {
            for sl in &v.1 {
                list.push((si as i64, k, 0, sl.iter().map(|l| aca_console::model::no_rep(l)).collect::<Vec<_>>().join(" ")));
                k += 1;
            }
        }
    }
    let mut fi = FuzzyQuoteIndex::default();
    fi.build_from(list.iter().map(|(a, b, c, t)| (*a, *b, *c, t.as_str())));
    Songs { lyrics: Arc::new(lyrics), slides: Arc::new(fi), passes: j.get("passes").cloned().unwrap_or(json!({})) }
}

/// The app's server as far as the brain asks it (its GETs), from the files in data/
#[derive(Default)]
pub struct Srv {
    /// the paths asked for, in order
    pub asked: Mutex<Vec<String>>,
    /// which built-in English translations this PC has (all four when empty)
    pub english: Vec<&'static str>,
    /// YouTube's answer for a search (the query as it came, decoded): its videos; anything else: none
    pub youtube: HashMap<String, Value>,
    pub youtube_down: bool,
    pub phrases: Option<Value>,
}
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(x) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(x);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
impl Source for Srv {
    fn get_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        if let Ok(mut a) = self.asked.lock() {
            a.push(path.to_string());
        }
        let ok = |v: Value| Ok(v.to_string().into_bytes());
        if path == "/api/phrases" {
            return ok(json!({ "phrases": self.phrases.clone().unwrap_or_else(aca_quotes::default_phrases_json) }));
        }
        if path == "/api/status" {
            let have: Map<String, Value> =
                aca_brain::BUILT_IN_EN.iter().map(|v| (v.to_string(), json!(self.english.is_empty() || self.english.contains(v)))).collect();
            return ok(json!({ "english": have }));
        }
        if let Some(v) = path.strip_prefix("/api/bible/en?v=") {
            if !self.english.is_empty() && !self.english.contains(&v) {
                return Err("HTTP 404".into());
            }
            return std::fs::read(data(&format!("en_{v}.json"))).map_err(|e| e.to_string());
        }
        if let Some(q) = path.strip_prefix("/api/youtube/search?q=") {
            if self.youtube_down {
                return Err("HTTP 502".into());
            }
            let q = decode(q);
            return ok(json!({ "videos": self.youtube.get(&q).cloned().unwrap_or(json!([])) }));
        }
        Err(format!("HTTP 404 {path}"))
    }
}

/// what the page saw put up: (label, why, t in s, ref)
#[derive(Debug, Clone)]
pub struct Sh {
    pub label: String,
    pub why: String,
    pub t: f64,
    pub r: VRef,
}

/// The settings the old Director tests ran with, over the console's defaults
pub fn desk_settings(over: Value) -> Value {
    let mut s: Map<String, Value> = default_settings();
    for (k, v) in json!({ "autoShow": true, "autoShowQuotes": true, "catchQuotes": true, "navFollow": true, "readAlong": true, "readEnd": true,
        "readLead": 0, "cardOnly": [] })
    .as_object()
    .into_iter()
    .flatten()
    {
        s.insert(k.clone(), v.clone());
    }
    for (k, v) in over.as_object().into_iter().flatten() {
        s.insert(k.clone(), v.clone());
    }
    Value::Object(s)
}

/// A console without a screen: the brain driven as app.js drove the rules, the server's echo of what goes up, and a
/// record of everything that came back. Its clock is in seconds (t); the brain gets ms.
pub struct Page {
    pub b: AutoBrain,
    pub t: f64,
    pub screen: Value,
    pub shows: Vec<Sh>,
    pub cards: Vec<Card>,
    pub acts: Vec<Act>,
    pub heard: Vec<Heard>,
    pub srv: Arc<Srv>,
    /// the slides put up: (song, slide, why, t)
    pub slides: Vec<(i64, usize, String, f64)>,
    /// the band playing: the music meter's level, sent twice a second (None: no music events)
    pub band: Option<f64>,
}
impl Page {
    /// a page with the shared indexes (built once for all the tests)
    pub fn new(over: Value) -> Page {
        Page::with(over, Srv::default(), true)
    }
    pub fn with(over: Value, srv: Srv, prebuilt: bool) -> Page {
        let w = &*WORLD;
        Page::custom(over, srv, prebuilt.then(|| Prebuilt { quotes: w.qi.clone(), second: Some(w.second.clone()), english: Some((w.qe.clone(), w.fe.clone(), w.en.clone())) }))
    }
    /// indexes given (pre: Some, then waited for) or built by the brain (None)
    pub fn custom(over: Value, srv: Srv, pre: Option<Prebuilt>) -> Page {
        let w = &*WORLD;
        let srv = Arc::new(srv);
        let src: Arc<dyn Source> = srv.clone();
        let mut b = AutoBrain::with_clock(Some(src), Clock::manual(1000.0 * 1000.0));
        let prebuilt = pre.is_some();
        if let Some(p) = pre {
            b = b.prebuilt(p);
        }
        b.settings(&desk_settings(over));
        let mut p = Page { b, t: 1000.0, screen: json!({ "type": "clear" }), shows: vec![], cards: vec![], acts: vec![], heard: vec![], srv, slides: vec![], band: None };
        p.b.bible(w.ar.clone(), Some(w.fi.clone()));
        if prebuilt {
            p.b.settle();
        }
        p
    }
    pub fn ms(&self) -> f64 {
        self.t * 1000.0
    }
    /// what the console does with the brain's answers; the server's 'screen' events come after the batch
    pub fn apply(&mut self, acts: Vec<Act>) {
        let mut echo = Vec::new();
        for a in acts {
            match &a {
                Act::Card(c) => {
                    self.b.note_card(c);
                    self.cards.push(c.clone());
                }
                Act::Show(r, why) => {
                    self.shows.push(Sh { label: r.label_en(), why: why.clone(), t: self.t, r: r.clone() });
                    echo.push(json!({ "type": "show", "ref": r.to_json(), "label": r.label(), "labelEn": r.label_en(), "by": why }));
                }
                Act::Slide { song, slide, why } => {
                    self.slides.push((*song, *slide, why.clone(), self.t));
                    echo.push(self.slide_screen(*song, *slide, why));
                }
                Act::Play(v, why) => {
                    echo.push(json!({ "type": "video", "video": { "id": v.id, "title": v.title }, "by": why.clone().unwrap_or_else(|| "operator".into()) }))
                }
                _ => {}
            }
            self.acts.push(a);
        }
        for s in echo {
            self.set_screen(s);
        }
    }
    pub fn slide_screen(&self, song: i64, slide: usize, why: &str) -> Value {
        let s = SONGS.lyrics.get(song).cloned().unwrap_or_default();
        let total = aca_console::model::song_slides(&s).len();
        json!({ "type": "lyrics", "song": { "id": song, "title": s.title, "slide": slide, "total": total }, "by": why })
    }
    /// the server's 'screen' event
    pub fn set_screen(&mut self, s: Value) {
        self.screen = s.clone();
        let acts = self.b.screen(&s, self.t);
        self.apply(acts);
    }
    fn set_t(&mut self, t: f64) {
        self.t = t;
        self.b.set_now(t * 1000.0);
    }
    /// time passes: the console's 250 ms timer
    pub fn go(&mut self, to: f64) {
        let mut x = (self.t * 4.0).floor() / 4.0 + 0.25;
        while x <= to {
            self.set_t(x);
            if let Some(level) = self.band {
                if (x * 2.0).fract() == 0.0 {
                    self.b.music(&json!({ "music": level }), x * 1000.0);
                }
            }
            let acts = self.b.tick(x * 1000.0);
            self.apply(acts);
            x += 0.25;
        }
        self.set_t(to);
    }
    pub fn wait(&mut self, s: f64) {
        self.go(self.t + s);
    }
    /// a finished sentence, `after` seconds on
    pub fn say(&mut self, text: &str, after: f64) -> Heard {
        self.go(self.t + after);
        self.final_now(text, None)
    }
    pub fn final_now(&mut self, text: &str, seg: Option<f64>) -> Heard {
        let h = self.b.final_text(text, false, seg, self.ms());
        let acts = h.acts.clone();
        self.apply(acts);
        self.heard.push(h.clone());
        h
    }
    /// words still being said, `after` seconds on
    pub fn hear(&mut self, text: &str, after: f64) {
        self.go(self.t + after);
        self.interim_now(text, None);
    }
    pub fn interim_now(&mut self, text: &str, seg: Option<f64>) {
        let acts = self.b.interim(text, seg, self.ms());
        self.apply(acts);
    }
    /// … word by word
    pub fn read(&mut self, text: &str, each: f64) {
        let w: Vec<&str> = text.split(' ').collect();
        for i in 1..=w.len() {
            self.hear(&w[..i].join(" "), each);
        }
    }
    /// the operator's show (a card, the Bible tab, the arrows …): through the rules, then up
    pub fn show(&mut self, r: VRef, why: &str) {
        if let Some(x) = self.b.show(&r, why) {
            self.apply(vec![Act::Show(x, why.to_string())]);
        }
    }
    /// the music meter
    pub fn music(&mut self, level: f64) {
        let ms = self.ms();
        self.b.music(&json!({ "music": level }), ms);
    }
    /// replays a fixture: each sentence and the words as they arrived, at their time in the recording
    pub fn replay(file: &str, over: Value, first: impl FnOnce(&mut Page)) -> Page {
        let mut k = Page::new(over);
        first(&mut k);
        let text = std::fs::read_to_string(fixture(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        for line in text.split('\n').filter(|l| !l.is_empty()) {
            let Ok(it) = serde_json::from_str::<Value>(line) else { continue };
            let t = it.get("t").and_then(Value::as_f64).unwrap_or(0.0);
            let x = it.get("x").and_then(Value::as_str).unwrap_or("").to_string();
            let fin = aca_console::model::truthy(it.get("f"));
            let seg = it.get("seg").and_then(Value::as_f64);
            k.go(1000.0 + t);
            if fin {
                k.final_now(&x, seg);
            } else {
                k.interim_now(&x, seg);
            }
        }
        k
    }
    pub fn labels(&self) -> Vec<String> {
        self.shows.iter().map(|s| s.label.clone()).collect()
    }
    pub fn last_label(&self) -> Option<String> {
        self.shows.last().map(|s| s.label.clone())
    }
    pub fn at(&self, label: &str) -> Option<f64> {
        self.shows.iter().find(|s| s.label == label).map(|s| s.t - 1000.0)
    }
    pub fn covered(&self, book: u8, chapter: i64) -> Vec<i64> {
        let mut out = std::collections::BTreeSet::new();
        for s in &self.shows {
            if s.r.book == book && s.r.chapter == chapter {
                if let Some(v) = s.r.verse {
                    for x in v..=s.r.end() {
                        out.insert(x);
                    }
                }
            }
        }
        out.into_iter().collect()
    }
    /// the acts of one kind
    pub fn posts(&self, path: &str) -> Vec<Value> {
        self.acts.iter().filter_map(|a| if let Act::Post(p, b) = a { (p == path).then(|| b.clone()) } else { None }).collect()
    }
    pub fn plays(&self) -> Vec<(Vid, Option<String>)> {
        self.acts.iter().filter_map(|a| if let Act::Play(v, w) = a { Some((v.clone(), w.clone())) } else { None }).collect()
    }
    pub fn video_cards(&self) -> Vec<Value> {
        self.acts.iter().filter_map(|a| if let Act::VideoCard(v) = a { Some(v.clone()) } else { None }).collect()
    }
    pub fn songs_cards(&self) -> Vec<Value> {
        self.acts.iter().filter_map(|a| if let Act::SongsCard(v) = a { Some(v.clone()) } else { None }).collect()
    }
    pub fn song_cards(&self) -> Vec<Value> {
        self.acts.iter().filter_map(|a| if let Act::SongCard(v) = a { Some(v.clone()) } else { None }).collect()
    }
}

/// range a..=b
pub fn range(a: i64, b: i64) -> Vec<i64> {
    (a..=b).collect()
}
pub fn vr(b: u8, c: i64, v: i64) -> VRef {
    VRef::new(b, c, Some(v), None)
}

/// The old tests' eq(name, got, want): compared, failures listed, counted.
#[derive(Default)]
pub struct Checks {
    pub pass: usize,
    pub fail: Vec<String>,
}
impl Checks {
    pub fn eq<A: std::fmt::Debug + PartialEq<B>, B: std::fmt::Debug>(&mut self, name: &str, got: A, want: B) {
        if got == want {
            self.pass += 1;
        } else {
            self.fail.push(format!("FAIL {name}\n   got:  {got:?}\n   want: {want:?}"));
        }
    }
    pub fn ok(&mut self, name: &str, cond: bool) {
        self.eq(name, cond, true);
    }
    pub fn done(&self, what: &str) {
        for f in &self.fail {
            eprintln!("{f}");
        }
        eprintln!("{what}: {} passed, {} failed", self.pass, self.fail.len());
        assert!(self.fail.is_empty(), "{what}: {} failed", self.fail.len());
    }
}

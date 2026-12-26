//! The console's own data: references, cards, songs, plan items, the settings with the page's defaults. Everything read
//! from the server goes through these with the page's fallbacks (no unwrap on anything from outside).
use aca_text::{Bible, Passage, ref_label};
use serde_json::{Map, Value, json};

/// A verse or a passage as the page passes it around: { book, chapter, verse, verseEnd, lang }
#[derive(Debug, Clone, Default)]
pub struct VRef {
    pub book: u8,
    pub chapter: i64,
    /// None: the whole chapter (a card asks which verse)
    pub verse: Option<i64>,
    pub verse_end: Option<i64>,
    /// "en" or "ar" (None: not said)
    pub lang: Option<String>,
    /// a card of "a reading from verse N" (the Director's card.from, engine.js 1622): shown by hand, the reading is open
    /// to the chapter's end (Director.show). Only the card itself carries it; not sent to the server, not compared.
    pub from: bool,
}
/// (the same place: `from` is not part of it, as the page's refKey)
impl PartialEq for VRef {
    fn eq(&self, o: &VRef) -> bool {
        self.book == o.book && self.chapter == o.chapter && self.verse == o.verse && self.verse_end == o.verse_end && self.lang == o.lang
    }
}

impl VRef {
    pub fn new(book: u8, chapter: i64, verse: Option<i64>, verse_end: Option<i64>) -> VRef {
        VRef { book, chapter, verse, verse_end, lang: None, from: false }
    }
    pub fn lang(mut self, l: &str) -> VRef {
        self.lang = Some(l.to_string());
        self
    }
    pub fn passage(&self) -> Passage {
        Passage { book: self.book, chapter: Some(self.chapter), verse: self.verse, verse_end: self.verse_end }
    }
    /// VE.refLabel(r): «يوحنا ٣: ١٦»
    pub fn label(&self) -> String {
        ref_label(&self.passage(), false, false)
    }
    /// VE.refLabel(r, { lang: 'en' }): "John 3:16"
    pub fn label_en(&self) -> String {
        ref_label(&self.passage(), true, false)
    }
    pub fn end(&self) -> i64 {
        self.verse_end.or(self.verse).unwrap_or(0)
    }
    /// more than 3 verses: one at a time
    pub fn is_long(&self) -> bool {
        matches!((self.verse, self.verse_end), (Some(v), Some(e)) if e - v + 1 > 3)
    }
    pub fn covers(&self, book: u8, chapter: i64, v: i64) -> bool {
        self.book == book && self.chapter == chapter && self.verse.is_some_and(|a| v >= a && v <= self.end())
    }
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("book".into(), json!(self.book));
        m.insert("chapter".into(), json!(self.chapter));
        m.insert("verse".into(), self.verse.map_or(Value::Null, |v| json!(v)));
        m.insert("verseEnd".into(), self.verse_end.map_or(Value::Null, |v| json!(v)));
        if let Some(l) = &self.lang {
            m.insert("lang".into(), json!(l));
        }
        Value::Object(m)
    }
    /// { book, chapter, verse, verseEnd } from JSON; None without a book and a chapter
    pub fn from_json(v: &Value) -> Option<VRef> {
        let book = num(v.get("book"))?;
        let chapter = num(v.get("chapter"))?;
        if !(1..=66).contains(&book) {
            return None;
        }
        Some(VRef {
            book: book as u8,
            chapter,
            verse: num(v.get("verse")),
            verse_end: num(v.get("verseEnd")).filter(|&e| e != 0),
            lang: v.get("lang").and_then(Value::as_str).map(str::to_string),
            from: false,
        })
    }
}

/// a whole number from JSON (a number, or a string of one)
pub fn num(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f as i64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}
pub fn fnum(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}
pub fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}
/// JS truthiness of a field
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// rangeText(ref, b): the verses of a passage, eight at most: [(n, text)]
pub fn range_text(r: &VRef, b: &Bible) -> Vec<(i64, String)> {
    let Some(v0) = r.verse else { return vec![] };
    let end = r.end().min(v0 + 7);
    (v0..=end).filter_map(|v| b.verse(r.book as i64, r.chapter, v).map(|t| (v, t.to_string()))).collect()
}
pub fn verses_json(list: &[(i64, String)]) -> Value {
    Value::Array(list.iter().map(|(n, t)| json!({ "n": n, "text": t })).collect())
}

/// The settings the page starts from (app.js 65-67) under what the server says.
pub fn default_settings() -> Map<String, Value> {
    let d = json!({ "listenLang": "ar", "autoShow": false, "catchQuotes": true, "autoShowQuotes": false, "quoteLive": true, "quoteMatch": 3,
        "navFollow": true, "readAlong": true, "readEnd": true, "readLead": 1, "songFollow": false, "songEarly": 1, "cardOnly": [],
        "tashkeel": true, "videoDetect": true, "videoAutoPlay": true, "videoPlayOnce": true, "englishVersion": "kjv",
        "englishForEnglish": true, "showEnglish": false, "apiBibleAbbr": "", "inputKind": "mic", "micName": "", "speakerName": "" });
    match d {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

/// Where a verse card came from (SOURCE_LABEL)
pub fn source_label(src: &str) -> &str {
    match src {
        "reference" => "Mentioned",
        "context" => "Same chapter",
        "quote" => "Quoted",
        "manual" => "Search",
        "next" => "Next verse",
        "prev" => "Previous verse",
        "read" => "Read on",
        "plan" => "Plan",
        "phrase" => "Set prayer",
        x => x,
    }
}

/// A card under Detected: a verse found (by the rules, a search, the Bible tab or the phone).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Card {
    pub id: u64,
    pub r: VRef,
    /// reference | context | quote | manual | next | prev | read | plan | phrase
    pub source: String,
    pub probable: bool,
    pub label: String,
    pub label_en: String,
    /// ms since 1970
    pub time: f64,
    /// "Same words also in:" (or "Or perhaps:" when the match was fuzzy)
    pub also_in: Vec<VRef>,
    pub fuzzy: bool,
    /// from the Director: went up by itself (Some(true)) or stayed a card (Some(false)) and why
    pub auto: Option<bool>,
    pub held: Option<String>,
    pub partial: bool,
    pub match_info: Option<Value>,
    /// a verse of it went on the screen
    pub shown: bool,
    /// "✓ In plan" pressed
    pub planned: bool,
}

/// A plan item (data/plan.json): a verse or passage, a video, or (since 24 Dec 2026, from the search) a song's words
#[derive(Debug, Clone, PartialEq)]
pub enum PlanItem {
    Verse { r: VRef, label: String, label_en: String },
    Video { id: String, title: String },
    Song { id: i64, title: String },
    /// a slide of a presentation (26 Dec 2026): its file, which slide (from 0) of how many, the presentation's name
    Deck { path: String, i: usize, n: usize, name: String },
}
impl PlanItem {
    pub fn key(&self) -> String {
        match self {
            PlanItem::Video { id, .. } => format!("v:{id}"),
            PlanItem::Song { id, .. } => format!("s:{id}"),
            PlanItem::Deck { path, i, .. } => format!("d:{path}#{i}"),
            PlanItem::Verse { r, .. } => format!("{}:{}:{}-{}", r.book, r.chapter, r.verse.unwrap_or(0), r.verse_end.unwrap_or(0)),
        }
    }
    pub fn from_json(v: &Value) -> Option<PlanItem> {
        if s(v, "kind") == "video" {
            let id = s(v, "id");
            return (!id.is_empty()).then(|| PlanItem::Video { id: id.into(), title: s(v, "title").into() });
        }
        if s(v, "kind") == "song" {
            return s(v, "id").parse().ok().map(|id| PlanItem::Song { id, title: s(v, "title").into() });
        }
        if s(v, "kind") == "deck" {
            let at = |k: &str| num(v.get(k)).unwrap_or(0).max(0) as usize;
            return (!s(v, "path").is_empty()).then(|| PlanItem::Deck { path: s(v, "path").into(), i: at("i"), n: at("n"), name: s(v, "title").into() });
        }
        let r = VRef::from_json(v)?;
        let label = if s(v, "label").is_empty() { r.label() } else { s(v, "label").into() };
        let label_en = if s(v, "labelEn").is_empty() { r.label_en() } else { s(v, "labelEn").into() };
        Some(PlanItem::Verse { r, label, label_en })
    }
    pub fn to_json(&self) -> Value {
        match self {
            PlanItem::Video { id, title } => json!({ "kind": "video", "id": id, "title": title }),
            PlanItem::Song { id, title } => json!({ "kind": "song", "id": id.to_string(), "title": title }),
            PlanItem::Deck { path, i, n, name } => json!({ "kind": "deck", "path": path, "i": i, "n": n, "title": name }),
            PlanItem::Verse { r, label, label_en } => json!({ "kind": "verse", "book": r.book, "chapter": r.chapter,
                "verse": r.verse, "verseEnd": r.verse_end, "label": label, "labelEn": label_en }),
        }
    }
}

/// A video as the lists give it: { id, title, duration, channel, playlist, lyrics }
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Vid {
    pub id: String,
    pub title: String,
    pub duration: String,
    pub channel: String,
    pub playlist: String,
    /// with the words and music (the server tells by its title and channel)
    pub lyrics: bool,
}
impl Vid {
    pub fn from_json(v: &Value) -> Option<Vid> {
        let id = s(v, "id");
        if id.is_empty() {
            return None;
        }
        Some(Vid { id: id.into(), title: s(v, "title").into(), duration: s(v, "duration").into(), channel: s(v, "channel").into(),
            playlist: s(v, "playlist").into(), lyrics: truthy(v.get("lyrics")) })
    }
    pub fn song_video(&self) -> aca_songs::Video {
        let mut x = aca_songs::Video::new(self.id.clone(), self.title.clone());
        if !self.playlist.is_empty() {
            x.extra.insert("playlist".into(), json!(self.playlist));
        }
        x
    }
    pub fn from_song_video(v: &aca_songs::Video) -> Vid {
        Vid { id: v.id.clone(), title: v.title.clone(), playlist: s(&Value::Object(v.extra.clone()), "playlist").into(), ..Vid::default() }
    }
}

/// One song of the song database (/api/lyrics): [id, title, author, [[kind, [[line, ...], ...]], ...], marks]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Song {
    pub id: i64,
    pub title: String,
    pub author: String,
    /// each part: Tasbe7na's kind (0 verse, 1 chorus, 2 bridge, 3 translation, 4 other, None not said) and its slides
    pub verses: Vec<(Option<i64>, Vec<Vec<String>>)>,
    /// where what is sung again begins and ends: (slide, line, letter, times; 0: it begins), for Tasbe7na's look
    pub marks: Vec<[i64; 4]>,
    /// VE.normalize(title)
    pub key: String,
}
impl Song {
    pub fn from_json(v: &Value) -> Option<Song> {
        let a = v.as_array()?;
        let id = num(a.first())?;
        let title = a.get(1).and_then(Value::as_str).unwrap_or("").to_string();
        let author = a.get(2).and_then(Value::as_str).unwrap_or("").to_string();
        let mut verses = Vec::new();
        for p in a.get(3).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
            let kind = num(p.get(0));
            let slides = p.get(1).and_then(Value::as_array).map(|sl| {
                sl.iter().map(|l| l.as_array().map(|ls| ls.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()).collect()
            });
            verses.push((kind, slides.unwrap_or_default()));
        }
        let marks = a.get(4).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]).iter();
        let marks = marks.filter_map(|m| Some([num(m.get(0))?, num(m.get(1))?, num(m.get(2))?, num(m.get(3))?])).collect();
        let key = aca_text::normalize(&title);
        Some(Song { id, title, author, verses, marks, key })
    }
}

/// a slide in the order sung (songSlides)
#[derive(Debug, Clone, PartialEq)]
pub struct Slide {
    pub lines: Vec<String>,
    /// its place in the database (the song's slides in their own order)
    pub src: usize,
    pub chorus: bool,
    pub tag: String,
    /// the place of its part in the order sung
    pub part: usize,
    /// its part's first slide
    pub first: bool,
}
/// What a slide of a song sends to the screen beside its words, for Tasbe7na's look: `lead`, the sign before its part's first
/// slide ("1", "ق", "ق2"); whether it is the chorus; where what is sung again begins and ends in it.
pub fn slide_look(s: &Song, sl: &Slide) -> Value {
    let lead: String = if sl.first { sl.tag.chars().map(|c| ('٠'..='٩').position(|d| d == c).map_or(c, |i| char::from(b'0' + i as u8))).collect() } else { String::new() };
    let marks: Vec<Value> = s.marks.iter().filter(|m| m[0] == sl.src as i64).map(|m| serde_json::json!([m[1], m[2], m[3]])).collect();
    serde_json::json!({ "lead": lead, "chorus": sl.chorus, "marks": marks })
}

/// The song database as the console holds it.
#[derive(Debug, Default)]
pub struct Lyrics {
    pub songs: Vec<Song>,
    pub by_id: std::collections::HashMap<i64, usize>,
    /// lyText: every song's words, normalized
    pub text: Vec<String>,
}
impl Lyrics {
    pub fn get(&self, id: i64) -> Option<&Song> {
        self.by_id.get(&id).and_then(|&i| self.songs.get(i))
    }
}

pub fn ar_digits(n: impl ToString) -> String {
    n.to_string().chars().map(|c| c.to_digit(10).map_or(c, |d| ['٠', '١', '٢', '٣', '٤', '٥', '٦', '٧', '٨', '٩'][d as usize])).collect()
}
/// a line without its « ×N» (sung N times)
pub fn no_rep(l: &str) -> String {
    match rep_of(l) {
        Some((at, _)) => l[..at].to_string(),
        None => l.to_string(),
    }
}
/// / ×(\d+)$/: where « ×N» starts and N
pub fn rep_of(l: &str) -> Option<(usize, String)> {
    let at = l.rfind(" ×")?;
    let n = &l[at + " ×".len()..];
    (!n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).then(|| (at, n.to_string()))
}

/// songSlides (app.js 2268-2293): a song's slides in the order they are sung, by Tasbe7na's own rule: the chorus again
/// after each verse; a newer chorus takes the older one's place; after a bridge or an "other" part (an ending) the chorus
/// is not repeated until a chorus comes again. One difference from Tasbe7na: every part is kept (it drops a chorus
/// that comes straight before another one). Tags: the verses numbered, the chorus ق (ق٢ for a second chorus).
pub fn song_slides(s: &Song) -> Vec<Slide> {
    let mut k = 0;
    let parts: Vec<(Option<i64>, Vec<(Vec<String>, usize)>)> = s
        .verses
        .iter()
        .map(|(kind, sl)| (*kind, sl.iter().map(|l| { k += 1; (l.clone(), k - 1) }).collect()))
        .collect();
    let mut order: Vec<usize> = Vec::new();
    let (mut chorus, mut repeated): (Option<usize>, bool) = (None, false);
    for (i, p) in parts.iter().enumerate() {
        match p.0 {
            Some(1) => {
                if repeated {
                    order.pop();
                }
                order.push(i);
                chorus = Some(i);
                repeated = false;
            }
            Some(2) | Some(4) => {
                order.push(i);
                chorus = None;
                repeated = false;
            }
            _ => {
                order.push(i);
                repeated = chorus.is_some();
                if let Some(c) = chorus {
                    order.push(c);
                }
            }
        }
    }
    let (mut out, mut seen, mut verses) = (Vec::new(), Vec::<usize>::new(), 0);
    for (part, &pi) in order.iter().enumerate() {
        let p = &parts[pi];
        if p.0 == Some(1) && !seen.contains(&pi) {
            seen.push(pi);
        }
        let tag = match p.0 {
            Some(1) => format!("ق{}", if seen.len() > 1 { ar_digits(seen.len()) } else { String::new() }),
            Some(0) => {
                verses += 1;
                ar_digits(verses)
            }
            _ => String::new(),
        };
        for (k, (lines, src)) in p.1.iter().enumerate() {
            out.push(Slide { lines: lines.clone(), src: *src, chorus: p.0 == Some(1), tag: tag.clone(), part, first: k == 0 });
        }
    }
    out
}
/// a song's slide by its place in the database
pub fn slide_by_src(s: &Song, src: usize) -> Option<&Vec<String>> {
    s.verses.iter().flat_map(|(_, sl)| sl.iter()).nth(src)
}
/// where a slide is in its song, in words
pub fn slide_name(sl: Option<&Slide>, i: usize, n: usize) -> String {
    if sl.is_some_and(|s| s.chorus) { format!("The chorus, slide {} of {n}", i + 1) } else { format!("Slide {} of {n}", i + 1) }
}

/// m:ss
pub fn fmt_time(s: f64) -> String {
    if !(s.is_finite() && s >= 0.0) {
        return "0:00".into();
    }
    let s = s.floor() as i64;
    if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
}

/// 1,234 (toLocaleString)
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

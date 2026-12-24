//! What the screen rules take and give: cards, the verse on the screen, what they ask the console to do, the settings.

use aca_quotes::{AlsoIn, CardMatch, Lang, Source, Undo};
use serde::{Deserialize, Serialize};
use serde_json::Value;

fn is_false(b: &bool) -> bool {
    !*b
}

/// Where a card came from: the detector's four, and the screen rules' own (a spoken "next verse", the reading followed)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardSource {
    Reference,
    Context,
    Quote,
    Phrase,
    Next,
    Prev,
    Read,
}
impl CardSource {
    pub fn as_str(self) -> &'static str {
        match self {
            CardSource::Reference => "reference",
            CardSource::Context => "context",
            CardSource::Quote => "quote",
            CardSource::Phrase => "phrase",
            CardSource::Next => "next",
            CardSource::Prev => "prev",
            CardSource::Read => "read",
        }
    }
}
impl From<Source> for CardSource {
    fn from(s: Source) -> CardSource {
        match s {
            Source::Reference => CardSource::Reference,
            Source::Context => CardSource::Context,
            Source::Quote => CardSource::Quote,
            Source::Phrase => CardSource::Phrase,
        }
    }
}

/// A card for the operator's list: the detector's (aca_quotes::Card, with `live` when it was taken from words still
/// being said) or one the rules made themselves (`_ref`: book, chapter, verse, verseEnd, label, labelEn, time, source,
/// lang). The console's own cards (a search, the picker, the phone) are given to `note_card` in this shape too.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub source: CardSource,
    pub book: u8,
    pub chapter: i64,
    pub verse: Option<i64>,
    pub verse_end: Option<i64>,
    pub label: String,
    pub label_en: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub time: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub probable: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub from: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<Lang>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub joined: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub card_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phrase: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub again: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub grown: bool,
    #[serde(default, rename = "match", skip_serializing_if = "Option::is_none")]
    pub match_: Option<CardMatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub also_in: Option<Vec<AlsoIn>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<Undo>,
    /// taken from words still being said (_quoteLive)
    #[serde(default, skip_serializing_if = "is_false")]
    pub live: bool,
}
impl From<aca_quotes::Card> for Card {
    fn from(c: aca_quotes::Card) -> Card {
        Card {
            id: Some(c.id),
            key: Some(c.key),
            source: c.source.into(),
            book: c.book,
            chapter: c.chapter,
            verse: c.verse,
            verse_end: c.verse_end,
            label: c.label,
            label_en: c.label_en,
            text: c.text,
            time: c.time,
            probable: c.probable,
            from: c.from,
            lang: c.lang,
            joined: c.joined,
            card_only: c.card_only,
            phrase: c.phrase,
            again: c.again,
            grown: c.grown,
            match_: c.match_,
            also_in: c.also_in,
            undo: c.undo,
            live: false,
        }
    }
}

/// A verse (or a short range) to put on the screen: what show() and onScreen() are given (a card, the plan, a click).
/// from: a reading that starts at this verse ("هنقرأ من عدد ٣").
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowRef {
    pub book: u8,
    pub chapter: i64,
    pub verse: Option<i64>,
    #[serde(default)]
    pub verse_end: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<Lang>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub from: bool,
}
impl ShowRef {
    pub fn verse(book: u8, chapter: i64, verse: i64) -> ShowRef {
        ShowRef { book, chapter, verse: Some(verse), ..ShowRef::default() }
    }
    pub fn range(book: u8, chapter: i64, verse: i64, verse_end: i64) -> ShowRef {
        ShowRef { book, chapter, verse: Some(verse), verse_end: Some(verse_end), ..ShowRef::default() }
    }
}
impl From<&Card> for ShowRef {
    fn from(c: &Card) -> ShowRef {
        ShowRef { book: c.book, chapter: c.chapter, verse: c.verse, verse_end: c.verse_end, lang: c.lang, from: c.from }
    }
}
impl From<&Shown> for ShowRef {
    fn from(s: &Shown) -> ShowRef {
        ShowRef { book: s.book, chapter: s.chapter, verse: Some(s.verse), verse_end: s.verse_end, lang: s.lang, from: false }
    }
}

/// The verse (or short range) on the screen, as show() put it there: { book, chapter, verse, verseEnd, lang }
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub book: u8,
    pub chapter: i64,
    pub verse: i64,
    pub verse_end: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<Lang>,
}
impl Shown {
    /// its last verse (`r.verseEnd || r.verse`)
    pub fn end(&self) -> i64 {
        self.verse_end.filter(|&e| e != 0).unwrap_or(self.verse)
    }
    pub fn key(&self) -> String {
        crate::align::ref_key(self.book, self.chapter, self.verse, self.verse_end)
    }
}

/// `info` of opts.card(c, info): partial (from words still being said), auto (it goes on the screen by itself), held
/// (why a card the settings would put up stays a card; given with the detector's cards only)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CardInfo {
    pub partial: bool,
    pub auto: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<String>,
}

/// opts.sighted(r): a clear quote is being said (its text can be got ready)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Sighted {
    pub book: i64,
    pub chapter: i64,
    pub verse: i64,
    pub lang: Lang,
}

/// What the rules ask the console to do, in the order they asked (the JS's callbacks opts.card, opts.show and
/// opts.sighted; here the console takes them with `Director::drain` after each call).
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// a card for the operator's list (it went through note_card already: the console need not give it back)
    Card(Card, CardInfo),
    /// put this verse (or short range) on the screen; why: the rule, or 'operator' / the console's own reason
    Show(Shown, String),
    Sighted(Sighted),
}

/// What final() gives: the detector's cards, whether the screen moved on with the reading, and whether the sentence was
/// scripture (a verse found or shown a moment ago, or the verse on the screen being read: no song card from it)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Finished {
    pub found: Vec<Card>,
    pub followed: bool,
    pub quoted: bool,
}

/// The settings as the rules read them (settings.json's object; each read the way the JS reads it: `!!s.autoShow`,
/// `s.quoteLive === false`, `s.navFollow !== false`, `(s.cardOnly || []).includes(key)`, `s.readLead == null ? 1 :
/// +s.readLead || 0`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings(pub Value);
impl Settings {
    pub fn new(v: Value) -> Settings {
        Settings(v)
    }
    fn get(&self, k: &str) -> Option<&Value> {
        self.0.get(k)
    }
    /// `!!s[k]`
    pub fn truthy(&self, k: &str) -> bool {
        self.get(k).is_some_and(truthy)
    }
    /// `s[k] === false`
    pub fn is_false(&self, k: &str) -> bool {
        self.get(k) == Some(&Value::Bool(false))
    }
    /// `(s.cardOnly || []).includes(key)`
    pub fn card_only(&self, key: &str) -> bool {
        match self.get("cardOnly") {
            Some(Value::Array(a)) => a.iter().any(|x| x.as_str() == Some(key)),
            Some(Value::String(s)) => s.contains(key),
            _ => false,
        }
    }
    /// How exact a quote must be to go up by itself: 1 (loose) to 5 (every word of the verse), 3 as it always was
    pub fn quote_match(&self) -> i64 {
        match self.get("quoteMatch").map(js_number) {
            Some(n) if n.is_finite() => (n.round() as i64).clamp(1, 5),
            _ => 3,
        }
    }
    /// `s.readLead == null ? 1 : +s.readLead || 0`
    pub fn read_lead(&self) -> f64 {
        match self.get("readLead") {
            None | Some(Value::Null) => 1.0,
            Some(v) => {
                let n = js_number(v);
                if n.is_nan() || n == 0.0 { 0.0 } else { n }
            }
        }
    }
}
/// JS truthiness of a JSON value
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}
/// JS `+v` of a JSON value
pub fn js_number(v: &Value) -> f64 {
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => str_number(s),
        Value::Array(a) => match a.as_slice() {
            [] => 0.0,
            [x] if !x.is_array() && !x.is_object() => match x {
                Value::Null => 0.0,
                Value::String(s) => str_number(s),
                other => js_number(other),
            },
            _ => f64::NAN,
        },
        Value::Object(_) => f64::NAN,
    }
}
fn str_number(s: &str) -> f64 {
    let t = s.trim_matches(aca_text::util::is_js_space);
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return u64::from_str_radix(h, 16).map_or(f64::NAN, |n| n as f64);
    }
    if t.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-')) {
        t.parse::<f64>().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

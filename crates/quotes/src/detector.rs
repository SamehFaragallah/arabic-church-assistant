//! `Detector` (engine.js 1497-1845): what is being quoted or asked for, from the stream of heard sentences: references
//! said aloud (with the chapter on the screen or being preached for «عدد ٥»), quotes word for word or with words heard
//! differently, quotes said in pieces, short verses said whole, set prayers; streaming, dedup and context.
//!
//! Times are milliseconds (f64, as the JS's). Where the JS takes `now || Date.now()`, a time of 0 takes the detector's
//! clock (`set_clock`; the system clock unless set), so tests replay the same times.

use crate::fuzzy::{FuzzyQuoteIndex, QueryOpts, Told};
use crate::index::{AtHand, More, QuoteIndex, QuoteMatch, VerseRef};
use crate::phrases::{PhraseItem, PhraseOn, Phrases, default_phrases_json};
use crate::second::{Held, Looker, Second, SecondLook};
use crate::words::{en_tokens, fillers, idle_words, is_english, is_written, soft, verse_similarity, without_note};
use aca_text::books::{RANGE_KW, V_KW};
use aca_text::refs::is_chapter_word;
use aca_text::util::jlen;
use aca_text::{Bible, BookNamed, Passage, PlaceAlone, Ref, RefKind, SINGLE_CHAPTER, find_refs, find_refs_said, parse_number, places_alone, qtokens, ref_label, tokenize};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

/// `opts`: { dedupMs, contextMs, tailTokens, quoteWindow, partMs, phraseMs, quotes, shortRunMs, shortRunWords } and
/// `again` (set by the screen rules); `phrases`: the set prayers to start with (DEFAULT_PHRASES unless given).
#[derive(Debug, Clone)]
pub struct DetectorOpts {
    pub dedup_ms: f64,
    pub context_ms: f64,
    pub tail_tokens: usize,
    pub quote_window: usize,
    pub part_ms: f64,
    pub phrase_ms: f64,
    pub quotes: bool,
    /// (Detector.tuning, for the speech model in use)
    pub short_run_ms: f64,
    pub short_run_words: usize,
    /// a verse quoted again a moment later is passed on all the same (the Director sets it: see its _card)
    pub again: bool,
    pub phrases: Option<Value>,
    /// The rules as the old app had them, for the tests that compare with it. Not what the program does since 23 Dec 2026:
    /// the words that may be passed over (`idle_words`), the chapter at hand (`FuzzyQuoteIndex::quote_in`), a quote's pieces
    /// that fit another verse better.
    pub old_rules: bool,
}
impl Default for DetectorOpts {
    fn default() -> Self {
        DetectorOpts {
            dedup_ms: 90000.0,
            context_ms: 240000.0,
            tail_tokens: 10,
            quote_window: 22,
            part_ms: 15000.0,
            phrase_ms: 20000.0,
            quotes: true,
            short_run_ms: 0.0,
            short_run_words: 8,
            again: false,
            phrases: None,
            old_rules: false,
        }
    }
}

/// What depends on the speech model in use (Detector.tuning)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tuning {
    pub short_run_ms: f64,
}
impl DetectorOpts {
    /// `Object.assign(detector.opts, Detector.tuning(model))`
    pub fn tune(&mut self, t: Tuning) {
        self.short_run_ms = t.short_run_ms;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Ar,
    En,
}
impl Lang {
    fn i(self) -> usize {
        self as usize
    }
}

/// Where a card came from
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Reference,
    Context,
    Quote,
    Phrase,
}

/// The chapter in mind: `context` ({book, chapter, verse, time, quote} from setContext, {book, chapter, time} from a
/// card), `guess` and `preached` ({book, chapter, time}).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Ctx {
    pub book: u8,
    pub chapter: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verse: Option<i64>,
    pub time: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quote: bool,
}

/// `card.match`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardMatch {
    pub hits: i64,
    pub coverage: f64,
    pub fuzzy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fresh: Option<i64>,
    pub weight: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_w: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_c: Option<i64>,
    pub whole: bool,
    pub intro: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<More>,
    /// found in the chapter at hand, with less (QuoteMatch.at_hand)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_hand: Option<AtHand>,
    /// how much of the verse was said (QuoteMatch.said)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<Told>,
    /// found by the second look (second.rs): hits, the verse's different words that were said, in any order; block, the longest run
    #[serde(default, skip_serializing_if = "is_false")]
    pub second: bool,
}

/// `card.alsoIn[i]`: the same words in another place
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlsoIn {
    pub book: i64,
    pub chapter: i64,
    pub verse: i64,
    pub label: String,
    pub label_en: String,
}

/// `card.undo` (take: what untake puts back)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Undo {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent: Option<f64>,
    pub guess: Option<Ctx>,
}

/// the Psalms' number
const PSALMS: i64 = 19;
/// words of everybody's prayers that begin a verse too, Luke 11:4 and what David says in 1 Chronicles 29:10: no quote of it
/// (`Detector::begun`; 33 of the 9,500 there, and none of them was one)
const PRAYED: [[&str; 3]; 2] = [["واغفر", "لنا", "خطايانا"], ["مبارك", "انت", "ايها"]];

fn is_false(b: &bool) -> bool {
    !*b
}

/// A card: a verse or passage found, as the pages get it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: u64,
    pub key: String,
    pub source: Source,
    pub book: u8,
    pub chapter: i64,
    pub verse: Option<i64>,
    pub verse_end: Option<i64>,
    pub label: String,
    pub label_en: String,
    pub text: Option<String>,
    pub time: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub probable: bool,
    /// a reading that starts at this verse
    #[serde(default, skip_serializing_if = "is_false")]
    pub from: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<Lang>,
    /// found in short pieces (see _look): a card to check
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
}

/// What quoteLive gives: { q, grown, lang }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub q: QuoteMatch,
    pub grown: bool,
    pub lang: Lang,
}

/// the words that found a verse a moment ago: the next sentence may be the rest of it
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub words: Vec<String>,
    pub q: QuoteMatch,
    pub added: usize,
    pub time: f64,
    pub near: bool,
}

/// A reference in the words still being said (`Detector::references_live`)
#[derive(Debug, Clone)]
struct EarlyRef {
    /// the place (`Detector::key`), and as it was said (its book and chapter may have been said before)
    key: String,
    said: String,
    book: u8,
    /// when it was first there, in how many previews one after the other, and the last of them
    first: f64,
    looks: u32,
    last: u64,
    /// it has its card; it was certain, and was given as that
    card: bool,
    given: bool,
}
/// A reference found before its sentence was finished: its card; sure: it may go on the screen; has_card: its card came with
/// a preview before
#[derive(Debug, Clone)]
pub struct EarlyCard {
    pub card: Card,
    pub sure: bool,
    pub has_card: bool,
}

/// A text's words after the last few said before it, where they begin, and the references and books named among them
#[derive(Debug, Clone)]
struct Said {
    text: String,
    all: Vec<String>,
    offset: usize,
    refs: Vec<Ref>,
    names: Vec<BookNamed>,
}

/// short sentences just said that found nothing: their words, and when (_look)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShortRun {
    pub n: usize,
    pub time: f64,
}

/// a set prayer begun a moment ago, that may go on in the next sentence
#[derive(Debug, Clone)]
pub struct PhraseOnAt {
    pub on: PhraseOn,
    pub lang: Lang,
    pub time: f64,
}

/// A reference being accepted (a found reference, a phrase's passage or a quote's verse) with the flags that matter.
#[derive(Debug, Clone, Copy, Default)]
struct Req {
    book: Option<u8>,
    chapter: Option<i64>,
    verse: Option<i64>,
    verse_end: Option<i64>,
    probable: bool,
    psalm_guess: bool,
    up_to: bool,
    strict: bool,
    from: bool,
    anded: bool,
}
impl Req {
    fn of(r: &Ref) -> Req {
        let t = |x: Option<bool>| x == Some(true);
        Req {
            book: r.book,
            chapter: r.chapter,
            verse: r.verse,
            verse_end: r.verse_end,
            probable: t(r.probable),
            psalm_guess: t(r.psalm_guess),
            up_to: t(r.up_to),
            strict: t(r.strict),
            from: t(r.from),
            anded: t(r.anded),
        }
    }
}

enum Take {
    None,
    /// the verse these words belong to was found or shown a moment ago
    Seen,
    Card(Box<Card>),
}

struct Look {
    q: Option<QuoteMatch>,
    grown: bool,
    words: Vec<String>,
    added: usize,
    hits: Vec<Arc<PhraseItem>>,
    used: bool,
    cont: Option<PhraseOn>,
    near: Option<QuoteMatch>,
    carried: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Which {
    Context,
    Guess,
    Preached,
}

/// `${x}` for a number that may be null
fn js(x: Option<i64>) -> String {
    x.map_or_else(|| "null".to_string(), |x| x.to_string())
}
/// JS `last && ...`: a time that is there and not 0
fn truthy_time(t: Option<&f64>) -> Option<f64> {
    t.copied().filter(|&t| t != 0.0 && !t.is_nan())
}
/// `a.slice(-n)` (n = 0: all of it, as in the JS)
fn last_n<T: Clone>(v: &[T], n: usize) -> Vec<T> {
    if n == 0 || v.len() <= n { v.to_vec() } else { v[v.len() - n..].to_vec() }
}
/// «أصحاح أربعة», «عدد خمسة وعشرين»: a place in the Bible, no words of a verse («إصحاح أربعة وهنقرأ من عدد ثلاثة …», John 4
/// announced, has five words of Ezekiel 40:21 in its order: «وغرفاتها ثلاث من هنا وثلاث من هناك …»)
fn without_numbers(words: &mut Vec<String>) {
    let mut i = 0;
    while i < words.len() {
        let w = words[i].strip_prefix('و').unwrap_or(&words[i]);
        if !(is_chapter_word(w) || V_KW.contains(&w)) {
            i += 1;
            continue;
        }
        let from = i + 1;
        let mut to = from;
        while let Some(n) = parse_number(words, to) {
            to = n.end;
            // («وعشرين»)
            let tens = words.get(to).and_then(|x| x.strip_prefix('و')).is_some_and(|x| parse_number(&[x.to_string()], 0).is_some());
            to += usize::from(tens);
        }
        if to > from {
            words.drain(i..to);
        } else {
            i += 1;
        }
    }
}
/// is what was said of `b` all after what was said of `a`? (`b`'s words are the same ones without the first `cut`)
fn after(a: &QuoteMatch, b: &QuoteMatch, cut: usize) -> bool {
    matches!((&a.said, &b.said), (Some(a), Some(b)) if b.first + cut > a.last)
}
/// how many of a verse's words a match has (word for word: its 3-word sequences, two words more)
fn words_in(q: &QuoteMatch) -> i64 {
    if q.is_fuzzy() || q.whole == Some(true) { q.hits } else { q.hits + 2 }
}

fn system_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

pub struct Detector {
    pub bible: Arc<Bible>,
    pub opts: DetectorOpts,
    /// what was found or shown lately: key -> time
    pub recent: IndexMap<String, f64>,
    /// the same for guesses (cards to check)
    pub guessed: IndexMap<String, f64>,
    pub context: Option<Ctx>,
    /// the chapter announced or read (not quoted) last: see _accept
    pub preached: Option<Ctx>,
    /// the same, from a book name that was only guessed: used when there is no other context
    pub guess: Option<Ctx>,
    /// the last book named with no place in it since the last reference: its number, when, and whether it was called a book
    /// («إنجيل يوحنا»); and the last verse quoted (24 Dec 2026: see `other_book`)
    named: Option<(u8, f64, bool)>,
    quoted: Option<Ctx>,
    /// (… and the one before it: `forget`)
    quoted_was: Option<Ctx>,
    pub tail: Vec<String>,
    pub quote_words: Vec<String>,
    pub en_quote_words: Vec<String>,
    /// [ar, en]: the words that found a verse a moment ago: the next sentence may be the rest of it
    pub part: [Option<Part>; 2],
    /// [ar, en]: short sentences just said that found nothing (_look)
    pub short_run: [Option<ShortRun>; 2],
    pub quote_index: Option<Arc<QuoteIndex>>,
    pub en_quote_index: Option<Arc<QuoteIndex>>,
    pub fuzzy_index: Option<Arc<FuzzyQuoteIndex>>,
    pub en_fuzzy_index: Option<Arc<FuzzyQuoteIndex>>,
    pub seq: u64,
    pub phrases: Phrases,
    pub phrase_on: Option<PhraseOnAt>,
    /// the references the last preview had (processInterim); None before the first
    pub interim_refs: Option<Vec<String>>,
    /// the references in the sentence being said (`references_live`), the sentence, and how many previews there were
    early: Vec<EarlyRef>,
    early_seg: Option<f64>,
    previews: u64,
    /// one of the last finished sentence's references was given while it was being said
    pub said_early: bool,
    /// the words said last, this sentence's among them, and whether they are English (`own_words`)
    hearing: (Vec<String>, bool),
    /// the words were a verse found or shown a moment ago: no card, but they were scripture
    pub quoted_seen: bool,
    /// the second look at the words (second.rs)
    pub second: Looker,
    /// the references in the text at hand (`said`), found once for all who ask
    at_hand_refs: Option<Said>,
    /// the Bible's verses of two to four words, by their soft words (built when first needed)
    short: OnceLock<HashMap<String, Vec<VerseRef>>>,
    clock: Box<dyn Fn() -> f64 + Send + Sync>,
}

impl Detector {
    pub fn new(bible: Arc<Bible>, opts: DetectorOpts) -> Detector {
        let list = opts.phrases.clone().unwrap_or_else(default_phrases_json);
        let phrases = Phrases::new(&list, Some(&bible));
        Detector {
            bible,
            opts,
            recent: IndexMap::new(),
            guessed: IndexMap::new(),
            context: None,
            preached: None,
            guess: None,
            named: None,
            quoted: None,
            quoted_was: None,
            tail: Vec::new(),
            quote_words: Vec::new(),
            en_quote_words: Vec::new(),
            part: [None, None],
            short_run: [None, None],
            quote_index: None,
            en_quote_index: None,
            fuzzy_index: None,
            en_fuzzy_index: None,
            seq: 0,
            phrases,
            phrase_on: None,
            interim_refs: None,
            early: Vec::new(),
            early_seg: None,
            previews: 0,
            said_early: false,
            hearing: (Vec::new(), false),
            quoted_seen: false,
            second: Looker::default(),
            at_hand_refs: None,
            short: OnceLock::new(),
            clock: Box::new(system_ms),
        }
    }
    /// The clock used where no time is given (a time of 0): `Date.now()` in the JS.
    pub fn set_clock(&mut self, clock: impl Fn() -> f64 + Send + Sync + 'static) {
        self.clock = Box::new(clock);
    }
    fn when(&self, now: f64) -> f64 {
        if now == 0.0 || now.is_nan() { (self.clock)() } else { now }
    }
    /// What depends on the speech model in use (its name, as the app shows it). Short sentences joined up for quotes (see
    /// _look): only for Sameh's AI Speech Model, which ends a sentence at every half-second pause. Measured on 18 of the
    /// church laptop's recordings, 1-13 Dec 2026 (rules replayed on what each one heard): with it, that model's
    /// missed verses 11 -> 9 (Psalm 105:18, Proverbs 31:25) for 5 more wrong cards, none of them on the screen; Soniox
    /// missed nothing fewer (4 -> 4) and got 5 more wrong cards too, so not for Soniox. Not tried with Google.
    pub fn tuning(model: &str) -> Tuning {
        let m = model.to_ascii_lowercase();
        Tuning { short_run_ms: if m.contains("sameh's ai speech model") || m.contains("church model") { 6000.0 } else { 0.0 } }
    }
    /// the set prayers, as Settings keeps them (JSON list)
    pub fn set_phrases(&mut self, list: &Value) {
        self.phrases = Phrases::new(list, Some(&self.bible));
    }
    pub fn set_quote_index(&mut self, qi: Arc<QuoteIndex>) {
        self.quote_index = Some(qi);
    }
    pub fn set_fuzzy_quote_index(&mut self, fi: Arc<FuzzyQuoteIndex>) {
        self.fuzzy_index = Some(fi);
    }
    pub fn set_second_look(&mut self, s: Arc<SecondLook>) {
        self.second.index = Some(s);
    }
    pub fn set_english_quote_index(&mut self, qi: Arc<QuoteIndex>) {
        self.en_quote_index = Some(qi);
    }
    pub fn set_english_fuzzy_index(&mut self, fi: Arc<FuzzyQuoteIndex>) {
        self.en_fuzzy_index = Some(fi);
    }
    /// The operator put something on screen: later "عدد ٥" means that chapter.
    /// quote: the verse is on the screen because it was quoted, not announced or read (see _accept: a later «عدد ٥» far
    /// from it may mean the chapter being preached, this.preached)
    pub fn set_context(&mut self, book: u8, chapter: i64, now: f64, verse: Option<i64>, quote: bool) {
        self.context = Some(Ctx { book, chapter, verse, time: self.when(now), quote });
        if !quote {
            self.preached = self.context;
        }
        self.guess = None;
    }
    pub fn reset(&mut self) {
        self.recent.clear();
        self.guessed.clear();
        self.context = None;
        self.preached = None;
        self.guess = None;
        self.named = None;
        self.quoted = None;
        self.tail.clear();
        self.quote_words.clear();
        self.en_quote_words.clear();
        self.part = [None, None];
        self.short_run = [None, None];
        self.phrase_on = None;
        self.early.clear();
        self.second.reset();
        self.at_hand_refs = None;
    }

    fn key(r: &Req) -> String {
        let v = r.verse.filter(|&v| v != 0).unwrap_or(0);
        let end = r.verse_end.filter(|&e| e != 0).map_or(String::new(), |e| format!("-{e}"));
        format!("{}:{}:{v}{end}", js(r.book.map(i64::from)), js(r.chapter))
    }

    /// "حبقوق 317": the speech engine wrote chapter and verse as one number. «رومية 51 إذ قد تبررنا»: two digits as well, when the
    /// book has no such chapter (26 Dec 2026, Romans 5:1), a guess unless the verse's own words are there; of two ways to read
    /// it, the one whose words were said.
    fn split_joined(&self, r: Req) -> Option<Req> {
        let s = js(r.chapter);
        let old = self.opts.old_rules;
        if r.verse.is_some() || !(if old { 3 } else { 2 }..=4).contains(&s.len()) || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let book = r.book.map_or(0, i64::from);
        let mut ok = Vec::new();
        for k in 1..s.len() {
            let (c, v) = (s[..k].parse::<i64>().ok()?, s[k..].parse::<i64>().ok()?);
            if s.as_bytes()[k] != b'0' && self.bible.valid(book, Some(c), Some(v)) {
                ok.push((c, v));
            }
        }
        let own = if old { None } else { ok.iter().find(|x| self.own_words(book, x.0, x.1)) };
        let &(c, v) = own.or(ok.first())?;
        let guess = own.is_none() && (ok.len() > 1 || s.len() == 2); // two ways to read it: a guess
        Some(Req { chapter: Some(c), verse: Some(v), probable: r.probable || guess, ..r })
    }
    /// Were words of this verse said just now, with its place: three of them or more in a row, not only little ones, or two that
    /// hardly another verse has («قد تبررنا»; not «بالروح القدس», which everybody says)?
    fn own_words(&self, book: i64, chapter: i64, verse: i64) -> bool {
        let (words, english) = &self.hearing;
        let fi = if *english { &self.en_fuzzy_index } else { &self.fuzzy_index };
        let Some(f) = fi.as_deref().filter(|f| f.ready() && !words.is_empty()) else { return false };
        let as_written = (!english).then(|| qtokens(self.bible.verse(book, chapter, verse).unwrap_or("")));
        let Some(t) = f.told(&f.hear(words), (book, chapter, verse), 0, as_written.as_deref()).filter(|t| t.pieces_w >= 8.0) else { return false };
        // (the verses that have them all)
        let mut lists: Vec<&[u32]> = t.words.iter().filter_map(|w| f.post_of(w)).collect();
        lists.sort_by_key(|p| p.len());
        let all = lists.split_first().map_or(&[][..], |x| x.0);
        let verses: HashSet<[i64; 3]> = all.iter().filter(|id| lists[1..].iter().all(|p| p.binary_search(id).is_ok())).map(|&id| f.ids()[id as usize]).collect();
        t.pieces >= 3 || (t.pieces == 2 && (1..=3).contains(&verses.len()))
    }
    /// … the words of the sentence being heard, after the last few said before it
    fn hears(&mut self, text: &str) {
        let english = is_english(text);
        let before = if english { &self.en_quote_words } else { &self.quote_words };
        let mut words = last_n(before, 12);
        words.extend(if english { en_tokens(text) } else { qtokens(text) });
        self.hearing = (words, english);
    }

    /// The words of a text, and the references in them: worked out once, for the second look and the rules after it
    fn said(&mut self, text: &str) -> Said {
        if let Some(x) = self.at_hand_refs.take().filter(|x| x.text == text) {
            return x;
        }
        let mut all = self.tail.clone();
        let offset = all.len();
        all.extend(tokenize(text));
        let (refs, names) = self.refs_in(&all);
        Said { text: text.to_string(), all, offset, refs, names }
    }
    /// The references in the words, and the books named with no place in them
    fn refs_in(&self, all: &[String]) -> (Vec<Ref>, Vec<BookNamed>) {
        if self.opts.old_rules { (find_refs(all), Vec::new()) } else { find_refs_said(all) }
    }
    /// «ولكن يعطيكم السيد نفسه آية ها العذراء تحبل … أشعياء 14/7» (24 Dec 2026, a child: Isaiah 14:7 went up, for 55 seconds): when
    /// the words are those of the place the other way round, said here or a moment ago, it is that one
    fn turned(&self, mut r: Req, text: &str, now: f64) -> Req {
        let (Some(book), Some(c), Some(v)) = (r.book.map(i64::from), r.chapter, r.verse) else { return r };
        if self.opts.old_rules || c == v || r.verse_end.is_some() || !self.bible.valid(book, Some(v), Some(c)) {
            return r;
        }
        let words = qtokens(text);
        let said = |c: i64, v: i64| {
            let s = verse_similarity(&words, self.bible.verse(book, c, v).unwrap_or(""), None);
            (s.n >= 4 && s.cover >= 0.3) || truthy_time(self.recent.get(&format!("{book}:{c}:{v}"))).is_some_and(|t| now - t < 15000.0)
        };
        if said(v, c) && !said(c, v) {
            (r.chapter, r.verse) = (Some(v), Some(c));
        }
        r
    }
    /// A chapter and verse, or a verse alone, with no book: whose, when another book was named in the last minute, after the
    /// chapter these would be in? «طب وانجيل يوحنا إيه رأيكم؟ … في البدء كان الكلمة … وابتدى يتكلم عن الميلاد في آية عدد 14» (24 Dec
    /// 2026: Luke 1 was announced a minute before, and Luke 1:14 was on the screen for 62 seconds).
    fn other_book(&self, r: &mut Req, now: f64) {
        let Some((book, t, called)) = self.named.filter(|n| !self.opts.old_rules && now - n.1 <= 60000.0) else { return };
        let before = |x: &Option<Ctx>| x.is_none_or(|x| x.time <= t);
        if self.context.is_some_and(|c| c.book == book && !c.quote) || !before(&self.context.filter(|c| c.book != book)) || !before(&self.preached) {
            return;
        }
        let quoted = self.quoted.filter(|q| q.book == book && now - q.time <= 60000.0);
        let there = |c: Option<i64>| self.bible.valid(book as i64, c, r.verse);
        if r.chapter.is_some() {
            // (its chapter said as well: the book's own, when it was called one or quoted)
            if (called || quoted.is_some()) && there(r.chapter) {
                r.book = Some(book);
            }
        } else if let Some(q) = quoted.filter(|q| there(Some(q.chapter))) {
            // (a verse alone: of the chapter quoted since. A card, for certain on the screen only when that chapter is up)
            (r.book, r.chapter) = (Some(book), Some(q.chapter));
            r.probable = r.probable || self.context.is_none_or(|c| (c.book, c.chapter) != (book, q.chapter));
        } else if called {
            r.probable = true; // (that book or the one before, nobody can tell: a card)
        }
    }

    fn accept(&mut self, mut r: Req, source: Source, now: f64, again: bool) -> Option<Card> {
        if r.book.is_none() {
            self.other_book(&mut r, now);
        }
        if r.anded && !self.opts.old_rules && r.book.zip(r.verse).is_some_and(|(b, v)| v <= self.bible.chapter_count(b as i64)) {
            r.probable = true; // («لوقا 2 و10»: chapters 2 and 10, perhaps)
        }
        let o = &self.opts;
        // «103 عدد 3», taken for a psalm by its number alone: for certain only while the Psalms are being read
        if r.psalm_guess && !self.context.is_some_and(|c| now - c.time <= o.context_ms && c.book == 19) {
            r.probable = true;
        }
        // resolve context refs
        if r.book.is_none() {
            let fresh = |x: &Option<Ctx>| x.is_some_and(|x| now - x.time <= o.context_ms);
            let mut which = if fresh(&self.context) {
                Some(Which::Context)
            } else if fresh(&self.guess) {
                Some(Which::Guess)
            } else {
                None
            };
            // A verse up because it was quoted, then «عدد واحد» far from it: the chapter being preached, announced or read
            // in the last ten minutes. (4 Dec evening service through Google: Genesis 49 read, the prayer «اجعل أقوال
            // فمي…» put Psalm 19:14 up, then «في تكوين 49 عدد واحد» was heard as «عدد واحد»: Psalm 19:1 went up.) Near it
            // («عدد ١٣» after 19:14), the chapter quoted.
            if which == Some(Which::Context) {
                if let (Some(ctx), Some(p)) = (self.context, self.preached) {
                    if ctx.quote
                        && now - p.time <= 600000.0
                        && (p.book != ctx.book || p.chapter != ctx.chapter)
                        && r.chapter.is_none()
                        && ctx.verse.is_some()
                        && r.verse.is_some_and(|v| (v - ctx.verse.unwrap_or(0)).abs() > 3)
                    {
                        which = Some(Which::Preached);
                    }
                }
            }
            let which = which?;
            let ctx = match which {
                Which::Context => self.context,
                Which::Guess => self.guess,
                Which::Preached => self.preached,
            }?;
            // «هنقرأ لغاية عدد 18» with John 3:16 on the screen: 3:16 to 18 (not 3:18 alone)
            if r.up_to && which == Which::Context && r.chapter.is_none() {
                if let Some(cv) = ctx.verse {
                    if r.verse.unwrap_or(0) > cv {
                        r.verse_end = r.verse;
                        r.verse = Some(cv);
                    }
                }
            }
            // («متى 28 آخر اسم.» «إنجيل مادة 28 عدد 20»: the chapter just named, said again, is certain. 26 Dec 2026)
            if !self.opts.old_rules && r.chapter == Some(ctx.chapter) {
                r.probable = false;
            }
            r.book = Some(ctx.book);
            r.chapter = Some(r.chapter.unwrap_or(ctx.chapter));
            if which == Which::Guess {
                r.probable = true; // the chapter itself was a guess, so this is one too
            }
        } else if r.chapter.is_none() {
            // a book named for reading, then a verse with no chapter («تكوين … من عدد 2 لغاية 3»): the chapter on the
            // screen if it is that book, the only chapter of a one-chapter book, else chapter 1 as a card to check
            let ctx = self.context.filter(|c| now - c.time <= o.context_ms && Some(c.book) == r.book);
            match ctx {
                Some(c) => r.chapter = Some(c.chapter),
                None if r.book.is_some_and(|b| SINGLE_CHAPTER.contains(&b)) => r.chapter = Some(1),
                None => {
                    r.chapter = Some(1);
                    r.probable = true;
                }
            }
        } else if !self.bible.valid(r.book.map_or(0, i64::from), r.chapter, None) {
            r = self.split_joined(r)?;
        }
        let book = r.book.map_or(0, i64::from);
        let bible = &self.bible;
        if !bible.valid(book, r.chapter, None) {
            return None;
        }
        let chapter = r.chapter?;
        if r.verse.is_some() && !bible.valid(book, r.chapter, r.verse) {
            if r.strict {
                return None; // a misheard book name with a verse that isn't there: not a reference
            }
            r.verse = None; // misheard verse: keep chapter
            r.verse_end = None;
        }
        let count = bible.verse_count(book, chapter);
        if r.verse_end == Some(-1) && r.verse.is_some() {
            r.verse_end = Some(count);
        }
        // "مزمور واحد من واحد لعشرة" (the psalm has six verses): to the end of the chapter
        if r.verse.is_some() && r.verse_end.is_some_and(|e| e > count) {
            r.verse_end = Some(count);
        }
        if let Some(e) = r.verse_end {
            if e <= r.verse.unwrap_or(0) || !bible.valid(book, Some(chapter), Some(e)) {
                r.verse_end = None;
            }
        }
        let key = Self::key(&r);
        let dedup = o.dedup_ms;
        // found a moment ago: nothing new. (A guess is kept apart: it must not stop the verse being found for certain,
        // by its words or its reference, a moment later.)
        // (A reference that is said again is meant: "can you bring that back up? Matthew 28:19". Only the same words
        //  heard twice within a few seconds, as a preview and then as the finished sentence, are one mention.)
        // (again: a quote of a verse found a moment ago, passed on all the same: see _quote)
        let said = matches!(source, Source::Reference | Source::Context) && r.verse.is_some() && !r.probable;
        let seen_recent = truthy_time(self.recent.get(&key)).is_some_and(|last| now - last < if said { 8000.0 } else { dedup });
        let seen_guessed = || truthy_time(self.guessed.get(&key)).is_some_and(|last| now - last < dedup);
        if !again && (seen_recent || (r.probable && seen_guessed())) {
            return None;
        }
        // a chapter-only hit right after the same chapter+verse was found adds nothing
        if r.verse.is_none() {
            let prefix = format!("{book}:{chapter}:");
            let maps: &[&IndexMap<String, f64>] = if r.probable { &[&self.recent, &self.guessed] } else { &[&self.recent] };
            for m in maps {
                for (k, &tm) in m.iter() {
                    if k.starts_with(&prefix) && now - tm < dedup {
                        return None;
                    }
                }
            }
        }
        (if r.probable { &mut self.guessed } else { &mut self.recent }).insert(key.clone(), now);
        let book = book as u8;
        // a guess must not decide what a later «عدد ٥» means while a chapter that was heard clearly is being preached
        if r.probable {
            self.guess = Some(Ctx { book, chapter, verse: None, time: now, quote: false });
        } else {
            self.context = Some(Ctx { book, chapter, verse: None, time: now, quote: false });
            if source != Source::Quote {
                self.preached = self.context;
                self.named = None;
            }
            self.guess = None;
        }
        let verse_end = r.verse_end.filter(|&e| e != 0);
        let p = Passage { book, chapter: Some(chapter), verse: r.verse, verse_end: r.verse_end };
        self.seq += 1;
        Some(Card {
            id: self.seq,
            key,
            source,
            book,
            chapter,
            verse: r.verse,
            verse_end,
            label: ref_label(&p, false, false),
            label_en: ref_label(&p, true, false),
            text: r.verse.and_then(|v| self.bible.verse(book as i64, chapter, v)).map(str::to_string),
            time: now,
            probable: r.probable,
            from: r.from && r.verse.is_some() && verse_end.is_none(),
            lang: None,
            joined: false,
            card_only: false,
            phrase: None,
            again: false,
            grown: false,
            match_: None,
            also_in: None,
            undo: None,
        })
    }

    fn index_ready(&self, english: bool) -> bool {
        let index = if english { &self.en_quote_index } else { &self.quote_index };
        index.as_ref().is_some_and(|i| i.ready())
    }

    pub fn process_final(&mut self, text: &str, now: f64) -> Vec<Card> {
        let now = self.when(now);
        self.interim_refs = Some(Vec::new());
        self.quoted_seen = false; // (the words were a verse found or shown a moment ago: no card, but they were scripture)
        let english = is_english(text);
        let lang = if english { Lang::En } else { Lang::Ar };
        let Said { all, offset, refs, names, .. } = self.said(text);
        let mut out = Vec::new();
        let last = refs.last().map_or(0, |r| r.end);
        // (those that were given while it was being said are not said again)
        let early = std::mem::take(&mut self.early);
        self.said_early = early.iter().any(|x| x.given);
        if !self.opts.old_rules {
            self.hears(text);
        }
        for r in refs {
            if r.end <= offset {
                continue;
            }
            let source = if r.kind == RefKind::Context { Source::Context } else { Source::Reference };
            let req = self.turned(Req::of(&r), text, now);
            let (said, key) = (Self::key(&Req::of(&r)), Self::key(&req));
            if early.iter().any(|x| x.given && (x.said == said || x.key == key)) {
                continue;
            }
            if let Some(mut c) = self.accept(req, source, now, false) {
                c.lang = Some(lang);
                out.push(c);
            }
        }
        if let Some(n) = names.iter().rfind(|n| n.end > offset && n.start >= last) {
            self.named = Some((n.book, now, n.cue));
        }
        self.tail = last_n(&all, self.opts.tail_tokens);
        if !self.opts.quotes || !self.index_ready(english) {
            return out;
        }
        let l = self.look(text, english, now, true);
        if let Some(cont) = &l.cont {
            self.phrase_on = Some(PhraseOnAt { on: cont.clone(), lang, time: now }); // (it may go on in the next sentence)
        }
        for it in &l.hits {
            if it.reference.is_some() {
                if let Some(c) = self.phrase(it, now, lang) {
                    out.push(c);
                }
            }
        }
        if l.used {
            self.part[lang.i()] = None;
        }
        let mut words = l.words.clone();
        let c = match &l.q {
            Some(q) => self.take_q(q, now, l.grown),
            None => Take::None,
        };
        let found = !matches!(c, Take::None);
        match (c, l.carried) {
            // (found in short pieces: see _look)
            (Take::Card(mut c), true) => {
                c.lang = Some(lang);
                c.joined = true;
                out.push(*c);
            }
            (Take::Seen, true) => {}
            (c @ (Take::Card(_) | Take::Seen), false) => {
                match c {
                    Take::Card(mut c) => {
                        c.lang = Some(lang);
                        out.push(*c);
                    }
                    _ => self.quoted_seen = true,
                }
                if let Some(q) = l.q.clone() {
                    self.part[lang.i()] = Some(Part { words: words.clone(), q, added: l.added, time: now, near: false });
                }
                words = Vec::new();
            }
            (Take::None, _) => {
                if let Some(near) = l.near.clone() {
                    self.part[lang.i()] = Some(Part { words: words.clone(), q: near, added: l.added, time: now, near: true });
                }
            }
        }
        // (a short sentence that found nothing: its words count as new for the one said straight after it; see _look)
        let run = self.short_run[lang.i()];
        let o = &self.opts;
        self.short_run[lang.i()] = if !(o.short_run_ms > 0.0) || found || !l.hits.is_empty() || l.added > 4 {
            None
        } else {
            let before = run.filter(|r| now - r.time <= o.short_run_ms).map_or(0, |r| r.n);
            Some(ShortRun { n: before + l.added, time: now })
        };
        if english {
            self.en_quote_words = words;
        } else {
            self.quote_words = words;
        }
        out
    }

    /// The words to look for a quote in (the last few said and this text, without the set prayers and formulas among
    /// them) and the verse found in them. Changes nothing: processFinal acts on what it returns, quoteLive only looks.
    fn look(&self, text: &str, english: bool, now: f64, finished: bool) -> Look {
        let lang = if english { Lang::En } else { Lang::Ar };
        let o = &self.opts;
        let mut fresh = if english { en_tokens(text) } else { qtokens(text) };
        if !o.old_rules && !english {
            without_numbers(&mut fresh);
        }
        let mut words = if english { self.en_quote_words.clone() } else { self.quote_words.clone() };
        let from = words.len();
        words.extend(fresh.iter().cloned());
        let mut added = fresh.len();
        let on = self.phrase_on.as_ref().filter(|p| p.lang == lang && now - p.time <= o.phrase_ms).map(|p| &p.on);
        let scan = self.phrases.scan(&words, english, on, from);
        if !scan.hits.is_empty() || scan.cont.is_some() {
            added = scan.keep[from..].iter().filter(|&&k| k).count();
            words = words.into_iter().zip(scan.keep.iter()).filter(|(_, k)| **k).map(|(w, _)| w).collect();
        }
        words = self.window(&words, english);
        let new_from = words.len().saturating_sub(added);
        // (the words just said that count: «ها؟» alone neither finishes a quote nor uses up its first piece)
        let real = if o.old_rules { added } else { idle_words(&words, english).skip[new_from..].iter().filter(|s| !**s).count() };
        // A quote said in short pieces, a pause after every two or three words: Sameh's AI Speech Model ends a sentence
        // at each half-second pause («اذوا بالقيد اتاذى …» «ازاء نفسي» «في الحديد» «دخلت نفسه», Psalm 105:18, 4 Dec 2026),
        // and each piece alone brings too few new words for a card. So the short sentences said just before this one (four
        // words or fewer each, each within 6 s of the next: a long sentence arrives only when it ends), which found
        // nothing, count as new words too (up to 8). Only for that model (Detector.tuning).
        let carry = match self.short_run[lang.i()] {
            Some(r) if o.short_run_ms > 0.0 && now - r.time <= o.short_run_ms => r.n.min(o.short_run_words),
            _ => 0,
        };
        let find_from = new_from.saturating_sub(carry);
        // A verse said in pieces («لأنه هكذا أحب الله العالم» … «حتى بذل ابنه الوحيد»): the first piece found the verse,
        // which uses its words up, and the next piece alone is too short to find it. So the piece before is looked at
        // together with this sentence first: more of the same verse than before is the verse being said in full (grown).
        let (mut q, mut grown) = (None, false);
        // (a single word can finish a quote that was half heard: «… وتضحك على الزمان» then «الآتي», Proverbs 31:25, 5 Dec
        //  2026, through Sameh's AI Speech Model; it must still be more of that same verse)
        let part = self.part[lang.i()].as_ref();
        let used = part.is_some_and(|p| real >= 2 || (real == 1 && p.near));
        if let Some(part) = part.filter(|p| used && now - p.time <= o.part_ms) {
            // (with what was said since the piece, a word on its own between them, «لعازر.»; the words of a piece that found no
            //  verse are kept beside it)
            let since = if o.old_rules || part.near { new_from } else { 0 };
            let mut joined = part.words.clone();
            joined.extend(words[since..].iter().cloned());
            let all = joined.len();
            let joined = self.window(&joined, english);
            let jf = (joined.len() as i64 - (words.len() - since) as i64 - part.added as i64).max(0) as usize;
            // (some of it said in this sentence)
            let j = self.find_new(&joined, jf, joined.len().saturating_sub(added), english, now).filter(|j| j.said.as_ref().is_none_or(|s| s.new >= 1));
            if let Some(j) = j {
                if j.same_verse(&part.q) && (j.is_fuzzy() != part.q.is_fuzzy() || j.hits > part.q.hits) {
                    q = Some(j);
                    grown = true;
                    added = joined.len().min(added + part.added);
                    words = joined;
                } else if !o.old_rules && !j.same_verse(&part.q) && (words_in(&j) > words_in(&part.q) || after(&part.q, &j, all - joined.len())) {
                    // … or all of it is another verse, with more of its words than the first piece had of the one it was
                    // taken for («ونادى بصوت عظيم.» «لعازر.» «هلم خارجا.», 12 Dec at church: 2 Kings 18:28 at first, then John
                    // 11:43, which never came: the card had used «بصوت عظيم» up), or a verse begun after that one («كل شيء به
                    // كان وبغيره لم … حامل كل الأشياء بإيه؟» «بكلمة قدرته»: John 1:3, then Hebrews 1:3)
                    q = Some(j);
                    added = joined.len().min(added + part.added);
                    words = joined;
                }
            }
        }
        let mut carried = false;
        if q.is_none() {
            q = self.find(&words, new_from, english, now);
            // Found only with the short sentences before it counted as new: a card to check, never on the screen by
            // itself, and its words are not used up, so the next piece can still find the whole verse (and put it up as
            // before): «قد سمعت صلاتك» «قد رأيت دموعك» fits Isaiah 38:5 as well as 2 Kings 20:5, until «ها أنا ذا أشفيك».
            // Not while other verses are listed with the same words.
            if q.is_none() && carry != 0 {
                if let Some(c2) = self.find(&words, find_from, english, now) {
                    if c2.also_in.is_empty() {
                        q = Some(c2);
                        carried = true;
                    }
                }
            }
        }
        // No verse, but three words or more of one in their order (a quote half heard, or said in two breaths: 2 Dec,
        // «لأني أنا ذا صانع أمر جديدًا.» … «الآن …», Isaiah 43:19): kept like a piece that found a verse, for the next
        // sentence to make up (it must then be the same verse, with more of its words, enough by the usual rules).
        // (also when the piece before was not made up by this sentence: this may be the first piece of another verse)
        let near = if q.is_none() { self.near(&words, find_from, english, now) } else { None };
        // … and cards that never go on the screen by themselves (24 Dec 2026): a word said with another particle than the verse
        // has it (`FuzzyQuoteIndex::suited`); and three words right after «مكتوب», «الكتاب بيقول» («مكتوب عنك احزانا حملها» «اوجاعا
        // نتحملها», Isaiah 53:4 with a letter wrong in each word)
        if q.is_none() && finished && !o.old_rules && !english {
            let written = |n: &&QuoteMatch| {
                let at = n.w0.map_or(0, |w| w.max(0) as usize).min(words.len());
                n.block_w.unwrap_or(0.0) >= 14.0 && n.also_in.is_empty() && is_written(&words[at.saturating_sub(4)..at])
            };
            let loose = || self.fuzzy_index.as_deref().filter(|f| f.ready()).and_then(|f| f.quote(&f.hear(&words).loosely(), new_from, self.prefer(now), None));
            q = near.as_ref().filter(written).cloned().or_else(loose);
            carried = q.is_some();
        }
        Look { q, grown, words, added, hits: scan.hits, used, cont: scan.cont, near, carried }
    }

    /// Words still being said: the verse they quote, if any -> { q, grown, lang }. Nothing is changed (the sentence is
    /// looked at afresh when it is finished); take() makes the card when the screen rules want it now.
    pub fn quote_live(&self, text: &str, now: f64) -> Option<Found> {
        let english = is_english(text);
        if !self.opts.quotes || !self.index_ready(english) {
            return None;
        }
        let l = self.look(text, english, self.when(now), false);
        // (one found in short pieces: its card when the sentence ends)
        match l.q {
            Some(q) if !l.carried => Some(Found { q, grown: l.grown, lang: if english { Lang::En } else { Lang::Ar } }),
            _ => None,
        }
    }
    pub fn take(&mut self, found: &Found, now: f64) -> Option<Card> {
        let q = &found.q;
        let key = format!("{}:{}:{}", q.book, q.chapter, q.verse);
        let before = Undo { key: key.clone(), recent: self.recent.get(&key).copied(), guess: self.guess };
        let now = self.when(now);
        match self.take_q(q, now, found.grown) {
            Take::Card(mut c) => {
                c.lang = Some(found.lang);
                c.undo = Some(before);
                Some(*c)
            }
            _ => None,
        }
    }
    /// A verse that has its card from words still being said (`key`: book:chapter:verse): one of a moment ago, if it is not yet
    pub fn has_card(&mut self, key: &str, now: f64) {
        let now = self.when(now);
        if truthy_time(self.recent.get(key)).is_none_or(|t| now - t >= self.opts.dedup_ms) {
            self.recent.insert(key.to_string(), now);
        }
    }
    /// … and given back: the screen rules did not want it yet, so it is as if it had not been looked at
    pub fn untake(&mut self, c: &Card) {
        let Some(u) = &c.undo else { return };
        match u.recent {
            None => {
                self.recent.shift_remove(&u.key);
            }
            Some(t) => {
                self.recent.insert(u.key.clone(), t);
            }
        }
        self.guess = u.guess;
    }

    /// a set prayer was said: the card for its verse or passage
    fn phrase(&mut self, it: &PhraseItem, now: f64, lang: Lang) -> Option<Card> {
        let (context, guess) = (self.context, self.guess);
        let r = it.reference?;
        let mut c = self.accept(
            Req { book: Some(r.book), chapter: r.chapter, verse: r.verse, verse_end: r.verse_end, ..Req::default() },
            Source::Phrase,
            now,
            false,
        )?;
        if it.action == "card" {
            c.card_only = true;
            self.context = context;
            self.guess = guess;
        }
        c.lang = Some(lang);
        c.phrase = Some(it.text.clone());
        Some(c)
    }

    /// A quote found was no new one (its words are the verse's on the screen, or it is up): it is nothing's first piece. What
    /// was said after it may be («كل شيء به كان وبغيره لم … حامل كل الأشياء بإيه؟» «بكلمة قدرته»: John 1:3 was up, and then
    /// Hebrews 1:3, 12 Dec at church)
    pub fn drop_piece(&mut self, lang: Lang) {
        let Some(p) = self.part[lang.i()].take() else { return };
        let Some(rest) = p.q.said.as_ref().and_then(|t| p.words.get(t.last + 1..)).map(<[String]>::to_vec) else { return };
        if let Some(q) = self.near(&rest, 0, lang == Lang::En, p.time) {
            self.part[lang.i()] = Some(Part { added: rest.len(), words: rest, q, time: p.time, near: true });
        }
    }

    /// the chapter whose verses are likelier than others with as many of the words: the one being preached
    fn prefer(&self, now: f64) -> Option<(i64, i64)> {
        // (not one that is up because a verse of it was quoted, perhaps wrongly: Genesis 16:11, up for «ستلدين ابنًا وتدعين
        //  اسمه …», was preferred to the verse being quoted, Matthew 1:21, until its end. 19 Dec 2026)
        let c = self.context.filter(|c| self.opts.old_rules || !c.quote)?;
        self.fresh(&c, now).then_some((c.book as i64, c.chapter))
    }
    fn fresh(&self, c: &Ctx, now: f64) -> bool {
        now - c.time < self.opts.context_ms
    }
    /// The last words a quote is looked for in: 22, the fillers not counted (six at most)
    fn window(&self, words: &[String], english: bool) -> Vec<String> {
        let n = self.opts.quote_window;
        if self.opts.old_rules || n == 0 || words.len() <= n {
            return last_n(words, n);
        }
        let tail = last_n(words, n + 6);
        let fill = fillers(&tail, english);
        let (mut from, mut left) = (tail.len(), n);
        while from > 0 && left > 0 {
            from -= 1;
            left -= usize::from(!fill[from]);
        }
        tail[from..].to_vec()
    }
    /// The chapter at hand: named in the last minute and a half with nothing of it up yet, or the one on the screen, or the
    /// last one named (four minutes)
    fn at_hand(&self, now: f64) -> Option<((i64, i64), AtHand)> {
        let c = self.context.filter(|c| self.fresh(c, now))?;
        let named = c.verse.is_none() && !c.quote && now - c.time <= 90000.0;
        Some(((c.book as i64, c.chapter), if named { AtHand::Named } else { AtHand::Open }))
    }

    /// The verse these words are from: word for word, or (Arabic) with a few words heard differently. Changes nothing.
    pub fn find<S: AsRef<str>>(&self, words: &[S], new_from: usize, english: bool, now: f64) -> Option<QuoteMatch> {
        self.find_new(words, new_from, new_from, english, now)
    }
    /// (new_from: from there on the words count as new, a quote's first piece among them; said_from: this sentence's own)
    fn find_new<S: AsRef<str>>(&self, words: &[S], new_from: usize, said_from: usize, english: bool, now: f64) -> Option<QuoteMatch> {
        let words: Vec<&str> = words.iter().map(AsRef::as_ref).collect();
        let index = if english { &self.en_quote_index } else { &self.quote_index };
        let fi = if english { &self.en_fuzzy_index } else { &self.fuzzy_index };
        let fuzzy = fi.as_deref().filter(|f| f.ready());
        let prefer = self.prefer(now);
        // (as verses are really said: FuzzyQuoteIndex.hear)
        let heard = fuzzy.filter(|_| !self.opts.old_rules).map(|f| f.hear(&words));
        // the words without those that may be passed over, and where the new ones begin among them
        let (clean, clean_from) = match heard.as_ref().and_then(|h| h.idle.as_ref()) {
            Some(i) if i.n > 0 => i.without(&words, new_from),
            _ => (words.clone(), new_from),
        };
        let mut exact = index.as_ref().and_then(|i| i.query(&words));
        if clean.len() < words.len() {
            // (word for word but for «إيه؟»: the better of the two)
            let c = index.as_ref().and_then(|i| i.query(&clean));
            if c.as_ref().is_some_and(|c| exact.as_ref().is_none_or(|e| c.hits > e.hits)) {
                exact = c;
            }
        }
        let ask = |f: &FuzzyQuoteIndex| match &heard {
            Some(h) => f.quote(h, new_from, prefer, None),
            None => f.query(&words, new_from, prefer, None),
        };
        let mut q = exact.or_else(|| fuzzy.and_then(ask));
        // A few words in a row are a verse's, word for word: more of that same verse may have been said with a word or
        // two different («الرب راعي فلا يعوزني شيئا»: «شيء»). That fuller match is kept beside the first one (match.more).
        if let (Some(q0), Some(fz)) = (q.as_mut(), fuzzy) {
            if !q0.is_fuzzy() && q0.hits < 4 {
                if let Some(f) = ask(fz) {
                    if f.same_verse(q0) && f.hits >= 5 {
                        q0.more = Some(More {
                            hits: f.hits,
                            coverage: f.coverage,
                            fresh: f.fresh,
                            block: f.block,
                            block_w: f.block_w,
                            intro: f.intro,
                            one: f.also_in.is_empty(),
                        });
                    }
                }
            }
        }
        // In the chapter at hand less is enough to know a verse (quote_in). Taken when nothing else was found, or something
        // with less of it; the same verse is marked as being in that chapter. (English: only in a chapter just named, and two
        // of the three words real ones. An interpreter says the verse on the screen in words that are the next one's too: "I
        // am going to open your graves", Ezekiel 37:12, 13.)
        let at_hand = self.at_hand(now).filter(|(_, kind)| !english || *kind == AtHand::Named);
        if let (Some(h), Some(f), Some((at, kind))) = (&heard, fuzzy, at_hand) {
            if let Some(mut c) = f.quote_in(h, said_from, at, kind == AtHand::Named).filter(|c| !english || c.block_c.unwrap_or(0) >= 2) {
                c.at_hand = Some(kind);
                match q.as_mut() {
                    Some(q0) if q0.same_verse(&c) => q0.at_hand = Some(kind),
                    Some(q0) if !q0.is_fuzzy() || q0.weight > c.weight * 1.25 => {}
                    _ => q = Some(c),
                }
            }
        }
        // A quote begins where its verse does, or where somebody begins to speak in it: three words of it are enough then, when
        // no other verse has them (begun). What was found is only marked when it is that verse.
        if let Some(b) = (!english && !self.opts.old_rules).then(|| self.begun(&clean, clean_from)).flatten() {
            match q.as_mut() {
                Some(q0) if q0.same_verse(&b) => q0.at_hand = q0.at_hand.or(b.at_hand),
                Some(q0) if !q0.is_fuzzy() || q0.weight > b.weight * 1.25 => {}
                _ => q = Some(b),
            }
        }
        // A short verse said whole, word for word, here or across a pause («بكى يسوع», «صلوا بلا انقطاع», «طوبى للحزانى
        // لأنهم يتعزون»): two to four words are too few for the rules above, which count runs of three (29 Nov: "it does
        // not work for the short ones"). whole: it may go up by itself (Director._clear), when no other verse has the words.
        if !english {
            if let Some(s) = self.short_verse(&clean, clean_from) {
                match q.as_mut() {
                    Some(q0) if q0.same_verse(&s) => {
                        q0.whole = Some(true);
                        if q0.also_in.is_empty() {
                            q0.also_in = s.also_in;
                        }
                    }
                    Some(_) => {}
                    None => q = Some(s),
                }
            }
        }
        if let (Some(q0), Some(h), Some(f)) = (q.as_mut(), &heard, fuzzy) {
            let told = |r: VerseRef| {
                let as_written = (!english).then(|| qtokens(self.bible.verse(r.book, r.chapter, r.verse).unwrap_or("")));
                f.told(h, (r.book, r.chapter, r.verse), said_from, as_written.as_deref())
            };
            q0.said = told(q0.at());
            if !english && !q0.also_in.is_empty() {
                self.either(q0, now, &told);
            }
            if let Some(mut t) = q0.said.take() {
                // (what was said right after it is the next verse: it is known by the words of both)
                if let Some(n) = told(VerseRef { verse: q0.verse + 1, ..q0.at() }).filter(|n| n.first > t.last && n.pieces >= 3) {
                    (t.pieces, t.pieces_w) = (t.pieces + n.pieces, t.pieces_w + n.pieces_w);
                }
                // The verse that is up, or was found a moment ago, and more was said after it: that may be another («أبوكم
                // إبراهيم تهلل بأن يرى يومي فرأى وفرح … فالرب رد عليهم وقال لهم قبل أن يكون إبراهيم», 12 Dec at church: as long
                // as John 8:56 was among the words, 8:58 was not found)
                let from = t.last + 1;
                q0.said = Some(t);
                if words.len() >= from + 3 && self.just_found(q0, now) {
                    let after = self.find_new(&words[from..], new_from.saturating_sub(from), said_from.saturating_sub(from), english, now);
                    if let Some(mut a) = after.filter(|a| !a.same_verse(q0)) {
                        a.w0 = a.w0.map(|w| w + from as i64);
                        if let Some(t) = a.said.as_mut() {
                            t.first += from;
                            t.last += from;
                        }
                        return Some(a);
                    }
                }
            }
        }
        q
    }
    /// The verse that three of these words begin (the last of them new), or begin what somebody says in it («قال له يسوع: أنا هو
    /// الطريق …»), when no other verse has them and they weigh 13 (14 after «يا»: «يا سيد تعال» is a prayer, and John 11:34
    /// too): said so, they are its quote. (23 Dec 2026: in 736 hours of sermons such words were said about 9,500 times, 49 of
    /// 50 looked at being the verse; in 352 hours of talk with no verses in it, 6 times.)
    fn begun(&self, words: &[&str], new_from: usize) -> Option<QuoteMatch> {
        let (index, fuzzy) = (self.quote_index.as_ref()?, self.fuzzy_index.as_ref()?);
        for i in (0..=words.len().checked_sub(3)?).rev().take_while(|i| i + 3 > new_from) {
            let three = [words[i], words[i + 1], words[i + 2]];
            let Some((b, c, v)) = index.only(three).filter(|_| !PRAYED.contains(&three)) else { continue };
            // (the verse as it is written, and where its sentences begin)
            let text = without_note(self.bible.verse(b, c, v).unwrap_or(""));
            let parts: Vec<Vec<String>> = text.split([':', '.', '!', '؟', '؛']).map(qtokens).collect();
            let len: usize = parts.iter().map(Vec::len).sum();
            let same = |p: &Vec<String>| p.iter().zip(&words[i..]).take_while(|(a, b)| a == *b).count();
            let Some((p, n)) = parts.iter().map(|p| (p, same(p))).find(|x| x.1 >= 3) else { continue };
            let weight: f64 = p[..n].iter().map(|w| fuzzy.weight(&soft(w))).sum();
            if weight < if words[i] == "يا" { 14.0 } else { 13.0 } {
                continue;
            }
            let n = n as i64;
            return Some(QuoteMatch {
                book: b,
                chapter: c,
                verse: v,
                hits: n,
                fresh: Some(n.min(i as i64 + n - new_from as i64)),
                weight,
                coverage: n as f64 / len as f64,
                ties: None,
                block: Some(n),
                block_w: Some(weight),
                block_c: None,
                w0: Some(i as i64),
                intro: None,
                fuzzy: Some(true),
                whole: None,
                also_in: Vec::new(),
                ambiguous: Some(false),
                more: None,
                at_hand: Some(AtHand::Begun),
                said: None,
            });
        }
        None
    }
    /// The same saying in two places, three or four (in more it is a formula, «وكلم الرب موسى قائلا»): the Gospels, a prophet
    /// quoted, a psalm told again («للثعالب أوجرة ولطيور السماء أوكار …», «العذراء تحبل وتلد ابنا …»). When half of one of them was
    /// said, word for word, any is right, and it may go up: the one in the chapter on the screen, else a psalm (it is told again
    /// in 2 Samuel, 1 Chronicles and by the apostles), else the one that fits best. (A phrase that verses share is little of each,
    /// «التلميذ الذي كان يسوع يحبه»: a card, as before. 23 Dec 2026: in 736 hours of sermons 280 verses were only a card for that, 37
    /// of 40 looked at being what was quoted; in 352 hours of talk, none.)
    fn either(&self, q: &mut QuoteMatch, now: f64, told: &dyn Fn(VerseRef) -> Option<Told>) {
        let others = q.ties.unwrap_or(0) + if q.is_fuzzy() || q.whole == Some(true) { 0 } else { q.also_in.len() as i64 };
        let half = |t: &Told| t.pieces >= 4 && t.pieces_w >= 15.0 && 2 * t.n >= t.len;
        let places = std::iter::once((q.at(), q.said.clone())).chain(q.also_in.iter().map(|r| (*r, told(*r))));
        let places: Vec<(VerseRef, Told)> = places.filter_map(|(r, t)| Some((r, t?))).collect();
        if !places.iter().any(|p| half(&p.1)) {
            return;
        }
        let most = places.iter().map(|p| p.1.pieces_w).fold(0.0, f64::max);
        let open = self.context.filter(|c| self.fresh(c, now)).map(|c| (c.book as i64, c.chapter));
        let same: Vec<(VerseRef, Told)> = places.into_iter().filter(|p| p.1.pieces_w >= 0.8 * most).collect();
        // (half of one of them is enough)
        q.coverage = same.iter().map(|(_, t)| t.n as f64 / t.len as f64).fold(q.coverage, f64::max);
        let Some((r, t)) = same.into_iter().max_by_key(|(r, _)| (open == Some((r.book, r.chapter)), r.book == PSALMS, *r == q.at())) else { return };
        if r != q.at() {
            let was = q.at();
            q.also_in.iter_mut().filter(|x| **x == r).for_each(|x| *x = was);
            (q.book, q.chapter, q.verse) = (r.book, r.chapter, r.verse);
        }
        q.said = Some(Told { either: others <= 3, ..t });
    }
    /// this verse was found or shown in the last minute and a half
    fn just_found(&self, q: &QuoteMatch, now: f64) -> bool {
        let last = truthy_time(self.recent.get(&format!("{}:{}:{}", q.book, q.chapter, q.verse)));
        last.is_some_and(|t| now - t < self.opts.dedup_ms)
    }
    /// Three words or more of one verse in their order, most of them just said, not enough for a card -> that verse, or
    /// None
    fn near<S: AsRef<str>>(&self, words: &[S], new_from: usize, english: bool, now: f64) -> Option<QuoteMatch> {
        let fi = if english { &self.en_fuzzy_index } else { &self.fuzzy_index };
        let fi = fi.as_deref().filter(|f| f.ready())?;
        let o = QueryOpts { min_words: Some(3), min_fresh: Some(2), min_score: Some(9.0) };
        let q = if self.opts.old_rules { fi.query(words, new_from, self.prefer(now), Some(&o)) } else { fi.quote(&fi.hear(words), new_from, self.prefer(now), Some(&o)) };
        q.filter(|q| q.block.unwrap_or(0) >= 3)
    }
    /// The short verse (two to four words) that these words end with, or have just said all of -> a match, or None
    fn short_verse<S: AsRef<str>>(&self, words: &[S], new_from: usize) -> Option<QuoteMatch> {
        let short = self.short.get_or_init(|| {
            let mut m: HashMap<String, Vec<VerseRef>> = HashMap::new();
            let b = &self.bible;
            for book in 1..=66i64 {
                for c in 1..=b.chapter_count(book) {
                    for v in 1..=b.verse_count(book, c) {
                        let w = qtokens(b.verse(book, c, v).unwrap_or(""));
                        if w.len() < 2 || w.len() > 4 {
                            continue;
                        }
                        let k = w.iter().map(|x| soft(x)).collect::<Vec<_>>().join(" ");
                        m.entry(k).or_default().push(VerseRef { book, chapter: c, verse: v });
                    }
                }
            }
            m
        });
        let w: Vec<String> = words.iter().map(|x| soft(x.as_ref())).collect();
        for n in (2..=4usize).rev() {
            let mut i = w.len() as i64 - n as i64;
            while i >= 0 && i + n as i64 > new_from as i64 {
                let at = i as usize;
                let refs = short.get(&w[at..at + n].join(" "));
                i -= 1;
                // («وكلم الرب موسى قائلا», forty times: no verse in particular)
                let Some(refs) = refs.filter(|r| r.len() <= 6) else { continue };
                let r = refs[0];
                // (its very words, the ending aside, «لا تزني», «لا تطفئ الروح» for «لا تطفئوا»: «لا تظن» sounds like «لا تزن» too, Exodus
                //  20:14, which talk put up seven times in 352 hours)
                let cut = |x: &str, end: &[&str]| end.iter().find_map(|e| x.strip_suffix(e)).filter(|r| jlen(r) >= 3).unwrap_or(x).to_string();
                let end = |x: &str| cut(&cut(x, &["وا"]), &["ي", "ا", "ه"]);
                let very = self.opts.old_rules || qtokens(self.bible.verse(r.book, r.chapter, r.verse).unwrap_or("")).iter().zip(&words[at..]).all(|(a, b)| end(a) == end(b.as_ref()));
                if !very {
                    continue;
                }
                let n = n as i64;
                return Some(QuoteMatch {
                    book: r.book,
                    chapter: r.chapter,
                    verse: r.verse,
                    hits: n,
                    fresh: Some(n.min(at as i64 + n - new_from as i64)),
                    weight: n as f64,
                    coverage: 1.0,
                    ties: (!self.opts.old_rules).then(|| refs.len() as i64 - 1),
                    block: Some(n),
                    block_w: Some(n as f64),
                    block_c: None,
                    w0: None,
                    intro: None,
                    fuzzy: None,
                    whole: Some(true),
                    also_in: refs[1..refs.len().min(4)].to_vec(),
                    ambiguous: Some(refs.len() > 1),
                    more: None,
                    at_hand: None,
                    said: None,
                });
            }
        }
        None
    }
    /// … and its card. (grown: the rest of a verse whose first words were found a moment ago.)
    fn take_q(&mut self, q: &QuoteMatch, now: f64, grown: bool) -> Take {
        let ctx = self.context;
        let last = truthy_time(self.recent.get(&format!("{}:{}:{}", q.book, q.chapter, q.verse)));
        // found or shown a moment ago: no new card, and its words are used up. The screen rules ask to be told all the
        // same (opts.again): the verse may have left the screen since, and saying it again then brings it back.
        let again = last.is_some_and(|last| now - last < self.opts.dedup_ms);
        if again && !self.opts.again {
            return Take::Seen;
        }
        let req = Req { book: u8::try_from(q.book).ok(), chapter: Some(q.chapter), verse: Some(q.verse), ..Req::default() };
        let Some(mut c) = self.accept(req, Source::Quote, now, again) else {
            return if again { Take::Seen } else { Take::None };
        };
        if again {
            c.again = true;
        }
        if again && grown {
            c.grown = true;
        }
        c.match_ = Some(CardMatch {
            hits: q.hits,
            coverage: q.coverage,
            fuzzy: q.is_fuzzy(),
            fresh: q.fresh,
            weight: q.weight,
            block: q.block,
            block_w: q.block_w,
            block_c: q.block_c,
            whole: q.whole == Some(true),
            intro: q.intro == Some(true),
            more: q.more.clone(),
            at_hand: q.at_hand,
            said: q.said.clone(),
            second: false,
        });
        self.quoted_was = self.quoted;
        self.quoted = Some(Ctx { book: c.book, chapter: c.chapter, verse: c.verse, time: now, quote: true });
        self.context = ctx; // quoted words do not decide what a later «عدد ٩» means: the last reference, or the verse on screen, does
        c.also_in = Some(
            q.also_in
                .iter()
                .map(|r| {
                    let p = Passage { book: r.book as u8, chapter: Some(r.chapter), verse: Some(r.verse), verse_end: None };
                    AlsoIn { book: r.book, chapter: r.chapter, verse: r.verse, label: ref_label(&p, false, false), label_en: ref_label(&p, true, false) }
                })
                .collect(),
        );
        Take::Card(Box::new(c))
    }

    /// Interim text changes as the recognizer refines it, so only accept complete book+chapter+verse references that are
    /// not at the very end of the text.
    pub fn process_interim(&mut self, text: &str, now: f64) -> Vec<Card> {
        let now = self.when(now);
        let mut all = self.tail.clone();
        let offset = all.len();
        all.extend(tokenize(text));
        let mut out = Vec::new();
        let lang = if is_english(text) { Lang::En } else { Lang::Ar };
        // The last word of a preview is often a guess at a word cut in half («يوحنا ثلاثة ستة عام» on the way to «ستة
        // عشر»): a reference counts once two previews in a row have it.
        let before = self.interim_refs.take().unwrap_or_default();
        let mut now_ = Vec::new();
        for r in self.refs_in(&all).0 {
            if r.end <= offset || r.end >= all.len() || r.kind != RefKind::Reference || r.verse.is_none() {
                continue;
            }
            let k = format!("{}:{}:{}:{}", js(r.book.map(i64::from)), js(r.chapter), js(r.verse), r.verse_end.filter(|&e| e != 0).unwrap_or(0));
            let seen = before.contains(&k);
            now_.push(k);
            if !seen {
                continue;
            }
            let req = self.turned(Req::of(&r), text, now);
            if let Some(mut c) = self.accept(req, Source::Reference, now, false) {
                c.lang = Some(lang);
                out.push(c);
            }
        }
        self.interim_refs = Some(now_);
        out
    }
    /// References in the words still being said (26 Dec 2026, the user: "While the AI model is writing the text, if a verse
    /// reference is found mentioned before the sentence ends, show it"). Book, chapter and verse; the book and chapter may
    /// have been said a moment before («متى أصحاح 1.» … «عدد 23»). One is certain when
    /// - two previews one after the other have it, and something was said after it; or, at the very end of both, when no
    ///   word came for 0.6 s (the number may go on, «واحد وعشرين»);
    /// - or the verse's own words are there too («رومية 8:31 إن كان الله معنا»);
    /// - or it is another number in place of the one that was given («8:1», then «8:31»): the right one, at once.
    /// Before that it has its card, which never goes on the screen by itself. seg: the sentence's number.
    pub fn references_live(&mut self, text: &str, seg: Option<f64>, now: f64) -> Vec<EarlyCard> {
        let now = self.when(now);
        if self.early_seg != seg {
            self.early.clear();
            self.early_seg = seg;
        }
        self.previews += 1;
        let n = self.previews;
        let Said { all, offset, refs, .. } = self.said(text);
        self.hears(text);
        // the places in it
        let mut found: Vec<(Req, String, bool)> = Vec::new();
        let mut chapter: Option<(u8, i64)> = None; // (one named in these words, its verse still to come)
        for r in refs.iter().filter(|r| r.end > offset) {
            let mut req = Req::of(r);
            let said = Self::key(&req);
            if r.kind == RefKind::Context {
                let named = chapter.or_else(|| self.context.filter(|c| c.verse.is_none() && !c.quote && now - c.time <= 90000.0).map(|c| (c.book, c.chapter)));
                let Some((b, c)) = named.filter(|x| !req.up_to && req.verse.is_some() && req.chapter.is_none_or(|c| c == x.1)) else { continue };
                (req.book, req.chapter, req.probable) = (Some(b), Some(c), false);
            } else if let (Some(b), Some(c), None) = (req.book, req.chapter, req.verse) {
                if self.bible.valid(b as i64, Some(c), None) {
                    chapter = Some((b, c));
                    continue;
                }
                let Some(x) = self.split_joined(req) else { continue };
                req = x;
            }
            let to_come = req.verse_end.is_none() && all.get(r.end).is_some_and(|w| RANGE_KW.contains(&w.as_str())); // («من 3 ل …»)
            if to_come || req.verse.is_none() || (req.chapter.is_some() && !self.bible.valid(req.book.map_or(0, i64::from), req.chapter, req.verse)) {
                continue;
            }
            found.push((self.turned(req, text, now), said, r.end >= all.len()));
        }
        let mut out = Vec::new();
        let keys: Vec<String> = found.iter().map(|x| Self::key(&x.0)).collect();
        for ((req, said, end), key) in found.into_iter().zip(&keys) {
            let book = req.book.unwrap_or(0);
            let was = self.early.iter().position(|x| x.key == *key);
            let i = was.unwrap_or_else(|| {
                self.early.push(EarlyRef { key: key.clone(), said, book, first: now, looks: 0, last: n, card: false, given: false });
                self.early.len() - 1
            });
            let x = &mut self.early[i];
            if x.last + 1 < n {
                (x.first, x.looks) = (now, 0);
            }
            (x.looks, x.last) = (x.looks + 1, n);
            let x = x.clone();
            if x.given {
                continue;
            }
            let (c, v) = (req.chapter.unwrap_or(0), req.verse.unwrap_or(0));
            let instead = || self.early.iter().any(|o| o.given && o.book == book && o.last + 1 == n && !keys.contains(&o.key));
            let twice = x.looks >= 2 && (!end || now - x.first >= 600.0);
            let sure = twice || (!req.probable && (instead() || self.own_words(book as i64, c, v)));
            // (a card at once, unless it is a guess or the number may go on)
            if !sure && (x.card || req.probable || (end && v < 10)) {
                continue;
            }
            let was = (self.context, self.preached, self.guess, self.named, self.recent.get(key).copied());
            let Some(mut card) = self.accept(req, Source::Reference, now, false) else { continue };
            card.lang = Some(if self.hearing.1 { Lang::En } else { Lang::Ar });
            if !sure {
                // (as if it had not been looked at: the next preview says whether it was)
                (self.context, self.preached, self.guess, self.named) = (was.0, was.1, was.2, was.3);
                match was.4 {
                    Some(t) => self.recent.insert(card.key.clone(), t),
                    None => self.recent.shift_remove(&card.key),
                };
            }
            let sure = sure && !card.probable;
            (self.early[i].card, self.early[i].given) = (true, sure);
            out.push(EarlyCard { card, sure, has_card: x.card });
        }
        out
    }

    // ---- the second look (26 Dec 2026: second.rs)
    /// These words are being said (or were, fin: the sentence is finished): what the second look goes by, and the places in them whose
    /// book was not understood («في موضوع 34 عدد 6»). Not for English.
    pub fn look_again(&mut self, text: &str, now: f64, fin: bool) {
        if self.opts.old_rules || self.second.index.is_none() || is_english(text) {
            return;
        }
        let now = self.when(now);
        self.second.hear(text, now);
        let x = self.said(text);
        for p in places_alone(&x.all, &x.refs, text) {
            // (the last word of a preview is often half a word)
            if p.end > x.offset && (fin || p.end < x.all.len()) && (1..=66).any(|b| self.bible.valid(b, Some(p.chapter), Some(p.verse))) {
                self.second.place(p, now);
            }
        }
        self.at_hand_refs = Some(x);
    }
    /// What the second look makes of them, when it is news: a verse, and the verse of a place whose book was not understood.
    /// (Asked once for each time `look_again` was told.)
    pub fn seen_again(&mut self, now: f64) -> (Option<Second>, Option<(Second, PlaceAlone)>) {
        let now = self.when(now);
        let (verse, place) = self.second.see(now);
        (verse.filter(|s| !self.known((s.book, s.chapter, s.verse), now)), place.filter(|p| !self.known((p.0.book, p.0.chapter, p.0.verse), now)))
    }
    /// This verse was found or shown in the last minute and a half, alone or in a passage
    fn known(&self, (book, chapter, verse): (i64, i64, i64), now: f64) -> bool {
        let there = |k: &str| {
            let v = k.strip_prefix(&format!("{book}:{chapter}:"))?;
            let (a, b) = v.split_once('-').unwrap_or((v, v));
            Some((a.parse::<i64>().ok()?..=b.parse::<i64>().ok()?).contains(&verse))
        };
        [&self.recent, &self.guessed].into_iter().flatten().any(|(k, t)| now - t < self.opts.dedup_ms && there(k) == Some(true))
    }
    /// A quote's card that would not go up by itself: does the second look doubt it, so that it is better held back? (partial: from words
    /// still being said)
    pub fn doubts(&self, c: &CardMatch, verse: (i64, i64, i64), partial: bool, now: f64) -> bool {
        let held = Held {
            hits: c.hits,
            coverage: c.coverage,
            fresh: c.fresh.unwrap_or(0),
            block: c.block.unwrap_or(0),
            block_w: c.block.and(c.block_w).unwrap_or(0.0),
            weight: c.weight,
            fuzzy: c.fuzzy,
            live: partial,
            intro: c.intro,
            whole: c.whole,
        };
        !self.opts.old_rules && self.second.doubts(&held, verse, self.when(now))
    }
    /// The card of a quote just found was held back: it is as if the verse had not been found, so more of it can still be
    pub fn forget(&mut self, key: &str) {
        self.recent.shift_remove(key);
        self.quoted = self.quoted_was;
    }
}

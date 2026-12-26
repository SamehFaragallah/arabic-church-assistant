//! Director (engine.js 3314-4175): decides what goes on the screen by itself (auto-show, following a reading, spoken
//! "next verse"). The console (public/app.js) draws the cards and sends the screen to the display; the replay test
//! (test/replay.test.js) runs these same rules over recorded transcripts.
//!   settings             the current settings (a field the console keeps up to date)
//!   now                  the time in ms (an injectable clock: the tests bring their own)
//!   Effect::Card(c, i)   a detection for the operator's list (i.partial: from words still being said)
//!   Effect::Show(r, why) put this verse (or short range) on the screen
//! Everything shown goes through show(), the operator's clicks too, so the rules know what is on the screen.
//! why: 'operator' (a click, the arrows, the plan, the phone …), or the rule that did it:
//!   auto-reference / auto-context / auto-quote / auto-phrase   a detection, shown by itself
//!   auto-quote+          a quote two or three verses on in the chapter being read: shown with the verses skipped
//!   spoken-next / spoken-prev                                  "العدد اللي بعده"
//!   read-along           the reader went on into the next verse
//!   read-on              … and the same sentence ran into the one after it: both are up
//!   end-of-verse         in a reading, the last words of the verse on screen were said: the next one goes up
//!   reading-stopped      … but the reader did not go on, so the screen went back to the verse he ended on
//!   chapter-opening      a chapter was announced, then the opening words of one of its first verses were heard
//!
//! The JS's callbacks (opts.card, opts.show, opts.sighted) are effects here, kept in order until the console takes them
//! (`drain`). None of them called back into the rules (the console's addCard gave the card to noteCard again, which the
//! rules had done already), so taking them after each call changes nothing.

use crate::align::{Seg, Weight, align_pairs, auto_quote_or_phrase, by_itself, eq_for, following, js_max, js_min, js_round, ref_key, seg, stretch};
use crate::types::{Card, CardInfo, CardSource, Effect, Finished, Settings, ShowRef, Shown, Sighted};
use aca_quotes::{AtHand, CardMatch, Detector, Lang, More, QuoteMatch, Second, Told, en_tokens, is_english, soft};
use aca_songs::says_hymn;
use aca_text::util::is_js_space;
use aca_text::{Bible, NavDir, Passage, RefKind, VersePos, detect_nav_detail, find_refs, is_long_ref, lang_runs, qtokens, ref_label, tokenize};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;

/// The clock: the time in ms
pub type Clock = Arc<dyn Fn() -> f64 + Send + Sync>;

fn system_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

/// What the Director is made with besides the Bible and the detector (`opts` of the JS, less the callbacks)
#[derive(Default)]
pub struct DirectorOpts {
    pub settings: Settings,
    /// the English translations on this PC, in a fixed order (opts.english())
    pub english: Vec<Arc<Bible>>,
    /// the clock (Date.now() unless given)
    pub now: Option<Clock>,
}

/// One thing shown lately: { ref, t, why } (read: how much of it was said while it was up, when it went up as
/// read-along and was then left; see _reading)
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShowAt {
    #[serde(rename = "ref")]
    pub r: Shown,
    pub t: f64,
    pub why: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read: Option<f64>,
}
/// { key, t }: what these rules or this console put up lately
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Mine {
    pub key: String,
    pub t: f64,
}
/// { book, chapter, t }: a chapter announced without a verse (armed), or a reading with talk between its verses (noEov)
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ChapterAt {
    pub book: u8,
    pub chapter: i64,
    pub t: f64,
}
/// a long passage being read a verse at a time: { book, chapter, start, end, open }
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PassageRange {
    pub book: u8,
    pub chapter: i64,
    pub start: i64,
    pub end: i64,
    /// a reading "from verse 3" that ends where the reader stops
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
}
/// the verse the operator took off with Back: { book, chapter, verse, t }
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Undone {
    pub book: u8,
    pub chapter: i64,
    pub verse: i64,
    pub t: f64,
}
/// moved on at the end of a verse, the next one not heard yet: { prev, to, t, en, left }
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Eov {
    pub prev: Shown,
    pub to: Shown,
    pub t: f64,
    pub en: bool,
    pub left: i64,
}
/// a finished sentence since the verse went up: { text, skip, en } (skip: how many of its first words came before)
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Said {
    pub text: String,
    pub skip: usize,
    pub en: bool,
}
/// the languages the verse has been read to its end in: { ar, en }
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct ReadIn {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ar: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub en: bool,
}
/// The words said since the verse on screen went up: { key, t, finals, open, head, paid, seq, read, ended }
///   finals  the finished sentences since (skip: how many of a sentence's first words came before the verse went up)
///   open    the same for the sentence being said now
///   head    how many of the verse's words had already been said when it went up
///   paid    the time (ms) the words of finished sentences that came along with it took to say
///   read    the languages the verse has been read to its end in: { ar, en }
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Track {
    pub key: String,
    pub t: f64,
    pub finals: Vec<Said>,
    pub open: usize,
    pub head: i64,
    pub paid: f64,
    pub seq: u64,
    pub read: ReadIn,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<f64>,
}
/// { en, t }: the language of a finished sentence
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct LangAt {
    pub en: bool,
    pub t: f64,
}
/// a sentence in two languages: how many of its runs were already taken as finished { seg, n }
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct RunsDone {
    pub seg: f64,
    pub n: usize,
}
/// the text being worked on: { final, text, en, len }
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InText {
    #[serde(rename = "final")]
    pub fin: bool,
    pub text: String,
    pub en: bool,
    pub len: usize,
}
/// { ref, t }: a verse that went off the screen
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Gone {
    #[serde(rename = "ref")]
    pub r: Shown,
    pub t: f64,
}
/// a quote found in the words still being said: { key, seg, n: previews in a row that had it } (liveDone: n is 0)
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiveQ {
    pub key: String,
    pub seg: Option<f64>,
    pub n: u32,
}
/// these rules moved the screen in the middle of a sentence: its words from there on are the new verse's
/// (the JS's _carry; its `pre` was never set by anything, so it is not here)
#[derive(Debug, Clone, PartialEq)]
struct Carry {
    skip: usize,
    head: i64,
    fin: bool,
    text: String,
    en: bool,
}
/// final()'s o: { hymn } (a hymn was named in the sentence and found)
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FinalOpts {
    pub hymn: bool,
}
/// _card's opts: { noAuto, why } or { live }
#[derive(Debug, Clone, Copy, Default)]
struct CardOpts {
    no_auto: bool,
    why: Option<&'static str>,
    live: bool,
    /// it has its card already, from the words still being said: no second one
    has_card: bool,
}

/// A match as _clear reads it (a card's match, or the detector's quoteLive q)
#[derive(Debug, Clone, Copy)]
struct X {
    hits: i64,
    coverage: f64,
    fresh: Option<i64>,
    block: Option<i64>,
    block_w: Option<f64>,
    intro: bool,
}
struct ClearOf<'a> {
    x: X,
    fuzzy: bool,
    block_c: Option<i64>,
    whole: bool,
    weight: f64,
    more: Option<&'a More>,
    at_hand: Option<AtHand>,
    said: Option<&'a Told>,
}
impl<'a> ClearOf<'a> {
    fn card(m: &'a CardMatch) -> ClearOf<'a> {
        ClearOf {
            x: X { hits: m.hits, coverage: m.coverage, fresh: m.fresh, block: m.block, block_w: m.block_w, intro: m.intro },
            fuzzy: m.fuzzy,
            block_c: m.block_c,
            whole: m.whole,
            weight: m.weight,
            more: m.more.as_ref(),
            at_hand: m.at_hand,
            said: m.said.as_ref(),
        }
    }
    fn quote(q: &'a QuoteMatch) -> ClearOf<'a> {
        ClearOf {
            x: X { hits: q.hits, coverage: q.coverage, fresh: q.fresh, block: q.block, block_w: q.block_w, intro: q.intro == Some(true) },
            fuzzy: q.fuzzy == Some(true),
            block_c: q.block_c,
            whole: q.whole == Some(true),
            weight: q.weight,
            more: q.more.as_ref(),
            at_hand: q.at_hand,
            said: q.said.as_ref(),
        }
    }
}
fn more_x(m: &More) -> X {
    X { hits: m.hits, coverage: m.coverage, fresh: m.fresh, block: m.block, block_w: m.block_w, intro: m.intro == Some(true) }
}
/// `x || 0` of a JS number that may be undefined or NaN
fn or0(x: Option<f64>) -> f64 {
    x.filter(|v| !v.is_nan()).unwrap_or(0.0)
}
fn or0i(x: Option<i64>) -> f64 {
    x.map_or(0.0, |v| v as f64)
}
/// the last n of a list (`.slice(-n)`)
fn tail<T>(v: &[T], n: usize) -> &[T] {
    &v[v.len().saturating_sub(n)..]
}
fn lang_of(en: bool) -> Lang {
    if en { Lang::En } else { Lang::Ar }
}
fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

pub struct Director {
    pub bible: Arc<Bible>,
    pub detector: Detector,
    pub settings: Settings,
    /// the English translations on this PC, in a fixed order (opts.english())
    pub english: Vec<Arc<Bible>>,
    now: Clock,
    /// what the rules asked the console to do since it last looked (see `drain`)
    pub effects: Vec<Effect>,
    /// the verse (or short range) on the screen, or the last one that was
    pub current: Option<Shown>,
    /// 'show' | 'video' | 'lyrics' | 'image' | 'link' | 'message' | 'clear'
    pub screen_type: String,
    /// when a song's words on the screen last moved on, or were heard being sung
    pub song_at: f64,
    /// Hold: cards still come, but nothing changes the screen by itself
    pub hold: bool,
    /// when a verse was last found or shown
    pub last_verse_at: f64,
    /// the newest card with a verse
    pub last_card: Option<Card>,
    /// the last few things shown: { ref, t, why }
    pub shows: Vec<ShowAt>,
    /// what these rules or this console put up lately (their echo from the server is no news)
    pub mine: Vec<Mine>,
    /// when the screen last moved on with the reading
    pub last_follow_at: f64,
    /// a chapter announced without a verse: { book, chapter, t }
    pub armed: Option<ChapterAt>,
    /// a long passage being read a verse at a time: { book, chapter, start, end }
    pub passage: Option<PassageRange>,
    /// the verse the operator took off with Back: { book, chapter, verse, t }
    pub undone: Option<Undone>,
    /// moved on at the end of a verse, the next one not heard yet: { prev, to, t, en }
    pub eov: Option<Eov>,
    /// the words said since the verse on screen went up (see Track)
    pub track: Option<Track>,
    /// the reading is in two languages, a verse at a time: { t }
    pub both: Option<f64>,
    /// a reading with talk between the verses: no moving on at a verse's end in { book, chapter, t }
    pub no_eov: Option<ChapterAt>,
    /// the language of the last finished sentences: { en, t } (an interpreter makes them alternate)
    pub lang_hist: Vec<LangAt>,
    /// a sentence in two languages: how many of its runs were already taken as finished { seg, n }
    pub runs_done: Option<RunsDone>,
    /// counts the texts given to final() / interim()
    pub text_seq: u64,
    /// the text being worked on: { final, text, en, len }
    pub in_text: Option<InText>,
    /// the sentence being said (its newest preview)
    pub cursor_text: String,
    pub cursor_at: f64,
    pub cursor_toks: Option<Vec<String>>,
    pub cursor_en: bool,
    pub cursor_seg: Option<f64>,
    vcache: HashMap<String, Arc<Vec<Vec<String>>>>,
    /// the last verses that went off the screen: { ref, t }
    pub gone: Vec<Gone>,
    /// a quote found in the words still being said: { key, seg, n: previews in a row that had it }
    pub live_q: Option<LiveQ>,
    /// … and the one that was acted on: { key, seg } (once a sentence)
    pub live_done: Option<LiveQ>,
    /// a quote in the words still being said that does not go up by itself: found in how many previews, and the ones of
    /// this sentence that have their card already ({ key, seg })
    live_c: Option<LiveQ>,
    live_cards: Vec<LiveQ>,
    /// the verses that have a card from the second look (key, when): found for certain a moment later, they need no second one
    second_cards: Vec<(String, f64)>,
    /// `card` held a quote's card back: the second look doubts it
    doubted: bool,
    carry: Option<Carry>,
    /// the words given now are a line of the song being sung (the brain says so before it gives them): a verse in them has
    /// its card, and does not go up over the singing
    pub sung: bool,
}

impl Director {
    pub fn new(bible: Arc<Bible>, mut detector: Detector, opts: DirectorOpts) -> Director {
        let now: Clock = opts.now.unwrap_or_else(|| Arc::new(system_ms));
        // a verse quoted again a moment later: these rules decide (see _card)
        detector.opts.again = true;
        // (the detector's "now" where none is given is this clock too)
        let c = now.clone();
        detector.set_clock(move || c());
        Director {
            bible,
            detector,
            settings: opts.settings,
            english: opts.english,
            now,
            effects: Vec::new(),
            current: None,
            screen_type: "clear".into(),
            song_at: 0.0,
            hold: false,
            last_verse_at: -1e15,
            last_card: None,
            shows: Vec::new(),
            mine: Vec::new(),
            last_follow_at: -1e15,
            armed: None,
            passage: None,
            undone: None,
            eov: None,
            track: None,
            both: None,
            no_eov: None,
            lang_hist: Vec::new(),
            runs_done: None,
            text_seq: 0,
            in_text: None,
            cursor_text: String::new(),
            cursor_at: -1e15,
            cursor_toks: None,
            cursor_en: false,
            cursor_seg: None,
            vcache: HashMap::new(),
            gone: Vec::new(),
            live_q: None,
            live_done: None,
            live_c: None,
            live_cards: Vec::new(),
            second_cards: Vec::new(),
            doubted: false,
            carry: None,
            sung: false,
        }
    }
    /// The clock (`opts.now`)
    pub fn set_clock(&mut self, now: Clock) {
        let c = now.clone();
        self.detector.set_clock(move || c());
        self.now = now;
    }
    pub fn now(&self) -> f64 {
        (self.now)()
    }
    /// What the rules asked the console to do since it last looked, in order (cards, screens, quotes sighted).
    pub fn drain(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    // a verse went off the screen (words of it may still arrive: they were said while it was up)
    fn left(&mut self, r: Shown, t: f64) {
        self.gone.push(Gone { r, t });
        if self.gone.len() > 4 {
            self.gone.remove(0);
        }
    }
    fn went_off(&self, c: &Card, t: f64, ms: f64) -> bool {
        let v = c.verse.unwrap_or(0);
        self.gone.iter().any(|g| t - g.t < ms && g.r.book == c.book && g.r.chapter == c.chapter && v >= g.r.verse && v <= g.r.end())
    }
    // `_ref(r, extra)`: a card of these rules' own
    fn make_ref(&self, p: VersePos, source: CardSource, lang: Lang, verse_end: Option<i64>) -> Card {
        let at = Passage { book: p.book, chapter: Some(p.chapter), verse: Some(p.verse), verse_end: None };
        Card {
            id: None,
            key: None,
            source,
            book: p.book,
            chapter: p.chapter,
            verse: Some(p.verse),
            verse_end,
            label: ref_label(&at, false, false),
            label_en: ref_label(&at, true, false),
            text: None,
            time: self.now(),
            probable: false,
            from: false,
            lang: Some(lang),
            joined: false,
            card_only: false,
            phrase: None,
            again: false,
            grown: false,
            match_: None,
            also_in: None,
            undo: None,
            live: false,
        }
    }
    fn card_out(&mut self, c: Card, info: CardInfo) {
        self.effects.push(Effect::Card(c, info));
    }

    // ---- words, in the form they are compared in: Arabic (soft spellings) or English (endings evened out)
    pub fn toks(text: &str, en: bool) -> Vec<String> {
        if en { en_tokens(text) } else { qtokens(text).iter().map(|w| soft(w)).filter(|w| !w.is_empty()).collect() }
    }
    fn weight(&self, en: bool) -> Weight {
        if en {
            return Weight::En;
        }
        match &self.detector.fuzzy_index {
            Some(fi) if fi.ready() => Weight::Idf(fi.clone()),
            _ => Weight::Two,
        }
    }
    fn fuzzy_ready(&self) -> bool {
        self.detector.fuzzy_index.as_ref().is_some_and(|fi| fi.ready())
    }
    // A verse's words. Arabic has one wording; English has one per translation on this PC (opts.english()), in a fixed
    // order, so the same place in two verses' lists is the same translation. A wording that is not there is [].
    fn wordings(&mut self, book: u8, chapter: i64, verse: i64, en: bool) -> Arc<Vec<Vec<String>>> {
        let key = format!("{}{book}:{chapter}:{verse}", if en { 'e' } else { 'a' });
        if let Some(out) = self.vcache.get(&key) {
            return out.clone();
        }
        let out: Vec<Vec<String>> = if !en {
            let t = self.bible.verse(book as i64, chapter, verse).unwrap_or("");
            vec![if t.is_empty() { Vec::new() } else { Director::toks(t, false) }]
        } else {
            self.english
                .iter()
                .map(|b| {
                    let t = b.verse(book as i64, chapter, verse).unwrap_or("");
                    if t.is_empty() { Vec::new() } else { en_tokens(t) }
                })
                .collect()
        };
        let out = Arc::new(out);
        if out.iter().any(|v| !v.is_empty()) {
            if self.vcache.len() > 300 {
                self.vcache.clear();
            }
            self.vcache.insert(key, out.clone());
        }
        out
    }
    // the words said since the verse on screen went up, in one language -> { words, base: how many are of finished sentences }
    fn since(&self, text: Option<&str>, en: bool) -> (Vec<String>, usize) {
        let mut words = Vec::new();
        let Some(k) = &self.track else { return (words, 0) };
        for f in &k.finals {
            if f.en == en {
                words.extend(Director::toks(&f.text, en).into_iter().skip(f.skip));
            }
        }
        let base = words.len();
        if let Some(text) = text
            && is_english(text) == en
        {
            words.extend(Director::toks(text, en).into_iter().skip(k.open));
        }
        (words, base)
    }

    // How much of the verse on screen was said while it was up, 0 to 1 (the words since it went up, lined up with it)
    fn read_share(&mut self) -> Option<f64> {
        let cur = self.current?;
        self.track.as_ref()?;
        let mut best = 0.0;
        for en in [false, true] {
            let text = self.in_text.as_ref().map(|x| x.text.clone());
            let (all, _) = self.since(text.as_deref(), en);
            let words = tail(&all, 80);
            if words.is_empty() {
                continue;
            }
            let (weight, eq) = (self.weight(en), eq_for(en));
            for v in self.wordings(cur.book, cur.chapter, cur.verse, en).iter() {
                if !v.is_empty() {
                    best = js_max(best, seg(&align_pairs(words, v, &weight, eq), 0, v.len(), v, &weight).n as f64 / v.len() as f64);
                }
            }
        }
        Some(best)
    }

    fn note(&mut self, r: Shown, why: &str) {
        let t = self.now();
        self.current = Some(r);
        self.screen_type = "show".into();
        self.last_verse_at = t;
        self.detector.set_context(r.book, r.chapter, t, Some(r.verse), auto_quote_or_phrase(why));
        // what is on the screen needs no card of its own a moment later
        let mut v = r.verse;
        while v <= r.end() {
            self.detector.recent.insert(format!("{}:{}:{v}", r.book, r.chapter), t);
            v += 1;
        }
        self.shows.push(ShowAt { r, t, why: why.to_string(), read: None });
        if self.shows.len() > 8 {
            self.shows.remove(0);
        }
        if following(why) {
            self.last_follow_at = t;
        }
        if why != "end-of-verse" {
            self.eov = None;
        }
        if self.armed.is_some_and(|a| a.book == r.book && a.chapter == r.chapter) {
            self.armed = None;
        }
        // from now on the words said belong to this verse
        let mut k = Track { key: r.key(), t, finals: Vec::new(), open: 0, head: 0, paid: 0.0, seq: 0, read: ReadIn::default(), ended: None };
        let left = |f: &Said| (Director::toks(&f.text, f.en).len() as i64 - f.skip as i64).max(0) as f64;
        if let Some(c) = &self.carry {
            // these rules moved the screen in the middle of a sentence: its words from there on are the new verse's
            k.head = c.head;
            if c.fin {
                let f = Said { text: c.text.clone(), skip: c.skip, en: c.en };
                k.paid += left(&f) * 250.0;
                k.finals.push(f);
                k.seq = self.text_seq;
            } else {
                k.open = c.skip;
            }
        } else if let Some(x) = &self.in_text {
            // found in this very sentence: what it said so far came before
            if x.fin {
                k.seq = self.text_seq;
            } else {
                k.open = x.len;
            }
        } else if !self.cursor_text.is_empty() && t - self.cursor_at < 3000.0 {
            // a click while someone speaks
            k.open = Director::toks(&self.cursor_text, is_english(&self.cursor_text)).len();
        }
        self.track = Some(k);
    }

    /// Put a verse on the screen. -> what went up (None: nothing, as for the verse the operator just took off with Back)
    pub fn show(&mut self, r0: ShowRef, why: Option<&str>) -> Option<Shown> {
        let verse = r0.verse?;
        let mut r = Shown { book: r0.book, chapter: r0.chapter, verse, verse_end: r0.verse_end.filter(|&e| e > verse), lang: None };
        let p = self.passage;
        let why = why.filter(|w| !w.is_empty()).unwrap_or("operator");
        let long = is_long_ref(Some(r.verse), r.verse_end);
        // a long passage ("يوحنا ٤ من ٣ إلى ٣٠") goes up a verse at a time; where it ends is remembered while it is being read
        if long || r0.from {
            self.no_eov = None; // (a passage is announced: a reading from the start again)
        }
        if long {
            self.passage = Some(PassageRange { book: r.book, chapter: r.chapter, start: r.verse, end: r.verse_end.unwrap_or(0), open: false });
            r.verse_end = None;
        } else if r0.from && r.verse_end.is_none() {
            // "هنقرأ من عدد ٣": a reading that starts there and ends where the reader stops
            let end = self.bible.verse_count(r.book as i64, r.chapter);
            self.passage = Some(PassageRange { book: r.book, chapter: r.chapter, start: r.verse, end, open: true });
        } else if r.verse_end.is_some() && !following(why) {
            // a short range that was announced or picked ("يوحنا ٣: ١٤-١٦") ends where it says, whatever was announced before
            self.passage = None;
        } else if p.is_some_and(|p| !(p.book == r.book && p.chapter == r.chapter && r.verse >= p.start && r.verse <= p.end + 1)) {
            self.passage = None;
        }
        r.lang = r0.lang;
        // the operator just took this verse off with Back: these rules don't put it straight back
        if let Some(u) = self.undone
            && by_itself(why)
            && self.now() - u.t < 60000.0
            && u.book == r.book
            && u.chapter == r.chapter
            && u.verse >= r.verse
            && u.verse <= r.end()
        {
            return None;
        }
        if self.screen_type == "show"
            && let Some(cur) = self.current
            && cur.key() != r.key()
        {
            let n = self.shows.len();
            if n > 0 && self.shows[n - 1].why == "read-along" && self.shows[n - 1].r.key() == cur.key() {
                let share = self.read_share(); // (for _reading)
                self.shows[n - 1].read = share;
            }
            let t = self.now();
            self.left(cur, t);
        }
        self.note(r, why);
        self.mine.push(Mine { key: r.key(), t: self.now() });
        if self.mine.len() > 6 {
            self.mine.remove(0);
        }
        self.effects.push(Effect::Show(r, why.to_string()));
        Some(r)
    }
    /// The screen changed, whoever changed it (this console, another one, the phone, a video ending).
    /// back: the operator pressed Back, so this is the screen from before (and what it replaced is not put up again
    /// by these rules for a minute).
    pub fn on_screen(&mut self, kind: &str, r: Option<ShowRef>, back: bool) {
        let t = self.now();
        let was = if self.screen_type == "show" { self.current } else { None };
        self.screen_type = kind.to_string();
        if kind == "lyrics" {
            self.song_at = t;
        }
        if back && let Some(w) = was {
            self.undone = Some(Undone { book: w.book, chapter: w.chapter, verse: w.verse, t });
        }
        if kind != "show" {
            if let Some(w) = was {
                self.left(w, t);
            }
            self.eov = None;
            return;
        }
        self.last_verse_at = t;
        let Some(r) = r else { return };
        let Some(verse) = r.verse else { return };
        let key = ref_key(r.book, r.chapter, verse, r.verse_end);
        let cur_key = self.current.map(|c| c.key()).unwrap_or_default();
        if !back && (key == cur_key || self.mine.iter().any(|m| m.key == key && t - m.t < 15000.0)) {
            return; // our own, coming back
        }
        if let Some(w) = was
            && w.key() != key
        {
            self.left(w, t);
        }
        let shown = Shown { book: r.book, chapter: r.chapter, verse, verse_end: r.verse_end.filter(|&e| e != 0), lang: r.lang };
        self.note(shown, if back { "back" } else { "operator" });
    }
    /// A song's words are on the screen and it is still being sung: its slide moved on, or the console heard its words
    /// (songHeard), in the last 90 seconds. Nothing goes up by itself over it then: a verse sung in a song is not a quote.
    /// A song left up after the singing does not hold the verses back. (29 Nov: on another PC quotes stayed cards.)
    pub fn song_heard(&mut self) {
        self.song_at = self.now();
    }
    fn song_up(&self, t: f64) -> bool {
        self.screen_type == "lyrics" && t - self.song_at < 90000.0
    }
    /// A picture is up, or the viewer's QR code: nothing goes up by itself over it (13 Dec 2026, the user: «If user has an
    /// image selected, don't automatically show new cards on screen because this removes the image»). Cards still come.
    fn picture_up(&self) -> bool {
        self.screen_type == "image" || self.screen_type == "link"
    }
    /// a card was added to the operator's list (found by the detector, or made by a search or the phone)
    pub fn note_card(&mut self, c: &Card) {
        // (`c.verse != null || c.chapter != null`: a card here always has its chapter)
        self.last_verse_at = self.now();
        if c.verse.is_some() {
            self.last_card = Some(c.clone());
        }
    }

    /// a finished sentence -> { found: the detector's cards, followed: the screen moved on with the reading }
    /// late: it was heard a while ago (the speech model was loading meanwhile): cards for it, but nothing on the screen
    /// seg: the engine's number for the sentence (its previews carry the same one)
    /// o.hymn: a hymn was named in it and found (the console's song lists): its verse-like words are the hymn's name, not a
    ///   quote («ترنيمة باركي يا نفسي الرب»), so they make no verse card
    pub fn final_(&mut self, text: &str, late: bool, seg: Option<f64>, o: Option<FinalOpts>) -> Finished {
        let runs = lang_runs(js_trim(text));
        let rd = self.runs_done.filter(|r| seg.is_some_and(|s| r.seg == s));
        self.runs_done = None;
        if runs.len() < 2 && rd.is_none() {
            return self.final1(text, late, seg, o);
        }
        // two languages in one sentence: each run in turn (not the ones already taken while it was being said)
        let mut out = Finished::default();
        let from = match rd {
            Some(rd) => (rd.n as i64).min(runs.len() as i64 - 1),
            None => 0,
        };
        // (from -1: no runs at all, and the JS's one call with nothing in it does nothing)
        for i in from.max(0)..runs.len() as i64 {
            let r = self.final1(&runs[i as usize], late, seg.map(|s| s + (i + 1) as f64 / 64.0), o);
            out.found.extend(r.found);
            out.followed = out.followed || r.followed;
            out.quoted = out.quoted || r.quoted;
        }
        out
    }
    /// words still being said
    pub fn interim(&mut self, text: &str, seg: Option<f64>) {
        let runs = lang_runs(js_trim(text));
        let rd = self.runs_done.filter(|r| seg.is_some_and(|s| r.seg == s));
        if rd.is_none() {
            self.runs_done = None;
        }
        if runs.len() < 2 && rd.is_none() {
            return self.interim1(text, seg);
        }
        let Some(sg) = seg else {
            // (no sentence numbers: the last run only, until the sentence is finished)
            let last = runs.last().cloned().unwrap_or_default();
            return self.interim1(&last, seg);
        };
        let n = rd.map_or(0, |r| r.n);
        let last = n.max(runs.len().saturating_sub(1));
        // the other language has begun: these runs are finished
        for i in n..runs.len().saturating_sub(1) {
            self.final1(&runs[i], false, Some(sg + (i + 1) as f64 / 64.0), None);
        }
        self.runs_done = Some(RunsDone { seg: sg, n: last });
        let text = runs.last().cloned().unwrap_or_default();
        self.interim1(&text, Some(sg + (last + 1) as f64 / 64.0));
    }
    // Is this sentence the verse on the screen (or the one before or after it) being read? Then its words are the Bible's,
    // even when no card came of them, and they make no song card (1 Dec 2026: Psalm 23 read aloud made two, «الرب راعي»).
    fn reads_screen(&mut self, text: &str) -> bool {
        let Some(cur) = self.current else { return false };
        if self.screen_type != "show" {
            return false;
        }
        let en = is_english(text);
        let words = Director::toks(text, en);
        if words.len() < 3 {
            return false;
        }
        let (weight, eq) = (self.weight(en), eq_for(en));
        let mut v = (cur.verse - 1).max(1);
        while v <= cur.end() + 1 {
            for vv in self.wordings(cur.book, cur.chapter, v, en).iter() {
                if vv.len() < 3 {
                    continue;
                }
                let m = seg(&align_pairs(&words, vv, &weight, eq), 0, vv.len(), vv, &weight);
                if m.n >= 3 && m.n as f64 >= words.len() as f64 * 0.5 {
                    return true;
                }
            }
            v += 1;
        }
        false
    }
    fn final1(&mut self, text: &str, late: bool, seg: Option<f64>, o: Option<FinalOpts>) -> Finished {
        let text = js_trim(text).to_string();
        if text.is_empty() {
            return Finished::default();
        }
        let t = self.now();
        let hymn = o.is_some_and(|o| o.hymn);
        // (a hymn's name that is a verse's words too, «ترنيمة باركي يا نفسي الرب»: its card comes beside the hymn's, and it does
        //  not go up by itself. 23 Dec 2026, the user: "Allow it to find both a song card and the verse card". The old rules
        //  made no verse card then.)
        let old = self.detector.opts.old_rules;
        let not_hymn = |c: &aca_quotes::Card| !(old && hymn && c.source == aca_quotes::Source::Quote);
        if late {
            let found: Vec<Card> = self.detector.process_final(&text, t).into_iter().filter(not_hymn).map(Card::from).collect();
            for c in &found {
                self.card(c, Some(CardOpts { no_auto: true, why: Some("it was heard while the speech model was loading"), ..CardOpts::default() }), false);
            }
            self.detector.second.finished(&text, t);
            return Finished { found, followed: false, quoted: false };
        }
        let en = is_english(&text);
        let len = Director::toks(&text, en).len();
        self.text_seq += 1;
        if let (Some(s), Some(cs)) = (seg, self.cursor_seg)
            && s > cs
        {
            self.new_sentence(&text, en, seg, true); // (the sentence before this one was never finished)
        }
        self.cursor_text.clear();
        self.cursor_toks = None;
        self.cursor_seg = None;
        self.screen_context(t);
        self.detector.look_again(&text, t, true);
        self.in_text = Some(InText { fin: true, text: text.clone(), en, len });
        self.arm(&text, true);
        self.opening(&text);
        self.stopped(&text, true);
        let followed = self.read_along(&text, true);
        let mut found = Vec::new();
        for c in self.detector.process_final(&text, t) {
            if !not_hymn(&c) {
                continue;
            }
            let c = Card::from(c);
            let named = hymn && c.source == CardSource::Quote;
            let key = match c.source {
                CardSource::Quote => format!("{}:{}:{}", c.book, c.chapter, c.verse.unwrap_or(0)),
                CardSource::Reference | CardSource::Context => c.key.clone().unwrap_or_default(),
                _ => String::new(),
            };
            let has_card = !key.is_empty() && (self.live_carded(&key, seg) || self.second_carded(&key));
            let no = followed || named;
            let o = (no || has_card).then_some(CardOpts {
                no_auto: no,
                why: no.then_some(if followed { "the reading was being followed" } else { "it is the name of a hymn" }),
                live: false,
                has_card,
            });
            self.doubted = false;
            if self.card(&c, o, false) {
                found.push(c);
            } else if self.doubted {
                self.detector.forget(&key);
            } else if !old && c.source == CardSource::Quote && c.also_in.is_some() {
                // (nothing came of it: the words are the verse's on the screen, or it is up. What is said next does not go on
                //  from it)
                self.detector.drop_piece(lang_of(en));
            }
        }
        // (a card made while it was being said, of a verse the finished words were not taken for: no second one a sentence later)
        for x in std::mem::take(&mut self.live_cards) {
            self.detector.has_card(&x.key, t);
        }
        if followed
            && let Some(cur) = self.current
            && cur.verse_end.is_none_or(|e| e == 0)
            && self.screen_type == "show"
        {
            // the same sentence was also found as a quote of the verse after it: the reader ran on, so both stay up
            let n = cur.verse + 1;
            if found.iter().any(|c| c.source == CardSource::Quote && !c.probable && c.book == cur.book && c.chapter == cur.chapter && c.verse == Some(n)) {
                self.show(ShowRef { book: cur.book, chapter: cur.chapter, verse: Some(cur.verse), verse_end: Some(n), lang: cur.lang, from: false }, Some("read-on"));
            }
        }
        let referred = found.iter().any(|c| c.source == CardSource::Reference) || (!old && self.detector.said_early);
        let nav = if referred || followed { None } else { detect_nav_detail(&text) };
        if let Some(nav) = nav {
            // («الابن الوحيد الذي هو في حضن الآب. طب والآية اللي قبليها …»: the one before the verse just quoted, not before
            //  the one that was up. 19 Dec 2026: Acts 3:5 went up for John 1:17)
            let quoted = found.iter().rev().find(|c| !old && c.source == CardSource::Quote && !c.probable).cloned();
            self.nav(nav.dir, en, nav.bare, quoted);
        }
        if !en {
            self.second_look(false, followed);
        }
        self.detector.second.finished(&text, t);
        self.in_text = None;
        // the sentence is finished: what it said since the verse went up is kept (for where the reader is in the verse)
        let seq = self.text_seq;
        if let Some(k) = self.track.as_mut() {
            if k.seq != seq {
                k.finals.push(Said { text: text.clone(), skip: k.open, en });
                if k.finals.len() > 10 {
                    k.finals.remove(0);
                }
            }
            k.open = 0;
        }
        if len >= 2 {
            self.lang_hist.push(LangAt { en, t });
            if self.lang_hist.len() > 12 {
                self.lang_hist.remove(0);
            }
        }
        let quoted = self.detector.quoted_seen || followed || self.reads_screen(&text);
        Finished { found, followed, quoted }
    }
    // «عدد ٩» with nothing else said means the chapter on the screen, however long it has been up (the detector forgets a
    // reference after four minutes; a verse still on the screen is not forgotten).
    fn screen_context(&mut self, t: f64) {
        let cur = if self.screen_type == "show" { self.current } else { None };
        let c = self.detector.context;
        let quote = self.shows.last().is_some_and(|l| auto_quote_or_phrase(&l.why));
        if let Some(cur) = cur
            && !c.is_some_and(|c| t - c.time < self.detector.opts.context_ms)
        {
            self.detector.set_context(cur.book, cur.chapter, t, Some(cur.verse), quote);
        }
    }
    // Is the service in two languages, sentence by sentence (an interpreter)? The last few sentences keep changing language.
    fn interp(&self) -> bool {
        let t = self.now();
        let h: Vec<&LangAt> = self.lang_hist.iter().filter(|x| t - x.t < 150000.0).collect();
        let h = tail(&h, 8);
        let mut n = 0;
        for i in 1..h.len() {
            if h[i].en != h[i - 1].en {
                n += 1;
            }
        }
        n >= 3
    }
    // Are verses being given in two languages: read in both, or read in one and interpreted into the other?
    fn both_now(&self) -> bool {
        self.both.is_some_and(|b| self.now() - b < 120000.0) || self.interp()
    }
    // The sentence being said changed without the one before it being finished (the engine drops a sentence it takes
    // for noise): the words before are done with. seg: the engine's number for the sentence, when it gives one;
    // otherwise a preview that starts over, much shorter and with another first word, is a new sentence.
    fn new_sentence(&mut self, text: &str, en: bool, seg: Option<f64>, fin: bool) {
        let Some(prev) = &self.cursor_toks else { return };
        if self.cursor_text.is_empty() {
            return;
        }
        let fresh = if let (Some(s), Some(cs)) = (seg, self.cursor_seg) {
            s != cs
        } else if fin {
            false
        } else {
            let toks = Director::toks(text, en);
            prev.len() >= 4 && toks.len() as f64 <= prev.len() as f64 / 2.0 && toks.first() != prev.first()
        };
        if !fresh {
            return;
        }
        let (ct, ce) = (self.cursor_text.clone(), self.cursor_en);
        let Some(k) = self.track.as_mut() else { return };
        k.finals.push(Said { text: ct, skip: k.open, en: ce });
        if k.finals.len() > 10 {
            k.finals.remove(0);
        }
        k.open = 0;
    }
    fn interim1(&mut self, text: &str, seg: Option<f64>) {
        if text.is_empty() {
            return;
        }
        let en = is_english(text);
        self.text_seq += 1;
        self.new_sentence(text, en, seg, false);
        self.cursor_text = text.to_string();
        self.cursor_at = self.now();
        let toks = Director::toks(text, en);
        let len = toks.len();
        self.cursor_toks = Some(toks);
        self.cursor_en = en;
        self.cursor_seg = seg;
        let t = self.now();
        self.screen_context(t);
        self.detector.look_again(text, t, false);
        self.in_text = Some(InText { fin: false, text: text.to_string(), en, len });
        self.arm(text, false);
        if !self.opening(text) {
            self.stopped(text, false);
            let followed = self.read_along(text, false);
            let t = self.now();
            if self.detector.opts.old_rules {
                for c in self.detector.process_interim(text, t) {
                    self.card(&Card::from(c), None, true);
                }
            } else {
                self.references_live(text, seg, t);
            }
            if !followed && !says_hymn(text) {
                self.quote_live(text, seg);
            }
            if !en {
                self.second_look(true, followed);
            }
        }
        self.in_text = None;
    }
    // A reference goes up while its sentence is still being said, as soon as it is certain, and has its card before that
    // (Detector::references_live). It has one card: the finished sentence makes no second one.
    fn references_live(&mut self, text: &str, seg: Option<f64>, t: f64) {
        for x in self.detector.references_live(text, seg, t) {
            let mut c = Card::from(x.card);
            c.live = !x.sure;
            let has_card = x.has_card || c.key.as_deref().is_some_and(|k| self.second_carded(k));
            let o = if x.sure {
                CardOpts { has_card, ..CardOpts::default() }
            } else {
                CardOpts { no_auto: true, why: Some("it is still being said"), has_card, ..CardOpts::default() }
            };
            if self.card(&c, Some(o), true) && !x.sure {
                self.live_cards.push(LiveQ { key: c.key.clone().unwrap_or_default(), seg, n: 0 });
            }
        }
    }
    // A clear quote goes up while it is still being said, not when the sentence ends (Settings → Detection: quoteLive).
    // Words still being said can change, so the verse has to be found in two previews of the sentence, one after the other.
    // A quote that does not go up by itself (not clear enough, or Clear quotes off, or Hold on …) has its card as early.
    // (24 Dec 2026, the user: "Find the verse while the voice model is still not finished with the full sentence because
    // some sentences are very long so it takes 20 seconds until it shows": the laptop had Clear quotes off, and a card then
    // came only with the finished sentence, up to 15 s long.) Not while a song is sung or played: its words are like many
    // verses', and those cards wait for the finished line as before.
    fn quote_live(&mut self, text: &str, seg: Option<f64>) {
        let t = self.now();
        let (was, was_c) = (self.live_q.take(), self.live_c.take());
        let (s, old) = (&self.settings, self.detector.opts.old_rules);
        let may = !s.is_false("quoteLive") && s.truthy("autoShowQuotes") && !self.hold && !self.picture_up();
        if self.screen_type == "video" || self.song_up(t) || self.sung || (old && !may) {
            return;
        }
        let Some(f) = self.detector.quote_live(text, t) else { return };
        let q = &f.q;
        let key = format!("{}:{}:{}", q.book, q.chapter, q.verse);
        let clear = self.clear(Some(ClearOf::quote(q)), q.also_in.is_empty(), f.lang == Lang::En);
        let up = may && clear && !self.settings.card_only(&key);
        if old && !up {
            return;
        }
        // (words that other verses have too: the one after them may say which. «قد سمعتم أنه قيل للقدماء لا …», Matthew 5:21 or 27)
        if q.ties.unwrap_or(0) > 0 && q.said.as_ref().is_some_and(|t| t.open) {
            return;
        }
        let cur = if self.screen_type == "show" { self.current } else { None };
        if let Some(cur) = cur
            && cur.book as i64 == q.book
            && cur.chapter == q.chapter
            && q.verse >= cur.verse
            && q.verse <= cur.end()
        {
            return; // it is up
        }
        if self.live_done.as_ref().is_some_and(|d| d.key == key && d.seg == seg) {
            return; // acted on in this sentence already (the operator may have taken it off)
        }
        let count = |w: &Option<LiveQ>| w.as_ref().filter(|w| w.key == key && w.seg == seg).map_or(1, |w| w.n + 1);
        if !up {
            let n = count(&was_c);
            self.live_c = Some(LiveQ { key: key.clone(), seg, n });
            if self.live_carded(&key, seg) || self.second_carded(&key) || n < if clear { 1 } else { 2 } {
                return;
            }
            let Some(taken) = self.detector.take(&f, t) else { return };
            let mut c = Card::from(taken.clone());
            c.live = true;
            if self.card(&c, Some(CardOpts { no_auto: true, why: Some("it is still being said"), ..CardOpts::default() }), true) {
                self.live_cards.push(LiveQ { key, seg, n: 0 });
            }
            // (only its card came early: the finished sentence is looked at as if there had been none)
            self.detector.untake(&taken);
            return;
        }
        let n = count(&was);
        self.live_q = Some(LiveQ { key: key.clone(), seg, n });
        if n == 1 {
            // (its text can be got ready)
            self.effects.push(Effect::Sighted(Sighted { book: q.book, chapter: q.chapter, verse: q.verse, lang: f.lang }));
        }
        if n < 2 {
            return;
        }
        let Some(taken) = self.detector.take(&f, t) else { return };
        let mut c = Card::from(taken.clone());
        c.live = true;
        // on the screen now, or nothing: when these rules do not want it yet (its words fit what is on the screen as well,
        // or it only just left the screen) it is given back, and the finished sentence decides as it always did
        let has_card = self.live_carded(&key, seg) || self.second_carded(&key);
        if !self.card(&c, Some(CardOpts { live: true, has_card, ..CardOpts::default() }), true) {
            self.detector.untake(&taken);
        } else {
            self.live_done = Some(LiveQ { key, seg, n: 0 });
        }
    }
    // A second look at the words, after the rules above (26 Dec 2026, aca-quotes' second.rs): the verse that shares the most of them, in
    // whatever order, when that is sure enough and nothing was found of it in the last minute and a half. And a place whose book was not
    // understood («في موضوع 34 عدد 6»), when the words around it say whose it is. A card to check, never on the screen by itself. Not
    // while a song is sung or played (its words are like many verses'), nor of the chapter being read: the reader's place decides there.
    fn second_look(&mut self, partial: bool, followed: bool) {
        let t = self.now();
        if self.detector.opts.old_rules || followed || self.screen_type == "video" || self.song_up(t) || self.sung {
            return;
        }
        let (verse, place) = self.detector.seen_again(t);
        let up = if self.screen_type == "show" { self.current } else { None };
        let reading = up.is_some() && self.reading();
        let news = |s: &Second| {
            up.is_none_or(|u| (u.book as i64, u.chapter) != (s.book, s.chapter) || !(reading || (u.verse..=u.end()).contains(&s.verse)))
        };
        let place = place.filter(|p| news(&p.0));
        let mut cards = Vec::new();
        if let Some((s, p)) = &place {
            cards.push((*s, CardSource::Context, p.verse_end));
        }
        if let Some(s) = verse.filter(|s| news(s) && place.is_none_or(|p| (p.0.book, p.0.chapter, p.0.verse) != (s.book, s.chapter, s.verse))) {
            cards.push((s, CardSource::Quote, None));
        }
        for (s, source, end) in cards {
            let key = format!("{}:{}:{}", s.book, s.chapter, s.verse);
            if self.second_carded(&key) || !self.detector.opts.quotes && source == CardSource::Quote {
                continue;
            }
            let end = end.filter(|&e| self.bible.valid(s.book, Some(s.chapter), Some(e)));
            let mut c = self.make_ref(VersePos { book: s.book as u8, chapter: s.chapter, verse: s.verse }, source, Lang::Ar, end);
            c.key = Some(key.clone());
            c.text = self.bible.verse(s.book, s.chapter, s.verse).map(str::to_string);
            c.live = partial;
            let quote = source == CardSource::Quote;
            c.probable = !quote;
            c.match_ = quote.then(|| CardMatch {
                hits: s.shared,
                coverage: s.coverage,
                fuzzy: true,
                fresh: None,
                weight: s.weight,
                block: Some(s.run),
                block_w: None,
                block_c: None,
                whole: false,
                intro: false,
                more: None,
                at_hand: None,
                said: None,
                second: true,
            });
            self.second_cards.retain(|x| t - x.1 < 90000.0);
            self.second_cards.push((key, t));
            self.card_out(c, CardInfo { partial, auto: false, held: quote.then(|| "not enough of its words were heard clearly".to_string()) });
        }
    }
    /// The second look gave this verse its card in the last minute and a half.
    fn second_carded(&self, key: &str) -> bool {
        let t = self.now();
        self.second_cards.iter().any(|x| x.0 == key && t - x.1 < 90000.0)
    }
    /// This sentence's words made a card of that verse already, while they were being said.
    fn live_carded(&self, key: &str, seg: Option<f64>) -> bool {
        self.live_cards.iter().any(|x| x.key == key && x.seg == seg)
    }
    /// Called about once a second by the console. The screen moved on at the end of a verse and then nothing was said:
    /// the reading has stopped, so back to the verse it ended on. After 8 seconds of silence; inside a passage that was
    /// announced with its end ("من ١٤ إلى ٢٠") the next verse is surely coming, so there a pause may last 20 seconds.
    pub fn tick(&mut self) {
        let Some(e) = self.eov else { return };
        if self.hold {
            return;
        }
        let cur = match self.current {
            Some(c) if self.screen_type == "show" && c.key() == e.to.key() => c,
            _ => {
                self.eov = None;
                return;
            }
        };
        let t = self.now();
        let announced = self.passage.is_some_and(|p| !p.open && p.book == cur.book && p.chapter == cur.chapter && cur.verse >= p.start && cur.verse <= p.end);
        if t - e.t > (if announced { 20000.0 } else { 8000.0 }) && t - self.cursor_at > 3000.0 {
            self.eov = None;
            self.show((&e.prev).into(), Some("reading-stopped"));
            self.no_eov = Some(ChapterAt { book: e.prev.book, chapter: e.prev.chapter, t });
            if self.passage.is_some_and(|p| p.open) {
                self.passage = None;
            }
        }
    }

    // a detection: give it to the operator's list, and decide whether it goes on the screen by itself
    // -> false: nothing came of it (the JS's `return false`)
    fn card(&mut self, c: &Card, opts: Option<CardOpts>, partial: bool) -> bool {
        let t = self.now();
        let m = c.match_.as_ref();
        let cur = if self.screen_type == "show" { self.current } else { None };
        // the words fit the verse on the screen just as well: the reader is in it, not quoting another one
        // (the end of John 3:16 is, word for word, John 3:15)
        if c.source == CardSource::Quote
            && let Some(cu) = cur
            && self.fits(c, cu, true)
        {
            return false;
        }
        // a reference to what is on the screen already: nothing to do
        if matches!(c.source, CardSource::Reference | CardSource::Context)
            && let (Some(cu), Some(v)) = (cur, c.verse)
            && cu.book == c.book
            && cu.chapter == c.chapter
            && cu.verse == v
            && cu.end() == c.verse_end.filter(|&e| e != 0).unwrap_or(v)
        {
            return false;
        }
        // Quotes go up by themselves only when clear and certain:
        //   word for word: six words or more in a row (four 3-word sequences), or five («الرب راعي فلا يعوزني شيء») when
        //     hardly another verse has those sequences and no other verse reads the same;
        //   with words heard differently: six words of the verse, or five that are nearly all of a short verse
        //     («في البدء خلق الله السماء والأرض»), nearly all of them said just now, and no other verse fits as well;
        //     or five said in one stretch in the verse's order («الله العالم حتى … ابنه الوحيد»), see _clear.
        let also = c.also_in.as_ref().is_some_and(|a| !a.is_empty());
        let strong = self.clear(m.map(ClearOf::card), !also, c.lang == Some(Lang::En));
        let s = &self.settings;
        let wanted = match c.source {
            CardSource::Reference | CardSource::Context | CardSource::Next | CardSource::Prev => s.truthy("autoShow"),
            CardSource::Quote => s.truthy("autoShowQuotes"),
            CardSource::Phrase => s.truthy("autoShowQuotes") && !c.card_only,
            CardSource::Read => false,
        };
        let key = format!("{}:{}:{}", c.book, c.chapter, c.verse.map_or_else(|| "null".to_string(), |v| v.to_string()));
        let card_only = s.card_only(&key);
        // held: why a card that the settings would put up stays a card (said on the card and in the log); and a clear quote
        // or a reference while its switch is off says so (29 Nov: the laptop's quotes stayed cards, the switch off then)
        let mut held: Option<&str> = if c.verse.is_none() || c.probable {
            None
        } else if !wanted {
            if c.source == CardSource::Quote && strong && !card_only {
                Some("Clear quotes is off (the Automatic menu)")
            } else if c.source == CardSource::Reference && !s.truthy("autoShow") {
                Some("References is off (the Automatic menu)")
            } else {
                None
            }
        } else if c.source == CardSource::Quote && card_only {
            Some("it is set to Card only")
        } else if c.source == CardSource::Quote && !strong {
            Some(if also { "other verses have the same words" } else { "not enough of its words were heard clearly" })
        } else if c.source == CardSource::Quote && c.joined {
            Some("it was heard in short pieces")
        } else if self.hold {
            Some("Hold is on")
        } else if self.screen_type == "video" {
            Some("a video is on the screen")
        } else if self.picture_up() {
            Some("a picture is on the screen")
        } else if self.song_up(t) {
            Some("a song's words are on the screen")
        } else if c.source == CardSource::Quote && self.sung {
            Some("it is being sung")
        } else if let Some(o) = opts.filter(|o| o.no_auto) {
            Some(o.why.unwrap_or("not now"))
        } else {
            None
        };
        // (a place not heard clearly never goes up by itself: its card says so already)
        let mut auto = wanted && c.verse.is_some() && !c.probable && held.is_none();
        let here = cur.is_some_and(|cu| cu.book == c.book && cu.chapter == c.chapter);
        // While a reading is being followed (see _reading; the screen moved on with the reader in the last 15 seconds) a
        // quote of a verse somewhere else has to be plain to pull the screen away: six words in a row, word for word. Less
        // makes a card. (18 Nov: John 3:24 read in a wording this PC does not have, "This was before John was put in
        // prison", put Mark 1:14 up in the middle of the reading.)
        if auto
            && c.source == CardSource::Quote
            && cur.is_some()
            && !here
            && t - self.last_follow_at < 15000.0
            && !m.is_some_and(|m| !m.fuzzy && m.hits >= 4)
            && self.reading()
        {
            auto = false;
            held = Some("a reading is being followed");
        }
        let cv = c.verse.unwrap_or(0);
        // A set prayer whose passage is on the screen already, further on: the people are there, so the screen stays.
        // (28 Nov: the Lord's Prayer was followed to Matthew 6:11-12 by its words, then the finished sentence was known
        //  as the prayer and the screen went back to 6:9 while they were saying 6:13.)
        if auto
            && c.source == CardSource::Phrase
            && here
            && let Some(ce) = c.verse_end.filter(|&e| e != 0)
            && let Some(cu) = cur
            && cu.end() > cv
            && cu.verse <= ce
        {
            auto = false;
        }
        // A verse that was found or on the screen a moment ago is quoted again. Nothing new while it is still up, in the
        // chapter being read (the reader's place decides there), or within 15 seconds of its leaving the screen (those
        // are its last words arriving, or the operator took it off while it was being said). Otherwise it is being said
        // again, and a clear quote brings it back; an unclear one adds nothing to the list, which has its card already.
        // (grown: the rest of a verse whose first words only made a card. It has been said in full now, so it goes up as any
        //  clear quote does, with no second card; nothing when it is on the screen already.)
        let on_it = here && cur.is_some_and(|cu| cv >= cu.verse && cv <= cu.end());
        // (it only had a card, "not enough of its words", and now it is clear: it goes up as any clear quote does, with no
        //  second card. John 1:16, 19 Dec 2026: «ومن ملئه نحن.» «جميعا أخذنا ونعم فوق …»)
        let only_card = c.again && !self.detector.opts.old_rules && !self.shows.iter().any(|s| t - s.t < 90000.0 && s.r.book == c.book && s.r.chapter == c.chapter && cv >= s.r.verse && cv <= s.r.end());
        let grown = c.grown || only_card;
        if c.again && (!auto || (if grown { on_it } else { here }) || self.went_off(c, t, 15000.0)) {
            return false;
        }
        // in a reading, late words of a verse just read are not a new quote: a card, but the screen is not pulled back
        let late = auto
            && c.source == CardSource::Quote
            && here
            && cur.is_some_and(|cu| cv < cu.verse && cu.verse - cv <= 2)
            && t - self.last_follow_at < 20000.0;
        if opts.is_some_and(|o| o.live) && (!auto || late) {
            return false; // (from words still being said: on the screen, or nothing yet)
        }
        // (a quote not clear enough to go up, of which the second look thinks little: talk that shares a few words with a verse, most
        //  likely. No card; the words said next may still make one. 26 Dec 2026: 10 wrong cards an hour at church, 5 with this)
        if c.source == CardSource::Quote
            && !strong
            && !grown
            && !opts.is_some_and(|o| o.has_card)
            && c.lang != Some(Lang::En)
            && m.is_some_and(|m| self.detector.doubts(m, (c.book as i64, c.chapter, cv), partial, t))
        {
            self.doubted = true;
            return false;
        }
        self.note_card(c);
        if late {
            auto = false;
            held = Some("the reading is past it already");
        }
        let end = if here { cur.map(|cu| cu.end()) } else { None };
        let last_t = self.shows.last().map(|l| l.t);
        // a quote of another verse of the chapter on screen, in words that also begin the verse after the one on screen
        // ("So I prophesied as I was commanded" is Ezekiel 37:7, and the start of 37:10): the reader is going on, not back
        if let (Some(cu), Some(end)) = (cur, end)
            && auto
            && c.source == CardSource::Quote
            && c.verse_end.is_none_or(|e| e == 0)
            && cv < cu.verse
        {
            let after = VersePos { book: cu.book, chapter: cu.chapter, verse: end + 1 };
            if self.opens(after, 30) {
                let n = self.make_ref(after, CardSource::Read, cu.lang.or(c.lang).unwrap_or(Lang::Ar), None);
                self.note_card(&n);
                self.card_out(n.clone(), CardInfo { partial, auto: true, held: None });
                self.show((&n).into(), Some("read-along"));
                return true;
            }
        }
        if !grown && !opts.is_some_and(|o| o.has_card) {
            self.card_out(c.clone(), CardInfo { partial, auto, held: if auto { None } else { held.map(str::to_string) } });
        }
        if !auto {
            return true;
        }
        // The words have gone on into the verse after it already: that one goes up with it, and what was skipped stays off.
        // (28 Nov, the Lord's Prayer said together: 6:12 was known at «للمذنبين إلينا» while «ولا تدخلنا في تجربة لكن» was
        //  being said; 6:11-12 went up, and 6:13's opening was gone before the screen could follow it.)
        let nx = if c.source == CardSource::Quote && c.verse_end.is_none_or(|e| e == 0) { self.bible.next(c.book, c.chapter, cv) } else { None };
        if let Some(nx) = nx
            && nx.book == c.book
            && nx.chapter == c.chapter
            // (what was said after it, not its own words: Psalm 103:22 begins as 103:21 does)
            && self.opens(nx, m.and_then(|m| m.said.as_ref()).map_or(30, |t| t.after))
        {
            self.show(ShowRef { book: c.book, chapter: c.chapter, verse: Some(cv), verse_end: Some(nx.verse), lang: c.lang, from: false }, Some("read-on"));
            return true;
        }
        // a quote two or three verses further on in the chapter being read: the reader got there, so what was skipped goes up too
        if let Some(end) = end
            && c.source == CardSource::Quote
            && c.verse_end.is_none_or(|e| e == 0)
            && cv > end + 1
            && cv <= end + 3
            && last_t.is_some_and(|lt| t - lt < 60000.0)
        {
            self.show(ShowRef { book: c.book, chapter: c.chapter, verse: Some(end + 1), verse_end: Some(cv), lang: c.lang, from: false }, Some("auto-quote+"));
        } else {
            // (a long passage goes up a verse at a time: show() sees to that)
            let why = format!("auto-{}", c.source.as_str());
            self.show(c.into(), Some(&why));
        }
        true
    }
    // Is a quote clear enough to go up by itself, as exact as the user wants it (Settings -> How exact a quote must be; the
    // same slider in the Automatic menu; 23 Dec 2026: "Add an exact match slider for how close the verse needs to be
    // before it goes up automatically on the screen")? In the middle, as it always was. Looser: four of its words as they
    // are written, then three, or two that are half of it. More exact: half of the verse said too; at the exact end every
    // word of it (nine in ten: some are heard wrong; of a verse of more than twenty words, twenty, the most that are looked
    // at together). (How many right and wrong at each: NOTES.md.)
    fn clear(&self, m: Option<ClearOf>, one: bool, en: bool) -> bool {
        let Some(m) = m else { return false };
        // (a saying that stands in two places or more, half of it said: Detector.either)
        let one = one || m.said.is_some_and(|t| t.either);
        // (three words are enough to know the verse when they begin it (Detector.begun), or in a row in the chapter just named,
        //  or on the screen (quote_in). Not on the screen while a reading is followed: the reader's place decides there)
        let here = one && m.at_hand.is_some_and(|h| h != AtHand::Open || !self.reading());
        let x = m.x;
        let share = |s: f64| m.said.is_none_or(|t| t.n as f64 >= s * t.len.min(20) as f64);
        // (its words that were said word for word, two or more in a row, in whatever order the pieces came: Told.pieces)
        let exactly = |n: i64, w: f64| m.said.is_some_and(|t| t.pieces >= n && t.pieces_w >= w);
        let much = |half: f64| x.intro || x.coverage >= half;
        // (Arabic, 23 Dec 2026, from what was quoted in seven services and what only happened to be like a verse: four such
        //  words that weigh 18 were a quote every time, or four in one stretch that weigh 15 when it was brought in as one, or
        //  is half of the verse; and five of a verse brought in as a quote, that weigh 26, wherever they stand in it)
        let quoted = one && !en && m.said.is_some() && (exactly(4, 18.0) || (much(0.5) && or0i(x.block) >= 4.0 && exactly(4, 15.0)) || (x.intro && x.hits >= 5 && m.weight >= 26.0));
        // (… and with not even three of them, of a verse most of which was not said, and nothing to say it is a quote, six
        //  words «heard differently» were talk: «في بطن أمه تسع شهور قبل أن يأتي ويولد» put Deuteronomy 21:13 up)
        let talk = !en && m.fuzzy && m.said.is_some() && !much(0.4) && !exactly(3, 12.5);
        let sure = here || quoted || (Director::plain(&m, one, en) && !talk);
        // (English: that many words in a row, three of them real ones)
        let in_a_row = |n: f64, w: f64| en && m.fuzzy && or0i(x.block) >= n && or0(x.block_w) >= w && m.block_c.is_none_or(|b| b >= 3);
        match self.settings.quote_match() {
            1 => sure || (one && (in_a_row(3.0, 10.0) || (!en && (exactly(3, 10.0) || (x.coverage >= 0.5 && exactly(2, 10.0)))))),
            2 => sure || (one && (in_a_row(4.0, 12.0) || (!en && exactly(4, 14.0)))),
            4 => sure && share(0.5),
            5 => sure && share(0.9),
            _ => sure,
        }
    }
    // The rule in the middle of the slider. m: how it matched; one: no other verse fits as well; en: English. (The rules are
    // spelt out in _card.)
    fn plain(m: &ClearOf, one: bool, en: bool) -> bool {
        // (and some of them in a row that are not all little words: on the 4 Dec evening service replayed, «يا رب يسوع انا
        // مصدق انك انت» put John 11:27 up through Google, «يعني تعلن ايمانك» Revelation 2:13, and Soniox's hearing put
        // Deuteronomy 5:28 up: six to eight words scattered, the ones in a row worth 9 to 13; the 16 verses really quoted
        // that went up had 16 or more). Arabic needs 16 in a row: on 5 Dec at church a prayer, «أنت قادر يا رب على كل شيء.
        // نعظمك يا رب لأنك», put Revelation 11:17 up at 14.6; the quotes that went up rightly that night weighed 16.5 or more.
        let bw = if en { 14.0 } else { 16.0 };
        let loose = |x: &X| (x.hits >= 6 || (x.hits == 5 && x.coverage >= 0.8)) && or0i(x.fresh) >= 5.0 && x.block_w.is_none_or(|b| b >= bw);
        // or said in one stretch: five words of the verse in its order, at most a word missed or added between them, not
        // all little words, most of them just now. (29 Nov, the church laptop with Google: «لانها كذا حب الله العالم حتى
        // ابنه الوحيد» and «البادي كانت كلمه كلمه كانت عند الله» only made cards, at five words of a long verse; the
        // sermon's chance likenesses that made cards (2 Chronicles 7:8, Titus 3:14, Mark 14:18) have two or three in a row.)
        let stretch = |x: &X| or0i(x.block) >= 5.0 && or0(x.block_w) >= bw && or0i(x.fresh) >= 4.0;
        // … or, Arabic, brought in as a quote just before («بيقول لي أنت فتيلة مدخنة …», «يقول في سفر الأمثال: تضحك على
        // الزمن الآتي», «لما أبوه قال له اذهب افتقد سلامة إخواتك»): four in a row are enough then (5 Dec at church these
        // stayed cards, "not enough of its words were heard clearly").
        let introduced = |x: &X| x.intro && or0i(x.block) >= 4.0 && or0(x.block_w) >= bw && or0i(x.fresh) >= 4.0;
        // … or a long stretch most of which was said a sentence before («قد رأيت دموعك. | ها أنا ذا أشفيك», 2 Kings 20:5
        // on 5 Dec: nine in a row weighing 40, three of them just now, a card only)
        let long = |x: &X| or0i(x.block) >= 7.0 && or0(x.block_w) >= 2.0 * bw && or0i(x.fresh) >= 3.0;
        // … or a short verse said whole, word for word («بكى يسوع», «صلوا بلا انقطاع»), that no other verse has
        // English, with words heard differently: only in one stretch. Its little words ("what", "to", "he", "not") are in
        // talk and in verses alike, and three translations are looked in: six of them scattered over a sentence put John 12:50
        // up for "Ezekiel speaks what he's told to speak. He's not speaking what he feels like" (the interpreted sermon,
        // replayed when English got its tolerant index). In order they still go up: "Forgot so love the world", six in a row.
        // … and at least three of the stretch's words real words, not "if", "by", "may" ("if by some means God may" put Romans
        // 11:14 up for a paraphrase of 2 Timothy 2:25; "for God so loved the world" has God, loved, world).
        if m.fuzzy {
            (if en { stretch(&m.x) && m.block_c.is_none_or(|b| b >= 3) } else { loose(&m.x) || stretch(&m.x) || introduced(&m.x) || long(&m.x) }) && one
        } else {
            m.x.hits >= 4
                || (one
                    && (m.whole
                        || (m.x.hits == 3 && or0(Some(m.weight)) >= 2.4)
                        || m.more.is_some_and(|mo| mo.one && (loose(&more_x(mo)) || stretch(&more_x(mo))))))
        }
    }
    // Do the words of the sentence being worked on (its last `n`) begin this verse?
    fn opens(&mut self, r: VersePos, n: usize) -> bool {
        let Some(x) = self.in_text.clone() else { return false };
        if !self.bible.valid(r.book as i64, Some(r.chapter), Some(r.verse)) {
            return false;
        }
        let all = Director::toks(&x.text, x.en);
        let words = tail(&all, n);
        let (weight, eq) = (self.weight(x.en), eq_for(x.en));
        for vv in self.wordings(r.book, r.chapter, r.verse, x.en).iter() {
            if vv.len() < 4 {
                continue;
            }
            let m = seg(&align_pairs(words, vv, &weight, eq), 0, vv.len(), vv, &weight);
            if m.n >= 3 && m.first <= 1 && m.dense >= 0.6 && m.tight >= 0.6 && m.score >= 8.0 {
                return true;
            }
        }
        false
    }
    // Do the words of the sentence being worked on belong to what is on the screen (or to the verse the screen left a
    // moment ago, when they ended it), as much as to the quoted verse c? (top: the JS's `cur !== e.prev`: cur is the screen
    // at the first call, and e.prev at the second)
    fn fits(&mut self, c: &Card, cur: Shown, top: bool) -> bool {
        let Some(x) = self.in_text.clone() else { return false };
        let cv = c.verse.unwrap_or(0);
        if c.book == cur.book && c.chapter == cur.chapter && cv >= cur.verse && cv <= cur.end() {
            return false;
        }
        if let Some(t) = c.match_.as_ref().and_then(|m| m.said.clone()) {
            return self.fits_said(c, cur, &t, x.en);
        }
        if let Some(e) = self.eov
            && self.now() - e.t < 3000.0
            && top
            && self.fits(c, e.prev, false)
        {
            return true;
        }
        let all = Director::toks(&x.text, x.en);
        let words = tail(&all, 22);
        let (weight, eq) = (self.weight(x.en), eq_for(x.en));
        let hits = c.match_.as_ref().map_or(0, |m| m.hits);
        let need = 3.max((if hits != 0 { hits } else { 4 }) - 2);
        let mut v = cur.verse;
        while v <= cur.end() {
            for vv in self.wordings(cur.book, cur.chapter, v, x.en).iter() {
                if vv.is_empty() {
                    continue;
                }
                let m = seg(&align_pairs(words, vv, &weight, eq), 0, vv.len(), vv, &weight);
                if m.n >= need && m.dense >= 0.6 && m.tight >= 0.6 {
                    return true;
                }
            }
            v += 1;
        }
        false
    }

    // … as verses are said (23 Dec 2026): the words that were taken for the quote, not all of the sentence (it may have the
    // verse on the screen in it and then the next one), against what is on the screen, the verses beside it when the quote is
    // from another chapter («أخذ خبزًا وشكر وكسر …» of 1 Corinthians 11:24 is Matthew 26:26 too), and the verse the screen
    // left a moment ago at its end.
    fn fits_said(&mut self, c: &Card, cur: Shown, t: &Told, en: bool) -> bool {
        let need = 3.max(t.run - 2);
        let (weight, eq) = (self.weight(en), eq_for(en));
        let by = i64::from(c.book != cur.book || c.chapter != cur.chapter);
        let mut places: Vec<(u8, i64, i64)> = ((cur.verse - by).max(1)..=cur.end() + by).map(|v| (cur.book, cur.chapter, v)).collect();
        if let Some(e) = self.eov.filter(|e| self.now() - e.t < 3000.0) {
            places.push((e.prev.book, e.prev.chapter, e.prev.end()));
        }
        places.into_iter().filter(|p| *p != (c.book, c.chapter, c.verse.unwrap_or(0))).any(|(b, ch, v)| {
            self.wordings(b, ch, v, en).iter().any(|vv| {
                let pairs = align_pairs(&t.words, vv, &weight, eq);
                !vv.is_empty() && stretch(&pairs, 0.6).len() as i64 >= need
            })
        })
    }

    // "العدد اللي بعده" / "next verse" / "اللي بعده": go on from the verse quoted in the same sentence, or the one on screen
    // (or the last one found)
    fn nav(&mut self, dir: NavDir, en: bool, bare: bool, quoted: Option<Card>) {
        // plain "اللي بعده" only while reading scripture
        if bare && self.now() - self.last_verse_at > 10.0 * 60.0 * 1000.0 {
            return;
        }
        // … and only with a verse on the screen. (12 Dec at church, the announcements with the giving picture up: «طبعا السبت
        // الجاي إحنا موجودين. واللي بعده برضه» — and the Saturday after — put John 14:13 up, the verse after one shown
        // eleven minutes before, over the picture.)
        if bare && self.screen_type != "show" {
            return;
        }
        let base = match (self.current, quoted.as_ref().or(self.last_card.as_ref())) {
            (Some(c), _) if quoted.is_none() => (c.book, c.chapter, c.verse, c.verse_end),
            (_, Some(c)) => (c.book, c.chapter, c.verse.unwrap_or(0), c.verse_end),
            _ => return,
        };
        let next = dir == NavDir::Next;
        let from = if next { base.3.filter(|&e| e != 0).unwrap_or(base.2) } else { base.2 };
        let t = if next { self.bible.next(base.0, base.1, from) } else { self.bible.prev(base.0, base.1, from) };
        let Some(t) = t else { return };
        let lang = if en || self.current.is_some_and(|c| c.lang == Some(Lang::En)) { Lang::En } else { Lang::Ar };
        let c = self.make_ref(t, if next { CardSource::Next } else { CardSource::Prev }, lang, None);
        let follow = !self.settings.is_false("navFollow") && self.screen_type == "show";
        if follow && !self.hold {
            self.note_card(&c);
            self.card_out(c.clone(), CardInfo { partial: false, auto: true, held: None });
            self.show((&c).into(), Some(if next { "spoken-next" } else { "spoken-prev" }));
        } else {
            let o = (follow || self.settings.is_false("navFollow"))
                .then_some(CardOpts { no_auto: true, why: Some("a spoken \"next verse\" is not followed (Settings)"), ..CardOpts::default() });
            self.card(&c, o, false);
        }
    }

    // In a reading the screen moves on as each verse ends. A reading is:
    //   - a passage was announced or planned ("يوحنا ٣ من ١٤ إلى ٢٠", "هنقرأ من عدد ٣"), and the verse on screen, up for
    //     under 90 s, is inside it and is not its last; or
    //   - the last three things shown are verses of one chapter in order, the newest under 40 s ago (two verses read one
    //     after the other are often all there is: then the next one is waited for, not put up ahead); or
    //   - verses are being read in two languages, one after the other.
    fn reading(&self) -> bool {
        let t = self.now();
        let (Some(cur), Some(k)) = (self.current, &self.track) else { return false };
        if let Some(p) = self.passage
            && t - k.t < 90000.0
            && p.book == cur.book
            && p.chapter == cur.chapter
            && cur.verse >= p.start
            && cur.end() < p.end
        {
            return true;
        }
        if self.both.is_some_and(|b| t - b < 120000.0) {
            return true;
        }
        let s = tail(&self.shows, 3);
        // (the operator pressing the arrows twice to get to a verse is not a reading. 12 Dec at church: John 1:1, then → →
        //  to 1:3 in one second, and «كل شيء ها؟ به كان وبغيره لم يكن إيه؟», asked of the people, put 1:4 up as the end of 1:3.)
        let in_order = |a: &ShowAt, b: &ShowAt| {
            a.r.book == b.r.book
                && a.r.chapter == b.r.chapter
                && b.r.verse > a.r.verse
                && b.r.verse - a.r.end() <= 2
                && !(b.why == "arrows" && b.t - a.t < 1500.0)
        };
        // (nor a verse the screen went on to at its first words, of which little more was then said: a story retold in the
        //  speaker's own words. 12 Dec replayed: John 8:56 quoted, «فقالوا له أنت ما كملتش خمسين سنة» — 8:57 in his words,
        //  half of it — then «قبل أن يكون إبراهيم أنا كائن», 8:58: its end put 8:59 up, back 8 seconds later.)
        let thin = |x: &ShowAt| x.why == "read-along" && x.read.is_some_and(|r| r < 0.6);
        s.len() == 3 && t - s[2].t < 40000.0 && in_order(&s[0], &s[1]) && in_order(&s[1], &s[2]) && !thin(&s[0]) && !thin(&s[1])
    }
    // Follow the reading. A verse is on the screen, and
    //   - the reader goes on into the next one (its opening words are heard): the next one goes up; or
    //   - in a reading, the last words of the verse on screen are said: the next one goes up, before he starts it.
    // Only the words said since the verse went up count: what was said before it belongs to something else.
    fn read_along(&mut self, text: &str, fin: bool) -> bool {
        let t = self.now();
        if self.settings.is_false("readAlong") || self.hold || self.screen_type != "show" {
            return false;
        }
        let (Some(cur), Some(k)) = (self.current, self.track.clone()) else { return false };
        let en = is_english(text);
        if !en && !self.fuzzy_ready() {
            return false;
        }
        let last_v = cur.end();
        // The last verse of a chapter (a psalm, a book): following stops there. Readings end at a chapter's end far more
        // often than they run on, and the screen moving into the next chapter by itself looked wrong (18 Nov: James 2:26
        // went on to 3:1, Psalm 1:6 to 2:1). A reader who does go on is found by the words, like any quote, or says so.
        let Some(nxt) = self.bible.next(cur.book, cur.chapter, last_v).filter(|n| n.book == cur.book && n.chapter == cur.chapter) else {
            return false;
        };
        let (weight, eq, min) = (self.weight(en), eq_for(en), 10.0);
        let v1s = self.wordings(nxt.book, nxt.chapter, nxt.verse, en);
        // the words on the screen, per wording: one verse, or the verses of a short range one after the other
        let mut v0s: Vec<Vec<String>> = self.wordings(cur.book, cur.chapter, cur.verse, en).as_ref().clone();
        for n in cur.verse + 1..=last_v {
            let more = self.wordings(cur.book, cur.chapter, n, en);
            v0s = v0s
                .into_iter()
                .enumerate()
                .map(|(x, mut v)| match more.get(x) {
                    Some(m) if !v.is_empty() && !m.is_empty() => {
                        v.extend(m.iter().cloned());
                        v
                    }
                    _ => Vec::new(),
                })
                .collect();
        }
        let reading = !self.settings.is_false("readEnd") && self.reading();
        let (sn_words, sn_base) = self.since(Some(text), en);

        // Has what is on the screen just been read to its end? Everything said since it went up is lined up with it, in
        // order, so words that two verses share (the end of John 3:15 and of 3:16) fall where the reader is.
        // The next verse can go up a little before the end of this one (Settings -> Detection: about a second by
        // default). In words: about 2.3 a second in Arabic, 3 in English. A short verse is read nearly to its end.
        let lead = js_max(0.0, js_min(3.0, self.settings.read_lead()));
        let early = js_round(lead * if en { 3.0 } else { 2.3 }) as i64;
        let sw = tail(&sn_words, 80);
        let shift = (sn_words.len() - sw.len()) as i64;
        let mut end: Option<(i64, i64)> = None; // { at, left: words of the verse still to be said }
        for v0 in &v0s {
            if v0.len() < 2 {
                continue;
            }
            let pairs = align_pairs(sw, v0, &weight, eq);
            let whole = seg(&pairs, 0, v0.len(), v0, &weight);
            let vl = v0.len() as i64;
            // "the end" is the word so many before the last (or any after it, when the words come several at a time)
            let mut cut = vl - 0.max(early.min(vl - 5));
            while cut <= vl && end.is_none() {
                let lo = 0.max(cut - 4);
                let e = seg(&pairs, lo as usize, cut as usize, v0, &weight);
                // most of the four words before it, said together, and only just now (at most three words ago): the very
                // last of them, or the one before it and then something else (the last word is the one most often
                // misheard, and in a preview it is often a guess at a word cut in half)
                let after = sw.len() as i64 - 1 - e.w1;
                let ok = e.n >= (if cut - lo >= 4 { 3 } else { 2 })
                    && e.dense >= 0.75
                    && after <= 3
                    && (e.last == e.len - 1 || (e.last == e.len - 2 && after >= 1));
                // … in a reading of the verse: half of it or more was said since it went up, from its beginning
                // … and not sooner than it can be read (four words a second): the speech model can finish a verse it knows
                // before the reader does
                if ok
                    && !((whole.n as f64) < cut as f64 * 0.5 || whole.first > 3)
                    && !(t - k.t + js_max(k.paid, (8.min(k.head) * 250) as f64) < cut as f64 * 250.0)
                {
                    end = Some((shift + e.w1, vl - 1 - (lo + e.last)));
                }
                cut += 1;
            }
            if end.is_some() {
                break;
            }
        }
        if end.is_some()
            && let Some(tk) = self.track.as_mut()
        {
            tk.ended = Some(t);
        }
        let ended = if end.is_some() { Some(t) } else { k.ended };

        // 1. The opening words of the next verse, said after whatever was said of the verse on screen.
        // (he has finished the verse on screen: its neighbour is likely next)
        let eased = ended.is_some_and(|e| e != 0.0 && t - e < 30000.0);
        let mut go: Option<Seg> = None;
        let words = tail(&sn_words, 40);
        let cut = (sn_words.len() - words.len()) as i64;
        let empty: Vec<String> = Vec::new();
        // (a verse that has been up for minutes while he preached: its neighbour's opening words, often a formula like
        //  "This is what the Sovereign Lord says", are then looked for as a quote, anywhere, not taken as reading on)
        if words.len() >= 3 && (t - k.t < 180000.0 || eased || reading) {
            for (x, v1) in v1s.iter().enumerate() {
                let v0 = v0s.get(x).unwrap_or(&empty);
                if v1.is_empty() || (v1.len() < 4 && !reading) {
                    continue;
                }
                let v: Vec<&String> = v0.iter().chain(v1.iter()).collect();
                let m = seg(&align_pairs(words, &v, &weight, eq), v0.len(), v.len(), &v, &weight);
                let l1 = v1.len() as i64;
                let ok = (m.n >= 4.min(l1) && m.dense >= 0.6 && m.tight >= 0.6 && m.first <= 2 && (m.score >= min || m.n >= l1.min(7)))
                    || (m.n == 3 && m.first == 0 && m.dense == 1.0 && m.tight == 1.0 && m.score >= min * 1.2)
                    || (eased && m.n >= 3 && m.first <= 1 && m.dense >= 0.75 && m.tight >= 0.75 && m.score >= min * 0.8);
                if ok && go.is_none_or(|g| m.score > g.score) {
                    go = Some(m);
                }
            }
        }
        // … or only its first two, said straight after the last words of the verse on screen, and only just now. (12 Dec at
        // church: «… أخذ خبزًا وشكر وكسر وأعطى تلاميذه قائلًا: خذوا كلوا» went on into 1 Corinthians 11:24, «وشكر فكسر وقال
        // خذوا كلوا», and the screen followed at «خذوا كلوا», three seconds after he was in it. The user: «Sometimes speaker
        // will go to the next verse right away after reading the one brought up. Pay attention to the next words in close
        // detail and show it right away if the next words match, without waiting for the AI to get the full sentence.»)
        // English: three words, its little words being in every verse.
        if go.is_none() && words.len() >= 3 {
            let need: usize = if en { 3 } else { 2 };
            for (x, v1) in v1s.iter().enumerate() {
                if go.is_some() {
                    break;
                }
                let v0 = v0s.get(x).unwrap_or(&empty);
                if v1.len() < need + 1 || v0.len() < 3 {
                    continue;
                }
                let v: Vec<&String> = v0.iter().chain(v1.iter()).collect();
                let pairs = align_pairs(words, &v, &weight, eq);
                // the verse's last word, said …
                let Some(i) = pairs.iter().position(|p| p.1 == v0.len() - 1) else { continue };
                // … with most of the words before it
                if seg(&pairs, v0.len() - 4.min(v0.len()), v0.len(), &v, &weight).n < 3 {
                    continue;
                }
                let mut next = true;
                let mut j = 1;
                while j <= need && next {
                    next = pairs.get(i + j).is_some_and(|p| p.1 == v0.len() - 1 + j && p.0 == pairs[i].0 + j);
                    j += 1;
                }
                // the next verse's first words, right after it, just now
                if !next || (pairs[i + need].0 as i64) < words.len() as i64 - 2 {
                    continue;
                }
                let m = seg(&pairs, v0.len(), v.len(), &v, &weight);
                if m.score >= (if en { 6.0 } else { 4.0 }) {
                    go = Some(m);
                }
            }
        }
        let mut why = "read-along";
        let mut to_end: Option<i64> = None;
        let carry: (usize, i64);
        if let Some(go) = go {
            // … and the same words already began the verse after that one: both go up, so neither is skipped
            if let Some(n2) = self.bible.next(nxt.book, nxt.chapter, nxt.verse).filter(|n2| n2.book == nxt.book && n2.chapter == nxt.chapter) {
                for v2 in self.wordings(n2.book, n2.chapter, n2.verse, en).iter() {
                    if v2.len() < 4 {
                        continue;
                    }
                    let m2 = seg(&align_pairs(words, v2, &weight, eq), 0, v2.len(), v2, &weight);
                    if m2.n >= 4 && m2.score >= min && m2.dense >= 0.6 && m2.tight >= 0.6 && m2.first <= 1 && m2.w0 > go.w1 {
                        to_end = Some(n2.verse);
                        break;
                    }
                }
            }
            // this sentence's words from where the next verse began are the first words said of the verse now going up
            carry = (k.open + 0.max(go.w0 + cut - sn_base as i64) as usize, go.n);
        } else {
            // 2. In a reading: the verse on screen has just been read to its end.
            // In two languages (read in both, or an interpreter after each sentence) it is over when its last words
            // have been read in both. (An interpreter who gives it in his own words: then the next verse goes up at its
            // first words, like any verse that was not announced.)
            let two = self.both_now();
            if end.is_some()
                && two
                && let Some(tk) = self.track.as_mut()
            {
                if en {
                    tk.read.en = true;
                } else {
                    tk.read.ar = true;
                }
            }
            if !reading {
                return false;
            }
            let Some(end) = end else { return false };
            // (the passage that was announced or planned ends here)
            if self.passage.is_some_and(|p| p.book == cur.book && p.chapter == cur.chapter && last_v >= p.end) {
                return false;
            }
            let read = self.track.as_ref().map(|tk| tk.read).unwrap_or_default();
            if two && !(read.en && read.ar) {
                return false;
            }
            // a reader who stops to talk between the verses: the screen went on once and had to come back, so in this
            // chapter it now waits for him to begin each verse
            if self.no_eov.is_some_and(|q| q.book == cur.book && q.chapter == cur.chapter && t - q.t < 600000.0) {
                return false;
            }
            if self.both.is_some() {
                self.both = Some(t);
            }
            why = "end-of-verse";
            // (what this sentence says after the ending is the next verse's)
            carry = (k.open + 0.max(end.0 - sn_base as i64 + 1) as usize, 0);
        }
        let mut c = self.make_ref(nxt, CardSource::Read, cur.lang.unwrap_or(Lang::Ar), to_end);
        if to_end.is_some() {
            let at = Passage { book: c.book, chapter: Some(c.chapter), verse: c.verse, verse_end: to_end };
            c.label = ref_label(&at, false, false);
            c.label_en = ref_label(&at, true, false);
        }
        self.note_card(&c);
        self.card_out(c.clone(), CardInfo { partial: !fin, auto: true, held: None });
        self.carry = Some(Carry { skip: carry.0, head: carry.1, fin, text: text.to_string(), en });
        let shown = self.show((&c).into(), Some(why));
        self.carry = None;
        if why == "end-of-verse"
            && let Some(shown) = shown
        {
            self.eov = Some(Eov { prev: cur, to: shown, t, en, left: end.map_or(0, |e| e.1) });
        }
        true
    }
    // The screen moved on at the last words of a verse. If what is said next is not that next verse, the reader has
    // stopped (or is reading the same verse again, in the other language): back to the verse he ended on.
    fn stopped(&mut self, text: &str, fin: bool) {
        let Some(e) = self.eov else { return };
        let t = self.now();
        let cur = match self.current {
            Some(c) if self.screen_type == "show" && c.key() == e.to.key() => c,
            _ => {
                self.eov = None;
                return;
            }
        };
        let en = is_english(text);
        let (weight, eq) = (self.weight(en), eq_for(en));
        let (sn_words, sn_base) = self.since(Some(text), en);
        let since = tail(&sn_words, 40);
        let mut best = 0;
        for vv in self.wordings(cur.book, cur.chapter, cur.verse, en).iter() {
            if vv.is_empty() {
                continue;
            }
            let m = seg(&align_pairs(since, vv, &weight, eq), 0, vv.len(), vv, &weight);
            // he is reading it
            if m.n >= 3.min(2.max(vv.len() as i64 - 1)) && m.dense >= 0.6 {
                self.eov = None;
                return;
            }
            // … or reading it in a wording this PC does not have: many of its words, in order, but spread out (18 Nov:
            // 1 John 4:20 was read to its end from another translation, and the screen went back to 4:19)
            if m.n >= 6 && m.score >= 15.0 && m.dense >= 0.35 && m.tight >= 0.35 {
                self.eov = None;
                return;
            }
            best = best.max(m.n);
        }
        // the verse he ended on, begun again
        let prev_v = e.prev.end();
        let recent = tail(&sn_words, 30);
        let shift = (sn_words.len() - recent.len()) as i64;
        let mut again: Option<Seg> = None;
        for vv in self.wordings(e.prev.book, e.prev.chapter, prev_v, en).iter() {
            if vv.len() < 4 {
                continue;
            }
            let m = seg(&align_pairs(recent, vv, &weight, eq), 0, vv.len(), vv, &weight);
            if m.n >= 4 && m.dense >= 0.6 && m.tight >= 0.6 && m.first <= 2 && m.score >= (if en { 8.0 } else { 10.0 }) {
                again = Some(m);
                break;
            }
        }
        // a verse at a time in two languages: from now on a verse is over when both are read
        if again.is_some() && en != e.en {
            self.both = Some(t);
        }
        // … and already read to its end again (a whole sentence of it at once): the screen is where it should be
        if let Some(a) = again
            && a.last >= a.len - 2
        {
            if let Some(eo) = self.eov.as_mut() {
                eo.t = t;
            }
            return;
        }
        // (The first words of an English sentence can come out as a few Arabic words before the speech model settles:
        //  words still being said count as "not the next verse" only in the language of the reading.)
        // (when the screen moved on early, the last words of the verse before are still being said: they are not "something else")
        let waited = t - e.t - e.left as f64 * 450.0;
        let after = 0.max(since.len() as i64 - e.left);
        if !(again.is_some()
            || (fin && waited > 8000.0)
            || (waited > 2500.0 && after >= 5 && best < 2 && (fin || en == e.en || (after >= 8 && self.both_now()))))
        {
            return;
        }
        self.eov = None;
        if self.hold {
            return;
        }
        if let Some(a) = again {
            // this sentence's words from where he began it again belong to it
            let i = shift + a.w0 - sn_base as i64;
            let open = self.track.as_ref().map_or(0, |k| k.open);
            self.carry = Some(Carry { fin, text: text.to_string(), en, skip: if i >= 0 { open + i as usize } else { 0 }, head: 0 });
        }
        let shown = self.show((&e.prev).into(), Some("reading-stopped"));
        self.carry = None;
        if again.is_none() {
            self.no_eov = Some(ChapterAt { book: e.prev.book, chapter: e.prev.chapter, t });
            // (a reading "from verse 3" that has stopped)
            if self.passage.is_some_and(|p| p.open) {
                self.passage = None;
            }
        }
        // (it was read in the first language already)
        if again.is_some()
            && shown.is_some()
            && self.both.is_some()
            && let Some(k) = self.track.as_mut()
        {
            if e.en {
                k.read.en = true;
            } else {
                k.read.ar = true;
            }
        }
    }
    // A chapter announced without a verse ("مزمور ٤٦", "سفر إشعياء الأصحاح ١٢") is remembered for a minute …
    fn arm(&mut self, text: &str, fin: bool) {
        if !self.settings.truthy("autoShow") || self.settings.is_false("readAlong") {
            return;
        }
        let t = tokenize(text);
        for r in find_refs(&t) {
            if r.kind == RefKind::Reference
                && let Some(book) = r.book.filter(|&b| b != 0)
                && r.verse.is_none()
                && (fin || (r.end as i64) < t.len() as i64 - 1)
                && self.bible.valid(book as i64, r.chapter, None)
                && let Some(chapter) = r.chapter
            {
                self.armed = Some(ChapterAt { book, chapter, t: self.now() });
            }
        }
    }
    // … and when the opening words of one of its first three verses are heard, that verse goes up.
    fn opening(&mut self, text: &str) -> bool {
        let t = self.now();
        let Some(a) = self.armed else { return false };
        if t - a.t > 60000.0 {
            self.armed = None;
            return false;
        }
        let cur = if self.screen_type == "show" { self.current } else { None };
        if cur.is_some_and(|c| c.book == a.book && c.chapter == a.chapter) {
            self.armed = None;
            return false;
        }
        let en = is_english(text);
        if self.hold || self.screen_type == "video" || self.picture_up() || self.song_up(t) || (!en && !self.fuzzy_ready()) {
            return false;
        }
        // (in Arabic, or in English with the translations on this PC: "The hand of the Lord was upon me")
        let all = Director::toks(text, en);
        let words = tail(&all, 30);
        if words.len() < 3 {
            return false;
        }
        let (weight, eq) = (self.weight(en), eq_for(en));
        let top = 3.min(self.bible.verse_count(a.book as i64, a.chapter));
        for v in 1..=top {
            let ok = self.wordings(a.book, a.chapter, v, en).iter().any(|vv| {
                if vv.len() < 3 {
                    return false;
                }
                let m = seg(&align_pairs(words, vv, &weight, eq), 0, vv.len(), vv, &weight);
                m.n >= 3 && m.first <= 1 && m.dense >= 0.6 && m.score >= (if en { 8.0 } else { 6.0 })
            });
            if !ok {
                continue;
            }
            let c = self.make_ref(VersePos { book: a.book, chapter: a.chapter, verse: v }, CardSource::Read, lang_of(en), None);
            self.armed = None;
            self.note_card(&c);
            self.card_out(c.clone(), CardInfo { partial: false, auto: true, held: None });
            self.show((&c).into(), Some("chapter-opening"));
            return true;
        }
        false
    }
}

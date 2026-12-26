//! aca-brain: the automatic part of the console. public/app.js drove the rules (public/engine.js: the Detector, the
//! Director, SongLines, SongClock, VideoMatcher, the video database's SongIndex) and did things with their answers; this
//! is that glue, as an implementation of `aca_console::Brain`: what the page built at start and when its data changed,
//! what it fed the rules (sentences, words still being said, ticks, the music meter, the settings, Hold, the screen),
//! and what it did with their answers that is not drawing (cards made, kept, moved up or dropped; verses, slides and
//! videos put up; the lines it sent to the server for the log, the history and the phone). The console draws.
//!
//! Time: every call that the console gives a time to moves the brain's clock when it is a `Clock::Manual` one (the tests);
//! otherwise the rules read the computer's clock, as the page read Date.now().
pub mod conv;
mod hymns;
mod jobs;
mod lyrics;
pub mod singing;
pub mod source;

pub use jobs::{BUILT_IN_EN, Yt};
pub use source::Source;

use aca_console::model::{Card as CCard, Lyrics, VRef, Vid, num, truthy};
use aca_console::{Act, Brain, Heard};
use aca_director::{CardSource, Director, DirectorOpts, Effect, FinalOpts, Settings, Slides};
use aca_quotes::{Detector, DetectorOpts, FuzzyQuoteIndex, QuoteIndex, SecondLook};
use aca_songs::{HymnHit, SongClock, SongIndex, SongLines, SongPatterns, TitleMatch, VideoMatcher};
use aca_text::{Bible, normalize, qtokens};
use indexmap::IndexMap;
use jobs::Loaded;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;

/// «كلمه ولحن»: words and music (YouTube's videos of a hymn that show its words)
pub const KALIMA: &str = "كلمه ولحن";

/// The brain's clock (ms since 1970)
#[derive(Clone)]
pub enum Clock {
    /// the computer's (Date.now())
    System,
    /// moved by the times the console gives (and `AutoBrain::set_now`): the tests
    Manual(Arc<AtomicU64>),
}
impl Clock {
    pub fn manual(ms: f64) -> Clock {
        Clock::Manual(Arc::new(AtomicU64::new(ms.to_bits())))
    }
    pub fn now(&self) -> f64 {
        match self {
            Clock::System => std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64),
            Clock::Manual(c) => f64::from_bits(c.load(Ordering::Relaxed)),
        }
    }
}

/// a song on the screen (s.song of the 'screen' event): { id, slide, total }
#[derive(Debug, Clone, PartialEq)]
pub struct LyOn {
    pub id: i64,
    pub slide: i64,
    pub total: i64,
}

/// clockMove: the slide Follow the song put up, so the screen's echo of it is told to the clock as its own
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClockMoveAt {
    id: i64,
    slide: i64,
    why: &'static str,
    t: f64,
}

/// A hymn card ("Hymn announced" / "Hymn mentioned"): what the page kept on it (card in addSongsCard)
#[derive(Debug, Clone)]
pub(crate) struct HymnCard {
    pub key: String,
    pub t: f64,
    pub heard: String,
    pub how: String,
    /// its song (Tasbe7na's): id, title; and the slide heard
    pub song: Option<(i64, String)>,
    pub src: Option<i64>,
    /// how many videos the database has for it
    pub matches: usize,
    pub videos: Vec<(String, String)>,
    pub yt_seq: u32,
    /// el._again: when it last came back up for its song heard again
    pub again_at: f64,
}

/// A song card ("Song lyrics"): its slide heard, what was heard, its video once found (addSongCard's toPhone)
#[derive(Debug, Clone)]
pub(crate) struct SongCardSt {
    pub at: i64,
    pub said: String,
    /// its videos (id, title), best first
    pub videos: Vec<(String, String)>,
    pub again_at: f64,
}

/// lyCardEl: a song's card is its own song card, or a hymn card that has it
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LyCard {
    Song,
    Hymn(String),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Timer {
    /// addSongsCard: nothing by that name, and its song did not come in 1.5 s: YouTube is asked
    HymnYoutube(String),
    /// loadEnglish once more, 2 minutes on, when a translation was missing
    English,
}

/// Indexes built already (the tests share theirs; a measurement builds them apart): `bible()` takes these in place of
/// building its own
#[derive(Clone)]
pub struct Prebuilt {
    pub quotes: Arc<QuoteIndex>,
    pub second: Option<Arc<SecondLook>>,
    /// the English quote index, its tolerant one, and the translations in them
    pub english: Option<(Arc<QuoteIndex>, Arc<FuzzyQuoteIndex>, Vec<Arc<Bible>>)>,
}

pub struct AutoBrain {
    pub(crate) clock: Clock,
    pub(crate) prebuilt: Option<Prebuilt>,
    pub(crate) source: Option<Arc<dyn Source>>,
    /// the console's settings (DEFAULTS under the server's), read with the JS's truthiness
    pub(crate) settings: Value,
    pub(crate) hold: bool,
    pub(crate) model: String,
    /// lastScreenState
    pub(crate) last_screen: Option<Value>,

    // ---- the verse rules
    pub(crate) era: u64,
    pub(crate) ar: Option<Arc<Bible>>,
    /// the console's FuzzyQuoteIndex; fuzzyIdx (set once the exact index is in)
    pub(crate) fuzzy: Option<Arc<FuzzyQuoteIndex>>,
    pub(crate) fuzzy_idx: bool,
    pub director: Option<Director>,
    pub(crate) en_ready: bool,
    pub(crate) en_retried: bool,
    pub(crate) card_seg: Option<f64>,
    pub(crate) verse_segs: Vec<i64>,
    /// (those of them with a quote's card)
    pub(crate) quote_segs: Vec<i64>,
    pub(crate) next_dtick: f64,

    // ---- videos
    /// videosById: our playlists' videos, first list first
    pub(crate) vids: IndexMap<String, Vid>,
    pub(crate) matcher: Option<VideoMatcher>,
    /// mineIndex: our playlists' titles (a song's video looked for by its title)
    pub(crate) mine: Option<SongIndex>,
    /// the video database (songIndex): lookups through the console's own; process() through ours
    pub(crate) db: Arc<SongIndex>,
    pub(crate) db_proc: SongIndex,
    pub(crate) db_era: u64,
    pub(crate) db_ids: HashSet<String>,
    pub(crate) playing: Option<String>,
    pub(crate) last_played: HashMap<String, f64>,
    pub(crate) auto_played: HashSet<String>,
    /// when each of our videos was last mentioned (the Videos tab marks them)
    pub mentioned: HashMap<String, f64>,
    pub(crate) hymn_prev: String,
    /// the hymn that the words still being said announce, and when hymns were spoken of last
    pub(crate) hymn_live: Option<hymns::HymnLive>,
    pub(crate) hymn_talk: f64,

    // ---- Detected, as far as these rules know it (the console does not say when a card is closed)
    /// the card at the top: "c" a verse card, "v:<id>", "h:<key>", "l:<song id>"
    pub(crate) top: Option<String>,
    /// our videos with a card: the newest card's note
    pub(crate) video_notes: HashMap<String, String>,
    pub(crate) hymns: Vec<HymnCard>,
    pub(crate) hymn_pending: Option<String>,
    pub(crate) song_cards: HashMap<i64, SongCardSt>,
    pub(crate) ly_card_el: HashMap<i64, LyCard>,
    pub(crate) ly_carded: HashMap<i64, f64>,

    // ---- songs
    pub(crate) lyrics: Option<Arc<Lyrics>>,
    pub(crate) lines: Option<SongLines<Slides>>,
    pub(crate) ly_passes: Value,
    pub(crate) church_passes: Option<Value>,
    pub(crate) patterns: Option<Arc<SongPatterns>>,
    pub song_clock: SongClock,
    pub(crate) clock_move: Option<ClockMoveAt>,
    pub(crate) ly_on: Option<LyOn>,
    pub(crate) ly_up_at: f64,
    pub(crate) music_since: f64,
    /// the song a line of which was heard last while the band played, and when
    pub(crate) sung_last: Option<(i64, f64)>,
    /// the song that words heard last were a line of, still being said or not, and when
    pub(crate) line_last: Option<(i64, f64)>,
    /// the song of the video on the screen, for the phones
    pub(crate) sing: singing::Singing,

    // ---- background work and timers
    tx: Sender<Loaded>,
    rx: Receiver<Loaded>,
    busy: usize,
    pub(crate) timers: Vec<(f64, Timer)>,
    pub(crate) pending: Vec<Act>,
    /// the rules as the old app's page had them (`as_before`)
    pub(crate) old: bool,
}

impl AutoBrain {
    /// source: where the page's own fetches go (the console's Client); None: no set prayers from the server, no English
    /// quotes, no YouTube
    pub fn new(source: Option<Arc<dyn Source>>) -> AutoBrain {
        AutoBrain::with_clock(source, Clock::System)
    }
    pub fn with_clock(source: Option<Arc<dyn Source>>, clock: Clock) -> AutoBrain {
        let (tx, rx) = channel();
        let mut settings = Map::new();
        for (k, v) in aca_console::model::default_settings() {
            settings.insert(k, v);
        }
        AutoBrain {
            clock,
            prebuilt: None,
            source,
            settings: Value::Object(settings),
            hold: false,
            model: String::new(),
            last_screen: None,
            era: 0,
            ar: None,
            fuzzy: None,
            fuzzy_idx: false,
            director: None,
            en_ready: false,
            en_retried: false,
            card_seg: None,
            verse_segs: Vec::new(),
            quote_segs: Vec::new(),
            next_dtick: 0.0,
            vids: IndexMap::new(),
            matcher: None,
            mine: None,
            db: Arc::new(SongIndex::new(Vec::new())),
            db_proc: SongIndex::new(Vec::new()),
            db_era: 0,
            db_ids: HashSet::new(),
            playing: None,
            last_played: HashMap::new(),
            auto_played: HashSet::new(),
            mentioned: HashMap::new(),
            hymn_prev: String::new(),
            hymn_live: None,
            hymn_talk: 0.0,
            top: None,
            video_notes: HashMap::new(),
            hymns: Vec::new(),
            hymn_pending: None,
            song_cards: HashMap::new(),
            ly_card_el: HashMap::new(),
            ly_carded: HashMap::new(),
            lyrics: None,
            lines: None,
            ly_passes: Value::Object(Map::new()),
            church_passes: None,
            patterns: None,
            song_clock: SongClock::new(None),
            clock_move: None,
            ly_on: None,
            ly_up_at: 0.0,
            music_since: 0.0,
            sung_last: None,
            line_last: None,
            sing: singing::Singing::default(),
            tx,
            rx,
            busy: 0,
            timers: Vec::new(),
            pending: Vec::new(),
            old: false,
        }
    }
    /// The rules as the old app's page had them, for the tests that compare with it: the quotes' (DetectorOpts.old_rules),
    /// what announces a hymn (SongIndex.old), a verse or a song from the same words and never both, one video on a song's
    /// card. (Once everything is loaded.)
    #[doc(hidden)]
    pub fn as_before(&mut self) {
        self.old = true;
        self.db_proc.old = true;
        if let Some(d) = self.director.as_mut() {
            d.detector.opts.old_rules = true;
        }
    }

    pub fn prebuilt(mut self, p: Prebuilt) -> AutoBrain {
        self.prebuilt = Some(p);
        self
    }

    // ------------------------------------------------------------------ time, settings
    pub fn now(&self) -> f64 {
        self.clock.now()
    }
    /// a time given by the console (ms): the clock, when it is the tests' own
    pub fn set_now(&mut self, ms: f64) {
        if let Clock::Manual(c) = &self.clock {
            c.store(ms.to_bits(), Ordering::Relaxed);
        }
    }
    pub(crate) fn st(&self, k: &str) -> Option<&Value> {
        self.settings.get(k)
    }
    pub(crate) fn st_on(&self, k: &str) -> bool {
        truthy(self.st(k))
    }
    /// `settings[k] === false`
    pub(crate) fn st_false(&self, k: &str) -> bool {
        self.st(k) == Some(&Value::Bool(false))
    }
    /// songClock.opts.early (app.js 2188)
    fn early(&self) -> f64 {
        match self.st("songEarly") {
            None | Some(Value::Null) => 1.0,
            v => {
                let n = conv::js_num(v);
                let n = if n.is_nan() { 0.0 } else { n };
                n.min(4.0).max(-2.0)
            }
        }
    }
    /// the 250 ms interval's first lines: how the words of the speech service in use come
    fn tune(&mut self) {
        let t = SongClock::tuning(&self.model);
        self.song_clock.opts.tune(&t);
        if let Some(d) = self.director.as_mut() {
            d.detector.opts.tune(Detector::tuning(&self.model));
        }
        self.song_clock.opts.early = self.early();
    }

    // ------------------------------------------------------------------ background work
    pub(crate) fn spawn(&mut self, f: impl FnOnce() -> Loaded + Send + 'static) {
        self.busy += 1;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(Loaded::Failed);
            let _ = tx.send(r);
        });
    }
    /// what the background work gave, taken in
    pub(crate) fn poll(&mut self) {
        while let Ok(l) = self.rx.try_recv() {
            self.busy = self.busy.saturating_sub(1);
            self.take(l);
        }
    }
    /// waits for every piece of background work (the indexes, the English, YouTube) and takes it in: for tests and
    /// measuring (the console never waits)
    pub fn settle(&mut self) {
        while self.busy > 0 {
            match self.rx.recv() {
                Ok(l) => {
                    self.busy -= 1;
                    self.take(l);
                }
                Err(_) => break,
            }
        }
    }
    /// work still running in the background
    pub fn busy(&self) -> usize {
        self.busy
    }
    fn take(&mut self, l: Loaded) {
        match l {
            Loaded::Quotes { era, qi, second } if era == self.era => {
                // qi.build(bible).then: the exact index, then the tolerant one, then the English
                let fi = self.fuzzy.clone();
                if let Some(d) = self.director.as_mut() {
                    d.detector.set_quote_index(qi);
                    if let Some(s) = second {
                        d.detector.set_second_look(s);
                    }
                    if let Some(fi) = fi {
                        d.detector.set_fuzzy_quote_index(fi);
                        self.fuzzy_idx = true;
                    }
                }
                if self.fuzzy_idx {
                    self.load_english(None);
                }
            }
            Loaded::Phrases { era, list } if era == self.era => {
                if let (Some(d), true) = (self.director.as_mut(), list.is_array()) {
                    d.detector.set_phrases(&list);
                }
            }
            Loaded::English { era, qe, fe, kept, asked } if era == self.era => {
                if let Some(d) = self.director.as_mut() {
                    d.detector.set_english_quote_index(qe);
                    d.detector.set_english_fuzzy_index(fe);
                    d.english = kept;
                }
                self.en_ready = true;
                if asked < BUILT_IN_EN.len() && !self.en_retried {
                    self.en_retried = true;
                    let at = self.now() + 120000.0;
                    self.timers.push((at, Timer::English));
                }
            }
            Loaded::Db { era, idx } if era == self.db_era => self.db_proc = *idx,
            Loaded::YouTube { to, res } => {
                let mut out = Vec::new();
                self.youtube_answer(to, res, &mut out);
                self.pending.extend(out);
            }
            _ => {}
        }
    }
    fn load_english(&mut self, given: Option<Vec<Arc<Bible>>>) {
        if let (None, Some((qe, fe, kept))) = (&given, self.prebuilt.as_ref().and_then(|p| p.english.clone())) {
            let era = self.era;
            self.take(Loaded::English { era, qe, fe, kept, asked: BUILT_IN_EN.len() });
            return;
        }
        if given.is_none() && self.source.is_none() {
            return;
        }
        let (era, src) = (self.era, self.source.clone());
        self.spawn(move || jobs::english(era, src, given));
    }
    /// the timers that are due
    fn timers_due(&mut self, out: &mut Vec<Act>) {
        let now = self.now();
        let mut due = Vec::new();
        self.timers.retain(|(at, t)| {
            if *at <= now {
                due.push(t.clone());
                false
            } else {
                true
            }
        });
        for t in due {
            match t {
                Timer::English => self.load_english(None),
                Timer::HymnYoutube(key) => {
                    if let Some(i) = self.hymns.iter().position(|h| h.key == key) {
                        if self.hymns[i].song.is_none() && self.hymns[i].matches == 0 {
                            let heard = self.hymns[i].heard.clone();
                            self.hymn_youtube(i, &heard, out);
                        }
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------ the Director's answers
    /// the Director's callbacks, in order: addCard (a card marks the sentence being looked at: cardSeg -> verseSegs),
    /// putOnScreen, warmEnglish
    pub(crate) fn effects(&mut self, out: &mut Vec<Act>) {
        let Some(d) = self.director.as_mut() else { return };
        for e in d.drain() {
            match e {
                Effect::Card(c, info) => {
                    // (a card of the second look does not say that these words were the Bible's: a song's words may have one too)
                    let second = c.match_.as_ref().is_some_and(|m| m.second);
                    if let Some(seg) = self.card_seg.filter(|_| !second) {
                        let s = seg.floor() as i64;
                        let quote = c.source == CardSource::Quote;
                        for list in [Some(&mut self.verse_segs), quote.then_some(&mut self.quote_segs)].into_iter().flatten().filter(|l| !l.contains(&s)) {
                            list.push(s);
                            if list.len() > 40 {
                                list.remove(0);
                            }
                        }
                    }
                    self.top = Some("c".into());
                    out.push(Act::Card(conv::console_card(&c, Some(&info))));
                }
                Effect::Show(r, why) => out.push(Act::Show(conv::vref(&r), why)),
                Effect::Sighted(s) => {
                    if (1..=66).contains(&s.book) {
                        let r = VRef::new(s.book as u8, s.chapter, Some(s.verse), None).lang(if s.lang == aca_quotes::Lang::En { "en" } else { "ar" });
                        out.push(Act::Warm(r, s.lang == aca_quotes::Lang::En));
                    }
                }
            }
        }
    }
    /// clockOn(): Follow the song is on, no Hold, and the clock has the song that is up
    pub(crate) fn clock_on(&self) -> bool {
        self.st_on("songFollow") && !self.hold && self.lyrics.is_some() && self.ly_on.as_ref().is_some_and(|l| self.song_clock.id == Some(l.id))
    }
    /// musicOn(): the band has been playing for 3 s
    pub(crate) fn music_on(&self) -> bool {
        self.music_since != 0.0 && self.now() - self.music_since >= 3000.0
    }
    /// Are these words, a line of a song, being sung? The band plays, and the sentence before that was a song's was heard in
    /// the last minute. (One line alone is not enough: a verse quoted while the piano plays may be a line of a song too. And
    /// not of the same song: many share a line.)
    pub(crate) fn is_sung(&self, line: bool) -> bool {
        line && !self.old && self.music_on() && self.sung_last.is_some_and(|(_, t)| self.now() - t < 60000.0)
    }
    /// the acts waiting (background answers), then these
    fn flush(&mut self, mut acts: Vec<Act>) -> Vec<Act> {
        if self.pending.is_empty() {
            return acts;
        }
        let mut out = std::mem::take(&mut self.pending);
        out.append(&mut acts);
        out
    }

    // ------------------------------------------------------------------ for the program and the tests
    /// the quote index is in, the English quotes are in
    pub fn quotes_ready(&self) -> (bool, bool) {
        let d = self.director.as_ref();
        (d.is_some_and(|d| d.detector.quote_index.is_some()), self.en_ready)
    }
    pub fn lyrics_ready(&self) -> bool {
        self.lines.is_some()
    }
    /// the song on the screen, as these rules know it
    pub fn song_up(&self) -> Option<&LyOn> {
        self.ly_on.as_ref()
    }
    pub fn patterns(&self) -> Option<&SongPatterns> {
        self.patterns.as_deref()
    }
    /// handleVideos alone (tests/hymns.rs compares it with the page's): its acts, with a `Post("timer", key)` for each
    /// hymn card that will ask YouTube in 1.5 s; our videos mentioned; whether a hymn was named
    #[doc(hidden)]
    pub fn hymns_heard(&mut self, text: &str, now: f64) -> (Vec<Act>, Vec<String>, bool) {
        self.set_now(now);
        let n0 = self.timers.len();
        let mut out = Vec::new();
        let (found, named) = self.handle_videos(text, None, &mut out);
        for (_, t) in &self.timers[n0..] {
            if let Timer::HymnYoutube(k) = t {
                out.push(Act::Post("timer".into(), Value::String(format!("h:{k}"))));
            }
        }
        (out, found.into_iter().map(|m| m.video.id).collect(), named)
    }
}

impl Brain for AutoBrain {
    fn bible(&mut self, ar: Arc<Bible>, fuzzy: Option<Arc<FuzzyQuoteIndex>>) {
        self.poll();
        // the same Bible again with its tolerant index (built after the Bible is in): only that is new
        if self.director.is_some() && self.ar.as_ref().is_some_and(|a| Arc::ptr_eq(a, &ar)) {
            if fuzzy.is_some() && !self.fuzzy_idx {
                self.fuzzy = fuzzy;
                let qi_in = self.director.as_ref().is_some_and(|d| d.detector.quote_index.is_some());
                if qi_in {
                    let fi = self.fuzzy.clone();
                    if let (Some(d), Some(fi)) = (self.director.as_mut(), fi) {
                        d.detector.set_fuzzy_quote_index(fi);
                    }
                    self.fuzzy_idx = true;
                    self.load_english(None);
                }
            }
            return;
        }
        self.era += 1;
        self.fuzzy_idx = false;
        self.en_ready = false;
        self.en_retried = false;
        self.timers.retain(|(_, t)| *t != Timer::English);
        let quotes = self.st_on("catchQuotes");
        let mut det = Detector::new(ar.clone(), DetectorOpts { quotes, ..DetectorOpts::default() });
        // (the speech model in use may be known already: the 'speech' event often comes before the Bible. The page's 250 ms
        //  interval gave whatever detector there was the model's tuning, app.js 2186-2187; speech_model only tunes one that
        //  exists, so a Detector made later — at the start, or for another Arabic Bible — would have kept no short runs)
        det.opts.tune(Detector::tuning(&self.model));
        let c = self.clock.clone();
        let now: aca_director::Clock = Arc::new(move || c.now());
        let mut d = Director::new(ar.clone(), det, DirectorOpts { settings: Settings::new(self.settings.clone()), english: Vec::new(), now: Some(now) });
        d.hold = self.hold;
        if let Some(s) = &self.last_screen {
            let kind = s.get("type").and_then(Value::as_str).unwrap_or("").to_string();
            let r = s.get("ref").and_then(VRef::from_json).map(|r| conv::show_ref(&r));
            d.on_screen(&kind, r, false);
            d.drain();
        }
        self.director = Some(d);
        self.ar = Some(ar.clone());
        self.fuzzy = fuzzy;
        self.next_dtick = self.now() + 1000.0;
        if let Some(src) = self.source.clone() {
            let era = self.era;
            self.spawn(move || jobs::phrases(era, src));
        }
        let era = self.era;
        match self.prebuilt.as_ref().map(|p| (p.quotes.clone(), p.second.clone())) {
            Some((qi, second)) => self.take(Loaded::Quotes { era, qi, second }),
            None => self.spawn(move || jobs::quotes(era, ar)),
        }
    }
    fn english(&mut self, bibles: Vec<Arc<Bible>>) {
        self.poll();
        self.load_english(Some(bibles));
    }
    fn phrases(&mut self, list: &Value) {
        self.poll();
        // loadPhrases(list): an array from the 'phrases' event; nothing given: asked of the server
        if list.is_null() {
            if let (Some(src), true) = (self.source.clone(), self.director.is_some()) {
                let era = self.era;
                self.spawn(move || jobs::phrases(era, src));
            }
            return;
        }
        if let (Some(d), true) = (self.director.as_mut(), list.is_array()) {
            d.detector.set_phrases(list);
        }
    }
    fn ready(&self) -> (bool, bool) {
        match &self.director {
            None => (true, true),
            Some(d) => (d.detector.quote_index.is_some(), self.en_ready),
        }
    }
    fn settings(&mut self, s: &Value) {
        self.poll();
        if s.is_object() {
            self.settings = s.clone();
        }
        let quotes = self.st_on("catchQuotes");
        let st = Settings::new(self.settings.clone());
        if let Some(d) = self.director.as_mut() {
            d.settings = st;
            d.detector.opts.quotes = quotes;
        }
        self.song_clock.opts.early = self.early();
    }
    fn speech_model(&mut self, model: &str) {
        if self.model != model {
            self.model = model.to_string();
            self.tune();
        }
    }
    fn hold(&mut self, on: bool) {
        self.hold = on;
        if let Some(d) = self.director.as_mut() {
            d.hold = on;
        }
    }
    fn show(&mut self, r: &VRef, why: &str) -> Option<VRef> {
        self.poll();
        let Some(d) = self.director.as_mut() else {
            // (the rules are not made yet: put up as they would put it up by hand)
            let mut x = r.clone();
            x.verse?;
            if x.is_long() || x.verse_end.is_some_and(|e| Some(e) <= x.verse) {
                x.verse_end = None;
            }
            return Some(x);
        };
        r.verse?;
        let why = if why.is_empty() { "operator" } else { why };
        let shown = d.show(conv::show_ref(r), Some(why));
        let mut rest = Vec::new();
        for e in d.drain() {
            if !matches!(e, Effect::Show(..)) {
                d.effects.push(e);
            }
        }
        self.effects(&mut rest);
        self.pending.extend(rest);
        shown.map(|s| conv::vref(&s))
    }
    fn note_card(&mut self, c: &CCard) {
        // (a card the Director made was noted by it already: the console gives every card here)
        if c.auto.is_some() {
            return;
        }
        self.poll();
        self.top = Some("c".into());
        if let Some(d) = self.director.as_mut() {
            d.note_card(&conv::director_card(c));
        }
    }
    fn screen(&mut self, s: &Value, now: f64) -> Vec<Act> {
        self.set_now(now * 1000.0);
        self.poll();
        let mut out = Vec::new();
        self.on_screen_state(s, &mut out);
        self.sing_screen(s, &mut out);
        self.flush(out)
    }
    fn final_text(&mut self, text: &str, late: bool, seg: Option<f64>, now: f64) -> Heard {
        self.set_now(now);
        self.poll();
        let text = text.trim();
        let mut out = Vec::new();
        if text.is_empty() || self.director.is_none() {
            return Heard { acts: self.flush(out), ..Heard::default() };
        }
        // (hymns first: a hymn named in the sentence makes its verse-like words its name, not a verse quoted)
        let mut hymn = Vec::new();
        let (videos, named) = self.handle_videos(text, seg, &mut hymn);
        let top = self.top.clone();
        // (and the song these words are a line of, before the verse rules look at them: a verse that is being sung stays a card)
        let line = if late || self.ly_on.is_some() { None } else { self.lines.as_mut().and_then(|l| l.heard(text, now, false)) };
        let sung = self.is_sung(line.is_some());
        self.card_seg = seg;
        let r = match self.director.as_mut() {
            Some(d) => {
                d.sung = sung;
                d.final_(text, late, seg, if named { Some(FinalOpts { hymn: true }) } else { None })
            }
            None => Default::default(),
        };
        let mut verse = Vec::new();
        self.effects(&mut verse);
        self.card_seg = None;
        // (a verse and a song in the same words have their cards both, the one likelier meant on top: a hymn that was named, a
        //  song that is being sung, else the verse)
        let quote = verse.iter().any(|a| matches!(a, Act::Card(_)));
        let hymn_first = quote && named && !verse.iter().any(|a| matches!(a, Act::Show(..)));
        if hymn_first {
            self.top = top;
        }
        let mut song = Vec::new();
        if !late {
            self.lyrics_heard(text, seg, &r, line, &mut song);
            self.sing_heard(text, seg, true, &mut song);
        }
        let order = if hymn_first {
            [verse, hymn, song]
        } else if quote && !sung && song.iter().any(|a| matches!(a, Act::SongCard(_) | Act::SongsCard(_))) {
            self.top = Some("c".into());
            [hymn, song, verse]
        } else {
            [hymn, verse, song]
        };
        out.extend(order.into_iter().flatten());
        let found = r.found.iter().map(|c| conv::console_card(c, None)).collect();
        let videos = videos.iter().map(|m| conv::vid_of(&m.video, self.vids.get(&m.video.id))).collect();
        Heard { found, videos, acts: self.flush(out) }
    }
    fn interim(&mut self, text: &str, seg: Option<f64>, now: f64) -> Vec<Act> {
        self.set_now(now);
        self.poll();
        let mut out = Vec::new();
        if self.director.is_none() || text.is_empty() {
            return self.flush(out);
        }
        let sung = self.is_sung(self.lines.as_ref().is_some_and(|l| l.partly(now)));
        self.card_seg = seg;
        if let Some(d) = self.director.as_mut() {
            d.sung = sung;
            d.interim(text, seg);
        }
        self.effects(&mut out);
        self.card_seg = None;
        self.song_words(text, &mut out);
        self.hymn_early(text, seg, &mut out);
        self.song_card_early(text, seg, &mut out);
        self.sing_heard(text, seg, false, &mut out);
        self.flush(out)
    }
    fn ticks(&self) -> bool {
        self.director.is_some() || self.busy > 0 || !self.timers.is_empty() || !self.pending.is_empty() || self.song_clock.id.is_some()
    }
    fn tick(&mut self, now: f64) -> Vec<Act> {
        self.set_now(now);
        self.poll();
        let mut out = Vec::new();
        self.timers_due(&mut out);
        // (a screen that moved on at the end of a verse goes back when nothing follows: the rules look once a second)
        if self.director.is_some() && now >= self.next_dtick {
            self.next_dtick = if now - self.next_dtick > 1000.0 { now + 1000.0 } else { self.next_dtick + 1000.0 };
            if let Some(d) = self.director.as_mut() {
                d.tick();
            }
            self.effects(&mut out);
        }
        // every 250 ms: the tuning for the speech model in use, the slider, and the song clock
        self.tune();
        if self.clock_on() {
            if let Some(m) = self.song_clock.tick(now / 1000.0) {
                if let Some(id) = self.ly_on.as_ref().map(|l| l.id) {
                    self.clock_show(id, m.to as i64, m.why, &mut out);
                }
            }
        }
        self.sing_tick(now, &mut out);
        self.flush(out)
    }
    fn music(&mut self, level: &Value, now: f64) {
        self.set_now(now);
        let m = level.get("music").map(|v| conv::js_num(Some(v))).filter(|m| !m.is_nan());
        self.music_since = if m.is_some_and(|m| m >= 0.5) { if self.music_since != 0.0 { self.music_since } else { now } } else { 0.0 };
        self.song_clock.music(m, now / 1000.0);
        self.sing_music(m, now);
    }
    fn reset(&mut self) {
        if let Some(d) = self.director.as_mut() {
            d.detector.reset();
        }
        if let Some(m) = self.matcher.as_mut() {
            m.reset();
        }
    }
    fn playlists(&mut self, videos: &[Vid]) {
        self.poll();
        self.vids.clear();
        for v in videos {
            if !self.vids.contains_key(&v.id) {
                self.vids.insert(v.id.clone(), v.clone());
            }
        }
        let all: Vec<aca_songs::Video> = self.vids.values().map(Vid::song_video).collect();
        if all.is_empty() {
            self.matcher = None;
            self.mine = None;
        } else {
            self.matcher = Some(VideoMatcher::new(all.clone(), None));
            self.mine = Some(SongIndex::new(all));
        }
    }
    fn video_db(&mut self, index: Arc<SongIndex>) {
        self.poll();
        self.db_ids = index.videos.iter().map(|v| v.id.clone()).collect();
        self.db_era += 1;
        let (era, videos) = (self.db_era, index.videos.clone());
        self.db = index;
        self.spawn(move || jobs::db(era, videos));
    }
    fn lyrics(&mut self, songs: Arc<Lyrics>, slides: Arc<FuzzyQuoteIndex>, passes: &Value) {
        self.poll();
        let titles: Vec<&str> = songs.songs.iter().map(|s| s.title.as_str()).collect();
        self.lines = Some(SongLines::new(Slides(slides), &titles, None));
        self.lyrics = Some(songs);
        self.sing = singing::Singing::default();
        self.song_patterns(Some(passes));
    }
    fn church_passes(&mut self, passes: &Value) {
        self.church_passes = Some(passes.clone());
        self.song_patterns(None);
    }
    fn voice_video(&mut self, text: &str) -> Option<Vid> {
        let m = self.matcher.as_ref()?;
        let words: Vec<String> = normalize(&format!("ترنيمة {text}")).split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect();
        let hit = m.match_words(&words, 0).into_iter().next()?;
        let v = conv::vid_of(&hit.video, self.vids.get(&hit.video.id));
        // playVideo(m.video); addVideoCard(m): its card too (it comes with the acts of the next call: the next tick)
        let note = format!("Heard: “{}”", hit.phrase)
            + if self.st_on("videoAutoPlay") && !hit.sure {
                if hit.invited {
                    " (not heard clearly enough to play by itself)"
                } else {
                    " (said, but not announced as a hymn we are about to sing, so it did not play by itself: press Play)"
                }
            } else {
                ""
            };
        let now = self.now();
        self.video_notes.insert(v.id.clone(), note.clone());
        self.top = Some(format!("v:{}", v.id));
        self.pending.push(Act::VideoCard(json!({ "key": format!("v:{}", v.id), "op": "new", "video": conv::vid_json(&v), "phrase": hit.phrase,
            "note": note, "sure": hit.sure, "invited": hit.invited, "cued": hit.cued, "time": now })));
        Some(v)
    }
    fn voice_verse(&mut self, text: &str) -> Option<VRef> {
        self.poll();
        // (fuzzyIdx: set once the exact index is in)
        if !self.fuzzy_idx {
            return None;
        }
        let words = qtokens(text);
        let d = self.director.as_ref()?;
        let q = d
            .detector
            .quote_index
            .as_ref()
            .and_then(|qi| qi.query(&words))
            .or_else(|| self.fuzzy.as_ref().and_then(|fi| fi.query(&words, 0, None, None)))?;
        if !(1..=66).contains(&q.book) {
            return None;
        }
        Some(VRef::new(q.book as u8, q.chapter, Some(q.verse), None).lang("ar"))
    }
    fn voice_song(&mut self, text: &str) -> Option<(i64, usize)> {
        let lyrics = self.lyrics.clone()?;
        let words: Vec<String> = normalize(text).split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect();
        let hit = self.lines.as_mut()?.named(&words, true)?;
        let s = lyrics.songs.get(usize::try_from(hit.song).ok()?)?;
        Some((s.id, usize::try_from(hit.slide).unwrap_or(0)))
    }
    fn card_gone(&mut self, key: &str, top: Option<&str>) {
        self.poll();
        self.forget_card(key);
        self.top = top.map(str::to_string);
    }
    fn cards_cleared(&mut self) {
        self.poll();
        self.video_notes.clear();
        self.hymns.clear();
        self.hymn_pending = None;
        self.song_cards.clear();
        self.ly_card_el.clear();
        self.top = None;
    }
    fn voice_hymn(&mut self, text: &str, found: &[Vid]) -> Vec<Act> {
        self.poll();
        let mut out = Vec::new();
        if found.is_empty() {
            return self.flush(out);
        }
        let words: Vec<String> = normalize(text).split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect();
        // (its song, when the title is one of Tasbe7na's: songLines.named(words, true))
        let hit = if self.lyrics.is_some() { self.lines.as_mut().and_then(|l| l.named(&words, true)) } else { None };
        let sg = hit.and_then(|h| self.song_at(h.song).map(|s| (s, h.slide)));
        let matches = found.iter().map(|v| TitleMatch { video: v.song_video(), score: 0.0, said: String::new(), whole: false }).collect();
        let a = HymnHit { kind: "cue", heard: text.to_string(), matches, close: false, named: true, titled: false, strong: false, repeat: false, words };
        self.add_songs_card(&a, sg, "phone", &mut out);
        self.flush(out)
    }
    fn lyrics_gone(&mut self) {
        self.poll();
        self.lyrics = None;
        self.lines = None;
    }
}

impl AutoBrain {
    /// what the rules kept of a card that is gone (its note, its hymn card, the song it was the card of)
    fn forget_card(&mut self, key: &str) {
        if let Some(id) = key.strip_prefix("v:") {
            self.video_notes.remove(id);
        } else if let Some(k) = key.strip_prefix("h:") {
            self.hymns.retain(|h| h.key != k);
            if self.hymn_pending.as_deref() == Some(k) {
                self.hymn_pending = None;
            }
            self.ly_card_el.retain(|_, c| *c != LyCard::Hymn(k.to_string()));
        } else if let Some(id) = key.strip_prefix("l:").and_then(|x| x.parse::<i64>().ok()) {
            if self.ly_card_el.get(&id) == Some(&LyCard::Song) {
                self.ly_card_el.remove(&id);
            }
            self.song_cards.remove(&id);
        }
    }
}

/// a whole number of the screen's JSON
pub(crate) fn int(v: Option<&Value>) -> Option<i64> {
    num(v)
}

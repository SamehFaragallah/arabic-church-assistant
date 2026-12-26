//! `FuzzyQuoteIndex` (engine.js 1157-1368): forgiving quote matching, which finds the verse even when the speech engine
//! got several words wrong ("أنه هكذا أحبب له العالم حسب بدء ابنه الوحيد" -> John 3:16). Rare words that the spoken words
//! and a verse share pick the candidates; then the words are lined up in order, allowing small spelling slips. Also the
//! forgiving search of the search boxes (`search`).
//!
//! The soft words are kept once each (a number per word, in the order they first came, as the JS Map's keys), the
//! items' words as numbers.

use crate::index::{QuoteMatch, Tokenizer, VerseRef};
use crate::words::{Align, AlignOpts, EN_LITTLE, Idle, Step, align_steps, align_weighted, idle_words, is_quote_intro, js_log, quote_eq, soft, spoken, without_note};
use aca_text::util::jlen;
use aca_text::{Bible, lev_max, parse_number};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

/// `o` of query: { minWords, minFresh, minScore } in place of the index's own (the song lines ask with less: SongLines)
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct QueryOpts {
    pub min_words: Option<usize>,
    pub min_fresh: Option<i64>,
    pub min_score: Option<f64>,
}

/// `o` of search: { limit, need (words an item must have), needRatio (0.6: of the words, past allUpTo), allUpTo (2: every
/// word up to that many), typing (false: the last word is not half typed), pool }
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SearchOpts {
    pub limit: Option<usize>,
    pub need: Option<usize>,
    pub need_ratio: Option<f64>,
    pub all_up_to: Option<usize>,
    pub typing: Option<bool>,
    pub pool: Option<usize>,
}

/// One item search() found: { id: [a, b, c], at, matched, of, sim (0 to 1), order (0 to 1) }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub at: usize,
    pub id: [i64; 3],
    pub matched: usize,
    pub of: usize,
    pub sim: f64,
    pub order: f64,
}

/// A word without the particle joined to it in front, «و» or «ف», and an «ل» or «ب» after that: «فليس» is «ليس», «ولطيور» is
/// «طيور». None: it has none, or hardly a word is left.
fn without_particle(w: &str) -> Option<&str> {
    let r = w.strip_prefix(['و', 'ف']).filter(|r| jlen(r) >= 3)?;
    Some(r.strip_prefix(['ل', 'ب']).filter(|x| jlen(x) >= 4).unwrap_or(r))
}

/// The words said, as the index asks with them (`FuzzyQuoteIndex::hear`)
#[derive(Debug, Clone)]
pub struct Heard {
    /// as they were given (qtokens, enTokens)
    pub words: Vec<String>,
    /// which of them may be passed over (None: the old rules)
    pub idle: Option<Idle>,
    soft: Vec<String>,
    /// each with the one and the two after it, made soft as one word (AlignOpts.wj)
    joined: Vec<[String; 2]>,
    /// each without its «و» or «ف» in front, "" when it has none (AlignOpts.bare)
    bare: Vec<String>,
    /// a particle more or less makes no other word (`FuzzyQuoteIndex::suited`)
    loose: bool,
}
impl Heard {
    pub fn loosely(self) -> Heard {
        Heard { loose: true, ..self }
    }
    /// where word i was said again last (itself: it was not)
    fn again(&self, i: usize) -> usize {
        self.idle.as_ref().map_or(i, |x| x.again[i])
    }
    fn opts(&self, little: Option<&'static HashSet<String>>) -> AlignOpts<'_> {
        AlignOpts { joins: true, wj: Some(&self.joined), little, swaps: false, idle: self.idle.as_ref(), bare: self.idle.as_ref().map(|_| self.bare.as_slice()) }
    }
}
/// How much of a verse is in the words said (`FuzzyQuoteIndex::told`)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Told {
    /// its words said, of how many
    pub n: i64,
    pub len: i64,
    /// the first and the last of the words said that are its (where they are close together)
    #[serde(skip)]
    pub first: usize,
    #[serde(skip)]
    pub last: usize,
    /// how many of its words there this sentence said
    pub new: i64,
    /// its words said in pieces of two or more in a row, in any order, and what they weigh
    pub pieces: i64,
    pub pieces_w: f64,
    /// the words said, from the first to the last that is its (soft), and how many of its words those are
    #[serde(skip)]
    pub words: Vec<String>,
    #[serde(skip)]
    pub run: i64,
    /// half of it or more was said, word for word, and it stands in two, three or four places with these words: any of them
    /// is right (`Detector::either`)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub either: bool,
    /// how many words were said after it; and whether nothing was (fillers aside), so the next word may still be another verse's
    #[serde(skip)]
    pub after: usize,
    #[serde(skip)]
    pub open: bool,
}

/// «اسمه», «اسمها»
static NAMES: LazyLock<[String; 2]> = LazyLock::new(|| ["اسمه", "اسمها"].map(soft));

#[derive(Default)]
struct Sims {
    /// the soft words of the index when search() first ran (the JS takes them once)
    vocab: Option<usize>,
    /// each word's items kept for the next searches (24 at most, the oldest let go first)
    kept: IndexMap<String, Arc<IndexMap<u32, f64>>>,
}

pub struct FuzzyQuoteIndex {
    tokenize: Tokenizer,
    ids: Vec<[i64; 3]>,
    /// the soft words of each item: words[toks[tok_at[i]..tok_at[i + 1]]]
    toks: Vec<u32>,
    tok_at: Vec<u32>,
    /// the items that end with a note, and how many of their words come before it (`without_note`)
    noted: HashMap<u32, usize>,
    /// soft word -> its number; words: number -> soft word (in the order they first came)
    word_id: HashMap<String, u32>,
    words: Vec<String>,
    /// (each word) a number, «خمسة», «وعشرين», «مئة»: many verses are lists of them, and talk is full of them
    number: Vec<bool>,
    /// (the Arabic Bible's) the words with a particle joined to them, without it, as they are written (`suited`)
    plain: HashMap<u32, Vec<String>>,
    /// postings: number -> the items that have the word (each once)
    post: Vec<Vec<u32>>,
    ready: bool,
    n: usize,
    pub min_cand: f64,
    pub min_words: usize,
    /// words of the match from what was just said (newFrom on): song lines take 1
    pub min_fresh: i64,
    pub min_dense: f64,
    pub min_score: f64,
    /// (the Arabic Bible's: 14, see build())
    pub min_block_w: f64,
    little: Option<&'static HashSet<String>>,
    sims: Mutex<Sims>,
}

/// Sums by item (a map from its number, faster: thousands of items share a word), in the order the items came. Kept from one
/// look to the next.
#[derive(Default)]
struct Tally {
    /// the look an item's sum is of
    look: Vec<u32>,
    now: u32,
    sum: Vec<f64>,
    ids: Vec<u32>,
}
impl Tally {
    fn begin(&mut self, n: usize) {
        if self.look.len() < n || self.now == u32::MAX {
            (self.look, self.sum, self.now) = (vec![0; n], vec![0.0; n], 0);
        }
        self.now += 1;
        self.ids.clear();
    }
    fn add(&mut self, id: u32, x: f64) {
        let i = id as usize;
        if self.look[i] == self.now {
            self.sum[i] += x;
        } else {
            (self.look[i], self.sum[i]) = (self.now, x);
            self.ids.push(id);
        }
    }
    fn of(&self, id: u32) -> f64 {
        if self.look[id as usize] == self.now { self.sum[id as usize] } else { 0.0 }
    }
}
thread_local! {
    static TALLIES: std::cell::Cell<Option<Box<[Tally; 3]>>> = const { std::cell::Cell::new(None) };
}

impl Default for FuzzyQuoteIndex {
    fn default() -> Self {
        FuzzyQuoteIndex::new(Tokenizer::Arabic)
    }
}

impl FuzzyQuoteIndex {
    /// tokenize: enTokens for English (the words are their own soft form there); qtokens (Arabic) unless said
    pub fn new(tokenize: Tokenizer) -> FuzzyQuoteIndex {
        let mut fi = FuzzyQuoteIndex {
            tokenize,
            ids: Vec::new(),
            toks: Vec::new(),
            tok_at: vec![0],
            noted: HashMap::new(),
            word_id: HashMap::new(),
            words: Vec::new(),
            number: Vec::new(),
            plain: HashMap::new(),
            post: Vec::new(),
            ready: false,
            n: 0,
            min_cand: 9.0,
            min_words: 4,
            min_fresh: 3,
            min_dense: 0.5,
            min_score: 15.0,
            min_block_w: 0.0,
            little: None,
            sims: Mutex::new(Sims::default()),
        };
        // English has fewer rare words in a short quote ("for", "so", "the" tell no verse apart): a verse is looked at
        // with less in common. ("Forgot so love the world" shares only "love" and "world" with John 3:16, 8.9; plain talk
        // stayed clear.)
        if tokenize == Tokenizer::English {
            fi.min_cand = 8.0;
            fi.little = Some(&EN_LITTLE);
        }
        fi
    }
    pub fn tokenizer(&self) -> Tokenizer {
        self.tokenize
    }
    pub fn size(&self) -> usize {
        self.ids.len()
    }
    pub fn ready(&self) -> bool {
        self.ready
    }
    /// N: the items
    pub fn n(&self) -> usize {
        self.n
    }
    pub fn ids(&self) -> &[[i64; 3]] {
        &self.ids
    }
    /// the soft words of item `at`
    pub fn toks(&self, at: usize) -> Vec<&str> {
        let (s, e) = (self.tok_at[at] as usize, self.tok_at[at + 1] as usize);
        self.toks[s..e].iter().map(|&t| self.words[t as usize].as_str()).collect()
    }
    pub fn build(&mut self, bible: &Bible) {
        // The Arabic Bible: a quote heard with words differently has to have a stretch said in the verse's order that
        // weighs 14 or more, or be most of the verse. (5 Dec evening at church: 27 of 65 quote cards were sermon talk that
        // shared a few common words with a verse, «من أجل هذا», «هذه المرأة», «اتنين وعشرين»; all but 3 weighed less than
        // 14 in a row. The real quotes that weighed less: a paraphrase of 1 Corinthians 15:53 and «الرجل السالك بكماله …
        // طوبى لبنيه», 4 of a 6-word verse, which coverage keeps. On 4 Dec it took 14 more such cards and one paraphrase.)
        if self.tokenize == Tokenizer::Arabic {
            self.min_block_w = 14.0;
        }
        let mut list = Vec::new();
        for b in 1..=66i64 {
            for c in 1..=bible.chapter_count(b) {
                for v in 1..=bible.verse_count(b, c) {
                    list.push((b, c, v, bible.verse(b, c, v).unwrap_or("")));
                }
            }
        }
        self.build_from(list);
    }
    /// any texts, as [a, b, c, text] (the slides of the songs: song, slide, 0); query() gives them back as book, chapter,
    /// verse
    pub fn build_from<'a, I: IntoIterator<Item = (i64, i64, i64, &'a str)>>(&mut self, list: I) {
        let mut have: Vec<u32> = Vec::new(); // (the words of this item already posted: new Set(toks))
        for (b, c, v, txt) in list {
            let id = self.ids.len() as u32;
            self.ids.push([b, c, v]);
            have.clear();
            for raw in self.tokenize.tokens(txt) {
                let t = soft(&raw);
                if t.is_empty() {
                    continue;
                }
                let k = match self.word_id.get(&t) {
                    Some(&k) => k,
                    None => {
                        let k = self.words.len() as u32;
                        self.word_id.insert(t.clone(), k);
                        self.words.push(t);
                        let bare = raw.strip_prefix('و').unwrap_or(&raw);
                        self.number.push(!bare.starts_with("ال") && parse_number(&[bare.to_string()], 0).is_some_and(|n| n.value >= 2));
                        self.post.push(Vec::new());
                        k
                    }
                };
                if let Some(p) = without_particle(&raw).filter(|_| self.min_block_w > 0.0) {
                    let list = self.plain.entry(k).or_default();
                    if !list.iter().any(|x| x == p) {
                        list.push(p.to_string());
                    }
                }
                self.toks.push(k);
                if !have.contains(&k) {
                    have.push(k);
                    self.post[k as usize].push(id);
                }
            }
            self.tok_at.push(self.toks.len() as u32);
            let own = without_note(txt);
            if own.len() < txt.len() {
                self.noted.insert(id, self.tokenize.tokens(own).iter().filter(|x| !soft(x).is_empty()).count());
            }
        }
        self.n = self.ids.len();
        for p in &mut self.post {
            p.shrink_to_fit();
        }
        self.toks.shrink_to_fit();
        if let Ok(mut s) = self.sims.lock() {
            *s = Sims::default();
        }
        self.ready = true;
    }
    fn idf_of(&self, k: u32) -> f64 {
        js_log(self.n as f64 / self.post[k as usize].len() as f64)
    }
    pub fn idf(&self, t: &str) -> f64 {
        match self.word_id.get(t) {
            Some(&k) => self.idf_of(k),
            None => js_log(self.n as f64),
        }
    }
    /// The items that have the soft word `t`, each once, in the order they were added (`ix.post.get(t)`; the song lines
    /// read it through aca-songs' `SlideIndex`). None when no item has it.
    pub fn post_of(&self, t: &str) -> Option<&[u32]> {
        self.word_id.get(t).and_then(|&k| self.post.get(k as usize)).map(Vec::as_slice)
    }

    /// A forgiving search for the search boxes (8 Dec 2026, the user: «more lenient searching: «ص» and «س», «ك» and «ق»,
    /// «ز» and «ذ», «ط» and «ت»… word inversion or words in different order», and «يا ابانا حمدن ليك حبتا في» that found
    /// nothing for the slide «يا ابانا حمدا ليك اقبل حبنا فى يسوع»). The words typed, made soft (those letters as one, the
    /// hamzas, ة ه, ى ي, the vowels inside a word), each against every word of the index, a letter or two different by
    /// its length, the last one also as the start of a word (still being typed). An item needs most of them, in any
    /// order. It ranks by how many it has, then how many follow each other as typed, then how closely they are spelt.
    /// Spoken forms count as written ones («محلى» for «ما أحلى»).
    pub fn search(&self, text: &str, o: &SearchOpts) -> Vec<SearchHit> {
        if !self.ready {
            return Vec::new();
        }
        let q: Vec<String> = spoken(&self.tokenize.tokens(text)).iter().map(|x| soft(x)).filter(|t| jlen(t) >= 2).collect();
        if q.is_empty() {
            return Vec::new();
        }
        let n = q.len();
        let mut found: IndexMap<u32, (usize, f64, Vec<bool>)> = IndexMap::new();
        let mut sims = match self.sims.lock() {
            Ok(s) => s,
            Err(p) => p.into_inner(),
        };
        let vocab = *sims.vocab.get_or_insert(self.words.len());
        for (ti, t) in q.iter().enumerate() {
            let last = ti == n - 1 && o.typing != Some(false);
            let tl = jlen(t);
            let max = if tl >= 7 { 2 } else if tl >= 3 { 1 } else { 0 };
            let key = if last { format!("{t}…") } else { t.clone() };
            let best = match sims.kept.get(&key) {
                Some(b) => b.clone(),
                None => {
                    let mut best: IndexMap<u32, f64> = IndexMap::new();
                    for (k, w) in self.words[..vocab].iter().enumerate() {
                        let wl = jlen(w);
                        let mut sim = 0.0;
                        if w == t {
                            sim = 1.0;
                        } else if max != 0 && (wl as i64 - tl as i64).abs() <= max {
                            let d = lev_max(t, w, max);
                            if d > 0 {
                                sim = 1.0 - d as f64 / tl.max(wl) as f64;
                            }
                        }
                        if sim == 0.0 && last && tl >= 3 && wl > tl && w.starts_with(t.as_str()) {
                            sim = 0.8;
                        }
                        if sim < 0.6 {
                            continue;
                        }
                        for &id in &self.post[k] {
                            if !best.get(&id).is_some_and(|&b| b >= sim) {
                                best.insert(id, sim);
                            }
                        }
                    }
                    let best = Arc::new(best);
                    sims.kept.insert(key, best.clone());
                    if sims.kept.len() > 24 {
                        sims.kept.shift_remove_index(0);
                    }
                    best
                }
            };
            for (&id, &sim) in best.iter() {
                let f = found.entry(id).or_insert_with(|| (0, 0.0, vec![false; n]));
                f.0 += 1;
                f.1 += sim;
                f.2[ti] = true;
            }
        }
        drop(sims);
        let need = match o.need {
            Some(x) => n.min(x),
            None => {
                let up_to = o.all_up_to.filter(|&x| x != 0).unwrap_or(2);
                if n <= up_to { n } else { (n as f64 * o.need_ratio.filter(|&x| x != 0.0 && !x.is_nan()).unwrap_or(0.6)).ceil() as usize }
            }
        };
        let mut out: Vec<(SearchHit, Vec<bool>)> = Vec::new();
        for (&at, f) in &found {
            if f.0 >= need {
                let id = self.ids[at as usize];
                out.push((SearchHit { at: at as usize, id, matched: f.0, of: n, sim: f.1 / n as f64, order: 0.0 }, f.2.clone()));
            }
        }
        out.sort_by(|a, b| b.0.matched.cmp(&a.0.matched).then(b.0.sim.partial_cmp(&a.0.sim).unwrap_or(std::cmp::Ordering::Equal)));
        out.truncate(o.pool.filter(|&x| x != 0).unwrap_or(2000));
        for (r, each) in &mut out {
            r.order = self.in_order(&q, r.at, each);
        }
        let tl = |at: usize| self.tok_at[at + 1] - self.tok_at[at];
        out.sort_by(|a, b| {
            b.0.matched
                .cmp(&a.0.matched)
                .then((b.0.order + b.0.sim).partial_cmp(&(a.0.order + a.0.sim)).unwrap_or(std::cmp::Ordering::Equal))
                .then(tl(a.0.at).cmp(&tl(b.0.at)))
        });
        out.truncate(o.limit.filter(|&x| x != 0).unwrap_or(50));
        out.into_iter().map(|x| x.0).collect()
    }
    /// of the words typed, how many follow the one before them in the item as typed: right after it 1, a word or two
    /// later ½. Each word may be in the item more than once (or look like several of its words: «حبتا» like «حبك» and
    /// «حبنا»): the places that make the best run are taken.
    fn in_order(&self, q: &[String], at: usize, each: &[bool]) -> f64 {
        if q.len() < 2 {
            return 1.0;
        }
        let toks: Vec<&str> = self.toks(at).into_iter().filter(|t| jlen(t) >= 2).collect();
        let near = |t: &str, w: &str| {
            let tl = jlen(t);
            w == t || (tl >= 3 && lev_max(t, w, if tl >= 7 { 2 } else { 1 }) >= 0) || (tl >= 3 && jlen(w) > tl && w.starts_with(t))
        };
        let mut prev: Option<Vec<(i64, f64)>> = None; // place in the item -> the best run ending there
        for (i, qi) in q.iter().enumerate() {
            let mut cur: Vec<(i64, f64)> = Vec::new();
            let carry = prev.as_ref().map_or(0.0, |p| p.iter().map(|x| x.1).fold(f64::NEG_INFINITY, f64::max));
            if each[i] {
                for (p, w) in toks.iter().enumerate() {
                    if !near(qi, w) {
                        continue;
                    }
                    let mut s = carry;
                    if let Some(prev) = &prev {
                        for &(pp, sc) in prev {
                            let g = p as i64 - pp;
                            let b = if g == 1 { 1.0 } else if g > 1 && g <= 3 { 0.5 } else { 0.0 };
                            if sc + b > s {
                                s = sc + b;
                            }
                        }
                    }
                    cur.push((p as i64, s));
                }
            }
            prev = Some(if cur.is_empty() { vec![(-9, carry)] } else { cur }); // (a word not there: the run goes on without it)
        }
        prev.map_or(0.0, |p| p.iter().map(|x| x.1).fold(f64::NEG_INFINITY, f64::max)) / (q.len() - 1) as f64
    }

    /// words: qtokens of what was just said. Returns the best verse or None.
    /// prefer: the chapter being preached (book, chapter); o: { minWords, minFresh, minScore } in place of the index's own
    pub fn query<S: AsRef<str>>(&self, words: &[S], new_from: usize, prefer: Option<(i64, i64)>, o: Option<&QueryOpts>) -> Option<QuoteMatch> {
        self.look(&self.prepare(words, None), new_from, prefer, o)
    }
    /// The words said, made ready to be asked about as verses are really said (`quote`, `quote_in`, `told`), for the Detector
    /// since 23 Dec 2026. `query` is the old rule, which the songs and the search boxes keep. Three things are new: the words
    /// that may be passed over (`idle_words`) part nothing and count for nothing; a «و» or «ف» in front makes no other word;
    /// and a word far from the rest, which only happens to be in the verse too, does not spread the quote out until it is no
    /// quote. («أباد بالموت ذاك الذي له إيه سلطان الموت», 19 Dec at church: Hebrews 2:14, six words in a row, but «أباد» was
    /// lined up with its «الأولاد», ten words before, and seven words over seventeen were too thin. A song's card came, and no
    /// verse.)
    pub fn hear<S: AsRef<str>>(&self, words: &[S]) -> Heard {
        self.prepare(words, Some(idle_words(words, self.tokenize == Tokenizer::English)))
    }
    fn prepare<S: AsRef<str>>(&self, words: &[S], idle: Option<Idle>) -> Heard {
        let words: Vec<String> = words.iter().map(|x| x.as_ref().to_string()).collect();
        let n = words.len();
        // the spoken words two and three at a time as one word, for the words the Bible joins (alignWords o.joins)
        let joined = |i: usize, k: usize| if i + k <= n { soft(&words[i..i + k].concat()) } else { String::new() };
        let bare = |x: &String| x.strip_prefix(['و', 'ف']).filter(|r| jlen(r) >= 3).map(soft).unwrap_or_default();
        Heard {
            soft: words.iter().map(|x| soft(x)).collect(),
            joined: (0..n).map(|i| [joined(i, 2), joined(i, 3)]).collect(),
            bare: words.iter().map(|x| if idle.is_some() && self.tokenize == Tokenizer::Arabic { bare(x) } else { String::new() }).collect(),
            words,
            idle,
            loose: false,
        }
    }
    /// `query` for words heard (`hear`)
    pub fn quote(&self, h: &Heard, new_from: usize, prefer: Option<(i64, i64)>, o: Option<&QueryOpts>) -> Option<QuoteMatch> {
        self.look(h, new_from, prefer, o)
    }
    /// an item's words and what each weighs (as_said: without a note after them, and a number little: «أربعة آلاف وخمسمية» of the
    /// price of gold was Ezekiel 48:16, twelve words of it. 23 Dec 2026)
    fn item(&self, id: u32, as_said: bool) -> (Vec<&str>, Vec<f64>) {
        let (from, all) = (self.tok_at[id as usize] as usize, self.len_of(id));
        let toks = &self.toks[from..from + self.noted.get(&id).filter(|_| as_said).map_or(all, |n| *n)];
        (toks.iter().map(|&t| self.words[t as usize].as_str()).collect(), toks.iter().map(|&t| self.weigh(t, as_said)).collect())
    }
    fn len_of(&self, id: u32) -> usize {
        (self.tok_at[id as usize + 1] - self.tok_at[id as usize]) as usize
    }
    fn weigh(&self, k: u32, as_said: bool) -> f64 {
        self.idf_of(k).min(if as_said && self.number[k as usize] { 1.5 } else { 6.0 })
    }
    /// what a soft word weighs in a quote, as verses are said (0: no verse has it)
    pub fn weight(&self, t: &str) -> f64 {
        self.word_id.get(t).map_or(0.0, |&k| self.weigh(k, true))
    }
    /// The words said, with a word of this verse that was said with another particle as the verse has it: «ليس له أين يسند رأسه»
    /// for «فليس له …», «للثعالب أوجرة وطيور السما» for «ولطيور السماء» (24 Dec 2026 at church: Matthew 8:20 twice, and no card).
    /// Not a word that is one of the verse's as it is («كان», in a verse with «وكان» too). Asked only when nothing was found
    /// otherwise, for a card: with it always on, Genesis 16:11 went up again for Matthew 1:21, and 1 Timothy 6:15 kept
    /// Revelation 19:16 off the screen.
    fn suited<'a>(&self, h: &'a Heard, id: u32) -> Cow<'a, Heard> {
        let mut out = Cow::Borrowed(h);
        if !h.loose {
            return out;
        }
        let toks = &self.toks[self.tok_at[id as usize] as usize..self.tok_at[id as usize + 1] as usize];
        for &k in toks {
            let Some(plain) = self.plain.get(&k) else { continue };
            for i in 0..h.words.len() {
                let (w, bare) = (h.words[i].as_str(), without_particle(&h.words[i]));
                if plain.iter().any(|p| w == p || bare == Some(p.as_str())) && !toks.iter().any(|&t| quote_eq(&h.soft[i], &self.words[t as usize])) {
                    out.to_mut().soft[i].clone_from(&self.words[k as usize]);
                }
            }
        }
        out
    }
    fn look(&self, h: &Heard, new_from: usize, prefer: Option<(i64, i64)>, o: Option<&QueryOpts>) -> Option<QuoteMatch> {
        let min_words = o.and_then(|o| o.min_words).filter(|&x| x != 0).unwrap_or(self.min_words);
        let min_fresh = o.and_then(|o| o.min_fresh).unwrap_or(self.min_fresh);
        let o_min_score = o.and_then(|o| o.min_score).filter(|&x| x != 0.0 && !x.is_nan());
        let min_score = o_min_score.unwrap_or(self.min_score);
        if !self.ready || h.words.len() < min_words {
            return None;
        }
        let (w, idle, arabic) = (&h.soft, h.idle.as_ref(), self.tokenize == Tokenizer::Arabic);
        // The verses looked at: the 40 that share the most with the words, and the 40 that share the most with the words
        // just said. (12 Dec at church: «أما أنا فقد أتيت لأكون لهم حياة وليكن لهم أفضل», John 10:10 with two words heard
        // differently, came after «… يدي لك حياة أبدية»: the verses with «حياة أبدية» filled the 40, and John 10:10, found
        // at once on its own, was never looked at. No card.)
        let mut tallies = TALLIES.with(|t| t.take()).unwrap_or_default();
        tallies.iter_mut().for_each(|t| t.begin(self.ids.len()));
        // (and, as verses are said, the 12 that share the most when a word has an «و» in front of it, or is without its own:
        //  «حامل كل الأشياء» for «وحامل كل الأشياء», Hebrews 1:3)
        let [score, recent, anded] = &mut *tallies;
        let mut seen: HashSet<&str> = HashSet::new();
        for (i, t) in w.iter().enumerate() {
            if seen.contains(t.as_str()) || jlen(t) < 2 {
                continue;
            }
            seen.insert(t);
            // (the verses with a word, unless it is too common to tell them apart)
            let with = |t: &str| self.word_id.get(t).map(|&k| &self.post[k as usize]).filter(|p| p.len() <= 2500).map(|p| (p, js_log(self.n as f64 / p.len() as f64)));
            if let Some((p, f)) = with(t) {
                let now = new_from > 0 && w.iter().skip(new_from).any(|x| x == t);
                for &id in p {
                    score.add(id, f);
                    if now {
                        recent.add(id, f);
                    }
                }
            }
            if arabic && idle.is_some() {
                for (p, f) in [with(&format!("و{t}")), with(&h.bare[i])].into_iter().flatten() {
                    p.iter().for_each(|&id| anded.add(id, f));
                }
            }
        }
        let top = |m: &Tally, n: usize| -> Vec<(u32, f64)> {
            let mut v: Vec<(u32, f64)> = m.ids.iter().map(|&a| (a, m.sum[a as usize])).filter(|x| x.1 >= self.min_cand).collect();
            v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            v.truncate(n);
            v
        };
        let mut cands = top(score, 40);
        for k in 0..anded.ids.len() {
            let id = anded.ids[k];
            anded.sum[id as usize] += score.of(id);
        }
        for c in top(recent, 40).into_iter().chain(top(anded, 12)) {
            if !cands.iter().any(|x| x.0 == c.0) {
                cands.push(c);
            }
        }
        TALLIES.with(|t| t.set(Some(tallies)));
        struct Found {
            id: u32,
            score: f64,
            n: i64,
            cover: f64,
            fresh: i64,
            block: i64,
            block_w: f64,
            block_c: i64,
            w0: i64,
            w1: i64,
            intro: bool,
            /// the verse's words said (soft), as verses are really said
            said: Vec<u32>,
            /// too little for a card of its own: only a rival of one that has little more («في المسيح يسوع ربنا» ends Romans
            /// 8:39, and 6:23 too)
            weak: bool,
        }
        let brought = |x: i64| self.brought(h, x);
        let mut found: Vec<Found> = Vec::new();
        let first = cands.len();
        let mut k = 0;
        while k < cands.len() {
            let id = cands[k].0;
            k += 1;
            let suited = self.suited(h, id);
            let (h, w) = (&*suited, &suited.soft);
            let (v, wv) = self.item(id, idle.is_some());
            let opts = h.opts(self.little);
            let (mut a, mut steps) = self.line_up(h, &v, &wv, new_from, &opts);
            // two words said the other way round count only in a quote brought in as one («داود يقول … صارت دموعي لي
            // خبزا»): in a prayer, «لأنك أنت السيد يا رب» put Psalm 71:5 («لأنك أنت رجائي يا سيدي الرب») on the screen (4 Dec
            // replayed)
            if a.n != 0 && brought(a.w0) {
                let (b, st) = self.line_up(h, &v, &wv, new_from, &AlignOpts { swaps: true, ..opts });
                if b.score > a.score && brought(b.w0) {
                    a = b;
                    steps = st;
                }
            }
            // A word or two of the sentence before, far from the rest, can spread the match out so it looks scattered:
            // then the words just said are lined up on their own. (12 Dec at church: «لا لا لا لا. ده جه علشان يدي لك حياة
            // أبدية. | أما أنا فقد أتيت لأكون لهم حياة وليكن لهم أفضل», John 10:10: the first «لا» was lined up with its «لا
            // يأتي», and nine words over twenty-one were too thin. Not when more of it came before: a verse said over a few
            // sentences is looked at as a whole, «قد سمعت صلاتك … قد رأيت دموعك … ها أنا ذا أشفيك».)
            if !(arabic && idle.is_some()) && new_from > 0 && a.n != 0 && a.fresh >= a.n - 2 && (a.n as f64 / (a.w1 - a.w0 + 1) as f64) < self.min_dense {
                let nf = new_from.min(w.len());
                let b = align_weighted(&w[nf..], &v, &wv, 0, Some(&quote_eq), &AlignOpts { wj: Some(&h.joined[nf..]), idle: None, bare: None, ..opts });
                if b.n >= min_words.max(5) as i64 && b.block >= 4 {
                    a = b; // (a quote of its own)
                    a.w0 += new_from as i64;
                    a.w1 += new_from as i64;
                    steps.clear();
                }
            }
            // (as verses are said, any word far from the rest, on either side: the part of it that is a quote. Not in English,
            //  whose few words in common, «sees», «brother», are in talk and in many verses: James 2:15 quoted in other words
            //  was 1 John 3:17)
            let mut dense = self.density(&a, &steps, idle); // the spoken words that matched are close together
            if arabic && idle.is_some() && a.n >= min_words as i64 && !(dense >= self.min_dense && a.n as f64 / (a.v1 - a.v0 + 1) as f64 >= 0.5) {
                // (each word said for one of its own then: «أخطأ ولكن أخطأنا» was «إخوة أو … أخوات أو», four in a row of Mark 10:29)
                let Some((s, e)) = self.thick(&steps, idle) else { continue };
                (a, steps) = self.part_of(h, (&v, &wv), new_from, &steps[s..=e], &quote_eq, &AlignOpts { joins: false, ..opts });
                dense = self.density(&a, &steps, idle);
            }
            if a.n < min_words as i64 || a.fresh < min_fresh {
                continue; // most of it must come from what was just said
            }
            // («وتدعو اسمه …» is said of seventy, and the name says of whom: until it is heard this may be another. «قال لها ستلدين
            //  ابنا وتدعين اسمه إيه؟ يسوع» was Genesis 16:11 for six seconds, whose son is Ishmael. 19 Dec at church)
            let called = |l: &Step| l.v1 > 0 && l.v1 + 1 < v.len() && v[l.v1 - 1].contains("دع") && (v[l.v1] == NAMES[0] || v[l.v1] == NAMES[1]);
            if arabic && idle.is_some() && o_min_score.is_none() && steps.last().is_some_and(called) {
                continue;
            }
            let vdense = a.n as f64 / (a.v1 - a.v0 + 1) as f64; // ... and so are the verse words they matched
            let cover = a.n as f64 / v.len() as f64; // how much of the verse was said
            let strong = a.score >= min_score || (cover >= 0.65 && a.score >= min_score * 0.72);
            let rivals = arabic && idle.is_some() && o_min_score.is_none() && a.score >= min_score * 0.7;
            if dense < self.min_dense || vdense < 0.5 || !(strong || rivals) {
                continue;
            }
            // (unless it was brought in as a quote, «زي ما بيقول الكتاب …», «الرب قال كده …», «لأنه مكتوب …»: then it is
            //  looked at as before. Most of the 5 Dec quotes were brought in so; the talk that made wrong cards was not.)
            let intro = brought(a.w0);
            let thin = self.min_block_w != 0.0 && a.block_w < self.min_block_w && cover < 0.6 && o_min_score.is_none() && !(a.block_w >= 9.0 && intro);
            if thin && !rivals {
                continue;
            }
            let weak = thin || !strong;
            let [cb, cc, _] = self.ids[id as usize];
            // the chapter being preached
            let bonus = match prefer {
                Some((pb, pc)) if pb == cb => {
                    if pc == cc { 1.25 } else { 1.1 }
                }
                _ => 1.0,
            };
            let from = self.tok_at[id as usize] as usize;
            let said = if idle.is_some() { steps.iter().flat_map(|s| self.toks[from + s.v0..=from + s.v1].iter().copied()).collect() } else { Vec::new() };
            found.push(Found {
                id,
                score: a.score * bonus,
                n: a.n,
                cover,
                fresh: a.fresh,
                block: a.block,
                block_w: a.block_w,
                block_c: a.block_c,
                w0: a.w0,
                w1: a.w1,
                intro,
                said,
                weak,
            });
            // (the verse before it and the one after may have been said with it: see `then` below)
            if arabic && idle.is_some() && k <= first && !weak {
                for near in [id.checked_sub(1), Some(id + 1)].into_iter().flatten().filter(|&n| (n as usize) < self.ids.len()) {
                    if self.ids[near as usize][..2] == [cb, cc] && !cands.iter().any(|c| c.0 == near) {
                        cands.push((near, 0.0));
                    }
                }
            }
        }
        let weak: Vec<Found> = found.extract_if(.., |f| f.weak).collect();
        if found.is_empty() {
            return None;
        }
        found.sort_by(|x, y| y.score.partial_cmp(&x.score).unwrap_or(std::cmp::Ordering::Equal));
        // (one verse in several translations, English: once, its best)
        let mut once = HashSet::new();
        found.retain(|r| once.insert(self.ids[r.id as usize]));
        // (two verses said one after the other are more of the Bible than one with as many of the words here and there: «أنت
        //  جاية تطلبي إيه؟ الحي بين الأموات. ليس هو هاهنا لكنه إيه؟ قام», Luke 24:5, 6, was Mark 16:6, 19 Dec at church)
        if idle.is_some() {
            let then = |r: &Found| {
                let [b, c, v] = self.ids[r.id as usize];
                found.iter().find(|s| s.w0 > r.w1 && self.ids[s.id as usize] == [b, c, v + 1]).map(|s| r.score + s.score)
            };
            let pair = found.iter().enumerate().filter_map(|(i, r)| then(r).map(|x| (i, x))).max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, _)) = pair.filter(|p| p.1 > found[0].score * 1.25) {
                let r = found.remove(i);
                found.insert(0, r);
            }
        }
        let best = &found[0];
        // (as verses are said: a verse found by other words than the best one is no other place for the same words, but the
        //  verse before it or after it, read in the same breath: Habakkuk 3:18, 19)
        let same_words = |r: &Found| idle.is_none() || r.said.iter().filter(|t| best.said.contains(t)).count() * 2 >= r.said.len().min(best.said.len());
        // the same saying in other places (the Gospels often tell one story twice or three times)
        // … and a phrase several verses share, with one ordinary word more of one of them said beside it (12 Dec at
        // church: «ويقول التلميذ الذي كان يسوع إيه؟ يحبه. وهو» put John 21:20 up, «… يحبه يتبعه، وهو …», 23.8 to 19.8;
        // John 20:2 and 21:7 have the same five words in a row. The speaker was only naming John, "the disciple whom
        // Jesus loved". 2 Kings 20:5 and Isaiah 38:5 share «قد سمعت صلاتك قد رأيت دموعك», and «ارجع … أشفيك» tell them
        // apart.)
        let mut also_in: Vec<VerseRef> = found[1..]
            .iter()
            .chain(&weak)
            .filter(|r| same_words(r) && (r.score > best.score * 0.92 || (best.score - r.score < 4.5 && r.block >= best.block - 1)))
            .map(|r| self.verse_ref(r.id))
            .collect();
        let ties = idle.map(|_| also_in.len() as i64);
        also_in.truncate(3);
        let VerseRef { book, chapter, verse } = self.verse_ref(best.id);
        let ambiguous = !also_in.is_empty();
        Some(QuoteMatch {
            book,
            chapter,
            verse,
            hits: best.n,
            fresh: Some(best.fresh),
            weight: best.score,
            coverage: best.cover,
            ties,
            block: Some(best.block),
            block_w: Some(best.block_w),
            block_c: Some(best.block_c),
            w0: Some(best.w0),
            intro: Some(best.intro),
            fuzzy: Some(true),
            whole: None,
            also_in,
            ambiguous: Some(ambiguous),
            more: None,
            at_hand: None,
            said: None,
        })
    }
    /// the items of a chapter (Arabic, one translation in its order: found at once; English, several after one another)
    fn chapter(&self, b: i64, c: i64) -> impl Iterator<Item = (u32, [i64; 3])> {
        let one = self.tokenize == Tokenizer::Arabic;
        let from = if one { self.ids.partition_point(|x| (x[0], x[1]) < (b, c)) } else { 0 };
        let here = move |x: &[i64; 3]| x[0] == b && x[1] == c;
        self.ids[from..].iter().enumerate().take_while(move |(_, x)| !one || here(x)).filter(move |(_, x)| here(x)).map(move |(i, x)| ((from + i) as u32, *x))
    }
    fn verse_ref(&self, id: u32) -> VerseRef {
        let [book, chapter, verse] = self.ids[id as usize];
        VerseRef { book, chapter, verse }
    }
    /// brought in as a quote, «زي ما بيقول الكتاب …», «الرب قال كده …», «لأنه مكتوب …»: in the 6 words before word x (those
    /// passed over not counted)
    fn brought(&self, h: &Heard, x: i64) -> bool {
        if self.tokenize != Tokenizer::Arabic {
            return false;
        }
        let mut left = 6;
        let e = x.clamp(0, h.words.len() as i64) as usize;
        for i in (0..e).rev() {
            if is_quote_intro(&h.words[i]) {
                return true;
            }
            left -= i32::from(!h.idle.as_ref().is_some_and(|x| x.skip[i]));
            if left == 0 {
                break;
            }
        }
        false
    }
    /// The words said lined up with a verse, as verses are said: of a word said more than once, the one nearest to the
    /// next word of the verse that was said («… ارفع إيدك … أنت تقدر. أنت تستطيع كل شيء»: its «أنك» is that last «أنت»)
    fn line_up(&self, h: &Heard, v: &[&str], wv: &[f64], new_from: usize, opts: &AlignOpts) -> (Align, Vec<Step>) {
        let (mut a, mut steps) = align_steps(&h.soft, v, wv, new_from as i64, Some(&quote_eq), opts);
        if h.idle.is_none() || steps.is_empty() {
            return (a, steps);
        }
        for k in (0..steps.len() - 1).rev() {
            let (next, s) = (steps[k + 1], &mut steps[k]);
            if s.w0 != s.w1 || s.v0 != s.v1 {
                continue;
            }
            if let Some(i) = (s.w1 + 1..next.w0).rev().find(|&i| quote_eq(&h.soft[i], v[s.v0])) {
                (s.w0, s.w1) = (i, i);
            }
            if let Some(j) = (s.v1 + 1..next.v0).rev().find(|&j| v[j] == v[s.v0]) {
                (s.v0, s.v1) = (j, j);
            }
        }
        let (first, last) = (steps[0], steps[steps.len() - 1]);
        (a.w0, a.w1, a.v0, a.v1) = (first.w0 as i64, last.w1 as i64, first.v0 as i64, last.v1 as i64);
        a.fresh = steps.iter().filter(|s| h.again(s.w1) >= new_from).map(|s| (s.v1 - s.v0 + 1) as i64).sum();
        (a, steps)
    }
    /// the matched words among the spoken words of the match (1: nothing else was said between them)
    fn density(&self, a: &Align, steps: &[Step], idle: Option<&Idle>) -> f64 {
        let over = idle.map_or(0, |i| i.between(a.w0, a.w1) - steps.iter().map(|s| i.between(s.w0 as i64, s.w1 as i64)).sum::<i64>());
        a.n as f64 / (a.w1 - a.w0 + 1 - over.max(0)).max(1) as f64
    }
    /// Of a match that is spread too thin, the run of it that is close together, in what was said and in the verse, and
    /// weighs the most: its first and its last step
    fn thick(&self, steps: &[Step], idle: Option<&Idle>) -> Option<(usize, usize)> {
        let between = |a: usize, b: usize| idle.map_or(0, |i| i.between(a as i64, b as i64));
        let mut best: Option<(f64, usize, usize)> = None;
        for s in 0..steps.len() {
            let (mut x, mut n, mut used) = (0.0, 0i64, 0i64);
            for e in s..steps.len() {
                let (a, b) = (&steps[s], &steps[e]);
                x += b.x;
                n += (b.v1 - b.v0 + 1) as i64;
                used += between(b.w0, b.w1);
                let (said, verse) = ((b.w1 - a.w0 + 1) as i64 - (between(a.w0, b.w1) - used), b.v1 - a.v0 + 1);
                if n as f64 / said.max(1) as f64 >= self.min_dense && n as f64 / verse as f64 >= 0.5 && best.is_none_or(|b| x > b.0) {
                    best = Some((x, s, e));
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }
    /// the words and the part of the verse that a run of steps spans, lined up on their own
    fn part_of(&self, h: &Heard, (v, wv): (&[&str], &[f64]), new_from: usize, run: &[Step], eq: &dyn Fn(&str, &str) -> bool, opts: &AlignOpts) -> (Align, Vec<Step>) {
        let (a, b) = (&run[0], &run[run.len() - 1]);
        let (w0, w1, v0, v1) = (a.w0, b.w1, a.v0, b.v1);
        let idle = h.idle.as_ref().map(|i| Idle { skip: i.skip[w0..=w1].to_vec(), again: i.again[w0..=w1].iter().map(|a| a.saturating_sub(w0)).collect(), n: i.n });
        let o = AlignOpts { wj: Some(&h.joined[w0..=w1]), idle: idle.as_ref(), bare: idle.as_ref().map(|_| &h.bare[w0..=w1]), ..*opts };
        let (mut a, mut steps) = align_steps(&h.soft[w0..=w1], &v[v0..=v1], &wv[v0..=v1], new_from as i64 - w0 as i64, Some(eq), &o);
        (a.w0, a.w1, a.v0, a.v1) = (a.w0 + w0 as i64, a.w1 + w0 as i64, a.v0 + v0 as i64, a.v1 + v0 as i64);
        for s in &mut steps {
            (s.w0, s.w1, s.v0, s.v1) = (s.w0 + w0, s.w1 + w0, s.v0 + v0, s.v1 + v0);
        }
        (a, steps)
    }
    /// The words of the match that are word for word the verse's, one right after the other (those passed over aside), where
    /// they weigh the most: how many, what they weigh, how many of them were said from `from` on
    fn run(&self, steps: &[Step], h: &Heard, from: usize) -> (i64, f64, i64) {
        let mut best = (0i64, 0f64, 0i64);
        let mut now = (0i64, 0f64, 0i64);
        let mut last: Option<&Step> = None;
        for s in steps {
            let on = last.is_some_and(|l| s.v0 == l.v1 + 1 && (l.w1 + 1..s.w0).all(|i| h.idle.as_ref().is_some_and(|x| x.skip[i])));
            if !on {
                now = (0, 0.0, 0);
            }
            let n = (s.v1 - s.v0 + 1) as i64;
            let new = h.again(s.w1) >= from;
            now = (now.0 + n, now.1 + s.x, now.2 + if new { n } else { 0 });
            if now.1 > best.1 {
                best = now;
            }
            last = Some(s);
        }
        best
    }

    /// The verse of ONE chapter these words are from: the chapter named a moment ago (`named`), or the one on the screen.
    /// Its thirty verses are looked at, not the Bible's 31,000, so three words of one in their order can be enough to know
    /// it. (19 Dec at church: «أصحاح 14 من إنجيل يوحنا. قال له كده أرنا الآب وإيه؟ كفايانا …», John 14:8, then «من رآني فقد
    /// رأى», 14:9: the Bible has these words nowhere else, but nothing came for thirteen seconds.) In the chapter on the
    /// screen they have to be word for word: a preacher tells its story in his own words too («أبونا إبراهيم شافك، قال لهم
    /// الكلمة الجميلة دي» is not John 8:39). said_from: where this sentence's own words begin.
    pub fn quote_in(&self, h: &Heard, said_from: usize, at: (i64, i64), named: bool) -> Option<QuoteMatch> {
        if !self.ready || h.words.len() < 3 {
            return None;
        }
        let mut found: Vec<(u32, Align, usize)> = Vec::new();
        for (id, x) in self.chapter(at.0, at.1) {
            let (v, wv) = self.item(id, true);
            // (three words are few: they have to be the same words, not two short ones a letter apart, nor two words that are
            //  another when put together, «يا أخوات» for «يعطي»)
            let same = |a: &str, b: &str| a == b || (quote_eq(a, b) && jlen(a).min(jlen(b)) >= 3 && jlen(a).max(jlen(b)) >= 4);
            let opts = AlignOpts { joins: false, ..h.opts(self.little) };
            let (mut a, mut steps) = align_steps(&h.soft, &v, &wv, said_from as i64, Some(&same), &opts);
            if a.n < 3 {
                continue;
            }
            if let Some((s, e)) = self.thick(&steps, h.idle.as_ref()).filter(|t| *t != (0, steps.len() - 1)) {
                (a, steps) = self.part_of(h, (&v, &wv), said_from, &steps[s..=e], &same, &opts);
            }
            let (n, x_w, new) = self.run(&steps, h, said_from);
            let enough = if named { a.block >= 3 && a.block_w >= 11.0 && a.fresh >= 1 } else { n >= 3 && x_w >= 14.0 && new >= 2 };
            if !enough {
                continue;
            }
            match found.iter_mut().find(|f| self.ids[f.0 as usize] == x) {
                Some(f) if a.score > f.1.score => *f = (id, a, v.len()), // (another translation)
                Some(_) => {}
                None => found.push((id, a, v.len())),
            }
        }
        found.sort_by(|a, b| b.1.score.partial_cmp(&a.1.score).unwrap_or(std::cmp::Ordering::Equal));
        let (id, a, len) = *found.first()?;
        // (as good a part of another verse of the chapter: neither is sure)
        let also_in: Vec<VerseRef> = found[1..].iter().filter(|f| a.score - f.1.score < 3.0).take(3).map(|f| self.verse_ref(f.0)).collect();
        let VerseRef { book, chapter, verse } = self.verse_ref(id);
        Some(QuoteMatch {
            book,
            chapter,
            verse,
            hits: a.n,
            fresh: Some(a.fresh),
            weight: a.score,
            coverage: a.n as f64 / len as f64,
            ties: None,
            block: Some(a.block),
            block_w: Some(a.block_w),
            block_c: Some(a.block_c),
            w0: Some(a.w0),
            intro: Some(self.brought(h, a.w0)),
            fuzzy: Some(true),
            whole: None,
            ambiguous: Some(!also_in.is_empty()),
            also_in,
            more: None,
            at_hand: None,
            said: None,
        })
    }
    /// How much of a verse was said, and where in the words (English: in the translation nearest to them). as_written: the
    /// verse's words as the Bible has them (qtokens; Arabic).
    pub fn told(&self, h: &Heard, verse: (i64, i64, i64), said_from: usize, as_written: Option<&[String]>) -> Option<Told> {
        let mut best: Option<Told> = None;
        for (id, _) in self.chapter(verse.0, verse.1).filter(|(_, x)| x[2] == verse.2) {
            let (v, wv) = self.item(id, true);
            let (a, steps) = self.line_up(h, &v, &wv, said_from, &h.opts(self.little));
            let Some((s, e)) = self.thick(&steps, h.idle.as_ref()) else { continue };
            let new = steps[s..=e].iter().filter(|x| h.again(x.w1) >= said_from).map(|x| (x.v1 - x.v0 + 1) as i64).sum();
            let (pieces, pieces_w) = self.pieces(h, &v, &wv, as_written.filter(|w| w.len() == self.len_of(id)));
            let t = Told {
                n: a.n.max(pieces),
                len: v.len() as i64,
                first: steps[s].w0,
                last: steps[e].w1,
                new,
                pieces,
                pieces_w,
                words: h.soft[steps[s].w0..=steps[e].w1].to_vec(),
                run: steps[s..=e].iter().map(|x| (x.v1 - x.v0 + 1) as i64).sum(),
                either: false,
                after: h.soft.len() - 1 - steps[e].w1,
                open: (steps[e].w1 + 1..h.soft.len()).all(|i| h.idle.as_ref().is_some_and(|x| x.skip[i])),
            };
            if best.as_ref().is_none_or(|b| t.n * b.len > b.n * t.len) {
                best = Some(t);
            }
        }
        best
    }
    /// The verse's words that were said in pieces of two words or more, one right after the other (those passed over aside),
    /// whatever the order of the pieces: how many, and what they weigh. («إذ لنا رئيس كهنة. مجرب في كل إيه؟ في كل شيء … قادر
    /// أيضًا أن يرثي لإيه؟ لضعفاتنا», 12 Dec at church: ten words of Hebrews 4:15, its end before its middle.) Pieces of
    /// little words, «في كل», do not count; and a word that is not the very same weighs half («قاضي جالس على الكرسي» is
    /// near «قد جلس على كرسي», 1 Kings 1:46, in every word of it).
    fn pieces(&self, h: &Heard, v: &[&str], wv: &[f64], as_written: Option<&[String]>) -> (i64, f64) {
        let said: Vec<usize> = (0..h.soft.len()).filter(|&i| !h.idle.as_ref().is_some_and(|x| x.skip[i])).collect();
        let same = |i: usize, j: usize| quote_eq(&h.soft[i], v[j]) || (!h.bare[i].is_empty() && h.bare[i] == v[j]);
        let bare = |x: &'_ str| -> String { x.strip_prefix(['و', 'ف']).filter(|r| jlen(r) >= 3).unwrap_or(x).to_string() };
        let share = |i: usize, j: usize| if as_written.is_none_or(|w| w[j] == h.words[i] || bare(&w[j]) == bare(&h.words[i])) { 1.0 } else { 0.5 };
        // (each word of the verse: how well it was said in a piece, 0: it was not)
        let mut told = vec![0f64; v.len()];
        // (a piece that begins at each pair of places)
        for (k, &i) in said.iter().enumerate() {
            for j in 0..v.len() {
                if !same(i, j) || (k > 0 && j > 0 && same(said[k - 1], j - 1)) {
                    continue;
                }
                let n = (0..).take_while(|d| k + d < said.len() && j + d < v.len() && same(said[k + d], j + d)).count();
                if n >= 2 && wv[j..j + n].iter().sum::<f64>() >= 6.0 {
                    for d in 0..n {
                        told[j + d] = told[j + d].max(share(said[k + d], j + d));
                    }
                }
            }
        }
        (told.iter().filter(|t| **t > 0.0).count() as i64, told.iter().zip(wv).map(|(t, w)| t * w).sum())
    }
    /// Memory held by the index, in bytes (an estimate: arrays and the words).
    pub fn heap_bytes(&self) -> usize {
        self.ids.capacity() * 24
            + (self.toks.capacity() + self.tok_at.capacity()) * 4
            + self.post.iter().map(|p| p.capacity() * 4 + 24).sum::<usize>()
            + self.words.iter().map(|w| w.capacity() * 2 + 24 + 24 + 4).sum::<usize>()
            + self.word_id.capacity() * 8
    }
}

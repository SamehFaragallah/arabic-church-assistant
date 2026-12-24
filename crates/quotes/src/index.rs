//! `QuoteIndex` (engine.js 879-1043): quote matching by word trigrams, Arabic and English, and the match the indexes
//! give back (`QuoteMatch`).
//!
//! A compact index: each 3-word sequence is a number; the postings (which verses contain it) are packed into sorted
//! arrays. Several translations can be added: they are joined by book:chapter:verse, so a quote in any of their wordings
//! finds the verse. (Built here by sorting the (trigram, verse) pairs once instead of growing a list per trigram: the
//! same postings in the same order, a fraction of the memory.)

use crate::words::{en_tokens, str_hash};
use crate::fuzzy::Told;
use aca_text::{Bible, qtokens};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// 3-word sequences found in more verses than this are ignored (too common)
pub const STOP_LIMIT: usize = 60;

/// How an index makes words of a text: `qtokens` (Arabic, the default) or `enTokens` (English).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tokenizer {
    #[default]
    Arabic,
    English,
}
impl Tokenizer {
    pub fn tokens(self, text: &str) -> Vec<String> {
        match self {
            Tokenizer::Arabic => qtokens(text),
            Tokenizer::English => en_tokens(text),
        }
    }
}

/// `{book, chapter, verse}` (for the song index: song, slide, 0)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerseRef {
    pub book: i64,
    pub chapter: i64,
    pub verse: i64,
}

/// `match.more`: the fuller match the forgiving index found for a quote found word for word (Detector._find)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct More {
    pub hits: i64,
    pub coverage: f64,
    pub fresh: Option<i64>,
    pub block: Option<i64>,
    pub block_w: Option<f64>,
    pub intro: Option<bool>,
    pub one: bool,
}

/// A verse found from the words said: what QuoteIndex.query, FuzzyQuoteIndex.query and Detector._shortVerse give
/// (each its own fields; the ones it has not are left out of the JSON as the JS leaves them undefined).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuoteMatch {
    pub book: i64,
    pub chapter: i64,
    pub verse: i64,
    pub hits: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fresh: Option<i64>,
    pub weight: f64,
    pub coverage: f64,
    /// how many other verses fit nearly as well (found word for word: verses with other words than its own)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ties: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_w: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_c: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w0: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intro: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fuzzy: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<bool>,
    pub also_in: Vec<VerseRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ambiguous: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<More>,
    /// found in the chapter at hand, with less than is asked anywhere in the Bible (FuzzyQuoteIndex.quote_in)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_hand: Option<AtHand>,
    /// how much of the verse was said (Settings -> How exact a quote must be), and with which words
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<Told>,
}
/// The chapter a quote was found in with less: it was just named, and nothing of it has been up yet; or it is the one on
/// the screen, or was the last named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AtHand {
    Named,
    Open,
    /// (or it is known by how it begins: three words that no other verse has. `Detector::begun`)
    Begun,
}
impl QuoteMatch {
    pub fn at(&self) -> VerseRef {
        VerseRef { book: self.book, chapter: self.chapter, verse: self.verse }
    }
    pub fn is_fuzzy(&self) -> bool {
        self.fuzzy == Some(true)
    }
    pub fn same_verse(&self, o: &QuoteMatch) -> bool {
        self.book == o.book && self.chapter == o.chapter && self.verse == o.verse
    }
}

#[derive(Clone, Copy)]
struct Pair {
    key: u64,
    seq: u32,
    id: u32,
}

#[derive(Default)]
pub struct QuoteIndex {
    tokenize: Tokenizer,
    vocab: HashMap<String, u32>,
    id_of: HashMap<(i64, i64, i64), u32>,
    ids: Vec<(i64, i64, i64)>,
    /// (trigram, verse) in the order they were added, until finalize
    pairs: Vec<Pair>,
    fp: Vec<Option<(i32, i32)>>,
    // packed (finalize)
    keys: Vec<u64>,
    offsets: Vec<u32>,
    data: Vec<u32>,
    counts: Vec<u16>,
    f1: Vec<i32>,
    f2: Vec<i32>,
    packed: bool,
    ready: bool,
}

impl QuoteIndex {
    /// `new QuoteIndex()` (qtokens) or `new QuoteIndex({ tokenize: enTokens })`
    pub fn new(tokenize: Tokenizer) -> QuoteIndex {
        QuoteIndex { tokenize, ..Default::default() }
    }
    pub fn tokenizer(&self) -> Tokenizer {
        self.tokenize
    }
    /// trigrams (distinct sequences)
    pub fn size(&self) -> usize {
        if self.packed { self.keys.len() } else { self.pairs.iter().map(|p| p.key).collect::<HashSet<_>>().len() }
    }
    pub fn ready(&self) -> bool {
        self.ready
    }
    /// `qi.ready = true` (finalizing first, as query would)
    pub fn set_ready(&mut self, ready: bool) {
        if ready {
            self.finalize();
        }
        self.ready = ready;
    }
    fn wid(&mut self, w: &str) -> u32 {
        if let Some(&i) = self.vocab.get(w) {
            return i;
        }
        let i = self.vocab.len() as u32;
        self.vocab.insert(w.to_string(), i);
        i
    }
    pub fn key(a: u32, b: u32, c: u32) -> u64 {
        (a as u64 * 131072 + b as u64) * 131072 + c as u64
    }
    /// Add one translation.
    pub fn add_bible(&mut self, bible: &Bible) {
        for b in 1..=66i64 {
            for c in 1..=bible.chapter_count(b) {
                for v in 1..=bible.verse_count(b, c) {
                    self.add(b, c, v, bible.verse(b, c, v).unwrap_or(""));
                }
            }
        }
    }
    /// bibles: translations of the same text, added in turn; then packed and ready.
    pub fn build(&mut self, bibles: &[&Bible]) {
        for b in bibles {
            self.add_bible(b);
        }
        self.finalize();
        self.ready = true;
    }
    /// (Adding after finalize throws in the JS: here it is not done.)
    pub fn add(&mut self, b: i64, c: i64, v: i64, txt: &str) {
        if self.packed {
            return;
        }
        let id = match self.id_of.get(&(b, c, v)) {
            Some(&id) => id,
            None => {
                let id = self.ids.len() as u32;
                self.id_of.insert((b, c, v), id);
                self.ids.push((b, c, v));
                self.fp.push(None);
                id
            }
        };
        let w = self.tokenize.tokens(txt);
        if self.fp[id as usize].is_none() {
            let j = w.join(" ");
            self.fp[id as usize] = Some((str_hash(&j, 2166136261), str_hash(&j, 5381)));
        }
        let wid: Vec<u32> = w.iter().map(|x| self.wid(x)).collect();
        for i in 0..wid.len().saturating_sub(2) {
            let key = Self::key(wid[i], wid[i + 1], wid[i + 2]);
            let seq = self.pairs.len() as u32;
            self.pairs.push(Pair { key, seq, id });
        }
    }
    /// Pack everything into sorted arrays (binary search at query time).
    pub fn finalize(&mut self) {
        if self.packed {
            return;
        }
        let mut pairs = std::mem::take(&mut self.pairs);
        pairs.sort_unstable_by_key(|p| (p.key, p.seq));
        let n_ids = self.ids.len();
        let mut mark = vec![u32::MAX; n_ids]; // the trigram an id was last seen with (each id once per trigram)
        let mut counts = vec![0u32; n_ids];
        let (mut keys, mut offsets, mut data) = (Vec::new(), Vec::new(), Vec::new());
        let mut k = 0;
        while k < pairs.len() {
            let key = pairs[k].key;
            let g = keys.len() as u32;
            keys.push(key);
            offsets.push(data.len() as u32);
            let mut len = 0;
            while k < pairs.len() && pairs[k].key == key {
                let id = pairs[k].id;
                k += 1;
                if mark[id as usize] == g {
                    continue;
                }
                mark[id as usize] = g;
                counts[id as usize] += 1;
                if len <= STOP_LIMIT {
                    data.push(id);
                    len += 1;
                }
            }
        }
        offsets.push(data.len() as u32);
        drop(pairs);
        keys.shrink_to_fit();
        offsets.shrink_to_fit();
        data.shrink_to_fit();
        self.counts = counts.into_iter().map(|c| c.min(65535) as u16).collect();
        self.f1 = self.fp.iter().map(|x| x.map_or(0, |x| x.0)).collect();
        self.f2 = self.fp.iter().map(|x| x.map_or(0, |x| x.1)).collect();
        self.fp = Vec::new();
        self.id_of = HashMap::new();
        self.keys = keys;
        self.offsets = offsets;
        self.data = data;
        self.packed = true;
    }
    /// The one verse that has these three words in a row, word for word; None: none has, or more than one
    pub fn only(&self, w: [&str; 3]) -> Option<(i64, i64, i64)> {
        let [a, b, c] = w.map(|x| self.vocab.get(x).copied());
        let k = self.keys.binary_search(&Self::key(a?, b?, c?)).ok()?;
        let (s, e) = (self.offsets[k] as usize, self.offsets[k + 1] as usize);
        (e - s == 1).then(|| self.ids[self.data[s] as usize])
    }
    pub fn same_text(&self, a: u32, b: u32) -> bool {
        self.f1[a as usize] == self.f1[b as usize] && self.f2[a as usize] == self.f2[b as usize]
    }
    /// words: tokenized words of what was just said. Returns the best verse or None.
    /// Each matching 3-word sequence counts more when it is rare in the Bible, so a short, slightly misheard quote of a
    /// distinctive verse still matches, while refrains that appear in dozens of verses ("لأن إلى الأبد رحمته") don't
    /// trigger a guess.
    pub fn query<S: AsRef<str>>(&self, words: &[S]) -> Option<QuoteMatch> {
        if !self.ready || words.len() < 3 || !self.packed {
            return None;
        }
        let mut tally: IndexMap<u32, (i64, f64)> = IndexMap::new(); // id -> (hits, weight)
        let mut seen = HashSet::new();
        for i in 0..words.len() - 2 {
            let (Some(&a), Some(&b), Some(&c)) =
                (self.vocab.get(words[i].as_ref()), self.vocab.get(words[i + 1].as_ref()), self.vocab.get(words[i + 2].as_ref()))
            else {
                continue;
            };
            let key = Self::key(a, b, c);
            if !seen.insert(key) {
                continue;
            }
            let Ok(idx) = self.keys.binary_search(&key) else { continue };
            let (s, e) = (self.offsets[idx] as usize, self.offsets[idx + 1] as usize);
            if e - s > STOP_LIMIT {
                continue;
            }
            let w = 1.0 / ((e - s) as f64).sqrt();
            for &id in &self.data[s..e] {
                match tally.get_mut(&id) {
                    Some(t) => {
                        t.0 += 1;
                        t.1 += w;
                    }
                    None => {
                        tally.insert(id, (1, w));
                    }
                }
            }
        }
        let total_of = |id: u32| -> f64 {
            let c = self.counts[id as usize];
            if c == 0 { 1.0 } else { c as f64 }
        };
        let (mut best, mut best_score) = (None::<u32>, 0f64);
        let mut scored: Vec<(u32, f64)> = Vec::new();
        for (&id, &(hits, weight)) in &tally {
            let total = total_of(id);
            let cov = hits as f64 / total;
            let ok = (hits >= 4 && weight >= 1.6)
                || (hits >= 3 && weight >= 2.2)                 // 3 rare sequences
                || (hits >= 3 && cov >= 0.5 && weight >= 1.2)   // most of a short verse
                || (hits >= 2 && total <= 3.0 && cov >= 0.66 && weight >= 1.4);
            if !ok {
                continue;
            }
            let score = weight + 0.5 * cov;
            scored.push((id, score));
            if score > best_score {
                best = Some(id);
                best_score = score;
            }
        }
        let best = best?;
        // Ambiguous: several different verses fit equally well (common refrains, parallel passages)
        let mut ties = 0;
        for &(id, sc) in &scored {
            if id == best || best_score - sc > 0.25 {
                continue;
            }
            if self.same_text(id, best) {
                continue; // identical wording elsewhere is fine
            }
            ties += 1;
        }
        if ties >= 2 {
            return None;
        }
        let (b, c, v) = self.ids[best as usize];
        let (hits, weight) = tally[&best];
        // other verses with exactly the same wording (e.g. Psalm 118:1 and 136:1)
        let mut also_in: Vec<VerseRef> = Vec::new();
        for &(id, _) in &scored {
            if id != best && self.same_text(id, best) && also_in.len() < 4 {
                let (b2, c2, v2) = self.ids[id as usize];
                also_in.push(VerseRef { book: b2, chapter: c2, verse: v2 });
            }
        }
        also_in.sort_by_key(|x| (x.book, x.chapter, x.verse));
        Some(QuoteMatch {
            book: b,
            chapter: c,
            verse: v,
            hits,
            fresh: None,
            weight,
            coverage: hits as f64 / total_of(best),
            ties: Some(ties),
            block: None,
            block_w: None,
            block_c: None,
            w0: None,
            intro: None,
            fuzzy: None,
            whole: None,
            also_in,
            ambiguous: None,
            more: None,
            at_hand: None,
            said: None,
        })
    }
    /// Memory held by the packed index, in bytes (an estimate: arrays and the words).
    pub fn heap_bytes(&self) -> usize {
        self.keys.capacity() * 8
            + (self.offsets.capacity() + self.data.capacity() + self.f1.capacity() + self.f2.capacity()) * 4
            + self.counts.capacity() * 2
            + self.ids.capacity() * 24
            + self.vocab.capacity() * (24 + 4 + 8)
            + self.vocab.keys().map(String::capacity).sum::<usize>()
    }
}

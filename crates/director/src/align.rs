//! The words said lined up with a verse's words (engine.js 3334-3406): `alignPairs`, `seg`, and the small helpers the
//! screen rules share (`refKey`, `enEq`, FOLLOWING, BY_ITSELF).

use aca_quotes::{FuzzyQuoteIndex, soft_eq};
use aca_text::en_common;
use aca_text::util::{jlen, lev1};
use std::sync::Arc;

/// `refKey(r)`: "book:chapter:verse-end" (the end is the verse itself when there is no range)
pub fn ref_key(book: u8, chapter: i64, verse: i64, verse_end: Option<i64>) -> String {
    format!("{book}:{chapter}:{verse}-{}", verse_end.filter(|&e| e != 0).unwrap_or(verse))
}

/// The rules whose showing follows a reading (FOLLOWING)
pub fn following(why: &str) -> bool {
    matches!(why, "read-along" | "read-on" | "end-of-verse" | "chapter-opening" | "auto-quote+")
}
/// What these rules put up by themselves (BY_ITSELF: /^(auto-|spoken-|read-|end-of-verse|reading-stopped|chapter-opening)/)
pub fn by_itself(why: &str) -> bool {
    ["auto-", "spoken-", "read-", "end-of-verse", "reading-stopped", "chapter-opening"].iter().any(|p| why.starts_with(p))
}
/// /^auto-(quote|phrase)/
pub fn auto_quote_or_phrase(why: &str) -> bool {
    why.starts_with("auto-quote") || why.starts_with("auto-phrase")
}

/// English words: the same, or one letter apart when both are five letters or more (`enEq`)
pub fn en_eq(a: &str, b: &str) -> bool {
    a == b || (jlen(a) >= 5 && jlen(b) >= 5 && lev1(a, b))
}
/// `en ? enEq : softEq`
pub fn eq_for(en: bool) -> fn(&str, &str) -> bool {
    if en { en_eq } else { soft_eq }
}

/// What a word is worth when lined up (`_weight(en)`): English, 0.8 for a common word and 3.5 for the rest; Arabic, the
/// word's idf in the forgiving index (at most 6), or 2 for every word while that index is not ready.
#[derive(Clone)]
pub enum Weight {
    En,
    Idf(Arc<FuzzyQuoteIndex>),
    Two,
}
impl Weight {
    pub fn of(&self, t: &str) -> f64 {
        match self {
            Weight::En => {
                if en_common().contains(t) {
                    0.8
                } else {
                    3.5
                }
            }
            Weight::Idf(fi) => js_min(6.0, fi.idf(t)),
            Weight::Two => 2.0,
        }
    }
}
/// Math.min(a, b) (NaN stays NaN)
pub fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if b < a {
        b
    } else {
        a
    }
}
/// Math.max(a, b) (NaN stays NaN)
pub fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if b > a {
        b
    } else {
        a
    }
}
/// Math.round: the nearest integer, halves toward +infinity
pub fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// Lines up spoken words w with verse words v (like alignWords) and gives the matched pairs [spoken index, verse index],
/// in order. Of the equally good ways to line them up it takes the earliest in the verse: words that could belong to the
/// verse on screen or to the one after it count for the one on screen, and a phrase a verse has twice is its first.
pub fn align_pairs<S: AsRef<str>, T: AsRef<str>>(w: &[S], v: &[T], weight: &Weight, eq: fn(&str, &str) -> bool) -> Vec<(usize, usize)> {
    let (wn, vn) = (w.len(), v.len());
    let at = |i: usize, j: usize| i * (vn + 1) + j;
    let mut dp = vec![0f64; (wn + 1) * (vn + 1)];
    // (each verse word's weight once: the JS asks for it at every match, and gets the same number each time)
    let vw: Vec<f64> = v.iter().map(|t| weight.of(t.as_ref())).collect();
    for i in 1..=wn {
        for j in 1..=vn {
            let mut best = dp[at(i - 1, j)];
            if dp[at(i, j - 1)] > best {
                best = dp[at(i, j - 1)];
            }
            if eq(w[i - 1].as_ref(), v[j - 1].as_ref()) {
                let x = dp[at(i - 1, j - 1)] + vw[j - 1];
                if x > best {
                    best = x;
                }
            }
            dp[at(i, j)] = best;
        }
    }
    let mut pairs = Vec::new();
    let (mut i, mut j) = (wn, vn);
    while i > 0 && j > 0 {
        if dp[at(i, j)] == dp[at(i - 1, j)] {
            i -= 1;
        } else if dp[at(i, j)] == dp[at(i, j - 1)] {
            j -= 1;
        } else {
            pairs.push((i - 1, j - 1));
            i -= 1;
            j -= 1;
        }
    }
    pairs.reverse();
    pairs
}

/// The part of the pairs that is one stretch: of the runs that are close together, in what was said and in the verse
/// (min of each), the one with the most pairs. (A word that only happens to be in the verse too, far from the rest,
/// makes the whole look scattered: «لكن يكون له حياة أبدية», the end of John 3:16 on the screen, with «يكون» lined up with
/// its «يؤمن», was taken for John 3:36.)
pub fn stretch(pairs: &[(usize, usize)], min: f64) -> &[(usize, usize)] {
    let mut best = 0..0;
    for s in 0..pairs.len() {
        for e in s + 1..=pairs.len() {
            let (a, b, n) = (pairs[s], pairs[e - 1], (e - s) as f64);
            if e - s > best.len() && n / (b.0 - a.0 + 1) as f64 >= min && n / (b.1 - a.1 + 1) as f64 >= min {
                best = s..e;
            }
        }
    }
    &pairs[best]
}

/// What the pairs say about one verse of those lined up (its words are v[lo..hi-1]): how many of its words were said
/// (n) and what they are worth, where in the verse the first and the last of them are, how close together they were
/// said (dense) and how close together they stand in the verse (tight), and where they are in the spoken words (w0..w1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seg {
    pub n: i64,
    pub score: f64,
    pub first: i64,
    pub last: i64,
    pub dense: f64,
    pub tight: f64,
    pub w0: i64,
    pub w1: i64,
    pub len: i64,
}
pub fn seg<T: AsRef<str>>(pairs: &[(usize, usize)], lo: usize, hi: usize, v: &[T], weight: &Weight) -> Seg {
    let p: Vec<(usize, usize)> = pairs.iter().copied().filter(|x| x.1 >= lo && x.1 < hi).collect();
    let len = hi as i64 - lo as i64;
    let (Some(&a), Some(&b)) = (p.first(), p.last()) else {
        return Seg { n: 0, score: 0.0, first: -1, last: -1, dense: 0.0, tight: 0.0, w0: -1, w1: -1, len };
    };
    let mut score = 0.0;
    for x in &p {
        score += weight.of(v[x.1].as_ref());
    }
    let n = p.len() as f64;
    Seg {
        n: p.len() as i64,
        score,
        first: a.1 as i64 - lo as i64,
        last: b.1 as i64 - lo as i64,
        dense: n / ((b.0 as i64 - a.0 as i64 + 1) as f64),
        tight: n / ((b.1 as i64 - a.1 as i64 + 1) as f64),
        w0: a.0 as i64,
        w1: b.0 as i64,
        len,
    }
}

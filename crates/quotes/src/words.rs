//! The word helpers of the quote rules (engine.js 841-1390): spoken forms, English words, a sentence's language, the
//! soft form of a word, the word equalities, lining spoken words up with a verse's (`alignWords`) and `verseSimilarity`.
//! `qtokens` and `enStem` are aca-text's.

use aca_text::util::{dots, is_digits, jlen};
use aca_text::{en_stem, qtokens};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::LazyLock;

/// Spoken (Egyptian) forms of written words, for the search boxes and hymn names (8 Dec 2026: «ترنيمة محلى الإخوة
/// متجمعين» found no song, the title being «ما أحلى الإخوة»): «محلى», «محلاها», «ماحلى» … are «ما أحلى», «ما أحلاها» …
/// (normalized words in, normalized words out)
pub fn spoken<S: AsRef<str>>(words: &[S]) -> Vec<String> {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new("^م(?:ا)?حل(ي|ا|اه|اها|اك|اكي|اكم|اهم)$").expect("spoken"));
    let mut out = Vec::with_capacity(words.len());
    for w in words {
        let w = w.as_ref();
        match RE.captures(w) {
            Some(m) => {
                out.push("ما".to_string());
                out.push(format!("احل{}", m.get(1).map_or("", |x| x.as_str())));
            }
            None => out.push(w.to_string()),
        }
    }
    out
}

/// English: old wording -> modern, so that "hath" / "has" count as the same word (with enStem's light word-ending
/// normalization, "believeth" / "believes" / "believe" too).
fn en_old(w: &str) -> Option<&'static str> {
    Some(match w {
        "thee" | "thou" | "ye" => "you",
        "thy" | "thine" => "your",
        "hath" => "has",
        "hast" => "have",
        "doth" => "does",
        "dost" => "do",
        "art" => "are",
        "shalt" => "shall",
        "wilt" => "will",
        "unto" => "to",
        "saith" => "says",
        "spake" => "spoke",
        "yea" => "yes",
        "nay" => "no",
        "whosoever" => "whoever",
        "whatsoever" => "whatever",
        "brethren" => "brothers",
        "yahweh" | "jehovah" => "the lord",
        _ => return None,
    })
}

/// `enTokens`: English quote words (lower case, no apostrophes, no numbers, old wording made modern, stemmed).
/// (A word that is an Object.prototype key, "constructor", throws in the JS: here it is a plain word.)
pub fn en_tokens(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut out = Vec::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut Vec<String>| {
        if !word.is_empty() && !is_digits(word) {
            match en_old(word) {
                Some(m) => out.extend(m.split(' ').map(en_stem)),
                None => out.push(en_stem(word)),
            }
        }
        word.clear();
    };
    for c in lower.chars() {
        if matches!(c, '\'' | '’' | '`') {
            continue; // (taken out before the words are split)
        }
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// Is this sentence (mostly) English?
pub fn is_english(text: &str) -> bool {
    let latin = text.chars().filter(char::is_ascii_alphabetic).count();
    let arabic = text.chars().filter(|c| ('\u{600}'..='\u{6FF}').contains(c)).count();
    latin >= 8 && latin > arabic * 2
}

/// `strHash`: FNV-style hash over the UTF-16 code units (a verse's wording, to tell identical verses apart)
pub fn str_hash(s: &str, seed: u32) -> i32 {
    let mut h = seed;
    for u in s.encode_utf16() {
        h ^= u as u32;
        h = h.wrapping_mul(16777619);
    }
    h as i32
}

const AL: usize = 4; // bytes of «ال» / «لل»

/// The soft form of a word, for forgiving quote matching (`soft`): no «و»/«ف» before «ال», no «ال»/«لل», letters that
/// sound alike as one (ث ص -> س, ذ ظ -> ز, ض -> د, ط -> ت, ق -> ك), no hamza, no final vowel letter, no long vowels
/// inside the word. ("أنه هكذا أحبب له العالم حسب بدء ابنه الوحيد" -> John 3:16.) (The JS keeps a cache: it is the
/// same function.)
pub fn soft(w: &str) -> String {
    let mut k = w;
    // w.replace(/^[وف](?=ال..)/, '')
    if let Some(c @ ('و' | 'ف')) = k.chars().next() {
        let r = &k[c.len_utf8()..];
        if r.starts_with("ال") && dots(&r[AL..], 2) {
            k = r;
        }
    }
    // .replace(/^(ال|لل)(?=..)/, '')
    if (k.starts_with("ال") || k.starts_with("لل")) && dots(&k[AL..], 2) {
        k = &k[AL..];
    }
    // /^[ء-ي]{2,}$/
    if jlen(k) < 2 || !k.chars().all(|c| ('\u{621}'..='\u{64A}').contains(&c)) {
        return k.to_string();
    }
    let mut m: Vec<char> = k
        .chars()
        .filter_map(|c| match c {
            'ث' | 'ص' => Some('س'),
            'ذ' | 'ظ' => Some('ز'),
            'ض' => Some('د'),
            'ط' => Some('ت'),
            'ق' => Some('ك'),
            'ء' => None,
            c => Some(c),
        })
        .collect();
    if m.len() > 3 && matches!(m.last(), Some('ا' | 'ه' | 'ي')) {
        m.pop();
    }
    let mut out = String::with_capacity(k.len());
    for (i, &c) in m.iter().enumerate() {
        if i > 0 && matches!(c, 'ا' | 'و' | 'ي') {
            continue;
        }
        out.push(c);
    }
    out
}

/// `lev1` (edit distance at most 1, on UTF-16 units) without copying the words: the alignments call it a few
/// hundred thousand times a sentence. The same steps as aca-text's lev1, which walks both words forward only.
fn lev1(a: &str, b: &str, la: usize, lb: usize) -> bool {
    if la.abs_diff(lb) > 1 {
        return false;
    }
    let (mut ia, mut ib) = (a.encode_utf16(), b.encode_utf16());
    let (mut ca, mut cb) = (ia.next(), ib.next());
    let (mut i, mut j, mut edits) = (0usize, 0usize, 0usize);
    while let (Some(x), Some(y)) = (ca, cb) {
        if x == y {
            i += 1;
            j += 1;
            ca = ia.next();
            cb = ib.next();
            continue;
        }
        edits += 1;
        if edits > 1 {
            return false;
        }
        if la > lb {
            i += 1;
            ca = ia.next();
        } else if lb > la {
            j += 1;
            cb = ib.next();
        } else {
            i += 1;
            j += 1;
            ca = ia.next();
            cb = ib.next();
        }
    }
    edits + (la - i) + (lb - j) <= 1
}

fn first_unit(s: &str) -> Option<u16> {
    s.encode_utf16().next()
}

/// `softEq`: two soft words are the same word: equal, or one letter apart (four letters or more; three letters with
/// the same first letter)
pub fn soft_eq(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (la, lb) = (jlen(a), jlen(b));
    (la >= 4 && lb >= 4 && lev1(a, b, la, lb)) || (la == 3 && lb == 3 && first_unit(a) == first_unit(b) && lev1(a, b, la, lb))
}

/// Finding a quote (FuzzyQuoteIndex) also takes a word with «و» in front where the other has none, its rest the same
/// and three letters or more: Google writes «وكلمه» for «والكلمة» (29 Nov on the church laptop, John 1:1 then had only
/// two words in a row). Not for following a reading: with it the screen ran a verse ahead of a reader who says "Next
/// verse" (18 Nov, Psalm 3, replayed).
pub fn quote_eq(a: &str, b: &str) -> bool {
    soft_eq(a, b)
        || (jlen(a) >= 4 && a.strip_prefix('و') == Some(b))
        || (jlen(b) >= 4 && b.strip_prefix('و') == Some(a))
}

// ---- what is said between a verse's words (23 Dec 2026, the user after the 19 Dec service: "Showed John 14:9 very late.
// Skip filler words in verse matching": «من رآني فقد رأى إيه فقد رأى …»)

/// What a speaker says between a verse's words that is not the verse's: what he asks the people («إيه؟», «مين؟»), says to
/// them («ها», «هللويا»), or says while thinking («يعني», «آآ»). Counted in the seven services of 1 to 19 Dec 2026 between
/// words of a quoted verse: «إيه» 80 times (with «وإيه», «لإيه», «الإيه»), then «ها», «هللويا», «ليه», «خلي بالكم», the rest
/// once or twice each. (Only such words: the more ordinary ones, «كمان», «النهارده», would let talk pass for a verse.)
const IDLE_AR: &[&str] = &[
    "ايه", "وايه", "فايه", "بايه", "لايه", "الايه", "كايه", "مين", "ومين", "لمين", "منين", "فين", "ليه", "وليه", "ازاي", "ها", "هاه", "ايوه", "ايوا", "اه",
    "يعني", "طيب", "طب", "بقي", "بقا", "كده", "كدا", "بس", "طبعا", "خلاص", "معلش", "بص", "بصوا", "بصو", "شوف", "شوفوا", "كمل", "كملوا", "كملها", "قولوا",
    "قولوها", "معايا", "صح", "مظبوط", "هللويا", "هلليلويا", "هاليلويا",
];
/// … and what is two words: said to the people. («خلي بالك»; «يا إخوة»)
const IDLE_AR_PAIRS: &[(&str, &[&str])] = &[
    ("خلي", &["بالك", "بالكم", "بالكوا"]),
    ("وخلي", &["بالك", "بالكم", "بالكوا"]),
    ("خد", &["بالك", "بالكم"]),
    ("خدوا", &["بالكم", "بالكوا"]),
    ("يا", &["اخوه", "اخوتي", "اخواتي", "احبايي", "حبايبي", "حبيبي", "جماعه", "شباب", "عم", "اخي", "استاذ"]),
];
/// The same in English (as enTokens has the words)
const IDLE_EN: &[&str] = &["uh", "uhh", "um", "umm", "uhm", "erm", "er", "hm", "hmm", "mm", "ah", "oh", "ok", "okay", "yeah", "amen", "hallelujah", "alleluia"];
const IDLE_EN_PAIRS: &[(&str, &[&str])] = &[("you", &["know"]), ("i", &["mean"])];

/// «آآ», «امم», «همم»: said while thinking
fn is_hum(w: &str) -> bool {
    let Some(first) = w.chars().next().filter(|c| matches!(c, 'ا' | 'ه')) else { return false };
    let rest = w.trim_start_matches(first);
    let (lead, m) = (jlen(w) - jlen(rest), jlen(rest));
    rest.chars().all(|c| c == 'م') && lead + m >= 2 && if first == 'ا' { m != 1 || lead >= 2 } else { m >= 1 && lead + m >= 3 }
}

/// The words of a quote that may be passed over: they part no two words of a verse, and do not count against it. A word
/// that is the verse's own counts as the verse's all the same («آية» is written as «إيه» here, «هللويا» ends psalms).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Idle {
    /// (each word) it may be passed over: a filler, or a word said again
    pub skip: Vec<bool>,
    /// (each word) where it was said again last, in a restart («فقد رأى إيه؟ فقد رأى الآب»); itself: it was not
    pub again: Vec<usize>,
    /// how many may be passed over
    pub n: usize,
}
impl Idle {
    /// The words without the ones passed over, and where `from` is among them
    pub fn without<S: AsRef<str> + Clone>(&self, words: &[S], from: usize) -> (Vec<S>, usize) {
        let kept = |a: usize, b: usize| (a..b.min(words.len())).filter(|&i| !self.skip[i]);
        (kept(0, words.len()).map(|i| words[i].clone()).collect(), kept(0, from).count())
    }
    /// How many of the words a..=b may be passed over
    pub fn between(&self, a: i64, b: i64) -> i64 {
        (a.max(0)..=b).filter(|&i| self.skip.get(i as usize) == Some(&true)).count() as i64
    }
}
/// Which of these words (qtokens, or enTokens) are fillers
pub fn fillers<S: AsRef<str>>(words: &[S], english: bool) -> Vec<bool> {
    let (one, two) = if english { (IDLE_EN, IDLE_EN_PAIRS) } else { (IDLE_AR, IDLE_AR_PAIRS) };
    let w: Vec<&str> = words.iter().map(AsRef::as_ref).collect();
    let n = w.len();
    let mut skip = vec![false; n];
    for i in 0..n {
        if one.contains(&w[i]) || (!english && is_hum(w[i])) {
            skip[i] = true;
        } else if i + 1 < n && two.iter().any(|(a, b)| *a == w[i] && b.contains(&w[i + 1])) {
            skip[i] = true;
            skip[i + 1] = true;
        }
    }
    skip
}
/// Which of them may be passed over: the fillers, and what is said a second time at once or after one («مجرب في كل إيه؟ في
/// كل شيء», «أجرة الخطية هي إيه؟ هي موت»)
pub fn idle_words<S: AsRef<str>>(words: &[S], english: bool) -> Idle {
    let w: Vec<&str> = words.iter().map(AsRef::as_ref).collect();
    let n = w.len();
    let mut skip = fillers(words, english);
    let mut again: Vec<usize> = (0..n).collect();
    let bare = |x: &'_ str| -> String { x.strip_prefix('و').filter(|r| jlen(r) >= 2).unwrap_or(x).to_string() };
    let same = |a: usize, b: usize| w[a] == w[b] || (!english && bare(w[a]) == bare(w[b]));
    let mut i = 1;
    while i < n {
        if skip[i] {
            i += 1;
            continue;
        }
        // (the words before this one, the fillers between left out)
        let mut p = i;
        while p > 0 && skip[p - 1] {
            p -= 1;
        }
        let Some(l) = (1..=p.min(n - i).min(5)).rev().find(|&l| (0..l).all(|k| !skip[i + k] && same(p - l + k, i + k))) else {
            i += 1;
            continue;
        };
        for k in 0..l {
            skip[i + k] = true;
            again[p - l + k] = i + k;
        }
        i += l;
    }
    let count = skip.iter().filter(|x| **x).count();
    Idle { skip, again, n: count }
}

/// What `alignWords` was given beside the words (its `o`).
/// joins: also the words the Bible writes as one and speech as two or three, and the other way round («ها أنا ذا» for
/// «هأنذا», Isaiah 43:19, and "Forgot so love the world" for "For God so loved…", both not found on 2 Dec; the KJV's
/// "any thing", "for ever"): two or three spoken words with one verse word, one spoken word with two. wj[i]: the spoken
/// words i, i+1 (and i+2) made soft as one word ([two, three]); without it the soft words are put together.
/// swaps: also two words next to each other said the other way round, «صارت دموعي لي خبزا» for «صارت لي دموعي خبزا»
/// (Psalm 42:3, 5 Dec at church: three in a row only, no card), when one of the two is not a common word. The two words
/// as written, not only near it: «بالصلاة والتضرعات» was taken for «والتضرعات بالصوم» (Daniel 9:3, 4 Dec replayed).
/// little: words that count 0 in blockC (the stretch's words that are not little words).
/// idle: the spoken words that may be passed over (not in the old rules).
/// bare: each spoken word made soft without its «و» or «ف» in front, "" when it has none («وأجرة الخطية» for «أجرة الخطية»:
/// made soft with it, its first vowel goes, «وجر»; not in the old rules).
#[derive(Default, Clone, Copy)]
pub struct AlignOpts<'a> {
    pub joins: bool,
    pub wj: Option<&'a [[String; 2]]>,
    pub little: Option<&'a HashSet<String>>,
    pub swaps: bool,
    pub idle: Option<&'a Idle>,
    pub bare: Option<&'a [String]>,
}
/// A match of the lining-up: the spoken words w0..=w1 are the verse's v0..=v1, worth `x`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub w0: usize,
    pub w1: usize,
    pub v0: usize,
    pub v1: usize,
    pub x: f64,
}

/// What `alignWords` returns: score, n (verse words matched), w0, w1 (span in the spoken words), v0, v1 (span in the
/// verse), fresh (verse words matched by spoken words from newFrom on), block, blockW, blockC.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Align {
    pub score: f64,
    pub n: i64,
    pub w0: i64,
    pub w1: i64,
    pub v0: i64,
    pub v1: i64,
    pub fresh: i64,
    pub block: i64,
    pub block_w: f64,
    pub block_c: i64,
}

// kinds of match 2..6: spoken words used, verse words used
const DI: [usize; 7] = [0, 0, 1, 2, 3, 1, 2];
const DJ: [usize; 7] = [0, 0, 1, 1, 1, 2, 2];

/// `alignWords(w, v, weight, newFrom, eq, o)`: lines up spoken words w with verse words v (both soft), each match worth
/// the word's rarity (eq: softEq unless said).
pub fn align_words<W: AsRef<str>, V: AsRef<str>>(
    w: &[W],
    v: &[V],
    weight: &dyn Fn(&str) -> f64,
    new_from: i64,
    eq: Option<&dyn Fn(&str, &str) -> bool>,
    o: &AlignOpts,
) -> Align {
    let wv: Vec<f64> = v.iter().map(|x| weight(x.as_ref())).collect();
    align_weighted(w, v, &wv, new_from, eq, o)
}

/// `alignWords` with the verse words' weights given (weight(v[j]) for each j: the weight function is pure).
pub fn align_weighted<W: AsRef<str>, V: AsRef<str>>(
    w: &[W],
    v: &[V],
    wv: &[f64],
    new_from: i64,
    eq: Option<&dyn Fn(&str, &str) -> bool>,
    o: &AlignOpts,
) -> Align {
    align_steps(w, v, wv, new_from, eq, o).0
}
/// … and the matches it is made of, in order
pub fn align_steps<W: AsRef<str>, V: AsRef<str>>(
    w: &[W],
    v: &[V],
    wv: &[f64],
    new_from: i64,
    eq: Option<&dyn Fn(&str, &str) -> bool>,
    o: &AlignOpts,
) -> (Align, Vec<Step>) {
    let eq: &dyn Fn(&str, &str) -> bool = eq.unwrap_or(&soft_eq);
    let mut kinds: Vec<usize> = if o.joins { vec![2, 3, 4, 5] } else { vec![2] };
    if o.swaps {
        kinds.push(6);
    }
    let real = |x: &str| -> i64 { if o.little.is_some_and(|l| l.contains(x)) { 0 } else { 1 } };
    let ww: Vec<&str> = w.iter().map(AsRef::as_ref).collect();
    let vv: Vec<&str> = v.iter().map(AsRef::as_ref).collect();
    let (nw, nv) = (ww.len(), vv.len());
    let n = (nw + 1) * (nv + 1);
    let at = |i: usize, j: usize| i * (nv + 1) + j;
    // what the matches need, worked out once
    let w_len3: Vec<bool> = ww.iter().map(|x| jlen(x) >= 3).collect();
    let v_len3: Vec<bool> = vv.iter().map(|x| jlen(x) >= 3).collect();
    let v_real: Vec<i64> = vv.iter().map(|x| real(x)).collect();
    // v[j-2] + v[j-1] (kind 5), and the spoken words put together (kinds 3, 4) when wj is not given
    let v_pair: Vec<String> = if o.joins { (0..nv).map(|j| if j >= 1 { format!("{}{}", vv[j - 1], vv[j]) } else { String::new() }).collect() } else { Vec::new() };
    let own_wj: Vec<[String; 2]> = if o.joins && o.wj.is_none() {
        (0..nw)
            .map(|i| {
                let two = if i + 1 < nw { format!("{}{}", ww[i], ww[i + 1]) } else { String::new() };
                let three = if i + 2 < nw { format!("{}{}{}", ww[i], ww[i + 1], ww[i + 2]) } else { String::new() };
                [two, three]
            })
            .collect()
    } else {
        Vec::new()
    };
    let wj: &[[String; 2]] = o.wj.unwrap_or(&own_wj);
    // (a verse's word without its «و» or «ف» in front, when three letters are left: «فجميع الذين لمسوه»)
    let v_bare: Vec<&str> = vv.iter().map(|x| x.strip_prefix(['و', 'ف']).filter(|r| o.bare.is_some() && jlen(r) >= 3).unwrap_or("")).collect();
    let joined = |i: usize, k: usize| -> &str { wj.get(i).map_or("", |p| p[k - 2].as_str()) };
    // (one that may be passed over is the verse's word only when it is that very word: «إزاي» is not «إذ»)
    let passed = |i: usize| o.idle.is_some_and(|x| x.skip.get(i) == Some(&true));
    // does a match of kind k end with spoken word i-1 and verse word j-1? (2: one for one; 3, 4: two or three spoken
    // words for one verse word; 5: one spoken word for two verse words; 6: two words the other way round)
    let hit = |i: usize, j: usize, k: usize| -> bool {
        match k {
            2 => {
                (if passed(i - 1) { ww[i - 1] == vv[j - 1] } else { eq(ww[i - 1], vv[j - 1]) })
                    || o.bare.is_some_and(|b| {
                        let (b, v) = (b[i - 1].as_str(), v_bare[j - 1]);
                        (!b.is_empty() && (b == vv[j - 1] || b == v)) || (!v.is_empty() && v == ww[i - 1])
                    })
            }
            5 => j >= 2 && w_len3[i - 1] && !passed(i - 1) && eq(ww[i - 1], &v_pair[j - 1]),
            6 => {
                i >= 2
                    && j >= 2
                    && ww[i - 2] == vv[j - 1]
                    && ww[i - 1] == vv[j - 2]
                    && vv[j - 2] != vv[j - 1]
                    && wv[j - 2].max(wv[j - 1]) >= 3.0
            }
            _ => {
                if i < k - 1 || !v_len3[j - 1] {
                    return false;
                }
                let s = joined(i + 1 - k, k - 1);
                !s.is_empty() && eq(s, vv[j - 1])
            }
        }
    };
    let mut dp = vec![0f64; n];
    let mut cnt = vec![0i64; n];
    let mut mv = vec![0u8; n];
    let mut hits = vec![0u8; n];
    for i in 1..=nw {
        for j in 1..=nv {
            let (mut best, mut c, mut m, mut hs) = (dp[at(i - 1, j)], cnt[at(i - 1, j)], 0u8, 0u8);
            if dp[at(i, j - 1)] > best {
                best = dp[at(i, j - 1)];
                c = cnt[at(i, j - 1)];
                m = 1;
            }
            for &k in &kinds {
                if !hit(i, j, k) {
                    continue;
                }
                hs |= 1 << k;
                let (pi, pj) = (i - DI[k], j - DJ[k]);
                // (dp + weight(v[j-1])) + (weight(v[j-2]) or 0), in the JS's order
                let x = dp[at(pi, pj)] + wv[j - 1] + if k >= 5 { wv[j - 2] } else { 0.0 };
                if x > best {
                    best = x;
                    c = cnt[at(pi, pj)] + DJ[k] as i64;
                    m = k as u8;
                }
            }
            dp[at(i, j)] = best;
            cnt[at(i, j)] = c;
            mv[at(i, j)] = m;
            hits[at(i, j)] = hs;
        }
    }
    // walk back to find where the matched words are
    let (mut i, mut j) = (nw, nv);
    let (mut w0, mut w1, mut v0, mut v1, mut fresh) = (nw as i64, -1i64, nv as i64, -1i64, 0i64);
    let mut steps: Vec<Step> = Vec::new();
    while i > 0 && j > 0 {
        let m = mv[at(i, j)] as usize;
        if m == 0 {
            i -= 1;
            continue;
        }
        if m == 1 {
            j -= 1;
            continue;
        }
        let (si, sj) = (i - DI[m], j - DJ[m]);
        w0 = si as i64;
        v0 = sj as i64;
        if w1 < 0 {
            w1 = i as i64 - 1;
            v1 = j as i64 - 1;
        }
        // (a word said before and said again just now is new)
        let last = o.idle.map_or(i - 1, |x| x.again.get(i - 1).copied().unwrap_or(i - 1));
        if last as i64 >= new_from {
            fresh += DJ[m] as i64;
        }
        steps.push(Step { w0: si, w1: i - 1, v0: sj, v1: j - 1, x: dp[at(i, j)] - dp[at(si, sj)] });
        i = si;
        j = sj;
    }
    steps.reverse();
    // block: the longest stretch of the verse said in its order — each matched word at most one word on from the one
    // before, in what was said and in the verse («الله العالم حتى … ابنه الوحيد» is five) — and what its words weigh. A
    // quote is said in one stretch; words that only happen to be in a verse are scattered over it. Looked for among all
    // the words that match, not only those the lining-up above kept: words a line has twice («حس دوي مطر يغمرنا. حس دوي
    // مطر في وسطنا») were lined up across its two halves, three in a row, when four had been sung in their order (2 Dec).
    let (mut block, mut block_w, mut block_c) = (0i64, 0f64, 0i64);
    let mut cc_n = vec![0i64; n];
    let mut cw_n = vec![0f64; n];
    let mut ccc_n = vec![0i64; n];
    for i in 1..=nw {
        for j in 1..=nv {
            let hs = hits[at(i, j)];
            if hs == 0 {
                continue;
            }
            let (mut bc, mut bw, mut bcc) = (0i64, 0f64, 0i64);
            for &k in &kinds {
                if hs & (1 << k) == 0 {
                    continue;
                }
                let (si, sj) = (i - DI[k], j - DJ[k]); // (where it starts, as a count of words before it)
                let (mut pc, mut pw, mut pcc) = (0i64, 0f64, 0i64);
                // (the one before ends right before it, or one word before, the words passed over not counted)
                let mut a = si;
                let mut left = 1;
                while a >= 1 && left >= 0 {
                    let mut b = sj;
                    while b >= 1 && b + 1 >= sj {
                        let c2 = cc_n[at(a, b)];
                        if c2 > pc || (c2 == pc && cw_n[at(a, b)] > pw) {
                            pc = c2;
                            pw = cw_n[at(a, b)];
                            pcc = ccc_n[at(a, b)];
                        }
                        b -= 1;
                    }
                    a -= 1;
                    if !o.idle.is_some_and(|x| x.skip.get(a) == Some(&true)) {
                        left -= 1;
                    }
                }
                let c = pc + DJ[k] as i64;
                let cw = pw + wv[j - 1] + if k >= 5 { wv[j - 2] } else { 0.0 };
                let cc = pcc + v_real[j - 1] + if k >= 5 { v_real[j - 2] } else { 0 };
                if c > bc || (c == bc && cw > bw) {
                    bc = c;
                    bw = cw;
                    bcc = cc;
                }
            }
            cc_n[at(i, j)] = bc;
            cw_n[at(i, j)] = bw;
            ccc_n[at(i, j)] = bcc;
            if bc > block || (bc == block && bw > block_w) {
                block = bc;
                block_w = bw;
                block_c = bcc;
            }
        }
    }
    (Align { score: dp[at(nw, nv)], n: cnt[at(nw, nv)], w0, w1, v0, v1, fresh, block, block_w, block_c }, steps)
}

/// English little words (as enTokens has them): they are in talk and in verses alike, and say nothing of which verse
pub static EN_LITTLE: LazyLock<HashSet<String>> = LazyLock::new(|| {
    ("a an the and or but if by of to in on at for from with as so that this these those it its he his him she her they them \
      their we us our you your i me my mine is are was were be been am will shall may might can could would should do does did not no nor all any \
      some which who whom whose what when where there then than unto upon into out up also even let have has had")
        .split(' ')
        .filter_map(|x| en_tokens(x).into_iter().next())
        .collect()
});

/// words that bring in a quote: يقول بيقول بتقول هيقول يقولك, قال قالت قالوا, مكتوب, الكتاب, الآية (not «نقول»: "let us say")
pub fn is_quote_intro(w: &str) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("^(?:[وف]?(?:[به]?[يت])قول(?:[كيه]|لك|لي|له|لنا|لهم)?|[وف]?قال(?:ت|وا|[كيه]|لك|لي|له|لهم|لنا)?|مكتوب|[وف]?الكتاب|[وف]?الايه)$")
            .expect("QUOTE_INTRO")
    });
    RE.is_match(w)
}

/// Do these words, the last ones before a quote, bring it in as the Bible's: «مكتوب عنك …», «الكتاب بيقول …», «الرب يسوع قال …»?
/// (Stricter than `is_quote_intro`: «قال لي» is in all talk.)
pub fn is_written<S: AsRef<str>>(before: &[S]) -> bool {
    let w: Vec<&str> = before.iter().map(AsRef::as_ref).collect();
    let said = |x: &str| is_quote_intro(x);
    w.iter().any(|x| matches!(*x, "مكتوب" | "الكتاب" | "الايه"))
        || w.windows(2).any(|p| matches!(p[0], "المسيح" | "يسوع" | "الرب") && said(p[1]) || said(p[0]) && matches!(p[1], "المسيح" | "يسوع" | "الرب"))
}

/// A verse without the note after it, which five letters end with («-كتبت إلى أهل أفسس من رومية على يد تيخيكس-»): to name the
/// letter is not to quote that («رسالة بولس الرسول إلى أهل أفسس الأصحاح السادس» put Ephesians 6:24 up. 23 Dec 2026)
pub fn without_note(verse: &str) -> &str {
    let note = verse.strip_suffix('-').and_then(|t| t.rfind(" -")).filter(|&i| qtokens(&verse[i..]).iter().any(|w| w == "كتبت"));
    note.map_or(verse, |i| &verse[..i])
}

/// `verseSimilarity`: how much of a verse's text was just said (used to follow the reader into the next verse).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Similarity {
    pub n: i64,
    pub cover: f64,
    pub score: f64,
    pub starts_at: i64,
    pub ends_at: i64,
    pub dense: f64,
    /// the verse's words (not there when nothing was said or the verse has no words)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub len: Option<usize>,
}

pub fn verse_similarity<S: AsRef<str>>(words: &[S], verse_text: &str, idf_of: Option<&dyn Fn(&str) -> f64>) -> Similarity {
    let w: Vec<String> = words.iter().map(|x| soft(x.as_ref())).filter(|x| !x.is_empty()).collect();
    let v: Vec<String> = qtokens(verse_text).iter().map(|x| soft(x)).filter(|x| !x.is_empty()).collect();
    if w.is_empty() || v.is_empty() {
        return Similarity { n: 0, cover: 0.0, score: 0.0, starts_at: -1, ends_at: -1, dense: 0.0, len: None };
    }
    let one = |_: &str| 1.0;
    let a = align_words(&w, &v, idf_of.unwrap_or(&one), 0, None, &AlignOpts::default());
    Similarity {
        n: a.n,
        cover: a.n as f64 / v.len() as f64,
        score: a.score,
        starts_at: if a.n != 0 { a.v0 } else { -1 },
        ends_at: if a.n != 0 { a.v1 } else { -1 },
        dense: if a.n != 0 { a.n as f64 / (a.w1 - a.w0 + 1) as f64 } else { 0.0 },
        len: Some(v.len()),
    }
}

/// `Math.log` as V8 computes it (fdlibm's __ieee754_log, which V8 uses): the platform's `ln` can differ in the last bit
/// (the Windows runtime's did for 92 of the idf values), and the quote weights are sums of these.
pub fn js_log(x: f64) -> f64 {
    const LN2_HI: f64 = 6.931_471_803_691_238_164_90e-01;
    const LN2_LO: f64 = 1.908_214_929_270_587_700_02e-10;
    const TWO54: f64 = 1.801_439_850_948_198_400_00e+16;
    const LG1: f64 = 6.666_666_666_666_735_130e-01;
    const LG2: f64 = 3.999_999_999_940_941_908e-01;
    const LG3: f64 = 2.857_142_874_366_239_149e-01;
    const LG4: f64 = 2.222_219_843_214_978_396e-01;
    const LG5: f64 = 1.818_357_216_161_805_012e-01;
    const LG6: f64 = 1.531_383_769_920_937_332e-01;
    const LG7: f64 = 1.479_819_860_511_658_591e-01;
    let mut x = x;
    let bits = x.to_bits();
    let mut hx = (bits >> 32) as i32;
    let lx = bits as u32;
    let mut k: i32 = 0;
    if hx < 0x0010_0000 {
        // x < 2**-1022
        if ((hx & 0x7fff_ffff) as u32 | lx) == 0 {
            return f64::NEG_INFINITY; // log(+-0) = -inf
        }
        if hx < 0 {
            return f64::NAN; // log(-#) = NaN
        }
        k -= 54;
        x *= TWO54; // subnormal number, scale up x
        hx = (x.to_bits() >> 32) as i32;
    }
    if hx >= 0x7ff0_0000 {
        return x + x;
    }
    k += (hx >> 20) - 1023;
    hx &= 0x000f_ffff;
    let i = (hx + 0x95f64) & 0x10_0000;
    // normalize x or x/2
    x = f64::from_bits(((((hx | (i ^ 0x3ff0_0000)) as u32) as u64) << 32) | (x.to_bits() & 0xffff_ffff));
    k += i >> 20;
    let f = x - 1.0;
    let dk = k as f64;
    if (0x000f_ffff & (2 + hx)) < 3 {
        // -2**-20 <= f < 2**-20
        if f == 0.0 {
            return if k == 0 { 0.0 } else { dk * LN2_HI + dk * LN2_LO };
        }
        let r = f * f * (0.5 - 0.333_333_333_333_333_33 * f);
        return if k == 0 { f - r } else { dk * LN2_HI - ((r - dk * LN2_LO) - f) };
    }
    let s = f / (2.0 + f);
    let z = s * s;
    let mut i = hx - 0x6147a;
    let w = z * z;
    let j = 0x6b851 - hx;
    let t1 = w * (LG2 + w * (LG4 + w * LG6));
    let t2 = z * (LG1 + w * (LG3 + w * (LG5 + w * LG7)));
    i |= j;
    let r = t2 + t1;
    if i > 0 {
        let hfsq = 0.5 * f * f;
        if k == 0 { f - (hfsq - s * (hfsq + r)) } else { dk * LN2_HI - ((hfsq - (s * (hfsq + r) + dk * LN2_LO)) - f) }
    } else if k == 0 {
        f - s * (f - r)
    } else {
        dk * LN2_HI - ((s * (f - r) - dk * LN2_LO) - f)
    }
}

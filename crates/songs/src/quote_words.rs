//! Copies of helpers from the quotes range of engine.js that the song rules use (aca-quotes owns them; merge them when
//! both crates are done): soft (1050), softEq / quoteEq (1064-1070), spoken (845), alignWords (1082-1155, only what
//! SongLines asks of it: o.joins with o.wj, eq = quoteEq; no o.swaps, no o.little, no blockC).

use crate::words::lev1;
use aca_text::util::{all_ar, dots, jlen};

/// The word as the forgiving quote matching compares it: no «و»/«ف» before «ال», no «ال», letters that sound alike
/// merged, no long vowels after the first letter, no final vowel.
pub fn soft(w: &str) -> String {
    let mut k = w;
    if let Some(c @ ('و' | 'ف')) = k.chars().next() {
        let r = &k[c.len_utf8()..];
        if r.starts_with("ال") && dots(&r["ال".len()..], 2) {
            k = r;
        }
    }
    if (k.starts_with("ال") || k.starts_with("لل")) && dots(&k["ال".len()..], 2) {
        k = &k["ال".len()..];
    }
    if k.chars().count() >= 2 && all_ar(k) {
        let mut c: Vec<char> = k
            .chars()
            .filter_map(|ch| match ch {
                'ث' | 'ص' => Some('س'),
                'ذ' | 'ظ' => Some('ز'),
                'ض' => Some('د'),
                'ط' => Some('ت'),
                'ق' => Some('ك'),
                'ء' => None,
                x => Some(x),
            })
            .collect();
        if c.len() > 3 && matches!(c.last(), Some('ا' | 'ه' | 'ي')) {
            c.pop();
        }
        let Some((&first, rest)) = c.split_first() else { return String::new() };
        let mut out = String::with_capacity(k.len());
        out.push(first);
        out.extend(rest.iter().filter(|ch| !matches!(ch, 'ا' | 'و' | 'ي')));
        return out;
    }
    k.to_string()
}

fn first_unit(s: &str) -> Option<u16> {
    s.encode_utf16().next()
}
pub fn soft_eq(a: &str, b: &str) -> bool {
    let (la, lb) = (jlen(a), jlen(b));
    a == b || (la >= 4 && lb >= 4 && lev1(a, b)) || (la == 3 && lb == 3 && first_unit(a) == first_unit(b) && lev1(a, b))
}
/// softEq, and a word with «و» in front where the other has none, its rest the same and three letters or more
pub fn quote_eq(a: &str, b: &str) -> bool {
    soft_eq(a, b)
        || (jlen(a) >= 4 && a.strip_prefix('و') == Some(b))
        || (jlen(b) >= 4 && b.strip_prefix('و') == Some(a))
}

/// Spoken (Egyptian) forms of written words: «محلى», «محلاها», «ماحلى» … are «ما أحلى», «ما أحلاها» … (normalized words in,
/// normalized words out; `/^م(?:ا)?حل(ي|ا|اه|اها|اك|اكي|اكم|اهم)$/`)
pub fn spoken<S: AsRef<str>>(words: &[S]) -> Vec<String> {
    let mut out = Vec::with_capacity(words.len() + 2);
    for w in words {
        let w = w.as_ref();
        let r = w.strip_prefix('م').map(|r| r.strip_prefix('ا').unwrap_or(r)).and_then(|r| r.strip_prefix("حل"));
        match r {
            Some(e) if matches!(e, "ي" | "ا" | "اه" | "اها" | "اك" | "اكي" | "اكم" | "اهم") => {
                out.push("ما".to_string());
                out.push(format!("احل{e}"));
            }
            _ => out.push(w.to_string()),
        }
    }
    out
}

/// What alignWords returns (without blockC): score, n (verse words matched), w0, w1 (span in the spoken words), v0, v1
/// (span in the verse), fresh (verse words matched by spoken words from newFrom on), block, blockW.
#[derive(Debug, Clone, Copy, PartialEq)]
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
}

// kinds of match 2..5: spoken words used, verse words used
const DI: [usize; 6] = [0, 0, 1, 2, 3, 1];
const DJ: [usize; 6] = [0, 0, 1, 1, 1, 2];

/// `alignWords(w, v, weight, newFrom, quoteEq, { joins: true, wj })`: lines up spoken words w with verse words v (both
/// soft), each match worth the word's rarity (wv: the weight of each verse word). o.joins: also two or three spoken words
/// with one verse word, one spoken word with two; wj[i]: the spoken words i, i+1 (and i+2) made soft as one word.
pub fn align_words<V: AsRef<str>>(w: &[String], v: &[V], wv: &[f64], new_from: usize, wj: &[[String; 2]]) -> Align {
    const KINDS: [usize; 4] = [2, 3, 4, 5];
    let (nw, nv) = (w.len(), v.len());
    let size = (nw + 1) * (nv + 1);
    let at = |i: usize, j: usize| i * (nv + 1) + j;
    let mut dp = vec![0f64; size];
    let mut cnt = vec![0i64; size];
    let mut mv = vec![0u8; size];
    let mut hits = vec![0u8; size];
    let vs = |j: usize| v[j].as_ref();
    let joined = |i: usize, n: usize| -> &str { wj.get(i).map_or("", |x| x[n - 2].as_str()) };
    // does a match of kind k end with spoken word i-1 and verse word j-1? (2: one for one; 3, 4: two or three spoken
    // words for one verse word; 5: one spoken word for two verse words)
    let hit = |i: usize, j: usize, k: usize| -> bool {
        match k {
            2 => quote_eq(&w[i - 1], vs(j - 1)),
            5 => j >= 2 && jlen(&w[i - 1]) >= 3 && quote_eq(&w[i - 1], &format!("{}{}", vs(j - 2), vs(j - 1))),
            _ => {
                i >= k - 1 && jlen(vs(j - 1)) >= 3 && {
                    let jw = joined(i + 1 - k, k - 1);
                    !jw.is_empty() && quote_eq(jw, vs(j - 1))
                }
            }
        }
    };
    for i in 1..=nw {
        for j in 1..=nv {
            let (mut best, mut c, mut m, mut hs) = (dp[at(i - 1, j)], cnt[at(i - 1, j)], 0u8, 0u8);
            if dp[at(i, j - 1)] > best {
                best = dp[at(i, j - 1)];
                c = cnt[at(i, j - 1)];
                m = 1;
            }
            for k in KINDS {
                if !hit(i, j, k) {
                    continue;
                }
                hs |= 1 << k;
                let (pi, pj) = (i - DI[k], j - DJ[k]);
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
        if i - 1 >= new_from {
            fresh += DJ[m] as i64;
        }
        i = si;
        j = sj;
    }
    // block: the longest stretch of the verse said in its order — each matched word at most one word on from the one
    // before, in what was said and in the verse — and what its words weigh. Looked for among all the words that match,
    // not only those the lining-up above kept: words a line has twice («حس دوي مطر يغمرنا. حس دوي مطر في وسطنا») were
    // lined up across its two halves, three in a row, when four had been sung in their order (2 Dec).
    let (mut block, mut block_w) = (0i64, 0f64);
    let mut cc = vec![0i64; size];
    let mut cw = vec![0f64; size];
    for i in 1..=nw {
        for j in 1..=nv {
            let hs = hits[at(i, j)];
            if hs == 0 {
                continue;
            }
            let (mut bc, mut bw) = (0i64, 0f64);
            for k in KINDS {
                if hs & (1 << k) == 0 {
                    continue;
                }
                let (si, sj) = (i as isize - DI[k] as isize, j as isize - DJ[k] as isize); // (where it starts, as a count of words before it)
                let (mut pc, mut pw) = (0i64, 0f64);
                let mut a = si;
                while a >= (si - 1).max(1) {
                    // (the one before ends right before it, or one word before)
                    let mut b = sj;
                    while b >= (sj - 1).max(1) {
                        let x = at(a as usize, b as usize);
                        if cc[x] > pc || (cc[x] == pc && cw[x] > pw) {
                            pc = cc[x];
                            pw = cw[x];
                        }
                        b -= 1;
                    }
                    a -= 1;
                }
                let c = pc + DJ[k] as i64;
                let cwv = pw + wv[j - 1] + if k >= 5 { wv[j - 2] } else { 0.0 };
                if c > bc || (c == bc && cwv > bw) {
                    bc = c;
                    bw = cwv;
                }
            }
            cc[at(i, j)] = bc;
            cw[at(i, j)] = bw;
            if bc > block || (bc == block && bw > block_w) {
                block = bc;
                block_w = bw;
            }
        }
    }
    Align { score: dp[at(nw, nv)], n: cnt[at(nw, nv)], w0, w1, v0, v1, fresh, block, block_w }
}

/// The longest stretch of `v` said in its order (each matched word at most one word on from the one before, in what was
/// said and in `v`, as `align_words`' block) that ends among the words from `from` on
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Stretch {
    /// how many words of `v`, and what they weigh
    pub n: i64,
    pub w: f64,
    /// where it begins in the words said, and in `v`
    pub w0: usize,
    pub v0: usize,
}
/// (w, wj: as for `align_words`; buf: kept from one call to the next)
pub fn stretch<V: AsRef<str>>(w: &[String], v: &[V], wv: &[f64], from: usize, wj: &[[String; 2]], buf: &mut Vec<Stretch>) -> Stretch {
    let (nw, nv) = (w.len(), v.len());
    let at = |i: usize, j: usize| i * (nv + 1) + j;
    buf.clear();
    buf.resize((nw + 1) * (nv + 1), Stretch::default());
    let lens: Vec<usize> = v.iter().map(|x| jlen(x.as_ref())).collect();
    let mut best = Stretch::default();
    let better = |a: &Stretch, b: &Stretch| a.w > b.w || (a.w == b.w && a.n > b.n);
    for i in 1..=nw {
        let (one, lw) = (&w[i - 1], jlen(&w[i - 1]));
        for j in 1..=nv {
            let vj = v[j - 1].as_ref();
            let mut c = Stretch::default();
            for k in [2usize, 3, 4, 5] {
                let hit = match k {
                    2 => quote_eq(one, vj),
                    5 => j >= 2 && lw >= 3 && lw.abs_diff(lens[j - 1] + lens[j - 2]) <= 1 && quote_eq(one, &format!("{}{vj}", v[j - 2].as_ref())),
                    _ => i >= k - 1 && lens[j - 1] >= 3 && wj.get(i + 1 - k).is_some_and(|x| !x[k - 3].is_empty() && quote_eq(&x[k - 3], vj)),
                };
                if !hit {
                    continue;
                }
                let (si, sj) = (i - DI[k], j - DJ[k]);
                let mut p = Stretch::default();
                for a in si.saturating_sub(1).max(1)..=si {
                    for b in sj.saturating_sub(1).max(1)..=sj {
                        if better(&buf[at(a, b)], &p) {
                            p = buf[at(a, b)];
                        }
                    }
                }
                let (w0, v0) = if p.n > 0 { (p.w0, p.v0) } else { (si, sj) };
                let x = Stretch { n: p.n + DJ[k] as i64, w: p.w + wv[j - 1] + if k == 5 { wv[j - 2] } else { 0.0 }, w0, v0 };
                if better(&x, &c) {
                    c = x;
                }
            }
            if c.n > 0 {
                buf[at(i, j)] = c;
                if i > from && better(&c, &best) {
                    best = c;
                }
            }
        }
    }
    best
}

/// `wj` for alignWords: the spoken words i, i+1 (and i+2) made soft as one word ("" past the end)
pub fn joins(words: &[String]) -> Vec<[String; 2]> {
    let n = words.len();
    (0..n)
        .map(|i| {
            [
                if i + 1 < n { soft(&format!("{}{}", words[i], words[i + 1])) } else { String::new() },
                if i + 2 < n { soft(&format!("{}{}{}", words[i], words[i + 1], words[i + 2])) } else { String::new() },
            ]
        })
        .collect()
}

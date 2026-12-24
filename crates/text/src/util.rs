//! Helpers with the JS semantics the rules were written against (UTF-16 lengths, `\s`, `.`), and the word
//! helpers other crates reuse: `skel`, `lev1`, `lev_max`, `edit_dist`, `qtokens`, `en_stem`, `un_al`, `bare_name`.

use crate::normalize::normalize;

/// JS `\s`: ECMAScript white space and line terminators (not U+0085, which Rust's `\s` has).
pub fn is_js_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}'
        | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}')
}
/// `[ء-ي]`
pub fn is_ar(c: char) -> bool {
    ('\u{621}'..='\u{64A}').contains(&c)
}
/// `/^[ء-ي]+$/`
pub fn all_ar(s: &str) -> bool {
    !s.is_empty() && s.chars().all(is_ar)
}
/// `/^\d+$/` (JS `\d` is ASCII)
pub fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
/// JS `s.length`: UTF-16 code units.
pub fn jlen(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}
/// JS `(?=.{n})` at the start of `s`: n code units, none of them a line terminator.
pub fn dots(s: &str, n: usize) -> bool {
    if n == 0 {
        return true;
    }
    let mut u = 0;
    for c in s.chars() {
        if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            return false;
        }
        u += c.len_utf16();
        if u >= n {
            return true;
        }
    }
    false
}
/// JS `t[i]` on a token list: "" past the end (tokens are never empty, so "" stands for `undefined`).
pub fn at(t: &[String], i: usize) -> &str {
    t.get(i).map_or("", String::as_str)
}
/// `at` for an index that may be below 0.
pub fn ati(t: &[String], i: isize) -> &str {
    if i < 0 { "" } else { at(t, i as usize) }
}
/// The string without its first character (JS `w.slice(1)` on a BMP string).
pub fn rest1(w: &str) -> &str {
    w.chars().next().map_or("", |c| &w[c.len_utf8()..])
}

fn al_at(s: &str) -> bool {
    s.starts_with("ال") || s.starts_with("لل")
}
const AL: usize = 4; // bytes of «ال» / «لل»

/// `unAl`: `w.replace(/^(?:و|ف|ب|ل)?(?:ال|لل)(?=...)/, '')`
pub fn un_al(w: &str) -> &str {
    if let Some(c) = w.chars().next() {
        if matches!(c, 'و' | 'ف' | 'ب' | 'ل') {
            let r = &w[c.len_utf8()..];
            if al_at(r) && dots(&r[AL..], 3) {
                return &r[AL..];
            }
        }
    }
    if al_at(w) && dots(&w[AL..], 3) {
        return &w[AL..];
    }
    w
}
/// `bareName`: "لحبقوق", "بيوحنا", "والرؤيا": the name without a joined-on و / ف / ب / ل and «ال»
/// (`w.replace(/^[وفبل]?(?:ال|لل)?(?=....)/, '')`)
pub fn bare_name(w: &str) -> &str {
    if let Some(c) = w.chars().next() {
        if matches!(c, 'و' | 'ف' | 'ب' | 'ل') {
            let r = &w[c.len_utf8()..];
            if al_at(r) && dots(&r[AL..], 4) {
                return &r[AL..];
            }
            if dots(r, 4) {
                return r;
            }
        }
    }
    if al_at(w) && dots(&w[AL..], 4) {
        return &w[AL..];
    }
    w
}
/// `stripAl`: `w.replace(/^و(?=..)/, '').replace(/^(ال|لل)(?=..)/, '')`
pub fn strip_al(w: &str) -> &str {
    let w = match w.strip_prefix('و') {
        Some(r) if dots(r, 2) => r,
        _ => w,
    };
    if al_at(w) && dots(&w[AL..], 2) { &w[AL..] } else { w }
}

/// Speech engines spell sung titles loosely: "تفوك" / "التفوق" for «تفك», "زبيحة" for «ذبيحة», "نفس" for
/// «نفسي». The skeleton keeps the consonants (no long vowels, no final vowel) and merges letters that
/// sound alike in Egyptian Arabic (ق/ك, ذ/ظ/ز, ث/ص/س, ط/ت, ض/د).
pub fn skel(w: &str) -> String {
    let k = strip_al(w);
    if k.chars().count() < 2 || !all_ar(k) {
        return k.to_string();
    }
    let mut c: Vec<char> = k.chars().collect();
    if c.len() > 3 && matches!(c.last(), Some('ا' | 'ه' | 'ي')) {
        c.pop();
    }
    let mut out = String::with_capacity(k.len());
    for (i, &ch) in c.iter().enumerate() {
        if i > 0 && matches!(ch, 'ا' | 'و' | 'ي') {
            continue;
        }
        out.push(match ch {
            'ق' => 'ك',
            'ذ' | 'ظ' => 'ز',
            'ث' | 'ص' => 'س',
            'ط' => 'ت',
            'ض' => 'د',
            c => c,
        });
    }
    out
}

/// true when the edit distance is at most 1
pub fn lev1(a: &str, b: &str) -> bool {
    let a: Vec<u16> = a.encode_utf16().collect();
    let b: Vec<u16> = b.encode_utf16().collect();
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let (mut i, mut j, mut edits) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            i += 1;
            j += 1;
            continue;
        }
        edits += 1;
        if edits > 1 {
            return false;
        }
        if a.len() > b.len() {
            i += 1;
        } else if b.len() > a.len() {
            j += 1;
        } else {
            i += 1;
            j += 1;
        }
    }
    edits + (a.len() - i) + (b.len() - j) <= 1
}

/// The edits between a and b (two letters swapped count as one), or -1 when more than max (the search boxes: «هعدي» for
/// «هاعدي»; moved into the engine from the console's song search on 8 Dec 2026)
pub fn lev_max(a: &str, b: &str, max: i64) -> i64 {
    let a: Vec<u16> = a.encode_utf16().collect();
    let b: Vec<u16> = b.encode_utf16().collect();
    if (a.len() as i64 - b.len() as i64).abs() > max {
        return -1;
    }
    let mut pp: Option<Vec<i64>> = None;
    let mut prev: Vec<i64> = (0..=b.len() as i64).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i as i64; b.len() + 1];
        let mut low = i as i64;
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + i64::from(a[i - 1] != b[j - 1]));
            if let Some(pp) = &pp {
                if j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    cur[j] = cur[j].min(pp[j - 2] + 1);
                }
            }
            low = low.min(cur[j]);
        }
        if low > max {
            return -1;
        }
        pp = Some(prev);
        prev = cur;
    }
    if prev[b.len()] <= max { prev[b.len()] } else { -1 }
}

/// Levenshtein distance (UTF-16 code units, as the JS counts them)
pub fn edit_dist(a: &str, b: &str) -> usize {
    let a: Vec<u16> = a.encode_utf16().collect();
    let b: Vec<u16> = b.encode_utf16().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Quote words: normalized, no numbers. "و" / "ف" before "ال" come and go when people quote ("والرب راعي…" for
/// «الرب راعي…»), so they don't count.
pub fn qtokens(text: &str) -> Vec<String> {
    normalize(text)
        .split(' ')
        .filter(|w| !w.is_empty() && !is_digits(w))
        .map(|w| match w.chars().next() {
            Some(c @ ('و' | 'ف')) => {
                let r = &w[c.len_utf8()..];
                if r.starts_with("ال") && dots(&r[AL..], 2) { r.to_string() } else { w.to_string() }
            }
            _ => w.to_string(),
        })
        .collect()
}

/// English stem: believeth / believes / believing -> believ
pub fn en_stem(w: &str) -> String {
    let len = jlen(w);
    if len > 5 && w.ends_with("ies") {
        return format!("{}y", &w[..w.len() - 3]);
    }
    let mut w = w;
    if len > 5 && (w.ends_with("eth") || w.ends_with("est") || w.ends_with("ing")) {
        w = &w[..w.len() - 3];
    } else if len > 4 && (w.ends_with("ed") || w.ends_with("es")) {
        w = &w[..w.len() - 2];
    } else if len > 3 && w.ends_with('s') && !w.ends_with("ss") {
        w = &w[..w.len() - 1];
    }
    if jlen(w) > 3 && w.ends_with('e') {
        w = &w[..w.len() - 1];
    }
    w.to_string()
}

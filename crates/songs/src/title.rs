//! splitTitle (engine.js 2126-2148): a video's title cut into the names it holds. The JS regexes are matched by hand
//! here (their lookbehinds, ASCII-only `i` and `\b`, JS `\s`), on characters: every class in them is in the BMP, so
//! that is the same as the JS's UTF-16 code units.

use crate::lists::BRACKET_JUNK;
use aca_text::util::is_js_space;

const EXT: [&str; 8] = ["wmv", "mp4", "mp3", "avi", "mov", "flv", "mkv", "webm"];
const OPEN: [char; 4] = ['(', '[', '{', '【'];
const CLOSE: [char; 4] = [')', ']', '}', '】'];

fn ar_block(c: char) -> bool {
    ('\u{600}'..='\u{6FF}').contains(&c)
}
fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}
/// JS `s.trim()`
pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}
/// JS `\s*` from q: how many
fn sp(t: &[char], q: usize) -> usize {
    t.get(q..).map_or(0, |r| r.iter().take_while(|c| is_js_space(**c)).count())
}

/// "(Official Video)" / "(موسيقي)" in brackets says nothing about the song; other words in brackets are its other name
/// (`/^(official|video|…|كاريوكي)( .*)?$/i`: ASCII letters in any case)
fn bracket_junk(x: &str) -> bool {
    let xl = x.to_ascii_lowercase();
    BRACKET_JUNK.iter().any(|a| match xl.strip_prefix(a) {
        Some(r) => r.is_empty() || (r.starts_with(' ') && !r[1..].chars().any(is_line_end)),
        None => false,
    })
}

/// The separators between the names in a title, at q (the length matched; leftmost alternative first, as the JS):
/// " - ", "- " and "-" between Arabic words ("سلامك فاق العقول- موسيقى وكلمات"), "_", "|", "/", "+", "..", and a Latin l
/// standing for a bar between Arabic words ("موسيقى ترنيمة إسألونى عن يسوع l طبقة 1 l توزيع بولس باسيلى")
fn match_sep(t: &[char], q: usize) -> Option<usize> {
    let n = t.len();
    let s1 = sp(t, q);
    // \s+[-–—:_]\s*
    if s1 >= 1 && q + s1 < n && matches!(t[q + s1], '-' | '–' | '—' | ':' | '_') {
        return Some(s1 + 1 + sp(t, q + s1 + 1));
    }
    // \s*[-–—_]\s+
    if q + s1 < n && matches!(t[q + s1], '-' | '–' | '—' | '_') {
        let s2 = sp(t, q + s1 + 1);
        if s2 >= 1 {
            return Some(s1 + 1 + s2);
        }
    }
    // (?<=[\u0600-\u06FF])[-–—_](?=[\u0600-\u06FF])
    if q > 0 && ar_block(t[q - 1]) && matches!(t[q], '-' | '–' | '—' | '_') && q + 1 < n && ar_block(t[q + 1]) {
        return Some(1);
    }
    // \s*\.\.+\s*
    if q + s1 + 1 < n && t[q + s1] == '.' && t[q + s1 + 1] == '.' {
        let d = t[q + s1..].iter().take_while(|c| **c == '.').count();
        return Some(s1 + d + sp(t, q + s1 + d));
    }
    // [|｜•·/\+]+
    let r = t[q..].iter().take_while(|c| matches!(c, '|' | '｜' | '•' | '·' | '/' | '+')).count();
    if r > 0 {
        return Some(r);
    }
    // (?<=[\u0600-\u06FF0-9])\s+[lI]\s+(?=[\u0600-\u06FF0-9])
    let ar_dig = |c: char| ar_block(c) || c.is_ascii_digit();
    if q > 0 && ar_dig(t[q - 1]) && s1 >= 1 && q + s1 < n && matches!(t[q + s1], 'l' | 'I') {
        let s2 = sp(t, q + s1 + 1);
        let e = q + s1 + 1 + s2;
        if s2 >= 1 && e < n && ar_dig(t[e]) {
            return Some(s1 + 1 + s2);
        }
    }
    None
}
/// Arabic and English run together ("أقـوياء aqwiya2", "homghalabouh هم غلبوه"): two names
/// (`(?<=[\u0600-\u06FF])\s+(?=[A-Za-z])|(?<=[A-Za-z0-9])\s+(?=[\u0600-\u06FF])`)
fn match_lang(t: &[char], q: usize) -> Option<usize> {
    if q == 0 {
        return None;
    }
    let s = sp(t, q);
    if s == 0 || q + s >= t.len() {
        return None;
    }
    let (b, a) = (t[q - 1], t[q + s]);
    if (ar_block(b) && a.is_ascii_alphabetic()) || (b.is_ascii_alphanumeric() && ar_block(a)) { Some(s) } else { None }
}
/// JS `s.split(regex)` for a regex that never matches nothing
fn split_by(t: &[char], m: fn(&[char], usize) -> Option<usize>) -> Vec<String> {
    let mut out = Vec::new();
    let (mut p, mut q) = (0, 0);
    while q < t.len() {
        match m(t, q) {
            Some(len) => {
                out.push(t[p..q].iter().collect());
                p = q + len;
                q = p;
            }
            None => q += 1,
        }
    }
    out.push(t[p.min(t.len())..].iter().collect());
    out
}

/// The names a video's title holds, in order, then those in brackets.
pub fn split_title(title: &str) -> Vec<String> {
    let src: Vec<char> = title.chars().collect();
    let mut t: Vec<char> = Vec::with_capacity(src.len());
    let mut i = 0;
    // file names used as titles: .replace(/\.(wmv|mp4|mp3|avi|mov|flv|mkv|webm)\b/gi, ' ')
    while i < src.len() {
        if src[i] == '.' {
            let hit = EXT.iter().find_map(|e| {
                let e: Vec<char> = e.chars().collect();
                let end = i + 1 + e.len();
                let same = end <= src.len() && src[i + 1..end].iter().zip(&e).all(|(a, b)| a.to_ascii_lowercase() == *b);
                let boundary = !src.get(end).is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_');
                (same && boundary).then_some(e.len())
            });
            if let Some(len) = hit {
                t.push(' ');
                i += 1 + len;
                continue;
            }
        }
        t.push(src[i]);
        i += 1;
    }
    // ترنيمة "سوف أدخل أبوابك": the quotes hold the song's name, keep it
    for c in t.iter_mut() {
        if matches!(*c, '«' | '»' | '“' | '”' | '„' | '"') {
            *c = ' ';
        }
    }
    // #[^\s#]+
    let src = std::mem::take(&mut t);
    i = 0;
    while i < src.len() {
        if src[i] == '#' {
            let r = src[i + 1..].iter().take_while(|c| !is_js_space(**c) && **c != '#').count();
            if r > 0 {
                t.push(' ');
                i += 1 + r;
                continue;
            }
        }
        t.push(src[i]);
        i += 1;
    }
    // emoji: [\u{1F000}-\u{1FFFF}\u2600-\u27BF\uFE0F]
    for c in t.iter_mut() {
        if ('\u{1F000}'..='\u{1FFFF}').contains(c) || ('\u{2600}'..='\u{27BF}').contains(c) || *c == '\u{FE0F}' {
            *c = ' ';
        }
    }
    // [([{【]([^)\]}】]*)[)\]}】] -> ' | ', the words inside kept as another name unless they say nothing of the song
    let mut extra: Vec<String> = Vec::new();
    let src = std::mem::take(&mut t);
    i = 0;
    while i < src.len() {
        if OPEN.contains(&src[i]) {
            if let Some(j) = (i + 1..src.len()).find(|&j| CLOSE.contains(&src[j])) {
                let inner: String = src[i + 1..j].iter().collect();
                let x = js_trim(&inner);
                if !x.is_empty() && !bracket_junk(x) {
                    extra.push(x.to_string());
                }
                t.extend([' ', '|', ' ']);
                i = j + 1;
                continue;
            }
        }
        t.push(src[i]);
        i += 1;
    }
    let mut parts = split_by(&t, match_sep);
    parts.extend(extra);
    parts
        .iter()
        .flat_map(|x| split_by(&x.chars().collect::<Vec<char>>(), match_lang))
        .map(|x| js_trim(&x).to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

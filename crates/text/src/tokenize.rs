//! Tokenizing, with Arabic prefix splitting (و ل ب ف لل).

use crate::books::{CH_KW, END_WORDS, RANGE_KW, V_KW, has, is_book_first_word, ordinal_word};
use crate::normalize::{is_diacritic, normalize};
use crate::numbers::lex;
use crate::util::{at, is_ar, is_digits, jlen, rest1};

pub fn is_known(w: &str) -> bool {
    lex(w).is_some() || has(CH_KW, w) || has(V_KW, w) || has(RANGE_KW, w) || has(END_WORDS, w) || is_book_first_word(w)
        || ordinal_word(w).is_some()
}
fn split_lbf(w: &str) -> Option<Vec<String>> {
    if jlen(w) > 3 {
        if let Some(r) = w.strip_prefix("لل") {
            let al = format!("ال{r}");
            if is_known(&al) {
                return Some(vec!["ل".into(), al]);
            }
        }
    }
    for p in ['ل', 'ب', 'ف'] {
        if jlen(w) > 2 && w.starts_with(p) && is_known(rest1(w)) {
            return Some(vec![p.to_string(), rest1(w).to_string()]);
        }
    }
    None
}
pub fn split_prefix(w: &str) -> Vec<String> {
    if is_known(w) {
        return vec![w.to_string()];
    }
    if jlen(w) > 4 {
        if let Some(r) = w.strip_prefix("ال") {
            if is_book_first_word(r) {
                return vec![r.to_string()];
            }
        }
    }
    if jlen(w) > 2 && w.starts_with('و') {
        let r = rest1(w);
        if is_known(r) {
            return vec!["و".into(), r.into()];
        }
        if let Some(r2) = split_lbf(r) {
            return std::iter::once("و".to_string()).chain(r2).collect();
        }
    }
    split_lbf(w).unwrap_or_else(|| vec![w.to_string()])
}
fn en_ord(w: &str) -> Option<&'static str> {
    Some(match w {
        "first" | "i" => "1",
        "second" | "ii" => "2",
        "third" | "iii" => "3",
        _ => return None,
    })
}
const EN_NUMBERED: &[&str] = &["samuel", "kings", "chronicles", "corinthians", "thessalonians", "timothy", "peter", "john"];

/// «إيه» / «ايه» is Egyptian for "what"; a verse is written «آية» («الآية», «اية», «آيه»). Once the spelling is evened
/// out both are «ايه», and "شكله ايه؟ … واحد" would be "verse one": so "what" is taken out first.
/// (`text.replace(/(^|[^ء-ي])[وفب]?[إأا]يه(?![ء-ي])/g, '$1 ')`)
fn drop_what(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let tail = |q: usize| -> Option<usize> {
        let at = |q: usize| -> Option<usize> {
            (q + 3 <= c.len() && matches!(c[q], 'إ' | 'أ' | 'ا') && c[q + 1] == 'ي' && c[q + 2] == 'ه'
                && (q + 3 == c.len() || !is_ar(c[q + 3])))
                .then_some(q + 3)
        };
        if q < c.len() && matches!(c[q], 'و' | 'ف' | 'ب') {
            if let Some(e) = at(q + 1) {
                return Some(e);
            }
        }
        at(q)
    };
    let mut out = String::with_capacity(s.len());
    let mut p = 0;
    while p < c.len() {
        if p == 0 {
            if let Some(e) = tail(0) {
                out.push(' ');
                p = e;
                continue;
            }
        }
        if !is_ar(c[p]) {
            if let Some(e) = tail(p + 1) {
                out.push(c[p]);
                out.push(' ');
                p = e;
                continue;
            }
        }
        out.push(c[p]);
        p += 1;
    }
    out
}

pub fn tokenize(text: &str) -> Vec<String> {
    let text = drop_what(&text.chars().filter(|&c| !is_diacritic(c)).collect::<String>());
    let mut out: Vec<String> = Vec::new();
    for w in normalize(&text).split(' ') {
        if !w.is_empty() {
            out.extend(split_prefix(w));
        }
    }
    let mut i = 0;
    while i < out.len() {
        if is_digits(&out[i]) && matches!(at(&out, i + 1), "st" | "nd" | "rd" | "th") {
            out.remove(i + 1); // 1st -> 1
        }
        if let Some(o) = en_ord(&out[i]) {
            if EN_NUMBERED.contains(&at(&out, i + 1)) {
                out[i] = o.to_string(); // first john -> 1 john
            }
        }
        i += 1;
    }
    // a number heard in two pieces after «عدد» or «اصحاح» (the 4 Dec evening service through Google: «اعمال الرسل الاصح
    // سبعه عدد الت سعه», Acts 7:9): together again, when neither piece is a word of a reference and the two are a number
    let mut i = 1;
    while i + 1 < out.len() {
        if (has(V_KW, &out[i - 1]) || has(CH_KW, &out[i - 1])) && !is_known(&out[i]) && !is_known(&out[i + 1]) {
            let joined = format!("{}{}", out[i], out[i + 1]);
            if lex(&joined).is_some() {
                out.splice(i..i + 2, [joined]);
            }
        }
        i += 1;
    }
    out
}

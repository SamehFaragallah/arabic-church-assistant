//! Normalization: Arabic text cleanup (tashkeel, hamza forms, digits), as `normalize` / `cleanVerse` /
//! `stripTashkeel` / `toArabicDigits` in engine.js.

use crate::util::{is_ar, is_js_space};
use regex::Regex;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

/// JS `\s` and `[^\d\s]` as regex classes (JS `\d` is ASCII; its `\s` is not Rust's).
pub(crate) const S: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";
const NOT_DS: &str = r"[^0-9\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";
pub(crate) fn re(p: &str) -> Regex {
    Regex::new(p).expect("a fixed pattern")
}
static DASH: LazyLock<Regex> = LazyLock::new(|| re(&format!("([0-9]){S}*[-–—]{S}*([0-9])")));
static COLON: LazyLock<Regex> = LazyLock::new(|| re(&format!("([0-9]){S}*[:：.٫]{S}*([0-9])")));
static DIGIT_X: LazyLock<Regex> = LazyLock::new(|| re(&format!("([0-9])({NOT_DS})")));
static X_DIGIT: LazyLock<Regex> = LazyLock::new(|| re(&format!("({NOT_DS})([0-9])")));

/// `BIDI`: zero-width and direction marks
pub fn is_bidi(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}
/// `DIACRITICS`: tashkeel, Quranic marks and tatweel
pub fn is_diacritic(c: char) -> bool {
    matches!(c, '\u{610}'..='\u{61A}' | '\u{64B}'..='\u{65F}' | '\u{670}' | '\u{6D6}'..='\u{6ED}' | '\u{640}')
}
/// `HARAKAT`: the marks `strip_tashkeel` takes out (letters and hamza forms stay)
pub fn is_haraka(c: char) -> bool {
    matches!(c, '\u{610}'..='\u{61A}' | '\u{64B}'..='\u{65F}' | '\u{670}' | '\u{6D6}'..='\u{6DC}' | '\u{6DF}'..='\u{6E8}' | '\u{6EA}'..='\u{6ED}')
}

/// Words split on JS `\s+`, empty ones dropped (`s.replace(/\s+/g, ' ').trim().split(' ')`).
fn squeeze(s: &str) -> String {
    s.split(is_js_space).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

pub fn normalize(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    let mut s: String = s.chars().filter(|&c| !is_bidi(c)).collect();
    if s.chars().any(|c| matches!(c, '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFE}')) {
        s = s.nfkc().collect(); // Arabic presentation forms (ﻻ, ﷲ …)
    }
    let s: String = s
        .chars()
        .filter(|&c| !is_diacritic(c))
        .map(|c| match c {
            'إ' | 'أ' | 'آ' | 'ٱ' => 'ا',
            'ى' => 'ي',
            'ة' => 'ه',
            'ؤ' => 'و',
            'ئ' => 'ي',
            // Persian/Urdu letter forms used in some titles
            'ی' | 'ۍ' | 'ې' | 'ێ' => 'ي',
            'ک' | 'ڪ' => 'ك',
            'ہ' | 'ە' | 'ۀ' | 'ۃ' => 'ه',
            '٠'..='٩' => char::from(b'0' + (c as u32 - 0x660) as u8),
            '۰'..='۹' => char::from(b'0' + (c as u32 - 0x6F0) as u8),
            c => c,
        })
        .collect();
    let s = s.to_lowercase();
    let s = DASH.replace_all(&s, "${1} الي ${2}"); // 16-18  -> 16 الي 18
    let s = COLON.replace_all(&s, "${1} ${2}"); // 3:16   -> 3 16
    let s = DIGIT_X.replace_all(&s, "${1} ${2}");
    let s = X_DIGIT.replace_all(&s, "${1} ${2}");
    let s: String = s
        .chars()
        .map(|c| if is_ar(c) || c.is_ascii_lowercase() || c.is_ascii_digit() || is_js_space(c) { c } else { ' ' })
        .collect();
    squeeze(&s)
}

pub fn clean_verse(s: &str) -> String {
    squeeze(&s.chars().filter(|&c| !is_bidi(c)).collect::<String>())
}

/// Remove harakat (tashkeel) but keep the letters and hamza forms; alef wasla -> alef.
pub fn strip_tashkeel(s: &str) -> String {
    s.chars().filter(|&c| !is_haraka(c)).map(|c| if c == '\u{671}' { 'ا' } else { c }).collect()
}

/// Known defects in some copies of the Van Dyke text: (book, chapter, verse) -> the verse.
pub const VERSE_PATCHES: &[((u8, i64, i64), &str)] =
    &[((64, 1, 1), "اَلشَّيْخُ، إِلَى غَايُسَ ٱلْحَبِيبِ ٱلَّذِي أَنَا أُحِبُّهُ بِٱلْحَقِّ.")];

pub fn to_arabic_digits(n: impl std::fmt::Display) -> String {
    n.to_string()
        .chars()
        .map(|c| if c.is_ascii_digit() { char::from_u32(0x660 + (c as u32 - '0' as u32)).unwrap_or(c) } else { c })
        .collect()
}

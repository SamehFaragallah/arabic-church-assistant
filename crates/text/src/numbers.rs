//! Numbers: Arabic number words (cardinal, ordinal, Egyptian colloquial) and English ones -> int.

use crate::util::{at, is_digits, jlen};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumParse {
    pub value: i64,
    pub end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LexKind {
    /// digits
    D,
    /// a unit (1-9, cardinal or ordinal)
    U,
    /// «عشر»
    T10,
    Teen,
    Tens,
    /// «ميه»
    H,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lex {
    pub k: LexKind,
    pub v: i64,
}

const UNITS: &[(&str, i64)] = &[
    ("واحد", 1), ("واحده", 1), ("احد", 1), ("احدي", 1), ("حادي", 1), ("حاديه", 1), ("اول", 1), ("اولي", 1),
    ("اثنين", 2), ("اثنان", 2), ("اتنين", 2), ("اثنتين", 2), ("اثنتان", 2), ("اثنا", 2), ("اثني", 2), ("اثنتا", 2), ("اثنتي", 2),
    ("ثاني", 2), ("ثانيه", 2), ("تاني", 2), ("تانيه", 2),
    ("ثلاثه", 3), ("ثلاث", 3), ("تلاته", 3), ("تلات", 3), ("ثالث", 3), ("ثالثه", 3), ("تالت", 3), ("تالته", 3),
    ("اربعه", 4), ("اربع", 4), ("رابع", 4), ("رابعه", 4),
    ("خمسه", 5), ("خمس", 5), ("خامس", 5), ("خامسه", 5),
    ("سته", 6), ("ست", 6), ("سادس", 6), ("سادسه", 6),
    ("سبعه", 7), ("سبع", 7), ("سابع", 7), ("سابعه", 7),
    ("ثمانيه", 8), ("ثماني", 8), ("ثمان", 8), ("تمانيه", 8), ("تمنيه", 8), ("تمان", 8), ("ثامن", 8), ("ثامنه", 8), ("تامن", 8), ("تامنه", 8),
    ("تسعه", 9), ("تسع", 9), ("تاسع", 9), ("تاسعه", 9),
];
const TEN_WORDS: &[&str] = &["عشره", "عشر", "عاشر", "عاشره"];
const TEENS: &[(&str, i64)] = &[
    ("حداشر", 11), ("احداشر", 11), ("حدشر", 11), ("اتناشر", 12), ("اطناشر", 12), ("تناشر", 12), ("طناشر", 12), ("اتنشر", 12),
    ("تلتاشر", 13), ("تلطاشر", 13), ("تلاتاشر", 13), ("تلاتطاشر", 13), ("تلتشر", 13),
    ("اربعتاشر", 14), ("اربعطاشر", 14), ("اربعتشر", 14), ("خمستاشر", 15), ("خمسطاشر", 15), ("خمستشر", 15),
    ("ستاشر", 16), ("سطاشر", 16), ("استاشر", 16), ("اسطاشر", 16), ("ستشر", 16),
    ("سبعتاشر", 17), ("سبعطاشر", 17), ("سبعتشر", 17), ("تمنتاشر", 18), ("تمنطاشر", 18), ("تمانتاشر", 18), ("تمنتشر", 18),
    ("تسعتاشر", 19), ("تسعطاشر", 19), ("تسعتشر", 19),
];
const TENS: &[(&str, i64)] = &[
    ("عشرين", 20), ("عشرون", 20), ("ثلاثين", 30), ("ثلاثون", 30), ("تلاتين", 30),
    ("اربعين", 40), ("اربعون", 40), ("خمسين", 50), ("خمسون", 50), ("ستين", 60), ("ستون", 60),
    ("سبعين", 70), ("سبعون", 70), ("ثمانين", 80), ("ثمانون", 80), ("تمانين", 80), ("تسعين", 90), ("تسعون", 90),
];
const HUNDRED: &[&str] = &["ميه", "مايه"];

/// `lex1`: the tables in the order the JS looks them up (UNITS, TEN_WORDS, TEENS, TENS, HUNDRED).
static LEX1: LazyLock<HashMap<&'static str, Lex>> = LazyLock::new(|| {
    let mut m = HashMap::new();
    let mut add = |w: &'static str, k, v| {
        m.entry(w).or_insert(Lex { k, v });
    };
    for &(w, v) in UNITS {
        add(w, LexKind::U, v);
    }
    for &w in TEN_WORDS {
        add(w, LexKind::T10, 10);
    }
    for &(w, v) in TEENS {
        add(w, LexKind::Teen, v);
    }
    for &(w, v) in TENS {
        add(w, LexKind::Tens, v);
    }
    for &w in HUNDRED {
        add(w, LexKind::H, 100);
    }
    m
});

/// JS `parseInt(digits, 10)`: a double, so very long digit strings round the way JS rounds them.
fn parse_int(d: &str) -> i64 {
    d.parse::<f64>().map_or(0, |f| f as i64)
}

/// One token as a number word. ("" stands for a missing token.)
pub fn lex(tok: &str) -> Option<Lex> {
    if is_digits(tok) {
        return Some(Lex { k: LexKind::D, v: parse_int(tok) });
    }
    let cands: Vec<&str> = match tok.strip_prefix("ال") {
        Some(r) => vec![tok, r],
        None => vec![tok],
    };
    for c in &cands {
        if let Some(r) = LEX1.get(c) {
            return Some(*r);
        }
    }
    // speech engines add a sound at the end of a number now and then: "الخامسي", "ستاشره", "تلاتين"+"ا"
    for c in &cands {
        if jlen(c) >= 4 {
            if let Some(last) = c.chars().last().filter(|l| matches!(l, 'ي' | 'ه' | 'ا')) {
                if let Some(r) = LEX1.get(&c[..c.len() - last.len_utf8()]) {
                    if r.k != LexKind::H && !(r.k == LexKind::U && last == 'ا') {
                        return Some(*r);
                    }
                }
            }
        }
    }
    None
}

pub fn parse_below_100(t: &[String], i: usize) -> Option<NumParse> {
    let a = lex(at(t, i))?;
    if a.k == LexKind::H || a.k == LexKind::D {
        return None;
    }
    if a.k != LexKind::U {
        return Some(NumParse { value: a.v, end: i + 1 });
    }
    let n1 = at(t, i + 1);
    let nx = n1.strip_prefix("ال").unwrap_or(n1);
    if nx == "عشر" || nx == "عشره" {
        return Some(NumParse { value: 10 + a.v, end: i + 2 });
    }
    if n1 == "و" && !at(t, i + 2).is_empty() {
        if let Some(b) = lex(at(t, i + 2)) {
            if b.k == LexKind::Tens {
                return Some(NumParse { value: a.v + b.v, end: i + 3 });
            }
        }
    }
    Some(NumParse { value: a.v, end: i + 1 })
}

// English: "sixteen", "twenty eight", "one hundred (and) nineteen", "third"
fn en_units(w: &str) -> Option<i64> {
    Some(match w {
        "one" | "first" => 1,
        "two" | "second" => 2,
        "three" | "third" => 3,
        "four" | "fourth" => 4,
        "five" | "fifth" => 5,
        "six" | "sixth" => 6,
        "seven" | "seventh" => 7,
        "eight" | "eighth" => 8,
        "nine" | "ninth" => 9,
        _ => return None,
    })
}
fn en_teens(w: &str) -> Option<i64> {
    Some(match w {
        "ten" | "tenth" => 10,
        "eleven" | "eleventh" => 11,
        "twelve" | "twelfth" => 12,
        "thirteen" | "thirteenth" => 13,
        "fourteen" | "fourteenth" => 14,
        "fifteen" | "fifteenth" => 15,
        "sixteen" | "sixteenth" => 16,
        "seventeen" | "seventeenth" => 17,
        "eighteen" | "eighteenth" => 18,
        "nineteen" | "nineteenth" => 19,
        _ => return None,
    })
}
fn en_tens(w: &str) -> Option<i64> {
    Some(match w {
        "twenty" | "twentieth" => 20,
        "thirty" | "thirtieth" => 30,
        "forty" | "fortieth" => 40,
        "fifty" | "fiftieth" => 50,
        "sixty" => 60,
        "seventy" => 70,
        "eighty" => 80,
        "ninety" => 90,
        _ => return None,
    })
}

pub fn parse_en_number(t: &[String], i: usize) -> Option<NumParse> {
    let (mut j, mut val, mut any) = (i, 0, false);
    let tj = at(t, j);
    if (en_units(tj).is_some() || tj == "a") && at(t, j + 1) == "hundred" {
        val = en_units(tj).unwrap_or(1) * 100;
        j += 2;
        any = true;
    } else if tj == "hundred" {
        val = 100;
        j += 1;
        any = true;
    }
    let n = at(t, j + 1);
    if any && at(t, j) == "and" && (en_units(n).is_some() || en_teens(n).is_some() || en_tens(n).is_some()) {
        j += 1;
    }
    if let Some(v) = en_teens(at(t, j)) {
        return Some(NumParse { value: val + v, end: j + 1 });
    }
    if let Some(v) = en_tens(at(t, j)) {
        val += v;
        j += 1;
        if let Some(u) = en_units(at(t, j)) {
            val += u;
            j += 1;
        }
        return Some(NumParse { value: val, end: j });
    }
    if let Some(v) = en_units(at(t, j)) {
        return Some(NumParse { value: val + v, end: j + 1 });
    }
    if any { Some(NumParse { value: val, end: j }) } else { None }
}

/// The number that starts at token i, and the index after it.
pub fn parse_number(t: &[String], i: usize) -> Option<NumParse> {
    let ti = at(t, i);
    if !ti.is_empty() && ti.bytes().all(|b| b.is_ascii_lowercase()) {
        return parse_en_number(t, i);
    }
    let a = lex(ti)?;
    if a.k == LexKind::D {
        return Some(NumParse { value: a.v, end: i + 1 });
    }
    if a.k == LexKind::H {
        let (mut val, mut end) = (100, i + 1);
        let mut j = end;
        if at(t, j) == "و" {
            j += 1;
        }
        if let Some(rest) = parse_below_100(t, j) {
            val += rest.value;
            end = rest.end;
        }
        return Some(NumParse { value: val, end });
    }
    parse_below_100(t, i)
}

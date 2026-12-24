//! What the old server's JavaScript did by itself, done the same way here: truthiness, `String()`, `Number()`,
//! `parseInt`, `encodeURIComponent`, `trim` and `\s`, `slice` by UTF-16 units, `localeCompare`, the order of an object's
//! keys, and `JSON.stringify(x, null, 1)`.
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

/// `Date.now()`
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// JS truthiness.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}
pub fn truthy_at(v: &Value, key: &str) -> bool {
    v.get(key).is_some_and(truthy)
}

/// A number written as JS writes it (integers without ".0").
pub fn num_str(x: f64) -> String {
    if x.is_nan() {
        "NaN".into()
    } else if x.is_infinite() {
        if x > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else if x == x.trunc() && x.abs() < 1e21 {
        format!("{}", x as i128)
    } else {
        format!("{x}")
    }
}

/// `String(v)`
pub fn string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() { n.to_string() } else { num_str(n.as_f64().unwrap_or(f64::NAN)) }
        }
        Value::Array(a) => a.iter().map(|x| if x.is_null() { String::new() } else { string(x) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}
/// `String(v || '')`
pub fn string_or_empty(v: Option<&Value>) -> String {
    match v {
        Some(x) if truthy(x) => string(x),
        _ => String::new(),
    }
}

/// JS whitespace (`\s` and what `trim` takes away): not quite Rust's (no U+0085; U+FEFF is one).
pub fn is_ws(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}'
        | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}')
}
/// The same as a regex class.
pub const WS_CLASS: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";
pub fn trim(s: &str) -> &str {
    s.trim_matches(is_ws)
}
/// `s.replace(/\s+/g, ' ').trim()`
pub fn squash(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut gap = false;
    for c in s.chars() {
        if is_ws(c) {
            gap = true;
        } else {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        }
    }
    out
}

/// `s.slice(0, n)`, counted in UTF-16 units as JS counts (a pair is never cut in two: it is left out whole).
pub fn slice16(s: &str, n: usize) -> String {
    let mut units = 0;
    let mut end = 0;
    for (i, c) in s.char_indices() {
        units += c.len_utf16();
        if units > n {
            return s[..i].to_string();
        }
        end = i + c.len_utf8();
    }
    s[..end].to_string()
}

/// `Number(v)`
pub fn number(v: &Value) -> f64 {
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => number_str(s),
        Value::Array(a) => match a.len() {
            0 => 0.0,
            1 => number_str(&string(&a[0])),
            _ => f64::NAN,
        },
        Value::Object(_) => f64::NAN,
    }
}
/// `Number(v)` for a value that may be missing (`undefined`: NaN).
pub fn number_at(v: &Value, key: &str) -> f64 {
    v.get(key).map_or(f64::NAN, number)
}
pub fn number_str(s: &str) -> f64 {
    let t = trim(s);
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let radix = |p: &str, r: u32| -> f64 {
        if p.is_empty() || !p.chars().all(|c| c.is_digit(r)) {
            return f64::NAN;
        }
        p.chars().fold(0.0, |acc, c| acc * f64::from(r) + f64::from(c.to_digit(r).unwrap_or(0)))
    };
    let lower = t.to_ascii_lowercase();
    if let Some(p) = lower.strip_prefix("0x") {
        return radix(p, 16);
    }
    if let Some(p) = lower.strip_prefix("0o") {
        return radix(p, 8);
    }
    if let Some(p) = lower.strip_prefix("0b") {
        return radix(p, 2);
    }
    // a decimal number: digits, an optional point and exponent (Rust's parser also takes "inf", "nan": not JS)
    let ok = {
        let b = t.as_bytes();
        let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
        let (mut int, mut frac) = (0, 0);
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            int += 1;
        }
        if i < b.len() && b[i] == b'.' {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
                frac += 1;
            }
        }
        let mut good = int + frac > 0;
        if good && i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            i += 1;
            if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
                i += 1;
            }
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            good = i > start;
        }
        good && i == b.len()
    };
    if ok { t.parse::<f64>().unwrap_or(f64::NAN) } else { f64::NAN }
}

/// `parseInt(s, 10)` (NaN as None)
pub fn parse_int(s: Option<&str>) -> Option<f64> {
    let s = s?.trim_start_matches(is_ws);
    let (neg, rest) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let digits: &str = &rest[..rest.bytes().take_while(u8::is_ascii_digit).count()];
    if digits.is_empty() {
        return None;
    }
    let x = digits.parse::<f64>().ok()?;
    Some(if neg { -x } else { x })
}

/// `encodeURIComponent(s)`
pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// An array index as JS orders an object's keys: such keys come first, from the smallest.
fn index_key(k: &str) -> Option<u32> {
    if k.is_empty() || k.len() > 10 || (k.len() > 1 && k.starts_with('0')) || !k.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    k.parse::<u64>().ok().filter(|&n| n < u64::from(u32::MAX)).map(|n| n as u32)
}
/// An object's keys in the order JS gives them (`for in`, `JSON.stringify`): array indexes first, from the smallest,
/// then the others as they were put in.
pub fn keys(m: &Map<String, Value>) -> Vec<&String> {
    let mut idx: Vec<(u32, &String)> = Vec::new();
    let mut rest = Vec::with_capacity(m.len());
    for k in m.keys() {
        match index_key(k) {
            Some(n) => idx.push((n, k)),
            None => rest.push(k),
        }
    }
    if idx.is_empty() {
        return rest;
    }
    idx.sort_by_key(|x| x.0);
    idx.into_iter().map(|x| x.1).chain(rest).collect()
}
/// Puts an object's keys (and its objects' keys, all the way down) in that order, as `JSON.stringify` would write them.
pub fn js_order(v: &mut Value) {
    match v {
        Value::Object(m) => {
            if m.keys().any(|k| index_key(k).is_some()) {
                let order: Vec<String> = keys(m).into_iter().cloned().collect();
                let mut old = std::mem::take(m);
                for k in order {
                    if let Some(x) = old.remove(&k) {
                        m.insert(k, x);
                    }
                }
            }
            for x in m.values_mut() {
                js_order(x);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(js_order),
        _ => {}
    }
}

/// `JSON.stringify(v, null, 1)`
pub fn pretty1(v: &Value) -> String {
    let mut out = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut out, fmt);
    if serde::Serialize::serialize(v, &mut ser).is_err() {
        return "null".into();
    }
    String::from_utf8(out).unwrap_or_default()
}

/// A whole number as JSON keeps it (an integer, not `1797833937473.0`).
pub fn num_value(x: f64) -> Value {
    if x == x.trunc() && x.abs() < 9.007_199_254_740_992e15 {
        Value::from(x as i64)
    } else {
        serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number)
    }
}

/// `a.localeCompare(b)` as Node's ICU orders text with no locale given, for what it is used on here (Bibles'
/// abbreviations and descriptions): spaces, then punctuation and symbols in ICU's order, then digits, then letters;
/// case only decides between texts otherwise the same (small letters first).
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    let (pa, ta) = collation_key(a);
    let (pb, tb) = collation_key(b);
    pa.cmp(&pb).then_with(|| ta.cmp(&tb))
}
const ICU_PUNCT: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
fn collation_key(s: &str) -> (Vec<u32>, Vec<u8>) {
    let mut primary = Vec::with_capacity(s.len());
    let mut tertiary = Vec::with_capacity(s.len());
    for c in s.chars() {
        let (p, t) = if c.is_control() && !c.is_whitespace() {
            continue; // (ignorable)
        } else if c.is_whitespace() {
            (0x100, 0)
        } else if let Some(i) = ICU_PUNCT.find(c) {
            (0x200 + i as u32, 0)
        } else if c.is_ascii_digit() {
            (0x1000 + (c as u32 - '0' as u32), 0)
        } else if c.is_ascii_alphabetic() {
            (0x2000 + (c.to_ascii_lowercase() as u32 - 'a' as u32), u8::from(c.is_ascii_uppercase()))
        } else if c.is_alphabetic() {
            let lower = c.to_lowercase().next().unwrap_or(c);
            (0x10000 + lower as u32, u8::from(lower != c))
        } else {
            (0x400 + (c as u32).min(0xBFF), 0) // (other symbols: after ASCII punctuation, before digits)
        };
        primary.push(p);
        tertiary.push(t);
    }
    (primary, tertiary)
}

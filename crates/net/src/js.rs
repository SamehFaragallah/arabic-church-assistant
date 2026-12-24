//! What JavaScript did that Rust does differently, written out where a result depends on it (the old helpers were Node).

use std::time::{SystemTime, UNIX_EPOCH};

/// JS's `\s` and what its `trim()` takes away: spaces and line ends of every kind, and U+FEFF (not U+0085).
pub fn is_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}'
        | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}')
}

/// `s.trim()`
pub fn trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `s.replace(/\s+/g, ' ')`
pub fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        if is_space(c) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

/// `s.split(/\s+/).filter(Boolean)`
pub fn words(s: &str) -> Vec<&str> {
    s.split(is_space).filter(|w| !w.is_empty()).collect()
}

/// `s.length` (UTF-16 code units)
pub fn len16(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// `s.slice(0, n)` by UTF-16 code units (a letter outside the BMP cut in two is left out whole).
pub fn slice16(s: &str, n: usize) -> &str {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        units += c.len_utf16();
        if units > n {
            return &s[..i];
        }
    }
    s
}

/// `s.slice(-n)` by UTF-16 code units.
pub fn tail16(s: &str, n: usize) -> &str {
    let mut units = 0;
    for (i, c) in s.char_indices().rev() {
        units += c.len_utf16();
        if units > n {
            return &s[i + c.len_utf8()..];
        }
    }
    s
}

/// `Math.round(x)`: halves up, as JS does (Rust's `round` takes -2.5 to -3).
pub fn round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// `parseInt(s, 10)`: the whole number at the start (after spaces), `None` for NaN.
pub fn parse_int(s: &str) -> Option<i64> {
    let t = trim(s);
    let (neg, digits) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let end = digits.bytes().take_while(u8::is_ascii_digit).count();
    if end == 0 {
        return None;
    }
    let mut n: i64 = 0;
    for b in digits[..end].bytes() {
        n = n.saturating_mul(10).saturating_add((b - b'0') as i64);
    }
    Some(if neg { -n } else { n })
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

/// `decodeURIComponent(s)` (bad escapes left as they are, where JS would throw)
pub fn decode_uri_component(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(v) = hex {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `Date.now()`
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// `String(x || '')` for a JSON value (falsy values are '').
pub fn string_of(v: &serde_json::Value) -> String {
    use serde_json::Value;
    match v {
        Value::Null | Value::Bool(false) => String::new(),
        Value::Bool(true) => "true".into(),
        Value::Number(n) => {
            if n.as_f64() == Some(0.0) { String::new() } else { n.to_string() }
        }
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(|x| if x.is_null() { String::new() } else { string_of(x) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// `Array.isArray(v) ? v.map(x => String(x || '')) : []`
pub fn strings_of(v: &serde_json::Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(string_of).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn helpers() {
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(round(0.49999999999999994), 0.0);
        assert_eq!(parse_int(" 120abc"), Some(120));
        assert_eq!(parse_int("Wed, 21 Oct"), None);
        assert_eq!(encode_uri_component("[1] إن a'b"), "%5B1%5D%20%D8%A5%D9%86%20a'b");
        assert_eq!(decode_uri_component("%5B1%5D%20%D8%A5%D9%86%20a'b%"), "[1] إن a'b%");
        assert_eq!(slice16("a😀b", 2), "a");
        assert_eq!(tail16("a😀b", 3), "😀b");
        assert_eq!(collapse_spaces(" a \u{A0}\n b "), " a b ");
        assert_eq!(words(" a  b\u{3000}c "), vec!["a", "b", "c"]);
    }
}

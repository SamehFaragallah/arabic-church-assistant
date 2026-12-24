//! What the old server got from JavaScript itself, so the same input gives the same answer: truthiness, `String()`,
//! `Number()`, `parseInt`, `parseFloat`, `x | 0`, slicing by UTF-16 units, JS white space, and JSON written the way
//! `JSON.stringify` writes it (whole numbers without ".0").
use serde_json::{Map, Value};

/// JS `\s` (and what `trim()` takes away)
pub fn is_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}'
        | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}')
}
/// JS `\s` as a regex class
pub const S: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

pub fn trim(s: &str) -> &str {
    s.trim_matches(is_space)
}
/// `s.split(/\s+/).filter(Boolean)`
pub fn words(s: &str) -> Vec<&str> {
    s.split(is_space).filter(|w| !w.is_empty()).collect()
}

/// `!!x` (None: undefined)
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `String(n)` for a number
pub fn num_string(f: f64) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if f == 0.0 {
        return "0".into();
    }
    if f == f.trunc() && f.abs() < 1e21 {
        return format!("{f:.0}");
    }
    // (the shortest form that reads back the same, as JS; JS writes the exponent's sign)
    let s = serde_json::Number::from_f64(f).map(|n| n.to_string()).unwrap_or_default();
    match s.find('e') {
        Some(i) if !s[i + 1..].starts_with(['-', '+']) => format!("{}e+{}", &s[..i], &s[i + 1..]),
        _ => s,
    }
}

/// `String(x)` (None: "undefined")
pub fn string(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.as_i64().map(|i| i.to_string()).unwrap_or_else(|| num_string(n.as_f64().unwrap_or(f64::NAN))),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a.iter().map(|x| if x.is_null() { String::new() } else { string(Some(x)) }).collect::<Vec<_>>().join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}
/// `String(x || d)`
pub fn str_or(v: Option<&Value>, d: &str) -> String {
    if truthy(v) { string(v) } else { d.to_string() }
}
/// `String(x == null ? '' : x)`
pub fn str_nn(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        _ => string(v),
    }
}

fn parse_decimal(s: &str) -> Option<f64> {
    // (Rust also reads "inf", "nan" and "infinity": JS does not)
    if s.is_empty() || s.chars().any(|c| !(c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'))) {
        return None;
    }
    s.parse::<f64>().ok()
}

/// `Number(x)` (None: undefined, NaN)
pub fn number(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => str_number(s),
        Some(Value::Array(a)) => match a.len() {
            0 => 0.0,
            1 => str_number(&string(Some(&a[0]))),
            _ => f64::NAN,
        },
        Some(Value::Object(_)) => f64::NAN,
    }
}
pub fn str_number(s: &str) -> f64 {
    let t = trim(s);
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    for (p, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(d) = t.strip_prefix(p) {
            return u64::from_str_radix(d, radix).map(|n| n as f64).unwrap_or(f64::NAN);
        }
    }
    parse_decimal(t).unwrap_or(f64::NAN)
}

/// `parseFloat(x)`
pub fn parse_float(v: Option<&Value>) -> f64 {
    let s = string(v);
    let t = s.trim_start_matches(is_space);
    let (sign, rest) = match t.as_bytes().first() {
        Some(b'-') => (-1.0, &t[1..]),
        Some(b'+') => (1.0, &t[1..]),
        _ => (1.0, t),
    };
    if rest.starts_with("Infinity") {
        return sign * f64::INFINITY;
    }
    let b = rest.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i;
    if i < b.len() && b[i] == b'.' {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if int_digits > 0 || j > i + 1 {
            i = j;
        }
    }
    if i == 0 {
        return f64::NAN;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let k = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > k {
            i = j;
        }
    }
    rest[..i].parse::<f64>().map(|f| sign * f).unwrap_or(f64::NAN)
}

/// `parseInt(x, 10)` (None: NaN)
pub fn parse_int(v: Option<&Value>) -> Option<i64> {
    let s = string(v);
    let t = s.trim_start_matches(is_space);
    let (neg, rest) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    let n = digits.parse::<f64>().ok()?;
    let n = if neg { -n } else { n };
    (n.abs() < 9.0e15).then_some(n as i64)
}

/// `x | 0`
pub fn int32(v: Option<&Value>) -> i64 {
    let f = number(v);
    if !f.is_finite() {
        return 0;
    }
    let m = f.trunc().rem_euclid(4294967296.0);
    (if m >= 2147483648.0 { m - 4294967296.0 } else { m }) as i64
}

/// `Number.isInteger(x) && x > 0 ? x : null`
pub fn pos_int(v: Option<&Value>) -> Option<i64> {
    let f = v?.as_f64()?;
    (f.is_finite() && f == f.trunc() && f > 0.0 && f < 9.0e15).then_some(f as i64)
}

/// `Math.round`
pub fn round(f: f64) -> f64 {
    (f + 0.5).floor()
}

/// `s.slice(0, n)` (n in UTF-16 units; a character that needs two is not cut in half)
pub fn slice(s: &str, n: usize) -> String {
    let mut used = 0;
    let mut end = s.len();
    for (i, c) in s.char_indices() {
        used += c.len_utf16();
        if used > n {
            end = i;
            break;
        }
    }
    s[..end].to_string()
}
/// `s.slice(-n)`
pub fn slice_end(s: &str, n: usize) -> String {
    let mut used = 0;
    let mut start = 0;
    for (i, c) in s.char_indices().rev() {
        used += c.len_utf16();
        if used > n {
            start = i + c.len_utf8();
            break;
        }
    }
    s[start..].to_string()
}
pub fn len16(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// A number as JSON.stringify writes it: whole numbers as integers, NaN and the infinities as null.
pub fn num(f: f64) -> Value {
    if !f.is_finite() {
        Value::Null
    } else if f == f.trunc() && f.abs() < 9.0e15 {
        Value::from(f as i64)
    } else {
        serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number)
    }
}
/// The same, for every number in a value.
pub fn norm(v: Value) -> Value {
    match v {
        Value::Number(n) if n.is_f64() => num(n.as_f64().unwrap_or(f64::NAN)),
        Value::Array(a) => Value::Array(a.into_iter().map(norm).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, norm(v))).collect()),
        v => v,
    }
}

/// `JSON.stringify(v)`
pub fn stringify(v: &Value) -> String {
    serde_json::to_string(&norm(v.clone())).unwrap_or_default()
}
/// `JSON.stringify(v, null, indent)`
pub fn pretty(v: &Value, indent: usize) -> String {
    use serde::Serialize;
    let ind = vec![b' '; indent];
    let mut out = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(&ind);
    let mut ser = serde_json::Serializer::with_formatter(&mut out, fmt);
    if norm(v.clone()).serialize(&mut ser).is_err() {
        return String::new();
    }
    String::from_utf8(out).unwrap_or_default()
}

/// `JSON.stringify(a) === JSON.stringify(b)` (undefined is only equal to undefined)
pub fn same_json(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => stringify(a) == stringify(b),
        _ => false,
    }
}
/// `a === b` for values read from JSON (objects: only the same object, which two parsed values never are)
pub fn strict_eq(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.as_f64() == y.as_f64(),
        (Some(Value::Array(_) | Value::Object(_)), _) | (_, Some(Value::Array(_) | Value::Object(_))) => false,
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// `Object.assign({}, a, b)` for two objects
pub fn assign(a: &Map<String, Value>, b: &Map<String, Value>) -> Map<String, Value> {
    let mut out = a.clone();
    for (k, v) in b {
        out.insert(k.clone(), v.clone());
    }
    out
}
/// Puts `v` in `o` unless it is undefined (JSON.stringify leaves undefined out).
pub fn put(o: &mut Map<String, Value>, k: &str, v: Option<Value>) {
    if let Some(v) = v {
        o.insert(k.to_string(), v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn like_js() {
        assert_eq!(num_string(1.0), "1");
        assert_eq!(num_string(0.5), "0.5");
        assert_eq!(num_string(-0.0), "0");
        assert_eq!(num_string(1e21), "1e+21");
        assert_eq!(string(Some(&json!([1, null, "a"]))), "1,,a");
        assert_eq!(number(Some(&json!(" 12 "))), 12.0);
        assert!(number(Some(&json!("12a"))).is_nan());
        assert_eq!(number(Some(&json!("0x10"))), 16.0);
        assert!(number(Some(&json!("inf"))).is_nan());
        assert_eq!(parse_float(Some(&json!("1.5abc"))), 1.5);
        assert_eq!(parse_float(Some(&json!(".5"))), 0.5);
        assert!(parse_float(Some(&json!("true"))).is_nan());
        assert_eq!(parse_int(Some(&json!("  42px"))), Some(42));
        assert_eq!(parse_int(Some(&json!(3.9))), Some(3));
        assert_eq!(parse_int(Some(&json!(null))), None);
        assert_eq!(int32(Some(&json!("7.9"))), 7);
        assert_eq!(int32(Some(&json!(4294967297.0))), 1);
        assert_eq!(slice("ab😀c", 3), "ab");
        assert_eq!(slice_end("abcdef", 2), "ef");
        assert_eq!(stringify(&json!({"a": 1.0, "b": 0.5, "c": [2.0]})), r#"{"a":1,"b":0.5,"c":[2]}"#);
        assert_eq!(pretty(&json!({"a": [], "b": {"c": 1}}), 2), "{\n  \"a\": [],\n  \"b\": {\n    \"c\": 1\n  }\n}");
        assert_eq!(trim("\u{FEFF} x \u{A0}"), "x");
    }
}

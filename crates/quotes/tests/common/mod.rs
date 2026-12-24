//! What the tests share: the Bibles in data/, the JS dumps, and JSON compared the way the JS's numbers mean it.
#![allow(dead_code)]

use aca_text::Bible;
use serde_json::Value;
use std::sync::Arc;

pub fn data(name: &str) -> String {
    format!("{}/../../data/{name}", env!("CARGO_MANIFEST_DIR"))
}
pub fn bible(name: &str) -> Bible {
    let text = std::fs::read_to_string(data(name)).unwrap_or_else(|e| panic!("data/{name}: {e}"));
    Bible::from_json(&text).unwrap_or_else(|e| panic!("data/{name}: {e}"))
}
pub fn arc_bible(name: &str) -> Arc<Bible> {
    Arc::new(bible(name))
}
pub fn dump(name: &str) -> Value {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path} (node crates/quotes/tests/js/dump.js): {e}"));
    serde_json::from_str(&text).expect("the dump is JSON")
}
/// [b, c, v, text] of every verse
pub fn verses(b: &Bible) -> Vec<(i64, i64, i64, &str)> {
    let mut l = Vec::new();
    for bk in 1..=66 {
        for c in 1..=b.chapter_count(bk) {
            for v in 1..=b.verse_count(bk, c) {
                l.push((bk, c, v, b.verse(bk, c, v).unwrap_or("")));
            }
        }
    }
    l
}
/// The same JSON, numbers compared as the doubles they are (3 and 3.0 are one number), keys in any order.
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}
/// Counts the differences, printing the first few.
#[derive(Default)]
pub struct Diff {
    pub checks: usize,
    pub bad: usize,
}
impl Diff {
    pub fn check(&mut self, what: &str, input: &str, js: &Value, rust: &Value) {
        self.checks += 1;
        if !same(js, rust) {
            self.bad += 1;
            if self.bad <= 12 {
                eprintln!("DIFF {what} for {input:?}\n  js:   {js}\n  rust: {rust}");
            }
        }
    }
}

/// The old tests' eq(name, got, want): JSON compared, failures listed, counted.
#[derive(Default)]
pub struct Checks {
    pub pass: usize,
    pub fail: Vec<String>,
}
impl Checks {
    pub fn eq<A: serde::Serialize, B: serde::Serialize>(&mut self, name: &str, got: A, want: B) {
        let (g, w) = (serde_json::to_value(got).unwrap_or(Value::Null), serde_json::to_value(want).unwrap_or(Value::Null));
        if same(&g, &w) {
            self.pass += 1;
        } else {
            self.fail.push(format!("FAIL {name}\n   got:  {g}\n   want: {w}"));
        }
    }
    pub fn done(&self, what: &str) {
        for f in &self.fail {
            eprintln!("{f}");
        }
        eprintln!("{what}: {} passed, {} failed", self.pass, self.fail.len());
        assert!(self.fail.is_empty(), "{} of the {what} checks failed", self.fail.len());
    }
}

//! Shared by the tests: the dumps of the old JS, and comparing JSON with numbers as numbers (1 and 1.0 the same).
#![allow(dead_code)]
use serde_json::Value;

pub fn load(name: &str) -> Value {
    let p = format!("{}/tests/data/{}", env!("CARGO_MANIFEST_DIR"), name);
    let s = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e} (run the node script in tests/js)"));
    serde_json::from_str(&s).unwrap_or_else(|e| panic!("{p}: {e}"))
}
/// the same JSON, numbers compared as f64
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}
/// Counts what differs, printing the first few.
pub struct Diff {
    pub what: &'static str,
    pub n: usize,
    pub bad: usize,
}
impl Diff {
    pub fn new(what: &'static str) -> Diff {
        Diff { what, n: 0, bad: 0 }
    }
    pub fn check(&mut self, label: impl std::fmt::Display, rust: &Value, js: &Value) {
        self.n += 1;
        if !same(rust, js) {
            self.bad += 1;
            if self.bad <= 8 {
                let cut = |v: &Value| v.to_string().chars().take(600).collect::<String>();
                eprintln!("[{}] {}\n   rust: {}\n   js:   {}", self.what, label, cut(rust), cut(js));
            }
        }
    }
    pub fn done(&self) {
        eprintln!("{}: {} compared, {} differ", self.what, self.n, self.bad);
    }
}
pub fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
pub fn strs(v: &Value) -> Vec<String> {
    v.as_array().map_or_else(Vec::new, |a| a.iter().map(|x| s(x).to_string()).collect())
}
/// a result as JSON with each "video" object as its id (as the dumps have them)
pub fn vid(mut v: Value) -> Value {
    fn walk(v: &mut Value) {
        match v {
            Value::Object(m) => {
                if let Some(id) = m.get("video").and_then(|x| x.get("id")).cloned() {
                    m.insert("video".into(), id);
                }
                m.values_mut().for_each(walk);
            }
            Value::Array(a) => a.iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut v);
    v
}

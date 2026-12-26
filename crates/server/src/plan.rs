//! Service plan: verses prepared before the service, one click to show (data\plan.json). server.js 680-686, 2188-2201.
use crate::{Server, disk, js, lk};
use serde_json::{Map, Value, json};
use std::path::Path;

pub(crate) fn load(data: &Path) -> Value {
    let p = std::fs::read_to_string(data.join("plan.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    match p {
        Some(p) if p.get("items").is_some_and(Value::is_array) => p,
        _ => json!({ "items": [] }),
    }
}

/// One item as `POST /api/plan` keeps it.
fn clean_item(x: &Value) -> Value {
    let g = |k: &str| x.get(k);
    let kind = match g("kind").and_then(Value::as_str) {
        Some(k @ ("video" | "message" | "song" | "deck")) => k,
        _ => "verse",
    };
    let mut out = json!({
        "text": js::slice(&js::str_or(g("text"), ""), 200),
        "label": js::slice(&js::str_or(g("label"), ""), 100),
        "labelEn": js::slice(&js::str_or(g("labelEn"), ""), 100),
        "book": js::int32(g("book")),
        "chapter": js::int32(g("chapter")),
        "verse": if js::truthy(g("verse")) { json!(js::int32(g("verse"))) } else { Value::Null },
        "verseEnd": if js::truthy(g("verseEnd")) { json!(js::int32(g("verseEnd"))) } else { Value::Null },
        "kind": kind,
        "id": js::slice(&js::str_or(g("id"), ""), 20),
        "title": js::slice(&js::str_or(g("title"), ""), 300),
    });
    // (a slide of a presentation: its file, and which slide of how many)
    if kind == "deck" {
        out["path"] = json!(js::slice(&js::str_or(g("path"), ""), 1000));
        out["i"] = json!(js::int32(g("i")).max(0));
        out["n"] = json!(js::int32(g("n")).max(0));
    }
    out
}

impl Server {
    pub(crate) fn save_plan(&self, plan: &Value) {
        let _ = std::fs::create_dir_all(self.data_dir());
        let _ = std::fs::write(self.data_dir().join("plan.json"), js::pretty(plan, 1));
    }
    /// The plan, changed (from the console, or the phone): kept, saved, and every console told.
    pub(crate) fn set_plan_in(&self, st: &mut crate::State, items: Vec<Value>) {
        st.plan = json!({ "items": items, "updated": disk::now_ms() });
        self.save_plan(&st.plan);
        self.broadcast("plan", &st.plan);
    }
    pub fn plan(&self) -> Value {
        lk(&self.st).plan.clone()
    }
    /// `POST /api/plan`: `{ items }`, at most 200
    pub fn post_plan(&self, b: &Value) -> Value {
        let items: Vec<Value> = match b.get("items") {
            Some(Value::Array(a)) => a.iter().take(200).map(|x| clean_item(if x.is_object() { x } else { &Value::Null })).collect(),
            _ => Vec::new(),
        };
        let mut st = lk(&self.st);
        self.set_plan_in(&mut st, items);
        st.plan.clone()
    }
}

pub(crate) fn items(plan: &Value) -> Vec<Value> {
    plan.get("items").and_then(Value::as_array).cloned().unwrap_or_default()
}
pub(crate) fn obj(v: Value) -> Map<String, Value> {
    if let Value::Object(o) = v { o } else { Map::new() }
}

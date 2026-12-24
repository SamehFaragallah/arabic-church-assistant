//! handleVideos against the page's own (tests/js/hymns.js runs app.js's handleVideos and its cards on the old engine.js
//! over 368 made-up sentences with screens between: our playlists' hymns, the video database's, Tasbe7na's songs,
//! announced, named, invited, misheard, again; talk and verses). Every act, note, key and log line must be the same.
mod common;
use aca_console::model::Vid;
use aca_console::{Act, Brain};
use aca_songs::{SongIndex, Video};
use common::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn db() -> Arc<SongIndex> {
    let mut seen = std::collections::HashSet::new();
    let mut vids = Vec::new();
    for f in ["songs.json", "songs-given.json"] {
        let j: Value = serde_json::from_str(&std::fs::read_to_string(data(f)).unwrap_or_default()).unwrap_or(Value::Null);
        for src in j["sources"].as_array().into_iter().flatten() {
            for v in src["videos"].as_array().into_iter().flatten() {
                let (Some(id), Some(t)) = (v[0].as_str(), v[1].as_str()) else { continue };
                if seen.insert(id.to_string()) {
                    let mut x = Video::new(id, t);
                    x.extra.insert("playlist".into(), src["title"].clone());
                    vids.push(x);
                }
            }
        }
    }
    Arc::new(SongIndex::new(vids))
}
/// the brain's acts in the dump's shape
fn shape(a: &Act) -> Option<Value> {
    Some(match a {
        Act::VideoCard(v) => json!(["card", v["key"], v["op"], v["note"]]),
        Act::Play(v, why) => json!(["play", v.id, why]),
        Act::SongsCard(v) => match v["op"].as_str().unwrap_or("") {
            "new" => json!(["card", v["key"], "new", v["note"], v["badge"], v["matches"].as_array().map(|m| m.iter().map(|x| x["video"]["id"].clone()).collect::<Vec<_>>()).unwrap_or_default()]),
            "song" => json!(["card", v["key"], "song", v["note"], v["song"]["id"], v["song"]["src"]]),
            op => json!(["card", v["key"], op, null]),
        },
        Act::Post(p, b) if p == "timer" => json!(["timer", b]),
        Act::Post(p, b) => json!(["post", p, b]),
        _ => return None,
    })
}
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

#[test]
fn handle_videos_as_the_page() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hymns.json");
    let Ok(text) = std::fs::read_to_string(&file) else {
        panic!("tests/data/hymns.json: run `node crates/brain/tests/js/hymns.js target/rel/tmp/lyrics.json` first");
    };
    let j: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let mut k = Page::new(json!({}));
    k.b.video_db(db());
    k.b.lyrics(SONGS.lyrics.clone(), SONGS.slides.clone(), &SONGS.passes);
    let ours: Vec<Vid> = j["ours"].as_array().into_iter().flatten().filter_map(Vid::from_json).collect();
    k.b.playlists(&ours);
    k.b.settle();
    k.b.as_before(); // (what changed on purpose since 23 Dec 2026: more ways to announce a hymn, every version of its video)
    let (mut n, mut acts, mut bad) = (0, 0, Vec::new());
    for st in j["steps"].as_array().into_iter().flatten() {
        let t = st["t"].as_f64().unwrap_or(0.0);
        if st.get("screen").is_some() {
            let _ = k.b.screen(&st["screen"], t / 1000.0);
            continue;
        }
        let text = st["text"].as_str().unwrap_or("");
        let (got, found, named) = k.b.hymns_heard(text, t);
        // (a timer is not an act: when it was set is compared apart from where)
        let split = |v: Vec<Value>| -> (Vec<Value>, Vec<Value>) { v.into_iter().partition(|a| a[0] != "timer") };
        let (got, got_t) = split(got.iter().filter_map(shape).collect());
        let (want, want_t) = split(st["acts"].as_array().cloned().unwrap_or_default());
        n += 1;
        acts += want.len();
        let ok = same(&Value::Array(got.clone()), &Value::Array(want.clone())) && got_t == want_t && json!(found) == st["found"] && json!(named) == st["named"];
        if !ok && bad.len() < 5 {
            bad.push(format!("«{text}»\n   got:  {} {found:?} {named}\n   want: {} {} {}", Value::Array(got), Value::Array(want), st["found"], st["named"]));
        }
    }
    for b in &bad {
        eprintln!("{b}");
    }
    eprintln!("handleVideos: {n} sentences, {acts} acts compared with the page's");
    assert!(bad.is_empty(), "differ from the page's handleVideos");
    assert!(n > 300 && acts > 300);
}

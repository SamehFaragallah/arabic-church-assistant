//! The brain against the page itself (tests/js/page.js: app.js's automatic part lifted onto the old engine.js, the DOM a
//! list of cards, the server an echo of each screen) over made-up services: sentences said and read word by word,
//! references, quotes, «العدد اللي بعده», hymns announced (ours, the video database's, Tasbe7na's songs), songs sung with
//! the band with and without their words up, Follow the song, pictures, Hold, settings switched, verses shown by hand.
//! Every act (cards, screens, slides, plays, hymn and song cards, log and phone lines, English asked ahead) compared.
mod common;
use aca_brain::Prebuilt;
use aca_console::Act;
use aca_console::model::VRef;
use common::*;
use serde_json::{Value, json};

/// the brain's acts in the dump's shape (None: what only changes what a card shows while YouTube is down)
fn shape(a: &Act) -> Option<Value> {
    Some(match a {
        Act::Card(c) => json!(["card", c.label_en, c.source, c.auto, c.held, c.auto.map(|_| c.partial)]),
        Act::Show(r, why) => json!(["show", r.label_en(), why]),
        Act::Warm(r, en) => json!(["warm", r.book, r.chapter, r.verse, en]),
        Act::Slide { song, slide, why } => json!(["slide", song, slide, why]),
        Act::Play(v, why) => json!(["play", v.id, why]),
        Act::VideoCard(v) => json!(["vcard", v["key"], v["op"], v["note"]]),
        Act::SongsCard(v) => match v["op"].as_str().unwrap_or("") {
            "new" => json!(["hcard", v["key"], "new", v["note"]]),
            "song" => json!(["hcard", v["key"], "song", v["note"], v["song"]["id"], v["song"]["src"]]),
            "again" if v.get("song").is_some() => json!(["hcard", v["key"], "again", v["song"]["at"], v["heard"]]),
            "again" => json!(["hcard", v["key"], "again"]),
            _ => return None,
        },
        Act::SongCard(v) => match v["op"].as_str().unwrap_or("") {
            "new" => json!(["scard", v["key"], "new", v["song"]["at"], v["heard"], v.get("via").cloned().unwrap_or(Value::Null)]),
            "again" => json!(["scard", v["key"], "again", v["song"]["at"], v["heard"]]),
            "video" => json!(["scard", v["key"], "video", v["video"]["id"]]),
            _ => return None,
        },
        // (the song of a video, for the phones: not in the old page. singing.rs, 23 Dec 2026)
        Act::Post(p, _) if p == "/api/sung" => return None,
        Act::Post(p, b) => json!(["post", p, b]),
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
fn the_page_itself() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/page.json");
    let Ok(text) = std::fs::read_to_string(&file) else {
        panic!("tests/data/page.json: run `node crates/brain/tests/js/page.js target/rel/tmp/lyrics.json` first");
    };
    let j: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    // (the page in the dump has no English Bibles: this PC's server says it has none)
    let srv = Srv { english: vec!["none"], youtube_down: true, ..Srv::default() };
    let mut k = Page::custom(json!({}), srv, Some(Prebuilt { quotes: WORLD.qi.clone(), second: None, english: None }));
    k.b.settle();
    let db = {
        let mut seen = std::collections::HashSet::new();
        let mut vids = Vec::new();
        for f in ["songs.json", "songs-given.json"] {
            let j: Value = serde_json::from_str(&std::fs::read_to_string(data(f)).unwrap_or_default()).unwrap_or(Value::Null);
            for src in j["sources"].as_array().into_iter().flatten() {
                for v in src["videos"].as_array().into_iter().flatten() {
                    let (Some(id), Some(t)) = (v[0].as_str(), v[1].as_str()) else { continue };
                    if seen.insert(id.to_string()) {
                        let mut x = aca_songs::Video::new(id, t);
                        x.extra.insert("playlist".into(), src["title"].clone());
                        vids.push(x);
                    }
                }
            }
        }
        std::sync::Arc::new(aca_songs::SongIndex::new(vids))
    };
    use aca_console::Brain;
    k.b.video_db(db);
    k.b.lyrics(SONGS.lyrics.clone(), SONGS.slides.clone(), &SONGS.passes);
    let ours: Vec<aca_console::model::Vid> = j["ours"].as_array().into_iter().flatten().filter_map(aca_console::model::Vid::from_json).collect();
    k.b.playlists(&ours);
    k.b.settle();
    k.b.as_before(); // (what changed on purpose since: a verse and a song from the same words, the quotes, the videos)
    let (mut n, mut compared, mut bad) = (0, 0, Vec::new());
    for st in j["steps"].as_array().into_iter().flatten() {
        let a0 = k.acts.len();
        let seg = st["seg"].as_f64();
        let mut res = None;
        match st["op"].as_str().unwrap_or("") {
            "say" => {
                k.go(k.t + st["after"].as_f64().unwrap_or(0.0));
                let h = k.final_now(st["text"].as_str().unwrap_or(""), seg);
                res = Some((h.found.iter().map(|c| c.label_en.clone()).collect::<Vec<_>>(), h.videos.iter().map(|v| v.id.clone()).collect::<Vec<_>>()));
            }
            "read" => {
                let text = st["text"].as_str().unwrap_or("");
                let w: Vec<&str> = text.split(' ').collect();
                for i in 1..=w.len() {
                    k.go(k.t + st["each"].as_f64().unwrap_or(0.0));
                    k.interim_now(&w[..i].join(" "), seg);
                }
            }
            "screen" => k.set_screen(st["s"].clone()),
            "hold" => k.b.hold(st["on"].as_bool().unwrap_or(false)),
            "settings" => k.b.settings(&desk_settings(st["over"].clone())),
            "band" => k.band = st["level"].as_f64(),
            "show" => {
                if let Some(r) = VRef::from_json(&st["ref"]) {
                    k.show(r, st["why"].as_str().unwrap_or("operator"));
                }
            }
            _ => {}
        }
        n += 1;
        let got: Vec<Value> = k.acts[a0..].iter().filter_map(shape).collect();
        let want = st["acts"].as_array().cloned().unwrap_or_default();
        compared += want.len();
        let mut ok = same(&Value::Array(got.clone()), &Value::Array(want.clone())) && (k.t - st["t"].as_f64().unwrap_or(0.0)).abs() < 1e-9;
        if let Some((found, videos)) = &res {
            ok &= json!(found) == st["found"] && json!(videos) == st["videos"];
        }
        if !ok && bad.len() < 4 {
            bad.push(format!("step {n} {} «{}» at {}\n   got:  {} {res:?}\n   want: {} {} {}", st["op"], st["text"].as_str().unwrap_or(""), k.t, Value::Array(got),
                Value::Array(want), st["found"], st["videos"]));
        }
    }
    for b in &bad {
        eprintln!("{b}");
    }
    eprintln!("the page: {n} steps, {compared} acts compared");
    assert!(bad.is_empty(), "the brain differs from the page");
}

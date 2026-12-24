//! Stage 2, VideoMatcher and SongIndex against the old JS (tests/data/videos.json from tests/js/dump_videos.js).
mod common;
use aca_songs::{SongIndex, Video, VideoMatcher};
use common::{Diff, load, s, strs, vid};
use serde_json::{Value, json};

fn videos(v: &Value) -> Vec<Video> {
    serde_json::from_value(v.clone()).expect("videos")
}

#[test]
fn video_matcher_matches_the_js() {
    let d = load("videos.json");
    let mut ph = Diff::new("VideoMatcher.phrasesFor");
    let mut pr = Diff::new("VideoMatcher.process");
    for m in d["matchers"].as_array().expect("matchers") {
        let vs = videos(&m["videos"]);
        let mut vm = VideoMatcher::new(vs.clone(), None);
        for (v, want) in vs.iter().zip(m["phrases"].as_array().expect("phrases")) {
            ph.check(&v.title, &json!(vm.phrases_for(&v.id)), want);
        }
        for st in m["steps"].as_array().expect("steps") {
            if st[0] == "reset" {
                vm.reset();
                continue;
            }
            let out = vm.process(s(&st[0]), st[1].as_f64().expect("now"));
            pr.check(s(&st[0]), &vid(json!(out)), &st[2]);
        }
    }
    ph.done();
    pr.done();
    assert_eq!(ph.bad + pr.bad, 0, "outputs differ from the JS");
}

#[test]
fn song_index_matches_the_js() {
    let d = load("videos.json");
    let t = std::time::Instant::now();
    let mut si = SongIndex::new(videos(&d["videos"]));
    si.old = true; // (what announces a hymn has changed on purpose since: 23 Dec 2026, engine_checks.rs)
    eprintln!("SongIndex over {} videos: built in {:?}", si.size(), t.elapsed());
    let mut pr = Diff::new("SongIndex.process");
    for st in d["proc"].as_array().expect("proc") {
        if st[0] == "reset" {
            si.reset();
            continue;
        }
        let out = si.process(s(&st[0]), st[1].as_f64().expect("now"));
        pr.check(s(&st[0]), &vid(json!(out)), &st[2]);
    }
    let mut lk = Diff::new("SongIndex.lookup / near / nearTitles");
    for e in d["looks"].as_array().expect("looks") {
        let q = strs(&e[0]);
        let nt = if e[4].is_null() { Value::Null } else { vid(json!(si.near_titles(&q, None))) };
        let r = json!([vid(json!(si.lookup(&q, None, false))), vid(json!(si.lookup(&q, Some(6), true))), vid(json!(si.near(&q, Some(6), Some(0.62)))), nt]);
        lk.check(q.join(" "), &r, &json!([e[1], e[2], e[3], e[4]]));
    }
    let mut se = Diff::new("SongIndex.search");
    for e in d["searches"].as_array().expect("searches") {
        let ids: Vec<&str> = si.search(s(&e[0]), None).iter().map(|v| v.id.as_str()).collect();
        se.check(s(&e[0]), &json!(ids), &e[1]);
    }
    let all = [&pr, &lk, &se];
    all.iter().for_each(|x| x.done());
    assert_eq!(all.iter().map(|x| x.bad).sum::<usize>(), 0, "outputs differ from the JS");
}

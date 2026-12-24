//! The pure functions against the old JavaScript: tests/js/dump.js ran them (lifted out of server.js) on many inputs and
//! wrote tests/data/js_expected.json; the same inputs here must give the same outputs.
use aca_media::js;
use aca_media::youtube::{self, ar_fold, collect_videos, is_lyrics_music, json_after, playlist_title_from};
use serde_json::Value;
use std::collections::HashSet;

fn expected() -> Value {
    let t = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/js_expected.json")).expect("js_expected.json");
    serde_json::from_str(&t).expect("JSON")
}
fn opt(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

#[test]
fn links_folding_pages_and_order_as_the_js() {
    let x = expected();
    for row in x["ids"].as_array().unwrap() {
        let u = row[0].as_str().unwrap();
        assert_eq!(youtube::playlist_id_from(u), opt(&row[1]), "playlistIdFrom({u:?})");
        assert_eq!(youtube::video_id_from(u), opt(&row[2]), "videoIdFrom({u:?})");
        assert_eq!(youtube::channel_link_from(u), opt(&row[3]), "channelLinkFrom({u:?})");
    }
    let mut n = 0;
    for row in x["fold"].as_array().unwrap() {
        let t = row[0].as_str().unwrap();
        assert_eq!(ar_fold(t), row[1].as_str().unwrap(), "arFold({t:?})");
        assert_eq!(is_lyrics_music(t, ""), row[2] == 1, "isLyricsMusic({t:?})");
        n += 1;
    }
    assert!(n > 2000, "the video database's titles");
    for p in x["pages"].as_array().unwrap() {
        let html = p["html"].as_str().unwrap();
        let data = json_after(html, "var ytInitialData = ").or_else(|| json_after(html, "window[\"ytInitialData\"] = ")).expect("the page's data");
        let mut out = Vec::new();
        let tokens = collect_videos(&data, &mut out, &mut HashSet::new());
        let got: Vec<Value> = out.iter().map(youtube::Video::to_json).collect();
        assert_eq!(Value::from(got), p["videos"], "collectVideos on {html}");
        assert_eq!(Value::from(tokens), p["tokens"], "tokens of {html}");
        assert_eq!(playlist_title_from(&data), p["title"].as_str().unwrap(), "playlistTitleFrom of {html}");
    }
    for row in x["xml"].as_array().unwrap() {
        assert_eq!(youtube::xml_text(row[0].as_str().unwrap()), row[1].as_str().unwrap());
    }
    let want: Vec<&str> = x["sorted"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    let mut got = want.clone();
    got.reverse();
    got.sort_by(|a, b| js::locale_compare(a, b));
    // (ties keep their order in a stable sort: compare the texts, not their places)
    assert_eq!(got, want, "localeCompare's order");
    // the API.Bible list as englishList orders it (the famous first, then abbreviation, then description)
    let t = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/apibible-bibles.json")).unwrap();
    let mut bibles = serde_json::from_str::<Value>(&t).unwrap()["bibles"].as_array().unwrap().clone();
    bibles.reverse();
    aca_media::english::order_bibles(&mut bibles);
    let ids: Vec<&Value> = bibles.iter().map(|b| &b["id"]).collect();
    assert_eq!(Value::from(ids.into_iter().cloned().collect::<Vec<_>>()), x["order"], "englishList's order");
}

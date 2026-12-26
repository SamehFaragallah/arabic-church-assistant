//! The video database (data\songs.json): the real file kept byte for byte, the given lists, channels and playlists read
//! from a stand-in YouTube, new videos found by the timer, the routes.
mod common;
use aca_host::Module;
use aca_media::{VideoDb, YouTube};
use common::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

fn db_with(host: &Arc<TestHost>, base: &str) -> VideoDb {
    let mut d = VideoDb::new(host.clone());
    d.youtube = YouTube { base: base.into(), search_again_after: Duration::from_millis(10) };
    d
}
fn page(ids: &[&str]) -> String {
    let items: Vec<Value> = ids.iter().map(|id| json!({ "playlistVideoRenderer": { "videoId": id, "title": { "simpleText": format!("t {id}") } } })).collect();
    format!("<script>var ytInitialData = {};</script>", json!({ "metadata": { "playlistMetadataRenderer": { "title": "List title" } }, "contents": items }))
}

#[test]
fn the_real_file_is_written_back_the_same_and_given_lists_go_in_once() {
    let host = TestHost::new("songdb-real");
    let real = std::fs::read(real_data().join("songs.json")).unwrap();
    std::fs::write(host.data.join("songs.json"), &real).unwrap();
    let d = VideoDb::new(host.clone());
    d.save();
    assert!(std::fs::read(host.data.join("songs.json")).unwrap() == real, "songs.json written as the old code wrote it");
    let p = d.public_songs();
    let src: Value = serde_json::from_slice(&real).unwrap();
    let mut seen = std::collections::HashSet::new();
    let unique = src["sources"].as_array().unwrap().iter().flat_map(|s| s["videos"].as_array().unwrap()).filter(|v| seen.insert(v[0].to_string())).count();
    assert_eq!(p["videos"].as_array().unwrap().len(), unique, "each video once");
    assert_eq!(p["videos"][0], json!([src["sources"][0]["videos"][0][0], src["sources"][0]["videos"][0][1], 0]));
    let keys: Vec<&String> = p["sources"][0].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["id", "kind", "url", "title", "fetchedAt", "error", "count"]);

    // the given lists: into a database that lacks them, once; one taken out is not put back
    let host = TestHost::new("songdb-given");
    std::fs::copy(real_data().join("songs-given.json"), host.root.join("data").join("songs-given.json")).unwrap();
    let d = VideoDb::new(host.clone());
    d.add_given_sources();
    let p = d.public_songs();
    let n = p["sources"].as_array().unwrap().len();
    assert!(n >= 2, "{n}");
    assert_eq!(host.logs.lock().unwrap().len(), n, "a line each: {}", host.log_text());
    let first = p["sources"][0]["id"].clone();
    d.remove_source(Some(&first));
    d.add_given_sources();
    assert_eq!(d.public_songs()["sources"].as_array().unwrap().len(), n - 1, "not put back");
    let file: Value = serde_json::from_str(&std::fs::read_to_string(host.data.join("songs.json")).unwrap()).unwrap();
    assert_eq!(file["given"].as_array().unwrap().len(), n);
}

#[test]
fn channels_playlists_new_videos_and_routes() {
    let s = stand_in(|a| {
        let t = a.target.as_str();
        if t == "/@church?hl=ar" {
            text(200, r#"<html><meta property="og:title" content="Church &amp; Choir"><link rel="canonical" href="https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv"></html>"#)
        } else if t.starts_with("/playlist?list=UUabcdefghijklmnopqrstuv") {
            text(200, &page(&["C1", "C2", "C3", "C4", "C5"]))
        } else if t.starts_with("/playlist?list=PLmusiclist1") {
            text(200, &page(&["P1", "P2"]))
        } else if t.starts_with("/feeds/videos.xml?playlist_id=UUabcdefghijklmnopqrstuv") {
            text(200, "<feed><title>x</title><entry><yt:videoId>NEW1</yt:videoId><title>New &amp; good</title></entry><entry><yt:videoId>C1</yt:videoId><title>old</title></entry></feed>")
        } else {
            text(404, "")
        }
    });
    let host = TestHost::new("songdb-yt");
    let d = Arc::new(db_with(&host, &s.base));
    let (code, v) = answer(d.handle(&req("POST", "/api/songs/add", json!({ "url": "https://www.youtube.com/@church/videos" }))));
    assert_eq!((code, &v), (200, &json!({ "ok": true, "source": { "id": "UUabcdefghijklmnopqrstuv", "kind": "channel", "title": "Church & Choir", "count": 5 } })));
    let (_, v) = answer(d.handle(&req("POST", "/api/songs/add", json!({ "url": "https://www.youtube.com/playlist?list=PLmusiclist1" }))));
    assert_eq!(v["source"]["kind"], "playlist");
    let (code, v) = answer(d.handle(&req("POST", "/api/songs/add", json!({ "url": "https://example.com" }))));
    assert_eq!(code, 400);
    assert!(v["error"].as_str().unwrap().starts_with("That isn't a YouTube playlist or channel link."));
    let (code, v) = answer(d.handle(&req("POST", "/api/songs/add", json!({ "url": "https://www.youtube.com/playlist?list=PLfeedonly1" }))));
    assert_eq!(code, 400, "{v}");
    let (_, songs) = answer(d.handle(&req("GET", "/api/songs", Value::Null)));
    assert_eq!(songs["sources"][0]["url"], "https://www.youtube.com/@church");
    assert_eq!(songs["videos"].as_array().unwrap().len(), 7);
    assert_eq!(host.events_named("songs").last().unwrap()["count"], 7);

    // the timer: new videos at the top of their list, a line in the log, the consoles told
    let mut d2 = db_with(&host, &s.base);
    d2.refresh_after = Duration::from_millis(5);
    d2.check_first = Duration::from_millis(30);
    d2.check_every = Duration::from_millis(80);
    let d2 = Arc::new(d2);
    d2.start_timers();
    assert!(wait_for(5, || s.count("/feeds/videos.xml?playlist_id=UUabcdefghijklmnopqrstuv") >= 2), "looked again and again");
    d2.stop_timers();
    let p = d2.public_songs();
    assert_eq!(p["videos"][0], json!(["NEW1", "New & good", 0]), "new at the top");
    assert_eq!(p["sources"][0]["count"], 6, "once only");
    assert!(host.log_text().contains("Video database: 1 new in Church & Choir (New & good)"), "{}", host.log_text());
    assert_eq!(s.count("/@church?hl=ar"), 1, "read just now: not read again when the app starts");
    std::thread::sleep(Duration::from_millis(150)); // (one that was on its way, on a busy computer)
    let feeds = s.count("feeds/videos.xml");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(s.count("feeds/videos.xml"), feeds, "stopped");

    // read again when asked: a list that came back much shorter keeps its titles
    let (_, v) = answer(d2.handle(&req("POST", "/api/songs/refresh", json!({ "id": "UUabcdefghijklmnopqrstuv" }))));
    assert_eq!(v["sources"][0]["error"], "", "{v}");
    assert_eq!(v["sources"][0]["count"], 5, "read whole again");
    let s2 = stand_in(|a| if a.target.starts_with("/playlist?list=PLmusiclist1") { text(200, &page(&["P1"])) } else { text(404, "") });
    let d3 = db_with(&host, &s2.base);
    d3.refresh(false, Some("PLmusiclist1"));
    let p = d3.public_songs();
    assert_eq!(p["sources"][1]["error"], "YouTube gave only part of the list; kept the titles from before");
    assert_eq!(p["sources"][1]["count"], 2);
    let (_, v) = answer(d3.handle(&req("POST", "/api/songs/remove", json!({ "id": "PLmusiclist1" }))));
    assert_eq!(v, json!({ "ok": true }));
    assert_eq!(d3.public_songs()["sources"].as_array().unwrap().len(), 1);
}

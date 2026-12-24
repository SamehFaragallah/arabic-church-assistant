//! test/youtube.test.js, ported: the YouTube playlist reader with pages shaped like YouTube's (no internet: a stand-in
//! on 127.0.0.1), and more: retries, search order, the playlists' routes and file.
mod common;
use aca_host::{Host, Module};
use aca_media::youtube::{self, YouTube, is_lyrics_music, playlist_id_from, video_id_from};
use aca_media::Playlists;
use common::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn pvr(id: &str, t: &str) -> Value {
    json!({ "playlistVideoRenderer": { "videoId": id, "title": { "runs": [{ "text": t }] }, "lengthText": { "simpleText": "3:45" }, "isPlayable": true } })
}
// page in the classic layout, with a "load more" token; the continuation answers in the new (lockup) layout
fn page() -> Value {
    json!({ "metadata": { "playlistMetadataRenderer": { "title": "موسيقى ترانيم للكنيسة والنيروز | توزيع بولس باسيلى" } },
      "contents": { "twoColumnBrowseResultsRenderer": { "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": { "contents": [{ "itemSectionRenderer": { "contents": [{ "playlistVideoListRenderer": { "contents": [
        pvr("AAAAAAAAAA1", "موسيقى ترنيمة أنا عايز أشكرك | توزيع بولس باسيلى"),
        pvr("AAAAAAAAAA2", "موسيقى ترنيمة \"ربنا موجود\" \\ test"),
        { "playlistVideoRenderer": { "videoId": "AAAAAAAAAA3", "title": { "runs": [{ "text": "[Deleted video]" }] }, "isPlayable": false } },
        { "continuationItemRenderer": { "continuationEndpoint": { "commandExecutorCommand": { "commands": [{ "continuationCommand": { "token": "TOKEN1" } }] } } } }
      ] } }] } }] } } } }] } } })
}
fn html_of(page: &Value) -> String {
    format!(
        "<html><script>var ytInitialData = {};</script><script>ytcfg.set({{\"INNERTUBE_API_KEY\":\"KEY123\",\"INNERTUBE_CLIENT_VERSION\":\"2.20261101.01.00\"}});</script></html>",
        serde_json::to_string(page).unwrap()
    )
}
fn cont() -> Value {
    json!({ "onResponseReceivedActions": [{ "appendContinuationItemsAction": { "continuationItems": [
      { "lockupViewModel": { "contentId": "BBBBBBBBBB1", "contentType": "LOCKUP_CONTENT_TYPE_VIDEO", "metadata": { "lockupMetadataViewModel": { "title": { "content": "موسيقى ترنيمة قلبي الخفاق | توزيع بولس باسيلى" } } } } },
      pvr("AAAAAAAAAA1", "duplicate")
    ] } }] })
}
const FEED: &str = "<feed><title>Feed title &amp; more</title><entry><yt:videoId>CCCCCCCCCC1</yt:videoId><title>موسيقى ترنيمة سبحوه</title></entry><entry><yt:videoId>CCCCCCCCCC2</yt:videoId><title>Hallelujah &amp; هللويا</title></entry></feed>";

/// The old test's stand-in for YouTube.
fn youtube_stand_in() -> StandIn {
    let html = html_of(&page());
    stand_in(move |a| {
        let t = &a.target;
        if t.contains("/playlist?list=GOOD") {
            text(200, &html)
        } else if t.contains("/youtubei/v1/browse") {
            json_answer(200, &if a.json()["continuation"] == "TOKEN1" { cont() } else { json!({}) })
        } else if t.contains("/playlist?list=FEEDONLY") {
            text(200, "<html>nothing</html>")
        } else if t.contains("feeds/videos.xml") && !t.contains("MISSING") {
            text(200, FEED)
        } else {
            text(404, "")
        }
    })
}
fn yt(base: &str) -> YouTube {
    YouTube { base: base.into(), search_again_after: Duration::from_millis(20) }
}

#[test]
fn ids_from_links() {
    assert_eq!(playlist_id_from("https://youtube.com/playlist?list=PLU6ETb4LbcJgHzSiu80t1VtJ7ITud6qlO&si=nMlamFpJj8oRYSns").as_deref(), Some("PLU6ETb4LbcJgHzSiu80t1VtJ7ITud6qlO"));
    assert_eq!(
        playlist_id_from("https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PLU6ETb4LbcJgHzSiu80t1VtJ7ITud6qlO&index=2").as_deref(),
        Some("PLU6ETb4LbcJgHzSiu80t1VtJ7ITud6qlO")
    );
    assert_eq!(video_id_from("https://youtu.be/dQw4w9WgXcQ?si=abc").as_deref(), Some("dQw4w9WgXcQ"));
    assert_eq!(video_id_from("https://www.youtube.com/shorts/dQw4w9WgXcQ").as_deref(), Some("dQw4w9WgXcQ"));
    assert_eq!(video_id_from("  dQw4w9WgXcQ ").as_deref(), Some("dQw4w9WgXcQ"));
    assert_eq!(video_id_from("https://example.com/x"), None);
    assert_eq!(youtube::channel_link_from("https://www.YouTube.com/@BolesBasely/videos").as_deref(), Some("https://www.youtube.com/@BolesBasely"));
    assert_eq!(youtube::channel_link_from("https://www.youtube.com/playlist?list=PLx"), None);
}

#[test]
fn playlist_page_load_more_feed_and_errors() {
    let s = youtube_stand_in();
    let y = yt(&s.base);
    let pl = y.fetch_playlist("GOOD", 0).expect("the playlist");
    assert_eq!(pl.title, "موسيقى ترانيم للكنيسة والنيروز | توزيع بولس باسيلى", "playlist title");
    let ids: Vec<&str> = pl.videos.iter().map(|v| v.id.as_str()).collect();
    assert_eq!(ids, ["AAAAAAAAAA1", "AAAAAAAAAA2", "BBBBBBBBBB1"], "page + load more, no deleted, no duplicates");
    assert_eq!(pl.videos[1].title, "موسيقى ترنيمة \"ربنا موجود\" \\ test", "title with quotes/backslash survives");
    assert_eq!(pl.videos[0].duration, "3:45");
    assert!(!pl.partial);
    let asked = s.asked();
    assert!(asked.iter().any(|a| a.target.contains("key=KEY123")), "api key used for load more");
    let browse = asked.iter().find(|a| a.target.contains("/youtubei/v1/browse")).unwrap();
    assert_eq!(browse.method, "POST");
    assert_eq!(browse.json()["context"]["client"]["clientVersion"], "2.20261101.01.00");
    assert_eq!(browse.header("Cookie"), Some("CONSENT=YES+1; SOCS=CAI"));
    let first = asked.iter().find(|a| a.target.contains("/playlist?list=GOOD")).unwrap();
    assert_eq!(first.target, "/playlist?list=GOOD&hl=ar");
    assert_eq!(first.header("Accept-Language"), Some("ar,en;q=0.8"));

    let f = y.fetch_playlist("FEEDONLY", 0).expect("the feed");
    let titles: Vec<&str> = f.videos.iter().map(|v| v.title.as_str()).collect();
    assert_eq!((f.title.as_str(), titles, f.partial), ("Feed title & more", vec!["موسيقى ترنيمة سبحوه", "Hallelujah & هللويا"], true), "feed fallback");

    let e = y.fetch_playlist("MISSING", 0).expect_err("a missing playlist");
    assert!(e.contains("Public or Unlisted"), "missing playlist message: {e}");
    assert!(e.contains("(HTTP 404)"), "{e}");
}

#[test]
fn load_more_is_asked_again_once_then_left() {
    // the first "load more" fails, the second try brings the videos; a list whose "load more" fails twice keeps its page
    let html = html_of(&page());
    let tries = Arc::new(AtomicUsize::new(0));
    let t2 = tries.clone();
    let s = stand_in(move |a| {
        if a.target.contains("/playlist?list=") {
            text(200, &html)
        } else if a.target.contains("/youtubei/v1/browse") {
            let n = t2.fetch_add(1, Ordering::SeqCst);
            if n == 0 || n >= 2 { text(500, "busy") } else { json_answer(200, &cont()) }
        } else {
            text(404, "")
        }
    });
    let y = yt(&s.base);
    let pl = y.fetch_playlist("RETRY", 0).unwrap();
    assert_eq!(pl.videos.len(), 3, "the second try brought the load more");
    assert_eq!(s.count("/youtubei/v1/browse"), 2);
    let pl = y.fetch_playlist("RETRY2", 0).unwrap();
    assert_eq!(pl.videos.len(), 2, "both tries failed: the page's videos");
    assert_eq!(s.count("/youtubei/v1/browse"), 4, "asked twice, no more");
}

#[test]
fn private_playlist_and_pages_without_data() {
    let s = stand_in(|a| {
        if a.target.contains("list=PRIV") {
            let p = json!({ "alerts": [{ "alertRenderer": { "text": { "simpleText": "This playlist does not exist." } } }] });
            text(200, &format!("<script>var ytInitialData = {};</script>", p))
        } else if a.target.contains("list=JUNK") {
            text(200, "<html>no data</html>")
        } else if a.target.contains("list=WIN") {
            // the other way the page can hold it
            text(200, &format!("<script>window[\"ytInitialData\"] = {};</script>", page()))
        } else {
            text(500, "")
        }
    });
    let y = yt(&s.base);
    let e = y.fetch_playlist("PRIV", 0).unwrap_err();
    assert!(e.contains("(the playlist is private or does not exist)"), "{e}");
    let e = y.fetch_playlist("JUNK", 0).unwrap_err();
    assert!(e.contains("(could not read the page)"), "{e}");
    assert_eq!(y.fetch_playlist("WIN", 0).unwrap().videos.len(), 2, "window[\"ytInitialData\"]");
}

fn vr(id: &str, t: &str, ch: &str) -> Value {
    json!({ "videoRenderer": { "videoId": id, "title": { "runs": [{ "text": t }] }, "lengthText": { "simpleText": "4:10" }, "ownerText": { "runs": [{ "text": ch }] } } })
}
fn page_of(v: &Value) -> String {
    format!("<script>var ytInitialData = {};</script>", v)
}

#[test]
fn search_did_you_mean_and_words_and_music() {
    // YouTube's "Did you mean" is followed when it found nothing (29 Nov: «حبيبي سباني بحبك سباني», misheard)
    let s = stand_in(|a| {
        let q = a.param("search_query").unwrap_or_default();
        if q == "حبيبي سباني بحبك سباني" {
            text(200, &page_of(&json!({ "contents": { "didYouMeanRenderer": { "correctedQuery": { "runs": [{ "text": "حبيبي سباني بحبه سباني" }] },
              "correctedQueryEndpoint": { "searchEndpoint": { "query": "حبيبي سباني بحبه سباني" } } } } })))
        } else {
            text(200, &page_of(&json!({ "contents": [vr("DDDDDDDDDD1", "أدنو اليك أرتاح- موسيقى وكلمات", "Word & Melody ترانيم كلمة ولحن"), vr("DDDDDDDDDD2", "ادنو اليك ارتاح - المرنم فلان", "المرنم فلان")] })))
        }
    });
    let r = yt(&s.base).search("حبيبي سباني بحبك سباني").unwrap();
    let asked: Vec<String> = s.asked().iter().map(|a| a.param("search_query").unwrap()).collect();
    let ids: Vec<&str> = r.videos.iter().map(|v| v.id.as_str()).collect();
    assert_eq!(asked, ["حبيبي سباني بحبك سباني", "حبيبي سباني بحبه سباني"], "the corrected words are searched");
    assert_eq!(r.corrected.as_deref(), Some("حبيبي سباني بحبه سباني"));
    assert_eq!(ids, ["DDDDDDDDDD1", "DDDDDDDDDD2"]);
    assert_eq!(r.videos.iter().map(|v| v.lyrics).collect::<Vec<_>>(), [true, false], "words and music told from a singer's own recording");
    assert!(s.asked()[0].target.contains("&sp=EgIQAQ%253D%253D"));
    let titles = ["موسيقى ترنيمة تكفينى نعمتك | طبقة1 | توزيع بولس باسيلى", "ترنيمة بالكلمات", "Hymn (Lyrics)", "ترنيمة تكفيني نعمتك - صموئيل فاروق"];
    assert_eq!(titles.map(|t| is_lyrics_music(t, "")), [true, true, true, false], "«طبقة 1 | توزيع», «كلمات», lyrics");
    let j = r.to_json();
    assert_eq!(j["videos"][0], json!({ "id": "DDDDDDDDDD1", "title": "أدنو اليك أرتاح- موسيقى وكلمات", "duration": "4:10", "channel": "Word & Melody ترانيم كلمة ولحن", "lyrics": true }));
}

#[test]
fn search_order_limit_retry_and_showing_results_for() {
    // 30 results, one twice and one with no title: the first 25 seen, in the page's order, untitled left out
    let mut items: Vec<Value> = (0..30).map(|i| vr(&format!("V{i:010}"), &format!("title {i}"), "ch")).collect();
    items.insert(3, vr("V0000000001", "again", "ch"));
    items.insert(5, json!({ "videoRenderer": { "videoId": "NOTITLE0000", "title": { "runs": [] } } }));
    let many = page_of(&json!({ "contents": { "a": items, "showingResultsForRenderer": { "correctedQuery": { "runs": [{ "text": " fixed words " }] } } } }));
    let empty_once = Arc::new(AtomicUsize::new(0));
    let e2 = empty_once.clone();
    let s = stand_in(move |a| {
        let q = a.param("search_query").unwrap_or_default();
        if q == "many" {
            text(200, &many)
        } else if q == "flaky" && e2.fetch_add(1, Ordering::SeqCst) == 0 {
            text(200, "<html>no data at all</html>")
        } else if q == "down" {
            text(503, "")
        } else {
            text(200, &page_of(&json!({ "contents": [vr("FLAKY000001", "found it", "x")] })))
        }
    });
    let y = yt(&s.base);
    let r = y.search("many").unwrap();
    let ids: Vec<String> = r.videos.iter().map(|v| v.id.clone()).collect();
    let mut want: Vec<String> = (0..24).map(|i| format!("V{i:010}")).collect();
    want.retain(|x| x != "NOTITLE0000");
    assert_eq!(ids.len(), 24, "25 kept, the untitled one left out after");
    assert_eq!(ids, want);
    assert_eq!(r.corrected.as_deref(), Some("fixed words"), "\"Showing results for\": said, with its results");
    let r = y.search("flaky").unwrap();
    assert_eq!(r.videos.len(), 1, "a page with nothing in it: asked once more");
    assert_eq!(s.asked().iter().filter(|a| a.param("search_query").as_deref() == Some("flaky")).count(), 2);
    let e = y.search("down").unwrap_err();
    assert_eq!(e, "HTTP 503");
}

/// The playlists as the app has them: the routes, data\videos.json, the settings and the consoles told.
#[test]
fn playlists_routes_file_and_settings() {
    let host = TestHost::new("playlists");
    let mut p = Playlists::new(host.clone());
    let s2 = stand_in({
        let html = html_of(&page());
        move |a| {
            if a.target.contains("/playlist?list=") { text(200, &html) }
            else if a.target.contains("/youtubei/v1/browse") { json_answer(200, &cont()) }
            else if a.target.contains("/oembed?") { json_answer(200, &json!({ "title": "A single hymn" })) }
            else { text(404, "") }
        }
    });
    p.youtube = yt(&s2.base);
    let link = "https://www.youtube.com/playlist?list=PLGOODLIST1";
    let (code, v) = answer(p.handle(&req("POST", "/api/videos/add", json!({ "url": format!("  {link} ") }))));
    assert_eq!(code, 200, "{v}");
    assert_eq!(v, json!({ "ok": true, "playlist": { "id": "PLGOODLIST1", "title": "موسيقى ترانيم للكنيسة والنيروز | توزيع بولس باسيلى", "count": 3, "partial": false } }));
    assert_eq!(host.setting("playlists"), json!([link]), "the playlists' links in the settings");
    let (_, v) = answer(p.handle(&req("POST", "/api/videos/add", json!({ "url": "https://youtu.be/dQw4w9WgXcQ" }))));
    assert_eq!(v["playlist"], json!({ "id": "singles", "title": "Single videos", "count": 1, "partial": false }));
    assert!(s2.asked().iter().any(|a| a.target == "/oembed?url=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3DdQw4w9WgXcQ&format=json"));
    assert_eq!(host.setting("playlists"), json!([link]), "singles is not a link");
    let (_, v) = answer(p.handle(&req("POST", "/api/videos/add", json!({ "url": "https://www.youtube.com/@SomeChannel" }))));
    assert!(v["error"].as_str().unwrap().starts_with("That is a channel."), "{v}");
    let (_, v) = answer(p.handle(&req("POST", "/api/videos/add", json!({}))));
    assert!(v["error"].as_str().unwrap().starts_with("That isn't a YouTube playlist or video link."), "{v}");

    let (_, lib) = answer(p.handle(&req("GET", "/api/videos", Value::Null)));
    assert_eq!(lib["playlists"].as_array().unwrap().len(), 2);
    let first = &lib["playlists"][0];
    let keys: Vec<&String> = first.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["id", "url", "title", "fetchedAt", "partial", "error", "videos"]);
    assert_eq!(first["videos"][0], json!({ "id": "AAAAAAAAAA1", "title": "موسيقى ترنيمة أنا عايز أشكرك | توزيع بولس باسيلى", "duration": "3:45" }));
    assert_eq!(host.events_named("videos").last().unwrap(), &lib, "the consoles told");

    // the file: JSON.stringify(videoLib, null, 1), read back by a new start
    let file = std::fs::read_to_string(host.data.join("videos.json")).unwrap();
    assert!(file.starts_with("{\n \"playlists\": [\n  {\n   \"id\": \"PLGOODLIST1\",\n   \"url\": \"https://www.youtube.com/playlist?list=PLGOODLIST1\","), "{}", &file[..200]);
    let again = Playlists::new(host.clone());
    assert_eq!(again.public_library(), lib);
    assert_eq!(p.phone_videos().len(), 4);

    // refresh: only those not read for 12 hours when the app starts; the playlist's title and videos read again
    let before = s2.count("/playlist?list=");
    p.refresh(true);
    assert_eq!(s2.count("/playlist?list="), before, "read just now: not again");
    p.refresh(false);
    assert_eq!(s2.count("/playlist?list="), before + 1, "asked for: read again (not singles)");
    // a link typed into settings.json by hand is added
    host.set("playlists", json!([link, "https://www.youtube.com/playlist?list=PLBYHAND001"]));
    p.refresh(true);
    let (_, lib) = answer(p.handle(&req("GET", "/api/videos", Value::Null)));
    assert_eq!(lib["playlists"].as_array().unwrap().len(), 3);
    assert_eq!(lib["playlists"][2]["id"], "PLBYHAND001");

    let (_, v) = answer(p.handle(&req("POST", "/api/videos/remove", json!({ "id": "PLGOODLIST1" }))));
    assert_eq!(v, json!({ "ok": true }));
    assert_eq!(host.setting("playlists"), json!(["https://www.youtube.com/playlist?list=PLBYHAND001"]));

    // the phone's song search: the playlists first, then the video database's (each once)
    let found = p.find_songs(" أشكرك ", &|q, n| {
        assert_eq!((q, n), ("أشكرك", 40));
        vec![("AAAAAAAAAA1".into(), "x".into()), ("ZZZZZZZZZZ1".into(), "from the database".into())]
    });
    assert_eq!(found, vec![
        json!({ "id": "AAAAAAAAAA1", "title": "موسيقى ترنيمة أنا عايز أشكرك | توزيع بولس باسيلى", "duration": "3:45", "mine": true }),
        json!({ "id": "ZZZZZZZZZZ1", "title": "from the database" }),
    ]);

    // search through the route
    let (code, v) = answer(p.handle(&req("GET", "/api/youtube/search?q=%20%20", Value::Null)));
    assert_eq!((code, v["error"].as_str()), (400, Some("Type something to search for.")));
    let (code, v) = answer(p.handle(&req("GET", "/api/youtube/search?q=x", Value::Null)));
    assert_eq!(code, 502);
    assert!(v["error"].as_str().unwrap().starts_with("YouTube could not be searched (HTTP 404)"), "{v}");
}

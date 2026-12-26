//! Hymns and songs through the page's glue: a hymn of our playlists announced (it plays by itself, once, not over a
//! picture), a hymn not in them (its card with the video database's videos and its song's words, the phone and the log),
//! its slides followed as it is sung, a song heard with no announcement (its card, its video, heard again), the slide
//! patterns learnt (learnSlide) and the page's songPatterns against the JS (tests/js/patterns.js).
mod common;
use aca_console::Brain;
use aca_console::model::{Vid, song_slides};
use aca_songs::{SongIndex, Video};
use common::*;
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

/// the video database: songs.json and the given lists (songs-given.json), each video once, its list's title as playlist
static DB: LazyLock<Arc<SongIndex>> = LazyLock::new(|| {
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
});
const BLESS: i64 = 461; // «باركي يا نفسي الرب ولا تنسي كل حسناته»: a chorus and three verses of two slides
const BLESS_VIDEO: &str = "SvwBjIxZozM";

fn page(over: Value) -> Page {
    let mut k = Page::new(over);
    k.b.video_db(DB.clone());
    k.b.lyrics(SONGS.lyrics.clone(), SONGS.slides.clone(), &SONGS.passes);
    k.b.settle();
    k
}
fn ours() -> Vec<Vid> {
    vec![
        Vid { id: BLESS_VIDEO.into(), title: "باركي يا نفسي الرب ولا تنسي كل حسانته- ترانيم كلمة ولحن".into(), playlist: "Our hymns".into(), ..Vid::default() },
        Vid { id: "QT4vbYcUCnA".into(), title: "امكث معي يا سيدي- ترانيم كلمة ولحن".into(), playlist: "Our hymns".into(), ..Vid::default() },
    ]
}
const ANNOUNCE: &str = "والان هنرنم مع بعض ترنيمة باركي يا نفسي الرب ولا تنسي كل حسناته";

#[test]
fn our_playlists_hymn_announced() {
    let mut c = Checks::default();
    let mut k = page(json!({}));
    k.b.playlists(&ours());
    let h = k.say(ANNOUNCE, 2.0);
    c.eq("announced: the chip in the transcript", h.videos.iter().map(|v| v.id.clone()).collect::<Vec<_>>(), vec![BLESS_VIDEO.to_string()]);
    let cards = k.video_cards();
    c.eq("… its card", cards.iter().map(|v| (v["key"].as_str().unwrap_or("").to_string(), v["op"].as_str().unwrap_or("").to_string())).collect::<Vec<_>>(),
        vec![(format!("v:{BLESS_VIDEO}"), "new".to_string())]);
    c.eq("… it plays by itself", k.plays().iter().map(|(v, w)| (v.id.clone(), w.clone())).collect::<Vec<_>>(), vec![(BLESS_VIDEO.to_string(), Some("auto-video".to_string()))]);
    let log = k.posts("/api/hymn");
    c.eq("… the log: announced, played, ours", log.last().map(|b| (b["id"].clone(), b["how"].clone(), b["played"].clone(), b["mine"].clone())),
        Some((json!(BLESS_VIDEO), json!("announced"), json!(true), json!(true))));
    // (its words' verse has a card beside the hymn's since 23 Dec 2026, and does not go up: "Allow it to find both")
    c.eq("… its words (Psalm 103:2) do not go up as a verse: a card only", (k.cards.iter().map(|x| x.auto).collect::<Vec<_>>(), k.shows.len()), (vec![Some(false)], 0));
    c.eq("… the screen plays it (the server's echo)", k.screen["type"].clone(), json!("video"));
    // announced again while it plays: no second start
    k.say(ANNOUNCE, 30.0);
    c.eq("announced again while it plays: not started again", k.plays().len(), 1);
    // it ended; announced again later: it played by itself once already (Settings: once)
    k.set_screen(json!({ "type": "clear", "by": "video-end" }));
    k.say(ANNOUNCE, 30.0);
    c.eq("ended, announced again: not played again", k.plays().len(), 1);
    c.ok("… the card says why", k.video_cards().last().is_some_and(|v| v["note"].as_str().unwrap_or("").contains("already played by itself once")));
    // a picture up: it does not play over it
    let mut p = page(json!({}));
    p.b.playlists(&ours());
    p.set_screen(json!({ "type": "image", "image": { "name": "giving.png" }, "by": "operator" }));
    p.say(ANNOUNCE, 2.0);
    c.eq("a picture up: not played", p.plays().len(), 0);
    c.ok("… its card says so", p.video_cards().last().is_some_and(|v| v["note"].as_str().unwrap_or("").ends_with("(it did not play by itself: a picture is on the screen)")));
    // the boxes: play by itself off; hymns not listened for
    let mut a = page(json!({ "videoAutoPlay": false }));
    a.b.playlists(&ours());
    a.say(ANNOUNCE, 2.0);
    c.eq("videoAutoPlay off: its card, no play", (a.video_cards().len(), a.plays().len()), (1, 0));
    let mut d = page(json!({ "videoDetect": false }));
    d.b.playlists(&ours());
    d.say(ANNOUNCE, 2.0);
    c.eq("videoDetect off: nothing for hymns", (d.video_cards().len(), d.songs_cards().len(), d.posts("/api/hymn").len()), (0, 0, 0));
    // the phone: a playlist's video by its title; a verse by its words; a song by its title
    let mut v = page(json!({}));
    v.b.playlists(&ours());
    c.eq("phone: «امكث معي يا سيدي» is our video", v.b.voice_video("امكث معي يا سيدي").map(|x| x.id), Some("QT4vbYcUCnA".to_string()));
    c.eq("phone: a verse by its words", v.b.voice_verse("لانه هكذا احب الله العالم حتى بذل ابنه الوحيد").map(|r| r.label_en()), Some("John 3:16".to_string()));
    c.eq("phone: a song by its title", v.b.voice_song("باركي يا نفسي الرب ولا تنسي كل حسناته").map(|x| x.0), Some(BLESS));
    c.done("our playlists' hymn announced");
}

/// sings a song's slides from `from` on: each line word by word (0.35 s a word), its sentence at the line's end
fn sing(k: &mut Page, song: i64, from: usize, upto: usize, seg: &mut f64) {
    let s = SONGS.lyrics.get(song).cloned().unwrap_or_default();
    for sl in song_slides(&s).iter().skip(from).take(upto - from) {
        for l in &sl.lines {
            let line = aca_console::model::no_rep(l);
            let times = aca_console::model::rep_of(l).and_then(|(_, n)| n.parse::<usize>().ok()).unwrap_or(1);
            for _ in 0..times {
                *seg += 1.0;
                let w: Vec<&str> = line.split(' ').collect();
                for i in 1..=w.len() {
                    k.go(k.t + 0.35);
                    k.interim_now(&w[..i].join(" "), Some(*seg));
                }
                k.go(k.t + 0.5);
                k.final_now(&line, Some(*seg));
            }
        }
        k.wait(1.0);
    }
}

#[test]
fn hymn_announced_then_sung() {
    let mut c = Checks::default();
    let mut k = page(json!({ "songFollow": true }));
    k.say(ANNOUNCE, 2.0);
    let sc = k.songs_cards();
    c.eq("not in our playlists: a hymn card, then its song on it", sc.iter().map(|v| v["op"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>(), vec!["new", "song"]);
    let key = sc.first().map(|v| v["key"].clone()).unwrap_or(Value::Null);
    c.ok("… with the video database's videos by that name", sc.first().is_some_and(|v| v["matches"].as_array().is_some_and(|m| m.iter().any(|x| x["video"]["id"] == BLESS_VIDEO))));
    c.eq("… the song is «باركي يا نفسي…», from its first slide", sc.get(1).map(|v| (v["key"].clone(), v["song"]["id"].clone(), v["song"]["at"].clone())), Some((key.clone(), json!(BLESS), json!(0))));
    let phone = k.posts("/api/found/song");
    c.ok("… on the phone with its words", phone.last().is_some_and(|b| b["lyric"]["id"] == BLESS && b["how"] == "announced"));
    let log = k.posts("/api/hymn");
    c.ok("… and in the log with its song", log.iter().any(|b| b["song"].as_str().is_some_and(|t| t.starts_with("باركي يا نفسي")) && b["found"].as_u64().unwrap_or(0) >= 1));
    c.eq("… its words do not go up as a verse (a hymn named): a card only", (k.cards.iter().map(|x| x.auto).collect::<Vec<_>>(), k.shows.len()), (vec![Some(false)], 0));
    // PowerPoint (slide 1), the band plays, they sing: Follow the song moves the slides
    let total = song_slides(&SONGS.lyrics.get(BLESS).cloned().unwrap_or_default()).len();
    k.set_screen(k.slide_screen(BLESS, 0, "card"));
    k.band = Some(0.9);
    k.wait(4.0);
    let mut seg = 100.0;
    sing(&mut k, BLESS, 0, total, &mut seg);
    let moves: Vec<(usize, String)> = k.slides.iter().map(|(_, sl, why, _)| (*sl, why.clone())).collect();
    eprintln!("slides moved by themselves: {moves:?} (of {total})");
    c.ok("the slides moved by themselves as it was sung", moves.len() >= total / 2);
    c.ok("… forward, one at a time", moves.windows(2).all(|w| w[1].0 == w[0].0 + 1) && moves.first().is_some_and(|m| m.0 == 1));
    c.ok("… to the end", moves.last().is_some_and(|m| m.0 + 2 >= total));
    c.ok("… while it was up, no song card for its own words", k.song_cards().is_empty());
    c.eq("… and no verse put up over it", k.shows.len(), 0);
    // Follow the song off: words heard do not move it
    let mut o = page(json!({ "songFollow": false }));
    o.set_screen(o.slide_screen(BLESS, 0, "card"));
    o.band = Some(0.9);
    o.wait(4.0);
    let mut seg = 100.0;
    sing(&mut o, BLESS, 0, 4, &mut seg);
    c.eq("songFollow off: the slide stays", o.slides.len(), 0);
    // Hold on: the same
    let mut h = page(json!({ "songFollow": true }));
    h.b.hold(true);
    h.set_screen(h.slide_screen(BLESS, 0, "card"));
    h.band = Some(0.9);
    h.wait(4.0);
    let mut seg = 100.0;
    sing(&mut h, BLESS, 0, 4, &mut seg);
    c.eq("Hold on: the slide stays", h.slides.len(), 0);
    c.done("a hymn announced, then sung");
}

#[test]
fn a_song_heard_with_no_announcement() {
    let mut c = Checks::default();
    let mut k = page(json!({}));
    k.band = Some(0.9);
    k.wait(5.0);
    let mut seg = 10.0;
    sing(&mut k, BLESS, 1, 3, &mut seg); // its first verse, sung with the band
    let mine = |k: &Page| -> Vec<Value> { k.song_cards().into_iter().filter(|v| v["key"] == format!("l:{BLESS}")).collect() };
    let cards = mine(&k);
    c.eq("a song sung with the band: its card first", k.song_cards().first().map(|v| (v["key"].clone(), v["op"].clone())), Some((json!(format!("l:{BLESS}")), json!("new"))));
    c.ok("… heard in its first verse", cards.first().is_some_and(|v| v["song"]["at"].as_i64().unwrap_or(0) >= 1));
    c.ok("… its video found among ours (the video database)", cards.iter().any(|v| v["op"] == "video" && v["video"]["id"].as_str().is_some_and(|id| !id.is_empty())));
    c.ok("… the log", k.posts("/api/card").first().is_some_and(|b| b["source"] == "lyrics" && b["labelEn"].as_str().is_some_and(|t| t.starts_with("Song: "))));
    let phone: Vec<Value> = k.posts("/api/found/song").into_iter().filter(|b| b["key"] == format!("l:{BLESS}")).collect();
    // (every version of it since 23 Dec 2026, not one)
    c.ok("… the phone: PowerPoint, then its videos", phone.len() >= 2 && phone[0]["songs"] == json!([]) && phone[1]["songs"].as_array().is_some_and(|a| a.len() > 1 && a.len() <= 8));
    // another card goes above it (a reference); the song heard again 30 s and more later: its card back at the top
    k.say("افتحوا معايا رسالة رومية الاصحاح الثامن العدد الثامن والعشرين", 1.0);
    let after = k.acts.len();
    k.wait(31.0);
    sing(&mut k, BLESS, 3, 6, &mut seg);
    c.ok("heard again under another card: back at the top", k.acts[after..].iter().any(|a| matches!(a, aca_console::Act::SongCard(v) if v["key"] == format!("l:{BLESS}") && v["op"] == "again")));
    c.ok("… the log says again", k.posts("/api/card").iter().any(|b| b["again"] == true));
    // the rule over the whole service: a song's card comes back only from under another card, at most every 30 s (8 s when it is
    // another song's card that lies on it, since 26 Dec 2026), and a song gets one new card in ten minutes
    let (mut last_key, mut ok, mut news) = (String::new(), true, std::collections::HashMap::<String, usize>::new());
    let mut again_at = std::collections::HashMap::<String, f64>::new();
    for a in &k.acts {
        let (key, op, t) = match a {
            aca_console::Act::Card(_) => ("c".to_string(), String::new(), 0.0),
            aca_console::Act::SongCard(v) | aca_console::Act::SongsCard(v) | aca_console::Act::VideoCard(v) => {
                (v["key"].as_str().unwrap_or("").to_string(), v["op"].as_str().unwrap_or("").to_string(), v["time"].as_f64().unwrap_or(0.0))
            }
            _ => continue,
        };
        if op == "again" {
            let least = if last_key.starts_with("l:") || last_key.starts_with("h:") { 8000.0 } else { 30000.0 };
            ok &= last_key != key && again_at.get(&key).is_none_or(|p| t - p >= least);
            again_at.insert(key.clone(), t);
        }
        if op == "new" {
            *news.entry(key.clone()).or_default() += 1;
        }
        if op == "new" || op == "again" || key == "c" {
            last_key = key;
        }
    }
    c.ok("… back at the top only from under another card, at most every 30 s, or 8 s from under another song's", ok);
    c.ok("… one new card a song", news.values().all(|&n| n == 1));
    c.done("a song heard with no announcement");
}

#[test]
fn slide_patterns() {
    let mut c = Checks::default();
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/patterns.json");
    let k = page(json!({}));
    let Ok(text) = std::fs::read_to_string(&file) else {
        panic!("tests/data/patterns.json: run `node crates/brain/tests/js/patterns.js target/rel/tmp/lyrics.json` first");
    };
    let js: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let got = serde_json::to_value(k.b.patterns()).unwrap_or(Value::Null);
    c.ok("songPatterns over the database's passes: as the JS", same(&got, &js["db"]));
    let mut k = k;
    k.b.church_passes(&js["church"]);
    let got = serde_json::to_value(k.b.patterns()).unwrap_or(Value::Null);
    c.ok("… with a church's own passes (counted twice)", same(&got, &js["both"]));
    c.ok("… the clock has them", k.b.song_clock.patterns.is_some());
    // learnSlide: the operator moves the song on after a slide was sung through: its passes are kept
    let mut l = page(json!({}));
    l.set_screen(l.slide_screen(BLESS, 1, "card"));
    l.band = Some(0.9);
    l.wait(2.0);
    let mut seg = 1.0;
    sing(&mut l, BLESS, 1, 2, &mut seg);
    l.set_screen(l.slide_screen(BLESS, 2, "arrows"));
    let learnt = l.posts("/api/song-passes");
    c.eq("learnSlide: a slide sung through, then the arrows: its passes sent", learnt.iter().map(|b| (b["song"].clone(), b["slide"].clone(), b["passes"].clone())).collect::<Vec<_>>(),
        vec![(json!(BLESS), json!(1), json!(1))]);
    let key = learnt.first().map(|b| b["key"].as_str().unwrap_or("").to_string()).unwrap_or_default();
    c.ok("… and used from the next time it is sung", l.b.patterns().and_then(|p| p.songs.get(&BLESS.to_string())).is_some_and(|p| p.slides.get(&key).is_some_and(|v| v.ends_with(&[1.0, 1.0]))));
    let mut q = page(json!({}));
    q.set_screen(q.slide_screen(BLESS, 1, "card"));
    q.wait(1.0);
    q.set_screen(q.slide_screen(BLESS, 2, "arrows"));
    c.eq("… not when it was up under 4 s and not heard", q.posts("/api/song-passes").len(), 0);
    c.done("slide patterns");
}

/// the same JSON, numbers compared as the doubles they are, keys in any order
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

// ---- the user's notes after the 19 Dec 2026 service
/// a hymn's card for these sentences (each 3 s after the one before): the song it is, and its videos' titles
fn announced(texts: &[&str]) -> (String, Vec<String>) {
    let mut k = page(json!({}));
    texts.iter().for_each(|t| {
        k.say(t, 3.0);
    });
    let cards = k.songs_cards();
    let song = cards.iter().find(|v| v["op"] == "song").map(|v| v["song"]["title"].as_str().unwrap_or("").to_string()).unwrap_or_default();
    let videos = cards.iter().find(|v| v["op"] == "new").map(|v| v["matches"].as_array().into_iter().flatten().map(|m| m["video"]["title"].as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
    (song, videos)
}
/// the number after «طبقة» in each title, None where it has none
fn keys(titles: &[String]) -> Vec<Option<u32>> {
    titles.iter().map(|t| t.split("طبقة").nth(1).and_then(|r| r.trim_start().chars().next()).and_then(|c| c.to_digit(10))).collect()
}

/// "Did not recognize the song تمر السنين": «الترنيمة اللي جاية بتقول له تمر السنين …» had its name four words after «الترنيمة»
#[test]
fn a_hymn_is_named_after_the_verb_that_says_it() {
    let mut c = Checks::default();
    for texts in [
        vec!["الترنيمة اللي جاية بتقول له تمر السنين تفضل آمين إله الأمانة عظيم."],
        vec!["الترنيمة اللي جاية بتقول له.", "تمر السنين وتفضل أمين."],
        vec!["الترنيمة اللي جاية النهارده هي تمر السنين"],
        vec!["عندنا ترنيمة جديدة النهارده بتقول تمر السنين وتفضل أمين"],
        vec!["ترنيمة تمر السنين"],
    ] {
        let (song, videos) = announced(&texts);
        c.eq(&texts.join(" | "), (song.as_str(), videos.len() >= 5), ("تمر السنين", true));
    }
    // … and further on in a longer sentence
    c.eq("eight words on", announced(&["فيه ترنيمة قديمة كده كنا بنقولها زمان بتقول شلت عينيا من على الناس"]).0, "شلت عنيا من علي الناس".to_string());
    // talk with a word for a hymn in it is no hymn's name still
    c.eq("talk", announced(&["بعد الترنيمة اللي جاية هنقف كلنا ونصلي"]).0, String::new());
    c.done("a hymn is named after the verb that says it");
}

/// "I want to see more than 1 video and all found videos with the word طبقة or طبقه"
#[test]
fn every_version_of_a_songs_video() {
    let mut c = Checks::default();
    // a hymn's card: those in each key first, in their order, then the others, eight at most
    let (_, v) = announced(&["ترنيمة شعبك يعلن بيك إيمانه"]);
    c.eq("a hymn's card: keys 1, 2, 3, then the others", (keys(&v)[..3].to_vec(), v.len() > 3 && v.len() <= 8), (vec![Some(1), Some(2), Some(3)], true));
    // a song heard with no announcement: the same on its card, and the phone has them too
    let mut k = page(json!({}));
    k.say("شعبك يعلن بيك إيمانه يتمسك بوعودك", 3.0);
    let songs = |k: &Page| -> Vec<Value> { k.song_cards().into_iter().filter(|v| v["op"] == "video").collect() };
    let card = songs(&k).last().cloned().unwrap_or(Value::Null);
    let titles: Vec<String> = card["videos"].as_array().into_iter().flatten().map(|v| v["title"].as_str().unwrap_or("").to_string()).collect();
    c.eq("a song's card: every key, then the others", (keys(&titles).iter().take(3).copied().collect::<Vec<_>>(), titles.len() > 3), (vec![Some(1), Some(2), Some(3)], true));
    c.eq("… the one its Play means is the first", card["video"]["id"].clone(), card["videos"][0]["id"].clone());
    c.eq("… and the phone has them", k.posts("/api/found/song").last().map(|b| b["songs"].as_array().map_or(0, Vec::len)), Some(titles.len()));
    // ours come before them
    let mut k = page(json!({}));
    k.b.playlists(&[Vid { id: "ours1".into(), title: "شعبك يعلن بيك إيمانه - كنيستنا".into(), playlist: "Our hymns".into(), ..Vid::default() }]);
    k.say("يتمسك بوعودك شعبك يعلن بيك إيمانه", 3.0);
    k.say("شعبك يعلن بيك إيمانه يتمسك بوعودك", 3.0);
    let first = songs(&k).last().map(|v| v["videos"][0]["id"].clone());
    c.eq("ours first", first, Some(json!("ours1")));
    c.done("every version of a song's video");
}

/// "Allow it to find both a song card and the verse card and to show the verse if it was close enough"
#[test]
fn a_verse_and_a_song_from_the_same_words() {
    let mut c = Checks::default();
    let said = "ويوحنا يقول والكلمة صار جسدا وحل بيننا ورأينا مجده مجدا كما لوحيد من الآب";
    let quotes = json!({ "autoShowQuotes": true });
    let mut k = page(quotes.clone());
    k.say(said, 3.0);
    let at = |k: &Page, f: fn(&aca_console::Act) -> bool| k.acts.iter().rposition(f);
    let (verse, song) = (at(&k, |a| matches!(a, aca_console::Act::Card(_))), at(&k, |a| matches!(a, aca_console::Act::SongCard(v) if v["op"] == "new")));
    c.eq("both cards, the verse's on top (made last)", (verse.is_some(), song.is_some(), verse > song), (true, true, true));
    c.eq("… and the verse is up", k.last_label(), Some("John 1:14".to_string()));
    // the band plays and the line before was a song's: they are singing, so the verse has its card and stays down
    let mut k = page(quotes);
    k.band = Some(0.9);
    k.wait(5.0);
    k.say("لنا به قدوم في كل حين", 1.0);
    let mut seg = 5.0;
    sing(&mut k, BLESS, 1, 2, &mut seg);
    let n = k.shows.len();
    k.say(said, 3.0);
    c.eq("sung: the verse's card, and nothing goes up", (k.cards.last().map(|x| (x.label_en.clone(), x.held.clone())), k.shows.len() - n), (Some(("John 1:14".to_string(), Some("it is being sung".to_string()))), 0));
    c.done("a verse and a song from the same words");
}

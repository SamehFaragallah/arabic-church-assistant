//! The song database's words: data\lyrics.json made from Tasbe7na's SQLite file the same as engine\lyrics_import.py made
//! it (run here with the old app's own Python on the same files, byte for byte), the routes, the song passes.
mod common;
use aca_host::{Body, Module};
use aca_media::Lyrics;
use aca_media::lyrics::import;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const OLD: &str = r"C:\Users\sameh\Downloads\Arabic Church Tool 3";

/// What the old lyrics_import.py writes for `src` (None when the old app's Python is not on this PC), or its error.
fn python_import(src: &Path, out: &Path) -> Option<Result<String, String>> {
    let py = Path::new(OLD).join(r"engine\python\python.exe");
    if !py.exists() {
        eprintln!("(the old app's Python is not here: the comparison is left out)");
        return None;
    }
    let r = Command::new(py)
        .args(["-I".as_ref(), Path::new(OLD).join(r"engine\lyrics_import.py").as_os_str(), src.as_os_str(), out.as_os_str()])
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .output()
        .ok()?;
    Some(if r.status.success() {
        Ok(std::fs::read_to_string(out).unwrap())
    } else {
        Err(String::from_utf8_lossy(&r.stderr).trim().lines().last().unwrap_or("").to_string())
    })
}
fn no_time(s: &str) -> String {
    regex::Regex::new(r#""imported":[0-9]+"#).unwrap().replace(s, "\"imported\":0").into_owned()
}

#[test]
fn the_real_song_database_as_the_old_python_made_it() {
    let dir = scratch("lyrics-real");
    let src = real_data().join("songs.db");
    let r = import(&src, &dir.join("lyrics.json")).expect("songs.db read");
    assert!(r.count > 11000 && r.patterns > 100, "{r:?}");
    let ours = std::fs::read_to_string(dir.join("lyrics.json")).unwrap();
    let j: Value = serde_json::from_str(&ours).unwrap();
    assert_eq!((j["format"].as_i64(), j["source"].as_str(), j["count"].as_u64()), (Some(4), Some("songs.db"), Some(r.count as u64)));
    let Some(py) = python_import(&src, &dir.join("py.json")) else { return };
    let py = py.expect("the old script read it");
    assert!(no_time(&ours) == no_time(&py), "lyrics.json differs from lyrics_import.py's ({} and {} bytes)", ours.len(), py.len());
}

/// A small database with what the real one may not have: an unknown author, two authors, lines sung more than once,
/// a song in English, a song with no words, kinds out of range, odd spaces, empty lines, passes.
fn made_db(path: &Path) {
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "create table songs (id integer primary key, item_id integer, title text, language integer);
         create table verses (id integer primary key, item_id integer, type integer);
         create table slides (id integer primary key, verse integer);
         create table segments (id integer primary key, slide integer, content text);
         create table authors (id integer primary key, ar_name text);
         create table song_authors (song integer, author integer);
         create table repetitions (end_segment integer, repetitions integer);
         create table languages (id integer primary key, en_name text);
         create table aca_slide_passes (slide integer, passes text);
         insert into languages values (1, 'Arabic'), (2, 'English');
         insert into songs values (1, 10, '  ترنيمة   أولى ', 1), (2, 20, 'Second', 2), (3, 30, 'بلا كلمات', 1), (4, 40, 'رابعة', 1);
         insert into verses values (100, 10, 1), (101, 10, 7), (102, 20, 0), (103, 40, null), (104, 10, 0);
         insert into slides values (1000, 100), (1001, 100), (1002, 101), (1003, 102), (1004, 103), (1005, 104);
         insert into segments values (1, 1000, 'سطر   أول'), (2, 1000, 'سطر ثان'), (3, 1001, null), (4, 1001, '  '), (5, 1002, 'a' || char(28) || 'b'),
           (6, 1003, 'English line'), (7, 1004, 'سطر'), (8, 1005, 'آخر'), (9, 1001, 'بعد');
         insert into authors values (1, 'مجهول'), (2, 'فلان'), (3, 'علان');
         insert into song_authors values (1, 1), (1, 2), (1, 3), (4, 3);
         insert into repetitions values (2, 2), (2, 3), (8, 1);
         insert into aca_slide_passes values (1000, '2,2,1'), (1005, ' 3 ,x, 1'), (1004, '');",
    )
    .unwrap();
}

#[test]
fn a_made_database_and_the_routes() {
    let host = TestHost::new("lyrics");
    let l = Lyrics::with(host.clone(), Duration::from_millis(20), Duration::from_millis(10));
    assert_eq!(l.status(), json!({ "have": false, "info": null, "importing": false, "error": null }));
    let (code, v) = answer(l.handle(&req("GET", "/api/lyrics", Value::Null)));
    assert_eq!((code, v["error"].as_str()), (404, Some("No song database has been added yet.")));

    let dir = scratch("lyrics-made");
    let made = dir.join("made.sqlite");
    made_db(&made);
    let mut rq = req("POST", "/api/lyrics/import", Value::Null);
    rq.body = std::fs::read(&made).unwrap();
    rq.headers.push(("x-file-name".into(), "C%3A%5Cmy%20songs.sqlite".into()));
    let (code, info) = answer(l.handle(&rq));
    assert_eq!(code, 200, "{info}");
    assert_eq!((info["count"].as_u64(), info["source"].as_str(), info["v"].as_i64()), (Some(2), Some("my songs.sqlite"), Some(4)));
    let keys: Vec<&String> = info.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["count", "source", "imported", "sig", "v"]);
    let ours: Value = serde_json::from_str(&std::fs::read_to_string(host.data.join("lyrics.json")).unwrap()).unwrap();
    assert_eq!(ours["songs"][0], json!([1, "ترنيمة أولى", "فلان", [[1, [["سطر أول", "سطر ثان ×3"], ["بعد"]]], [null, [["a b"]]], [0, [["آخر"]]]]]));
    assert_eq!(ours["passes"], json!({ "1": [[0, [2, 2, 1]], [3, [3, 1]]] }));
    if let Some(py) = python_import(&made, &dir.join("py.json")) {
        let ours = std::fs::read_to_string(dir.join("ours.json")).unwrap_or_else(|_| {
            import(&made, &dir.join("ours.json")).unwrap();
            std::fs::read_to_string(dir.join("ours.json")).unwrap()
        });
        assert_eq!(no_time(&ours), no_time(&py.unwrap()), "the made database as lyrics_import.py reads it");
    }
    let ev = host.events_named("lyrics");
    assert_eq!(ev[0], json!({ "importing": true }));
    assert_eq!(ev[1], info);
    assert!(host.log_text().contains("[app] Song database added: my songs.sqlite, 2 songs"));
    let st = l.status();
    assert_eq!((st["have"].as_bool(), &st["info"], st["importing"].as_bool()), (Some(true), &info, Some(false)));
    match l.handle(&req("GET", "/api/lyrics", Value::Null)).unwrap().body {
        Body::File(p) => assert_eq!(p, host.data.join("lyrics.json")),
        _ => panic!("lyrics.json is sent as a file"),
    }
    // made from this very file already: not again at the start
    l.ensure();
    assert_eq!(host.events_named("lyrics").len(), 2);

    // a file that is not a song database: refused with the old script's own words
    let junk = dir.join("junk.sqlite");
    std::fs::write(&junk, "hello, not a database".repeat(100)).unwrap();
    let mut rq = req("POST", "/api/lyrics/import", Value::Null);
    rq.body = std::fs::read(&junk).unwrap();
    let (code, v) = answer(l.handle(&rq));
    let why = v["error"].as_str().unwrap().to_string();
    assert_eq!((code, why.as_str()), (400, "That file could not be read as a song database: file is not a database"));
    if let Some(py) = python_import(&junk, &dir.join("junk.json")) {
        assert_eq!(py.unwrap_err(), why, "the same words as lyrics_import.py");
    }
    assert_eq!(host.events_named("lyrics").last().unwrap(), &json!({ "failed": why }));
    assert_eq!(l.status()["error"], json!(why));
    let empty = dir.join("empty.sqlite");
    rusqlite::Connection::open(&empty).unwrap().execute_batch("create table songs (id integer); create table verses (id integer);").unwrap();
    assert_eq!(import(&empty, &dir.join("e.json")).unwrap_err(), "This is not a Tasbe7na song database: it has no songs, verses, slides and segments.");
}

#[test]
fn the_bundled_database_is_made_ready_at_the_start() {
    let host = TestHost::new("lyrics-start");
    let made = host.root.join("data").join("songs.db");
    made_db(&made);
    let l = Lyrics::with(host.clone(), Duration::from_millis(20), Duration::from_millis(10));
    l.start();
    assert!(wait_for(10, || l.status()["info"]["count"] == 2), "{}", l.status());
    assert_eq!(l.info()["source"], "songs.db");
    assert_eq!(l.info()["sig"].as_str().map(str::to_string), aca_media::lyrics::file_sig(&made));
}

#[test]
fn song_passes_learnt_and_kept() {
    let host = TestHost::new("passes");
    let l = Lyrics::with(host.clone(), Duration::from_millis(20), Duration::from_secs(60));
    assert_eq!(l.song_passes(), json!({ "songs": {} }));
    for (song, passes, key) in [(json!(10), 2, "k"), (json!("9"), 1, "x"), (json!(10), 3, "k")] {
        let (code, v) = answer(l.handle(&req("POST", "/api/song-passes", json!({ "song": song, "passes": passes, "key": key, "title": "Song", "slide": 1, "words": 7 }))));
        assert_eq!((code, v), (200, json!({ "ok": true })));
    }
    for bad in [json!({ "song": 1, "passes": 7, "key": "k" }), json!({ "song": 1.5, "passes": 2, "key": "k" }), json!({ "song": "x", "passes": 2, "key": "k" }),
        json!({ "song": 1, "passes": 2, "key": "__proto__" }), json!({ "song": 1, "passes": 2 })] {
        let (code, v) = answer(l.handle(&req("POST", "/api/song-passes", bad)));
        assert_eq!((code, v["error"].as_str()), (400, Some("Not a slide.")));
    }
    let (_, p) = answer(l.handle(&req("GET", "/api/song-passes", Value::Null)));
    let ids: Vec<&String> = p["songs"].as_object().unwrap().keys().collect();
    assert_eq!(ids, ["9", "10"], "ids in the order JS gives them");
    assert_eq!(p["songs"]["10"], json!({ "title": "Song", "slides": { "k": [2, 3] } }));
    assert!(host.log_text().contains("[song] learnt: Song, slide 2 sung 3 times in a row (7 words heard)"), "{}", host.log_text());
    let file: PathBuf = host.data.join("slide-passes.json");
    assert!(wait_for(5, || std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|j| j["songs"] == p["songs"])));
    for _ in 0..25 {
        l.learn(&json!({ "song": 9, "passes": 4, "key": "x" })).unwrap();
    }
    assert_eq!(l.song_passes()["songs"]["9"]["slides"]["x"].as_array().unwrap().len(), 20, "the last 20 times");
    let n = |v: &Value| v["songs"]["9"]["slides"]["x"].as_array().map_or(0, Vec::len);
    assert!(wait_for(5, || std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|j| n(&j) == 20)));
    let again = Lyrics::with(host.clone(), Duration::from_millis(20), Duration::from_secs(60));
    assert_eq!(n(&again.song_passes()), 20, "read back after a restart");
}

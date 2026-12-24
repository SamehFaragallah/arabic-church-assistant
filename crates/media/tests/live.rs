//! Live checks against the real services the media parts use: YouTube (a playlist of the video database read with one
//! "load more", its feed, a video's title, a channel's page, two searches, a thumbnail), the ESV and API.Bible with the keys
//! that come with the app (John 3:16-18, John 3 of the NKJV, the warm-up request, the list of Bibles, the FUMS report of the
//! verse) and Google Fonts (the display's default font). Ignored, and they do nothing without ACA_LIVE=1, so ordinary test
//! runs never touch the network; each asks a handful of requests.
//!
//! YouTube, the ESV, API.Bible and FUMS are reached through a relay on 127.0.0.1 that sends each request on to the real
//! service as it came (the same address, headers and body, through this crate's own `http`) and keeps the answer. The old
//! server.js's own functions are then run on exactly those answers (tests/js/live_old.js, node; nothing of the old app is
//! started) and their results compared with the Rust code's.
//!
//! Run (Git Bash, in the workspace folder; the Bible keys are read from the old app's bible-keys.json, never printed):
//!   K="C:/Users/sameh/Downloads/Arabic Church Tool 3/bible-keys.json"
//!   key() { node -e 'process.stdout.write(String(JSON.parse(require("fs").readFileSync(process.argv[1],"utf8").replace(/^\uFEFF/,""))[process.argv[2]]||""))' "$K" "$1"; }
//!   ACA_LIVE=1 ACA_ESV_KEY="$(key esvKey)" ACA_APIBIBLE_KEY="$(key apiBibleKey)" tools/low.sh cargo test --profile fast \
//!     -p aca-media --target-dir target/rel --test live -- --ignored --nocapture --test-threads 1
//! (one service: add its test's name, live_youtube, live_english or live_fonts, after `--test live`)
mod common;
use aca_host::{Body, Module};
use aca_media::english::EnglishConfig;
use aca_media::{English, Fonts, VideoDb, YouTube, http};
use common::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn live() -> bool {
    std::env::var("ACA_LIVE").as_deref() == Ok("1")
}

/// A request the relay sent on, and what came back.
struct Kept {
    method: String,
    url: String,
    status: u16,
    body: Vec<u8>,
    sent: Vec<u8>,
    /// kept only for the record (the old code is not run on it: the warm-up, FUMS)
    skip: bool,
}
type Log = Arc<Mutex<Vec<Kept>>>;

/// A relay on 127.0.0.1 to `real`: each request goes on as it came (its own headers, not the connection's), the answer
/// comes back and is kept. A request that cannot be made is answered by dropping the connection (a failed fetch).
fn relay(real: &'static str, log: Log) -> StandIn {
    stand_in(move |a| {
        let url = format!("{real}{}", a.target);
        let headers: Vec<(&str, &str)> = a
            .headers
            .iter()
            .filter(|(k, _)| {
                !matches!(k.to_ascii_lowercase().as_str(), "host" | "content-length" | "connection" | "accept-encoding" | "transfer-encoding")
            })
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let res = if a.method == "POST" { http::post(&url, 30_000, &headers, &a.body) } else { http::get(&url, 30_000, &headers) };
        match res {
            Ok(r) => {
                let k = Kept { method: a.method.clone(), url, status: r.status, body: r.body.clone(), sent: a.body.clone(), skip: false };
                log.lock().unwrap().push(k);
                (r.status, "application/octet-stream", r.body)
            }
            Err(e) => {
                println!("relay: {} {}: {e}", a.method, url.split('?').next().unwrap_or(""));
                (0, "", Vec::new())
            }
        }
    })
}

/// The old code run on the kept answers: they and the jobs written to `dir`, tests/js/live_old.js run on them.
fn old_code(dir: &Path, log: &Log, jobs: &[Value]) -> Value {
    std::fs::create_dir_all(dir.join("answers")).unwrap();
    let mut answers = Vec::new();
    for (i, k) in log.lock().unwrap().iter().enumerate() {
        let file = format!("answers/{i}.bin");
        std::fs::write(dir.join(&file), &k.body).unwrap();
        answers.push(json!({ "method": k.method, "url": k.url, "status": k.status, "file": file, "skip": k.skip }));
    }
    std::fs::write(dir.join("answers.json"), serde_json::to_vec(&answers).unwrap()).unwrap();
    std::fs::write(dir.join("jobs.json"), serde_json::to_vec(jobs).unwrap()).unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("js").join("live_old.js");
    let out = std::process::Command::new("node").arg(&script).arg(dir).output().expect("node (the old code runs in it)");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).expect("the old code's results")
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 400 { s.chars().take(400).collect::<String>() + "…" } else { s }
}

/// Each job's result from the Rust code against the old code's (the differences printed); how many differ.
fn compare(jobs: &[Value], mine: &[Value], old: &Value) -> usize {
    let theirs = old["results"].as_array().cloned().unwrap_or_default();
    let mut differ = 0;
    for (i, j) in jobs.iter().enumerate() {
        let (a, b) = (&mine[i], theirs.get(i).unwrap_or(&Value::Null));
        if a == b {
            continue;
        }
        differ += 1;
        println!("DIFFERS {j}");
        if let (Some(x), Some(y)) = (a["videos"].as_array(), b["videos"].as_array()) {
            let at = x.iter().zip(y).position(|(p, q)| p != q).unwrap_or(x.len().min(y.len()));
            println!("  videos: {} against {}; first difference at {at}: {:?} / {:?}", x.len(), y.len(), x.get(at), y.get(at));
        }
        println!("  rust: {}\n  old:  {}", short(a), short(b));
    }
    for k in ["missing", "unused"] {
        if old[k].as_array().is_some_and(|x| !x.is_empty()) {
            differ += 1;
            println!("DIFFERS: asked by one only ({k}): {}", old[k]);
        }
    }
    differ
}

fn err(e: &str) -> Value {
    json!({ "error": e })
}

/// «موسيقى ترانيم تراثية وقديمة | توزيع بولس باسيلى», 340 videos in data\songs.json
const LIST: &str = "PLU6ETb4LbcJggGUikmz1mqVZeQsAOcGJs";
/// Taraoke.j, one of the lists every video database is given
const CHANNEL: &str = "https://www.youtube.com/@Taraoke-o3x";
const CHANNEL_UPLOADS: &str = "UUXkl4RXkNmBoPmU9m49eQxg";

#[test]
#[ignore]
fn live_youtube() {
    if !live() {
        println!("ACA_LIVE=1 is not set: nothing asked of YouTube");
        return;
    }
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let r = relay("https://www.youtube.com", log.clone());
    let y = YouTube { base: r.base.clone(), ..YouTube::default() };
    let (mut jobs, mut mine) = (Vec::new(), Vec::new());

    // a playlist of the video database: its page and one "load more"
    let pl = y.fetch_playlist(LIST, 1);
    jobs.push(json!({ "kind": "playlist", "id": LIST, "maxPages": 1 }));
    mine.push(match &pl {
        Ok(p) => json!({ "id": p.id, "title": p.title, "videos": p.videos.iter().map(|v| v.to_json()).collect::<Vec<_>>(), "partial": p.partial }),
        Err(e) => err(e),
    });
    let pl = pl.expect("the playlist read");
    let firsts: Vec<_> = pl.videos.iter().take(3).map(|v| (v.id.as_str(), v.title.as_str(), v.duration.as_str())).collect();
    println!("playlist: {} videos, partial {}, «{}»; the first: {firsts:?}", pl.videos.len(), pl.partial, pl.title);
    let db: Value = serde_json::from_str(std::fs::read_to_string(real_data().join("songs.json")).unwrap().trim_start_matches('\u{FEFF}')).unwrap();
    let known: Vec<String> = db["sources"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["id"] == LIST)
        .flat_map(|s| s["videos"].as_array().cloned().unwrap_or_default())
        .filter_map(|v| v[0].as_str().map(String::from))
        .collect();
    let same = pl.videos.iter().filter(|v| known.contains(&v.id)).count();
    println!("  {same} of them in data\\songs.json's copy of the list ({} there)", known.len());

    // its feed (new videos are looked for every 3 hours), in a video database holding only this list
    let host = TestHost::new("live-youtube");
    let one = json!({ "given": [], "sources": [{ "id": LIST, "kind": "playlist", "url": format!("https://www.youtube.com/playlist?list={LIST}"),
        "title": "T", "videos": [] }] });
    std::fs::write(host.data.join("songs.json"), one.to_string()).unwrap();
    let mut vdb = VideoDb::new(host.clone());
    vdb.youtube.base = r.base.clone();
    let added = vdb.check_new();
    let fresh: Vec<Value> = vdb.videos().into_iter().map(|(id, t, _)| json!([id, t])).collect();
    jobs.push(json!({ "kind": "checkNew", "id": LIST, "title": "T" }));
    mine.push(json!({ "added": added, "videos": fresh.clone() }));
    println!("feed: {added} videos, the first {:?}", fresh.first());

    // a video's title (oEmbed): the list's first
    let first = pl.videos[0].clone();
    let t = y.fetch_video_title(&first.id);
    jobs.push(json!({ "kind": "title", "id": first.id }));
    mine.push(match &t {
        Ok(v) => v.to_json(),
        Err(e) => err(e),
    });
    println!("oEmbed: {:?}", t.as_ref().map(|v| v.title.as_str()));

    // a channel's page: its uploads list and its name
    let ch = y.channel_uploads(CHANNEL);
    jobs.push(json!({ "kind": "channel", "link": CHANNEL }));
    mine.push(match &ch {
        Ok((l, t)) => json!({ "listId": l, "title": t }),
        Err(e) => err(e),
    });
    println!("channel: {ch:?}");

    // searches: a hymn's name, and the words misheard on 29 Nov that YouTube then corrected
    let mut found = Vec::new();
    for q in ["تكفيني نعمتك", "حبيبي سباني بحبك سباني"] {
        let s = y.search(q);
        jobs.push(json!({ "kind": "search", "q": q }));
        mine.push(match &s {
            Ok(s) => s.to_json(),
            Err(e) => err(e),
        });
        match &s {
            Ok(s) => {
                let top: Vec<_> = s.videos.iter().take(3).map(|v| (v.title.as_str(), v.channel.as_str(), v.duration.as_str(), v.lyrics)).collect();
                let lyrics = s.videos.iter().filter(|v| v.lyrics).count();
                println!("search «{q}»: {} videos ({lyrics} words and music), corrected {:?}; the first: {top:?}", s.videos.len(), s.corrected);
            }
            Err(e) => println!("search «{q}»: {e}"),
        }
        found.push(s);
    }

    // a thumbnail, as the console's Videos tab gets it (crates/shell's desk.rs: i.ytimg.com/vi/<id>/mqdefault.jpg)
    let th = http::get(&format!("https://i.ytimg.com/vi/{}/mqdefault.jpg", first.id), 15_000, &[]).expect("the thumbnail");
    println!("thumbnail: HTTP {}, {} bytes", th.status, th.body.len());
    println!("{} requests to YouTube through the relay, and the thumbnail", log.lock().unwrap().len());

    // the old code on the same answers, and the "load more" requests' bodies
    let old = old_code(&scratch("live-youtube-old"), &log, &jobs);
    let rust_sent: Vec<Value> =
        log.lock().unwrap().iter().filter(|k| k.method == "POST").map(|k| serde_json::from_slice(&k.sent).unwrap_or(Value::Null)).collect();
    let js_sent: Vec<Value> = old["sent"].as_array().cloned().unwrap_or_default().iter().map(|s| s["body"].clone()).collect();
    if rust_sent != js_sent {
        println!("DIFFERS: the \"load more\" requests:\n  rust: {}\n  old:  {}", short(&json!(rust_sent)), short(&json!(js_sent)));
    }
    let differ = compare(&jobs, &mine, &old) + usize::from(rust_sent != js_sent);
    println!("against the old code on the same answers: {} calls, {} \"load more\" bodies, {differ} differ", jobs.len(), rust_sent.len());

    assert_eq!(differ, 0, "the old code read the same answers differently");
    assert!(!pl.partial && pl.videos.len() > 100 && !rust_sent.is_empty(), "the page and a \"load more\"");
    assert!(same * 10 >= pl.videos.len() * 8, "the same list as the database's copy");
    assert!((1..=15).contains(&added), "the feed's newest videos");
    assert!(t.is_ok_and(|v| !v.title.is_empty() && v.title != first.id));
    assert_eq!(ch.as_ref().map(|c| c.0.as_str()), Ok(CHANNEL_UPLOADS));
    assert!(found[0].as_ref().is_ok_and(|s| s.videos.len() >= 5), "a hymn's name finds videos");
    assert!(found[1].as_ref().is_ok_and(|s| !s.videos.is_empty() || s.corrected.is_some()), "the misheard words find something");
    assert!(th.status == 200 && th.body.starts_with(&[0xFF, 0xD8, 0xFF]) && th.body.len() > 1000, "a JPEG");
}

/// The NKJV: the app's default English (settings.rs)
const NKJV: &str = "63097d2a0a2f7db3-01";

#[test]
#[ignore]
fn live_english() {
    if !live() {
        println!("ACA_LIVE=1 is not set: nothing asked of the ESV or API.Bible");
        return;
    }
    let key = |k: &str| std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    let (Some(esv), Some(ab)) = (key("ACA_ESV_KEY"), key("ACA_APIBIBLE_KEY")) else {
        panic!("ACA_ESV_KEY and ACA_APIBIBLE_KEY: the keys that come with the app (the command is at the top of this file)");
    };
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let (r_esv, r_ab, r_fums) =
        (relay("https://api.esv.org", log.clone()), relay("https://rest.api.bible", log.clone()), relay("https://fums.api.bible", log.clone()));
    let host = TestHost::new("live-english");
    host.set_secret("esvKey", &esv);
    host.set_secret("apiBibleKey", &ab);
    let cfg = EnglishConfig { esv: r_esv.base.clone(), apibible: r_ab.base.clone(), fums: r_fums.base.clone(), ..EnglishConfig::default() };
    let en = English::with(host.clone(), cfg);
    let (mut jobs, mut mine) = (Vec::new(), Vec::new());

    // the ESV: John 3:16-18
    host.set("englishVersion", json!("esv"));
    let e = en.online(43, 3, 16, 18);
    jobs.push(json!({ "kind": "esv", "b": 43, "c": 3, "v1": 16, "v2": 18 }));
    mine.push(e.clone().unwrap_or_else(|x| err(&x)));
    println!("ESV John 3:16-18: {}", short(&e.clone().unwrap_or_else(|x| err(&x))));

    // API.Bible: the NKJV, John 3:16 from its chapter
    host.set("englishVersion", json!("apibible"));
    host.set("apiBibleId", json!(NKJV));
    host.set("apiBibleAbbr", json!("NKJV"));
    let a = en.online(43, 3, 16, 16);
    jobs.push(json!({ "kind": "apibible", "id": NKJV, "abbr": "NKJV", "b": 43, "c": 3, "v1": 16, "v2": 16 }));
    mine.push(a.clone().unwrap_or_else(|x| err(&x)));
    println!("API.Bible NKJV John 3:16: {}", short(&a.clone().unwrap_or_else(|x| err(&x))));
    println!("  John 3 kept: {}", en.has_chapter(&format!("{NKJV}:43.3")));

    // the list of English Bibles (the four on this PC, the ESV, and what the key gives)
    let mut l = en.english_list(true);
    if let Some(o) = l.as_object_mut() {
        o.remove("apiBibleCheckedAt");
    }
    jobs.push(json!({ "kind": "list", "version": "apibible", "id": NKJV }));
    mine.push(l.clone());
    let items = l["items"].as_array().cloned().unwrap_or_default();
    let abbrs: Vec<&str> = items.iter().filter_map(|i| i["abbr"].as_str()).take(16).collect();
    println!("the list: {} items, error {:?}; first: {abbrs:?}", items.len(), l["apiBibleError"]);

    // the request made at the start (the translation's details), and the verse's FUMS report as it goes on the screen
    let n0 = log.lock().unwrap().len();
    en.warm();
    let token = a.as_ref().ok().and_then(|v| v["fumsToken"].as_str()).unwrap_or("").to_string();
    en.fums_report(&token);
    let both = || {
        let l = log.lock().unwrap();
        l.iter().any(|k| k.url.contains("/f3?")) && l.iter().any(|k| k.url.ends_with(&format!("/v1/bibles/{NKJV}")))
    };
    let asked = wait_for(20, both);
    let mut fums = None;
    let mut warm = None;
    for k in log.lock().unwrap().iter_mut().skip(n0) {
        k.skip = true;
        if k.url.contains("/f3?") {
            fums = Some((k.status, k.url.clone(), k.body.len()));
        } else {
            warm = Some(k.status);
        }
    }
    println!("warm-up: {warm:?}; FUMS: {:?}", fums.as_ref().map(|f| (f.0, f.2)));
    let device = std::fs::read_to_string(host.data.join("fums-device.txt")).unwrap_or_default().trim().to_string();
    let fums_ok = fums.as_ref().is_some_and(|(status, url, _)| {
        let q = url.split_once('?').map_or("", |x| x.1);
        let p: Vec<(&str, &str)> = q.split('&').filter_map(|kv| kv.split_once('=')).collect();
        println!("  FUMS asked with t (the chapter's token: {}), dId (this PC: {}), sId (this run: {})",
            p.iter().any(|(k, v)| *k == "t" && decode(v) == token), p.iter().any(|(k, v)| *k == "dId" && *v == device),
            p.iter().any(|(k, v)| *k == "sId" && v.len() == 36));
        (200..300).contains(status)
            && p.iter().map(|x| x.0).collect::<Vec<_>>() == ["t", "dId", "sId"]
            && p.iter().any(|(k, v)| *k == "t" && decode(v) == token)
            && p.iter().any(|(k, v)| *k == "dId" && *v == device)
    });

    let old = old_code(&scratch("live-english-old"), &log, &jobs);
    let differ = compare(&jobs, &mine, &old);
    println!("against the old code on the same answers: {} calls, {differ} differ", jobs.len());

    assert_eq!(differ, 0, "the old code read the same answers differently");
    let e = e.expect("the ESV");
    assert_eq!(e["verses"].as_array().map(|v| v.iter().map(|x| x["n"].as_i64().unwrap_or(0)).collect::<Vec<_>>()), Some(vec![16, 17, 18]));
    assert!(e["verses"][0]["text"].as_str().is_some_and(|t| t.contains("For God so loved the world")));
    let a = a.expect("API.Bible");
    assert_eq!(a["version"], "NKJV");
    assert!(a["verses"][0]["text"].as_str().is_some_and(|t| t.contains("only begotten Son")), "{a}");
    assert!(!token.is_empty(), "a token for FUMS");
    assert!(l["apiBibleError"] == "" && items.iter().any(|i| i["id"] == NKJV) && items.len() > 10, "the list");
    assert!(asked && warm.is_some_and(|s| s == 200), "the warm-up request answered");
    assert!(fums_ok, "FUMS took the report");
}

#[test]
#[ignore]
fn live_fonts() {
    if !live() {
        println!("ACA_LIVE=1 is not set: nothing asked of Google Fonts");
        return;
    }
    let host = TestHost::new("live-fonts");
    let f = Fonts::new(host.clone());
    let t0 = Instant::now();
    assert!(f.cache_font("naskh"), "the display's default font downloaded");
    let dir = host.data.join("fonts");
    let css = std::fs::read_to_string(dir.join("naskh.css")).unwrap();
    let urls: Vec<&str> = css.split("url(").skip(1).filter_map(|s| s.split(')').next()).collect();
    assert!(!urls.is_empty() && urls.iter().all(|u| u.starts_with("/fonts/files/")) && !css.contains("gstatic"), "{css}");
    let mut names: Vec<&str> = urls.iter().map(|u| &u["/fonts/files/".len()..]).collect();
    names.sort();
    names.dedup();
    let mut total = 0;
    for n in &names {
        let b = std::fs::read(dir.join("files").join(n)).unwrap();
        // WOFF2: "wOF2", the font's kind, the file's own length (big-endian), its number of tables
        assert!(b.len() > 48 && &b[..4] == b"wOF2", "{n}");
        let len = u32::from_be_bytes([b[8], b[9], b[10], b[11]]) as usize;
        let tables = u16::from_be_bytes([b[12], b[13]]);
        assert!(len == b.len() && tables > 0, "{n}: {len} {tables}");
        total += b.len();
    }
    let faces = css.matches("@font-face").count();
    println!("naskh: {faces} @font-face, {} files, {} KB, {:.1} s", names.len(), total / 1024, t0.elapsed().as_secs_f64());
    assert!(css.contains("font-family: 'Noto Naskh Arabic'") && css.contains("U+0600"), "the family, with the Arabic letters");
    // the routes the web display asks
    let r = f.handle(&req("GET", "/fonts/naskh.css", Value::Null)).unwrap();
    assert!(r.status == 200 && matches!(&r.body, Body::File(p) if p.ends_with("naskh.css")));
    let r = f.handle(&req("GET", &format!("/fonts/files/{}", names[0]), Value::Null)).unwrap();
    assert!(r.status == 200 && matches!(&r.body, Body::File(_)) && r.headers.iter().any(|h| h.1 == "font/woff2"));
}

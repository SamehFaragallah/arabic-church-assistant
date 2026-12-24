//! test/english.test.js, ported: API.Bible a chapter at a time, kept on this PC, with a stand-in for API.Bible that has
//! the KJV's words (data\en_kjv.json). And the ESV verse by verse (500 at most kept), the English list, the routes.
mod common;
use aca_host::Module;
use aca_media::English;
use aca_media::english::{EnglishConfig, USFM, order_bibles};
use common::*;
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

static KJV: LazyLock<Value> = LazyLock::new(|| {
    let t = std::fs::read_to_string(real_data().join("en_kjv.json")).unwrap();
    serde_json::from_str(t.trim_start_matches('\u{FEFF}')).unwrap()
});
fn kjv_chapter(b: usize, c: usize) -> Option<Vec<String>> {
    let ch = KJV.get(b - 1)?.get("chapters")?.get(c - 1)?;
    Some(ch.as_array()?.iter().map(|v| v.as_str().unwrap_or("").to_string()).collect())
}

/// API.Bible (the KJV's words) and FUMS, on 127.0.0.1.
fn api_bible() -> StandIn {
    stand_in(|a| {
        let t = a.target.as_str();
        if let Some(rest) = t.split("/chapters/").nth(1) {
            let (usfm, c) = rest.split_once('?').map_or("", |x| x.0).split_once('.').unwrap_or(("", ""));
            let b = USFM.iter().position(|x| *x == usfm).map_or(0, |i| i + 1);
            let Some(ch) = c.parse().ok().and_then(|c| kjv_chapter(b, c)) else { return json_answer(404, &json!({})) };
            // (the NIV leaves Matthew 17:21 out: the stand-in does too)
            let content: Vec<String> =
                ch.iter().enumerate().map(|(i, t)| if usfm == "MAT" && c == "17" && i == 20 { String::new() } else { format!("[{}] {t}", i + 1) }).collect();
            return json_answer(200, &json!({ "data": { "content": format!("     {}", content.join("  ")) }, "meta": { "fumsToken": format!("tok-{usfm}.{c}") } }));
        }
        if t.starts_with("/f3?") {
            return text(200, "");
        }
        json_answer(404, &json!({}))
    })
}
fn english(host: &Arc<TestHost>, base: &str) -> Arc<English> {
    host.set("englishVersion", json!("apibible"));
    host.set("apiBibleId", json!("niv-test"));
    host.set("apiBibleAbbr", json!("NIV"));
    host.set_secret("apiBibleKey", "test-key");
    let cfg = EnglishConfig { esv: base.into(), apibible: base.into(), fums: base.into(), save_after: Duration::from_millis(20), fums_after: Duration::from_millis(20) };
    English::with(host.clone(), cfg)
}
fn asked_chapters(s: &StandIn) -> Vec<String> {
    s.asked().iter().filter_map(|a| a.target.split("/chapters/").nth(1).and_then(|r| r.split('?').next()).map(str::to_string)).collect()
}

#[test]
fn api_bible_a_chapter_at_a_time_kept_on_this_pc() {
    let s = api_bible();
    let host = TestHost::new("english");
    let a = english(&host, &s.base);
    let r = a.api_bible_verses(45, 8, 1, 1).unwrap();
    assert!(r["verses"][0]["n"] == 1 && r["verses"][0]["text"].as_str().unwrap().contains("no condemnation"));
    assert_eq!((r["version"].as_str(), r["fumsToken"].as_str(), asked_chapters(&s).len()), (Some("NIV"), Some("tok-ROM.8"), 1), "the whole chapter in one request");
    let a0 = &s.asked()[0];
    assert_eq!(a0.header("api-key"), Some("test-key"));
    assert!(a0.target.starts_with("/v1/bibles/niv-test/chapters/ROM.8?content-type=text&include-notes=false"), "{}", a0.target);
    let r = a.api_bible_verses(45, 8, 28, 29).unwrap();
    assert!(r["verses"].as_array().unwrap().len() == 2 && r["verses"][0]["text"].as_str().unwrap().contains("work together for good"));
    assert_eq!(asked_chapters(&s).len(), 1, "… then any verse of it at once, nothing fetched");
    a.api_bible_verses(45, 8, 38, 39).unwrap();
    assert!(wait_for(5, || asked_chapters(&s).contains(&"ROM.9".to_string())), "near the end of a chapter the next one is fetched before it is needed");
    let err = a.api_bible_verses(40, 17, 21, 21).unwrap_err();
    assert!(err.contains("The NIV does not have this verse"), "a verse the translation leaves out says so: {err}");
    let file = host.data.join("english-cache.json");
    assert!(wait_for(5, || std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|j| j["chapters"]["niv-test:45.8"]["f"] == "tok-ROM.8" && j["chapters"]["niv-test:40.17"].is_object())),
        "the chapters are kept in data\\english-cache.json with their token");
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(kept["v"], 1);
    assert_eq!(kept["chapters"]["niv-test:45.8"]["verses"][0][0], 1);

    let b = english(&host, &s.base);
    b.read_kept();
    s.clear();
    let r = b.api_bible_verses(45, 8, 14, 14).unwrap();
    assert!(r["verses"][0]["text"].as_str().unwrap().contains("led by the Spirit"));
    assert_eq!(asked_chapters(&s).len(), 0, "kept chapters are at hand again after a restart");
    let mut old = kept.clone();
    old["chapters"]["niv-test:45.8"]["at"] = json!(aca_media::js::now_ms() - 29 * 24 * 3600 * 1000);
    std::fs::write(&file, old.to_string()).unwrap();
    let c = english(&host, &s.base);
    c.read_kept();
    c.api_bible_verses(45, 8, 14, 14).unwrap();
    assert!(asked_chapters(&s).contains(&"ROM.8".to_string()), "… but fetched again once 28 days old (API.Bible: refreshed within 30)");

    // never more than 450 verses in a row (Genesis 1-20 asked for)
    let d = english(&TestHost::new("english-run"), &s.base);
    for ch in 1..=20 {
        d.api_bible_verses(1, ch, 1, 1).unwrap();
    }
    std::thread::sleep(Duration::from_millis(100)); // (the prefetched chapter 21 too)
    let kept: Vec<usize> = (1..=21).filter(|ch| d.has_chapter(&format!("niv-test:1.{ch}"))).collect();
    let (mut longest, mut run, mut prev) = (0, 0, 0);
    for &ch in &kept {
        let n = kjv_chapter(1, ch).unwrap().len();
        run = if ch == prev + 1 { run + n } else { n };
        prev = ch;
        longest = longest.max(run);
    }
    assert!(longest <= 450 && kept.contains(&20), "Genesis {kept:?} kept, {longest} verses in a row");

    // a whole translation kept on this PC (data\english\<bible id>.json, downloaded with the publisher's permission)
    let full = TestHost::new("english-full");
    std::fs::create_dir_all(full.data.join("english")).unwrap();
    let chap = |b: usize, c: usize, skip: usize| {
        let vs: Vec<Value> = kjv_chapter(b, c).unwrap().iter().enumerate().filter(|(i, _)| i + 1 != skip).map(|(i, t)| json!([i + 1, t])).collect();
        json!({ "f": format!("tok-{}.{c}", USFM[b - 1]), "verses": vs })
    };
    let fj = json!({ "v": 1, "version": "NIV", "id": "niv-test", "complete": true, "chapters": { "45.8": chap(45, 8, 0), "40.17": chap(40, 17, 21) } });
    std::fs::write(full.data.join("english").join("niv-test.json"), fj.to_string()).unwrap();
    let e = english(&full, &s.base);
    s.clear();
    let r = e.api_bible_verses(45, 8, 28, 28).unwrap();
    assert!(r["verses"][0]["text"].as_str().unwrap().contains("work together for good") && r["fumsToken"] == "tok-ROM.8");
    let err = e.api_bible_verses(40, 17, 21, 21).unwrap_err();
    assert!(err.contains("does not have this verse"), "{err}");
    assert_eq!(asked_chapters(&s).len(), 0, "a translation kept on this PC: nothing fetched");

    // views are reported to API.Bible together, with an anonymous id for this PC and one for this run
    d.fums_report("tok-A");
    d.fums_report("tok-B");
    assert!(wait_for(5, || s.count("/f3?") > 0));
    let rep = s.asked().into_iter().rfind(|a| a.target.starts_with("/f3?")).unwrap();
    let id_ok = |x: Option<String>| x.is_some_and(|x| x.len() >= 8 && x.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'));
    assert_eq!(rep.params("t"), ["tok-A", "tok-B"]);
    assert!(id_ok(rep.param("dId")) && id_ok(rep.param("sId")), "{}", rep.target);
}

#[test]
fn esv_verse_by_verse_at_most_500_kept() {
    let s = stand_in(|a| {
        if a.header("Authorization") != Some("Token esv-key") {
            return text(401, "");
        }
        let q = a.param("q").unwrap_or_default(); // "Psalms 119:5" or "John 3:16-18"
        let (book, cv) = q.rsplit_once(' ').unwrap_or(("", ""));
        let (c, vs) = cv.split_once(':').unwrap_or(("", ""));
        let (v1, v2) = vs.split_once('-').map_or((vs, vs), |x| x);
        let (v1, v2): (u32, u32) = (v1.parse().unwrap_or(1), v2.parse().unwrap_or(1));
        let text: Vec<String> = (v1..=v2).map(|v| format!("[{v}] {book} {c} verse {v}\n  said ")).collect();
        json_answer(200, &json!({ "passages": [text.join("")] }))
    });
    let host = TestHost::new("esv");
    host.set("englishVersion", json!("esv"));
    let cfg = EnglishConfig { esv: s.base.clone(), ..EnglishConfig::default() };
    let e = English::with(host.clone(), cfg);
    assert!(e.esv_verses(43, 3, 16, 16).unwrap_err().contains("No ESV key yet"));
    host.set_secret("esvKey", "wrong");
    assert_eq!(e.esv_verses(43, 3, 16, 16).unwrap_err(), "The ESV key was not accepted. Check it in Settings → English on screen.");
    host.set_secret("esvKey", "esv-key");
    let r = e.online(43, 3, 16, 18).unwrap();
    assert_eq!(r, json!({ "version": "ESV", "verses": [{ "n": 16, "text": "John 3 verse 16 said" }, { "n": 17, "text": "John 3 verse 17 said" }, { "n": 18, "text": "John 3 verse 18 said" }] }));
    assert_eq!(s.asked().last().unwrap().param("q").as_deref(), Some("John 3:16-18"));
    assert!(s.asked().last().unwrap().target.contains("&include-verse-numbers=true&include-first-verse-numbers=true"));
    e.online(22, 1, 1, 1).unwrap();
    assert_eq!(s.asked().last().unwrap().param("q").as_deref(), Some("Song of Solomon 1:1"));
    let n = s.asked().len();
    e.online(43, 3, 17, 17).unwrap();
    assert_eq!(s.asked().len(), n, "kept: not asked again");
    for v in 1..=176 {
        e.esv_verses(19, 119, v, v).unwrap();
    }
    for c in 1..=3 {
        for v in 1..=150 {
            e.esv_verses(23, c, v, v).unwrap();
        }
    }
    assert_eq!(e.esv_kept(), 500, "at most 500 verses kept, as the ESV's terms require");
    let n = s.asked().len();
    e.esv_verses(23, 3, 150, 150).unwrap();
    assert_eq!(s.asked().len(), n, "the newest are kept");
    e.esv_verses(19, 119, 1, 1).unwrap();
    assert_eq!(s.asked().len(), n + 1, "the oldest were let go");
    host.set_secret("esvKey", "wrong");
    assert!(e.esv_verses(23, 3, 150, 150).is_err(), "another key: the verses are asked for again");
}

#[test]
fn the_english_list_and_the_routes() {
    let real: Value = serde_json::from_str(&std::fs::read_to_string(real_data().join("apibible-bibles.json")).unwrap()).unwrap();
    let data: Vec<Value> = real["bibles"].as_array().unwrap().iter()
        .map(|b| json!({ "id": b["id"], "abbreviation": "x", "abbreviationLocal": b["abbr"], "name": b["name"], "descriptionLocal": format!(" {} ", b["desc"].as_str().unwrap()) }))
        .collect();
    let refuse = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let r2 = refuse.clone();
    let s = stand_in(move |a| {
        if a.target == "/v1/bibles?language=eng" {
            if r2.load(std::sync::atomic::Ordering::SeqCst) { text(401, "") } else { json_answer(200, &json!({ "data": data })) }
        } else if a.target.contains("/chapters/JHN.3?") {
            json_answer(200, &json!({ "data": { "content": "[16] For God so loved the world. [17] For God sent" }, "meta": { "fumsId": "f-16" } }))
        } else {
            json_answer(404, &json!({}))
        }
    });
    let host = TestHost::new("english-list");
    let e = english(&host, &s.base);
    std::fs::write(host.data.join("en_kjv.json"), vec![b' '; 100_001]).unwrap();
    let l = e.english_list(false);
    let items = l["items"].as_array().unwrap();
    assert_eq!(items[0], json!({ "v": "kjv", "abbr": "KJV", "name": "King James Version", "where": "pc", "ready": true }));
    assert_eq!(items[1]["ready"], false);
    assert_eq!(items[4], json!({ "v": "esv", "abbr": "ESV", "name": "English Standard Version", "where": "esv" }));
    let mut want: Vec<Value> = real["bibles"].as_array().unwrap().clone();
    want.retain(|b| !["KJV", "BSB", "WEB", "ASV"].contains(&b["abbr"].as_str().unwrap().to_uppercase().as_str()));
    order_bibles(&mut want);
    let ids: Vec<&Value> = items[5..].iter().map(|x| &x["id"]).collect();
    assert_eq!(ids, want.iter().map(|b| &b["id"]).collect::<Vec<_>>());
    assert_eq!(items[5]["abbr"], "NIV", "the famous first");
    assert_eq!(items[5]["desc"], want[0]["desc"], "described, trimmed");
    assert_eq!((l["esvKey"].as_bool(), l["apiBibleKey"].as_bool(), l["apiBibleError"].as_str()), (Some(false), Some(true), Some("")));
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(host.data.join("apibible-bibles.json")).unwrap()).unwrap();
    assert_eq!(saved["key"], "62af8704764f", "sha256(\"test-key\"), never the key");
    assert_eq!(l["apiBibleCheckedAt"], saved["fetchedAt"]);
    let n = s.count("/v1/bibles?");
    e.english_list(false);
    assert_eq!(s.count("/v1/bibles?"), n, "a week old at most: from the file");
    refuse.store(true, std::sync::atomic::Ordering::SeqCst);
    let (_, l2) = answer(e.handle(&req("GET", "/api/english/list?refresh=1", Value::Null)));
    assert_eq!(s.count("/v1/bibles?"), n + 1);
    assert_eq!((l2["apiBibleError"].as_str(), l2["items"].as_array().unwrap().len()), (Some("API.Bible did not accept that key."), items.len()), "the list from before");

    let (code, v) = answer(e.handle(&req("GET", "/api/verse-en?b=43&c=3&v=16&e=40", Value::Null)));
    assert_eq!((code, v), (200, json!({ "version": "NIV", "verses": [{ "n": 16, "text": "For God so loved the world." }, { "n": 17, "text": "For God sent" }], "fumsToken": "f-16" })));
    let (code, v) = answer(e.handle(&req("GET", "/api/verse-en?b=0&c=3&v=16", Value::Null)));
    assert_eq!((code, v["error"].as_str()), (400, Some("bad reference")));
    let (_, v) = answer(e.handle(&req("POST", "/api/english/test", Value::Null)));
    assert_eq!(v, json!({ "ok": true, "version": "NIV", "text": "For God so loved the world." }));
    host.set("englishVersion", json!("kjv"));
    let (code, v) = answer(e.handle(&req("GET", "/api/verse-en?b=43&c=3&v=16", Value::Null)));
    assert_eq!((code, v["error"].as_str()), (502, Some("The English translation is built in.")));
    let (_, v) = answer(e.handle(&req("POST", "/api/english/test", Value::Null)));
    assert_eq!(v, json!({ "ok": false, "error": "The English translation is built in." }));
}

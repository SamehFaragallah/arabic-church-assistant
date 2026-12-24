//! Live checks against the real services of net that may be asked: Google's web translator (one short Arabic sentence
//! into English, and that English back into Arabic) and GitHub's list of the app's releases (the update check, as version
//! 4.0.0: nothing newer, nothing downloaded). Never the developer's server (reports, feedback), Cloudflare or cloudflared.
//! Ignored, and they do nothing without ACA_LIVE=1, so ordinary test runs never touch the network.
//!
//! Both go through a relay on 127.0.0.1 that sends each request on to the real service as it came (the same address and
//! headers, through this crate's own `http_agent`) and keeps the answer: the translation is made again by the old
//! translate.js on exactly those answers (tests/js/live_old.js, node; nothing of the old app is started) and the two
//! compared; the update check is made again as an older version on the same answer, served from the recording.
//!
//! Run (Git Bash, in the workspace folder):
//!   ACA_LIVE=1 tools/low.sh cargo test --profile fast -p aca-net --target-dir target/rel --test live -- --ignored --nocapture --test-threads 1
mod common;
use aca_net::{Translator, TranslatorOptions, Updater, UpdaterOptions};
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn live() -> bool {
    std::env::var("ACA_LIVE").as_deref() == Ok("1")
}

/// A folder of its own under this build folder (target/rel/tmp), empty.
fn folder(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("net-live").join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("a folder");
    d
}

/// A request the relay sent on, and what came back.
#[derive(Clone)]
struct Kept {
    url: String,
    status: u16,
    body: Vec<u8>,
    at: Instant,
}
type Log = Arc<Mutex<Vec<Kept>>>;

/// A relay on 127.0.0.1 to `real` (GET only): each request goes on with its own headers, the answer (and a Retry-After)
/// comes back and is kept.
fn relay(real: &'static str, log: Log) -> StandIn {
    let agent = aca_net::http_agent(Some(Duration::from_secs(30)));
    StandIn::start(move |h| {
        let url = format!("{real}{}", h.url);
        let mut rq = agent.get(&url);
        for (k, v) in &h.headers {
            if !matches!(k.to_ascii_lowercase().as_str(), "host" | "content-length" | "connection" | "accept-encoding" | "transfer-encoding") {
                rq = rq.header(k.as_str(), v.as_str());
            }
        }
        match rq.call() {
            Ok(mut r) => {
                let status = r.status().as_u16();
                let retry = r.headers().get("retry-after").and_then(|v| v.to_str().ok()).map(String::from);
                let body = r.body_mut().with_config().limit(64 << 20).read_to_vec().unwrap_or_default();
                log.lock().unwrap().push(Kept { url, status, body: body.clone(), at: Instant::now() });
                let mut rep = Reply { status, headers: vec![], body, delay_ms: 0 };
                if let Some(r) = retry {
                    rep = rep.header("Retry-After", &r);
                }
                rep
            }
            Err(e) => {
                println!("relay: {}: {e}", url.split('?').next().unwrap_or(""));
                Reply::status(502, "the relay got no answer")
            }
        }
    })
}

#[test]
#[ignore]
fn live_translate() {
    if !live() {
        println!("ACA_LIVE=1 is not set: nothing asked of Google Translate");
        return;
    }
    let dir = folder("translate");
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let r = relay("https://translate.googleapis.com", log.clone());
    let host = TestHost::new(&dir);
    let tr = Translator::new(host.clone(), TranslatorOptions { url: format!("{}/translate_a/single", r.url), ..TranslatorOptions::default() });
    // John 3:16's first words, as the Van Dyke has them (with its marks): Arabic into English, and that English back
    let ar = "لأَنَّهُ هكَذَا أَحَبَّ اللهُ الْعَالَمَ حَتَّى بَذَلَ ابْنَهُ الْوَحِيدَ".to_string();
    let t0 = Instant::now();
    let en = tr.lines(std::slice::from_ref(&ar), "en");
    let back = tr.lines(&[en[0].en.clone()], "ar");
    let took = t0.elapsed().as_secs_f64();
    println!("into English: {:?}", en[0]);
    println!("back into Arabic: {:?}", back[0]);
    let kept = log.lock().unwrap().clone();
    let gap = if kept.len() == 2 { (kept[1].at - kept[0].at).as_secs_f64() } else { 0.0 };
    println!("{} requests ({:?}), {gap:.2} s between them, {took:.2} s in all", kept.len(), kept.iter().map(|k| k.status).collect::<Vec<_>>());
    // asked again: from what was kept, nothing asked
    let again = tr.lines(std::slice::from_ref(&ar), "en");
    tr.flush();
    let cache: Value = serde_json::from_str(&std::fs::read_to_string(host.data.join("translate-cache.json")).unwrap_or_default()).unwrap_or(Value::Null);
    let refused: Vec<String> = host.logged().into_iter().filter(|l| l.contains("refused")).collect();
    println!("resting until {}, refusals logged {refused:?}, kept on disk {}", tr.resting_until(), cache.as_object().map_or(0, |o| o.len()));

    // the old translate.js on the same answers
    std::fs::create_dir_all(dir.join("answers")).unwrap();
    let mut answers = Vec::new();
    for (i, k) in kept.iter().enumerate() {
        let file = format!("answers/{i}.json");
        std::fs::write(dir.join(&file), &k.body).unwrap();
        answers.push(json!({ "url": k.url, "status": k.status, "file": file }));
    }
    std::fs::write(dir.join("answers.json"), serde_json::to_vec(&answers).unwrap()).unwrap();
    let jobs = json!([{ "kind": "lines", "list": [ar], "to": "en" }, { "kind": "lines", "list": [en[0].en], "to": "ar" }]);
    std::fs::write(dir.join("jobs.json"), jobs.to_string()).unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("js").join("live_old.js");
    let out = std::process::Command::new("node").arg(&script).arg(&dir).output().expect("node (the old code runs in it)");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let old: Value = serde_json::from_slice(&out.stdout).expect("the old code's results");
    let mine = json!([serde_json::to_value(&en).unwrap(), serde_json::to_value(&back).unwrap()]);
    let same = old["results"] == mine && old["missing"] == json!([]) && old["unused"] == json!([]);
    if !same {
        println!("DIFFERS:\n  rust: {mine}\n  old:  {}", old);
    }
    println!("against the old translate.js on the same answers: {}", if same { "the same" } else { "DIFFERENT" });

    assert!(same, "the old code read the same answers differently");
    assert_eq!(kept.len(), 2, "one request each way");
    assert!(kept.iter().all(|k| k.status == 200));
    assert!(en[0].error.is_none() && en[0].en.to_lowercase().contains("god") && en[0].en.to_lowercase().contains("world"), "{:?}", en[0]);
    assert!(!en[0].roman.is_empty(), "how the Arabic sounds, in English letters");
    assert!(back[0].error.is_none() && back[0].en.chars().any(|c| ('\u{0621}'..='\u{064A}').contains(&c)), "{:?}", back[0]);
    assert!(gap >= 1.45, "the requests went at least 1.5 s apart ({gap:.2} s)");
    assert_eq!(tr.resting_until(), 0, "no rest: Google was not refusing");
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(again, en, "asked again: the same");
    assert_eq!(log.lock().unwrap().len(), 2, "asked again: from what was kept, nothing asked");
    assert!(cache.get(&format!("en|{ar}")).is_some(), "kept on disk");
}

/// The newest release of the list for Windows (not a draft, a prerelease, nor tagged …-mac), as the updater picks it.
fn newest(list: &Value) -> Option<(String, Value)> {
    let mut best: Option<(String, Value)> = None;
    for x in list.as_array()?.iter() {
        let tag = x["tag_name"].as_str().unwrap_or("");
        if x["draft"] == true || x["prerelease"] == true || tag.to_ascii_lowercase().ends_with("-mac") {
            continue;
        }
        let v = tag.trim_start_matches(['v', 'V']).to_string();
        if best.as_ref().is_none_or(|b| aca_net::updater::newer(&v, &b.0)) {
            best = Some((v, x["html_url"].clone()));
        }
    }
    best
}

fn host_at(dir: &Path, version: &str) -> Arc<TestHost> {
    let data = dir.join("data");
    std::fs::create_dir_all(&data).expect("data folder");
    Arc::new(TestHost {
        root: dir.to_path_buf(),
        data,
        version: version.into(),
        settings: Mutex::new(serde_json::Map::new()),
        secrets: Mutex::new(Default::default()),
        logs: Mutex::new(vec![]),
        events: Mutex::new(vec![]),
        notices: Mutex::new(vec![]),
        history: Mutex::new(vec![]),
        screen: Mutex::new(json!({ "type": "clear" })),
        speech: Arc::new(NoSpeech { listening: AtomicBool::new(false) }),
    })
}

#[test]
#[ignore]
fn live_update_check() {
    if !live() {
        println!("ACA_LIVE=1 is not set: nothing asked of GitHub");
        return;
    }
    let dir = folder("update");
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let r = relay("https://api.github.com", log.clone());
    let host = host_at(&dir, "4.0.0");
    let api = format!("{}/repos/{}", r.url, aca_net::updater::REPO);
    // (not the desktop program: a newer version would only be said, never downloaded)
    let up = Updater::new(host.clone(), UpdaterOptions { api: api.clone(), ..UpdaterOptions::default() });
    let st = up.check(true);
    println!("as 4.0.0: {st}");
    let kept = log.lock().unwrap().clone();
    assert_eq!(kept.len(), 1, "only the list of releases was asked");
    let list: Value = serde_json::from_slice(&kept[0].body).expect("the list is JSON");
    let n = list.as_array().map_or(0, Vec::len);
    let (latest, page) = newest(&list).expect("a release for Windows");
    let tags: Vec<&str> = list.as_array().unwrap().iter().filter_map(|x| x["tag_name"].as_str()).take(6).collect();
    println!("GitHub: HTTP {}, {n} releases, the newest first: {tags:?}; the newest for Windows: {latest}", kept[0].status);
    let downloaded = std::fs::read_dir(host.data.join("updates")).map_or(0, |d| d.count());

    // an older version on the same answer (served from the recording: GitHub is not asked again)
    let body = kept[0].body.clone();
    let replay = StandIn::start(move |_| Reply::bytes(body.clone()));
    let dir2 = folder("update-older");
    let host2 = host_at(&dir2, "3.4.0");
    let up2 = Updater::new(host2.clone(), UpdaterOptions { api: format!("{}/repos/{}", replay.url, aca_net::updater::REPO), ..UpdaterOptions::default() });
    let st2 = up2.check(true);
    let notices = host2.notices.lock().unwrap().clone();
    println!("as 3.4.0 (from the recording): {st2}; notices {notices:?}");
    let downloaded2 = std::fs::read_dir(host2.data.join("updates")).map_or(0, |d| d.count());

    assert_eq!(kept[0].status, 200);
    assert_eq!((st["state"].as_str(), st["latest"].as_str(), &st["page"], &st["error"]), (Some("current"), Some(latest.as_str()), &page, &Value::Null));
    assert!(st["checkedAt"].as_u64().is_some_and(|t| t > 0) && st["current"] == "4.0.0");
    assert_eq!(downloaded, 0, "nothing downloaded");
    assert_eq!((st2["state"].as_str(), st2["latest"].as_str()), (Some("manual"), Some(latest.as_str())));
    assert!(notices.iter().any(|n| n.1 == format!("Version {latest} is out. Download it from GitHub.")), "{notices:?}");
    assert_eq!(replay.count(), 1, "only the list: no update file asked for");
    assert_eq!(downloaded2, 0, "nothing downloaded");
}

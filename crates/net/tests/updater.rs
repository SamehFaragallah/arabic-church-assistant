//! updater.js in Rust: the release feed (a stand-in on 127.0.0.1), the download checked and staged, the update put in
//! on a scratch copy of an app folder (and put back when it can't go in), the running program moved aside, the routes,
//! and updater.js's pure functions against the JavaScript (tests/data/updater_js.json, from tests/js/dump_updater.js).
mod common;

use aca_host::{Body, Module, Request};
use aca_net::updater::*;
use common::{Hit, Reply, StandIn, TestHost, scratch};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const ZIP: &str = "Arabic-Church-Assistant-4.0.1-Update.zip";
const MANIFEST: &str = "Arabic-Church-Assistant-4.0.1-Update.json";
const EXE: &str = "Arabic Church Assistant.exe";
const FONT: &[u8] = b"the same font in both versions";
const STATUS_KEYS: [&str; 12] =
    ["enabled", "state", "current", "latest", "ready", "page", "error", "checkedAt", "progress", "canApply", "why", "mac"];

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}
fn sha(b: &[u8]) -> String {
    hex(&Sha256::digest(b))
}
fn put(dir: &Path, rel: &str, data: &[u8]) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}
fn read(dir: &Path, rel: &str) -> Vec<u8> {
    std::fs::read(dir.join(rel)).unwrap_or_default()
}
fn read_json(p: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}
fn keys(v: &Value) -> Vec<&str> {
    v.as_object().unwrap().keys().map(String::as_str).collect()
}
fn wait_for(what: &str, ms: u64, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_millis(ms), "waited {ms} ms for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
// the lines of the log files in data\logs (written before the app's own log is there)
fn log_lines(data: &Path) -> Vec<String> {
    let mut out = vec![];
    for e in std::fs::read_dir(data.join("logs")).into_iter().flatten().flatten() {
        out.extend(std::fs::read_to_string(e.path()).unwrap_or_default().lines().map(str::to_string));
    }
    out
}
// "HH:MM:SS.mmm  update  <msg>"
fn logged_at_start(data: &Path, msg: &str) -> bool {
    log_lines(data).iter().any(|l| {
        l.len() > 12 && l.as_bytes()[2] == b':' && l.as_bytes()[8] == b'.' && l[12..] == format!("  update  {msg}")
    })
}

// a zip as the release kit makes the Update zip (stored or deflated)
fn make_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    fn p16(v: &mut Vec<u8>, x: usize) {
        v.extend_from_slice(&(x as u16).to_le_bytes())
    }
    fn p32(v: &mut Vec<u8>, x: usize) {
        v.extend_from_slice(&(x as u32).to_le_bytes())
    }
    let (mut out, mut cd) = (Vec::new(), Vec::new());
    for (name, data, deflate) in entries {
        let packed = if *deflate {
            let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            e.write_all(data).unwrap();
            e.finish().unwrap()
        } else {
            data.to_vec()
        };
        let (crc, method, at, n) = (crc32(data) as usize, if *deflate { 8 } else { 0 }, out.len(), name.as_bytes());
        for (v, sig) in [(&mut out, 0x0403_4b50), (&mut cd, 0x0201_4b50)] {
            p32(v, sig);
            if sig == 0x0201_4b50 {
                p16(v, 20);
            }
            p16(v, 20);
            p16(v, 0x800);
            p16(v, method);
            p32(v, 0);
            p32(v, crc);
            p32(v, packed.len());
            p32(v, data.len());
            p16(v, n.len());
            p16(v, 0);
            if sig == 0x0201_4b50 {
                p16(v, 0);
                p16(v, 0);
                p16(v, 0);
                p32(v, 0);
                p32(v, at);
            }
            v.extend_from_slice(n);
        }
        out.extend_from_slice(&packed);
    }
    let (cd_at, cd_len, count) = (out.len(), cd.len(), entries.len());
    out.extend_from_slice(&cd);
    for (x, four) in [(0x0605_4b50, true), (0, false), (0, false), (count, false), (count, false), (cd_len, true), (cd_at, true), (0, false)] {
        if four { p32(&mut out, x) } else { p16(&mut out, x) }
    }
    out
}

// the program's own files for 4.0.1, as a release's Update zip holds them, with what a church never gets from one
fn update_zip() -> Vec<u8> {
    make_zip(&[
        (EXE, b"new program 4.0.1", false),
        ("web/", b"", false),
        ("web/index.html", b"<html>new</html>", true),
        ("web/new.js", b"// new in 4.0.1", true),
        ("assets/fonts/a.ttf", FONT, true),
        ("UPDATE-4.0.1.txt", b"what to do by hand", false),
        ("data/history/2026-12-21.jsonl", b"{}", false),
        ("settings.json", b"{}", false),
    ])
}
const STAGED_FILES: [&str; 4] = [EXE, "web/index.html", "web/new.js", "assets/fonts/a.ttf"];

// a scratch copy of an app's folder at 4.0.0
fn old_app(dir: &Path) {
    put(dir, EXE, b"old program 4.0.0");
    put(dir, "web/index.html", b"<html>old</html>");
    put(dir, "assets/fonts/a.ttf", FONT);
}

fn stage_by_hand(data: &Path, version: &str, files: &[(&str, &[u8])]) {
    for (rel, b) in files {
        put(&data.join("updates").join(version).join("files"), rel, b);
    }
    let list: Vec<&str> = files.iter().map(|f| f.0).collect();
    let st = json!({ "version": version, "files": list, "at": 1, "sha256": "" });
    std::fs::write(data.join("updates/staged.json"), st.to_string()).unwrap();
}

/// GitHub as the updater sees it: the list of releases, and their files under /dl/ (`{base}` in the list is this
/// stand-in's own address).
struct Feed {
    si: StandIn,
    files: Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>,
    list: Arc<Mutex<Value>>,
    slow: Arc<AtomicU64>,
}

impl Feed {
    fn start() -> Feed {
        let files: Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>> = Arc::default();
        let list = Arc::new(Mutex::new(json!([])));
        let slow = Arc::new(AtomicU64::new(0));
        let (f2, l2, s2) = (files.clone(), list.clone(), slow.clone());
        let si = StandIn::start(move |hit| {
            let base = format!("http://{}", hit.header("host").unwrap_or(""));
            if hit.url.starts_with("/releases") {
                let text = l2.lock().unwrap().to_string().replace("{base}", &base);
                return Reply::json(&serde_json::from_str(&text).unwrap()).delay(s2.load(SeqCst));
            }
            match hit.url.strip_prefix("/dl/").and_then(|n| f2.lock().unwrap().get(n).cloned()) {
                Some((status, body)) => Reply { status, headers: vec![], body, delay_ms: 0 },
                None => Reply::status(404, "Not Found"),
            }
        });
        Feed { si, files, list, slow }
    }
    fn api(&self) -> String {
        self.si.url.clone()
    }
    fn file(&self, name: &str, status: u16, body: Vec<u8>) {
        self.files.lock().unwrap().insert(name.into(), (status, body));
    }
    fn releases(&self, v: Value) {
        *self.list.lock().unwrap() = v;
    }
    fn hits(&self, prefix: &str) -> Vec<Hit> {
        self.si.hits().into_iter().filter(|h| h.url.starts_with(prefix)).collect()
    }
}

fn page(tag: &str) -> String {
    format!("https://github.com/SamehFaragallah/arabic-church-assistant/releases/tag/{tag}")
}
fn asset(name: &str, size: usize) -> Value {
    json!({ "name": name, "size": size, "browser_download_url": format!("{{base}}/dl/{name}") })
}
fn release(tag: &str, assets: Vec<Value>, body: &str) -> Value {
    json!({ "tag_name": tag, "draft": false, "prerelease": false, "html_url": page(tag), "body": body, "assets": assets })
}
fn manifest(zip: &[u8]) -> Value {
    json!({ "version": "4.0.1", "zip": ZIP, "size": zip.len(), "sha256": sha(zip), "from": "3.4.1" })
}

// v4.0.1 with its Update zip (and its json), and around it what a Windows PC passes over: older ones, a newer Mac one,
// a draft and a prerelease
fn publish(feed: &Feed, zip: &[u8], manifest: Option<Value>, body: &str, digest: Option<&str>) {
    feed.file(ZIP, 200, zip.to_vec());
    let mut zip_asset = asset(ZIP, zip.len());
    if let Some(d) = digest {
        zip_asset["digest"] = json!(d);
    }
    let mut assets = vec![asset("Arabic-Church-Assistant-4.0.1-Windows.zip", 25_000_000), zip_asset];
    if let Some(m) = manifest {
        let b = m.to_string().into_bytes();
        assets.push(asset(MANIFEST, b.len()));
        feed.file(MANIFEST, 200, b);
    }
    let mut draft = release("v9.0.0", vec![asset(ZIP, 1)], "");
    draft["draft"] = json!(true);
    let mut pre = release("v8.0.0", vec![], "");
    pre["prerelease"] = json!(true);
    feed.releases(Value::Array(vec![
        release("v4.1.0-mac", vec![asset("Arabic-Church-Assistant-4.1.0-macOS-AppleSilicon.zip", 1)], ""),
        release("v4.0.1", assets, body),
        release("v4.0.0", vec![], ""),
        release("v3.9.0", vec![], ""),
        draft,
        pre,
    ]));
}

type Notes = Arc<Mutex<Vec<(String, String, Option<Value>, u64)>>>;

/// One test's app: its scratch folder (the app's folder, data inside), the running app as the updater sees it, the
/// feed, and what the updater asked of the app (notices with their buttons, restarts).
struct T {
    dir: PathBuf,
    host: Arc<TestHost>,
    feed: Feed,
    notes: Notes,
    restarts: Arc<AtomicUsize>,
    idle: Arc<AtomicBool>,
}

impl T {
    fn new(name: &str) -> T {
        let dir = scratch(name);
        T { host: TestHost::new(&dir), dir, feed: Feed::start(), notes: Arc::default(), restarts: Arc::default(), idle: Arc::default() }
    }
    fn data(&self) -> PathBuf {
        self.dir.join("data")
    }
    fn options(&self) -> UpdaterOptions {
        let (notes, restarts, idle) = (self.notes.clone(), self.restarts.clone(), self.idle.clone());
        UpdaterOptions {
            desktop: true,
            platform: "windows".into(),
            api: self.feed.api(),
            notice: Some(Arc::new(move |k: &str, m: &str, a: Option<Value>, ms: u64| {
                notes.lock().unwrap().push((k.into(), m.into(), a, ms))
            })),
            restart: Some(Arc::new(move || {
                restarts.fetch_add(1, SeqCst);
            })),
            idle: Some(Arc::new(move || idle.load(SeqCst))),
            waits: Waits { listening: 50, restart: 20, restart_route: 20, applied_notice: 20, aside: 50, ..Waits::default() },
            ..UpdaterOptions::default()
        }
    }
    fn updater(&self) -> Updater {
        Updater::new(self.host.clone(), self.options())
    }
    fn notes(&self) -> Vec<(String, String, Option<Value>, u64)> {
        self.notes.lock().unwrap().clone()
    }
}

// the running app at another version, on the same folder
fn host_at(dir: &Path, version: &str) -> Arc<TestHost> {
    let mut h = Arc::try_unwrap(TestHost::new(dir)).ok().expect("one owner");
    h.version = version.into();
    Arc::new(h)
}

#[test]
fn a_newer_release_is_downloaded_checked_staged_and_put_in() {
    let t = T::new("upd-flow");
    old_app(&t.dir);
    let zip = update_zip();
    publish(&t.feed, &zip, Some(manifest(&zip)), "", None);
    put(&t.data(), "updates/before-3.9.0/web/index.html", b"older");
    let u = t.updater();
    let s = u.status();
    assert_eq!(keys(&s), STATUS_KEYS);
    assert_eq!(
        s,
        json!({ "enabled": true, "state": "idle", "current": "4.0.0", "latest": null, "ready": null, "page": null,
            "error": null, "checkedAt": null, "progress": null, "canApply": true, "why": "", "mac": false })
    );

    let s = u.check(true);
    assert_eq!(s["state"], "ready", "{s}");
    assert_eq!((s["ready"].as_str(), s["latest"].as_str(), s["error"].is_null()), (Some("4.0.1"), Some("4.0.1"), true));
    assert_eq!(s["page"], page("v4.0.1"));
    assert!(s["checkedAt"].as_u64().unwrap() > 1_700_000_000_000);

    // data\updates\staged.json and the files, as the old updater wrote them
    let staged_path = t.data().join("updates/staged.json");
    let st = read_json(&staged_path);
    assert_eq!(keys(&st), ["version", "files", "at", "sha256"]);
    assert_eq!((st["version"].clone(), st["files"].clone(), st["sha256"].clone()), (json!("4.0.1"), json!(STAGED_FILES), json!(sha(&zip))));
    let text = std::fs::read_to_string(&staged_path).unwrap();
    assert!(text.starts_with("{\n \"version\": \"4.0.1\",\n \"files\": [\n  \"Arabic Church Assistant.exe\",\n"), "{text}");
    let files = t.data().join("updates/4.0.1/files");
    assert_eq!(read(&files, "web/index.html"), b"<html>new</html>");
    assert_eq!(read(&files, EXE), b"new program 4.0.1");
    assert!(!files.join("UPDATE-4.0.1.txt").exists() && !files.join("settings.json").exists() && !files.join("data").exists());

    let logs = t.host.logged();
    for l in [
        "Downloading version 4.0.1 (Arabic-Church-Assistant-4.0.1-Update.zip, 0.0 MB)",
        "Left out of the update: data/history/2026-12-21.jsonl",
        "Left out of the update: settings.json",
        "Version 4.0.1 is ready (4 files): it goes in the next time the app opens",
    ] {
        assert!(logs.iter().any(|x| x == l), "{l} is not in {logs:?}");
    }
    assert!(t.host.logs.lock().unwrap().iter().all(|(tag, _)| tag == "update"));
    let ready = "Version 4.0.1 is ready. It goes in the next time the app opens.";
    let button = json!({ "label": "Restart now", "post": "/api/update/restart" });
    assert_eq!(t.notes(), vec![("update".to_string(), ready.to_string(), Some(button), 0)]);

    // what was asked of the feed
    let list = t.feed.hits("/releases");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].url, "/releases?per_page=30");
    assert_eq!(list[0].header("accept"), Some("application/vnd.github+json"));
    assert_eq!(list[0].header("user-agent"), Some("ArabicChurchAssistant/4.0.0"));
    let dl = t.feed.hits("/dl/");
    assert_eq!(dl.iter().map(|h| h.url.clone()).collect::<Vec<_>>(), [format!("/dl/{MANIFEST}"), format!("/dl/{ZIP}")]);
    assert_eq!(dl[1].header("accept"), Some("application/octet-stream"));

    // asked again: ready, nothing downloaded again; and the next start finds it waiting
    assert_eq!(u.check(true)["state"], "ready");
    assert_eq!(t.feed.hits("/dl/").len(), 2);
    assert_eq!(t.updater().status()["state"], "ready");

    // the app opens again: the update goes in
    let a = apply_staged(&t.dir, &t.data(), "4.0.0");
    assert_eq!(a, Some(Applied { from: "4.0.0".into(), to: "4.0.1".into(), relaunch: true }));
    assert_eq!(read(&t.dir, EXE), b"new program 4.0.1");
    assert_eq!(read(&t.dir, "web/index.html"), b"<html>new</html>");
    assert_eq!(read(&t.dir, "web/new.js"), b"// new in 4.0.1");
    assert_eq!(read(&t.dir, "assets/fonts/a.ttf"), FONT);
    let backup = t.data().join("updates/before-4.0.1");
    assert_eq!(read(&backup, EXE), b"old program 4.0.0");
    assert_eq!(read(&backup, "web/index.html"), b"<html>old</html>");
    assert!(!backup.join("web/new.js").exists() && !backup.join("assets").exists(), "(new, or unchanged: nothing kept)");
    let ap = read_json(&t.data().join("updates/applied.json"));
    assert_eq!(keys(&ap), ["from", "to", "at", "files", "shown"]);
    assert_eq!((ap["from"].clone(), ap["to"].clone(), ap["files"].clone(), ap["shown"].clone()), (json!("4.0.0"), json!("4.0.1"), json!(4), json!(false)));
    assert!(!staged_path.exists() && !t.data().join("updates/4.0.1").exists());
    assert!(!t.data().join("updates/before-3.9.0").exists(), "only the last backup is kept");
    let said = "Updated from 4.0.0 to 4.0.1 (4 files); the files it replaced are in data\\updates\\before-4.0.1";
    assert!(logged_at_start(&t.data(), said), "{:?}", log_lines(&t.data()));
    assert_eq!(apply_staged(&t.dir, &t.data(), "4.0.1"), None);

    // the new version opens: it says once that it was updated
    let u2 = Updater::new(host_at(&t.dir, "4.0.1"), t.options());
    wait_for("the notice", 3000, || t.notes().iter().any(|n| n.1 == "Updated to 4.0.1 (it was 4.0.0)."));
    let n = t.notes().into_iter().find(|n| n.1.starts_with("Updated to")).unwrap();
    assert_eq!((n.0.as_str(), n.2, n.3), ("update", None, 10_000));
    assert_eq!(read_json(&t.data().join("updates/applied.json"))["shown"], true);
    assert_eq!(u2.status()["state"], "idle");
    let _u3 = Updater::new(host_at(&t.dir, "4.0.1"), t.options());
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(t.notes().iter().filter(|n| n.1.starts_with("Updated to")).count(), 1, "said once");
}

#[test]
fn older_draft_prerelease_and_mac_releases_are_passed_over() {
    let t = T::new("upd-current");
    let mut draft = release("v9.0.0", vec![asset(ZIP, 1)], "");
    draft["draft"] = json!(true);
    let mut pre = release("v8.0.0", vec![], "");
    pre["prerelease"] = json!(true);
    let list = vec![
        release("v4.2.0-mac", vec![], ""),
        release("v3.9.0", vec![], ""),
        release("v4.0.0", vec![], ""),
        release("V3.4.30", vec![], ""),
        draft,
        pre,
    ];
    t.feed.releases(Value::Array(list));
    let s = t.updater().check(true);
    assert_eq!((s["state"].clone(), s["latest"].clone(), s["page"].clone()), (json!("current"), json!("4.0.0"), json!(page("v4.0.0"))));
    assert!(t.feed.hits("/dl/").is_empty() && t.notes().is_empty());
}

#[test]
fn a_broken_download_is_an_error_and_nothing_is_staged() {
    let t = T::new("upd-broken");
    let zip = update_zip();
    publish(&t.feed, &zip, Some(manifest(&zip)), "", None);
    t.feed.file(ZIP, 500, b"Internal Server Error".to_vec());
    let u = t.updater();
    let s = u.check(true);
    let host = t.feed.api().trim_start_matches("http://").to_string();
    assert_eq!((s["state"].clone(), s["error"].clone(), s["progress"].clone()), (json!("error"), json!(format!("500 from {host}")), Value::Null));
    assert!(t.host.logged().contains(&format!("Could not update: 500 from {host}")));
    assert!(!t.data().join("updates/staged.json").exists());

    // nothing answers where the zip should be
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let url = format!("http://127.0.0.1:{closed}/{ZIP}");
    let rel = release("v4.0.1", vec![json!({ "name": ZIP, "size": 10, "browser_download_url": url })], &format!("`{ZIP}`: `{}`", sha(&zip)));
    t.feed.releases(json!([rel]));
    assert_eq!(u.check(true)["error"], "ECONNREFUSED");

    // what came is not a zip (though it is what the release says)
    let junk = b"<html>an error page</html>".to_vec();
    publish(&t.feed, &junk, Some(manifest(&junk)), "", None);
    let s = u.check(true);
    assert_eq!((s["error"].clone(), s["ready"].clone()), (json!("not a zip file"), Value::Null));
    assert!(!t.data().join("updates/4.0.1").exists() && !t.data().join("updates/staged.json").exists());

    // nothing in it for the app's folder
    let empty = make_zip(&[("UPDATE-4.0.1.txt", b"by hand", false), ("settings.json", b"{}", false)]);
    publish(&t.feed, &empty, Some(manifest(&empty)), "", None);
    assert_eq!(u.check(true)["error"], "the update package is empty");
    assert!(!t.data().join("updates/staged.json").exists());
}

#[test]
fn a_download_that_is_not_the_release_is_refused() {
    let t = T::new("upd-sha");
    let zip = update_zip();
    let mut m = manifest(&zip);
    m["sha256"] = json!("ab".repeat(32));
    publish(&t.feed, &zip, Some(m), "", None);
    let s = t.updater().check(true);
    assert_eq!(s["state"], "error");
    assert_eq!(s["error"], format!("the download came out different from the release ({}…)", &sha(&zip)[..12]));
    assert!(!t.data().join("updates/staged.json").exists() && !t.data().join("updates/4.0.1").exists());
}

#[test]
fn the_checksum_can_come_from_the_notes_or_from_github() {
    let zip = update_zip();
    // a line in the release's notes (capitals, spaces around the colon) and no Update json
    let t = T::new("upd-notes");
    publish(&t.feed, &zip, None, &format!("Update by hand:\n`{ZIP}` :  `{}`\n", sha(&zip).to_uppercase()), None);
    assert_eq!(t.updater().check(true)["state"], "ready");
    assert_eq!(read_json(&t.data().join("updates/staged.json"))["sha256"], sha(&zip));
    // GitHub's own digest of the file
    let t = T::new("upd-digest");
    publish(&t.feed, &zip, None, "", Some(&format!("sha256:{}", sha(&zip))));
    assert_eq!(t.updater().check(true)["state"], "ready");
    // neither (a line one letter short): nothing to check it against, so it is only said
    let t = T::new("upd-nosha");
    publish(&t.feed, &zip, None, &format!("`{ZIP}`: `{}`", &sha(&zip)[..63]), None);
    assert_eq!(t.updater().check(true)["state"], "manual");
    assert_eq!(t.notes()[0].1, "Version 4.0.1 is out (it has no update package). Download it from GitHub.");
    assert!(t.feed.hits("/dl/").is_empty());
}

#[test]
fn a_release_without_a_package_or_needing_a_newer_version_is_only_said() {
    let zip = update_zip();
    // only the full download
    let t = T::new("upd-nopkg");
    t.feed.releases(json!([release("v4.0.1", vec![asset("Arabic-Church-Assistant-4.0.1-Windows.zip", 25_000_000)], "")]));
    let s = t.updater().check(true);
    assert_eq!((s["state"].clone(), s["latest"].clone()), (json!("manual"), json!("4.0.1")));
    let said = "Version 4.0.1 is out (it has no update package). Download it from GitHub.";
    let button = json!({ "label": "Open the download page", "open": page("v4.0.1") });
    assert_eq!(t.notes(), vec![("update".to_string(), said.to_string(), Some(button), 0)]);
    // its Update zip is for 4.0.1 and newer only
    let t = T::new("upd-from");
    let mut m = manifest(&zip);
    m["from"] = json!("4.0.1");
    publish(&t.feed, &zip, Some(m), "", None);
    assert_eq!(t.updater().check(true)["state"], "manual");
    assert_eq!(t.notes()[0].1, "Version 4.0.1 is out (its update needs 4.0.1 or newer). Download it from GitHub.");
    assert!(t.feed.hits(&format!("/dl/{ZIP}")).is_empty());
    // an Update json for another version is not used (and the notes have no line for the zip)
    let t = T::new("upd-otherjson");
    let mut m = manifest(&zip);
    m["version"] = json!("4.0.2");
    publish(&t.feed, &zip, Some(m), "", None);
    assert_eq!(t.updater().check(true)["state"], "manual");
    assert_eq!(t.notes()[0].1, "Version 4.0.1 is out (it has no update package). Download it from GitHub.");
}

#[test]
fn outside_the_desktop_program_or_in_a_git_checkout_it_only_says() {
    let zip = update_zip();
    let t = T::new("upd-notdesktop");
    publish(&t.feed, &zip, Some(manifest(&zip)), "", None);
    let u = Updater::new(t.host.clone(), UpdaterOptions { desktop: false, ..t.options() });
    let s = u.status();
    assert_eq!((s["canApply"].clone(), s["why"].clone()), (json!(false), json!("updates go in by themselves in the desktop app")));
    assert_eq!(u.check(true)["state"], "manual");
    assert_eq!(t.notes()[0].1, "Version 4.0.1 is out. Download it from GitHub.");
    assert!(t.feed.hits("/dl/").is_empty());

    let t = T::new("upd-git");
    std::fs::create_dir_all(t.dir.join(".git")).unwrap();
    assert_eq!(t.updater().status()["why"], "this folder is a git checkout: updated with git");
    let t = T::new("upd-linux");
    let u = Updater::new(t.host.clone(), UpdaterOptions { platform: "linux".into(), ..t.options() });
    assert_eq!(u.status()["why"], "the app's folder can't be written to");

    // a Mac looks at the Mac releases only (outside the desktop program: macOS's tools are not run)
    let t = T::new("upd-mac");
    publish(&t.feed, &zip, Some(manifest(&zip)), "", None);
    let u = Updater::new(t.host.clone(), UpdaterOptions { desktop: false, platform: "macos".into(), ..t.options() });
    let s = u.check(true);
    assert_eq!((s["state"].clone(), s["latest"].clone(), s["mac"].clone()), (json!("manual"), json!("4.1.0"), json!(true)));
    let said = "Version 4.1.0 is out (updates go in by themselves in the desktop app). Download it from GitHub.";
    assert_eq!(t.notes()[0].1, said);
}

#[test]
fn three_failed_tries_wait_for_check_now() {
    let t = T::new("upd-failed");
    let zip = update_zip();
    publish(&t.feed, &zip, Some(manifest(&zip)), "", None);
    let why = "web/index.html could not be replaced (EBUSY); the files it had replaced are back";
    let failed = json!({ "version": "4.0.1", "why": why, "at": 1, "tries": 3 });
    put(&t.data(), "updates/failed.json", failed.to_string().as_bytes());
    let u = t.updater();
    let s = u.check(false);
    assert_eq!((s["state"].clone(), s["error"].clone()), (json!("error"), json!(format!("4.0.1 could not be put in: {why}"))));
    assert!(t.feed.hits("/dl/").is_empty());
    assert_eq!(u.check(true)["state"], "ready", "Check now tries again");
}

#[test]
fn it_waits_while_the_app_listens() {
    let t = T::new("upd-listening");
    let zip = update_zip();
    publish(&t.feed, &zip, Some(manifest(&zip)), "", None);
    t.host.speech.listening.store(true, SeqCst);
    let u = t.updater();
    let c = {
        let u = u.clone();
        std::thread::spawn(move || u.check(true))
    };
    wait_for("waiting", 3000, || u.status()["state"] == "waiting");
    std::thread::sleep(Duration::from_millis(200));
    assert!(t.feed.hits(&format!("/dl/{ZIP}")).is_empty(), "nothing downloaded while it listens");
    assert_eq!(u.check(true)["state"], "waiting", "a check already going: its status");
    t.host.speech.listening.store(false, SeqCst);
    assert_eq!(c.join().unwrap()["state"], "ready");
}

#[test]
fn just_opened_and_not_in_use_it_goes_in_at_once() {
    let t = T::new("upd-idle");
    let zip = update_zip();
    publish(&t.feed, &zip, Some(manifest(&zip)), "", None);
    t.idle.store(true, SeqCst);
    assert_eq!(t.updater().check(false)["state"], "ready");
    let said = "Version 4.0.1 is ready (4 files): putting it in now (the app was opened a moment ago and is not in use)";
    assert!(t.host.logged().iter().any(|l| l == said));
    assert_eq!(t.notes(), vec![("update".to_string(), "Updating to 4.0.1…".to_string(), None, 0)]);
    wait_for("the restart", 3000, || t.restarts.load(SeqCst) == 1);

    // the rule when the app gives none: opened less than 3 minutes ago, not listening, nothing on the screen
    let t = T::new("upd-idle-rule");
    publish(&t.feed, &zip, Some(manifest(&zip)), "", None);
    *t.host.screen.lock().unwrap() = json!({ "type": "verse" });
    let u = Updater::new(t.host.clone(), UpdaterOptions { idle: None, ..t.options() });
    assert_eq!(u.check(false)["state"], "ready");
    assert!(t.notes()[0].1.starts_with("Version 4.0.1 is ready."), "a verse on the screen: it waits");
    let t = T::new("upd-idle-rule2");
    publish(&t.feed, &zip, Some(manifest(&zip)), "", None);
    let u = Updater::new(t.host.clone(), UpdaterOptions { idle: None, ..t.options() });
    assert_eq!(u.check(false)["state"], "ready");
    assert_eq!(t.notes()[0].1, "Updating to 4.0.1…");
    wait_for("the restart", 3000, || t.restarts.load(SeqCst) == 1);
}

#[test]
fn turned_off_it_looks_only_when_asked() {
    let t = T::new("upd-off");
    let zip = update_zip();
    publish(&t.feed, &zip, Some(manifest(&zip)), "", None);
    t.host.set("autoUpdate", json!(false));
    let u = t.updater();
    let s = u.check(false);
    assert_eq!((s["enabled"].clone(), s["state"].clone()), (json!(false), json!("idle")));
    assert_eq!(t.feed.si.count(), 0);
    assert_eq!(u.check(true)["state"], "ready");
}

#[test]
fn it_asks_soon_after_starting_and_then_every_so_often() {
    let t = T::new("upd-timers");
    t.feed.releases(json!([release("v4.0.0", vec![], "")]));
    let u = Updater::new(t.host.clone(), UpdaterOptions { waits: Waits { first: 30, every: 300, ..Waits::default() }, ..t.options() });
    let t0 = Instant::now();
    Module::start(&u);
    wait_for("three checks", 5000, || t.feed.hits("/releases").len() >= 3);
    let at: Vec<u128> = t.feed.hits("/releases").iter().map(|h| h.at.duration_since(t0).as_millis()).collect();
    assert!(at[0] < 250 && at[1] >= 280 && at[2] >= 580, "{at:?}");
    Module::stop(&u);
    let n = t.feed.hits("/releases").len();
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(t.feed.hits("/releases").len(), n, "no more after stop");
    assert_eq!(u.status()["state"], "current");
}

fn req(method: &str, path: &str, remote: &str, outside: bool) -> Request {
    Request { method: method.into(), path: path.into(), query: vec![], headers: vec![], body: vec![], remote: remote.into(), outside }
}
fn answer(u: &Updater, r: Request) -> (u16, Value) {
    let res = u.handle(&r).expect("a route of the updater");
    let Body::Bytes(b) = res.body else { panic!("not bytes") };
    (res.status, serde_json::from_slice(&b).unwrap())
}

#[test]
fn the_three_routes() {
    let t = T::new("upd-routes");
    t.feed.releases(json!([release("v4.0.0", vec![], "")]));
    t.feed.slow.store(1500, SeqCst);
    let u = Updater::new(t.host.clone(), UpdaterOptions { waits: Waits { answer: 200, ..t.options().waits }, ..t.options() });
    let (st, s) = answer(&u, req("GET", "/api/update", "127.0.0.1", false));
    assert_eq!((st, keys(&s), s["state"].clone()), (200, STATUS_KEYS.to_vec(), json!("idle")));
    let res = u.handle(&req("GET", "/api/update", "127.0.0.1", false)).unwrap();
    assert!(res.headers.iter().any(|(k, v)| k == "Cache-Control" && v == "no-store"));

    // Check now answers within its time; the check goes on
    let t0 = Instant::now();
    let (st, s) = answer(&u, req("POST", "/api/update/check", "::1", false));
    assert!(t0.elapsed() < Duration::from_millis(1200), "{:?}", t0.elapsed());
    assert_eq!((st, s["state"].clone()), (200, json!("checking")));
    wait_for("the check", 5000, || u.status()["state"] == "current");

    // Restart now: only on this PC, and only with an update ready
    for (remote, outside) in [("192.168.1.20", false), ("127.0.0.1", true)] {
        assert_eq!(answer(&u, req("POST", "/api/update/restart", remote, outside)), (403, json!({ "error": "Only on this PC." })));
    }
    let none = answer(&u, req("POST", "/api/update/restart", "::ffff:127.0.0.1", false));
    assert_eq!(none, (409, json!({ "error": "There is no update ready." })));
    stage_by_hand(&t.data(), "4.0.1", &[("web/index.html", b"new")]);
    let u = t.updater();
    assert_eq!(answer(&u, req("POST", "/api/update/restart", "127.0.0.1", false)), (200, json!({ "ok": true })));
    wait_for("the restart", 3000, || t.restarts.load(SeqCst) == 1);
    assert!(u.handle(&req("GET", "/api/updates", "127.0.0.1", false)).is_none());
    assert!(u.handle(&req("POST", "/api/update", "127.0.0.1", false)).is_none());
}

#[cfg(windows)]
#[test]
fn an_update_that_cannot_go_in_is_put_back_and_tried_again_later() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = scratch("upd-putback");
    let data = dir.join("data");
    old_app(&dir);
    put(&dir, "web/locked.txt", b"old locked");
    let files: [(&str, &[u8]); 4] =
        [(EXE, b"new program 4.0.1"), ("web/new.js", b"new"), ("web/index.html", b"<html>new</html>"), ("web/locked.txt", b"new locked")];
    // another program holds the last file and shares it with no one
    let hold = || std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.join("web/locked.txt")).unwrap();
    for tries in 1..=2 {
        stage_by_hand(&data, "4.0.1", &files);
        let held = hold();
        assert_eq!(apply_staged(&dir, &data, "4.0.0"), None);
        drop(held);
        assert_eq!(read(&dir, EXE), b"old program 4.0.0");
        assert_eq!(read(&dir, "web/index.html"), b"<html>old</html>");
        assert!(!dir.join("web/new.js").exists());
        assert_eq!(read(&dir, "web/locked.txt"), b"old locked");
        let why = "web/locked.txt could not be replaced (EBUSY); the files it had replaced are back";
        let failed = read_json(&data.join("updates/failed.json"));
        assert_eq!(keys(&failed), ["version", "why", "at", "tries"]);
        assert_eq!((failed["version"].clone(), failed["why"].clone(), failed["tries"].clone()), (json!("4.0.1"), json!(why), json!(tries)));
        assert!(!data.join("updates/staged.json").exists() && !data.join("updates/4.0.1").exists());
        assert!(logged_at_start(&data, &format!("The update to 4.0.1 was not put in: {why}")), "{:?}", log_lines(&data));
    }
    // with nothing in the way it goes in
    stage_by_hand(&data, "4.0.1", &files);
    assert!(apply_staged(&dir, &data, "4.0.0").is_some());
    assert_eq!(read(&dir, "web/locked.txt"), b"new locked");
    assert!(!data.join("updates/failed.json").exists());
}

#[test]
fn what_cannot_or_need_not_go_in_is_left() {
    let dir = scratch("upd-left");
    let data = dir.join("data");
    old_app(&dir);
    assert_eq!(apply_staged(&dir, &data, "4.0.0"), None, "nothing waiting");
    // put in already, by hand
    stage_by_hand(&data, "4.0.0", &[(EXE, b"x")]);
    assert_eq!(apply_staged(&dir, &data, "4.0.0"), None);
    assert!(!data.join("updates/staged.json").exists() && !data.join("updates/4.0.0").exists());
    assert!(!data.join("updates/failed.json").exists());
    // a file missing, then a path out of the app's folder
    let staged = data.join("updates/staged.json");
    for (n, list) in [(1, json!([EXE, "web/missing.js"])), (2, json!(["../outside.txt"]))] {
        stage_by_hand(&data, "4.0.1", &[(EXE, b"x")]);
        let mut st = read_json(&staged);
        st["files"] = list;
        std::fs::write(&staged, st.to_string()).unwrap();
        assert_eq!(apply_staged(&dir, &data, "4.0.0"), None);
        let failed = read_json(&data.join("updates/failed.json"));
        assert_eq!((failed["why"].clone(), failed["tries"].clone()), (json!("the downloaded files are not all there"), json!(n)));
    }
    // the developer's own folder
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    stage_by_hand(&data, "4.0.1", &[(EXE, b"x")]);
    assert_eq!(apply_staged(&dir, &data, "4.0.0"), None);
    let failed = read_json(&data.join("updates/failed.json"));
    assert_eq!((failed["why"].clone(), failed["tries"].clone()), (json!("this folder is a git checkout"), json!(3)));
    assert_eq!(read(&dir, EXE), b"old program 4.0.0");
}

/// Not a test by itself: `the_running_program_is_moved_aside_and_removed_later` runs a copy of this test program with
/// only this, so that a program file is in use while an update goes in. It runs until its stop file appears (30 s at
/// most).
#[test]
#[ignore]
fn helper_keeps_running() {
    let Ok(stop) = std::env::var("ACA_UPDATER_TEST_STOP") else { return };
    let _ = std::fs::write(format!("{stop}.started"), b"");
    let t = Instant::now();
    while !Path::new(&stop).exists() && t.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(windows)]
#[test]
fn the_running_program_is_moved_aside_and_removed_later() {
    let dir = scratch("upd-running");
    let data = dir.join("data");
    let exe = dir.join(EXE);
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    put(&dir, "web/index.html", b"old");
    let stop = dir.join("stop");
    let mut child = std::process::Command::new(&exe)
        .args(["helper_keeps_running", "--exact", "--ignored", "--test-threads=1"])
        .env("ACA_UPDATER_TEST_STOP", &stop)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    wait_for("the program to run", 20_000, || dir.join("stop.started").exists());
    assert!(std::fs::OpenOptions::new().write(true).open(&exe).is_err(), "a running program can't be written to");

    stage_by_hand(&data, "4.0.1", &[(EXE, b"new program 4.0.1"), ("web/index.html", b"new")]);
    let a = apply_staged(&dir, &data, "4.0.0");
    assert!(a.is_some(), "{:?}", log_lines(&data));
    assert_eq!(read(&dir, EXE), b"new program 4.0.1");
    assert_eq!(read(&dir, "web/index.html"), b"new");
    let aside = dir.join(format!("{EXE}.old"));
    assert!(aside.exists(), "the old program, moved aside");
    assert_eq!(read_json(&data.join("updates/leftovers.json")), json!([format!("{EXE}.old")]));
    let kept = std::fs::metadata(data.join("updates/before-4.0.1").join(EXE)).unwrap().len();
    assert_eq!(kept, std::fs::metadata(&aside).unwrap().len(), "and kept in the backup");

    // while it still runs it stays (the next start tries again)
    remove_leftovers(&dir, &data);
    assert!(aside.exists() && data.join("updates/leftovers.json").exists());
    std::fs::write(&stop, b"").unwrap();
    let _ = child.wait();
    wait_for("the old program removed", 10_000, || {
        remove_leftovers(&dir, &data);
        !aside.exists()
    });
    assert!(!data.join("updates/leftovers.json").exists());
}

#[test]
fn leftovers_are_removed_soon_after_the_new_version_starts() {
    let dir = scratch("upd-leftovers");
    let data = dir.join("data");
    put(&dir, "engine/lib.dll.old", b"old");
    put(&dir, "web/index.html", b"not one of ours");
    put(&data, "updates/leftovers.json", json!(["engine/lib.dll.old", "web/index.html"]).to_string().as_bytes());
    let opts = UpdaterOptions {
        desktop: true,
        platform: "windows".into(),
        api: "http://127.0.0.1:9".into(),
        waits: Waits { aside: 50, ..Waits::default() },
        ..UpdaterOptions::default()
    };
    let _u = Updater::new(host_at(&dir, "4.0.1"), opts);
    wait_for("the leftover removed", 3000, || !dir.join("engine/lib.dll.old").exists());
    wait_for("the list removed", 3000, || !data.join("updates/leftovers.json").exists());
    assert!(dir.join("web/index.html").exists(), "only what the updater moved aside");
}

#[test]
fn pure_functions_answer_as_the_javascript_did() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/updater_js.json");
    let j: Value = serde_json::from_slice(&std::fs::read(path).expect("node crates/net/tests/js/dump_updater.js")).unwrap();
    let mut differ = vec![];
    for c in j["newer"].as_array().unwrap() {
        let (a, b, want) = (c[0].as_str().unwrap(), c[1].as_str().unwrap(), c[2].as_bool().unwrap());
        if newer(a, b) != want {
            differ.push(format!("newer({a:?}, {b:?}) should be {want}"));
        }
    }
    for c in j["safeRel"].as_array().unwrap() {
        let (name, want) = (c[0].as_str().unwrap(), c[1].as_str());
        if safe_rel(name).as_deref() != want {
            differ.push(format!("safeRel({name:?}) should be {want:?}"));
        }
    }
    let mut zips = 0;
    for c in j["unzip"].as_array().unwrap() {
        let (label, zip) = (c["label"].as_str().unwrap(), unhex(c["zip"].as_str().unwrap()));
        match (unzip(&zip), c["error"].as_str()) {
            (Err(e), Some(want)) => {
                // (zlib's own words are not copied: only that it failed)
                if e != want && !c["zlibError"].as_bool().unwrap() {
                    differ.push(format!("{label}: {e:?} should be {want:?}"));
                }
            }
            (Ok(files), None) => {
                let want: Vec<(String, Vec<u8>)> = c["files"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|f| (f[0].as_str().unwrap().to_string(), unhex(f[1].as_str().unwrap())))
                    .collect();
                let got: Vec<(String, Vec<u8>)> = files.into_iter().map(|e| (e.name, e.data)).collect();
                if got != want {
                    differ.push(format!("{label}: the files differ"));
                }
            }
            (got, want) => differ.push(format!("{label}: {:?} should be {want:?}", got.map(|f| f.len()))),
        }
        zips += 1;
    }
    for c in j["crc"].as_array().unwrap() {
        assert_eq!(crc32(&unhex(c[0].as_str().unwrap())) as u64, c[1].as_u64().unwrap());
    }
    assert!(zips >= 15 && j["newer"].as_array().unwrap().len() > 800);
    assert!(differ.is_empty(), "{} differ:\n{}", differ.len(), differ.join("\n"));
}

#[test]
fn a_zip_made_here_reads_back() {
    let entries: Vec<(String, Vec<u8>)> = (0..40)
        .map(|i| (format!("web/f{i}.txt"), format!("line {i} ").repeat(i * 50).into_bytes()))
        .collect();
    let list: Vec<(&str, &[u8], bool)> = entries.iter().enumerate().map(|(i, (n, d))| (n.as_str(), d.as_slice(), i % 2 == 0)).collect();
    let got = unzip(&make_zip(&list)).unwrap();
    assert_eq!(got.len(), 40);
    for (e, (n, d)) in got.iter().zip(&entries) {
        assert_eq!((&e.name, &e.data), (n, d));
    }
    let mut seen = 0;
    let stop = unzip_each(&make_zip(&list), |_, _| {
        seen += 1;
        if seen == 3 { Err("stopped".into()) } else { Ok(()) }
    });
    assert_eq!((stop, seen), (Err("stopped".to_string()), 3));
}

/// On a Mac (GitHub's): the whole new app downloaded, unpacked and looked at with macOS's own tools, then put in the
/// running one's place. Only the developer's signature and Apple's word on it are stood in for: these apps are signed
/// "ad hoc".
#[cfg(target_os = "macos")]
#[test]
fn a_mac_takes_a_new_app() {
    let tool = |cmd: &str, args: &[&std::ffi::OsStr]| assert!(std::process::Command::new(cmd).args(args).status().unwrap().success(), "{cmd} {args:?}");
    let made = |dir: &Path, version: &str| {
        let app = dir.join("Arabic Church Assistant.app");
        let info = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleExecutable</key><string>Arabic Church Assistant</string>\
             <key>CFBundleIdentifier</key><string>io.github.samehfaragallah.arabicchurchassistant</string><key>CFBundlePackageType</key><string>APPL</string>\
             <key>CFBundleShortVersionString</key><string>{version}</string><key>LSMinimumSystemVersion</key><string>11.0</string></dict></plist>"
        );
        put(&app, "Contents/Info.plist", info.as_bytes());
        put(&app, "Contents/Resources/app/web/index.html", version.as_bytes());
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::copy("/bin/echo", app.join("Contents/MacOS/Arabic Church Assistant")).unwrap();
        tool("/usr/bin/codesign", &["--force".as_ref(), "--sign".as_ref(), "-".as_ref(), app.as_ref()]);
        app
    };
    let page_of = |app: &Path| String::from_utf8(read(app, "Contents/Resources/app/web/index.html")).unwrap();
    for (name, spoilt) in [("upd-mac-app", false), ("upd-mac-spoilt", true)] {
        let t = T::new(name);
        let app = made(&t.dir.join("Applications"), "4.0.0");
        let new = made(&t.dir.join("new"), "4.1.0");
        if spoilt {
            put(&new, "Contents/Resources/app/web/index.html", b"changed after it was signed");
        }
        let zip = t.dir.join("new.zip");
        tool("/usr/bin/ditto", &["-c".as_ref(), "-k".as_ref(), "--sequesterRsrc".as_ref(), "--keepParent".as_ref(), new.as_ref(), zip.as_ref()]);
        let zip = std::fs::read(zip).unwrap();
        let names = ["Arabic-Church-Assistant-4.1.0-macOS-AppleSilicon.zip", "Arabic-Church-Assistant-4.1.0-macOS-Intel.zip"];
        names.iter().for_each(|n| t.feed.file(n, 200, zip.clone()));
        let notes: String = names.iter().map(|n| format!("`{n}`: `{}`\n", sha(&zip))).collect();
        t.feed.releases(json!([release("v4.1.0-mac", names.iter().map(|n| asset(n, zip.len())).collect(), &notes), release("v4.2.0", vec![], "")]));
        let mut host = Arc::try_unwrap(TestHost::new(&t.dir)).ok().expect("one owner");
        host.root = app.join("Contents/Resources/app");
        let root = host.root.clone();
        let run: RunFn = Arc::new(|cmd, args, ms| match cmd {
            "/usr/sbin/spctl" => CmdOut::default(),
            _ => {
                let mut r = run_cmd(cmd, args, ms);
                if args.iter().any(|a| a == "-dv") {
                    r.err.push_str("\nTeamIdentifier=TESTTEAM\n");
                }
                r
            }
        });
        let u = Updater::new(Arc::new(host), UpdaterOptions { platform: "macos".into(), bundle: Some(app.clone()), run: Some(run), ..t.options() });
        let s = u.check(true);
        if spoilt {
            assert!(s["state"] == "error" && s["error"].as_str().unwrap().starts_with("macOS says the new app's signature is not right"), "{s}");
            assert!(!mac_staged(&t.data(), "4.0.0") && page_of(&app) == "4.0.0");
            continue;
        }
        assert_eq!((s["state"].clone(), s["ready"].clone(), s["canApply"].clone()), (json!("ready"), json!("4.1.0"), json!(true)), "{s}");
        assert_eq!(t.notes().last().map(|n| n.2.clone()), Some(Some(json!({ "label": "Update now", "post": "/api/update/restart" }))));
        assert!(mac_staged(&t.data(), "4.0.0") && !mac_staged(&t.data(), "4.1.0"));
        // as the app closes
        assert_eq!(apply_staged_mac(&root, &t.data(), "4.0.0", Some(&app)), Some(Applied { from: "4.0.0".into(), to: "4.1.0".into(), relaunch: true }));
        assert_eq!(page_of(&app), "4.1.0");
        assert_eq!(read(&t.data(), "updates/before-4.1.0/Contents/Resources/app/web/index.html"), b"4.0.0", "the old one is kept until the new one has started");
        assert!(!mac_staged(&t.data(), "4.0.0"));
        tool("/usr/bin/codesign", &["--verify".as_ref(), "--deep".as_ref(), "--strict".as_ref(), app.as_ref()]);
    }
}

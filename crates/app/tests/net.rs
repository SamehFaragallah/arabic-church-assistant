//! aca-net joined into the program, every service a stand-in on 127.0.0.1: an update found, staged and put in at the
//! next start (the program starting itself again); ideas and problems to the developer's server; the tunnel on and off
//! with a stand-in cloudflared; a viewer's English through a stand-in translator; quitting with all of it running; the
//! program as the reports' sender; `--offline` and the three things the browser walk saw (crates/app/QA.md).
mod common;
use aca_app::{NetServices, SpeechChoice};
use common::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

fn next_version() -> String {
    let v: Vec<u64> = aca_server::VERSION.split('.').map(|x| x.parse().unwrap_or(0)).collect();
    format!("{}.{}.{}", v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(0), v.get(2).copied().unwrap_or(0) + 1)
}

fn settings_file(data: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(data.join("settings.json")).unwrap_or_default()).unwrap_or(Value::Null)
}

/// A scratch data folder whose settings.json has these on top of the scratch ones.
fn scratch_with(name: &str, more: Value) -> PathBuf {
    let d = scratch(name);
    let mut s = settings_file(&d);
    for (k, v) in more.as_object().cloned().unwrap_or_default() {
        s[k] = v;
    }
    std::fs::write(d.join("settings.json"), s.to_string()).expect("settings.json");
    d
}

/// A program started by a test: stopped by force if the test ends first.
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
fn ended_within(c: &mut Child, secs: f64) -> Option<i32> {
    let mut code = None;
    until(secs, || match c.try_wait() {
        Ok(Some(s)) => {
            code = Some(s.code().unwrap_or(-1));
            true
        }
        _ => false,
    });
    code
}

/// The port of the program running on a data folder (its running.json), and its pid.
fn running(data: &Path) -> Option<(u16, u32)> {
    let j: Value = serde_json::from_str(&std::fs::read_to_string(data.join("running.json")).ok()?).ok()?;
    Some((j["port"].as_u64()? as u16, j["pid"].as_u64()? as u32))
}

fn kill_pid(pid: u32) {
    let _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

// (Windows' way, file by file; a Mac takes a whole new app: crates/net/tests/updater.rs)
#[cfg(windows)]
#[test]
fn an_update_is_found_staged_then_put_in_as_the_program_starts_again() {
    let v = next_version();
    let zip = zip_stored(&[("web/update-check.txt", v.as_bytes())]);
    let sha: String = Sha256::digest(&zip).iter().map(|b| format!("{b:02x}")).collect();
    let (zname, jname) = (format!("Arabic-Church-Assistant-{v}-Update.zip"), format!("Arabic-Church-Assistant-{v}-Update.json"));
    let (z, vv, zn, jn) = (zip.clone(), v.clone(), zname.clone(), jname.clone());
    let github = stand_in(move |g, base| {
        if g.path == format!("/repos/{}/releases", aca_net::updater::REPO) {
            Reply::json(&json!([{ "tag_name": format!("v{vv}"), "draft": false, "prerelease": false, "body": "",
                "html_url": format!("{base}/release"), "assets": [
                    { "name": jn, "size": 120, "browser_download_url": format!("{base}/dl/{jn}") },
                    { "name": zn, "size": z.len(), "browser_download_url": format!("{base}/dl/{zn}") }] }]))
        } else if g.path == format!("/dl/{jn}") {
            Reply::json(&json!({ "version": vv, "zip": zn, "size": z.len(), "sha256": sha, "from": aca_server::VERSION }))
        } else if g.path == format!("/dl/{zn}") {
            Reply::bytes(z.clone())
        } else {
            Reply::status(404, &json!({}))
        }
    });
    // an app folder of its own (not a build folder) holding the program, and a data folder
    let root = scratch("update-root");
    let _ = std::fs::remove_file(root.join("settings.json"));
    let prog = root.join(exe().file_name().expect("name"));
    if std::fs::hard_link(exe(), &prog).is_err() {
        std::fs::copy(exe(), &prog).expect("the program copied");
    }
    let data = scratch("update-data");
    let net = internet();
    let mut o = options(&data, &net, SpeechChoice::Off);
    o.folders.root = root.clone();
    (o.desktop, o.updates) = (true, true);
    o.net = NetServices::all_at(&github.base);
    o.net.sender = Some(exe());
    let b = start(o);
    let port = b.ports.port;
    let ev = events(port);
    // Check now (Settings): found, downloaded, checked, unpacked in data\updates; the notice with its button
    let u = post(port, "/api/update/check", &json!({})).json();
    assert_eq!((u["state"].as_str(), u["ready"].as_str(), u["canApply"].as_bool()), (Some("ready"), Some(v.as_str()), Some(true)), "{u}");
    let n = ev.wait("notice", 5.0, |n| n["key"] == json!("update")).expect("the update's notice");
    assert_eq!(n["message"], json!(format!("Version {v} is ready. It goes in the next time the app opens.")));
    assert_eq!(n["action"], json!({ "label": "Restart now", "post": "/api/update/restart" }));
    let staged: Value = serde_json::from_str(&std::fs::read_to_string(data.join("updates").join("staged.json")).expect("staged.json")).expect("json");
    assert_eq!((staged["version"].as_str(), staged["files"].clone()), (Some(v.as_str()), json!(["web/update-check.txt"])));
    assert!(data.join("updates").join(&v).join("files").join("web").join("update-check.txt").is_file());
    assert_eq!(get(port, "/api/update").json()["state"], json!("ready"));
    // Restart now: the app closes (and main starts it again)
    assert_eq!(call(port, "POST", "/api/update/restart", None, &[]).status, 200);
    assert_eq!(b.quit_asked(Duration::from_secs(5)).as_deref(), Some("restarting to put the update in"));
    assert!(b.restart_asked());
    b.stop();
    assert!(log_text(&data).contains("Restarting to put the update in."));
    // the program starts: the update goes in before anything else, and it starts itself again on the new files
    let out = std::fs::File::create(data.join("program-out.txt")).expect("out");
    let args = ["--headless", "--root", &root.to_string_lossy(), "--data", &data.to_string_lossy(), "--port", "0", "--host", "127.0.0.1", "--offline", "--speech", "off"];
    let mut first = Running(Command::new(&prog).args(args).stdout(Stdio::from(out.try_clone().expect("out"))).stderr(Stdio::from(out)).spawn().expect("started"));
    let first_pid = first.0.id();
    assert_eq!(ended_within(&mut first.0, 30.0), Some(0), "the first program ends once the update is in");
    let mut again = None;
    let started = until(60.0, || {
        again = running(&data).filter(|(_, pid)| *pid != first_pid);
        again.is_some()
    });
    let (port2, pid2) = again.unwrap_or((0, 0));
    let check = std::panic::catch_unwind(|| {
        assert!(started, "the program did not start again: {}", std::fs::read_to_string(data.join("program-out.txt")).unwrap_or_default());
        assert_eq!(std::fs::read_to_string(root.join("web").join("update-check.txt")).ok().as_deref(), Some(v.as_str()));
        let applied: Value = serde_json::from_str(&std::fs::read_to_string(data.join("updates").join("applied.json")).expect("applied.json")).expect("json");
        assert_eq!((applied["from"].as_str(), applied["to"].as_str()), (Some(aca_server::VERSION), Some(v.as_str())));
        assert!(!data.join("updates").join("staged.json").exists());
        assert!(log_text(&data).contains(&format!("Updated from {} to {v} (1 files)", aca_server::VERSION)), "{}", log_text(&data));
        assert_eq!(get(port2, "/api/status").status, 200);
        assert_eq!(call(port2, "POST", "/api/app/quit", None, &[("x-aca-app", "1")]).status, 200);
        assert!(until(20.0, || running(&data).is_none()), "the program started again did not quit");
    });
    if running(&data).is_some_and(|(_, p)| p == pid2) {
        kill_pid(pid2);
    }
    if let Err(e) = check {
        std::panic::resume_unwind(e);
    }
}

#[test]
fn ideas_and_problems_reach_the_developers_server() {
    let dev = stand_in(|g, _| {
        if g.method == "POST" && g.path == "/aca/feedback" {
            if g.json()["text"] == json!("refused") {
                return Reply::status(422, &json!({ "detail": "That email address is not taken here." }));
            }
            return Reply::json(&json!({ "ok": true }));
        }
        Reply::status(404, &json!({}))
    });
    let (data, net) = (scratch("feedback"), internet());
    let mut o = options(&data, &net, SpeechChoice::Off);
    o.net = NetServices::all_at(&dev.base);
    o.net.sender = Some(exe());
    let b = start(o);
    let port = b.ports.port;
    // as Settings -> Ideas and problems sends it (the page showed "HTTP 404" before)
    let a = post(port, "/api/feedback", &json!({ "kind": "idea", "text": "  A bigger font for the hymns  ", "email": "someone@example.com" }));
    assert_eq!((a.status, a.json()), (200, json!({ "ok": true })));
    let got = dev.got();
    assert_eq!(got.len(), 1);
    let (g, j) = (&got[0], got[0].json());
    assert_eq!(g.header("x-aca-key"), Some("aca-reports-1"));
    assert_eq!((j["kind"].as_str(), j["text"].as_str(), j["email"].as_str()), (Some("idea"), Some("A bigger font for the hymns"), Some("someone@example.com")));
    assert_eq!((j["app"]["version"].as_str(), j["app"]["desktop"].as_bool()), (Some(aca_server::VERSION), Some(false)));
    assert!(j["app"]["install"].as_str().is_some_and(|i| i.len() == 16), "{j}");
    // refused there: its own words
    let a = post(port, "/api/feedback", &json!({ "kind": "problem", "text": "refused", "email": "someone@example.com" }));
    assert_eq!((a.status, a.json()["error"].as_str()), (502, Some("That email address is not taken here.")));
    // not sent at all
    let a = post(port, "/api/feedback", &json!({ "kind": "problem", "text": "", "email": "someone@example.com" }));
    assert_eq!((a.status, a.json()["error"].as_str()), (400, Some("Write what happened, or your idea.")));
    let a = post(port, "/api/feedback", &json!({ "kind": "problem", "text": "x", "email": "someone" }));
    assert_eq!((a.status, a.json()["error"].as_str()), (400, Some("Write your email address, so the developer can answer.")));
    assert_eq!(dev.got().len(), 2);
    b.stop();
    assert!(log_text(&data).contains("Sent an idea to the developer (27 letters)."), "{}", log_text(&data));
}

#[test]
fn the_tunnel_on_and_off_with_a_stand_in_cloudflared() {
    let (data, net) = (scratch("tunnel"), internet());
    let w = watch_cloudflared(&data.join("tools"));
    let mut o = options(&data, &net, SpeechChoice::Off);
    o.tunnel = true;
    o.net.cloudflared = Some(fake_cloudflared());
    let b = start(o);
    let (port, tport) = (b.ports.port, b.ports.tunnel_port.expect("the tunnel's port"));
    let ev = events(port);
    // From any network, on (the page showed "Unexpected token 'N'… is not valid JSON" before)
    let st = post(port, "/api/tunnel", &json!({ "action": "start" })).json();
    assert_eq!(st["state"], json!("on"), "{st}");
    let url = st["url"].as_str().unwrap_or("").to_string();
    assert!(url.starts_with("https://quiet-river-") && url.contains(".trycloudflare.com/remote#"), "{url}");
    assert_eq!(get(port, "/api/tunnel").json()["url"], json!(url));
    assert_eq!(settings_file(&data)["remoteTunnel"], json!(true));
    assert!(ev.wait("tunnel", 5.0, |t| t["state"] == json!("on")).is_some());
    let lines = w.lines.lock().unwrap().clone();
    assert!(lines.iter().any(|l| l == &format!("arg http://127.0.0.1:{tport}")), "cloudflared sends to the tunnel's own port: {lines:?}");
    // the link's code is the one the server's tunnel port takes
    let code = url.split("#t=").nth(1).unwrap_or("").to_string();
    assert!(!code.is_empty() && b.net.tunnel.is_token(&code));
    // and off: cloudflared stopped
    let st = post(port, "/api/tunnel", &json!({ "action": "stop" })).json();
    assert_eq!((st["state"].as_str(), st["url"].clone()), (Some("off"), Value::Null), "{st}");
    assert!(w.ended_within(10.0), "cloudflared still running");
    assert_eq!(settings_file(&data)["remoteTunnel"], json!(false));
    assert!(ev.wait("tunnel", 5.0, |t| t["state"] == json!("off")).is_some());
    // only from this computer
    assert_eq!(call(port, "GET", "/api/tunnel", None, &[]).status, 200);
    b.stop();
}

/// Google's answer to two lines sent numbered: the English with the numbers kept, then how the words sound.
fn google_answer() -> Reply {
    Reply::json(&json!([[["[1] The Lord is my shepherd ", "[1] الرب راعي "], ["[2] I shall not want", "[2] فلا يعوزني شيء"],
        [null, null, null, "[1] alrab raei [2] fala yuezini shay'"]]]))
}

/// The tunnel opens by itself some seconds after the start (26 Dec 2026), with the cloudflared that comes with the app: the
/// links are there at once when they are asked for, and until then lead to nothing; the phone remote stays off.
#[test]
fn the_tunnel_is_there_from_the_start() {
    let (data, net) = (scratch("tunnel-start"), internet());
    let w = watch_cloudflared(&data.join("tools"));
    let mut o = options(&data, &net, SpeechChoice::Off);
    o.tunnel = true;
    o.net.cloudflared = Some(fake_cloudflared());
    o.net.tunnel_at_start = true;
    let b = start(o);
    let (port, tport) = (b.ports.port, b.ports.tunnel_port.expect("the tunnel's port"));
    let ev = events(port);
    assert!(ev.wait("tunnel", 20.0, |t| t["state"] == json!("on")).is_some(), "nobody asked for it, and it is open");
    assert_eq!(get(port, "/api/tunnel").json()["state"], json!("off"));
    assert_eq!((get(port, "/api/mic/link").json()["state"].clone(), get(port, "/api/pictures/link").json()["state"].clone()), (json!("off"), json!("off")));
    assert_eq!(get(tport, "/api/mic/hello?c=").status, 403);
    post(port, "/api/mic/link", &json!({ "action": "open" }));
    assert!(until(2.0, || get(port, "/api/mic/link").json()["state"] == json!("on")), "at once");
    let url = get(port, "/api/mic/link").json()["url"].as_str().expect("its address").to_string();
    let code = url.split_once("/mic#").expect("/mic#…").1.to_string();
    assert_eq!(get(tport, &format!("/api/mic/hello?c={code}")).json(), json!({ "ok": true, "busy": false }));
    assert!(get(tport, "/mic").text().contains("Use this phone’s microphone"));
    // its code opens nothing else, and the remote is still off
    assert_eq!(get(tport, &format!("/api/pictures/hello?c={code}")).status, 403);
    assert_eq!(call(tport, "POST", "/api/remote", Some(json!({ "pin": code, "action": "state" }).to_string().as_bytes()), &[]).status, 403);
    b.stop();
    assert!(w.ended_within(10.0), "cloudflared still running");
}

/// The Images tab is opened, and a phone adds a picture over the tunnel (24 Dec 2026): the whole way, with a stand-in for
/// cloudflared; the phone remote stays off.
#[test]
fn a_phone_adds_a_picture_over_the_tunnel() {
    let (data, net) = (scratch("add-pictures"), internet());
    let w = watch_cloudflared(&data.join("tools"));
    let mut o = options(&data, &net, SpeechChoice::Off);
    o.tunnel = true;
    o.net.cloudflared = Some(fake_cloudflared());
    let b = start(o);
    let (port, tport) = (b.ports.port, b.ports.tunnel_port.expect("the tunnel's port"));
    let ev = events(port);
    assert_eq!(get(port, "/api/pictures/link").json()["state"], json!("off"), "not opened by itself");
    let l = post(port, "/api/pictures/link", &json!({ "action": "open" })).json();
    assert_eq!(l["state"], json!("starting"), "answered at once: {l}");
    assert!(ev.wait("tunnel", 20.0, |t| t["state"] == json!("on")).is_some());
    assert!(until(5.0, || get(port, "/api/pictures/link").json()["state"] == json!("on")));
    let url = get(port, "/api/pictures/link").json()["url"].as_str().unwrap_or("").to_string();
    let (at, code) = url.split_once('#').unwrap_or(("", ""));
    assert!(at.starts_with("https://quiet-river-") && at.ends_with(".trycloudflare.com/add") && code.len() == 16, "{url}");
    // what cloudflared passes on from the phone
    assert_eq!(get(tport, "/add").status, 200);
    // (one point, red)
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0\x90wS\xde\0\0\0\x0cIDATx\x9cc8!'\x07\0\x02\xb6\x01\x054\xa6u\xaa\0\0\0\0IEND\xaeB`\x82".to_vec();
    let add = |c: &str| call(tport, "POST", &format!("/api/pictures/add?c={c}"), Some(&png), &[("x-file-name", "A%20photo.png"), ("Content-Type", "image/png")]);
    assert_eq!(add("not-the-code").status, 403);
    assert_eq!(add(code).json()["name"], json!("A photo.png"));
    assert!(ev.wait("images", 5.0, |i| i["images"][0]["name"] == json!("A photo.png")).is_some(), "the consoles are told");
    // the phone remote was not asked for: off, its page and the viewer nowhere, and off at the next start
    assert_eq!(get(port, "/api/tunnel").json(), json!({ "state": "off", "message": "", "url": null }));
    assert_eq!((get(tport, "/remote").status, get(tport, "/viewer").status), (404, 404));
    assert_ne!(settings_file(&data)["remoteTunnel"], json!(true));
    // turned on in Settings and off again: the pictures' link stays as it is, one cloudflared for both
    let on = post(port, "/api/tunnel", &json!({ "action": "start" })).json();
    assert!(on["url"].as_str().is_some_and(|u| u.starts_with(at.trim_end_matches("/add"))), "{on}");
    assert_eq!(get(tport, "/remote").status, 200);
    post(port, "/api/tunnel", &json!({ "action": "stop" }));
    assert_eq!(get(port, "/api/pictures/link").json()["url"], json!(url));
    assert_eq!((add(code).status, get(tport, "/remote").status), (200, 404));
    assert_eq!(w.lines.lock().unwrap().iter().filter(|l| *l == "ready").count(), 1);
    // the app closes: cloudflared with it
    b.stop();
    assert!(w.ended_within(10.0), "cloudflared still running");
    assert!(log_text(&data).contains("Picture added: A photo.png (from a phone)"), "{}", log_text(&data));
}

#[test]
fn a_viewer_gets_the_screen_in_english_through_the_translator() {
    let google = stand_in(|g, _| if g.path == "/translate_a/single" { google_answer() } else { Reply::status(404, &json!({})) });
    let (data, net) = (scratch("translate"), internet());
    let mut o = options(&data, &net, SpeechChoice::Off);
    o.net = NetServices::all_at(&google.base);
    o.net.sender = Some(exe());
    let b = start(o);
    let port = b.ports.port;
    let lines = ["الرب راعي", "فلا يعوزني شيء"];
    assert_eq!(post(port, "/api/lyrics/show", &json!({ "id": 7, "title": "Psalm 23", "slide": 0, "total": 1, "lines": lines, "next": [] })).status, 200);
    let ask = || post(port, "/api/viewer", &json!({ "action": "screen-text", "translate": true, "lang": "en" })).json();
    let j = ask();
    let tr = &j["screenText"]["translated"];
    assert_eq!((tr[0]["text"].as_str(), tr[0]["en"].as_str()), (Some(lines[0]), Some("The Lord is my shepherd")), "{j}");
    assert_eq!((tr[1]["text"].as_str(), tr[1]["en"].as_str()), (Some(lines[1]), Some("I shall not want")), "{j}");
    assert!(tr[0]["roman"].as_str().is_some_and(|r| !r.is_empty()), "{j}");
    let got = google.got();
    assert_eq!(got.len(), 1);
    assert!(got[0].target.contains("tl=en") && got[0].target.contains("q=%5B1%5D%20"), "{}", got[0].target);
    // a second viewer: kept, Google not asked again
    assert_eq!(ask()["screenText"]["translated"], *tr);
    assert_eq!(google.got().len(), 1);
    b.stop();
    // kept on disk as the app closes (Translator::flush)
    let kept = std::fs::read_to_string(data.join("translate-cache.json")).unwrap_or_default();
    assert!(kept.contains("The Lord is my shepherd"), "{kept}");
}

#[test]
fn quitting_cleanly_with_everything_running() {
    let world = stand_in(|g, _| {
        if g.path == format!("/repos/{}/releases", aca_net::updater::REPO) {
            // (the newest release is this version: nothing to get)
            Reply::json(&json!([{ "tag_name": format!("v{}", aca_server::VERSION), "draft": false, "prerelease": false, "assets": [] }]))
        } else if g.path == "/translate_a/single" {
            google_answer()
        } else {
            Reply::status(404, &json!({}))
        }
    });
    let data = scratch_with("quit-all", json!({ "sendReports": true, "autoUpdate": true, "remoteTunnel": true }));
    let w = watch_cloudflared(&data.join("tools"));
    let net = internet();
    let mut o = options(&data, &net, SpeechChoice::Off);
    o.tunnel = true;
    o.net = NetServices::all_at(&world.base);
    o.net.sender = Some(exe());
    o.net.cloudflared = Some(fake_cloudflared());
    let b = start(o);
    let port = b.ports.port;
    // the tunnel opens by itself 5 s after the start (it was on); GitHub is asked 8 s after
    assert!(until(25.0, || get(port, "/api/tunnel").json()["state"] == json!("on")), "the tunnel did not open by itself");
    assert!(until(25.0, || get(port, "/api/update").json()["state"] == json!("current")), "{}", get(port, "/api/update").text());
    // a phone translating
    post(port, "/api/lyrics/show", &json!({ "id": 7, "title": "Psalm 23", "slide": 0, "total": 1, "lines": ["الرب راعي", "فلا يعوزني شيء"], "next": [] }));
    let j = post(port, "/api/viewer", &json!({ "action": "screen-text", "translate": true, "lang": "en" })).json();
    assert_eq!(j["screenText"]["translated"][1]["en"], json!("I shall not want"), "{j}");
    // quit, as the program is told from this computer
    assert_eq!(call(port, "POST", "/api/app/quit", None, &[("x-aca-app", "1")]).status, 200);
    assert!(b.quit_asked(Duration::from_secs(2)).is_some());
    b.stop();
    // cloudflared stopped, the reports' last sender started (it waits for this program, then ends), translations kept
    assert!(w.ended_within(10.0), "cloudflared still running");
    assert!(data.join("reports").join("app-info.json").is_file(), "reporter.closing did not start the sender");
    assert!(std::fs::read_to_string(data.join("translate-cache.json")).unwrap_or_default().contains("I shall not want"));
    assert!(!data.join("running.json").exists());
    assert_eq!(settings_file(&data)["remoteTunnel"], json!(true), "the tunnel opens again with the app");
    let log = log_text(&data);
    assert!(log.contains("Arabic Church Assistant is closing.") && !log.contains("panicked"), "{log}");
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err() || get(port, "/api/status").status == 0);
    // the sender (this program with --send-reports) runs, waits for this process (at most 20 s), finds nothing, ends
    let lock = data.join("reports").join("sender.lock");
    assert!(until(10.0, || lock.exists()), "the sender did not run");
    assert!(until(40.0, || !lock.exists()), "the sender did not end");
}

#[test]
fn the_program_sends_reports_first_thing_and_offline_answers_the_pages() {
    // the reports' sender: nothing opened (no lock, no port), nothing waiting: it ends at once
    let data = scratch("sender");
    let st = Command::new(exe()).arg("--send-reports").arg(&data).arg("--settings").arg(data.join("settings.json"))
        .args(["--base", "http://127.0.0.1:9", "--port", "0"]).output().expect("ran");
    assert_eq!(st.status.code(), Some(0), "{}", String::from_utf8_lossy(&st.stderr));
    assert!(st.stdout.is_empty() && !data.join("running.json").exists() && !data.join("running.lock").exists());
    // without its folders: the sender's own answer (2), not the program's usage
    let st = Command::new(exe()).arg("--send-reports").output().expect("ran");
    assert_eq!(st.status.code(), Some(2));
    assert!(!String::from_utf8_lossy(&st.stderr).contains("Use:"));
    // the program --offline: what the browser walk saw (QA.md) answers as the pages want, and nothing is reached
    let data = scratch("offline");
    let out = std::fs::File::create(data.join("program-out.txt")).expect("out");
    let mut p = Running(Command::new(exe()).arg("--headless").arg("--data").arg(&data)
        .args(["--port", "0", "--host", "127.0.0.1", "--offline", "--speech", "off"])
        .stdout(Stdio::from(out.try_clone().expect("out"))).stderr(Stdio::from(out)).spawn().expect("started"));
    assert!(until(60.0, || running(&data).is_some()), "{}", std::fs::read_to_string(data.join("program-out.txt")).unwrap_or_default());
    let (port, _) = running(&data).unwrap_or((0, 0));
    let u = get(port, "/api/update").json();
    assert!(u["state"].is_string() && u["canApply"] == json!(false), "{u}");
    let t0 = std::time::Instant::now();
    let u = post(port, "/api/update/check", &json!({})).json();
    assert_eq!((u["state"].as_str(), u["error"].as_str()), (Some("error"), Some("ECONNREFUSED")), "{u}");
    assert!(t0.elapsed() < Duration::from_secs(9));
    let t = post(port, "/api/tunnel", &json!({ "action": "start" })).json();
    assert_eq!((t["state"].as_str(), t["message"].as_str()), (Some("error"), Some("Not opened: Arabic Church Assistant was started with --offline.")));
    assert_eq!(settings_file(&data)["remoteTunnel"], json!(false));
    let f = post(port, "/api/feedback", &json!({ "kind": "idea", "text": "x", "email": "someone@example.com" }));
    assert_eq!((f.status, f.json()["error"].as_str()), (502, Some("The developer's server could not be reached. Is this PC on the internet?")));
    let r = get(port, "/api/reports").json();
    assert_eq!((r["sending"].as_bool(), r["listening"].as_bool()), (Some(false), Some(false)), "{r}");
    assert_eq!(call(port, "POST", "/api/app/quit", None, &[("x-aca-app", "1")]).status, 200);
    assert_eq!(ended_within(&mut p.0, 20.0), Some(0));
    let log = log_text(&data);
    assert!(!data.join("reports").join("app-info.json").exists(), "a sender was started offline");
    assert!(log.contains("Arabic Church Assistant is closing."), "{log}");
}

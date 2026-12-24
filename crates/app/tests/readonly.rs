//! A data folder that cannot be written (21 Dec 2026: the app unpacked into Program Files refused to start, "Access is
//! denied"): the app starts, keeps its running lock in the temp folder (a second copy on that folder still finds the
//! first), says so once with a notice that stays, answers the pages, and nothing breaks when a write is refused (the
//! plan, the screen and its history, the settings: kept in memory, its answer 500 "Could not write settings.json" as the
//! old server's); it stops cleanly. The folder: a scratch folder with writing denied
//! to this user by icacls (no admin rights needed), the denial taken away afterwards, also when the test fails.
#![cfg(windows)]
mod common;
use aca_app::{Backend, READ_ONLY_NOTICE, SpeechChoice, Start};
use common::*;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Denied(PathBuf, String);
impl Denied {
    fn new(dir: &Path) -> Denied {
        let user = std::env::var("USERNAME").expect("USERNAME");
        let ok = Command::new("icacls").arg(dir).arg("/deny").arg(format!("{user}:(OI)(CI)(W)")).output().map(|o| o.status.success());
        assert!(ok.unwrap_or(false), "icacls could not deny writing");
        Denied(dir.to_path_buf(), user)
    }
}
impl Drop for Denied {
    fn drop(&mut self) {
        let _ = Command::new("icacls").arg(&self.0).arg("/remove:d").arg(&self.1).output();
    }
}

#[test]
fn a_data_folder_that_cannot_be_written() {
    let data = scratch("readonly");
    std::fs::write(data.join("settings.json"), json!({ "settingsVersion": 5, "recordService": false, "sendReports": false,
        "autoUpdate": false, "remoteTunnel": false, "displayAutoOpen": false }).to_string()).unwrap();
    let denied = Denied::new(&data);
    let refused = std::fs::write(data.join("probe.txt"), b"x").is_err() && std::fs::create_dir(data.join("logs")).is_err();
    assert!(refused, "writing in the scratch folder was not refused");
    let net = internet();
    let b = start(options(&data, &net, SpeechChoice::Off));
    let port = b.ports.port;
    // the lock is kept in the temp folder instead, with the port for a second copy
    let elsewhere = aca_app::instance::stand_in(&data);
    assert!(elsewhere.join("running.lock").is_file() && elsewhere.join("running.json").is_file(), "{}", elsewhere.display());
    assert_eq!(get(port, "/api/status").status, 200);
    // said once, as a notice that stays (a console that opens later gets it too)
    let ev = events(port);
    assert!(ev.wait("notice", 10.0, |n| n.to_string().contains(READ_ONLY_NOTICE)).is_some(), "no notice");
    // writes refused: nothing breaks, the answers are as usual
    assert_eq!(post(port, "/api/plan", &json!({ "items": [{ "kind": "verse", "ref": "John 3:16" }] })).status, 200);
    assert_eq!(post(port, "/api/show", &json!({ "b": 43, "c": 3, "v": 16, "e": 16, "why": "operator" })).status, 200);
    // the settings: kept in memory; the answer says the file could not be written, as the old server did (server.js 2073)
    let r = post(port, "/api/settings", &json!({ "displayAutoOpen": true }));
    assert!(r.status == 200 || (r.status == 500 && r.text().contains("Could not write settings.json")), "{} {}", r.status, r.text());
    assert_eq!(get(port, "/api/settings").json()["displayAutoOpen"], json!(true), "the setting is kept in memory");
    assert_eq!(get(port, "/api/history").status, 200);
    // a second copy on the same folder finds the first through the temp folder
    match Backend::start(options(&data, &net, SpeechChoice::Off)) {
        Ok(Start::AlreadyRunning(p)) => assert_eq!(p, Some(port)),
        Ok(Start::Running(_)) => panic!("a second copy ran on the same data folder"),
        Err(e) => panic!("the second copy failed: {e}"),
    }
    assert_eq!(get(port, "/api/status").status, 200);
    b.stop();
    // nothing was written in the folder; the lock's port is gone with the app
    assert!(!data.join("logs").exists() && !data.join("history").exists() && !data.join("running.lock").exists());
    assert!(!elsewhere.join("running.json").exists());
    drop(denied);
    // the folder is writable again (the denial taken away)
    assert!(std::fs::write(data.join("probe.txt"), b"x").is_ok());
}

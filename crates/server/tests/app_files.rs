//! The app's files at the start (21 Dec 2026, from trying broken copies of the app): a Bible in the data folder cut off in
//! the middle is passed over for the copy that came with the app, and said; what the app's folder lacks (the Arabic
//! Bible, the web pages, the song database) is said in the log, in words an operator understands.
mod common;
use aca_server::{Server, StartOptions};
use common::*;
use std::sync::Arc;

fn log_of(data: &std::path::Path) -> String {
    std::fs::read_dir(data.join("logs")).map(|d| d.flatten().map(|e| std::fs::read_to_string(e.path()).unwrap_or_default()).collect()).unwrap_or_default()
}

#[test]
fn a_cut_bible_in_the_data_folder_is_passed_over_and_said() {
    let data = scratch("cut-bible");
    let full = std::fs::read(root().join("data").join("ar_vandyke.json")).expect("the app's Bible");
    std::fs::write(data.join("ar_vandyke.json"), &full[..full.len() / 2]).unwrap();
    let t = start_in(data.clone(), false);
    let r = t.get("/api/bible/ar");
    assert_eq!(r.status, 200);
    assert_eq!(r.body.len(), full.len(), "the app's own copy, whole");
    assert!(serde_json::from_slice::<serde_json::Value>(&r.body).is_ok());
    t.s.flush();
    assert!(log_of(&data).contains("ar_vandyke.json in the data folder is damaged (cut off?): the copy that came with the app is used."), "{}", log_of(&data));
    t.s.stop();
}

#[test]
fn what_the_app_folder_lacks_is_said() {
    let (app, data) = (scratch("bare-app"), scratch("bare-data"));
    let s = Server::new(app, &data, Arc::new(FakeSpeech::default()), vec![]);
    let o = StartOptions { host: "127.0.0.1".parse().unwrap(), port: 0, port_tries: 0, https_port: None, tunnel: false, speech: true };
    let _ = s.start(o).unwrap();
    s.flush();
    let log = log_of(&data);
    for what in [
        "Missing from the app's folder: the Arabic Bible (data\\ar_vandyke.json: no verse can be found or shown).",
        "Missing from the app's folder: the web pages (web\\: the phone remote, the viewer and the web display cannot open).",
        "Missing from the app's folder: the song database (data\\songs.db: no song's words can be shown until one is added).",
    ] {
        assert!(log.contains(what), "{what}\n{log}");
    }
    s.stop();
}

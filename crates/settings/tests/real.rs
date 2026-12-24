#![recursion_limit = "512"]
//! Against the ported server itself (not run by default):
//!   cargo run --profile fast -p aca-server --target-dir target/rel --example serve -- <scratch folder> 5251
//!   set ACA_SETTINGS_SERVER=http://127.0.0.1:5251 and run this test with --ignored.
//! The media and network routes are not joined in that example and answer 404: the screen shows its usual words.
mod common;
use aca_settings::{Message, Settings, StandIn};
use common::*;
use std::sync::Arc;

#[test]
#[ignore]
fn against_the_ported_server() {
    let Ok(base) = std::env::var("ACA_SETTINGS_SERVER") else { return };
    let _w = words_lock();
    aca_ui::fonts::load().expect("fonts");
    let shell = Arc::new(StandIn::new());
    let (mut st, task) = Settings::new(aca_client::Client::new(&base), shell);
    run(&mut st, task);
    assert_eq!(st.banner(), None, "the settings came");
    let c = st.controls();
    println!("{c:?}");
    // a switch saved and read back
    let on = c.iter().find(|x| x.0 == "autoShow").map(|x| x.1 == "on").unwrap_or(true);
    send(&mut st, Message::Toggle("autoShow", !on));
    after_wait(&mut st);
    assert_eq!(st.banner(), None, "saved");
    let back = aca_client::Client::new(&base).get("/api/settings").unwrap();
    assert_eq!(back["autoShow"], serde_json::json!(!on));
    send(&mut st, Message::Toggle("autoShow", on));
    after_wait(&mut st);
    // routes the example does not have: the page's words, nothing breaks
    send(&mut st, Message::PlInput("https://youtu.be/x".into()));
    send(&mut st, Message::PlAdd);
    assert_eq!(st.banner(), Some("Could not add it"));
    send(&mut st, Message::KeyTest(0));
    std::thread::sleep(std::time::Duration::from_millis(450));
    send(&mut st, Message::Tick);
    send(&mut st, Message::UpdateCheck);
    send(&mut st, Message::TunnelToggle(true));
    let settings = iced::Settings { default_font: aca_ui::fonts::font(aca_ui::fonts::PLEX, 400), ..Default::default() };
    let mut sim = iced_test::Simulator::with_size(settings, (1280.0, 800.0), st.view_at("english", "remote"));
    let snap = sim.snapshot(&aca_ui::theme::theme()).expect("a picture");
    let p = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("real-english.png");
    let _ = std::fs::remove_file(&p);
    assert!(snap.matches_image(&p).unwrap());
}

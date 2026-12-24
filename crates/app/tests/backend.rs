//! The backend's own rules: the port (in use or refused: the next ones, then a free one), one running copy for a data
//! folder, the app's routes only from this computer, a clean stop.
mod common;
use aca_app::{Backend, SpeechChoice, Start};
use common::*;
use serde_json::{Value, json};
use std::net::TcpListener;

#[test]
fn a_port_in_use_moves_to_the_next_and_the_addresses_say_the_real_one() {
    let net = internet();
    let busy = TcpListener::bind("127.0.0.1:0").expect("bind");
    let p = busy.local_addr().expect("addr").port();
    let data = scratch("port-busy");
    let mut o = options(&data, &net, SpeechChoice::Off);
    o.port = p;
    o.port_tries = 3;
    let b = start(o);
    assert_ne!(b.ports.port, p);
    assert_eq!(get(b.ports.port, "/api/status").status, 200);
    let st = get(b.ports.port, "/api/status").json();
    for a in st["addresses"].as_array().expect("addresses") {
        assert!(a.as_str().is_some_and(|a| a.ends_with(&format!(":{}", b.ports.port))), "{a}");
    }
    b.stop();
    assert!(log_text(&data).contains(&format!("Port {p} is in use")), "{}", log_text(&data));
}

#[test]
fn a_refused_port_moves_on_then_a_free_port_is_taken() {
    // (Windows keeps ranges of ports for itself; on the developer's PC 5041-5140 on 21 Dec 2026: the check runs when
    // 5130 is refused here, as it was then)
    let refused = |p: u16| TcpListener::bind(("127.0.0.1", p)).err().is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
    if !(refused(5130) && refused(5131) && refused(5132)) {
        eprintln!("(ports 5130-5132 are not kept by Windows on this computer now: nothing to check)");
        return;
    }
    let net = internet();
    let data = scratch("port-refused");
    let mut o = options(&data, &net, SpeechChoice::Off);
    o.port = 5130;
    o.port_tries = 2;
    let b = start(o);
    assert!(!(5130..=5132).contains(&b.ports.port));
    assert_eq!(get(b.ports.port, "/api/status").json()["version"], json!(aca_server::VERSION));
    b.stop();
    let log = log_text(&data);
    assert!(log.contains("Port 5130 is kept by Windows for something else. Trying 5131"), "{log}");
    assert!(log.contains(&format!("Ports 5130-5132 could not be used: listening on port {}, a free port, instead.", b.ports.port)), "{log}");
    assert!(log.contains(&format!("started (port {})", b.ports.port)), "{log}");
}

#[test]
fn one_running_copy_for_a_data_folder() {
    let net = internet();
    let data = scratch("single");
    let b = start(options(&data, &net, SpeechChoice::Off));
    let info: Value = serde_json::from_str(&std::fs::read_to_string(data.join("running.json")).expect("running.json")).expect("json");
    assert_eq!(info["port"], json!(b.ports.port));
    let signals = b.signals();
    // a second copy on the same folder: tells the first and ends
    match Backend::start(options(&data, &net, SpeechChoice::Off)) {
        Ok(Start::AlreadyRunning(p)) => assert_eq!(p, Some(b.ports.port)),
        _ => panic!("a second copy started"),
    }
    assert_eq!(signals.recv_timeout(std::time::Duration::from_secs(5)).ok(), Some(aca_app::Signal::SecondInstance));
    // another data folder: its own copy
    let other = start(options(&scratch("single-other"), &net, SpeechChoice::Off));
    assert_ne!(other.ports.port, b.ports.port);
    other.stop();
    b.stop();
    assert!(!data.join("running.json").exists());
    // let go: it starts again
    let again = start(options(&data, &net, SpeechChoice::Off));
    again.stop();
}

#[test]
fn quitting_from_this_computer_only_and_a_clean_stop() {
    let net = internet();
    let data = scratch("quit");
    let b = start(options(&data, &net, SpeechChoice::Off));
    let port = b.ports.port;
    // without the app's header (a page of another site): refused
    assert_eq!(call(port, "POST", "/api/app/quit", None, &[]).status, 403);
    assert!(b.quit_asked(std::time::Duration::from_millis(100)).is_none());
    // the plan and a line of history, then quitting
    assert_eq!(post(port, "/api/plan", &json!({ "items": [{ "kind": "message", "text": "Welcome" }] })).status, 200);
    assert_eq!(call(port, "POST", "/api/app/quit", None, &[("x-aca-app", "1")]).status, 200);
    assert_eq!(b.quit_asked(std::time::Duration::from_secs(2)).as_deref(), Some("asked from this computer"));
    b.stop();
    // stopped: nothing answers; the log and the history are on the disk; the folder is let go
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err() || get_fails(port));
    let log = log_text(&data);
    assert!(log.contains("Quit was asked from this computer.") && log.contains("Arabic Church Assistant is closing."), "{log}");
    let hist: String = std::fs::read_dir(data.join("history")).expect("history").flatten().map(|e| std::fs::read_to_string(e.path()).unwrap_or_default()).collect();
    assert!(hist.contains("\"type\":\"start\""), "{hist}");
    assert!(std::fs::read_to_string(data.join("plan.json")).expect("plan.json").contains("Welcome"));
    assert!(!data.join("running.json").exists());
}

/// (a closed port can still take a connection on some systems for a moment: no answer comes)
fn get_fails(port: u16) -> bool {
    std::panic::catch_unwind(|| get(port, "/api/status")).is_err()
}

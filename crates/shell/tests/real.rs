//! The program against the real headless app (no window: the tasks run on threads here, window actions are dropped).
//! Skipped unless ACA_SHELL_SERVER names it, e.g. http://127.0.0.1:5254 (`arabic-church-assistant --headless --data
//! <scratch> --port 5254 --host 127.0.0.1 --offline --speech off`).
use aca_shell::platform::Fake;
use aca_shell::rules::{Rect, Screen};
use aca_shell::{App, Cmd, Msg, Options};
use iced::Task;
use iced::futures::StreamExt;
use serde_json::json;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

fn run_task(t: Task<Msg>, tx: &Sender<Msg>) {
    let Some(stream) = iced_runtime::task::into_stream(t) else { return };
    let tx = tx.clone();
    let _ = std::thread::Builder::new().name("test-task".into()).spawn(move || {
        iced::futures::executor::block_on(stream.for_each(|a| {
            if let iced_runtime::Action::Output(m) = a {
                let _ = tx.send(m);
            }
            std::future::ready(())
        }))
    });
}

/// messages back into the program until `done` (or the time is up)
fn pump(a: &mut App, rx: &Receiver<Msg>, tx: &Sender<Msg>, secs: u64, done: impl Fn(&App) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if done(a) {
            return true;
        }
        if let Ok(m) = rx.recv_timeout(Duration::from_millis(50)) {
            let t = a.update(m);
            run_task(t, tx);
        }
    }
    done(a)
}

#[test]
fn against_the_real_server() {
    let Ok(base) = std::env::var("ACA_SHELL_SERVER") else {
        eprintln!("skipped: ACA_SHELL_SERVER is not set");
        return;
    };
    let data = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("target").join("rel").join("scratch").join("real");
    let _ = std::fs::create_dir_all(&data);
    let s = |id, x, w, h, p| Screen { id, name: String::new(), bounds: Rect::new(x, 0, w, h), work_area: Rect::new(x, 0, w, h - 40), scale: 1.0, dip: 1.0, primary: p };
    let fake = Arc::new(Fake::with(vec![s(11, 0, 1920, 1080, true), s(22, 1920, 1280, 720, false)]));
    let mut o = Options::new(&base, data.clone(), data, Box::new(aca_console::NoBrain));
    o.platform = Some(fake.clone());
    o.no_tray = true;
    o.offline = true;
    let (mut a, boot) = App::new(o);
    let (tx, rx) = channel();
    run_task(boot, &tx);
    // the event stream's hello: the settings open the console; its first requests come back
    assert!(pump(&mut a, &rx, &tx, 10, |a| a.booted && a.crec.is_some()), "the console opened from the server's settings");
    assert!(a.settings_json.get("displayAutoOpen").is_some());
    assert!(pump(&mut a, &rx, &tx, 10, |a| a.console.as_ref().is_some_and(|c| c.settings().contains_key("uiLang"))), "the console has the server's settings");
    // the tray's Start listening: POST /api/listening, the 'speech' event, the PC kept awake
    run_task(a.update(Msg::Cmd(Cmd::Listen(true))), &tx);
    assert!(pump(&mut a, &rx, &tx, 10, |a| a.listening), "listening");
    assert!(fake.calls().contains(&"keep_awake true".to_string()));
    run_task(a.update(Msg::Cmd(Cmd::Listen(false))), &tx);
    assert!(pump(&mut a, &rx, &tx, 10, |a| !a.listening), "stopped");
    // the operator's message reaches the display window's state
    let c = aca_client::Client::new(&base);
    c.post("/api/message", &json!({ "title": "Welcome", "text": "Service starts at 10" })).expect("message");
    assert!(pump(&mut a, &rx, &tx, 10, |a| matches!(&a.display.st.screen, Some(aca_display::Screen::Message { title, .. }) if title == "Welcome")));
    c.post("/api/clear", &json!({})).expect("clear");
    assert!(pump(&mut a, &rx, &tx, 10, |a| matches!(&a.display.st.screen, Some(aca_display::Screen::Clear))));
    // Settings opened against the server: its first loads fill it
    run_task(a.update(Msg::Cmd(Cmd::OpenSettings(String::new()))), &tx);
    assert!(pump(&mut a, &rx, &tx, 10, |a| a.settings.as_ref().is_some_and(|s| s.values().contains_key("displayAutoOpen"))), "Settings loaded");
    eprintln!("journal: {:?}", a.journal);
}

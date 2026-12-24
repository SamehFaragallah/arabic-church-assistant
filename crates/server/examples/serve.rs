//! The server alone, to try the pages in a browser, with a speech engine that hears nothing:
//!   cargo run --profile fast -p aca-server --target-dir target/rel --example serve -- <data folder> [port]
//! then http://127.0.0.1:<port>/ (the old console, web-dev/), /display, /remote (PIN: in <data folder>\settings.json),
//! /viewer. It listens on 127.0.0.1 only; the data folder is its own (never the church's).
use aca_speech_api::{SpeechEngine, SpeechEvent};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, mpsc};

#[derive(Default)]
struct Quiet {
    on: Mutex<bool>,
    cfg: Mutex<Value>,
    input: Mutex<Value>,
    subs: Mutex<Vec<mpsc::Sender<SpeechEvent>>>,
}
impl Quiet {
    fn tell(&self) {
        let st = self.status();
        self.subs.lock().unwrap().retain(|s| s.send(SpeechEvent::Status(st.clone())).is_ok());
    }
}
impl SpeechEngine for Quiet {
    fn status(&self) -> Value {
        let on = *self.on.lock().unwrap();
        json!({ "state": if on { "listening" } else { "ready" }, "message": "", "installed": true, "listening": on, "running": true })
    }
    fn devices(&self) -> Value {
        json!({ "mics": [], "speakers": [], "loopback": false, "os": std::env::consts::OS })
    }
    fn log(&self) -> Vec<String> {
        Vec::new()
    }
    fn add_log(&self, _: &str) {}
    fn listening(&self) -> bool {
        *self.on.lock().unwrap()
    }
    fn set_listening(&self, on: bool) {
        *self.on.lock().unwrap() = on;
        self.tell();
    }
    fn set_config(&self, patch: Value) {
        let mut c = self.cfg.lock().unwrap();
        if !c.is_object() {
            *c = json!({});
        }
        for (k, v) in patch.as_object().cloned().unwrap_or_default() {
            c[k] = v;
        }
    }
    fn config(&self) -> Value {
        self.cfg.lock().unwrap().clone()
    }
    fn set_input(&self, spec: Value) {
        *self.input.lock().unwrap() = spec;
    }
    fn input(&self) -> Value {
        self.input.lock().unwrap().clone()
    }
    fn file_control(&self, _: &str, _: Option<f64>) {}
    fn set_phrases(&self, songs: Vec<String>, verses: Vec<String>) {
        println!("listening out for {} song lines and {} verse pieces", songs.len(), verses.len());
    }
    fn transcribe_once(&self, _: &std::path::Path) -> Result<String, String> {
        Ok(String::new())
    }
    fn refresh_devices(&self) {}
    fn set_cloud_key(&self, _: &str) {}
    fn start(&self) {
        self.tell();
    }
    fn stop(&self) {}
    fn restart(&self) {}
    fn subscribe(&self) -> mpsc::Receiver<SpeechEvent> {
        let (tx, rx) = mpsc::channel();
        self.subs.lock().unwrap().push(tx);
        rx
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let data = std::path::PathBuf::from(args.next().expect("a data folder of its own, e.g. target\\rel\\try-data"));
    let port = args.next().and_then(|p| p.parse().ok()).unwrap_or(5250);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    std::fs::create_dir_all(&data).expect("data folder");
    let s = aca_server::Server::new(root, &data, Arc::new(Quiet::default()), vec![]);
    let o = aca_server::StartOptions { host: "127.0.0.1".parse().unwrap(), port, port_tries: 0, https_port: Some(port + 393), tunnel: false, speech: true };
    let st = s.start(o).expect("could not listen");
    println!("http://127.0.0.1:{}/  (https on {:?}; data in {})", st.port, st.https_port, data.display());
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

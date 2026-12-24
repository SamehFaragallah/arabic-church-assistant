//! A stand-in for the app's server on 127.0.0.1 (ports 5340-5359; it answers as the real one does and notes every
//! request), and a small runtime that runs the welcome's tasks and feeds their answers back, as iced would.
#![allow(dead_code)]
use aca_client::Client;
use aca_welcome::{Message, Outcome, StandIn, Welcome};
use iced::Task;
use iced::futures::StreamExt;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};

/// One request the stand-in got: method, path, body (JSON, or null when it had none).
pub type Req = (String, String, Value);

pub struct Stand {
    pub base: String,
    pub log: Arc<Mutex<Vec<Req>>>,
    /// answers set by a test: "POST /api/settings" -> (status, body)
    pub answers: Arc<Mutex<HashMap<String, (u16, Value)>>>,
}

impl Stand {
    pub fn take(&self) -> Vec<Req> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
    pub fn answer(&self, route: &str, code: u16, v: Value) {
        self.answers.lock().unwrap().insert(route.to_string(), (code, v));
    }
    pub fn client(&self) -> Client {
        Client::new(&self.base)
    }
}

/// `GET /api/model` as the Rust server gives it (crates/server speechwire.rs model_info): the model is here
pub fn model(provider: &str) -> Value {
    json!({ "state": "idle", "step": "", "error": "", "startedAt": 0, "ready": true, "modelMB": 0, "which": "nano",
        "label": "Sameh's AI Speech Model", "expectMB": 290, "auto": false,
        "nano": { "fits": true, "why": "", "slow": 0, "auto": true }, "provider": provider, "mac": false })
}

/// The next free port of 5340-5359 (the tests of a run share them)
fn bind() -> tiny_http::Server {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    for _ in 0..40 {
        let p = 5340 + NEXT.fetch_add(1, Ordering::Relaxed) % 20;
        if let Ok(s) = tiny_http::Server::http(("127.0.0.1", p)) {
            return s;
        }
    }
    panic!("no free port in 5340-5359");
}

/// The stand-in server (its thread ends with the test program).
pub fn stand(provider: &str) -> Stand {
    let srv = bind();
    let port = srv.server_addr().to_ip().unwrap().port();
    let log: Arc<Mutex<Vec<Req>>> = Arc::default();
    let answers: Arc<Mutex<HashMap<String, (u16, Value)>>> = Arc::default();
    let (l2, a2, m) = (log.clone(), answers.clone(), model(provider));
    std::thread::spawn(move || {
        for mut rq in srv.incoming_requests() {
            let method = rq.method().to_string();
            let url = rq.url().to_string();
            let mut body = Vec::new();
            let _ = std::io::Read::read_to_end(rq.as_reader(), &mut body);
            let got: Value = if body.is_empty() { Value::Null } else { serde_json::from_slice(&body).unwrap_or(Value::Null) };
            l2.lock().unwrap().push((method.clone(), url.clone(), got));
            let route = format!("{method} {url}");
            let set = a2.lock().unwrap().get(&route).cloned();
            let (code, v) = match set {
                Some(a) => a,
                None => match route.as_str() {
                    "GET /api/model" => (200, m.clone()),
                    "POST /api/settings" => (200, json!({ "ok": true })),
                    _ => (404, json!({ "error": "Not found" })),
                },
            };
            let resp = tiny_http::Response::from_string(v.to_string())
                .with_status_code(code)
                .with_header(tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap());
            let _ = rq.respond(resp);
        }
    });
    Stand { base: format!("http://127.0.0.1:{port}"), log, answers }
}

/// Runs a task as iced would: its calls are made, and what they give back goes to `update`, whose tasks run too.
/// Returns every outcome on the way.
pub fn run(w: &mut Welcome, task: Task<Message>) -> Vec<Outcome> {
    let mut outs = Vec::new();
    run_depth(w, task, 0, &mut outs);
    outs
}
fn run_depth(w: &mut Welcome, task: Task<Message>, depth: usize, outs: &mut Vec<Outcome>) {
    if depth > 8 {
        return;
    }
    let Some(mut stream) = iced_runtime::task::into_stream(task) else { return };
    let msgs: Vec<Message> = iced::futures::executor::block_on(async {
        let mut v = Vec::new();
        while let Some(a) = stream.next().await {
            if let iced_runtime::Action::Output(m) = a {
                v.push(m);
            }
        }
        v
    });
    for m in msgs {
        let (t, o) = w.update(m);
        outs.extend(o);
        run_depth(w, t, depth + 1, outs);
    }
}

/// One message, and everything it leads to.
pub fn send(w: &mut Welcome, m: Message) -> Vec<Outcome> {
    let (t, mut o) = w.update(m);
    o.extend(run(w, t));
    o
}

/// The wait of a page of explanation, as if 3 seconds went by
pub fn wait_out(w: &mut Welcome) {
    send(w, Message::Tick(std::time::Instant::now() + aca_welcome::WAIT + std::time::Duration::from_millis(5)));
}

pub fn first(s: &Stand) -> (Welcome, Arc<StandIn>) {
    let shell = Arc::new(StandIn::default());
    let (mut w, t) = Welcome::first(s.client(), shell.clone());
    run(&mut w, t);
    (w, shell)
}

/// The language is one for the whole program: tests that draw take turns.
pub fn words_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: Mutex<()> = Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

//! What the tests share: a stand-in for the running app (`Host`), scratch folders, and stand-in web servers on 127.0.0.1.
#![allow(dead_code)]
use aca_host::Host;
use aca_speech_api::{SpeechEngine, SpeechEvent};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A fresh, empty folder of its own for one test (in the system's temp folder).
pub fn scratch(name: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir()
        .join("aca-net-tests")
        .join(format!("{name}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

pub struct NoSpeech {
    pub listening: AtomicBool,
}

impl SpeechEngine for NoSpeech {
    fn status(&self) -> Value {
        json!({})
    }
    fn devices(&self) -> Value {
        json!([])
    }
    fn log(&self) -> Vec<String> {
        vec![]
    }
    fn add_log(&self, _line: &str) {}
    fn listening(&self) -> bool {
        self.listening.load(Ordering::SeqCst)
    }
    fn set_listening(&self, on: bool) {
        self.listening.store(on, Ordering::SeqCst)
    }
    fn set_config(&self, _patch: Value) {}
    fn config(&self) -> Value {
        json!({})
    }
    fn set_input(&self, _spec: Value) {}
    fn input(&self) -> Value {
        json!({})
    }
    fn file_control(&self, _action: &str, _t: Option<f64>) {}
    fn set_phrases(&self, _songs: Vec<String>, _verses: Vec<String>) {}
    fn transcribe_once(&self, _file: &Path) -> Result<String, String> {
        Err("no speech in tests".into())
    }
    fn refresh_devices(&self) {}
    fn set_cloud_key(&self, _key: &str) {}
    fn start(&self) {}
    fn stop(&self) {}
    fn restart(&self) {}
    fn subscribe(&self) -> std::sync::mpsc::Receiver<SpeechEvent> {
        std::sync::mpsc::channel().1
    }
}

/// The running app as the helpers see it, writing down what they do with it.
pub struct TestHost {
    pub root: PathBuf,
    pub data: PathBuf,
    pub version: String,
    pub settings: Mutex<serde_json::Map<String, Value>>,
    pub secrets: Mutex<HashMap<String, String>>,
    pub logs: Mutex<Vec<(String, String)>>,
    pub events: Mutex<Vec<(String, Value)>>,
    pub notices: Mutex<Vec<(String, String, u64)>>,
    pub history: Mutex<Vec<(String, Value)>>,
    pub screen: Mutex<Value>,
    pub speech: Arc<NoSpeech>,
}

impl TestHost {
    pub fn new(dir: &Path) -> Arc<TestHost> {
        let data = dir.join("data");
        std::fs::create_dir_all(&data).expect("data folder");
        Arc::new(TestHost {
            root: dir.to_path_buf(),
            data,
            version: "4.0.0".into(),
            settings: Mutex::new(serde_json::Map::new()),
            secrets: Mutex::new(HashMap::new()),
            logs: Mutex::new(vec![]),
            events: Mutex::new(vec![]),
            notices: Mutex::new(vec![]),
            history: Mutex::new(vec![]),
            screen: Mutex::new(json!({ "type": "clear" })),
            speech: Arc::new(NoSpeech { listening: AtomicBool::new(false) }),
        })
    }
    pub fn logged(&self) -> Vec<String> {
        self.logs.lock().unwrap().iter().map(|(_, l)| l.clone()).collect()
    }
    pub fn set(&self, key: &str, v: Value) {
        self.settings.lock().unwrap().insert(key.into(), v);
    }
}

impl Host for TestHost {
    fn root(&self) -> &Path {
        &self.root
    }
    fn data(&self) -> &Path {
        &self.data
    }
    fn version(&self) -> &str {
        &self.version
    }
    fn setting(&self, key: &str) -> Value {
        self.settings.lock().unwrap().get(key).cloned().unwrap_or(Value::Null)
    }
    fn secret(&self, name: &str) -> String {
        self.secrets.lock().unwrap().get(name).cloned().unwrap_or_default()
    }
    fn change_settings(&self, patch: Value) {
        if let Some(o) = patch.as_object() {
            let mut s = self.settings.lock().unwrap();
            for (k, v) in o {
                s.insert(k.clone(), v.clone());
            }
        }
    }
    fn broadcast(&self, event: &str, data: &Value) {
        self.events.lock().unwrap().push((event.into(), data.clone()));
    }
    fn log_line(&self, tag: &str, text: &str) {
        self.logs.lock().unwrap().push((tag.into(), text.into()));
    }
    fn history(&self, kind: &str, data: Value) {
        self.history.lock().unwrap().push((kind.into(), data));
    }
    fn notice(&self, id: &str, text: &str, ms: u64) {
        self.notices.lock().unwrap().push((id.into(), text.into(), ms));
    }
    fn clear_notice(&self, id: &str) {
        self.notices.lock().unwrap().retain(|n| n.0 != id);
    }
    fn screen(&self) -> Value {
        self.screen.lock().unwrap().clone()
    }
    fn set_screen(&self, next: Value, _why: &str) {
        *self.screen.lock().unwrap() = next;
    }
    fn speech(&self) -> Arc<dyn SpeechEngine> {
        self.speech.clone()
    }
}

/// A request a stand-in server got.
#[derive(Clone, Debug)]
pub struct Hit {
    pub method: String,
    /// The path and the query, as sent.
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub at: std::time::Instant,
}

impl Hit {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    /// A query parameter, decoded.
    pub fn query(&self, key: &str) -> Option<String> {
        let q = self.url.split_once('?')?.1;
        q.split('&').find_map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (k == key).then(|| aca_net::js::decode_uri_component(&v.replace('+', "%20")))
        })
    }
}

pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Waits this long before answering.
    pub delay_ms: u64,
}

impl Reply {
    pub fn json(v: &Value) -> Reply {
        Reply { status: 200, headers: vec![("Content-Type".into(), "application/json".into())], body: v.to_string().into_bytes(), delay_ms: 0 }
    }
    pub fn status(status: u16, body: &str) -> Reply {
        Reply { status, headers: vec![], body: body.as_bytes().to_vec(), delay_ms: 0 }
    }
    pub fn bytes(body: Vec<u8>) -> Reply {
        Reply { status: 200, headers: vec![], body, delay_ms: 0 }
    }
    pub fn header(mut self, k: &str, v: &str) -> Reply {
        self.headers.push((k.into(), v.into()));
        self
    }
    pub fn delay(mut self, ms: u64) -> Reply {
        self.delay_ms = ms;
        self
    }
}

/// A web server on 127.0.0.1 answering every request with `answer` (each on its own thread), noting each request.
pub struct StandIn {
    pub url: String,
    pub hits: Arc<Mutex<Vec<Hit>>>,
    stop: Arc<AtomicBool>,
}

impl StandIn {
    pub fn start(answer: impl Fn(&Hit) -> Reply + Send + Sync + 'static) -> StandIn {
        let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").expect("stand-in server"));
        let port = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(0);
        let hits = Arc::new(Mutex::new(vec![]));
        let stop = Arc::new(AtomicBool::new(false));
        let answer = Arc::new(answer);
        let (h, s) = (hits.clone(), stop.clone());
        std::thread::spawn(move || {
            while !s.load(Ordering::SeqCst) {
                let Ok(Some(mut rq)) = server.recv_timeout(Duration::from_millis(50)) else { continue };
                let mut body = vec![];
                let _ = rq.as_reader().read_to_end(&mut body);
                let hit = Hit {
                    method: rq.method().to_string(),
                    url: rq.url().to_string(),
                    headers: rq.headers().iter().map(|x| (x.field.to_string(), x.value.to_string())).collect(),
                    body,
                    at: std::time::Instant::now(),
                };
                h.lock().unwrap().push(hit.clone());
                let answer = answer.clone();
                std::thread::spawn(move || {
                    let r = answer(&hit);
                    if r.delay_ms > 0 {
                        std::thread::sleep(Duration::from_millis(r.delay_ms));
                    }
                    let mut resp = tiny_http::Response::from_data(r.body).with_status_code(r.status);
                    for (k, v) in r.headers {
                        if let Ok(hd) = tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()) {
                            resp.add_header(hd);
                        }
                    }
                    let _ = rq.respond(resp);
                });
            }
        });
        StandIn { url: format!("http://127.0.0.1:{port}"), hits, stop }
    }
    pub fn count(&self) -> usize {
        self.hits.lock().unwrap().len()
    }
    pub fn hits(&self) -> Vec<Hit> {
        self.hits.lock().unwrap().clone()
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

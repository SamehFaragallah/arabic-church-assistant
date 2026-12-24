//! The sound every file of tests/data holds, a way to say where a piece of it is from, and a running app of nothing but
//! folders and events.
#![allow(dead_code)]
use aca_host::{Body, Host, Request, Response};
use aca_speech_api::SpeechEngine;
use serde_json::{Value, json};
use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// the length of tests/data's sound (s)
pub const LENGTH: f64 = 6.0;
/// The sound at a time (s): one tone that rises (left) and one that falls (right), so that no two moments are alike.
pub fn tone(t: f64) -> [f32; 2] {
    if !(0.0..LENGTH).contains(&t) {
        return [0.0; 2];
    }
    [(0.5 * (TAU * (300.0 * t + 200.0 * t * t)).sin()) as f32, (0.4 * (TAU * (2600.0 * t - 150.0 * t * t)).sin()) as f32]
}
/// How many frames later (or, below 0, earlier) than `at` (s) this piece of the sound is, and how alike it is there
/// (1: the same).
pub fn off_by(x: &[[f32; 2]], rate: f64, at: f64) -> (i64, f64) {
    off_from(x, rate, at, tone)
}
/// The same for another sound than the tone.
pub fn off_from(x: &[[f32; 2]], rate: f64, at: f64, sound: impl Fn(f64) -> [f32; 2]) -> (i64, f64) {
    let x = &x[..x.len().min(12000)];
    let own: f64 = x.iter().flatten().map(|v| (*v as f64).powi(2)).sum();
    // (looked for in steps of one frame, as far as an encoder's delay could put it)
    (-1600i64..=1600)
        .map(|d| {
            let (mut both, mut its) = (0.0, 0.0);
            for (i, f) in x.iter().enumerate().step_by(3) {
                let t = sound(at + (i as i64 + d) as f64 / rate);
                both += (f[0] * t[0] + f[1] * t[1]) as f64;
                its += (t[0] * t[0] + t[1] * t[1]) as f64;
            }
            (d, 3f64.sqrt() * both / (own * its).sqrt().max(1e-9))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((0, 0.0))
}
pub fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("data").join(name)
}
/// a folder of its own for a test, empty (beside the test's program, in the build folder)
pub fn folder(name: &str) -> PathBuf {
    let d = std::env::current_exe().expect("a program").with_file_name("for-tests").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("a folder");
    d
}
/// a WAV file (16 bit) of these frames
pub fn wav(path: &Path, rate: u32, x: &[[f32; 2]]) {
    let n = x.len() as u32 * 4;
    let mut b = b"RIFF".to_vec();
    b.extend((36 + n).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    b.extend(rate.to_le_bytes());
    b.extend((rate * 4).to_le_bytes());
    b.extend(b"\x04\0\x10\0data");
    b.extend(n.to_le_bytes());
    b.extend(x.iter().flatten().flat_map(|v| ((v * 32767.0).round() as i16).to_le_bytes()));
    std::fs::write(path, b).expect("a WAV file");
}
/// the whole sound at a rate
pub fn whole(rate: u32) -> Vec<[f32; 2]> {
    (0..(LENGTH * rate as f64) as usize).map(|i| tone(i as f64 / rate as f64)).collect()
}

/// The running app as the crate sees it.
pub struct App {
    pub data: PathBuf,
    pub said: Mutex<Vec<(String, Value)>>,
    pub log: Mutex<Vec<String>>,
}
impl App {
    pub fn new(data: PathBuf) -> Arc<App> {
        Arc::new(App { data, said: Mutex::default(), log: Mutex::default() })
    }
    pub fn events(&self, name: &str) -> Vec<Value> {
        self.said.lock().expect("events").iter().filter(|e| e.0 == name).map(|e| e.1.clone()).collect()
    }
}
impl Host for App {
    fn root(&self) -> &Path {
        &self.data
    }
    fn data(&self) -> &Path {
        &self.data
    }
    fn version(&self) -> &str {
        "0"
    }
    fn setting(&self, _k: &str) -> Value {
        Value::Null
    }
    fn secret(&self, _n: &str) -> String {
        String::new()
    }
    fn change_settings(&self, _p: Value) {}
    fn broadcast(&self, event: &str, data: &Value) {
        self.said.lock().expect("events").push((event.into(), data.clone()));
    }
    fn log_line(&self, _tag: &str, text: &str) {
        self.log.lock().expect("the log").push(text.into());
    }
    fn history(&self, _k: &str, _d: Value) {}
    fn notice(&self, id: &str, text: &str, _ms: u64) {
        self.said.lock().expect("events").push(("notice".into(), json!({ "key": id, "message": text })));
    }
    fn clear_notice(&self, _id: &str) {}
    fn screen(&self) -> Value {
        json!({ "type": "clear" })
    }
    fn set_screen(&self, _next: Value, _why: &str) {}
    fn speech(&self) -> Arc<dyn SpeechEngine> {
        unreachable!("no speech here")
    }
}

pub fn request(method: &str, path: &str, body: impl Into<Vec<u8>>) -> Request {
    let (path, q) = path.split_once('?').unwrap_or((path, ""));
    let query = q.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_string(), v.replace('+', " "))).collect();
    Request { method: method.into(), path: path.into(), query, headers: vec![("host".into(), "localhost:5400".into())], body: body.into(), remote: "127.0.0.1".into(), outside: false }
}
/// an answer: its status and its JSON (or its bytes' number)
pub fn answer(r: Response) -> (u16, Value) {
    match r.body {
        Body::Bytes(b) => (r.status, serde_json::from_slice(&b).unwrap_or_else(|_| json!(b.len()))),
        _ => (r.status, Value::Null),
    }
}
/// waits until it is so (5 s at most)
pub fn until(what: &str, f: impl Fn() -> bool) {
    let t = std::time::Instant::now();
    while !f() {
        assert!(t.elapsed().as_secs() < 5, "{what}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

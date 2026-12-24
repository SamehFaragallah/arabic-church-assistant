//! A stand-in for Soniox's real-time WebSocket API on 127.0.0.1 (engine_faults.py's FakeSoniox, plain ws): every half
//! second of sound it "hears" one word, sent first as a guess, then confirmed. Modes, as the old drills had them: "ok",
//! "endpoint" (it closes a sentence itself after four words), "drop" (the first stream is cut off after 2 s of sound),
//! "no_credit", "refuse_terms" (settings with hints refused); and two more: "slow" (a request to confirm is answered
//! after 4 s, the end of a stream after 3 s: later than the service waits) and "mute" (it takes the settings, then reads
//! nothing and answers nothing, pings included).
#![allow(dead_code)]
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::{Message, WebSocket};

#[derive(Default, Clone, Debug)]
pub struct Rec {
    /// the Authorization header of each connection
    pub auth: Vec<Option<String>>,
    /// the settings message of each connection, as it came
    pub configs: Vec<String>,
    /// the sound of each stream whose settings were taken
    pub streams: Vec<Vec<u8>>,
    /// (stream, bytes of its sound before it, the text) for each text message after the settings
    pub texts: Vec<(usize, usize, String)>,
    pub asks: usize,
    pub ended: usize,
    pub dropped: usize,
    /// the sound whose words were confirmed when the stream was cut off (bytes)
    pub confirmed_at_drop: usize,
}

pub struct FakeSoniox {
    pub url: String,
    pub rec: Arc<Mutex<Rec>>,
}

impl FakeSoniox {
    pub fn start(mode: &'static str) -> FakeSoniox {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("ws://{}", l.local_addr().expect("address"));
        let rec = Arc::new(Mutex::new(Rec::default()));
        let r = rec.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let r = r.clone();
                std::thread::spawn(move || handle(s, mode, r));
            }
        });
        FakeSoniox { url, rec }
    }

    pub fn rec(&self) -> Rec {
        self.rec.lock().unwrap().clone()
    }

    /// The sound each stream got, in bytes.
    pub fn streams(&self) -> Vec<usize> {
        self.rec.lock().unwrap().streams.iter().map(|s| s.len()).collect()
    }
}

/// An address where nothing listens (connecting is refused at once).
pub fn dead_url() -> String {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind");
    let a = l.local_addr().expect("address");
    drop(l);
    format!("ws://{a}")
}

fn send(ws: &mut WebSocket<TcpStream>, v: Value) {
    let _ = ws.send(Message::text(v.to_string()));
}

/// As the old fake's handler returning: the server closes, and waits a little for the client's close.
fn finish(mut ws: WebSocket<TcpStream>) {
    let _ = ws.close(None);
    let _ = ws.get_ref().set_read_timeout(Some(Duration::from_secs(3)));
    while ws.read().is_ok() {}
}

fn handle(s: TcpStream, mode: &str, rec: Arc<Mutex<Rec>>) {
    let mut auth = None;
    let cb = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        auth = req.headers().get("authorization").and_then(|v| v.to_str().ok()).map(String::from);
        Ok(resp)
    };
    let Ok(mut ws) = tungstenite::accept_hdr(s, cb) else { return };
    let cfg_text = loop {
        match ws.read() {
            Ok(Message::Text(t)) => break t.as_str().to_string(),
            Ok(_) => continue,
            Err(_) => return,
        }
    };
    {
        let mut r = rec.lock().unwrap();
        r.auth.push(auth.clone());
        r.configs.push(cfg_text.clone());
    }
    let cfg: Value = serde_json::from_str(&cfg_text).unwrap_or(Value::Null);
    if auth.as_deref() != Some("Bearer good-key") {
        send(&mut ws, json!({"tokens": [], "error_code": 401, "error_type": "unauthenticated", "error_message": "Invalid API key."}));
        return finish(ws);
    }
    if mode == "no_credit" {
        send(&mut ws, json!({"tokens": [], "error_code": 402, "error_type": "organization_balance_exhausted", "error_message": "Organization balance exhausted."}));
        return finish(ws);
    }
    if mode == "refuse_terms" && cfg.get("context").is_some() {
        send(&mut ws, json!({"tokens": [], "error_code": 400, "error_type": "invalid_request", "error_message": "Invalid context."}));
        return finish(ws);
    }
    if mode == "mute" {
        std::thread::sleep(Duration::from_secs(30));
        return;
    }
    // bytes of sound, words written, words of the sentence not closed
    let (mut got, mut said, mut open) = (0usize, 0usize, 0usize);
    let me = {
        let mut r = rec.lock().unwrap();
        r.streams.push(vec![]);
        r.streams.len() - 1
    };
    loop {
        match ws.read() {
            Ok(Message::Binary(b)) => {
                got += b.len();
                let cut_off = {
                    let mut r = rec.lock().unwrap();
                    r.streams[me].extend_from_slice(&b);
                    let now = mode == "drop" && r.dropped == 0 && got >= 2 * 32000;
                    if now {
                        r.dropped = 1;
                        r.confirmed_at_drop = said * 16000;
                    }
                    now
                };
                if cut_off {
                    return finish(ws); // cut off in the middle of a sentence
                }
                while got >= (said + 1) * 16000 {
                    // a word for every half second
                    said += 1;
                    let mut toks = vec![json!({"text": format!(" w{said}"), "is_final": true, "start_ms": (said - 1) * 500, "end_ms": said * 500,
                                               "confidence": 0.9, "language": "ar"})];
                    open += 1;
                    if mode == "endpoint" && open == 4 {
                        toks.push(json!({"text": "<end>", "is_final": true}));
                        open = 0;
                    }
                    toks.push(json!({"text": format!(" g{}", said + 1), "is_final": false}));
                    send(&mut ws, json!({"tokens": toks, "final_audio_proc_ms": said * 500, "total_audio_proc_ms": got / 32}));
                }
            }
            Ok(Message::Text(t)) => {
                let t = t.as_str().to_string();
                rec.lock().unwrap().texts.push((me, got, t.clone()));
                if t.is_empty() {
                    rec.lock().unwrap().ended += 1;
                    if mode == "slow" {
                        std::thread::sleep(Duration::from_secs(3));
                    }
                    send(&mut ws, json!({"tokens": [], "final_audio_proc_ms": got / 32, "total_audio_proc_ms": got / 32, "finished": true}));
                    return finish(ws);
                }
                let kind = serde_json::from_str::<Value>(&t).ok().and_then(|v| v["type"].as_str().map(String::from));
                if kind.as_deref() == Some("finalize") {
                    rec.lock().unwrap().asks += 1;
                    open = 0;
                    if mode == "slow" {
                        std::thread::sleep(Duration::from_secs(4));
                    }
                    send(&mut ws, json!({"tokens": [{"text": "<fin>", "is_final": true}], "final_audio_proc_ms": got / 32, "total_audio_proc_ms": got / 32}));
                }
            }
            Ok(_) => {}
            Err(_) => return,
        }
    }
}

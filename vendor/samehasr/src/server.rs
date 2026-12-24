//! The HTTP and WebSocket server, compatible with what clients of CrispASR's server send:
//!   GET  /health                      {"status":"ok","backend":...}
//!   POST /inference                   multipart: file (WAV), language, response_format (json | verbose_json | text),
//!                                     max_tokens, model (optional: which loaded model); beam (1: greedy),
//!                                     phrases (a JSON array, or one a line; empty: none), boost (bonus a letter, 0: off)
//!   WS   /v1/realtime                 OpenAI/vLLM realtime events: input_audio_buffer.append (base64 PCM16 16 kHz)
//!                                     and .commit in; ...input_audio_transcription.delta and .completed out;
//!                                     session.update may set language, beam, beam_stream, beam_sentence, phrases,
//!                                     boost and carry (true/false: a turn closed while the sound goes on ends
//!                                     before its last word, which begins the next; --carry) (at the session's top
//!                                     or in input_audio_transcription), any time
//! The realtime endpoint answers on the main port, and on --ws-port and --ws-port + 1 (where CrispASR puts it).
//! A small hand-written HTTP/1.1 and WebSocket layer keeps the program small (no async runtime).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};

use crate::engine::{Engine, Loaded};
use crate::models::Model;

pub struct Opts {
    pub host: String,
    pub port: u16,
    pub ws_port: Option<u16>,
}

pub fn serve(engine: Arc<Engine>, o: Opts) -> Result<(), String> {
    let mut ports = vec![o.port];
    if let Some(w) = o.ws_port {
        for p in [w, w.saturating_add(1)] {
            if !ports.contains(&p) {
                ports.push(p);
            }
        }
    }
    let mut listeners = vec![];
    for p in &ports {
        let l = TcpListener::bind((o.host.as_str(), *p)).map_err(|e| format!("cannot listen on {}:{p}: {e}", o.host))?;
        listeners.push(l);
    }
    log(&format!("SamehASR listening on http://{}:{} ({})", o.host, o.port, engine.describe()));
    let mut hs = vec![];
    for l in listeners {
        let e = engine.clone();
        hs.push(std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(s) = s else { continue };
                let e = e.clone();
                std::thread::spawn(move || {
                    let _ = s.set_nodelay(true);
                    if let Err(err) = connection(&e, s) {
                        if !err.is_empty() {
                            log(&format!("connection: {err}"));
                        }
                    }
                });
            }
        }));
    }
    for h in hs {
        let _ = h.join();
    }
    Ok(())
}

pub fn log(s: &str) {
    let _ = writeln!(std::io::stderr(), "{s}");
}

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, k: &str) -> Option<&str> {
        self.headers.iter().find(|(h, _)| h.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }
}

fn read_request(r: &mut BufReader<TcpStream>) -> Result<Option<Request>, String> {
    let mut line = String::new();
    if r.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let mut headers = vec![];
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).map_err(|e| e.to_string())? == 0 {
            break;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let mut req = Request { method, path, headers, body: vec![] };
    if let Some(n) = req.header("content-length").and_then(|v| v.parse::<usize>().ok()) {
        if n > 1 << 30 {
            return Err("request too big".into());
        }
        req.body = vec![0u8; n];
        r.read_exact(&mut req.body).map_err(|e| e.to_string())?;
    } else if req.header("transfer-encoding").map(|v| v.eq_ignore_ascii_case("chunked")).unwrap_or(false) {
        loop {
            let mut sz = String::new();
            r.read_line(&mut sz).map_err(|e| e.to_string())?;
            let n = usize::from_str_radix(sz.trim().split(';').next().unwrap_or("0"), 16).unwrap_or(0);
            if n == 0 {
                let mut end = String::new();
                let _ = r.read_line(&mut end);
                break;
            }
            let mut chunk = vec![0u8; n + 2];
            r.read_exact(&mut chunk).map_err(|e| e.to_string())?;
            req.body.extend_from_slice(&chunk[..n]);
        }
    }
    Ok(Some(req))
}

fn respond(s: &mut TcpStream, code: u16, ctype: &str, body: &[u8]) -> std::io::Result<()> {
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "Error",
    };
    let head = format!("HTTP/1.1 {code} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
                       body.len());
    s.write_all(head.as_bytes())?;
    s.write_all(body)?;
    s.flush()
}

fn connection(e: &Arc<Engine>, s: TcpStream) -> Result<(), String> {
    let mut w = s.try_clone().map_err(|e| e.to_string())?;
    let mut r = BufReader::new(s);
    loop {
        let Some(req) = read_request(&mut r)? else { return Ok(()) };
        let path = req.path.split('?').next().unwrap_or("").to_string();
        if req.header("upgrade").map(|v| v.eq_ignore_ascii_case("websocket")).unwrap_or(false) {
            return realtime(e, &req, r, w);
        }
        let (code, ctype, body) = match (req.method.as_str(), path.as_str()) {
            ("GET", "/health") | ("GET", "/") => (200, "application/json", json!({"status": "ok", "backend": e.backend_name()}).to_string().into_bytes()),
            ("GET", "/v1/models") => (200, "application/json", e.models_json().to_string().into_bytes()),
            ("POST", "/inference") | ("POST", "/v1/audio/transcriptions") => {
                // (an internal error answers this request with an error; the server keeps running)
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| inference(e, &req))) {
                    Ok(Ok((ct, b))) => (200, ct, b),
                    Ok(Err(err)) => (400, "application/json", json!({"error": err}).to_string().into_bytes()),
                    Err(_) => (500, "application/json", json!({"error": "internal error"}).to_string().into_bytes()),
                }
            }
            _ => (404, "application/json", json!({"error": "not found"}).to_string().into_bytes()),
        };
        respond(&mut w, code, ctype, &body).map_err(|e| e.to_string())?;
        if req.header("connection").map(|v| v.eq_ignore_ascii_case("close")).unwrap_or(false) {
            return Ok(());
        }
    }
}

/// multipart/form-data fields (name -> bytes)
fn multipart(req: &Request) -> Result<Vec<(String, Vec<u8>)>, String> {
    let ct = req.header("content-type").ok_or("no content type")?;
    let b = ct.split(';').map(|p| p.trim()).find_map(|p| p.strip_prefix("boundary=")).ok_or("no multipart boundary")?;
    let b = b.trim_matches('"');
    let delim = format!("--{b}").into_bytes();
    let body = &req.body;
    let mut out = vec![];
    let mut pos = find(body, &delim, 0).ok_or("no first boundary")? + delim.len();
    loop {
        if body[pos..].starts_with(b"--") {
            break;
        }
        // skip CRLF after the boundary
        if body[pos..].starts_with(b"\r\n") {
            pos += 2;
        }
        let hend = find(body, b"\r\n\r\n", pos).ok_or("bad part")?;
        let headers = String::from_utf8_lossy(&body[pos..hend]).to_string();
        let start = hend + 4;
        let next = find(body, &delim, start).ok_or("no closing boundary")?;
        let mut end = next;
        if end >= 2 && &body[end - 2..end] == b"\r\n" {
            end -= 2;
        }
        let name = headers
            .split(';')
            .map(|p| p.trim())
            .find_map(|p| p.strip_prefix("name="))
            .map(|v| v.split(['\r', '\n']).next().unwrap_or("").trim_matches('"').to_string())
            .unwrap_or_default();
        out.push((name, body[start..end].to_vec()));
        pos = next + delim.len();
        if pos >= body.len() {
            break;
        }
    }
    Ok(out)
}

fn find(h: &[u8], n: &[u8], from: usize) -> Option<usize> {
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    (from..=h.len() - n.len()).find(|&i| &h[i..i + n.len()] == n)
}

fn inference(e: &Arc<Engine>, req: &Request) -> Result<(&'static str, Vec<u8>), String> {
    let fields = multipart(req)?;
    let get = |k: &str| fields.iter().find(|(n, _)| n == k).map(|(_, v)| String::from_utf8_lossy(v).trim().to_string());
    let file = fields.iter().find(|(n, _)| n == "file").map(|(_, v)| v.clone()).ok_or("no file")?;
    let (audio, sr) = crate::audio::read_wav(&file)?;
    let audio = crate::audio::resample(&audio, sr, 16000);
    let lang = get("language").unwrap_or_default();
    let fmt = get("response_format").unwrap_or_else(|| "json".into());
    let max_tokens = get("max_tokens").and_then(|v| v.parse::<usize>().ok()).unwrap_or(440).max(1);
    let model = e.pick_offline(get("model").as_deref()).ok_or("no model loaded")?;
    // beam search and phrase boosting for this request (left out: the server's settings)
    let mut d = e.decode.clone();
    if let Some(b) = get("beam").and_then(|v| v.parse::<usize>().ok()) {
        d.beam_stream = b.clamp(1, 32);
        d.beam_sentence = b.clamp(1, 32);
    }
    let bonus = get("boost").and_then(|v| v.parse::<f32>().ok());
    if let Some(p) = get("phrases") {
        d.phrases = e.boost.build(&crate::engine::phrase_list(&Value::String(p)), bonus);
    } else if bonus == Some(0.0) {
        d.phrases = None;
    }
    let t0 = Instant::now();
    let lang = if lang.is_empty() { e.default_lang.clone() } else { lang };
    let (text, toks) = e.transcribe(model, &audio, &lang, max_tokens, &d);
    let dur = audio.len() as f64 / 16000.0;
    if fmt == "text" {
        return Ok(("text/plain; charset=utf-8", text.into_bytes()));
    }
    let tokens: Vec<Value> = toks.iter().map(|(t, p)| json!({"text": t, "confidence": (*p * 1e6).round() / 1e6})).collect();
    let v = json!({
        "backend": model.backend,
        "duration": (dur * 1000.0).round() / 1000.0,
        "text": text,
        "segments": [{"t0": 0, "t1": (dur * 1000.0).round() as u64, "text": text, "tokens": tokens}],
        "processing_ms": (t0.elapsed().as_secs_f64() * 1e4).round() / 10.0,
    });
    Ok(("application/json", v.to_string().into_bytes()))
}

// ---------------------------------------------------------------------------------------------------------------
// WebSocket

fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\r' | b'\n' | b' ' => continue,
            _ => return Err("bad base64".into()),
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

fn b64_encode(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

/// One websocket frame (server to client: not masked).
fn frame(w: &mut TcpStream, op: u8, b: &[u8]) -> std::io::Result<()> {
    let mut h = vec![0x80 | op];
    if b.len() < 126 {
        h.push(b.len() as u8);
    } else if b.len() < 65536 {
        h.push(126);
        h.extend_from_slice(&(b.len() as u16).to_be_bytes());
    } else {
        h.push(127);
        h.extend_from_slice(&(b.len() as u64).to_be_bytes());
    }
    w.write_all(&h)?;
    w.write_all(b)?;
    w.flush()
}

/// A connection's outgoing events in the order the client must get them. A turn whose second pass is still running
/// holds its place (Wait): what comes after it (the next turn's words) waits until its "completed" event is filled in,
/// so a client that starts a new turn at each "completed" never mixes two turns, and the live model never waits.
struct Out {
    w: TcpStream,
    q: std::collections::VecDeque<Slot>,
    next: u64,
    dead: bool,
}

enum Slot {
    Ready(String),
    Wait(u64),
}

type Shared = Arc<std::sync::Mutex<Out>>;

impl Out {
    fn flush(&mut self) {
        while matches!(self.q.front(), Some(Slot::Ready(_))) {
            if let Some(Slot::Ready(t)) = self.q.pop_front() {
                if !self.dead && frame(&mut self.w, 0x1, t.as_bytes()).is_err() {
                    self.dead = true;
                }
            }
        }
    }
}

fn lock(o: &Shared) -> std::sync::MutexGuard<'_, Out> {
    o.lock().unwrap_or_else(|e| e.into_inner())
}

fn emit(o: &Shared, text: String) -> Result<(), String> {
    let mut g = lock(o);
    g.q.push_back(Slot::Ready(text));
    g.flush();
    if g.dead { Err("the client has gone".into()) } else { Ok(()) }
}

fn reserve(o: &Shared) -> u64 {
    let mut g = lock(o);
    let id = g.next;
    g.next += 1;
    g.q.push_back(Slot::Wait(id));
    id
}

fn fill(o: &Shared, id: u64, text: String) {
    let mut g = lock(o);
    for s in g.q.iter_mut() {
        if matches!(s, Slot::Wait(i) if *i == id) {
            *s = Slot::Ready(text);
            break;
        }
    }
    g.flush();
}

struct Ws {
    r: BufReader<TcpStream>,
    out: Shared,
}

impl Ws {
    fn send_raw(&mut self, op: u8, b: &[u8]) -> std::io::Result<()> {
        frame(&mut lock(&self.out).w, op, &b[..b.len().min(125)])
    }
    /// The next whole message: (opcode, payload); pings are answered here.
    fn recv(&mut self) -> std::io::Result<Option<(u8, Vec<u8>)>> {
        let mut msg = vec![];
        let mut op0 = 0u8;
        loop {
            let mut h = [0u8; 2];
            if self.r.read_exact(&mut h).is_err() {
                return Ok(None);
            }
            let fin = h[0] & 0x80 != 0;
            let op = h[0] & 0x0F;
            let masked = h[1] & 0x80 != 0;
            let mut n = (h[1] & 0x7F) as u64;
            if n == 126 {
                let mut b = [0u8; 2];
                self.r.read_exact(&mut b)?;
                n = u16::from_be_bytes(b) as u64;
            } else if n == 127 {
                let mut b = [0u8; 8];
                self.r.read_exact(&mut b)?;
                n = u64::from_be_bytes(b);
            }
            if n > 64 << 20 {
                return Ok(None);
            }
            let mut mask = [0u8; 4];
            if masked {
                self.r.read_exact(&mut mask)?;
            }
            let mut p = vec![0u8; n as usize];
            self.r.read_exact(&mut p)?;
            if masked {
                for (i, v) in p.iter_mut().enumerate() {
                    *v ^= mask[i % 4];
                }
            }
            match op {
                0x8 => {
                    let _ = self.send_raw(0x8, &p);
                    return Ok(None);
                }
                0x9 => {
                    self.send_raw(0xA, &p)?;
                    continue;
                }
                0xA => continue,
                _ => {}
            }
            if op != 0 {
                op0 = op;
            }
            msg.extend_from_slice(&p);
            if fin {
                return Ok(Some((op0, msg)));
            }
        }
    }
}

fn realtime(e: &Arc<Engine>, req: &Request, r: BufReader<TcpStream>, mut w: TcpStream) -> Result<(), String> {
    let key = req.header("sec-websocket-key").ok_or("no websocket key")?;
    let mut sha = sha1_smol::Sha1::new();
    sha.update(key.as_bytes());
    sha.update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let accept = b64_encode(&sha.digest().bytes());
    let head = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n");
    w.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
    let out: Shared = Arc::new(std::sync::Mutex::new(Out { w, q: Default::default(), next: 0, dead: false }));
    let mut ws = Ws { r, out: out.clone() };
    let Some(model) = e.pick_stream() else {
        let _ = emit(&out, json!({"type": "error", "error": {"message": "no model loaded"}}).to_string());
        return Ok(());
    };
    let streaming = matches!(model.model, Model::Rnnt(_));
    let hello = json!({"type": "session.created", "partial_transcription": streaming, "server_vad": false,
                       "turn_detection": "client_commit", "max_turn_seconds": 0});
    emit(&out, hello.to_string())?;
    let mut sess = crate::engine::Session::new(e, model, &e.default_lang);
    // --two-pass: each turn's second pass runs here, in turn, on the sentence model's own threads
    let (jobs, rx) = std::sync::mpsc::channel::<(u64, crate::engine::FinalJob, Value)>();
    if e.two_pass {
        let (e2, out2) = (e.clone(), out.clone());
        std::thread::spawn(move || {
            // (the last turn's final text: --carry, a turn whose sound begins with that turn's end drops its words)
            let mut last: Option<(u64, String)> = None;
            for (id, job, mut ev) in rx {
                let t = Instant::now();
                let before = match (&last, job.head_turn) {
                    (Some((n, text)), Some(h)) if *n == h => Some(text.as_str()),
                    _ => None,
                };
                let text = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| e2.final_pass(&job, before)))
                    .unwrap_or_else(|_| job.stream_text.clone());
                last = Some((job.turn, text.clone()));
                ev["streaming_transcript"] = json!(job.stream_text);
                ev["transcript"] = json!(text);
                ev["final_pass_ms"] = json!((t.elapsed().as_secs_f64() * 1e4).round() / 10.0);
                fill(&out2, id, ev.to_string());
            }
        });
    }
    loop {
        let Some((op, msg)) = ws.recv().map_err(|e| e.to_string())? else { return Ok(()) };
        if op == 2 {
            // raw PCM16 frames are taken too
            let evs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sess.append_pcm16(e, &msg)))
                .unwrap_or_else(|_| vec![json!({"type": "error", "error": {"message": "internal error"}})]);
            for ev in evs {
                emit(&out, ev.to_string())?;
            }
            continue;
        }
        let v: Value = match serde_json::from_slice(&msg) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let kind = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let evs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match kind {
            "input_audio_buffer.append" => {
                let a = v.get("audio").and_then(|a| a.as_str()).unwrap_or("");
                match b64_decode(a) {
                    Ok(pcm) => sess.append_pcm16(e, &pcm),
                    Err(err) => vec![json!({"type": "error", "error": {"message": err}})],
                }
            }
            "input_audio_buffer.commit" => sess.commit(e),
            "input_audio_buffer.clear" => {
                sess.clear(e);
                vec![]
            }
            "session.update" => {
                let s = v.get("session").cloned().unwrap_or(Value::Null);
                let field = |k: &str| s.pointer(&format!("/input_audio_transcription/{k}")).or_else(|| s.get(k)).cloned();
                if let Some(l) = field("language").as_ref().and_then(|l| l.as_str()) {
                    sess.set_language(e, l);
                }
                let num = |k: &str| field(k).and_then(|x| x.as_f64().or_else(|| x.as_str().and_then(|t| t.trim().parse().ok())));
                let beam = num("beam").map(|b| b as usize);
                let (bs, bf) = (num("beam_stream").map(|b| b as usize).or(beam), num("beam_sentence").map(|b| b as usize).or(beam));
                let phrases = field("phrases").map(|p| crate::engine::phrase_list(&p));
                let bonus = num("boost").map(|b| b as f32);
                if bs.is_some() || bf.is_some() || phrases.is_some() || bonus.is_some() {
                    sess.set_decoding(e, bs, bf, phrases, bonus);
                }
                if let Some(c) = field("carry").and_then(|x| x.as_bool().or_else(|| x.as_str().and_then(crate::engine::parse_switch))) {
                    sess.carry = c;
                }
                if std::env::var_os("SAMEHASR_COMMIT_LOG").is_some() {
                    crate::engine::commit_log(&json!({"at": sess.total_in(), "update": s}));
                }
                let d = &sess.decode;
                vec![json!({"type": "session.updated", "beam_stream": d.stream_width(), "beam_sentence": d.sentence_width(),
                            "phrases": d.phrases.as_ref().map(|p| p.count).unwrap_or(0),
                            "boost": d.phrases.as_ref().map(|p| p.bonus).unwrap_or(0.0), "carry": sess.carry})]
            }
            _ => vec![],
        }))
        .unwrap_or_else(|_| vec![json!({"type": "error", "error": {"message": "internal error"}})]);
        let mut evs = evs;
        // a turn with a second pass: its "completed" event keeps its place until that pass has filled it in
        let job = if kind == "input_audio_buffer.commit" { sess.take_final_job() } else { None };
        let held = if job.is_some() { evs.pop() } else { None };
        for ev in evs {
            emit(&out, ev.to_string())?;
        }
        if let (Some(job), Some(ev)) = (job, held) {
            let id = reserve(&out);
            if jobs.send((id, job, ev)).is_err() {
                fill(&out, id, json!({"type": "error", "error": {"message": "second pass unavailable"}}).to_string());
            }
        }
    }
}

#[allow(dead_code)]
fn unused(_: Loaded) {}

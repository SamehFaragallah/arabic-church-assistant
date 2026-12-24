//! The native screens' way to the app's own server on 127.0.0.1, as the old pages had it with `fetch(` and
//! `EventSource`: JSON both ways, bytes for pictures, and the event stream (`/api/events`) that reconnects by itself.
//! Everything here blocks: call it from a thread or an iced task, never on the interface thread.
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

/// What `fetch` rejected with when nothing answered (the pages showed `e.message` as it was).
pub const NO_ANSWER: &str = "Failed to fetch";

/// The way to one server; cheap to clone (the connections are shared).
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}
struct Inner {
    base: String,
    agent: ureq::Agent,
}

/// One event of the stream: its name (`event:`; "message" when it has none) and its data (JSON, or the text as a
/// string when it is not JSON). As EventSource's `open` and `error`, "open" comes with each connection (the first and
/// every one after a drop: the server then sends what is now again) and "error" with each drop; both carry `null`.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub name: String,
    pub data: Value,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Client({})", self.inner.base)
    }
}

impl Client {
    /// `base` as "http://127.0.0.1:5050" (a trailing slash is dropped).
    pub fn new(base: &str) -> Client {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .proxy(None)
            .timeout_connect(Some(Duration::from_secs(5)))
            // fetch had no time limit; some calls wait on the internet (a playlist added, an update looked for)
            .timeout_global(Some(Duration::from_secs(600)))
            .build()
            .into();
        Client { inner: Arc::new(Inner { base: base.trim_end_matches('/').to_string(), agent }) }
    }

    pub fn base(&self) -> &str {
        &self.inner.base
    }

    /// The whole address of a path ("/api/x?y=1"); characters a URL cannot hold (spaces, Arabic) are %-encoded.
    pub fn url(&self, path: &str) -> String {
        let mut u = self.inner.base.clone();
        if !path.starts_with('/') {
            u.push('/');
        }
        u.push_str(&encode_path(path));
        u
    }

    /// `fetch(path)` then `.json()`.
    pub fn get(&self, path: &str) -> Result<Value, String> {
        json_of(self.inner.agent.get(self.url(path)).call())
    }

    /// `fetch(path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })`
    /// then `.json()`. `Value::Null` sends no body at all, as `fetch(path, { method: 'POST' })`.
    pub fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        let req = self.inner.agent.post(self.url(path));
        if body.is_null() {
            return json_of(req.send_empty());
        }
        let bytes = serde_json::to_vec(body).map_err(|e| e.to_string())?;
        json_of(req.header("Content-Type", "application/json").send(&bytes[..]))
    }

    /// The body as it is (pictures, thumbnails).
    pub fn get_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        let (status, body) = answer(self.inner.agent.get(self.url(path)).call())?;
        if (200..300).contains(&status) { Ok(body) } else { Err(error_of(status, &body)) }
    }

    /// A body of bytes (a picture) with its type; the answer as JSON.
    pub fn post_bytes(&self, path: &str, content_type: &str, body: Vec<u8>) -> Result<Value, String> {
        json_of(self.inner.agent.post(self.url(path)).header("Content-Type", content_type).send(&body[..]))
    }

    /// The event stream, read on its own thread. It reconnects by itself after a drop (after the server's `retry:`,
    /// 3 s until it sends one), as EventSource did; the thread ends at the first event after the receiver is dropped.
    pub fn events(&self) -> Receiver<Event> {
        let (tx, rx) = mpsc::channel();
        let base = self.inner.base.clone();
        let _ = std::thread::Builder::new().name("aca-client-events".into()).spawn(move || stream(&base, &tx));
        rx
    }
}

fn encode_path(p: &str) -> String {
    let mut out = String::with_capacity(p.len());
    for c in p.chars() {
        if c.is_ascii_alphanumeric() || "-._~!$&'()*+,;=:@/?%[]".contains(c) {
            out.push(c);
        } else {
            let mut b = [0u8; 4];
            for x in c.encode_utf8(&mut b).bytes() {
                out.push_str(&format!("%{x:02X}"));
            }
        }
    }
    out
}

type Res = Result<ureq::http::Response<ureq::Body>, ureq::Error>;

/// The status and the whole body, or NO_ANSWER when the server could not be reached or the answer was cut.
fn answer(res: Res) -> Result<(u16, Vec<u8>), String> {
    let mut r = res.map_err(|_| NO_ANSWER.to_string())?;
    let status = r.status().as_u16();
    let body = r.body_mut().with_config().limit(1 << 30).read_to_vec().map_err(|_| NO_ANSWER.to_string())?;
    Ok((status, body))
}

fn json_of(res: Res) -> Result<Value, String> {
    let (status, body) = answer(res)?;
    if !(200..300).contains(&status) {
        return Err(error_of(status, &body));
    }
    if body.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_slice(&body).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned())))
}

/// The message for an answer that is not OK, as the pages wrote it: `j.error || 'HTTP ' + r.status` (a body that is
/// not JSON, as the 404's "Not found", gives "HTTP 404"). `said()` tells the two apart.
fn error_of(status: u16, body: &[u8]) -> String {
    if let Ok(v) = serde_json::from_slice::<Value>(body) {
        if let Some(e) = v.get("error").and_then(Value::as_str).filter(|e| !e.is_empty()) {
            return e.to_string();
        }
    }
    format!("HTTP {status}")
}

/// The server's own words in an error, or None when it said nothing (no answer, or only a status): where a page wrote
/// `j.error || 'Could not add it'`, the caller falls back to its own words.
pub fn said(err: &str) -> Option<&str> {
    let bare = err == NO_ANSWER || (err.starts_with("HTTP ") && err[5..].bytes().all(|b| b.is_ascii_digit()));
    if bare { None } else { Some(err) }
}

// ---- the event stream ----

fn stream(base: &str, tx: &Sender<Event>) {
    let rest = base.split_once("://").map_or(base, |(_, r)| r);
    let (host, prefix) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let mut retry = Duration::from_millis(3000);
    let mut last_id = String::new();
    loop {
        if let Ok(body) = connect(host, prefix, &last_id) {
            if tx.send(Event { name: "open".into(), data: Value::Null }).is_err() {
                return;
            }
            if read_events(body, tx, &mut retry, &mut last_id) {
                return;
            }
        }
        if tx.send(Event { name: "error".into(), data: Value::Null }).is_err() {
            return;
        }
        std::thread::sleep(retry);
    }
}

fn bad(m: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.to_string())
}

fn connect(host: &str, prefix: &str, last_id: &str) -> io::Result<Box<dyn BufRead + Send>> {
    let addr = host.to_socket_addrs()?.next().ok_or_else(|| bad("no address"))?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(5))?;
    // the server sends a comment every 20 seconds: a minute of nothing is a dead connection
    s.set_read_timeout(Some(Duration::from_secs(60)))?;
    let _ = s.set_nodelay(true);
    let mut req = format!(
        "GET {prefix}/api/events HTTP/1.1\r\nHost: {host}\r\nAccept: text/event-stream\r\nCache-Control: no-cache\r\n"
    );
    if !last_id.is_empty() {
        req += &format!("Last-Event-ID: {last_id}\r\n");
    }
    req += "\r\n";
    s.write_all(req.as_bytes())?;
    let mut r = BufReader::new(s);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let code = line.split_whitespace().nth(1).and_then(|c| c.parse::<u16>().ok()).unwrap_or(0);
    let (mut chunked, mut len, mut ctype) = (false, None::<u64>, String::new());
    loop {
        line.clear();
        if r.read_line(&mut line)? == 0 {
            return Err(bad("cut"));
        }
        let l = line.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once(':') {
            let v = v.trim();
            match k.trim().to_ascii_lowercase().as_str() {
                "transfer-encoding" => chunked = v.to_ascii_lowercase().contains("chunked"),
                "content-length" => len = v.parse().ok(),
                "content-type" => ctype = v.to_ascii_lowercase(),
                _ => {}
            }
        }
    }
    if code != 200 || !ctype.starts_with("text/event-stream") {
        return Err(bad("not an event stream"));
    }
    let body: Box<dyn Read + Send> = if chunked {
        Box::new(Chunked { inner: r, left: 0, done: false })
    } else if let Some(n) = len {
        Box::new(r.take(n))
    } else {
        Box::new(r)
    };
    Ok(Box::new(BufReader::new(body)))
}

/// Reads events until the connection ends; true when the receiver is gone.
fn read_events(mut body: Box<dyn BufRead + Send>, tx: &Sender<Event>, retry: &mut Duration, last_id: &mut String) -> bool {
    let (mut name, mut data, mut has_data) = (String::new(), String::new(), false);
    let mut buf = Vec::new();
    let mut first = true;
    loop {
        buf.clear();
        match body.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => return false,
            Ok(_) => {}
        }
        if buf.pop() != Some(b'\n') {
            return false; // cut in the middle of a line: that event is dropped, as EventSource did
        }
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
        if first && buf.starts_with(&[0xEF, 0xBB, 0xBF]) {
            buf.drain(..3);
        }
        first = false;
        let line = String::from_utf8_lossy(&buf);
        if line.is_empty() {
            if has_data {
                if data.ends_with('\n') {
                    data.pop();
                }
                let v = serde_json::from_str(&data).unwrap_or_else(|_| Value::String(data.clone()));
                let n = if name.is_empty() { "message".to_string() } else { name.clone() };
                if tx.send(Event { name: n, data: v }).is_err() {
                    return true;
                }
            }
            name.clear();
            data.clear();
            has_data = false;
            continue;
        }
        if line.starts_with(':') {
            continue;
        }
        let (field, value) = match line.find(':') {
            Some(i) => (&line[..i], line[i + 1..].strip_prefix(' ').unwrap_or(&line[i + 1..])),
            None => (&line[..], ""),
        };
        match field {
            "event" => name = value.to_string(),
            "data" => {
                data.push_str(value);
                data.push('\n');
                has_data = true;
            }
            "id" if !value.contains('\0') => *last_id = value.to_string(),
            "retry" if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => {
                if let Ok(ms) = value.parse::<u64>() {
                    *retry = Duration::from_millis(ms);
                }
            }
            _ => {}
        }
    }
}

/// `Transfer-Encoding: chunked` taken off.
struct Chunked<R: BufRead> {
    inner: R,
    left: u64,
    done: bool,
}
impl<R: BufRead> Read for Chunked<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.done || out.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            let mut line = String::new();
            if self.inner.read_line(&mut line)? == 0 {
                self.done = true;
                return Ok(0);
            }
            let size = line.trim().split(';').next().unwrap_or("").trim();
            let n = u64::from_str_radix(size, 16).map_err(|_| bad("chunk size"))?;
            if n == 0 {
                self.done = true;
                return Ok(0);
            }
            self.left = n;
        }
        let want = (out.len() as u64).min(self.left) as usize;
        let got = self.inner.read(&mut out[..want])?;
        if got == 0 {
            self.done = true;
            return Ok(0);
        }
        self.left -= got as u64;
        if self.left == 0 {
            let mut crlf = String::new();
            self.inner.read_line(&mut crlf)?;
        }
        Ok(got)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_are_encoded() {
        assert_eq!(encode_path("/images/a b.png"), "/images/a%20b.png");
        assert_eq!(encode_path("/api/english/list?refresh=1"), "/api/english/list?refresh=1");
        assert_eq!(encode_path("/images/ص.png"), "/images/%D8%B5.png");
        assert_eq!(encode_path("/x#y\"z"), "/x%23y%22z");
    }
    #[test]
    fn errors_read_as_the_pages_showed_them() {
        assert_eq!(error_of(400, br#"{"ok":false,"error":"That key was refused"}"#), "That key was refused");
        assert_eq!(error_of(404, b"Not found"), "HTTP 404");
        assert_eq!(said("HTTP 404"), None);
        assert_eq!(said(NO_ANSWER), None);
        assert_eq!(said("That key was refused"), Some("That key was refused"));
        assert_eq!(error_of(500, b"<html>boom</html>"), "HTTP 500");
        assert_eq!(error_of(500, br#"{"ok":false}"#), "HTTP 500");
        assert_eq!(error_of(502, b""), "HTTP 502");
    }
}

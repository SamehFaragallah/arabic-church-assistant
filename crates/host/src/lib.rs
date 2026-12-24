//! What the parts of the app share: an HTTP request and answer (so each part can own its routes), and the `Host`, the
//! running app as its parts see it (folders, settings, events, log, history, the speech engine).
//!
//! `aca-server` is the Host and the HTTP server; `aca-media` and `aca-net` are `Module`s it asks for the routes it does
//! not know. The desktop program calls the same parts directly.
use aca_speech_api::SpeechEngine;
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One HTTP request, read whole.
pub struct Request {
    /// `GET`, `POST`, ...
    pub method: String,
    /// The path without the query, percent-decoded: `/api/settings`.
    pub path: String,
    /// The query's pairs, decoded, in order.
    pub query: Vec<(String, String)>,
    /// Header names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// The caller's address (`127.0.0.1`, a phone's ...).
    pub remote: String,
    /// It came in through the phone remote's HTTPS port or the tunnel (not this computer's own port).
    pub outside: bool,
}

impl Request {
    pub fn query(&self, key: &str) -> Option<&str> {
        self.query.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    /// The body as JSON (`{}` when it is empty or not JSON, as the old `readBody` gave).
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| Value::Object(Default::default()))
    }
    /// `"GET /api/settings"`: how the old server named its routes.
    pub fn route(&self) -> String {
        format!("{} {}", self.method, self.path)
    }
}

pub enum Body {
    Bytes(Vec<u8>),
    /// A file sent as it is (the server streams it and answers range requests).
    File(PathBuf),
    /// Sent as it is read, until it ends (Server-Sent Events).
    Stream(Box<dyn Read + Send>),
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Body,
}

impl Response {
    pub fn new(status: u16, content_type: &str, body: impl Into<Vec<u8>>) -> Self {
        Response { status, headers: vec![("Content-Type".into(), content_type.into())], body: Body::Bytes(body.into()) }
    }
    /// JSON, never cached (as the old `json(res, status, obj)`).
    pub fn json(status: u16, v: &Value) -> Self {
        let mut r = Response::new(status, "application/json; charset=utf-8", serde_json::to_vec(v).unwrap_or_default());
        r.headers.push(("Cache-Control".into(), "no-store".into()));
        r
    }
    pub fn ok(v: &Value) -> Self {
        Response::json(200, v)
    }
    /// `{ "error": message }`
    pub fn error(status: u16, message: &str) -> Self {
        Response::json(status, &serde_json::json!({ "error": message }))
    }
    pub fn text(status: u16, text: &str) -> Self {
        Response::new(status, "text/plain; charset=utf-8", text.as_bytes().to_vec())
    }
    pub fn file(path: impl Into<PathBuf>, content_type: &str) -> Self {
        Response { status: 200, headers: vec![("Content-Type".into(), content_type.into())], body: Body::File(path.into()) }
    }
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

/// The running app, as its parts see it.
pub trait Host: Send + Sync {
    /// The app's folder: `web/`, `assets/`, `engine/` are in it.
    fn root(&self) -> &Path;
    /// The folder of what this church keeps: `VF_DATA_DIR`, or `data` in the app's folder.
    fn data(&self) -> &Path;
    /// `4.0.0`
    fn version(&self) -> &str;
    /// One setting as it is now (`null` when there is none by that name). Keys of paid services are not settings.
    fn setting(&self, key: &str) -> Value;
    /// A key kept on this computer (`sonioxKey`, `esvKey`, `apiBibleKey`, ...), or `""`.
    fn secret(&self, name: &str) -> String;
    /// Changes settings as `POST /api/settings` does: cleaned, saved, and every console told.
    fn change_settings(&self, patch: Value);
    /// An event to every console, display and phone that listens (`/api/events`): the old `broadcast(event, data)`.
    fn broadcast(&self, event: &str, data: &Value);
    /// A line in today's log (`data/logs/<day>.log`): the old `logLine(tag, text)`.
    fn log_line(&self, tag: &str, text: &str);
    /// A line in today's history (`data/history/<day>.jsonl`): the old `history(kind, data)`.
    fn history(&self, kind: &str, data: Value);
    /// A notice in the corner of the consoles until it is cleared or `ms` pass (0: it stays): the old `notice(...)`.
    fn notice(&self, id: &str, text: &str, ms: u64);
    fn clear_notice(&self, id: &str);
    /// What is on the screen now (the old `screen` object).
    fn screen(&self) -> Value;
    /// Puts something on the screen as the old `setScreen(next, why)`.
    fn set_screen(&self, next: Value, why: &str);
    fn speech(&self) -> Arc<dyn SpeechEngine>;
}

/// A part of the app with routes of its own.
pub trait Module: Send + Sync {
    fn name(&self) -> &'static str;
    /// Answers the request if the route is this part's; `None` otherwise.
    fn handle(&self, req: &Request) -> Option<Response>;
    /// Called once when the app has started (timers, files read).
    fn start(&self) {}
    /// Called as the app closes.
    fn stop(&self) {}
}

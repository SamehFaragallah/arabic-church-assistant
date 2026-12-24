//! Off the interface thread: each request on a thread of its own, its answer back as a message; the event stream.
use crate::Message;
use aca_client::Client;
use iced::Task;
use iced::futures::SinkExt;
use iced::futures::channel::oneshot;

/// f on its own thread; its message comes back to update()
pub(crate) fn bg(f: impl FnOnce() -> Message + Send + 'static) -> Task<Message> {
    let (tx, rx) = oneshot::channel();
    let spawned = std::thread::Builder::new().name("aca-console-call".into()).spawn(move || {
        let _ = tx.send(f());
    });
    if spawned.is_err() {
        return Task::none();
    }
    Task::perform(async move { rx.await.ok() }, |m| m.unwrap_or(Message::Noop))
}

/// The server's events (EventSource('/api/events')), as messages: aca-client reads them on its own thread.
pub(crate) fn event_stream(base: &String) -> impl iced::futures::Stream<Item = Message> + use<> {
    let base = base.clone();
    iced::stream::channel(100, async move |out| {
        let rx = Client::new(&base).events();
        let _ = std::thread::Builder::new().name("aca-console-events".into()).spawn(move || {
            let mut out = out;
            while let Ok(e) = rx.recv() {
                if iced::futures::executor::block_on(out.send(Message::Event(e))).is_err() {
                    break;
                }
            }
        });
        std::future::pending::<()>().await
    })
}

/// A body of bytes with its name in X-File-Name (the page's fetch(…, { headers: { 'X-File-Name' } })): the answer as
/// JSON, or the server's "error".
pub(crate) fn upload(base: &str, path: &str, name: &str, content_type: &str, body: &[u8]) -> Result<serde_json::Value, String> {
    let url = format!("{}{}", base.trim_end_matches('/'), path);
    let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
    let mut r = agent
        .post(&url)
        .header("X-File-Name", &enc(name))
        .header("Content-Type", content_type)
        .send(body)
        .map_err(|_| aca_client::NO_ANSWER.to_string())?;
    let status = r.status().as_u16();
    let text = r.body_mut().read_to_string().unwrap_or_default();
    let j: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    if (200..300).contains(&status) {
        Ok(j)
    } else {
        Err(j.get("error").and_then(|e| e.as_str()).map(str::to_string).unwrap_or_else(|| format!("HTTP {status}")))
    }
}

/// encodeURIComponent
pub fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

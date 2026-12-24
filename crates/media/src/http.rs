//! Requests to the services (YouTube, the ESV, API.Bible, Google Fonts), each with its time limit, as the old
//! `fetchWithTimeout(url, ms, opts)` made them. An answer is given whatever its status (the callers look at it, as
//! `res.ok` / `res.status`); only a request that could not be made at all is an error.
use serde_json::Value;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Answer {
    /// `res.ok`
    pub fn ok(&self) -> bool {
        (200..=299).contains(&self.status)
    }
    /// `res.text()` (UTF-8, a byte-order mark left out, as fetch reads it)
    pub fn text(&self) -> String {
        let b = self.body.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&self.body);
        String::from_utf8_lossy(b).into_owned()
    }
    /// `res.json()`
    pub fn json(&self) -> Result<Value, String> {
        let b = self.body.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&self.body);
        serde_json::from_slice(b).map_err(|e| format!("the answer is not JSON ({e})"))
    }
}

#[allow(deprecated)] // (ring's provider has no post-quantum key exchange; the speech and net crates use it too)
fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        ureq::Agent::config_builder().http_status_as_error(false).proxy(None).tls_config(tls).build().into()
    })
}

const MAX_BODY: u64 = 64 * 1024 * 1024;

/// GET `url`, given up after `ms`.
pub fn get(url: &str, ms: u64, headers: &[(&str, &str)]) -> Result<Answer, String> {
    let mut rb = agent().get(url);
    for (k, v) in headers {
        rb = rb.header(*k, *v);
    }
    let res = rb.config().timeout_global(Some(Duration::from_millis(ms))).build().call();
    read(res)
}

/// POST `body` to `url`, given up after `ms`.
pub fn post(url: &str, ms: u64, headers: &[(&str, &str)], body: &[u8]) -> Result<Answer, String> {
    let mut rb = agent().post(url);
    for (k, v) in headers {
        rb = rb.header(*k, *v);
    }
    let res = rb.config().timeout_global(Some(Duration::from_millis(ms))).build().send(body);
    read(res)
}

fn read(res: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Answer, String> {
    let mut res = res.map_err(|e| e.to_string())?;
    let status = res.status().as_u16();
    let body = res.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(|e| e.to_string())?;
    Ok(Answer { status, body })
}

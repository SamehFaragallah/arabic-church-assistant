//! Where the brain reads what the page fetched for itself (fetch / api.get of public/app.js): the set prayers, which
//! English translations this PC has and their text, YouTube's videos for a hymn. The app gives it the console's own
//! `aca_client::Client`; the tests give a stand-in.
use serde_json::Value;

pub trait Source: Send + Sync {
    /// GET path -> the body (an HTTP error is an Err)
    fn get_bytes(&self, path: &str) -> Result<Vec<u8>, String>;
    /// GET path -> JSON
    fn get(&self, path: &str) -> Result<Value, String> {
        let b = self.get_bytes(path)?;
        serde_json::from_slice(&b).map_err(|e| format!("{path}: {e}"))
    }
}

impl Source for aca_client::Client {
    fn get_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        aca_client::Client::get_bytes(self, path)
    }
    fn get(&self, path: &str) -> Result<Value, String> {
        aca_client::Client::get(self, path)
    }
}

/// encodeURIComponent
pub fn uri_component(s: &str) -> String {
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

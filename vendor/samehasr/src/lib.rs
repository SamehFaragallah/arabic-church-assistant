pub mod audio;
pub mod boost;
pub mod cpu;
pub mod engine;
pub mod gguf;
pub mod gguf_write;
pub mod mem;
pub mod models;
pub mod prof;
pub mod quant;
pub mod selftest;
pub mod server;
pub mod tensor;
#[cfg(feature = "gpu")]
pub mod gpu;

/// A warning on the error stream (the server's log), once per distinct text.
pub fn warn_once(msg: &str) {
    static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.iter().any(|m| m == msg) {
        eprintln!("warning: {msg}");
        seen.push(msg.to_string());
    }
}

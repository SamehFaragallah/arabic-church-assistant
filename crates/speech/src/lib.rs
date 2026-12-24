//! The speech engine's sound-to-text core (stage A of the port of the old `engine/*.py`): the model in this process,
//! the voice and singing detectors, the music meter, sentence cutting, the model's text rules, and the pipeline that
//! turns 512-sample frames of 16 kHz sound into the old engine's events. Microphones, loopback, Soniox and recordings
//! (stage B) sit on top of [`pipeline::Pipeline`]; Soniox is [`soniox`].
pub mod asr;
pub mod check;
pub mod decode;
pub mod devices;
pub mod engine;
pub mod gain;
pub mod input;
pub mod kind;
pub mod live;
#[cfg(target_os = "macos")]
pub mod mac;
pub mod model;
pub mod music;
pub mod opus;
pub mod pipeline;
pub mod play;
pub mod recorder;
pub mod resample;
pub mod rules;
pub mod segmenter;
pub mod soniox;
pub mod speech;
pub mod system;
pub mod vad;
#[cfg(windows)]
pub mod wasapi;
pub mod wav;

pub use speech::Speech;

/// The sound everything here works on: 16 kHz mono, in frames of 512 samples (32 ms: the voice detector's frame).
pub const RATE: usize = 16000;
pub const FRAME: usize = 512;
pub const FRAME_S: f64 = FRAME as f64 / RATE as f64;

/// Where the engine's files are (`engine/` in the app's folder): the model's folder, `silero_vad.onnx`,
/// `sound_kind.onnx`. `VF_ENGINE_DIR` overrides; else `engine` beside the program, or the workspace's `engine/`.
pub fn engine_dir() -> std::path::PathBuf {
    if let Ok(d) = std::env::var("VF_ENGINE_DIR") {
        return d.into();
    }
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("engine"))) {
        if d.join("silero_vad.onnx").is_file() {
            return d;
        }
    }
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("engine")
}

/// The wall clock in seconds (Python's `time.time()`): sentences' `start` is on it, as the old engine's was.
pub fn wall() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// A lock that a panic elsewhere does not spoil.
pub(crate) fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Python's `str.isspace()`: Unicode White_Space and the four information separators (U+001C to U+001F).
pub(crate) fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Python's `s.split()`.
pub(crate) fn py_split(s: &str) -> Vec<&str> {
    s.split(py_space).filter(|w| !w.is_empty()).collect()
}

/// Python's `s.strip()`.
pub(crate) fn py_strip(s: &str) -> &str {
    s.trim_matches(py_space)
}

/// Python's `f"{x:g}"` (6 significant digits, no trailing zeros).
pub fn fmt_g(x: f64) -> String {
    if !x.is_finite() {
        return format!("{x}");
    }
    if x == 0.0 {
        return "0".into();
    }
    let e = format!("{:.5e}", x);
    let exp: i32 = e.split('e').nth(1).and_then(|v| v.parse().ok()).unwrap_or(0);
    if (-4..6).contains(&exp) {
        let s = format!("{:.*}", (5 - exp).max(0) as usize, x);
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
    } else {
        let (m, _) = e.split_once('e').unwrap_or((&e, ""));
        let m = if m.contains('.') { m.trim_end_matches('0').trim_end_matches('.') } else { m };
        format!("{m}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
    }
}

/// Python's `round(x, n)` (to show numbers in events as the old engine did).
pub fn py_round(x: f64, n: usize) -> f64 {
    format!("{:.*}", n, x).parse().unwrap_or(x)
}

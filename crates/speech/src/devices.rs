//! Sound devices: the names as the old `audio_io.py` matched them (a church's saved choice of microphone finds its
//! device by either of the names Windows gives it), and the lists the app shows.
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

/// What the app calls the microphone used when none is chosen.
pub const DEFAULT_MIC: &str = if cfg!(target_os = "macos") { "the Mac's default microphone" } else { "the Windows default microphone" };
/// The label of that input.
pub const DEFAULT_MIC_LABEL: &str = if cfg!(target_os = "macos") { "The Mac's default microphone" } else { "Windows default microphone" };

static NUMBERED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(^|[(\s])\d{1,2}- +").expect("pattern"));

/// A device's name without the number Windows gives it when it sees it again as another one ("2- Microphone (...)",
/// "Microphone (2- UMC204HD 192k)"), in small letters: the same device by either name.
pub fn device_key(name: &str) -> String {
    let low = name.to_lowercase();
    crate::py_split(&NUMBERED.replace_all(&low, "$1")).join(" ")
}

/// The same device, though Windows may have changed its name a little ("2- Microphone (...)").
pub fn same_device(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let (a, b) = (device_key(a), device_key(b));
    a == b || b.contains(&a) || a.contains(&b)
}

pub fn has_device<S: AsRef<str>>(names: &[S], name: &str) -> bool {
    names.iter().any(|n| same_device(n.as_ref(), name))
}

/// The chosen microphone among `names`: its own name first, then the same device numbered by Windows ("Microphone (2-
/// UMC204HD 192k)" for the "Microphone (UMC204HD 192k)" chosen before, which until 3.4.17 counted as not connected).
pub fn pick_mic<S: AsRef<str>>(names: &[S], name: &str) -> Option<usize> {
    let name = crate::py_strip(name);
    if name.is_empty() {
        return None;
    }
    if let Some(i) = names.iter().position(|n| n.as_ref() == name) {
        return Some(i);
    }
    let key = device_key(name);
    names.iter().position(|n| device_key(n.as_ref()) == key)
}

/// The microphone to open for the choice `name` among `mics` (name, is the default): (its name, the chosen one was not
/// there and the default is used meanwhile). None: no microphone at all. The fallback is said once, as a warning.
pub fn choose_mic(mics: &[(String, bool)], name: &str, warn: &dyn Fn(String)) -> Option<(String, bool)> {
    let names: Vec<&str> = mics.iter().map(|m| m.0.as_str()).collect();
    if let Some(i) = pick_mic(&names, name) {
        return Some((mics[i].0.clone(), false));
    }
    let fallback = !crate::py_strip(name).is_empty();
    if fallback {
        warn(format!("The microphone “{}” isn't connected. Using {DEFAULT_MIC} until it is back.", crate::py_strip(name)));
    }
    mics.iter().find(|m| m.1).or(mics.first()).map(|m| (m.0.clone(), fallback))
}

/// A speaker by name (audio_io._find): its own name, else one that is the same device.
pub fn find_device<S: AsRef<str>>(names: &[S], name: &str) -> Option<usize> {
    if name.is_empty() {
        return None;
    }
    names.iter().position(|n| n.as_ref() == name).or_else(|| names.iter().position(|n| same_device(n.as_ref(), name)))
}

/// What the device watch compares: (microphones' names sorted, the default one, speakers' names sorted, the default).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Sig {
    pub mics: Vec<String>,
    pub mic: String,
    pub speakers: Vec<String>,
    pub speaker: String,
}

/// engine.py `device_sig`.
pub fn device_sig(d: &Value) -> Sig {
    let names = |k: &str| -> Vec<String> {
        let mut v: Vec<String> = d[k].as_array().map(|a| a.iter().filter_map(|m| m["name"].as_str().map(String::from)).collect()).unwrap_or_default();
        v.sort();
        v
    };
    let default = |k: &str| -> String {
        d[k].as_array().and_then(|a| a.iter().find(|m| m["default"].as_bool().unwrap_or(false))).and_then(|m| m["name"].as_str()).unwrap_or("").to_string()
    };
    Sig { mics: names("mics"), mic: default("mics"), speakers: names("speakers"), speaker: default("speakers") }
}

/// The list as the app gets it: `{ mics: [{name, default}], speakers: [...], error, loopback, os }`.
pub fn list_json(mics: &[(String, bool)], speakers: &[(String, bool)], error: &str) -> Value {
    let one = |v: &[(String, bool)]| -> Value { v.iter().map(|(n, d)| json!({"name": n, "default": d})).collect() };
    // (a Mac: Core Audio; its own sound can't be listened to without extra software)
    let mac = cfg!(target_os = "macos");
    json!({"mics": one(mics), "speakers": one(speakers), "error": error, "loopback": !mac,
           "os": if mac { "darwin" } else if cfg!(windows) { "win32" } else { "linux" }})
}

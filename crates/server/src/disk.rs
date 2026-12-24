//! The log (data\logs\<day>.log) and the history (data\history\<day>.jsonl), and the clock they are written with.
//!
//! The log's and the history's lines go into their files a moment later, together, without the app waiting for the disk
//! (5 Dec, a test copy: the words still being said are logged several times a second, and while the disk was slow to
//! answer, each line held everything up, the slides, the display and the phone, for up to 9.6 s at a time; once 41 s).
//! In order; whatever is still waiting when the app ends is written then.
use chrono::{Datelike, Local, Timelike};
use indexmap::IndexMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// `Date.now()`
pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
/// `today()`: this computer's date, 2026-12-21
pub fn today() -> String {
    let d = Local::now();
    format!("{}-{:02}-{:02}", d.year(), d.month(), d.day())
}
/// A time of day as the old pages showed it (toLocaleTimeString in English): 02:15 PM, or 02:15:07 PM
pub fn clock(ms: u64, seconds: bool) -> String {
    use chrono::TimeZone;
    let Some(t) = Local.timestamp_millis_opt(ms as i64).single() else { return String::new() };
    t.format(if seconds { "%I:%M:%S %p" } else { "%I:%M %p" }).to_string()
}

#[derive(Default)]
struct Queue {
    files: IndexMap<PathBuf, String>,
    busy: bool,
}

/// `writeLater(file, text)` and its writer.
#[derive(Clone, Default)]
pub struct Disk {
    q: Arc<Mutex<Queue>>,
    /// held while a file is being written: the lines of a file go in in order
    writing: Arc<Mutex<()>>,
}

fn append(file: &Path, text: &str) {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // (the log and the history are a nice-to-have)
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = f.write_all(text.as_bytes());
    }
}

impl Disk {
    pub fn write_later(&self, file: PathBuf, text: &str) {
        let mut q = self.q.lock().unwrap_or_else(|e| e.into_inner());
        q.files.entry(file).or_default().push_str(text);
        if !q.busy {
            q.busy = true;
            let me = self.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(250));
                me.write_waiting();
            });
        }
    }
    fn write_waiting(&self) {
        loop {
            let _w = self.writing.lock().unwrap_or_else(|e| e.into_inner());
            let next = {
                let mut q = self.q.lock().unwrap_or_else(|e| e.into_inner());
                match q.files.shift_remove_index(0) {
                    Some(x) => x,
                    None => {
                        q.busy = false;
                        return;
                    }
                }
            };
            append(&next.0, &next.1);
        }
    }
    /// `writeAllNow()`: everything waiting, now (when the app ends; tests).
    pub fn flush(&self) {
        let _w = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let files = std::mem::take(&mut self.q.lock().unwrap_or_else(|e| e.into_inner()).files);
        for (f, t) in &files {
            append(f, t);
        }
    }
}

/// `logLine(src, msg)`: a line with the time, never a key
pub fn log_text(src: &str, msg: &str) -> String {
    let d = Local::now();
    let mut flat = String::with_capacity(msg.len());
    // (/\s*[\r\n]+\s*/g -> ' / ')
    let mut chars = msg.chars().peekable();
    let mut pending_space = String::new();
    while let Some(c) = chars.next() {
        if c == '\r' || c == '\n' {
            while chars.peek().is_some_and(|&n| crate::js::is_space(n)) {
                chars.next();
            }
            pending_space.clear();
            flat.push_str(" / ");
        } else if crate::js::is_space(c) {
            pending_space.push(c);
        } else {
            flat.push_str(&pending_space);
            pending_space.clear();
            flat.push(c);
        }
    }
    flat.push_str(&pending_space);
    format!("{:02}:{:02}:{:02}.{:03}  {:<7} {}\n", d.hour(), d.minute(), d.second(), d.timestamp_subsec_millis().min(999), src, flat)
}

/// Old logs, and old recordings of services, are cleared out.
pub fn prune_old(dir: &Path, days: f64, keep: impl Fn(&str) -> bool) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !keep(&name) {
            continue;
        }
        let old = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age.as_secs_f64() * 1000.0 > days * 86400000.0);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

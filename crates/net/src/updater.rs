//! Updates by themselves (Settings -> About -> "Update by itself", on unless turned off). While the app runs it asks
//! GitHub for the newest release, soon after starting and then every two hours.
//!
//! Windows: a newer one's Update zip (the program's own files, the same zip a church would extract by hand) is
//! downloaded when the app is not listening, checked against the SHA-256 the release gives for it, and unpacked in
//! data\updates. It goes in the next time the app opens, before anything else is loaded (or at once with Restart now):
//! every file it replaces is kept first and put back if anything goes wrong, and the app starts again on the new files.
//! A running program can't be overwritten on Windows, but it can be renamed: the old one is moved aside
//! (`<name>.old`) and removed at a later start.
//!
//! Mac (UNTESTED in this port: it needs a signed Mac app and macOS's own tools): a signed app can't have its files
//! changed one by one, so the whole new app comes: the release's zip for this Mac's kind of chip (downloaded only while
//! the app is not listening, and going on from where it stopped the next time). It is checked against the release's
//! SHA-256, unpacked with ditto in data/updates and checked by macOS itself: signed and unchanged since, by the same
//! developer as this app, accepted by Gatekeeper, new enough for this Mac. It goes in as the app closes, or at once
//! with Update now (the new one opens by itself): the app's Contents folder is swapped for the new one's, so it stays
//! the same app in Applications and in the Dock. The old one's files are kept until the new one has started.
//!
//! Never in a folder that is a git checkout (the developer's own), nor where the files can't be written; then, and for a
//! release with nothing for this computer, the console says a new version is out, with its download page.
//!
//! Port of updater.js. [`Updater`] is the old `createUpdater` (its operations block until they are done; the timers
//! are threads); [`apply_staged`] (Windows) and [`mac_staged`] + [`apply_staged_mac`] (a Mac) are what the program's
//! `main` calls before anything else, and as it closes.
use crate::{http_agent, js, lock};
use aca_host::{Host, Module, Request, Response};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const REPO: &str = "SamehFaragallah/arabic-church-assistant";

/// Where the releases are asked for: GitHub's API for the app's repository (`ACA_UPDATE_API` replaces it, as before).
pub fn default_api() -> String {
    let api = std::env::var("ACA_UPDATE_API")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("https://api.github.com/repos/{REPO}"));
    api.trim_end_matches('/').to_string()
}

/// How long it waits, in ms (as the old updater did; tests make them short).
#[derive(Clone, Copy, Debug)]
pub struct Waits {
    /// Asked this long after the app opens (1 Dec 2026: at a minute and a half, an app opened and closed again never
    /// asked, and the update came only with Check now) ...
    pub first: u64,
    /// ... then every 2 hours.
    pub every: u64,
    /// Not downloaded while the app listens: looked at again this often.
    pub listening: u64,
    /// A Mac's download, stopped while the app listens: looked at again this often.
    pub download_listening: u64,
    /// `POST /api/update/check` answers within this long (a long download goes on, and the page asks again).
    pub answer: u64,
    /// An update put in at once (the app was opened a moment ago and is not in use): the app restarts after this long.
    pub restart: u64,
    /// Restart now: the app restarts this long after answering.
    pub restart_route: u64,
    /// "Updated to ..." is said this long after the new version opened.
    pub applied_notice: u64,
    /// The old version's files moved aside are removed this long after the new one has started.
    pub aside: u64,
    /// GitHub's answers (the list of releases, an Update json) are given up after this long.
    pub json_timeout: u64,
    /// The Update zip is given up after this long.
    pub zip_timeout: u64,
    /// A Mac's download is given up after this long with nothing coming.
    pub stalled: u64,
}

impl Default for Waits {
    fn default() -> Self {
        Waits {
            first: 8_000,
            every: 2 * 3_600_000,
            listening: 60_000,
            download_listening: 15_000,
            answer: 8_000,
            restart: 1_200,
            restart_route: 300,
            applied_notice: 4_000,
            aside: 20_000,
            json_timeout: 30_000,
            zip_timeout: 15 * 60_000,
            stalled: 120_000,
        }
    }
}

pub type Flag = Arc<dyn Fn() -> bool + Send + Sync>;
pub type Action = Arc<dyn Fn() + Send + Sync>;
/// `notice(key, message, action, ms)` as the server's `notice_with`: `action` is a button, `{ label, post }` (sent to
/// the server) or `{ label, open }` (a web page); `ms` 0: it stays.
pub type NoticeFn = Arc<dyn Fn(&str, &str, Option<Value>, u64) + Send + Sync>;
/// A program run and its answer (macOS's tools); tests stand in for them.
pub type RunFn = Arc<dyn Fn(&str, &[String], u64) -> CmdOut + Send + Sync>;

/// What the old `createUpdater(o)` took besides the app's folders and version (those come from the `Host`).
#[derive(Clone)]
pub struct UpdaterOptions {
    /// The desktop program: only it puts updates in (otherwise a new version is only said). Off by default.
    pub desktop: bool,
    /// The app is listening (`None`: the Host's speech engine says).
    pub is_listening: Option<Flag>,
    /// Updates by themselves: `settings.autoUpdate !== false` (`None`: the Host's setting says).
    pub enabled: Option<Flag>,
    /// The app was opened a moment ago and nothing is going on (not listening, nothing on the screen): an update found
    /// then goes in at once (the app restarts by itself in about a second), instead of waiting for the next time it
    /// opens. `None`: less than 3 minutes since the `Updater` was made, not listening and the screen clear.
    pub idle: Option<Flag>,
    /// Starts the app again (the old hub's `restart`): the desktop program closes and opens again, and the update goes
    /// in as it opens ([`apply_staged`]; a Mac: as it closes, [`apply_staged_mac`]).
    pub restart: Option<Action>,
    /// The notice with its button (`None`: the Host's `notice`, which has no button).
    pub notice: Option<NoticeFn>,
    /// The release feed: GitHub's API for the repository ([`default_api`]).
    pub api: String,
    /// `std::env::consts::OS`: `windows`, `macos`, ...
    pub platform: String,
    /// `std::env::consts::ARCH`: a Mac's download is for `aarch64` (Apple Silicon) or Intel.
    pub arch: String,
    /// A Mac: the app this program runs in (`None`: found from the program's path).
    pub bundle: Option<PathBuf>,
    /// Runs macOS's tools (`None`: [`run_cmd`]).
    pub run: Option<RunFn>,
    pub waits: Waits,
}

impl Default for UpdaterOptions {
    fn default() -> Self {
        UpdaterOptions {
            desktop: false,
            is_listening: None,
            enabled: None,
            idle: None,
            restart: None,
            notice: None,
            api: default_api(),
            platform: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            bundle: None,
            run: None,
            waits: Waits::default(),
        }
    }
}

/// An update put in as the app opened (or, on a Mac, as it closed).
#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    /// The version that was running.
    pub from: String,
    /// The version now in the app's folder.
    pub to: String,
    /// The app must start again on the new files (always true when an update went in).
    pub relaunch: bool,
}

/// A program's answer: its exit code (1 when it could not run or was stopped), what it wrote and its errors.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CmdOut {
    pub code: i32,
    pub out: String,
    pub err: String,
}

// ------------------------------------------------------------------------------------------------ small helpers

/// Is version a newer than b ("3.4.10" > "3.4.9").
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |s: &str| -> Vec<f64> {
        s.strip_prefix('v').unwrap_or(s).split(['.', '-']).map(|n| js::parse_int(n).map_or(0.0, |x| x as f64)).collect()
    };
    let (x, y) = (parts(a), parts(b));
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (x.get(i).copied().unwrap_or(0.0), y.get(i).copied().unwrap_or(0.0));
        if p != q {
            return p > q;
        }
    }
    false
}

/// A path inside the app's folder, from the zip: never absolute, never "..", never into the data folder's own records.
pub fn safe_rel(name: &str) -> Option<String> {
    let n = name.replace('\\', "/");
    let drive = n.len() >= 2 && n.as_bytes()[0].is_ascii_alphabetic() && n.as_bytes()[1] == b':';
    if n.is_empty() || n.starts_with('/') || drive || n.split('/').any(|s| s.is_empty() || s == "." || s == "..") {
        return None;
    }
    let l = n.to_ascii_lowercase();
    const KEPT: [&str; 7] =
        ["data/updates/", "data/history/", "data/logs/", "data/recordings/", "data/reports/", "data/images/", ".git/"];
    if KEPT.iter().any(|k| l.starts_with(k)) || l == "settings.json" {
        return None;
    }
    Some(n)
}

const CRC_TABLE: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
};

/// The zip's CRC-32 of some bytes (`zlib.crc32`).
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c = CRC_TABLE[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// One file of a zip.
#[derive(Clone, Debug, PartialEq)]
pub struct ZipEntry {
    pub name: String,
    pub data: Vec<u8>,
}

/// The zip's files (stored or deflated; our Update zips are well under 4 GB), in the order of its list.
pub fn unzip(buf: &[u8]) -> Result<Vec<ZipEntry>, String> {
    let mut out = Vec::new();
    unzip_each(buf, |name, data| {
        out.push(ZipEntry { name: name.into(), data });
        Ok(())
    })?;
    Ok(out)
}

/// [`unzip`], one file at a time: each is given to `each` as soon as it is read and checked (so a big package is never
/// held twice). An error from `each` stops it.
pub fn unzip_each(buf: &[u8], mut each: impl FnMut(&str, Vec<u8>) -> Result<(), String>) -> Result<(), String> {
    let u16at = |i: usize| buf.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let u32at = |i: usize| buf.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let damaged = || "the zip is damaged".to_string();
    let mut end = None;
    if buf.len() >= 22 {
        let lowest = (buf.len() - 22).saturating_sub(65535);
        let mut i = buf.len() - 22;
        loop {
            if u32at(i) == Some(0x0605_4b50) {
                end = Some(i);
                break;
            }
            if i == lowest {
                break;
            }
            i -= 1;
        }
    }
    let Some(end) = end else { return Err("not a zip file".into()) };
    let count = u16at(end + 10).ok_or_else(damaged)?;
    let mut p = u32at(end + 16).ok_or_else(damaged)? as usize;
    let len = buf.len();
    for _ in 0..count {
        if u32at(p) != Some(0x0201_4b50) {
            return Err(damaged());
        }
        let flags = u16at(p + 8).ok_or_else(damaged)?;
        let method = u16at(p + 10).ok_or_else(damaged)?;
        let crc = u32at(p + 16).ok_or_else(damaged)?;
        let csize = u32at(p + 20).ok_or_else(damaged)? as usize;
        let usize_ = u32at(p + 24).ok_or_else(damaged)? as usize;
        let nlen = u16at(p + 28).ok_or_else(damaged)?;
        let elen = u16at(p + 30).ok_or_else(damaged)?;
        let clen = u16at(p + 32).ok_or_else(damaged)?;
        let at = u32at(p + 42).ok_or_else(damaged)? as usize;
        let raw_name = &buf[(p + 46).min(len)..(p + 46 + nlen).min(len)];
        let name: String = if flags & 0x800 != 0 {
            String::from_utf8_lossy(raw_name).into_owned()
        } else {
            raw_name.iter().map(|&b| b as char).collect()
        };
        p += 46 + nlen + elen + clen;
        if name.ends_with('/') || name.ends_with('\\') {
            continue;
        }
        if u32at(at) != Some(0x0403_4b50) {
            return Err(damaged());
        }
        let start = at + 30 + u16at(at + 26).ok_or_else(damaged)? + u16at(at + 28).ok_or_else(damaged)?;
        let raw = &buf[start.min(len)..(start + csize).min(len)];
        let data = match method {
            0 => raw.to_vec(),
            8 => inflate_raw(raw, usize_)?,
            _ => return Err(format!("{name}: packed in a way this app can't read ({method})")),
        };
        if data.len() != usize_ {
            return Err(format!("{name} came out the wrong size"));
        }
        if crc32(&data) != crc {
            return Err(format!("{name} came out different"));
        }
        each(&name, data)?;
    }
    Ok(())
}

// raw deflate; stops when the stream ends (or once it is bigger than the zip says: the size check then says so)
fn inflate_raw(raw: &[u8], expect: usize) -> Result<Vec<u8>, String> {
    let mut d = flate2::Decompress::new(false);
    let mut out = Vec::with_capacity(expect.min(64 << 20));
    loop {
        if out.capacity() - out.len() < 32 * 1024 {
            out.reserve(256 * 1024);
        }
        let (i0, o0) = (d.total_in(), d.total_out());
        let st = d
            .decompress_vec(&raw[(i0 as usize).min(raw.len())..], &mut out, flate2::FlushDecompress::Finish)
            .map_err(|e| e.to_string())?;
        if matches!(st, flate2::Status::StreamEnd) || out.len() > expect {
            return Ok(out);
        }
        if d.total_in() == i0 && d.total_out() == o0 {
            return Err("unexpected end of file".into());
        }
    }
}

// JS truthiness of a JSON value
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

// a JSON value as a template literal writes it (`${x}`)
fn tmpl(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => match n.as_f64() {
            Some(x) if x.fract() == 0.0 && x.abs() < 1e21 => format!("{}", x as i128),
            _ => n.to_string(),
        },
        Some(Value::Array(a)) => {
            a.iter().map(|x| if x.is_null() { String::new() } else { tmpl(Some(x)) }).collect::<Vec<_>>().join(",")
        }
        Some(Value::Object(_)) => "[object Object]".into(),
        Some(Value::Bool(b)) => b.to_string(),
    }
}

// `x.toFixed(1)` (a value exactly half way goes up, as JS does)
fn to_fixed1(x: f64) -> String {
    let q = x * 4.0;
    if x.is_finite() && q.fract() == 0.0 && (q as i64) % 2 != 0 {
        return format!("{:.1}", (x * 10.0).ceil() / 10.0);
    }
    format!("{x:.1}")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn ends_ci(s: &str, end: &str) -> bool {
    s.len() >= end.len() && s.is_char_boundary(s.len() - end.len()) && s[s.len() - end.len()..].eq_ignore_ascii_case(end)
}

fn starts_ci(s: &str, start: &str) -> bool {
    s.len() >= start.len() && s.is_char_boundary(start.len()) && s[..start.len()].eq_ignore_ascii_case(start)
}

// `/^UPDATE-[^/\\]*\.txt$/i`: what to do by hand, nothing to do here
fn is_update_note(name: &str) -> bool {
    name.len() >= 11
        && starts_ci(name, "UPDATE-")
        && ends_ci(name, ".txt")
        && !name[7..name.len() - 4].contains(['/', '\\'])
}

fn read_json(p: &Path) -> Option<Value> {
    let b = fs::read(p).ok()?;
    let s = String::from_utf8_lossy(&b);
    serde_json::from_str(s.strip_prefix('\u{feff}').unwrap_or(&s)).ok()
}

// as `JSON.stringify(v, null, 1)`, written whole or not at all
fn write_json(p: &Path, v: &Value) -> io::Result<()> {
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    let mut out = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut out, serde_json::ser::PrettyFormatter::with_indent(b" "));
    v.serialize(&mut ser).map_err(io::Error::other)?;
    let mut tmp = p.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, &out)?;
    fs::rename(&tmp, p)
}

fn rm(p: &Path) {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => {
            let _ = fs::remove_dir_all(p);
        }
        Ok(_) => {
            let _ = fs::remove_file(p);
        }
        Err(_) => {}
    }
}

struct Places {
    u: PathBuf,
    staged: PathBuf,
    applied: PathBuf,
    failed: PathBuf,
    /// files of an older version moved aside because they were in use (new: see `copy_waiting`)
    leftovers: PathBuf,
}

fn places(data: &Path) -> Places {
    let u = data.join("updates");
    Places {
        staged: u.join("staged.json"),
        applied: u.join("applied.json"),
        failed: u.join("failed.json"),
        leftovers: u.join("leftovers.json"),
        u,
    }
}

// a path in the zip's or the list's form (`web/app.js`) under a folder
fn under(base: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(base.to_path_buf(), |p, s| p.join(s))
}

fn is_git(root: &Path) -> bool {
    root.join(".git").exists()
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".update-probe-{}", std::process::id()));
    fs::write(&probe, b"").is_ok() && fs::remove_file(&probe).is_ok()
}

// an error as Node named it (`EBUSY`, `EPERM`, ...), else its own words
fn code_of(e: &io::Error) -> String {
    #[cfg(windows)]
    let code = match e.raw_os_error() {
        Some(32 | 33 | 170) => Some("EBUSY"),
        Some(5) => Some("EPERM"),
        Some(2 | 3) => Some("ENOENT"),
        Some(17) => Some("EXDEV"),
        Some(39 | 112) => Some("ENOSPC"),
        Some(80 | 183) => Some("EEXIST"),
        _ => None,
    };
    #[cfg(unix)]
    let code = match e.raw_os_error() {
        Some(1) => Some("EPERM"),
        Some(2) => Some("ENOENT"),
        Some(13) => Some("EACCES"),
        Some(16) => Some("EBUSY"),
        Some(17) => Some("EEXIST"),
        Some(18) => Some("EXDEV"),
        Some(21) => Some("EISDIR"),
        Some(26) => Some("ETXTBSY"),
        Some(28) => Some("ENOSPC"),
        Some(30) => Some("EROFS"),
        _ => None,
    };
    #[cfg(not(any(windows, unix)))]
    let code: Option<&str> = None;
    code.map_or_else(|| e.to_string(), str::to_string)
}

// in use by a program (or not allowed): worth waiting for, or moving aside
fn busy(e: &io::Error) -> bool {
    matches!(code_of(e).as_str(), "EBUSY" | "EPERM" | "EACCES" | "ETXTBSY")
}

// is the file already the same as the new one
fn same(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else { return false };
    if ma.len() != mb.len() {
        return false;
    }
    let (Ok(mut fa), Ok(mut fb)) = (fs::File::open(a), fs::File::open(b)) else { return false };
    let (mut ba, mut bb) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        match (fill(&mut fa, &mut ba), fill(&mut fb, &mut bb)) {
            (Ok(x), Ok(y)) if x == y => {
                if x == 0 {
                    return true;
                }
                if ba[..x] != bb[..x] {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

fn fill(f: &mut fs::File, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        let k = f.read(&mut buf[n..])?;
        if k == 0 {
            break;
        }
        n += k;
    }
    Ok(n)
}

// the date and time on this computer's clock: year, month, day, hour, minute, second, ms
#[allow(unreachable_code)]
fn local_now() -> [u32; 7] {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct WinTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            ms: u16,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetLocalTime(t: *mut WinTime);
        }
        let mut t = WinTime { year: 0, month: 0, day_of_week: 0, day: 0, hour: 0, minute: 0, second: 0, ms: 0 };
        // SAFETY: GetLocalTime only fills in the struct it is given.
        unsafe { GetLocalTime(&mut t) };
        let _ = t.day_of_week;
        return [t.year, t.month, t.day, t.hour, t.minute, t.second, t.ms].map(u32::from);
    }
    #[cfg(unix)]
    {
        #[repr(C)]
        struct Tm {
            sec: i32,
            min: i32,
            hour: i32,
            mday: i32,
            mon: i32,
            year: i32,
            wday: i32,
            yday: i32,
            isdst: i32,
            gmtoff: i64,
            zone: *const u8,
        }
        unsafe extern "C" {
            fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
        }
        let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let secs = d.as_secs() as i64;
        let mut tm =
            Tm { sec: 0, min: 0, hour: 0, mday: 0, mon: 0, year: 0, wday: 0, yday: 0, isdst: 0, gmtoff: 0, zone: std::ptr::null() };
        // SAFETY: localtime_r only reads the time given and fills in the struct given (laid out as on 64-bit macOS and
        // Linux).
        if !unsafe { localtime_r(&secs, &mut tm) }.is_null() {
            let _ = (tm.wday, tm.yday, tm.isdst, tm.gmtoff, tm.zone);
            return [
                (tm.year + 1900) as u32,
                (tm.mon + 1) as u32,
                tm.mday as u32,
                tm.hour as u32,
                tm.min as u32,
                tm.sec as u32,
                d.subsec_millis(),
            ];
        }
    }
    utc_now()
}

// (where the local time can't be had) the time in UTC
#[cfg_attr(windows, allow(dead_code))]
fn utc_now() -> [u32; 7] {
    let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let (days, rem) = ((d.as_secs() / 86_400) as i64, d.as_secs() % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    [year as u32, month as u32, day as u32, (rem / 3600) as u32, (rem / 60 % 60) as u32, (rem % 60) as u32, d.subsec_millis()]
}

// (as the app opens, before its log is there) a line in today's log, as the server's log writes them
fn log_to(data: &Path, msg: &str) {
    let [y, mo, d, h, mi, s, ms] = local_now();
    let dir = data.join("logs");
    let _ = fs::create_dir_all(&dir);
    let line = format!("{h:02}:{mi:02}:{s:02}.{ms:03}  update  {msg}\n");
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join(format!("{y}-{mo:02}-{d:02}.log"))) {
        let _ = f.write_all(line.as_bytes()); // (the log is a nice-to-have)
    }
}

// an update that could not be put in: said in the log, and tried again when the app next looks (three times in all)
fn drop_staged(f: &Places, data: &Path, version: &str, why: &str) -> Option<Applied> {
    log_to(data, &format!("The update to {version} was not put in: {why}"));
    let before = read_json(&f.failed);
    let tries = match &before {
        Some(b) if b.get("version").and_then(Value::as_str) == Some(version) => tries_of(b),
        _ => 0.0,
    } + 1.0;
    let _ = write_json(&f.failed, &json!({ "version": version, "why": why, "at": js::now_ms(), "tries": num(tries) }));
    rm(&f.staged);
    rm(&f.u.join(version));
    None
}

// `failed.tries || 1`
fn tries_of(failed: &Value) -> f64 {
    let t = &failed["tries"];
    if truthy(t) { t.as_f64().unwrap_or(1.0) } else { 1.0 }
}

// a number as JSON writes it (whole numbers without ".0")
fn num(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 9e15 { json!(x as i64) } else { json!(x) }
}

// ------------------------------------------------------------------------------------------------ when the app opens

/// (Windows: the program's `main`, first thing at start, before any window, port, engine or model is opened) An update
/// downloaded while the app last ran goes in now. Every file it replaces is kept first in
/// `data\updates\before-<version>` and put back if anything goes wrong; then it is said in the log and in
/// `data\updates\failed.json`, and tried again when the app next looks (three times in all). `version` is this
/// program's own version (the old code read the app folder's package.json, which the new app does not have).
///
/// New in this port: a file in use can't be overwritten on Windows but it can be renamed, so this program itself
/// (started from the old files) and any file a closing copy of the app still holds are moved aside as `<name>.old`,
/// listed in `data\updates\leftovers.json`, and removed at a later start (and 20 s after the new version has started).
///
/// What `main` must do with the answer:
/// - `Some(Applied { relaunch: true, .. })`: the new files are in place, but this process is still the old program:
///   release the single-instance lock (if it was taken), start the program again from the path it was started from
///   (take `std::env::current_exe()` before calling this; that path holds the new version now) with the same arguments,
///   and exit at once without opening anything.
/// - `None`: nothing went in (nothing was waiting, or it could not go in); go on starting.
///
/// Not for a Mac (it calls [`mac_staged`] and [`apply_staged_mac`]).
pub fn apply_staged(root: &Path, data: &Path, version: &str) -> Option<Applied> {
    remove_leftovers(root, data);
    let f = places(data);
    let st = read_json(&f.staged)?;
    let v = st.get("version").and_then(Value::as_str).filter(|s| !s.is_empty())?.to_string();
    let list = st.get("files").and_then(Value::as_array)?.clone();
    let cur = version.to_string();
    let dir = f.u.join(&v).join("files");
    if !newer(&v, &cur) {
        // (put in already, by hand)
        rm(&f.staged);
        rm(&f.u.join(&v));
        return None;
    }
    if is_git(root) {
        return drop_staged(&f, data, &v, "this folder is a git checkout");
    }
    if !writable(root) {
        return drop_staged(&f, data, &v, "the app's folder can't be written to");
    }
    let files: Vec<Option<String>> = list.iter().map(|x| safe_rel(&tmpl(Some(x)))).collect();
    if files.iter().any(|r| r.as_deref().is_none_or(|r| !under(&dir, r).exists())) {
        return drop_staged(&f, data, &v, "the downloaded files are not all there");
    }
    let files: Vec<String> = files.into_iter().flatten().collect();
    let backup = f.u.join(format!("before-{v}"));
    let (mut done, mut asides, mut now) = (Vec::new(), Vec::new(), String::new());
    rm(&backup);
    let put = put_in(root, &dir, &backup, &files, &mut done, &mut asides, &mut now);
    note_leftovers(&f, &asides);
    if let Err(e) = put {
        for rel in &done {
            // everything back as it was
            let (b, to) = (under(&backup, rel), under(root, rel));
            if b.exists() {
                let _ = fs::copy(&b, &to); // (as far as it goes)
            } else {
                let _ = fs::remove_file(&to);
            }
        }
        let why = format!("{now} could not be replaced ({}); the files it had replaced are back", code_of(&e));
        return drop_staged(&f, data, &v, &why);
    }
    let applied = json!({ "from": cur, "to": v, "at": js::now_ms(), "files": files.len(), "shown": false });
    if let Err(e) = write_json(&f.applied, &applied) {
        log_to(data, &format!("Could not write applied.json: {}", code_of(&e)));
    }
    rm(&f.staged);
    rm(&f.u.join(&v));
    rm(&f.failed);
    if let Ok(rd) = fs::read_dir(&f.u) {
        for d in rd.flatten() {
            let n = d.file_name().to_string_lossy().into_owned();
            if n.starts_with("before-") && n != format!("before-{v}") {
                rm(&d.path()); // (the last one kept)
            }
        }
    }
    log_to(
        data,
        &format!("Updated from {cur} to {v} ({} files); the files it replaced are in data\\updates\\before-{v}", files.len()),
    );
    Some(Applied { from: cur, to: v, relaunch: true })
}

fn put_in(
    root: &Path,
    dir: &Path,
    backup: &Path,
    files: &[String],
    done: &mut Vec<String>,
    asides: &mut Vec<String>,
    now: &mut String,
) -> io::Result<()> {
    for rel in files {
        let (to, from) = (under(root, rel), under(dir, rel));
        *now = rel.clone();
        if same(&from, &to) {
            continue; // (unchanged: songs.db, the fonts…)
        }
        if to.exists() {
            let b = under(backup, rel);
            if let Some(d) = b.parent() {
                fs::create_dir_all(d)?;
            }
            fs::copy(&to, &b)?;
        }
        done.push(rel.clone());
        if let Some(d) = to.parent() {
            fs::create_dir_all(d)?;
        }
        copy_waiting(&from, &to, rel, asides)?;
    }
    Ok(())
}

// A file still open in a program that is closing (the copy of the app that asked for the restart): tried again for 3
// seconds. A running program can't be overwritten on Windows but it can be renamed: a file in use (this program itself,
// started from the old files) is moved aside as `<name>.old` and the new one put in its place.
fn copy_waiting(from: &Path, to: &Path, rel: &str, asides: &mut Vec<String>) -> io::Result<()> {
    let (mut moved, mut tries) = (false, 0);
    loop {
        let e = match fs::copy(from, to) {
            Ok(_) => return Ok(()),
            Err(e) => e,
        };
        if tries >= 15 || !busy(&e) {
            return Err(e);
        }
        tries += 1;
        if !moved && to.exists() {
            if let Some(name) = move_aside(to) {
                moved = true;
                asides.push(match rel.rsplit_once('/') {
                    Some((d, _)) => format!("{d}/{name}"),
                    None => name,
                });
                continue;
            }
        }
        thread::sleep(Duration::from_millis(200));
    }
}

// `<name>.old` (or `.old2` ... when an older one is still in use): the name it was given
fn move_aside(to: &Path) -> Option<String> {
    let name = to.file_name()?.to_string_lossy().into_owned();
    for n in 1..=9 {
        let aside = if n == 1 { format!("{name}.old") } else { format!("{name}.old{n}") };
        let p = to.with_file_name(&aside);
        if p.exists() && fs::remove_file(&p).is_err() {
            continue; // (an older one, still running)
        }
        return fs::rename(to, &p).is_ok().then_some(aside);
    }
    None
}

// only names this updater gives: `<name>.old`, `<name>.old2` ... `<name>.old9`
fn is_aside(name: &str) -> bool {
    let Some(i) = name.rfind(".old") else { return false };
    let n = &name[i + 4..];
    i > 0 && (n.is_empty() || (n.len() == 1 && (b'2'..=b'9').contains(&n.as_bytes()[0])))
}

fn note_leftovers(f: &Places, more: &[String]) {
    if more.is_empty() {
        return;
    }
    let mut list = read_json(&f.leftovers).map(|v| js::strings_of(&v)).unwrap_or_default();
    for m in more {
        if !list.contains(m) {
            list.push(m.clone());
        }
    }
    let _ = write_json(&f.leftovers, &json!(list));
}

/// The files of an older version moved aside as an update went in (they were in use: the program itself) are removed
/// when they can be (not while that program still runs). [`apply_staged`] calls it first, and the `Updater` 20 s after
/// the new version has started.
pub fn remove_leftovers(root: &Path, data: &Path) {
    let f = places(data);
    let Some(v) = read_json(&f.leftovers) else { return };
    let mut keep = Vec::new();
    for rel in js::strings_of(&v) {
        let Some(rel) = safe_rel(&rel) else { continue };
        if !is_aside(rel.rsplit('/').next().unwrap_or("")) {
            continue; // (only what this updater moved aside)
        }
        let p = under(root, &rel);
        if p.exists() && fs::remove_file(&p).is_err() {
            keep.push(rel);
        }
    }
    if keep.is_empty() {
        rm(&f.leftovers);
    } else {
        let _ = write_json(&f.leftovers, &json!(keep));
    }
}

// ------------------------------------------------------------------------------------------------ the Mac app

/// The app this program runs in (`…/Arabic Church Assistant.app`) from the program's path, or `None`.
pub fn mac_bundle(exe: &Path) -> Option<PathBuf> {
    let b = exe.parent()?.parent()?.parent()?;
    ends_ci(&b.to_string_lossy(), ".app").then(|| b.to_path_buf())
}

// can this Mac user change it (the old `fs.accessSync(p, W_OK)`; `test -w` asks the same of the system)
fn can_write(p: &Path) -> bool {
    Command::new("/bin/test").arg("-w").arg(p).stdin(Stdio::null()).status().is_ok_and(|s| s.success())
}

// a path as the log says it: the Mac user's own folder as ~ (the log goes to the developer with the reports)
fn tilde(p: &str) -> String {
    let (mut out, mut rest) = (String::new(), p);
    while let Some(i) = rest.find("/Users/") {
        let after = &rest[i + 7..];
        let n = after.find(|c: char| c == '/' || js::is_space(c)).unwrap_or(after.len());
        if n == 0 {
            out.push_str(&rest[..i + 7]);
        } else {
            out.push_str(&rest[..i]);
            out.push('~');
        }
        rest = &after[n..];
    }
    out.push_str(rest);
    out
}

// what keeps this Mac app from updating itself ('' when nothing does)
fn mac_why(app: Option<&Path>, root: &Path) -> String {
    let Some(app) = app else { return "the app's own folder was not found".into() };
    let contents = format!("{}{}", app.join("Contents").to_string_lossy(), std::path::MAIN_SEPARATOR);
    if !root.to_string_lossy().starts_with(&contents) {
        return "this is not the app as it is released".into(); // (run from a build folder)
    }
    if app.to_string_lossy().contains("/AppTranslocation/") {
        // (macOS runs it from a copy it can't change)
        return "move the app into Applications, then open it from there".into();
    }
    if !can_write(app) || !can_write(&app.join("Contents")) {
        return "this Mac user can't change the app".into();
    }
    String::new()
}

fn basename(p: &str) -> String {
    Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// UNTESTED (it needs a Mac). A new Mac app is downloaded and waiting to go in. `version`: this program's own.
///
/// `main` asks it at start (only in the app as it is released: a `.app`) and as the app closes: see
/// [`apply_staged_mac`].
pub fn mac_staged(data: &Path, version: &str) -> bool {
    let f = places(data);
    let Some(st) = read_json(&f.staged) else { return false };
    let v = js::string_of(&st["version"]);
    truthy(&st["mac"])
        && truthy(&st["app"])
        && newer(&v, version)
        && f.u.join(&v).join(basename(&tmpl(Some(&st["app"])))).join("Contents").join("Info.plist").exists()
}

/// UNTESTED (it needs a signed Mac app). The new Mac app takes this one's place: its Contents folder is swapped for
/// the new one's (two moves on the same disk: a moment); the old one goes into data/updates (or next to the app,
/// hidden, when the app is on another disk), and is put back if the new one can't go in. `bundle`: the `.app` this
/// program runs in (`None`: found from the program's path). `version`: this program's own.
///
/// What `main` must do (the old electron/main.js), only in the app as it is released:
/// - At start, before anything else: if [`mac_staged`], release the single-instance lock, call this, then (whatever it
///   answers) open the app again (`/usr/bin/open -n <bundle>`) and exit at once: if it could not go in, this same app
///   opens again and says why.
/// - As the app closes (after everything is shut down): if [`mac_staged`], call this; with Update now, open the app
///   again after it (the new one opens).
pub fn apply_staged_mac(root: &Path, data: &Path, version: &str, bundle: Option<&Path>) -> Option<Applied> {
    let f = places(data);
    let st = read_json(&f.staged)?;
    if !truthy(&st["mac"]) {
        return None;
    }
    let v = st.get("version").and_then(Value::as_str).filter(|s| !s.is_empty())?.to_string();
    let cur = version.to_string();
    let dir = f.u.join(&v);
    if !newer(&v, &cur) {
        // (put in already, by hand)
        rm(&f.staged);
        rm(&dir);
        return None;
    }
    let app = bundle.map(Path::to_path_buf).or_else(|| std::env::current_exe().ok().and_then(|e| mac_bundle(&e)));
    let stop = mac_why(app.as_deref(), root);
    let Some(app) = app.filter(|_| stop.is_empty()) else { return drop_staged(&f, data, &v, &stop) };
    let st_app = if truthy(&st["app"]) { tmpl(Some(&st["app"])) } else { String::new() };
    let fresh = dir.join(basename(&st_app)).join("Contents");
    let old = app.join("Contents");
    if st_app.is_empty() || !fresh.join("Info.plist").exists() {
        return drop_staged(&f, data, &v, "the downloaded app is not all there");
    }
    let move_aside = |aside: &Path| -> io::Result<()> {
        rm(aside);
        fs::create_dir_all(aside)?;
        fs::rename(&old, aside.join("Contents"))
    };
    let mut aside = f.u.join(format!("before-{v}"));
    if let Err(e) = move_aside(&aside) {
        rm(&aside);
        if code_of(&e) != "EXDEV" {
            return drop_staged(&f, data, &v, &format!("the app could not be changed ({})", code_of(&e)));
        }
        // (the app is on another disk: next to it, hidden)
        let name = app.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        aside = app.parent().unwrap_or(Path::new("/")).join(format!(".{name}-before-{v}"));
        if let Err(e2) = move_aside(&aside) {
            rm(&aside);
            return drop_staged(&f, data, &v, &format!("the app could not be changed ({})", code_of(&e2)));
        }
    }
    let put = match fs::rename(&fresh, &old) {
        Ok(()) => Ok(()),
        Err(e) if code_of(&e) == "EXDEV" => ditto(&fresh, &old),
        Err(e) => Err(code_of(&e)),
    };
    let aside_s = aside.to_string_lossy().into_owned();
    if let Err(why) = put {
        rm(&old); // (whatever got there) and the old one back
        if fs::rename(aside.join("Contents"), &old).is_err() {
            log_to(data, &format!("The old app could not be put back either: its Contents folder is in {}", tilde(&aside_s)));
        }
        return drop_staged(&f, data, &v, &format!("the new app could not be put in ({why}); the old one is back"));
    }
    let applied = json!({ "from": cur, "to": v, "at": js::now_ms(), "mac": true, "aside": aside_s, "shown": false });
    let _ = write_json(&f.applied, &applied);
    rm(&f.staged);
    rm(&dir);
    rm(&f.failed);
    log_to(
        data,
        &format!(
            "Updated from {cur} to {v}: the new app is in {} (the old one's files are in {} until it has started)",
            tilde(&app.to_string_lossy()),
            tilde(&aside_s)
        ),
    );
    Some(Applied { from: cur, to: v, relaunch: true })
}

// a folder copied across disks, as macOS copies an app (`execFileSync('/usr/bin/ditto', [from, to])`)
fn ditto(from: &Path, to: &Path) -> Result<(), String> {
    match Command::new("/usr/bin/ditto").arg(from).arg(to).stdin(Stdio::null()).status() {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err(format!("Command failed: /usr/bin/ditto {} {}", from.display(), to.display())),
        Err(e) => Err(code_of(&e)),
    }
}

/// A program's answer, given up (and the program stopped) after `ms`; macOS's tools are run with it.
pub fn run_cmd(cmd: &str, args: &[String], ms: u64) -> CmdOut {
    let mut child = match Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return CmdOut { code: 1, out: String::new(), err: format!("spawn {cmd} {}", code_of(&e)) },
    };
    let pipe = |r: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut b = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut b);
            }
            String::from_utf8_lossy(&b).into_owned()
        })
    };
    let out = pipe(child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>));
    let err = pipe(child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>));
    let t0 = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if t0.elapsed() < Duration::from_millis(ms) => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    let code = match status {
        Some(s) if s.success() => 0,
        Some(s) => s.code().unwrap_or(1),
        None => 1,
    };
    let err = if err.is_empty() && code != 0 { format!("Command failed: {cmd} {}", args.join(" ")) } else { err };
    CmdOut { code, out, err }
}

// a macOS tool's error, as the log says it: its last line, short
fn said(r: &CmdOut) -> String {
    let l = tilde(js::trim(&r.err).rsplit('\n').next().unwrap_or(""));
    if l.is_empty() { String::new() } else { format!(" ({})", js::slice16(&l, 140)) }
}

// `^TeamIdentifier=(\w+)\s*$` (a line of codesign's answer)
fn team_in(text: &str) -> Option<String> {
    text.split(['\n', '\r', '\u{2028}', '\u{2029}']).find_map(|line| {
        let rest = line.strip_prefix("TeamIdentifier=")?;
        let id = rest.trim_end_matches(js::is_space);
        (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')).then(|| id.to_string())
    })
}

// ------------------------------------------------------------------------------------------------ while the app runs

struct S {
    state: &'static str,
    current: String,
    latest: Option<String>,
    ready: Option<String>,
    page: Value,
    error: Option<String>,
    checked_at: Option<u64>,
    progress: Option<u64>,
    can_apply: bool,
    why: String,
    mac: bool,
    busy: bool,
}

struct Rel {
    version: String,
    assets: Vec<Value>,
    body: String,
    page: Value,
}

struct Plan {
    url: String,
    name: String,
    size: f64,
    sha256: String,
    from: Option<String>,
}

enum Got {
    Head(u16, String),
    Data(Vec<u8>),
    End,
    Fail(String),
}

struct Inner {
    host: Arc<dyn Host>,
    opts: UpdaterOptions,
    f: Places,
    root: PathBuf,
    data: PathBuf,
    version: String,
    mac: bool,
    app: Option<PathBuf>,
    can_apply: bool,
    s: Mutex<S>,
    team0: Mutex<Option<String>>,
    stopped: Mutex<bool>,
    wake: Condvar,
    started: Instant,
    json_agent: ureq::Agent,
    zip_agent: ureq::Agent,
}

/// The old `createUpdater(o)`: `start`, `check`, `status` (and `stop`); a `Module` for `GET /api/update`,
/// `POST /api/update/check` and `POST /api/update/restart`.
#[derive(Clone)]
pub struct Updater(Arc<Inner>);

fn net_err(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "no answer".into(),
        ureq::Error::HostNotFound => "ENOTFOUND".into(),
        ureq::Error::ConnectionFailed => "ECONNREFUSED".into(),
        ureq::Error::Io(io) => io_err(io),
        other => other.to_string(),
    }
}

fn io_err(e: &io::Error) -> String {
    use io::ErrorKind::*;
    match e.kind() {
        TimedOut => "no answer".into(),
        ConnectionRefused => "ECONNREFUSED".into(),
        ConnectionReset | ConnectionAborted | UnexpectedEof | BrokenPipe => "ECONNRESET".into(),
        _ => match e.get_ref().and_then(|x| x.downcast_ref::<ureq::Error>()) {
            Some(u) => net_err(u),
            None => code_of(e),
        },
    }
}

// `new URL(url).host`
fn host_of(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    let mut h = auth.rsplit_once('@').map_or(auth, |(_, h)| h).to_ascii_lowercase();
    let scheme = scheme.to_ascii_lowercase();
    for (sc, port) in [("https", ":443"), ("http", ":80")] {
        if scheme == sc && h.ends_with(port) {
            h.truncate(h.len() - port.len());
        }
    }
    h
}

// the release's notes line "`name`: `SHA-256`" (`\s*` around the colon)
fn sha_in_notes(body: &str, name: &str) -> Option<String> {
    let pat = format!("`{name}`");
    let mut from = 0;
    while let Some(i) = body[from..].find(&pat) {
        let rest = body[from + i + pat.len()..].trim_start_matches(js::is_space);
        let sha = rest
            .strip_prefix(':')
            .map(|r| r.trim_start_matches(js::is_space))
            .and_then(|r| r.strip_prefix('`'))
            .filter(|r| r.len() >= 65 && r.as_bytes()[..64].iter().all(u8::is_ascii_hexdigit) && r.as_bytes()[64] == b'`')
            .map(|r| r[..64].to_string());
        if sha.is_some() {
            return sha;
        }
        from += i + 1;
    }
    None
}

impl Updater {
    pub fn new(host: Arc<dyn Host>, opts: UpdaterOptions) -> Updater {
        let (root, data, version) = (host.root().to_path_buf(), host.data().to_path_buf(), host.version().to_string());
        let f = places(&data);
        let mac = matches!(opts.platform.as_str(), "macos" | "darwin");
        let app = if mac {
            opts.bundle.clone().or_else(|| std::env::current_exe().ok().and_then(|e| mac_bundle(&e)))
        } else {
            None
        };
        let why = if !opts.desktop {
            "updates go in by themselves in the desktop app".to_string()
        } else if is_git(&root) {
            "this folder is a git checkout: updated with git".to_string()
        } else if mac {
            mac_why(app.as_deref(), &root)
        } else if !matches!(opts.platform.as_str(), "windows" | "win32") || !writable(&root) {
            "the app's folder can't be written to".to_string()
        } else {
            String::new()
        };
        let can_apply = why.is_empty();
        let mut s = S {
            state: "idle",
            current: version.clone(),
            latest: None,
            ready: None,
            page: Value::Null,
            error: None,
            checked_at: None,
            progress: None,
            can_apply,
            why,
            mac,
            busy: false,
        };
        if let Some(st0) = read_json(&f.staged) {
            let v = js::string_of(&st0["version"]);
            if newer(&v, &version) {
                s.state = "ready";
                s.ready = Some(v);
            }
        }
        let w = opts.waits;
        let inner = Inner {
            json_agent: http_agent(Some(Duration::from_millis(w.json_timeout))),
            zip_agent: http_agent(Some(Duration::from_millis(w.zip_timeout))),
            host,
            opts,
            root,
            data,
            version,
            mac,
            app,
            can_apply,
            s: Mutex::new(s),
            team0: Mutex::new(None),
            stopped: Mutex::new(false),
            wake: Condvar::new(),
            started: Instant::now(),
            f,
        };
        let me = Updater(Arc::new(inner));
        let ap = read_json(&me.0.f.applied);
        if let Some(mut ap) = ap.clone() {
            // the update put in as the app opened: said once
            if !truthy(&ap["shown"]) && ap["to"].as_str() == Some(me.0.version.as_str()) {
                let said = format!("Updated to {} (it was {}).", tmpl(ap.get("to")), tmpl(ap.get("from")));
                me.later(w.applied_notice, move |u| u.notice(&said, None, 10_000));
                if let Some(o) = ap.as_object_mut() {
                    o.insert("shown".into(), Value::Bool(true));
                }
                let _ = write_json(&me.0.f.applied, &ap); // (said again next time)
            }
        }
        // the old Mac app's files, once the new one runs (only a folder this updater made)
        if let Some(ap) = &ap {
            let aside = ap["aside"].as_str().map(PathBuf::from);
            if let Some(aside) = aside.filter(|a| {
                truthy(&ap["mac"])
                    && ap["to"].as_str() == Some(me.0.version.as_str())
                    && made_aside(&a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
                    && a.exists()
            }) {
                let from = tmpl(ap.get("from"));
                me.later(w.aside, move |u| match fs::remove_dir_all(&aside) {
                    Ok(()) => u.log(&format!("The files of {from} are removed")),
                    Err(e) => u.log(&format!("The files of {from} could not be removed: {e}")),
                });
            }
        }
        // (Windows) the old program, moved aside as the update went in: removed now that it has closed
        if !mac && me.0.f.leftovers.exists() {
            me.later(w.aside, |u| remove_leftovers(&u.0.root, &u.0.data));
        }
        me
    }

    /// Asked 8 s after starting, then every 2 hours (each check on a thread of its own; one at a time).
    pub fn start(&self) {
        let me = self.clone();
        let _ = thread::Builder::new().name("update-timer".into()).spawn(move || {
            let w = me.0.opts.waits;
            let t0 = Instant::now();
            let (mut first, mut k) = (true, 1u64);
            loop {
                // setTimeout(go, FIRST) and setInterval(go, EVERY), both from the start
                let every = w.every.max(1).saturating_mul(k);
                let due = if first { w.first.min(every) } else { every };
                if !me.wait_until(t0 + Duration::from_millis(due)) {
                    return;
                }
                if first && due == w.first {
                    first = false;
                } else {
                    k += 1;
                }
                let c = me.clone();
                let _ = thread::Builder::new().name("update-check".into()).spawn(move || {
                    c.check(false);
                });
            }
        });
    }

    /// No more checks by the timers (the app is closing); waits end.
    pub fn stop(&self) {
        *lock(&self.0.stopped) = true;
        self.0.wake.notify_all();
    }

    /// Where it stands, as `GET /api/update` gives it: `{ enabled, state, current, latest, ready, page, error,
    /// checkedAt, progress, canApply, why, mac }`; state: idle, checking, current, waiting, downloading, verifying, ready,
    /// manual, error.
    pub fn status(&self) -> Value {
        let enabled = self.enabled();
        let s = lock(&self.0.s);
        json!({
            "enabled": enabled, "state": s.state, "current": s.current, "latest": s.latest, "ready": s.ready,
            "page": s.page, "error": s.error, "checkedAt": s.checked_at, "progress": s.progress,
            "canApply": s.can_apply, "why": s.why, "mac": s.mac,
        })
    }

    /// Looks for a newer version and gets it ready (blocks until done: a download can take minutes, and waits while
    /// the app listens). `by_hand`: Check now (also when updates by themselves are off, and after three failures).
    /// A check already going: its status at once.
    pub fn check(&self, by_hand: bool) -> Value {
        if lock(&self.0.s).busy {
            return self.status();
        }
        if !by_hand && !self.enabled() {
            return self.status();
        }
        {
            let mut s = lock(&self.0.s);
            if s.busy {
                drop(s);
                return self.status();
            }
            s.busy = true;
            s.state = "checking";
            s.error = None;
            s.progress = None;
        }
        let r = self.look(by_hand);
        let failed = {
            let mut s = lock(&self.0.s);
            s.busy = false;
            match r {
                Err(e) => {
                    let e = js::slice16(&e, 200).to_string();
                    s.state = "error";
                    s.error = Some(e.clone());
                    s.progress = None;
                    Some(e)
                }
                Ok(()) => None,
            }
        };
        if let Some(e) = failed {
            self.log(&format!("Could not update: {e}"));
        }
        self.status()
    }

    /// Check now, answered within `ms` (`POST /api/update/check`: 8 s): a long download goes on, and the page asks again.
    pub fn check_within(&self, ms: u64) -> Value {
        let (tx, rx) = mpsc::channel();
        let me = self.clone();
        thread::spawn(move || {
            let _ = tx.send(me.check(true));
        });
        rx.recv_timeout(Duration::from_millis(ms)).unwrap_or_else(|_| self.status())
    }

    /// Restart now (Update now on a Mac): the app restarts in 300 ms and the update goes in as it opens (a Mac: as it
    /// closes). Err when there is no update ready (also while it looks again).
    pub fn restart_now(&self) -> Result<(), String> {
        if lock(&self.0.s).ready.is_none() {
            return Err("There is no update ready.".into());
        }
        self.later(self.0.opts.waits.restart_route, |u| u.do_restart());
        Ok(())
    }

    fn later(&self, ms: u64, f: impl FnOnce(&Updater) + Send + 'static) {
        let me = self.clone();
        let _ = thread::Builder::new().name("update-later".into()).spawn(move || {
            if me.wait(ms) {
                f(&me);
            }
        });
    }

    // false: stopped
    fn wait_until(&self, until: Instant) -> bool {
        let mut stopped = lock(&self.0.stopped);
        loop {
            if *stopped {
                return false;
            }
            let now = Instant::now();
            if now >= until {
                return true;
            }
            stopped = self.0.wake.wait_timeout(stopped, until - now).map_or_else(|e| e.into_inner().0, |r| r.0);
        }
    }

    fn wait(&self, ms: u64) -> bool {
        self.wait_until(Instant::now() + Duration::from_millis(ms))
    }

    fn do_restart(&self) {
        if let Some(r) = &self.0.opts.restart {
            r();
        }
    }

    fn enabled(&self) -> bool {
        match &self.0.opts.enabled {
            Some(f) => f(),
            None => self.0.host.setting("autoUpdate") != Value::Bool(false),
        }
    }

    fn listening(&self) -> bool {
        match &self.0.opts.is_listening {
            Some(f) => f(),
            None => self.0.host.speech().listening(),
        }
    }

    fn idle(&self) -> bool {
        match &self.0.opts.idle {
            Some(f) => f(),
            None => {
                self.0.started.elapsed() < Duration::from_secs(180)
                    && !self.listening()
                    && self.0.host.screen()["type"].as_str() == Some("clear")
            }
        }
    }

    fn log(&self, m: &str) {
        self.0.host.log_line("update", m);
    }

    fn notice(&self, text: &str, action: Option<Value>, ms: u64) {
        match &self.0.opts.notice {
            Some(n) => n("update", text, action, ms),
            None => self.0.host.notice("update", text, ms),
        }
    }

    fn set_state(&self, state: &'static str) {
        lock(&self.0.s).state = state;
    }

    fn user_agent(&self) -> String {
        format!("ArabicChurchAssistant/{}", self.0.version)
    }

    fn run(&self, cmd: &str, args: &[&str], ms: u64) -> CmdOut {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        match &self.0.opts.run {
            Some(r) => r(cmd, &args, ms),
            None => run_cmd(cmd, &args, ms),
        }
    }

    fn get(&self, url: &str, json: bool) -> Result<Vec<u8>, String> {
        let agent = if json { &self.0.json_agent } else { &self.0.zip_agent };
        let accept = if json { "application/vnd.github+json" } else { "application/octet-stream" };
        let ua = self.user_agent();
        let res = agent.get(url).header("Accept", accept).header("User-Agent", ua.as_str()).call().map_err(|e| net_err(&e))?;
        let status = res.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(format!("{status} from {}", host_of(url)));
        }
        let mut body = res.into_body();
        body.with_config().limit(u64::MAX).read_to_vec().map_err(|e| net_err(&e))
    }

    fn get_json(&self, url: &str) -> Result<Value, String> {
        let b = self.get(url, true)?;
        serde_json::from_slice(&b).map_err(|e| e.to_string())
    }

    // the newest release for this computer: a Mac's is the newest tagged …-mac, Windows' the newest without it
    // (GitHub's "latest" can be a Mac release, published after the Windows one)
    fn newest(&self) -> Result<Option<Rel>, String> {
        let list = self.get_json(&format!("{}/releases?per_page=30", self.0.opts.api))?;
        let mut best: Option<Rel> = None;
        for x in list.as_array().map(Vec::as_slice).unwrap_or(&[]) {
            let tag = js::string_of(&x["tag_name"]);
            if truthy(&x["draft"]) || truthy(&x["prerelease"]) || ends_ci(&tag, "-mac") != self.0.mac {
                continue;
            }
            let t = if starts_ci(&tag, "v") { &tag[1..] } else { tag.as_str() };
            let version = if ends_ci(t, "-mac") { &t[..t.len() - 4] } else { t }.to_string();
            if best.as_ref().is_none_or(|b| newer(&version, &b.version)) {
                best = Some(Rel {
                    version,
                    assets: x["assets"].as_array().cloned().unwrap_or_default(),
                    body: js::string_of(&x["body"]),
                    page: x.get("html_url").cloned().unwrap_or(Value::Null),
                });
            }
        }
        Ok(best)
    }

    // what a file of the release must hash to: its "`name`: `SHA-256`" line in the release's notes, else what GitHub says
    fn sha_of(rel: &Rel, asset: &Value) -> Option<String> {
        let name = asset["name"].as_str().unwrap_or("");
        let digest = js::string_of(&asset["digest"]);
        let from_github = starts_ci(&digest, "sha256:")
            .then(|| &digest[7..])
            .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_string);
        sha_in_notes(&rel.body, name).or(from_github).map(|s| s.to_ascii_lowercase())
    }

    fn plan_of(asset: &Value, sha256: String, from: Option<String>) -> Plan {
        Plan {
            url: asset["browser_download_url"].as_str().unwrap_or("").to_string(),
            name: tmpl(asset.get("name")),
            size: asset["size"].as_f64().unwrap_or(f64::NAN),
            sha256,
            from,
        }
    }

    // what to download and what it must hash to. Windows: the Update zip, from the release's …-Update.json, else its
    // notes; a Mac: the whole app, for its kind of chip
    fn plan(&self, rel: &Rel) -> Result<Option<Plan>, String> {
        let named = |a: &Value, end: &str| a["name"].as_str().is_some_and(|n| ends_ci(n, end));
        if self.0.mac {
            let arm = matches!(self.0.opts.arch.as_str(), "aarch64" | "arm64");
            // (not "-Mac-…" as before version 4: version 3 on a Mac looks for that and would put this app in its own place by
            // itself; it tells its person of the new version instead, as on Windows)
            let ends = if arm { ["-macOS-AppleSilicon.zip", "-Mac-AppleSilicon.zip"] } else { ["-macOS-Intel.zip", "-Mac-Intel.zip"] };
            let zip = rel.assets.iter().find(|a| ends.iter().any(|end| named(a, end)));
            return Ok(zip.and_then(|z| Self::sha_of(rel, z).map(|sha| Self::plan_of(z, sha, None))));
        }
        if let Some(manifest) = rel.assets.iter().find(|a| named(a, "-Update.json")) {
            let m = self.get_json(manifest["browser_download_url"].as_str().unwrap_or(""))?;
            let zip = m["zip"].as_str().and_then(|n| rel.assets.iter().find(|a| a["name"].as_str() == Some(n)));
            let sha = js::string_of(&m["sha256"]);
            let sha_ok = sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit());
            if let Some(zip) = zip.filter(|_| sha_ok && m["version"].as_str() == Some(rel.version.as_str())) {
                let from = Some(js::string_of(&m["from"])).filter(|f| !f.is_empty());
                return Ok(Some(Self::plan_of(zip, sha.to_ascii_lowercase(), from)));
            }
        }
        let zip = rel.assets.iter().find(|a| named(a, "-Update.zip"));
        Ok(zip.and_then(|z| Self::sha_of(rel, z).map(|sha| Self::plan_of(z, sha, None))))
    }

    fn out_there(&self, rel: &Rel, how: &str) {
        self.set_state("manual");
        let how = if how.is_empty() { String::new() } else { format!(" ({how})") };
        let mut action = Map::new();
        action.insert("label".into(), json!("Open the download page"));
        if !rel.page.is_null() {
            action.insert("open".into(), rel.page.clone());
        }
        self.notice(&format!("Version {} is out{how}. Download it from GitHub.", rel.version), Some(Value::Object(action)), 0);
    }

    // a version that can never go in on this computer (not asked again until Check now)
    fn refuse(&self, version: &str, why: &str) {
        let _ = write_json(&self.0.f.failed, &json!({ "version": version, "why": why, "at": js::now_ms(), "tries": 3 }));
    }

    fn look(&self, by_hand: bool) -> Result<(), String> {
        let o = &self.0;
        let rel = self.newest()?;
        {
            let mut s = lock(&o.s);
            s.checked_at = Some(js::now_ms());
            s.latest = rel.as_ref().map(|r| r.version.clone());
            s.page = rel.as_ref().map_or(Value::Null, |r| r.page.clone());
        }
        let rel = match rel {
            Some(r) if newer(&r.version, &o.version) => r,
            _ => {
                let mut s = lock(&o.s);
                s.state = if s.ready.is_some() { "ready" } else { "current" };
                return Ok(());
            }
        };
        {
            let mut s = lock(&o.s);
            if s.ready.as_deref() == Some(rel.version.as_str()) {
                s.state = "ready";
                return Ok(());
            }
        }
        let failed = read_json(&o.f.failed); // (Check now tries again)
        if let Some(fl) = failed.filter(|fl| {
            !by_hand && fl["version"].as_str() == Some(rel.version.as_str()) && tries_of(fl) >= 3.0
        }) {
            let mut s = lock(&o.s);
            s.state = "error";
            s.error = Some(format!("{} could not be put in: {}", rel.version, tmpl(fl.get("why"))));
            return Ok(());
        }
        if !o.can_apply {
            let how = if o.mac { lock(&o.s).why.clone() } else { String::new() };
            self.out_there(&rel, &how);
            return Ok(());
        }
        if o.mac {
            // (the developer's own build: the new one can't be checked against it)
            let known = lock(&o.team0).clone();
            let team0 = known.or_else(|| o.app.as_deref().and_then(|a| self.team(a)));
            *lock(&o.team0) = team0.clone();
            if team0.is_none() {
                let why = "this copy of the app is not signed".to_string();
                lock(&o.s).why = why.clone();
                self.out_there(&rel, &why);
                return Ok(());
            }
        }
        let Some(p) = self.plan(&rel)? else {
            self.out_there(&rel, if o.mac { "there is no zip for this Mac in it" } else { "it has no update package" });
            return Ok(());
        };
        if let Some(from) = p.from.as_deref().filter(|f| newer(f, &o.version)) {
            self.out_there(&rel, &format!("its update needs {from} or newer"));
            return Ok(());
        }
        while self.listening() {
            // (not while listening)
            self.set_state("waiting");
            if !self.wait(o.opts.waits.listening) {
                return Ok(()); // (the app is closing)
            }
        }
        self.set_state("downloading");
        self.log(&format!("Downloading version {} ({}, {} MB)", rel.version, p.name, to_fixed1(p.size / 1_048_576.0)));
        let what = if o.mac { self.stage_mac(&rel, &p)? } else { self.stage_files(&rel, &p)? };
        {
            let mut s = lock(&o.s);
            s.state = "ready";
            s.ready = Some(rel.version.clone());
            s.progress = None;
        }
        if !by_hand && self.idle() {
            self.log(&format!(
                "Version {} is ready ({what}): putting it in now (the app was opened a moment ago and is not in use)",
                rel.version
            ));
            self.notice(&format!("Updating to {}…", rel.version), None, 0);
            self.later(o.opts.waits.restart, |u| u.do_restart());
            return Ok(());
        }
        self.log(&format!("Version {} is ready ({what}): it goes in the next time the app opens", rel.version));
        let label = if o.mac { "Update now" } else { "Restart now" };
        self.notice(
            &format!("Version {} is ready. It goes in the next time the app opens.", rel.version),
            Some(json!({ "label": label, "post": "/api/update/restart" })),
            0,
        );
        Ok(())
    }

    // Windows: the Update zip's files, unpacked in data\updates\<version>\files
    fn stage_files(&self, rel: &Rel, p: &Plan) -> Result<String, String> {
        let f = &self.0.f;
        let zip = self.get(&p.url, false)?;
        let sha = hex(&Sha256::digest(&zip));
        if sha != p.sha256 {
            return Err(format!("the download came out different from the release ({}…)", &sha[..12]));
        }
        let vdir = f.u.join(&rel.version);
        let dir = vdir.join("files");
        let (mut files, mut left_out) = (Vec::new(), Vec::new());
        rm(&vdir);
        let r = unzip_each(&zip, |name, data| {
            if is_update_note(name) {
                return Ok(()); // (what to do by hand: nothing to do here)
            }
            let Some(rel2) = safe_rel(name) else {
                left_out.push(name.to_string());
                return Ok(());
            };
            let to = under(&dir, &rel2);
            if let Some(d) = to.parent() {
                fs::create_dir_all(d).map_err(|e| code_of(&e))?;
            }
            fs::write(&to, data).map_err(|e| code_of(&e))?;
            files.push(rel2);
            Ok(())
        });
        drop(zip);
        if let Err(e) = r {
            rm(&vdir);
            return Err(e);
        }
        for name in left_out {
            self.log(&format!("Left out of the update: {name}"));
        }
        if files.is_empty() {
            return Err("the update package is empty".into());
        }
        let staged = json!({ "version": rel.version, "files": files, "at": js::now_ms(), "sha256": sha });
        write_json(&f.staged, &staged).map_err(|e| code_of(&e))?;
        Ok(format!("{} files", files.len()))
    }

    // UNTESTED (a Mac): the new app, unpacked in data/updates/<version> and checked
    fn stage_mac(&self, rel: &Rel, p: &Plan) -> Result<String, String> {
        let f = &self.0.f;
        fs::create_dir_all(&f.u).map_err(|e| code_of(&e))?;
        let part = f.u.join(format!("{}.part", p.name));
        let sha = self.fetch_to(&p.url, &part, p.size)?;
        if sha != p.sha256 {
            rm(&part);
            return Err(format!("the download came out different from the release ({}…)", &sha[..12]));
        }
        self.set_state("verifying");
        let dir = f.u.join(&rel.version);
        rm(&dir);
        fs::create_dir_all(&dir).map_err(|e| code_of(&e))?;
        let (part_s, dir_s) = (part.to_string_lossy().into_owned(), dir.to_string_lossy().into_owned());
        let x = self.run("/usr/bin/ditto", &["-x", "-k", &part_s, &dir_s], 600_000);
        rm(&part);
        if x.code != 0 {
            rm(&dir);
            return Err(format!("the zip could not be unpacked{}", said(&x)));
        }
        let apps: Vec<String> = fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten().map(|d| d.file_name().to_string_lossy().into_owned()).filter(|n| ends_ci(n, ".app")).collect()
            })
            .unwrap_or_default();
        let bad = if apps.len() != 1 {
            Some("the zip has no app in it".to_string())
        } else {
            self.mac_check(&dir.join(&apps[0]), &rel.version)
        };
        if let Some(bad) = bad {
            rm(&dir);
            self.refuse(&rel.version, &bad);
            return Err(bad);
        }
        if let Some(before) = read_json(&f.staged) {
            // (an older one still waiting is not needed now)
            let bv = js::string_of(&before["version"]);
            if !bv.is_empty() && bv != rel.version {
                rm(&f.u.join(bv));
            }
        }
        let staged = json!({ "version": rel.version, "mac": true, "app": apps[0], "at": js::now_ms(), "sha256": sha });
        write_json(&f.staged, &staged).map_err(|e| code_of(&e))?;
        Ok("the whole app".into())
    }

    // UNTESTED (a Mac's download): a big file into `file`, going on from where an earlier try stopped (GitHub's
    // downloads take a range); it waits while the app listens, and gives up after two minutes with nothing coming.
    // Its SHA-256
    fn fetch_to(&self, url: &str, file: &Path, size: f64) -> Result<String, String> {
        let o = &self.0;
        let size = (size.is_finite() && size > 0.0).then_some(size as u64);
        let mut have = fs::metadata(file).map(|m| m.len()).unwrap_or(0);
        if size.is_some_and(|s| have > s) {
            rm(file);
            have = 0;
        }
        let mut h = Sha256::new();
        let hash_part = |h: &mut Sha256| -> Result<(), String> {
            let mut fl = fs::File::open(file).map_err(|e| code_of(&e))?;
            let mut buf = vec![0u8; 1 << 16];
            loop {
                let n = fl.read(&mut buf).map_err(|e| code_of(&e))?;
                if n == 0 {
                    return Ok(());
                }
                h.update(&buf[..n]);
            }
        };
        if have > 0 && Some(have) == size {
            hash_part(&mut h)?;
            return Ok(hex(&h.finalize()));
        }
        // the answer is read on a thread of its own, so that two minutes with nothing coming can be noticed
        let (tx, rx) = mpsc::sync_channel::<Got>(8);
        let (agent, url2, ua, from) = (http_agent(None), url.to_string(), self.user_agent(), have);
        thread::spawn(move || {
            let mut rq = agent.get(&url2).header("Accept", "application/octet-stream").header("User-Agent", ua.as_str());
            if from > 0 {
                rq = rq.header("Range", format!("bytes={from}-"));
            }
            let res = match rq.call() {
                Ok(r) => r,
                Err(e) => {
                    let _ = tx.send(Got::Fail(net_err(&e)));
                    return;
                }
            };
            let status = res.status().as_u16();
            let range = res.headers().get("content-range").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            if tx.send(Got::Head(status, range)).is_err() || !(200..300).contains(&status) {
                return;
            }
            let mut rd = res.into_body().into_reader();
            let mut buf = vec![0u8; 1 << 16];
            loop {
                match rd.read(&mut buf) {
                    Ok(0) => {
                        let _ = tx.send(Got::End);
                        return;
                    }
                    Ok(n) => {
                        if tx.send(Got::Data(buf[..n].to_vec())).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Got::Fail(io_err(&e)));
                        return;
                    }
                }
            }
        });
        let stalled = Duration::from_millis(o.opts.waits.stalled);
        let next = || rx.recv_timeout(stalled).map_err(|_| "no answer".to_string());
        let (status, range) = match next()? {
            Got::Head(s, r) => (s, r),
            Got::Fail(m) => return Err(m),
            _ => return Err("no answer".into()),
        };
        if !(200..300).contains(&status) {
            return Err(format!("{status} from {}", host_of(url)));
        }
        if status == 206 {
            if !range.starts_with(&format!("bytes {have}-")) {
                rm(file);
                return Err("the download could not go on from where it stopped".into());
            }
            hash_part(&mut h)?;
        } else {
            have = 0; // (from the start after all)
        }
        let mut oo = OpenOptions::new();
        if have > 0 {
            oo.append(true).create(true);
        } else {
            oo.write(true).create(true).truncate(true);
        }
        let mut fh = oo.open(file).map_err(|e| code_of(&e))?;
        let mut got = have;
        loop {
            match next()? {
                Got::Data(c) => {
                    h.update(&c);
                    fh.write_all(&c).map_err(|e| code_of(&e))?;
                    got += c.len() as u64;
                    lock(&o.s).progress = size.map(|s| (got * 100 / s).min(99));
                    if self.listening() {
                        // (not while listening: it waits, and goes on after)
                        self.set_state("waiting");
                        while self.listening() {
                            if !self.wait(o.opts.waits.download_listening) {
                                return Err("the app is closing".into());
                            }
                        }
                        self.set_state("downloading");
                    }
                }
                Got::End => break,
                Got::Fail(m) => return Err(m),
                Got::Head(..) => {}
            }
        }
        drop(fh);
        if let Some(s) = size.filter(|&s| got != s) {
            let mb = |x: u64| js::round(x as f64 / 1_048_576.0);
            return Err(format!("the download stopped after {} of {} MB", mb(got), mb(s)));
        }
        Ok(hex(&h.finalize()))
    }

    // UNTESTED (a Mac): what is wrong with the new Mac app (None: nothing): its version, the same app, new enough for
    // this Mac, and macOS's own checks (signed and unchanged since, by the same developer as this one, accepted by
    // Gatekeeper)
    fn mac_check(&self, fresh: &Path, version: &str) -> Option<String> {
        let info = fresh.join("Contents").join("Info.plist");
        // (the old app read the new one's package.json; the new app's version is in its Info.plist)
        if self.plist(&info, "CFBundleShortVersionString") != version {
            return Some(format!("the app in it is not version {version}"));
        }
        let id = self.plist(&info, "CFBundleIdentifier");
        let here = self.0.app.as_deref().map(|a| a.join("Contents").join("Info.plist"));
        let id_here = here.map(|p| self.plist(&p, "CFBundleIdentifier")).unwrap_or_default();
        let need = self.plist(&info, "LSMinimumSystemVersion");
        let have = js::trim(&self.run("/usr/bin/sw_vers", &["-productVersion"], 120_000).out).to_string();
        if id.is_empty() || id != id_here {
            return Some("the zip has a different app in it".into());
        }
        if !need.is_empty() && !have.is_empty() && newer(&need, &have) {
            return Some(format!("it needs macOS {need} or newer (this Mac has {have})"));
        }
        let fresh_s = fresh.to_string_lossy().into_owned();
        let v = self.run("/usr/bin/codesign", &["--verify", "--deep", "--strict", &fresh_s], 600_000);
        if v.code != 0 {
            return Some(format!("macOS says the new app's signature is not right{}", said(&v)));
        }
        if self.team(fresh) != *lock(&self.0.team0) {
            return Some("the new app is not signed by the same developer".into());
        }
        let g = self.run("/usr/sbin/spctl", &["--assess", "--type", "execute", &fresh_s], 600_000);
        if g.code != 0 {
            return Some(format!("macOS's Gatekeeper does not accept the new app{}", said(&g)));
        }
        None
    }

    fn plist(&self, file: &Path, key: &str) -> String {
        let print = format!("Print :{key}");
        let r = self.run("/usr/libexec/PlistBuddy", &["-c", &print, &file.to_string_lossy()], 120_000);
        if r.code == 0 { js::trim(&r.out).to_string() } else { String::new() }
    }

    // the developer an app is signed by (None: not signed by one)
    fn team(&self, p: &Path) -> Option<String> {
        let r = self.run("/usr/bin/codesign", &["-dv", "--verbose=2", &p.to_string_lossy()], 120_000);
        team_in(&format!("{}\n{}", r.err, r.out))
    }
}

// `/^(before-|\..+\.app-before-)[\d.]+$/` (a folder this updater made for the old Mac app)
fn made_aside(name: &str) -> bool {
    let tail_ok = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    if name.strip_prefix("before-").is_some_and(tail_ok) {
        return true;
    }
    name.starts_with('.')
        && name.match_indices(".app-before-").any(|(i, m)| i >= 2 && !name[1..i].contains('\n') && tail_ok(&name[i + m.len()..]))
}

// `/^(::1|127\.0\.0\.1|::ffff:127\.0\.0\.1)$/` on this computer's own port (not the phone remote's, not the tunnel)
fn is_local(req: &Request) -> bool {
    !req.outside && matches!(req.remote.as_str(), "127.0.0.1" | "::1" | "::ffff:127.0.0.1")
}

impl Module for Updater {
    fn name(&self) -> &'static str {
        "update"
    }

    /// `GET /api/update` (status), `POST /api/update/check` (answers within 8 s; a long download goes on, and the page
    /// asks again), `POST /api/update/restart` (only on this PC; 409 when nothing is ready). The server answers
    /// `{ state: 'off' }` itself for the first two if it made no `Updater`.
    fn handle(&self, req: &Request) -> Option<Response> {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/api/update") => Some(Response::ok(&self.status())),
            ("POST", "/api/update/check") => Some(Response::ok(&self.check_within(self.0.opts.waits.answer))),
            ("POST", "/api/update/restart") => {
                if !is_local(req) {
                    return Some(Response::error(403, "Only on this PC."));
                }
                Some(match self.restart_now() {
                    Ok(()) => Response::ok(&json!({ "ok": true })),
                    Err(e) => Response::error(409, &e), // (also while it looks again)
                })
            }
            _ => None,
        }
    }

    fn start(&self) {
        Updater::start(self);
    }

    fn stop(&self) {
        Updater::stop(self);
    }
}

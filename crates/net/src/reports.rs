//! Reports to the developer (reports.js; Settings -> Listening -> "Send statistics to help app development", on unless
//! turned off). When a recording of what the app listened to ends (with recording off: a stretch of listening of two
//! minutes or more), that recording, the day's log and history, and what this computer is (its name, hardware and the
//! app's settings, never a key) go to Sameh Faragallah's server, https://api.samehf.com/aca, when it says it is taking
//! reports. The server adds the internet address and the town. Only what is recorded after sending was turned on.
//! The server says what it takes (GET /status: mode): all of it; the log and history without the recording ("logs");
//! statistics only (the session's numbers, the computer and the app's use, counted here: no recording, log or history,
//! nor the words of a sentence); or nothing.
//!
//! The app only writes what is to be sent into data\reports\queue\ and starts the sender: this same program started
//! again on its own (`<the program> --send-reports <data folder> …`, see [`run_sender`]). The sender sends at once and
//! at full speed (gently while the app is listening again, so the speech is not slowed), one report after another until
//! none is left, and it goes on when the app is closed. On closing, the app starts one more: it waits for the app to
//! finish the recording, finds every recording not sent yet and sends them all. One sender at a time
//! (data\reports\sender.lock): a later one waits for the one before. A report cut off (no internet, the PC turned off)
//! carries on where it stopped the next time the app is opened, for two weeks. data\reports.json: this copy of the
//! app's id and since when it sends; data\reports\done.json: what was sent; data\reports\<report>\: its log and history
//! as they are sent.
use crate::{js, lock};
use aca_host::{Host, Module, Request, Response};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

/// The developer's server (`ACA_REPORTS_URL` replaces it, as before).
pub const DEFAULT_BASE: &str = "https://api.samehf.com/aca";
const APP_KEY: &str = "aca-reports-1"; // (the server checks it; it is no secret, it keeps stray robots out)
const PIECE: f64 = 4.0 * 1024.0 * 1024.0; // at full speed
const GENTLE_PIECE: f64 = 256.0 * 1024.0; // while the app is listening: about half a megabit a second
const GENTLE_RATE: f64 = 64.0 * 1024.0;
const RETRY: [f64; 3] = [30_000.0, 120_000.0, 300_000.0]; // tried again within the same run; after that, the next run
const KEEP_TRYING: f64 = 14.0 * 86_400_000.0;
const MIN_LISTEN: f64 = 120.0; // (seconds) with recording off, shorter stretches of listening send nothing
const FULL_WAIT: f64 = 3_600_000.0; // the server took all the reports it takes in a day from one place (429): all wait an hour
const JOIN_GAP: f64 = 3000.0; // (ms) pieces of one stretch of listening: one began this soon after the one before ended
const DONE_KEEP: usize = 3000; // what was sent (or joined), remembered so that it is not sent again
const SECRET_KEYS: [&str; 6] = ["esvKey", "apiBibleKey", "elevenlabsKey", "deepgramKey", "sonioxKey", "hfToken"];

type Item = Map<String, Value>;

/// `ACA_REPORTS_URL`, else the developer's server, without a slash at the end.
pub fn default_base() -> String {
    let b = std::env::var("ACA_REPORTS_URL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| DEFAULT_BASE.into());
    b.trim_end_matches('/').to_string()
}

// ------------------------------------------------------------------------------------------------ JavaScript's ways
fn now() -> f64 {
    js::now_ms() as f64
}

// a number as JSON writes it (whole numbers without ".0"; NaN and Infinity as null)
fn num(x: f64) -> Value {
    if !x.is_finite() {
        Value::Null
    } else if x.fract() == 0.0 && x.abs() < 9e15 {
        json!(x as i64)
    } else {
        json!(x)
    }
}

// JS truthiness of a value (`undefined` is None)
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        _ => true,
    }
}

// `Number(s)`
fn to_number(s: &str) -> f64 {
    let t = js::trim(s);
    if t.is_empty() {
        return 0.0;
    }
    match t.parse::<f64>() {
        Ok(x) if x.is_finite() || t.trim_start_matches(['+', '-']) == "Infinity" => x,
        _ => f64::NAN,
    }
}

// `+x` for what the files hold (`undefined`: NaN)
fn number(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::String(s)) => to_number(s),
        _ => f64::NAN,
    }
}

// `x || 0` for a number
fn or0(v: Option<&Value>) -> f64 {
    let x = number(v);
    if x.is_nan() { 0.0 } else { x }
}

// a value as a template literal writes it (`${x}`)
fn text(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => match n.as_f64() {
            Some(x) if x.fract() == 0.0 && x.abs() < 1e21 => format!("{}", x as i128),
            _ => n.to_string(),
        },
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Array(a)) => {
            a.iter().map(|x| if x.is_null() { String::new() } else { text(Some(x)) }).collect::<Vec<_>>().join(",")
        }
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

fn js_num(x: f64) -> String {
    if x.is_nan() { "NaN".into() } else { text(Some(&num(x))) }
}

// `x.toFixed(1)` (a value exactly half way goes up, as JS does)
fn to_fixed1(x: f64) -> String {
    let q = x * 4.0;
    if x.is_finite() && q.fract() == 0.0 && (q as i64) % 2 != 0 {
        return format!("{:.1}", (x * 10.0).ceil() / 10.0);
    }
    format!("{x:.1}")
}

// `+x.toFixed(1)`
fn fixed1(x: f64) -> Value {
    num(to_fixed1(x).parse::<f64>().unwrap_or(f64::NAN))
}

fn put(m: &mut Item, k: &str, v: Option<Value>) {
    if let Some(v) = v {
        m.insert(k.into(), v);
    }
}

fn cmp_num(d: f64) -> std::cmp::Ordering {
    d.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn b64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        s.push(A[(n >> 18) as usize & 63] as char);
        s.push(A[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { A[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { A[n as usize & 63] as char } else { '=' });
    }
    s
}

/// `process.platform`
fn platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    }
}

/// `os.arch()`
fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "x86" => "ia32",
        "aarch64" => "arm64",
        other => other,
    }
}

// ------------------------------------------------------------------------------------------------ the PC's clock
// days since 1970-01-01 of a date (a day or month past its end runs on into the next, as Date does)
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let ym = y * 12 + (m - 1);
    let (y, m) = (ym.div_euclid(12), ym.rem_euclid(12) + 1);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468 + (d - 1)
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

// a moment on this computer's clock
struct Lt {
    y: i64,
    mo: i64,
    d: i64,
    h: i64,
    mi: i64,
    s: i64,
    ms: i64,
}

// `new Date(t)` on this computer's clock (None: an Invalid Date)
fn local(t: f64) -> Option<Lt> {
    if !t.is_finite() || t.abs() > 8.64e15 {
        return None;
    }
    let ms = t.trunc() as i64;
    let l = ms + sys::offset_min(ms) * 60_000;
    let (days, rem) = (l.div_euclid(86_400_000), l.rem_euclid(86_400_000));
    let (y, mo, d) = civil_from_days(days);
    Some(Lt { y, mo, d, h: rem / 3_600_000, mi: rem / 60_000 % 60, s: rem / 1000 % 60, ms: rem % 1000 })
}

// `new Date(y, mo - 1, d, h, mi, s).getTime()`: a time that is not there (the clocks put forward) or there twice (put
// back) is taken as the clock read before the change, as V8 does
fn local_to_ms(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> f64 {
    let y = if (0..=99).contains(&y) { 1900 + y } else { y };
    let l = days_from_civil(y, mo, 1) * 86_400_000 + (d - 1) * 86_400_000 + h * 3_600_000 + mi * 60_000 + s * 1000;
    let off = |t: i64| sys::offset_min(t) * 60_000;
    let base = l - off(l);
    let (p, q) = (off(base - 6 * 3_600_000), off(base + 6 * 3_600_000));
    let t = if p == q || off(l - p) == p || off(l - q) != q { l - p } else { l - q };
    t as f64
}

/// `ymd(new Date(t))`: the PC's date, `2026-12-21`
fn ymd(t: f64) -> String {
    match local(t) {
        Some(l) => format!("{}-{:02}-{:02}", l.y, l.mo, l.d),
        None => "NaN-NaN-NaN".into(),
    }
}

/// `new Date(t).toLocaleTimeString()` as it reads in English (United States): `2:15:30 PM`.
pub fn time_string(t: f64) -> String {
    match local(t) {
        Some(l) => format!(
            "{}:{:02}:{:02} {}",
            if l.h % 12 == 0 { 12 } else { l.h % 12 },
            l.mi,
            l.s,
            if l.h < 12 { "AM" } else { "PM" }
        ),
        None => "Invalid Date".into(),
    }
}

// `YYYY-MM-DD_HHMMSS.ogg`: a recording's own name (when it began, on the PC's clock)
fn rec_name(f: &str) -> Option<[i64; 6]> {
    let b = f.as_bytes();
    if b.len() != 21 || b[4] != b'-' || b[7] != b'-' || b[10] != b'_' || &b[17..] != b".ogg" {
        return None;
    }
    let dig = |a: usize, z: usize| -> Option<i64> {
        b[a..z].iter().try_fold(0i64, |n, &c| c.is_ascii_digit().then(|| n * 10 + i64::from(c - b'0')))
    };
    Some([dig(0, 4)?, dig(5, 7)?, dig(8, 10)?, dig(11, 13)?, dig(13, 15)?, dig(15, 17)?])
}

fn is_rec_name(f: &str) -> bool {
    rec_name(f).is_some()
}

/// When a recording began, from its own name (ms since 1970; 0: not a recording's name).
pub fn began_of(file: &str) -> f64 {
    match rec_name(file) {
        Some([y, mo, d, h, mi, s]) => local_to_ms(y, mo, d, h, mi, s),
        None => 0.0,
    }
}

/// The days (the PC's dates) from one time to another, a week at most (`to` 0: the day of `from`).
pub fn days_of(from: f64, to: f64) -> Vec<String> {
    let to = if to != 0.0 && !to.is_nan() { to } else { from };
    let end = if from.is_nan() || to.is_nan() { f64::NAN } else { from.max(to) };
    let (Some(a), Some(b)) = (local(from), local(end)) else { return vec![] };
    let (mut z, last) = (days_from_civil(a.y, a.mo, a.d), days_from_civil(b.y, b.mo, b.d));
    let mut out = vec![];
    while z <= last && out.len() < 7 {
        let (y, m, d) = civil_from_days(z);
        out.push(format!("{y}-{m:02}-{d:02}"));
        z += 1;
    }
    out
}

// ------------------------------------------------------------------------------------------------ files
fn read_json(p: &Path) -> Option<Value> {
    let b = fs::read(p).ok()?;
    let s = String::from_utf8_lossy(&b);
    serde_json::from_str(s.strip_prefix('\u{feff}').unwrap_or(&s)).ok()
}

// written whole or not at all
fn write_json(p: &Path, v: &Value) -> io::Result<()> {
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    let mut tmp = p.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, serde_json::to_vec(v).map_err(io::Error::other)?)?;
    fs::rename(&tmp, p)
}

fn read_text(p: &Path) -> String {
    fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

fn mtime_ms(p: &Path) -> Option<f64> {
    let t = fs::metadata(p).ok()?.modified().ok()?;
    Some(t.duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0))
}

fn rm_rf(p: &Path) {
    let _ = fs::remove_dir_all(p);
}

// reads until the buffer is full or the file ends
fn fill(f: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

fn hash_file(p: &Path) -> io::Result<String> {
    let mut f = File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

fn sleep_ms(ms: f64) {
    if ms > 0.0 {
        thread::sleep(Duration::from_millis(ms.min(1e12) as u64));
    }
}

// a program's answer ('' when it fails or takes longer than `ms`)
fn run(cmd: &str, args: &[&str], ms: u64) -> String {
    let mut c = Command::new(cmd);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    sys::hide(&mut c);
    let Ok(mut child) = c.spawn() else { return String::new() };
    let mut out = child.stdout.take();
    let reader = thread::spawn(move || {
        let mut b = vec![];
        if let Some(o) = out.as_mut() {
            let _ = o.read_to_end(&mut b);
        }
        b
    });
    let t0 = Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) if t0.elapsed() < Duration::from_millis(ms) => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let b = reader.join().unwrap_or_default();
    if !ok || b.len() > 4 << 20 {
        return String::new();
    }
    String::from_utf8_lossy(&b).into_owned()
}

// ------------------------------------------------------------------------------------------------ Ogg recordings
// Ogg's checksum: CRC-32, polynomial 0x04C11DB7, not reflected
const OGG_CRC: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut r = (i as u32) << 24;
        let mut k = 0;
        while k < 8 {
            r = if r & 0x8000_0000 != 0 { (r << 1) ^ 0x04c1_1db7 } else { r << 1 };
            k += 1;
        }
        t[i] = r;
        i += 1;
    }
    t
};

/// Ogg's checksum of a page (its own checksum field set to 0 first).
pub fn ogg_crc(b: &[u8]) -> u32 {
    b.iter().fold(0u32, |c, &x| (c << 8) ^ OGG_CRC[usize::from((c >> 24) as u8 ^ x)])
}

/// One page of an Ogg file.
pub struct OggPage<'a> {
    /// The page's bytes.
    pub page: &'a [u8],
    pub flags: u8,
    pub granule: i64,
    /// Its segment table.
    pub laces: &'a [u8],
    pub body: &'a [u8],
}

/// An Ogg file's pages; a page cut off at the end (a recording that was never finished) is left out.
pub fn ogg_pages(buf: &[u8]) -> Result<Vec<OggPage<'_>>, String> {
    let mut pages = vec![];
    let mut i = 0usize;
    while i + 27 <= buf.len() {
        if &buf[i..i + 4] != b"OggS" {
            return Err("not an Ogg file".into());
        }
        let n = usize::from(buf[i + 26]);
        if i + 27 + n > buf.len() {
            break;
        }
        let laces = &buf[i + 27..i + 27 + n];
        let end = i + 27 + n + laces.iter().map(|&l| usize::from(l)).sum::<usize>();
        if end > buf.len() {
            break;
        }
        let mut g = [0u8; 8];
        g.copy_from_slice(&buf[i + 6..i + 14]);
        pages.push(OggPage { page: &buf[i..end], flags: buf[i + 5], granule: i64::from_le_bytes(g), laces, body: &buf[i + 27 + n..end] });
        i = end;
    }
    Ok(pages)
}

// 48 kHz samples in an Opus packet, from its first two bytes (RFC 6716, 3.1)
fn opus_samples(b0: u8, b1: Option<u8>) -> i64 {
    let cfg = usize::from(b0 >> 3);
    let c = b0 & 3;
    let size = if cfg < 12 {
        [480, 960, 1920, 2880][cfg & 3]
    } else if cfg < 16 {
        [480, 960][cfg & 1]
    } else {
        [120, 240, 480, 960][cfg & 3]
    };
    size * if c == 0 {
        1
    } else if c < 3 {
        2
    } else {
        i64::from(b1.unwrap_or(0) & 0x3f)
    }
}

/// Recordings joined into one (see [`join_ogg`]).
pub struct Joined {
    pub buf: Vec<u8>,
    /// Seconds into the whole where each piece's own sound begins.
    pub offsets: Vec<f64>,
    pub seconds: f64,
}

/// The pieces of one stretch of listening, one after another, as one Ogg Opus recording. Each page keeps its packets;
/// the headers are the first piece's; one serial number; the pages numbered on; and each page's position (48 kHz
/// samples decoded by its end) counted from the packets themselves, carried on from the pieces before.
pub fn join_ogg<B: AsRef<[u8]>>(bufs: &[B]) -> Result<Joined, String> {
    let mut out: Vec<Vec<u8>> = vec![];
    let mut offsets = vec![];
    let (mut serial, mut seq): (Option<[u8; 4]>, u32) = (None, 0);
    let (mut base, mut pre0, mut ch0) = (0i64, 0i64, 0u8);
    let (mut last_base, mut last_done, mut last_own) = (0i64, 0i64, 0i64);
    for (k, buf) in bufs.iter().enumerate() {
        let pages = ogg_pages(buf.as_ref())?;
        let h = match pages.first() {
            Some(p) if p.flags & 2 != 0 && p.body.len() >= 8 && &p.body[..8] == b"OpusHead" => p.body,
            _ => return Err("not an Ogg Opus recording".into()),
        };
        if h.len() < 12 {
            return Err("not an Ogg Opus recording".into());
        }
        let (channels, preskip) = (h[9], i64::from(u16::from_le_bytes([h[10], h[11]])));
        if k == 0 {
            pre0 = preskip;
            ch0 = channels;
        } else if channels != ch0 {
            return Err("the recordings are not alike".into());
        }
        offsets.push((base + preskip - pre0) as f64 / 48000.0);
        let mut j = 0;
        if k > 0 {
            while j < pages.len() && (pages[j].flags & 2 != 0 || pages[j].granule == 0) {
                j += 1; // (its own headers)
            }
        }
        // samples of the packets finished; the packet being read (its first bytes)
        let (mut done, mut open, mut own): (i64, Option<Vec<u8>>, i64) = (0, None, 0);
        for p in &pages[j..] {
            let mut pg = p.page.to_vec();
            let audio = p.flags & 2 == 0 && p.granule != 0;
            let (mut at, mut ended) = (0usize, false);
            if audio {
                for &l in p.laces {
                    let o = open.get_or_insert_with(Vec::new);
                    let mut x = 0;
                    while x < usize::from(l) && o.len() < 2 {
                        o.push(p.body[at + x]);
                        x += 1;
                    }
                    at += usize::from(l);
                    if l < 255 {
                        if let Some(o) = open.take().filter(|o| !o.is_empty()) {
                            done += opus_samples(o[0], o.get(1).copied());
                        }
                        ended = true;
                    }
                }
                if p.granule != -1 {
                    own = p.granule;
                }
            }
            let s = *serial.get_or_insert([pg[14], pg[15], pg[16], pg[17]]);
            pg[14..18].copy_from_slice(&s);
            pg[18..22].copy_from_slice(&seq.to_le_bytes());
            seq += 1;
            pg[5] = p.flags & !4; // (the end of the stream is marked on the last page only)
            if audio {
                pg[6..14].copy_from_slice(&(if ended { base + done } else { -1 }).to_le_bytes());
            }
            out.push(pg);
        }
        last_base = base;
        last_done = done;
        last_own = own;
        base += done;
    }
    // the last page ends the stream, and keeps what the last piece cut off its own end (its position less than decoded)
    let Some(last) = out.last_mut() else { return Err("not an Ogg Opus recording".into()) };
    if last_own > 0 && last_own < last_done {
        base = last_base + last_own;
        last[6..14].copy_from_slice(&base.to_le_bytes());
    }
    last[5] |= 4;
    for pg in &mut out {
        pg[22..26].copy_from_slice(&[0; 4]);
        let c = ogg_crc(pg);
        pg[22..26].copy_from_slice(&c.to_le_bytes());
    }
    Ok(Joined { buf: out.concat(), offsets, seconds: (base - pre0) as f64 / 48000.0 })
}

fn last_index_of(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if hay.len() < needle.len() {
        return None;
    }
    let mut i = from.min(hay.len() - needle.len());
    loop {
        if &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        if i == 0 {
            return None;
        }
        i -= 1;
    }
}

/// How long an Ogg Opus recording is, from its last page's position (always counted at 48 kHz, less the pre-skip): a
/// recording left running when the app closed has no "stopped" with its length. 0: not an Ogg file.
pub fn ogg_seconds(p: &Path) -> f64 {
    let read = || -> io::Result<f64> {
        let mut f = File::open(p)?;
        let size = f.metadata()?.len();
        let mut head = vec![0u8; size.min(4096) as usize];
        f.seek(SeekFrom::Start(0))?;
        fill(&mut f, &mut head)?;
        let preskip = match head.windows(8).position(|w| w == b"OpusHead") {
            Some(oh) if oh + 12 <= head.len() => f64::from(u16::from_le_bytes([head[oh + 10], head[oh + 11]])),
            _ => 0.0,
        };
        let n = size.min(65536) as usize;
        let mut tail = vec![0u8; n];
        f.seek(SeekFrom::Start(size - n as u64))?;
        fill(&mut f, &mut tail)?;
        let mut cur = last_index_of(&tail, b"OggS", n);
        while let Some(i) = cur {
            if i + 14 <= n {
                let mut g = [0u8; 8];
                g.copy_from_slice(&tail[i + 6..i + 14]);
                let g = i64::from_le_bytes(g);
                if g > 0 {
                    return Ok(js::round(((g as f64 - preskip) / 48000.0) * 10.0) / 10.0);
                }
            }
            cur = if i > 0 { last_index_of(&tail, b"OggS", i - 1) } else { None };
        }
        Ok(0.0)
    };
    read().unwrap_or(0.0) // (not an Ogg file)
}

// ------------------------------------------------------------------------------------------------ the files
/// Where reports are kept in the data folder.
#[derive(Clone)]
pub struct Places {
    /// `reports.json`: this copy of the app's id and since when it sends.
    pub state: PathBuf,
    /// `reports\`: each report's work folder.
    pub work: PathBuf,
    /// `reports\queue\`: what waits to be sent, a file each.
    pub queue: PathBuf,
    /// `reports\done.json`: what was sent (or joined).
    pub done: PathBuf,
    /// `reports\sender.lock`: the sender at work.
    pub lock: PathBuf,
    /// `reports\app-info.json`: what the app knows of itself, for the sender.
    pub info: PathBuf,
    /// `reports\full.json`: until when the server takes no more.
    pub full: PathBuf,
}

/// The old `where(DATA)`.
pub fn places(data: &Path) -> Places {
    let w = data.join("reports");
    Places {
        state: data.join("reports.json"),
        queue: w.join("queue"),
        done: w.join("done.json"),
        lock: w.join("sender.lock"),
        info: w.join("app-info.json"),
        full: w.join("full.json"),
        work: w,
    }
}

// until when the server said it takes no more today (0: it takes them)
fn full_until(f: &Places) -> f64 {
    let until = read_json(&f.full).map(|v| number(v.get("until"))).unwrap_or(0.0);
    if until > now() { until } else { 0.0 }
}

// `String(key).replace(/[^\w.-]/g, '_')` (one '_' a UTF-16 unit)
fn safe(key: &str) -> String {
    let mut s = String::with_capacity(key.len());
    for c in key.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-') {
            s.push(c);
        } else {
            for _ in 0..c.len_utf16() {
                s.push('_');
            }
        }
    }
    s
}

fn key_of(q: &Item) -> String {
    text(q.get("key"))
}

fn queue_file(f: &Places, key: &str) -> PathBuf {
    f.queue.join(format!("{}.json", safe(key)))
}

fn queued(f: &Places) -> Vec<Item> {
    let Ok(rd) = fs::read_dir(&f.queue) else { return vec![] };
    let mut out = vec![];
    for e in rd.flatten() {
        let name = e.file_name();
        if !name.to_string_lossy().ends_with(".json") {
            continue;
        }
        if let Some(Value::Object(q)) = read_json(&f.queue.join(&name)) {
            if truthy(q.get("key")) {
                out.push(q);
            }
        }
    }
    out
}

fn done_list(f: &Places) -> Vec<Value> {
    match read_json(&f.done) {
        Some(Value::Array(a)) => a,
        _ => vec![],
    }
}

fn is_known(f: &Places, key: &str) -> bool {
    queue_file(f, key).exists() || done_list(f).iter().any(|d| d.get("key").and_then(Value::as_str) == Some(key))
}

// the sender at work, if there is one (a lock file just made and not yet written counts too)
fn lock_holder(f: &Places) -> Option<Value> {
    let mt = mtime_ms(&f.lock)?;
    let l = read_json(&f.lock);
    let pid = l.as_ref().map(|l| number(l.get("pid"))).unwrap_or(f64::NAN);
    let Some(l) = l.filter(|l| truthy(Some(l)) && pid != 0.0 && !pid.is_nan()) else {
        return (now() - mt < 10_000.0).then(|| json!({ "pid": 0 }));
    };
    let at = if truthy(l.get("at")) { number(l.get("at")) } else { mt };
    (alive(pid) && now() - at < 3.0 * 3_600_000.0).then_some(l)
}

fn alive(pid: f64) -> bool {
    pid.fract() == 0.0 && pid > 0.0 && pid <= f64::from(u32::MAX) && sys::alive(pid as u32)
}

fn load_state(f: &Places) -> Item {
    let s = match read_json(&f.state) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let was = serde_json::to_string(&s).unwrap_or_default();
    let install = match s.get("install") {
        Some(Value::String(x)) if x.len() == 16 && x.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) => {
            Value::String(x.clone())
        }
        _ => Value::String(random_id()), // this copy of the app
    };
    // what was recorded before sending began is never sent
    let since = if truthy(s.get("since")) { s.get("since").cloned().unwrap_or(Value::Null) } else { num(now()) };
    let mut st = Map::new();
    st.insert("install".into(), install);
    st.insert("since".into(), since);
    if serde_json::to_string(&st).unwrap_or_default() != was {
        let _ = write_json(&f.state, &Value::Object(st.clone())); // (else the next time)
    }
    st
}

// `crypto.randomBytes(8).toString('hex')`
#[allow(deprecated)] // (ring's provider: only its random numbers are used here)
fn random_id() -> String {
    let mut b = [0u8; 8];
    if rustls::crypto::ring::default_provider().secure_random.fill(&mut b).is_err() {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        b = h.finish().to_le_bytes();
    }
    hex(&b)
}

// (the sender's own log: it has no app to write it) a line in today's log, as the app's log writes them
fn log_to(dir: &Path, msg: &str) {
    let Some(l) = local(now()) else { return };
    let _ = fs::create_dir_all(dir);
    let line = format!("{:02}:{:02}:{:02}.{:03}  report  {msg}\n", l.h, l.mi, l.s, l.ms);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join(format!("{}-{:02}-{:02}.log", l.y, l.mo, l.d))) {
        let _ = f.write_all(line.as_bytes()); // (the log is a nice-to-have)
    }
}

// ------------------------------------------------------------------------------------------------ this computer
// what Node's `os` said of the computer
struct Os {
    name: String,
    type_: String,
    release: String,
    version: String,
    cpu: String,
    total: f64,
    free: f64,
    uptime: f64,
    tz: String,
    locale: String,
    lan: Vec<(String, String)>,
}

// the time zone's name (IANA), from Windows' own name for it; else `Etc/GMT±h` for the offset now
#[cfg_attr(not(windows), allow(dead_code))]
fn iana(windows_name: &str) -> String {
    const ZONES: [(&str, &str); 52] = [
        ("Hawaiian Standard Time", "Pacific/Honolulu"),
        ("Alaskan Standard Time", "America/Anchorage"),
        ("Pacific Standard Time", "America/Los_Angeles"),
        ("US Mountain Standard Time", "America/Phoenix"),
        ("Mountain Standard Time", "America/Denver"),
        ("Central Standard Time", "America/Chicago"),
        ("Canada Central Standard Time", "America/Regina"),
        ("Central Standard Time (Mexico)", "America/Mexico_City"),
        ("Eastern Standard Time", "America/New_York"),
        ("US Eastern Standard Time", "America/Indianapolis"),
        ("Atlantic Standard Time", "America/Halifax"),
        ("Newfoundland Standard Time", "America/St_Johns"),
        ("SA Pacific Standard Time", "America/Bogota"),
        ("Venezuela Standard Time", "America/Caracas"),
        ("E. South America Standard Time", "America/Sao_Paulo"),
        ("Argentina Standard Time", "America/Buenos_Aires"),
        ("UTC", "Etc/UTC"),
        ("GMT Standard Time", "Europe/London"),
        ("Greenwich Standard Time", "Atlantic/Reykjavik"),
        ("Morocco Standard Time", "Africa/Casablanca"),
        ("W. Europe Standard Time", "Europe/Berlin"),
        ("Central Europe Standard Time", "Europe/Budapest"),
        ("Romance Standard Time", "Europe/Paris"),
        ("Central European Standard Time", "Europe/Warsaw"),
        ("W. Central Africa Standard Time", "Africa/Lagos"),
        ("Jordan Standard Time", "Asia/Amman"),
        ("GTB Standard Time", "Europe/Bucharest"),
        ("Middle East Standard Time", "Asia/Beirut"),
        ("Egypt Standard Time", "Africa/Cairo"),
        ("Syria Standard Time", "Asia/Damascus"),
        ("West Bank Standard Time", "Asia/Hebron"),
        ("South Africa Standard Time", "Africa/Johannesburg"),
        ("FLE Standard Time", "Europe/Kiev"),
        ("Israel Standard Time", "Asia/Jerusalem"),
        ("Libya Standard Time", "Africa/Tripoli"),
        ("Arabic Standard Time", "Asia/Baghdad"),
        ("Turkey Standard Time", "Europe/Istanbul"),
        ("Arab Standard Time", "Asia/Riyadh"),
        ("Russian Standard Time", "Europe/Moscow"),
        ("E. Africa Standard Time", "Africa/Nairobi"),
        ("Sudan Standard Time", "Africa/Khartoum"),
        ("Iran Standard Time", "Asia/Tehran"),
        ("Arabian Standard Time", "Asia/Dubai"),
        ("Pakistan Standard Time", "Asia/Karachi"),
        ("India Standard Time", "Asia/Calcutta"),
        ("China Standard Time", "Asia/Shanghai"),
        ("Singapore Standard Time", "Asia/Singapore"),
        ("W. Australia Standard Time", "Australia/Perth"),
        ("Tokyo Standard Time", "Asia/Tokyo"),
        ("Korea Standard Time", "Asia/Seoul"),
        ("AUS Eastern Standard Time", "Australia/Sydney"),
        ("New Zealand Standard Time", "Pacific/Auckland"),
    ];
    if let Some((_, z)) = ZONES.iter().find(|(w, _)| *w == windows_name) {
        return (*z).into();
    }
    let off = sys::offset_min(now() as i64);
    if off % 60 != 0 {
        return windows_name.into();
    }
    match -off / 60 {
        0 => "Etc/GMT".into(),
        h => format!("Etc/GMT{h:+}"),
    }
}

/// The calls the operating system answers: the clock's offset, whether a program runs, the computer, starting the
/// sender on its own.
#[cfg(windows)]
mod sys {
    use super::Os;
    use std::ffi::c_void;
    use std::process::Command;
    use std::ptr::{null, null_mut};

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct SysTime {
        year: u16,
        month: u16,
        dow: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        ms: u16,
    }
    #[repr(C)]
    #[derive(Default)]
    struct MemStatus {
        len: u32,
        load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page: u64,
        avail_page: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_ext: u64,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SystemTimeToTzSpecificLocalTime(tz: *const c_void, utc: *const SysTime, local: *mut SysTime) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn GetExitCodeProcess(h: *mut c_void, code: *mut u32) -> i32;
        fn CloseHandle(h: *mut c_void) -> i32;
        fn GetComputerNameExW(kind: i32, buf: *mut u16, size: *mut u32) -> i32;
        fn GlobalMemoryStatusEx(m: *mut MemStatus) -> i32;
        fn GetTickCount64() -> u64;
        fn GetUserDefaultLocaleName(buf: *mut u16, n: i32) -> i32;
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, ty: *mut u32, data: *mut c_void, size: *mut u32) -> i32;
    }
    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn GetAdaptersAddresses(family: u32, flags: u32, reserved: *mut c_void, out: *mut c_void, size: *mut u32) -> u32;
    }

    /// Minutes east of UTC on this computer's clock at that moment.
    pub fn offset_min(utc_ms: i64) -> i64 {
        let (days, rem) = (utc_ms.div_euclid(86_400_000), utc_ms.rem_euclid(86_400_000));
        let (y, m, d) = super::civil_from_days(days);
        if !(1601..=30827).contains(&y) {
            return 0;
        }
        let u = SysTime {
            year: y as u16,
            month: m as u16,
            dow: 0,
            day: d as u16,
            hour: (rem / 3_600_000) as u16,
            minute: (rem / 60_000 % 60) as u16,
            second: (rem / 1000 % 60) as u16,
            ms: 0,
        };
        let mut l = SysTime::default();
        // SAFETY: both structs are SYSTEMTIMEs; the call only reads the first and fills in the second.
        if unsafe { SystemTimeToTzSpecificLocalTime(null(), &u, &mut l) } == 0 {
            return 0;
        }
        let at = |t: &SysTime| {
            let _ = (t.dow, t.second, t.ms);
            super::days_from_civil(i64::from(t.year), i64::from(t.month), i64::from(t.day)) * 1440
                + i64::from(t.hour) * 60
                + i64::from(t.minute)
        };
        at(&l) - at(&u)
    }

    pub fn alive(pid: u32) -> bool {
        const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
        const STILL_ACTIVE: u32 = 259;
        // SAFETY: the handle opened is closed before returning; GetExitCodeProcess only fills in the number given.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                // (not allowed to look: it is there, another user's)
                return std::io::Error::last_os_error().raw_os_error() == Some(5);
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code) != 0;
            CloseHandle(h);
            ok && code == STILL_ACTIVE
        }
    }

    /// No window for a program run.
    pub fn hide(cmd: &mut Command) {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    /// The sender: no window, and it goes on when the app is closed.
    pub fn detach(cmd: &mut Command) {
        use std::os::windows::process::CommandExt;
        // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW
        cmd.creation_flags(0x0000_0008 | 0x0000_0200 | 0x0800_0000);
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    const HKLM: isize = 0x8000_0002u32 as i32 as isize;

    fn reg_str(sub: &str, name: &str) -> Option<String> {
        let (sub, name) = (wide(sub), wide(name));
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: the names end in 0; the buffer is as long as `size` says, and the call writes no more than that.
        let r = unsafe {
            RegGetValueW(HKLM, sub.as_ptr(), name.as_ptr(), 0x2, null_mut(), buf.as_mut_ptr().cast(), &mut size)
        };
        if r != 0 {
            return None;
        }
        let n = (size as usize / 2).min(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]).trim_end_matches('\0').to_string())
    }

    fn reg_dword(sub: &str, name: &str) -> Option<u32> {
        let (sub, name) = (wide(sub), wide(name));
        let mut v = 0u32;
        let mut size = 4u32;
        // SAFETY: as reg_str, with room for one DWORD.
        let r = unsafe {
            RegGetValueW(HKLM, sub.as_ptr(), name.as_ptr(), 0x10, null_mut(), (&mut v as *mut u32).cast(), &mut size)
        };
        (r == 0).then_some(v)
    }

    pub fn hostname() -> String {
        let mut n = 0u32;
        // SAFETY: asked first for the length (nothing written), then into a buffer of that length.
        unsafe {
            GetComputerNameExW(1, null_mut(), &mut n); // ComputerNameDnsHostname
            let mut buf = vec![0u16; n.max(1) as usize];
            if GetComputerNameExW(1, buf.as_mut_ptr(), &mut n) != 0 {
                return String::from_utf16_lossy(&buf[..(n as usize).min(buf.len())]);
            }
        }
        std::env::var("COMPUTERNAME").unwrap_or_default()
    }

    // the computer's own addresses (IPv4, its adapters that are up, not the loopback), as Node listed them
    #[cfg(target_pointer_width = "64")]
    fn lan() -> Vec<(String, String)> {
        let mut size: u32 = 32 * 1024;
        let mut buf: Vec<u64>;
        let mut tries = 0;
        let r = loop {
            buf = vec![0u64; (size as usize).div_ceil(8)];
            // SAFETY: the buffer (8-byte aligned) is as long as `size` says; the call writes no more than that.
            let r = unsafe { GetAdaptersAddresses(2, 0x2 | 0x4 | 0x8, null_mut(), buf.as_mut_ptr().cast(), &mut size) };
            tries += 1;
            if r == 111 && tries < 4 {
                continue; // ERROR_BUFFER_OVERFLOW: `size` is now what it needs
            }
            break r;
        };
        let mut out = vec![];
        if r != 0 {
            return out;
        }
        // SAFETY: the list the call wrote into `buf` (IP_ADAPTER_ADDRESSES_LH and IP_ADAPTER_UNICAST_ADDRESS_LH, read at
        // their fields' places on 64-bit Windows), walked by its own links while `buf` is held.
        unsafe {
            let mut p = buf.as_ptr().cast::<u8>();
            while !p.is_null() {
                let if_type = *p.add(100).cast::<u32>();
                let oper = *p.add(104).cast::<u32>();
                if oper == 1 && if_type != 24 {
                    let fname = *p.add(72).cast::<*const u16>();
                    let mut len = 0;
                    while !fname.is_null() && *fname.add(len) != 0 {
                        len += 1;
                    }
                    let name = if fname.is_null() {
                        String::new()
                    } else {
                        String::from_utf16_lossy(std::slice::from_raw_parts(fname, len))
                    };
                    let mut u = *p.add(24).cast::<*const u8>();
                    while !u.is_null() {
                        let sa = *u.add(16).cast::<*const u8>();
                        if !sa.is_null() && *sa.cast::<u16>() == 2 {
                            let a = std::slice::from_raw_parts(sa.add(4), 4);
                            out.push((name.clone(), format!("{}.{}.{}.{}", a[0], a[1], a[2], a[3])));
                        }
                        u = *u.add(8).cast::<*const u8>();
                    }
                }
                p = *p.add(8).cast::<*const u8>();
            }
        }
        out
    }
    #[cfg(not(target_pointer_width = "64"))]
    fn lan() -> Vec<(String, String)> {
        vec![]
    }

    pub fn os_facts() -> Os {
        let cv = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let build = reg_str(cv, "CurrentBuildNumber").unwrap_or_default();
        let major = reg_dword(cv, "CurrentMajorVersionNumber");
        let release = match (major, reg_dword(cv, "CurrentMinorVersionNumber")) {
            (Some(a), Some(b)) => format!("{a}.{b}.{build}"),
            _ => format!("{}.{build}", reg_str(cv, "CurrentVersion").unwrap_or_default()),
        };
        // (Windows 11 says it is Windows 10 there: its builds are 22000 and on)
        let mut version = reg_str(cv, "ProductName").unwrap_or_default();
        if major == Some(10) && build.parse::<u32>().unwrap_or(0) >= 22000 && version.starts_with("Windows 10") {
            version.replace_range(9..10, "1");
        }
        let cpu = reg_str(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").unwrap_or_default();
        let mut m = MemStatus { len: std::mem::size_of::<MemStatus>() as u32, ..MemStatus::default() };
        // SAFETY: the struct is a MEMORYSTATUSEX with its length set, as the call wants.
        let (total, free) = if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 {
            (m.total_phys as f64, m.avail_phys as f64)
        } else {
            (0.0, 0.0)
        };
        let _ = (m.load, m.total_page, m.avail_page, m.total_virtual, m.avail_virtual, m.avail_ext);
        // SAFETY: no arguments; it only answers.
        let uptime = (unsafe { GetTickCount64() } / 1000) as f64;
        let tz = reg_str(r"SYSTEM\CurrentControlSet\Control\TimeZoneInformation", "TimeZoneKeyName")
            .map(|k| super::iana(&k))
            .unwrap_or_default();
        let mut b = [0u16; 85];
        // SAFETY: the buffer holds 85 letters, as the call is told (LOCALE_NAME_MAX_LENGTH).
        let n = unsafe { GetUserDefaultLocaleName(b.as_mut_ptr(), 85) };
        let locale = if n > 1 { String::from_utf16_lossy(&b[..n as usize - 1]) } else { String::new() };
        Os { name: hostname(), type_: "Windows_NT".into(), release, version, cpu, total, free, uptime, tz, locale, lan: lan() }
    }
}

#[cfg(unix)]
mod sys {
    use super::{Os, run};
    use std::process::Command;

    /// Minutes east of UTC on this computer's clock at that moment.
    pub fn offset_min(utc_ms: i64) -> i64 {
        #[repr(C)]
        #[allow(dead_code)]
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
        let secs = utc_ms.div_euclid(1000);
        let mut tm =
            Tm { sec: 0, min: 0, hour: 0, mday: 0, mon: 0, year: 0, wday: 0, yday: 0, isdst: 0, gmtoff: 0, zone: std::ptr::null() };
        // SAFETY: localtime_r only reads the time given and fills in the struct given (laid out as on 64-bit macOS and
        // Linux).
        if unsafe { localtime_r(&secs, &mut tm) }.is_null() {
            return 0;
        }
        tm.gmtoff / 60
    }

    pub fn alive(pid: u32) -> bool {
        unsafe extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        let Ok(p) = i32::try_from(pid) else { return false };
        // SAFETY: signal 0 only asks whether the process is there; nothing is sent to it.
        if unsafe { kill(p, 0) } == 0 {
            return true;
        }
        std::io::Error::last_os_error().raw_os_error() == Some(1) // (EPERM: there, another user's)
    }

    pub fn hide(_cmd: &mut Command) {}

    pub fn hostname() -> String {
        run("uname", &["-n"], 5000).trim().to_string()
    }

    /// The sender: a session of its own, so that it goes on when the app is closed.
    pub fn detach(cmd: &mut Command) {
        use std::os::unix::process::CommandExt;
        unsafe extern "C" {
            fn setsid() -> i32;
        }
        let pre = || -> std::io::Result<()> {
            // SAFETY: setsid only makes this new process the leader of a session of its own (and is safe after fork).
            unsafe { setsid() };
            Ok(())
        };
        // SAFETY: the closure only calls setsid, which may be called between fork and exec.
        unsafe { cmd.pre_exec(pre) };
    }

    fn line_after(text: &str, key: &str) -> String {
        text.lines()
            .find(|l| l.starts_with(key))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim().to_string())
            .unwrap_or_default()
    }

    pub fn os_facts() -> Os {
        let snr = run("uname", &["-snr"], 5000);
        let mut it = snr.split_whitespace();
        let (type_, name, release) =
            (it.next().unwrap_or("").to_string(), it.next().unwrap_or("").to_string(), it.next().unwrap_or("").to_string());
        let version = run("uname", &["-v"], 5000).trim().to_string();
        let (cpu, total, free, uptime, lan);
        if cfg!(target_os = "macos") {
            cpu = run("sysctl", &["-n", "machdep.cpu.brand_string"], 5000).trim().to_string();
            total = run("sysctl", &["-n", "hw.memsize"], 5000).trim().parse::<f64>().unwrap_or(0.0);
            let vm = run("vm_stat", &[], 5000);
            let page = vm
                .split("page size of ")
                .nth(1)
                .and_then(|r| r.split_whitespace().next())
                .and_then(|n| n.parse::<f64>().ok())
                .unwrap_or(4096.0);
            free = line_after(&vm, "Pages free").trim_end_matches('.').parse::<f64>().unwrap_or(0.0) * page;
            let boot = run("sysctl", &["-n", "kern.boottime"], 5000);
            let sec = boot
                .split("sec = ")
                .nth(1)
                .and_then(|r| r.split(',').next())
                .and_then(|n| n.trim().parse::<f64>().ok())
                .unwrap_or(0.0);
            uptime = if sec > 0.0 { (super::now() / 1000.0 - sec).floor() } else { 0.0 };
            // `ifconfig`: an interface's line, then its addresses; up and running, not the loopback
            let mut list = vec![];
            let (mut iface, mut skip) = (String::new(), true);
            for l in run("ifconfig", &[], 5000).lines() {
                if !l.starts_with([' ', '\t']) {
                    if let Some((n, rest)) = l.split_once(':') {
                        iface = n.to_string();
                        let flags: Vec<&str> = rest
                            .split_once('<')
                            .and_then(|(_, r)| r.split_once('>'))
                            .map(|(f, _)| f.split(',').collect())
                            .unwrap_or_default();
                        skip = !(flags.contains(&"UP") && flags.contains(&"RUNNING")) || flags.contains(&"LOOPBACK");
                    }
                } else if let Some(r) = l.trim_start().strip_prefix("inet ") {
                    if let (false, Some(a)) = (skip, r.split_whitespace().next()) {
                        list.push((iface.clone(), a.to_string()));
                    }
                }
            }
            lan = list;
        } else {
            cpu = line_after(&std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default(), "model name");
            let mem = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
            let kb = |k: &str| line_after(&mem, k).trim_end_matches("kB").trim().parse::<f64>().unwrap_or(0.0) * 1024.0;
            total = kb("MemTotal");
            free = kb("MemAvailable");
            uptime = std::fs::read_to_string("/proc/uptime")
                .ok()
                .and_then(|s| s.split_whitespace().next().and_then(|n| n.parse::<f64>().ok()))
                .unwrap_or(0.0);
            let mut list = vec![];
            for l in run("ip", &["-4", "-o", "addr", "show"], 5000).lines() {
                let f: Vec<&str> = l.split_whitespace().collect();
                if f.len() > 3 && f[2] == "inet" && f[1] != "lo" {
                    list.push((f[1].to_string(), f[3].split('/').next().unwrap_or("").to_string()));
                }
            }
            lan = list;
        }
        let tz = std::env::var("TZ")
            .ok()
            .filter(|z| !z.is_empty())
            .or_else(|| {
                std::fs::read_link("/etc/localtime")
                    .ok()
                    .and_then(|p| p.to_string_lossy().split("zoneinfo/").nth(1).map(str::to_string))
            })
            .unwrap_or_default();
        let lang = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()));
        let locale = match lang.as_deref().map(|l| l.split(['.', '@']).next().unwrap_or("")) {
            Some(l) if !l.is_empty() && l != "C" && l != "POSIX" => l.replace('_', "-"),
            _ => "en-US".into(),
        };
        Os { name, type_, release, version, cpu, total, free, uptime, tz, locale, lan }
    }
}

#[cfg(not(any(windows, unix)))]
mod sys {
    use super::Os;
    pub fn offset_min(_utc_ms: i64) -> i64 {
        0
    }
    pub fn alive(_pid: u32) -> bool {
        false
    }
    pub fn hide(_cmd: &mut std::process::Command) {}
    pub fn hostname() -> String {
        String::new()
    }
    pub fn detach(_cmd: &mut std::process::Command) {}
    pub fn os_facts() -> Os {
        Os {
            name: String::new(),
            type_: String::new(),
            release: String::new(),
            version: String::new(),
            cpu: String::new(),
            total: 0.0,
            free: 0.0,
            uptime: 0.0,
            tz: String::new(),
            locale: String::new(),
            lan: vec![],
        }
    }
}

// what this computer is, once a run: Windows asks CIM, a Mac its System Information
fn computer_details() -> Value {
    if cfg!(windows) {
        let ps = r#"$ErrorActionPreference='SilentlyContinue'
$o=[ordered]@{}
$cs=Get-CimInstance Win32_ComputerSystem; $o.maker=$cs.Manufacturer; $o.model=$cs.Model
$os=Get-CimInstance Win32_OperatingSystem; $o.os=$os.Caption; $o.osVersion=$os.Version; $o.osBuild=$os.BuildNumber
if($os.LastBootUpTime){$o.lastBoot=$os.LastBootUpTime.ToString('yyyy-MM-dd HH:mm')}; if($os.InstallDate){$o.osInstalled=$os.InstallDate.ToString('yyyy-MM-dd')}
$o.cpu=@(Get-CimInstance Win32_Processor | ForEach-Object { [ordered]@{name=($_.Name -replace '\s+',' ').Trim(); cores=$_.NumberOfCores; threads=$_.NumberOfLogicalProcessors; mhz=$_.MaxClockSpeed} })
$vram=@{}; Get-ItemProperty 'HKLM:\SYSTEM\ControlSet001\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0*' | ForEach-Object { if($_.'HardwareInformation.qwMemorySize'){ $vram[$_.DriverDesc]=[math]::Round($_.'HardwareInformation.qwMemorySize'/1MB) } }
$o.gpu=@(Get-CimInstance Win32_VideoController | ForEach-Object { [ordered]@{name=$_.Name; driver=$_.DriverVersion; driverDate=$(if($_.DriverDate){$_.DriverDate.ToString('yyyy-MM-dd')}); vramMB=$(if($vram[$_.Name]){$vram[$_.Name]}else{[math]::Round($_.AdapterRAM/1MB)}); mode=$_.VideoModeDescription} })
$o.sound=@(Get-CimInstance Win32_SoundDevice | ForEach-Object { $_.Name })
$o.disks=@(Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' | ForEach-Object { [ordered]@{drive=$_.DeviceID; sizeGB=[math]::Round($_.Size/1GB); freeGB=[math]::Round($_.FreeSpace/1GB,1)} })
$o.board=@(Get-CimInstance Win32_BaseBoard | ForEach-Object { ($_.Manufacturer + ' ' + $_.Product).Trim() }) -join ', '
try { $o.home=(Get-WinHomeLocation).HomeLocation; $o.culture=(Get-Culture).Name; $o.ui=(Get-UICulture).Name } catch {}
try { Add-Type -AssemblyName System.Windows.Forms; $o.screens=@([System.Windows.Forms.Screen]::AllScreens | ForEach-Object { '{0} x {1}{2}' -f $_.Bounds.Width,$_.Bounds.Height,$(if($_.Primary){' (main)'}else{''}) }) } catch {}
$o | ConvertTo-Json -Depth 4 -Compress"#;
        let enc: Vec<u8> = ps.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let out = run(
            "powershell.exe",
            &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &b64(&enc)],
            40_000,
        );
        return match serde_json::from_str::<Value>(js::trim(&out)) {
            Ok(v) if truthy(Some(&v)) => v,
            _ => json!({}),
        };
    }
    if cfg!(target_os = "macos") {
        let sp = run("system_profiler", &["SPHardwareDataType", "SPDisplaysDataType", "-json"], 40_000);
        let ver = run("sw_vers", &["-productVersion"], 40_000);
        let ver = js::trim(&ver).to_string();
        let mac = || -> Option<Value> {
            let j: Value = serde_json::from_str(&sp).ok()?;
            let hw = j.get("SPHardwareDataType").and_then(|a| a.get(0)).cloned().unwrap_or(json!({}));
            let gpus = match j.get("SPDisplaysDataType") {
                None | Some(Value::Null) => vec![],
                Some(Value::Array(a)) => a.clone(),
                _ => return None,
            };
            let model: Vec<String> =
                [hw.get("machine_name"), hw.get("machine_model")].iter().filter(|v| truthy(**v)).map(|v| text(*v)).collect();
            let name = if truthy(hw.get("chip_type")) {
                hw.get("chip_type").cloned()
            } else if truthy(hw.get("cpu_type")) {
                hw.get("cpu_type").cloned()
            } else {
                Some(json!(""))
            };
            let mut cpu = Map::new();
            put(&mut cpu, "name", name);
            put(&mut cpu, "cores", hw.get("number_processors").cloned());
            let mut out = Map::new();
            out.insert("maker".into(), json!("Apple"));
            out.insert("model".into(), json!(model.join(" ")));
            out.insert("os".into(), json!("macOS"));
            out.insert("osVersion".into(), json!(ver));
            out.insert("cpu".into(), json!([cpu]));
            put(&mut out, "memory", hw.get("physical_memory").cloned());
            let gpu: Vec<Value> = gpus
                .iter()
                .map(|g| {
                    let mut m = Map::new();
                    put(&mut m, "name", if truthy(g.get("sppci_model")) { g.get("sppci_model").cloned() } else { g.get("_name").cloned() });
                    put(&mut m, "cores", g.get("sppci_cores").cloned());
                    Value::Object(m)
                })
                .collect();
            out.insert("gpu".into(), Value::Array(gpu));
            let mut screens = vec![];
            for g in &gpus {
                for s in g.get("spdisplays_ndrvs").and_then(Value::as_array).into_iter().flatten() {
                    let res = if truthy(s.get("_spdisplays_resolution")) {
                        s.get("_spdisplays_resolution")
                    } else {
                        s.get("spdisplays_resolution")
                    };
                    let parts: Vec<String> = [s.get("_name"), res].iter().filter(|v| truthy(**v)).map(|v| text(*v)).collect();
                    screens.push(json!(parts.join(": ")));
                }
            }
            out.insert("screens".into(), Value::Array(screens));
            Some(Value::Object(out))
        };
        return mac().unwrap_or_else(|| json!({ "os": "macOS", "osVersion": ver }));
    }
    json!({})
}

// `os.cpus().length`
fn cores() -> usize {
    thread::available_parallelism().map(|n| n.get()).unwrap_or(0)
}

// the app's folder with the home folder written as %USERPROFILE% (`o.ROOT.split(os.homedir()).join(…)`)
fn folder_text(root: &Path) -> String {
    let r = root.to_string_lossy().into_owned();
    let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
    #[allow(deprecated)]
    let home = if home.is_empty() {
        std::env::home_dir().map(|h| h.to_string_lossy().into_owned()).unwrap_or_default()
    } else {
        home
    };
    if home.is_empty() { r } else { r.replace(&home, "%USERPROFILE%") }
}

// ------------------------------------------------------------------------------------------------ in the app
/// What the old `createReporter` took, and what can be replaced (tests).
pub struct ReporterOptions {
    /// When the app started (`startedAt` in each report, ms since 1970).
    pub started_at: u64,
    /// The port the app's own server answers on (`getPort()`): the sender asks `/api/reports` there whether the app is
    /// listening, and sends gently while it is.
    pub port: Arc<dyn Fn() -> u16 + Send + Sync>,
    /// `info()`: what the app knows of its speech and settings, kept with each report: `{ speech, settings, paid }`
    /// (the settings without the phone remote's PIN; never a key).
    pub info: Arc<dyn Fn() -> Value + Send + Sync>,
    /// settings.json, which the sender reads (`sendReports`, and the keys it takes out of the log). Default: where the
    /// server keeps it (beside the app, or in a data folder of its own).
    pub settings_file: Option<PathBuf>,
    /// The developer's server. Default: [`default_base`].
    pub base: Option<String>,
    /// The program started as the sender. Default: this program (`std::env::current_exe()`).
    pub sender_exe: Option<PathBuf>,
    /// `desktop` in each report (the old app: running as the desktop program, not as a server on its own).
    pub desktop: bool,
    /// How soon after `start` recordings not sent yet are looked for (30 s), and how often what waits is tried again
    /// while the app is open (30 minutes).
    pub first_scan_ms: u64,
    pub every_ms: u64,
}

impl Default for ReporterOptions {
    fn default() -> Self {
        ReporterOptions {
            started_at: js::now_ms(),
            port: Arc::new(|| 0),
            info: Arc::new(|| json!({})),
            settings_file: None,
            base: None,
            sender_exe: None,
            desktop: true,
            first_scan_ms: 30_000,
            every_ms: 30 * 60_000,
        }
    }
}

/// Reports to the developer as the running app sees them (the old `createReporter`). The server calls:
/// [`Reporter::start`] once it has started (recordings not sent yet: half a minute after starting);
/// [`Reporter::setting_changed`] after every change of the settings; [`Reporter::listening_ended`] when listening
/// stops; [`Reporter::recording_ended`] with the speech engine's "recording ended" event; [`Reporter::closing`] first
/// thing as the app closes. As a `Module` it answers `GET /api/reports` and `POST /api/feedback`.
#[derive(Clone)]
pub struct Reporter(Arc<Inner>);

struct Inner {
    host: Arc<dyn Host>,
    o: ReporterOptions,
    f: Places,
    data: PathBuf,
    base: String,
    settings_file: PathBuf,
    st: Mutex<Item>,
    folder_created: Option<f64>,
    /// Closed (the app is closing), and the timers' wake-up.
    timer: Arc<(Mutex<bool>, Condvar)>,
    started: AtomicBool,
    ops: Mutex<()>,
    agent: ureq::Agent,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let (m, c) = &*self.timer;
        *lock(m) = true;
        c.notify_all();
    }
}

// waits until then; true: the app is closing
fn wait_until(t: &(Mutex<bool>, Condvar), until: Instant) -> bool {
    let (m, c) = t;
    let mut closed = lock(m);
    loop {
        if *closed {
            return true;
        }
        let now = Instant::now();
        if now >= until {
            return false;
        }
        closed = match c.wait_timeout(closed, until - now) {
            Ok((g, _)) => g,
            Err(e) => e.into_inner().0,
        };
    }
}

// `/^[^\s@]+@[^\s@]+\.[^\s@]+$/`
fn email_ok(e: &str) -> bool {
    let mut parts = e.split('@');
    let (Some(name), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else { return false };
    if name.is_empty() || e.chars().any(js::is_space) {
        return false;
    }
    let d: Vec<char> = domain.chars().collect();
    d.len() >= 3 && d[1..d.len() - 1].contains(&'.')
}

impl Reporter {
    pub fn new(host: Arc<dyn Host>, o: ReporterOptions) -> Reporter {
        let (data, root) = (host.data().to_path_buf(), host.root().to_path_buf());
        let f = places(&data);
        let st = load_state(&f);
        let settings_file = o.settings_file.clone().unwrap_or_else(|| {
            if data == root.join("data") { root.join("settings.json") } else { data.join("settings.json") }
        });
        let base = o.base.as_deref().map(|b| b.trim_end_matches('/').to_string()).unwrap_or_else(default_base);
        let folder_created = fs::metadata(&root)
            .and_then(|m| m.created())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| js::round(d.as_secs_f64() * 1000.0))
            .filter(|x| *x != 0.0);
        Reporter(Arc::new(Inner {
            host,
            o,
            f,
            data,
            base,
            settings_file,
            st: Mutex::new(st),
            folder_created,
            timer: Arc::new((Mutex::new(false), Condvar::new())),
            started: AtomicBool::new(false),
            ops: Mutex::new(()),
            agent: crate::http_agent(Some(Duration::from_secs(20))),
        }))
    }

    /// This copy of the app's id (`reports.json`).
    pub fn install(&self) -> String {
        text(lock(&self.0.st).get("install"))
    }

    fn on(&self) -> bool {
        self.0.host.setting("sendReports") != Value::Bool(false)
    }

    fn log(&self, m: &str) {
        self.0.host.log_line("report", m);
    }

    // what the app knows of itself, kept with each report (the sender is another process)
    fn snapshot(&self) -> Item {
        let i = &self.0;
        let mut app = Map::new();
        app.insert("desktop".into(), json!(i.o.desktop));
        app.insert("platform".into(), json!(platform()));
        app.insert("startedAt".into(), json!(i.o.started_at));
        put(&mut app, "folderCreated", i.folder_created.map(num));
        app.insert("folder".into(), json!(folder_text(i.host.root())));
        let mut m = Map::new();
        m.insert("app".into(), Value::Object(app));
        if let Value::Object(info) = (i.o.info)() {
            for (k, v) in info {
                m.insert(k, v);
            }
        }
        m
    }

    fn add(&self, mut item: Item) -> bool {
        let _g = lock(&self.0.ops);
        let key = key_of(&item);
        if !self.on() || is_known(&self.0.f, &key) {
            return false;
        }
        item.insert("added".into(), num(now()));
        item.insert("info".into(), Value::Object(self.snapshot()));
        match write_json(&queue_file(&self.0.f, &key), &Value::Object(item)) {
            Ok(()) => true,
            Err(e) => {
                self.log(&format!("Could not keep {key} to send: {e}"));
                false
            }
        }
    }

    /// The speech engine finished a recording: its event, `{ file, on: false, seconds }`.
    pub fn recording_ended(&self, r: &Value) {
        let Some(file) = r.get("file").and_then(Value::as_str).filter(|f| is_rec_name(f)) else { return };
        let began = began_of(file);
        let secs = number(r.get("seconds"));
        let ended = if secs > 0.0 { began + js::round(secs * 1000.0) } else { now() };
        let mut item = Map::new();
        item.insert("key".into(), json!(format!("rec:{file}")));
        item.insert("kind".into(), json!("recording"));
        item.insert("file".into(), json!(file));
        item.insert("began".into(), num(began));
        item.insert("ended".into(), num(ended));
        put(&mut item, "seconds", r.get("seconds").cloned());
        if self.add(item) {
            self.start_sender(&[]);
        }
    }

    /// Listening stopped (ms since 1970). It only counts with recording off: otherwise the recording makes the report.
    pub fn listening_ended(&self, began: u64, ended: u64) {
        let (b, e) = (began as f64, ended as f64);
        if truthy(Some(&self.0.host.setting("recordService"))) || began == 0 || (e - b) / 1000.0 < MIN_LISTEN {
            return;
        }
        let mut item = Map::new();
        item.insert("key".into(), json!(format!("listen:{began}")));
        item.insert("kind".into(), json!("listening"));
        item.insert("began".into(), json!(began));
        item.insert("ended".into(), json!(ended));
        item.insert("seconds".into(), num(js::round((e - b) / 1000.0)));
        if self.add(item) {
            self.start_sender(&[]);
        }
    }

    /// The sender: on its own, so that it goes on when the app is closed (`extra`: `--scan`, `--closing`,
    /// `--wait-pid <pid>`).
    pub fn start_sender(&self, extra: &[&str]) {
        let i = &self.0;
        if !self.on() {
            return;
        }
        let _ = write_json(&i.f.info, &Value::Object(self.snapshot())); // (it does without)
        let exe = match i.o.sender_exe.clone().map(Ok).unwrap_or_else(std::env::current_exe) {
            Ok(p) => p,
            Err(e) => return self.log(&format!("Could not start sending to the developer: {e}")),
        };
        let mut c = Command::new(&exe);
        c.arg("--send-reports")
            .arg(&i.data)
            .arg("--root")
            .arg(i.host.root())
            .arg("--settings")
            .arg(&i.settings_file)
            .arg("--version")
            .arg(i.host.version())
            .arg("--port")
            .arg((i.o.port)().to_string())
            .arg("--base")
            .arg(&i.base)
            .args(extra)
            .current_dir(i.host.root())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        sys::detach(&mut c);
        match c.spawn() {
            Ok(mut child) => {
                // (only so that it is not left a zombie on a Mac when it ends while the app is open)
                let _ = thread::Builder::new().name("reports-sender".into()).spawn(move || {
                    let _ = child.wait();
                });
            }
            Err(e) => self.log(&format!("Could not start sending to the developer: {e}")),
        }
    }

    /// What is left from before (the app closed while sending, the PC turned off) is looked for soon after starting;
    /// what waits is tried again every half hour while no sender is at work.
    pub fn start(&self) {
        if self.0.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak: Weak<Inner> = Arc::downgrade(&self.0);
        let timer = self.0.timer.clone();
        let (first, every) = (self.0.o.first_scan_ms, self.0.o.every_ms.max(1));
        let _ = thread::Builder::new().name("reports-timer".into()).spawn(move || {
            let t0 = Instant::now();
            let (mut scanned, mut n) = (false, 1u64);
            loop {
                let tick = every.saturating_mul(n);
                let scan_now = !scanned && first <= tick;
                if wait_until(&timer, t0 + Duration::from_millis(if scan_now { first } else { tick })) {
                    return;
                }
                let Some(inner) = weak.upgrade() else { return };
                let me = Reporter(inner);
                if scan_now {
                    scanned = true;
                    me.start_sender(&["--scan"]);
                } else {
                    n += 1;
                    let f = &me.0.f;
                    if !queued(f).is_empty() && lock_holder(f).is_none() && full_until(f) == 0.0 {
                        me.start_sender(&[]);
                    }
                }
            }
        });
    }

    /// The app is closing: one more sender, which waits for `wait_pid` to end (this program, whose speech engine
    /// finishes the recording as it closes: pass `std::process::id()`), then finds every recording not sent and sends
    /// them all.
    pub fn closing(&self, wait_pid: Option<u32>) {
        {
            let (m, c) = &*self.0.timer;
            let mut closed = lock(m);
            if *closed {
                return;
            }
            *closed = true;
            c.notify_all();
        }
        let pid = wait_pid.filter(|p| *p != 0).map(|p| p.to_string());
        let mut extra = vec!["--scan", "--closing"];
        if let Some(p) = &pid {
            extra.push("--wait-pid");
            extra.push(p);
        }
        self.start_sender(&extra);
    }

    /// The settings changed (`before` and `after` as settings.json holds them).
    pub fn setting_changed(&self, before: &Value, after: &Value) {
        let was = before.get("sendReports") != Some(&Value::Bool(false));
        let now_on = after.get("sendReports") != Some(&Value::Bool(false));
        let _g = lock(&self.0.ops);
        if !was && now_on {
            let st = {
                let mut st = lock(&self.0.st);
                st.insert("since".into(), num(now()));
                st.clone()
            };
            let _ = write_json(&self.0.f.state, &Value::Object(st)); // (else the next time)
            self.log("Sending recordings to the developer: on");
        } else if was && !now_on {
            self.log("Sending recordings to the developer: off");
            for q in queued(&self.0.f) {
                let k = key_of(&q);
                let _ = fs::remove_file(queue_file(&self.0.f, &k));
                rm_rf(&self.0.f.work.join(safe(&k)));
            }
        }
    }

    /// How sending stands: `{ on, waiting, sending, lastSent, lastFile, error, full, to }`.
    pub fn status(&self) -> Value {
        let f = &self.0.f;
        let q = queued(f);
        let last = done_list(f)
            .into_iter()
            .filter(|d| matches!(d.get("how").and_then(Value::as_str), Some("sent" | "logs" | "stats")))
            .next_back();
        let mut m = Map::new();
        m.insert("on".into(), json!(self.on()));
        m.insert("waiting".into(), json!(q.len()));
        m.insert("sending".into(), json!(lock_holder(f).is_some()));
        match &last {
            Some(l) => {
                put(&mut m, "lastSent", l.get("at").cloned());
                put(&mut m, "lastFile", l.get("file").cloned());
            }
            None => {
                m.insert("lastSent".into(), Value::Null);
                m.insert("lastFile".into(), Value::Null);
            }
        }
        let error = q.iter().find(|x| truthy(x.get("error"))).and_then(|x| x.get("error").cloned());
        m.insert("error".into(), error.unwrap_or(Value::Null));
        let full = full_until(f);
        m.insert("full".into(), if full != 0.0 { num(full) } else { Value::Null });
        let b = &self.0.base;
        let to = b.strip_prefix("https://").or_else(|| b.strip_prefix("http://")).unwrap_or(b);
        m.insert("to".into(), json!(to));
        Value::Object(m)
    }

    /// An idea or a problem written in Settings, with the sender's email: sent at once (whatever the statistics switch
    /// says: the person chose to send it), with what the developer needs to answer it. Err: what the page shows.
    pub fn feedback(&self, kind: &str, text: &str, email: &str) -> Result<(), String> {
        let h = &self.0.host;
        let mut app = Map::new();
        app.insert("version".into(), json!(h.version()));
        app.insert("platform".into(), json!(platform()));
        app.insert("desktop".into(), json!(self.0.o.desktop));
        app.insert("install".into(), json!(self.install()));
        app.insert("computer".into(), json!(sys::hostname()));
        for (k, s) in [("speech", "speechProvider"), ("language", "listenLang")] {
            put(&mut app, k, Some(h.setting(s)).filter(|v| !v.is_null()));
        }
        let body = json!({ "kind": kind, "text": text, "email": email, "app": app });
        let sent = self
            .0
            .agent
            .post(&format!("{}/feedback", self.0.base))
            .header("Content-Type", "application/json")
            .header("X-ACA-Key", APP_KEY)
            .send(body.to_string().as_bytes());
        let Ok(mut r) = sent else {
            return Err("The developer's server could not be reached. Is this PC on the internet?".into());
        };
        let status = r.status().as_u16();
        if !(200..300).contains(&status) {
            let j: Value = r.body_mut().read_to_vec().ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(json!({}));
            return Err(match j.get("detail") {
                Some(Value::String(d)) => d.clone(),
                _ => format!("The developer's server answered {status}."),
            });
        }
        self.log(&format!(
            "Sent {} to the developer ({} letters).",
            if kind == "idea" { "an idea" } else { "a problem" },
            js::len16(text)
        ));
        Ok(())
    }

    fn feedback_route(&self, b: &Value) -> Response {
        let field = |k: &str, n: usize| js::slice16(js::trim(&js::string_of(b.get(k).unwrap_or(&Value::Null))), n).to_string();
        let kind = if b.get("kind").and_then(Value::as_str) == Some("idea") { "idea" } else { "problem" };
        let (text, email) = (field("text", 5000), field("email", 200));
        if text.is_empty() {
            return Response::error(400, "Write what happened, or your idea.");
        }
        if !email_ok(&email) {
            return Response::error(400, "Write your email address, so the developer can answer.");
        }
        match self.feedback(kind, &text, &email) {
            Ok(()) => Response::ok(&json!({ "ok": true })),
            Err(e) => Response::error(502, &e),
        }
    }
}

impl Module for Reporter {
    fn name(&self) -> &'static str {
        "reports"
    }

    fn handle(&self, req: &Request) -> Option<Response> {
        match (req.method.as_str(), req.path.as_str()) {
            // how sending stands (Settings -> Listening); the sender asks whether the app is listening (it sends gently
            // then)
            ("GET", "/api/reports") => {
                let mut s = self.status();
                if let Value::Object(m) = &mut s {
                    m.insert("listening".into(), json!(self.0.host.speech().listening()));
                }
                Some(Response::ok(&s))
            }
            // an idea or a problem from Settings (under the preview), with the sender's email
            ("POST", "/api/feedback") => Some(self.feedback_route(&req.json())),
            _ => None,
        }
    }

    fn start(&self) {
        Reporter::start(self);
    }

    /// The app is closing: the sender started now waits for this program to end (the recording is finished by then).
    fn stop(&self) {
        self.closing(Some(std::process::id()));
    }
}

// ------------------------------------------------------------------------------------------------ the sender
/// What a sender is told (the old command line: `--data … --root … --settings … --version … --port … [--scan]
/// [--closing] [--wait-pid …]`, and now the developer's server, `--base …`).
#[derive(Clone, Debug)]
pub struct SenderArgs {
    pub data: PathBuf,
    pub settings: PathBuf,
    /// The app's folder (`bible-keys.json`, whose keys are taken out of the log too).
    pub root: Option<PathBuf>,
    pub version: String,
    /// The app's own port (0: closed).
    pub port: u16,
    /// Recordings not sent yet are looked for (and with `closing`, the newest are taken as finished).
    pub scan: bool,
    pub closing: bool,
    /// A program to wait for first (up to 20 s): the app, finishing the recording as it closes.
    pub wait_pid: Option<u32>,
    pub base: String,
    /// What this computer is, asked once a run (PowerShell's CIM, a Mac's System Information); tests may leave it out.
    pub computer_details: bool,
}

impl SenderArgs {
    /// What a sender needs at least: the data folder, settings.json and the developer's server.
    pub fn new(data: impl Into<PathBuf>, settings: impl Into<PathBuf>, base: &str) -> SenderArgs {
        SenderArgs {
            data: data.into(),
            settings: settings.into(),
            root: None,
            version: String::new(),
            port: 0,
            scan: false,
            closing: false,
            wait_pid: None,
            base: base.trim_end_matches('/').to_string(),
            computer_details: true,
        }
    }
}

// what stopped a report, as the old errors carried it
#[derive(Default, Debug)]
struct Fail {
    msg: String,
    cancelled: bool,
    gone: bool,
    status: u16,
    retry_after: f64,
}

impl Fail {
    fn new(m: impl Into<String>) -> Fail {
        Fail { msg: m.into(), ..Fail::default() }
    }
    fn cancel(m: &str) -> Fail {
        Fail { cancelled: true, ..Fail::new(m) }
    }
    fn gone(m: impl Into<String>) -> Fail {
        Fail { gone: true, ..Fail::new(m) }
    }
    fn io(e: io::Error) -> Fail {
        Fail::new(e.to_string())
    }
}

enum Body<'a> {
    Nothing,
    Json(&'a Value),
    Bytes(&'a [u8]),
}

// a request that failed, as Node named it (`e.cause.code`)
fn net_err(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "no answer".into(),
        ureq::Error::HostNotFound => "ENOTFOUND".into(),
        ureq::Error::ConnectionFailed => "ECONNREFUSED".into(),
        ureq::Error::Io(io) => match io.kind() {
            io::ErrorKind::TimedOut => "no answer".into(),
            io::ErrorKind::ConnectionRefused => "ECONNREFUSED".into(),
            io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::UnexpectedEof
            | io::ErrorKind::BrokenPipe => "ECONNRESET".into(),
            _ => io.to_string(),
        },
        other => other.to_string(),
    }
}

fn with<B>(mut rb: ureq::RequestBuilder<B>, h: &[(&str, String)]) -> ureq::RequestBuilder<B> {
    for (k, v) in h {
        rb = rb.header(*k, v.as_str());
    }
    rb
}

fn with_ext(p: &Path, ext: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(ext);
    PathBuf::from(s)
}

// `^\d{4}-\d{2}-\d{2}\.jsonl$`
fn is_day_file(f: &str) -> bool {
    let b = f.as_bytes();
    b.len() == 16
        && b[4] == b'-'
        && b[7] == b'-'
        && &b[10..] == b".jsonl"
        && [0, 1, 2, 3, 5, 6, 8, 9].iter().all(|&i| b[i].is_ascii_digit())
}

// `new Date(t)` takes numbers (a date written as words is not counted)
fn date_num(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::String(_)) => f64::NAN,
        _ => number(v),
    }
}

fn files_of(q: &Item) -> Vec<String> {
    match q.get("parts") {
        Some(p) if truthy(Some(p)) => p.as_array().into_iter().flatten().map(|x| text(x.get("file"))).collect(),
        _ => vec![text(q.get("file"))],
    }
}

fn label(item: &Item) -> String {
    if item.get("kind").and_then(Value::as_str) == Some("recording") {
        let parts = match item.get("parts") {
            Some(Value::Array(a)) => format!(" (joined from {})", a.len()),
            Some(p) if truthy(Some(p)) => " (joined from undefined)".into(),
            _ => String::new(),
        };
        format!("the recording {}{parts}", text(item.get("file")))
    } else {
        format!("the listening from {}", time_string(number(item.get("began"))))
    }
}

// the history of a joined recording: each sentence heard is placed in the joined recording (not in its piece)
fn place_in(item: &Item, hist: &str) -> String {
    let at: Vec<(String, f64)> = item
        .get("parts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|x| x.get("file").and_then(Value::as_str).map(|f| (f.to_string(), number(x.get("at")))))
        .collect();
    let file = item.get("file").cloned().unwrap_or(Value::Null);
    hist.split('\n')
        .map(|line| {
            if !line.contains("\"rec\"") {
                return line.to_string();
            }
            let Ok(Value::Object(mut r)) = serde_json::from_str::<Value>(line) else { return line.to_string() };
            let base = r.get("rec").and_then(Value::as_str).and_then(|rec| at.iter().rev().find(|(f, _)| f == rec)).map(|x| x.1);
            let Some(base) = base else { return line.to_string() };
            if let Some(Value::Number(n)) = r.get("at") {
                let v = js::round((base + n.as_f64().unwrap_or(f64::NAN)) * 100.0) / 100.0;
                r.insert("at".into(), num(v));
            }
            r.insert("rec".into(), file.clone());
            serde_json::to_string(&Value::Object(r)).unwrap_or_else(|_| line.to_string())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn take_lock(f: &Places, max_wait: f64) -> io::Result<bool> {
    let until = now() + max_wait;
    fs::create_dir_all(&f.work)?;
    loop {
        match OpenOptions::new().write(true).create_new(true).open(&f.lock) {
            Ok(mut fh) => {
                let _ = fh.write_all(json!({ "pid": std::process::id(), "at": num(now()) }).to_string().as_bytes());
                return Ok(true);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(_) => return Ok(false),
        }
        // (left by a stopped sender)
        if lock_holder(f).is_none() && fs::remove_file(&f.lock).is_ok() {
            continue;
        }
        if now() > until {
            return Ok(false);
        }
        thread::sleep(Duration::from_secs(2));
    }
}

fn touch_lock(f: &Places) {
    let _ = write_json(&f.lock, &json!({ "pid": std::process::id(), "at": num(now()) }));
}

fn drop_lock(f: &Places) {
    if let Some(l) = read_json(&f.lock) {
        if number(l.get("pid")) == f64::from(std::process::id()) {
            let _ = fs::remove_file(&f.lock);
        }
    }
}

// the lock is given back however the run ends
struct LockHeld(Places);

impl Drop for LockHeld {
    fn drop(&mut self) {
        drop_lock(&self.0);
    }
}

fn gone(pid: u32, ms: f64) {
    let until = now() + ms;
    while sys::alive(pid) && now() < until {
        thread::sleep(Duration::from_millis(300));
    }
}

// a file that is still being finished: wait until its size stays the same (its time then; 0: it is not there)
fn settled(p: &Path) -> f64 {
    let (mut last, mut same) = (u64::MAX, 0);
    let mut i = 0;
    while i < 40 && same < 3 {
        let Ok(m) = fs::metadata(p) else { return 0.0 };
        same = if m.len() == last { same + 1 } else { 0 };
        last = m.len();
        if same < 3 {
            thread::sleep(Duration::from_millis(500));
        }
        i += 1;
    }
    mtime_ms(p).unwrap_or(0.0)
}

/// The sender (the old `createSender`): sends what waits in the queue, one report after another.
pub struct Sender {
    a: SenderArgs,
    f: Places,
    rec_dir: PathBuf,
    log_dir: PathBuf,
    hist_dir: PathBuf,
    details: Option<Value>,
    heard: (f64, bool),
    agent: ureq::Agent,
    ask: ureq::Agent,
}

impl Sender {
    pub fn new(a: SenderArgs) -> Sender {
        let f = places(&a.data);
        Sender {
            rec_dir: a.data.join("recordings"),
            log_dir: a.data.join("logs"),
            hist_dir: a.data.join("history"),
            f,
            details: if a.computer_details { None } else { Some(json!({})) },
            heard: (0.0, false),
            agent: crate::http_agent(Some(Duration::from_secs(120))),
            ask: crate::http_agent(Some(Duration::from_millis(1500))),
            a,
        }
    }

    fn log(&self, m: &str) {
        log_to(&self.log_dir, m);
    }

    fn settings(&self) -> Value {
        read_json(&self.a.settings).filter(|v| truthy(Some(v))).unwrap_or_else(|| json!({}))
    }

    fn enabled(&self) -> bool {
        self.settings().get("sendReports") != Some(&Value::Bool(false))
    }

    fn work_dir(&self, item: &Item) -> PathBuf {
        self.f.work.join(safe(&key_of(item)))
    }

    // the app listening again (it is asked every few seconds; a closed app is not listening)
    fn app_listening(&mut self) -> bool {
        if self.a.port == 0 {
            return false;
        }
        if now() - self.heard.0 < 3000.0 {
            return self.heard.1;
        }
        let mut listening = false;
        if let Ok(mut r) = self.ask.get(&format!("http://127.0.0.1:{}/api/reports", self.a.port)).call() {
            if let Ok(b) = r.body_mut().read_to_vec() {
                listening = serde_json::from_slice::<Value>(&b).is_ok_and(|j| truthy(j.get("listening")));
            }
        }
        self.heard = (now(), listening);
        listening
    }

    fn save_item(&self, item: &Item) -> Result<(), Fail> {
        let p = queue_file(&self.f, &key_of(item));
        if !p.exists() {
            return Err(Fail::cancel("taken off (sending was turned off)"));
        }
        write_json(&p, &Value::Object(item.clone())).map_err(Fail::io)
    }

    fn call(&self, method: &str, p: &str, body: Body<'_>, token: Option<&str>, allow409: bool) -> Result<Value, Fail> {
        let url = format!("{}{p}", self.a.base);
        let mut h: Vec<(&str, String)> = vec![
            ("X-ACA-Key", APP_KEY.into()),
            ("User-Agent", format!("ArabicChurchAssistant/{} ({})", self.a.version, platform())),
        ];
        if let Some(t) = token {
            h.push(("X-Upload-Token", t.into()));
        }
        let json_buf;
        let bytes: Option<&[u8]> = match body {
            Body::Bytes(b) => {
                h.push(("Content-Type", "application/octet-stream".into()));
                Some(b)
            }
            Body::Json(v) => {
                h.push(("Content-Type", "application/json".into()));
                json_buf = serde_json::to_vec(v).unwrap_or_default();
                Some(&json_buf)
            }
            Body::Nothing => None,
        };
        let res = match (method, bytes) {
            ("GET", _) => with(self.agent.get(&url), &h).call(),
            ("PUT", Some(b)) => with(self.agent.put(&url), &h).send(b),
            (_, Some(b)) => with(self.agent.post(&url), &h).send(b),
            (_, None) => with(self.agent.post(&url), &h).send_empty(),
        };
        let mut res = res.map_err(|e| Fail::new(net_err(&e)))?;
        let status = res.status().as_u16();
        let retry_after = res.headers().get("retry-after").and_then(|v| v.to_str().ok()).map(to_number).unwrap_or(0.0);
        let txt = res.body_mut().with_config().limit(64 << 20).read_to_vec().map_err(|e| Fail::new(net_err(&e)))?;
        let j: Value = serde_json::from_slice(&txt).unwrap_or_else(|_| json!({}));
        if (200..300).contains(&status) || (allow409 && status == 409) {
            return Ok(j);
        }
        let detail = j.get("detail").filter(|d| truthy(Some(d))).map(|d| format!(" {}", text(Some(d)))).unwrap_or_default();
        Err(Fail {
            msg: format!("{status}{detail}"),
            status,
            retry_after: if retry_after.is_nan() { 0.0 } else { retry_after },
            ..Fail::default()
        })
    }

    /// Recordings not sent yet. While the app is open, one changed in the last two minutes is being recorded (the app
    /// sends it when it ends); when it is closing, they are all finished.
    pub fn scan(&mut self, closing: bool) -> io::Result<()> {
        let st = read_json(&self.f.state).filter(|v| truthy(Some(v))).unwrap_or_else(|| json!({}));
        if !truthy(st.get("since")) || !self.enabled() {
            return Ok(());
        }
        let since = number(st.get("since"));
        let Ok(rd) = fs::read_dir(&self.rec_dir) else { return Ok(()) };
        let mut names: Vec<String> =
            rd.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| is_rec_name(n)).collect();
        names.sort();
        let info = read_json(&self.f.info).unwrap_or(Value::Null);
        let waiting = queued(&self.f);
        let mut known: HashSet<String> = waiting.iter().map(key_of).collect();
        known.extend(done_list(&self.f).iter().map(|d| text(d.get("key"))));
        for q in &waiting {
            if let Some(Value::Array(ps)) = q.get("parts") {
                known.extend(ps.iter().map(|x| format!("rec:{}", text(x.get("file"))))); // (and what is in a joined one)
            }
        }
        for f in names {
            let (began, key, p) = (began_of(&f), format!("rec:{f}"), self.rec_dir.join(&f));
            if began < since || now() - began > KEEP_TRYING || known.contains(&key) {
                continue;
            }
            let Some(mut mt) = mtime_ms(&p) else { continue };
            if !closing && now() - mt < 120_000.0 {
                continue;
            }
            if closing && now() - mt < 60_000.0 {
                let s = settled(&p);
                if s != 0.0 {
                    mt = s;
                }
            }
            let s = ogg_seconds(&p);
            let seconds = if s != 0.0 { s } else { js::round((mt - began) / 1000.0).max(0.0) };
            let item = json!({ "key": key, "kind": "recording", "file": f, "began": num(began),
                "ended": num(began + js::round(seconds * 1000.0)), "seconds": num(seconds), "added": num(now()), "info": info,
                "found": true });
            write_json(&queue_file(&self.f, &key), &item)?;
        }
        Ok(())
    }

    /// Recordings of one stretch of listening waiting to be sent, one beginning as the one before it ended: one report,
    /// their sound joined into one recording. (3.4.15 and 3.4.16 began a new recording each time the microphone was
    /// opened again, every 15 s while the chosen one was missing, and the server took 40 of them a day.) Only what has
    /// not begun to go.
    pub fn join_pieces(&mut self) {
        if !self.enabled() {
            return;
        }
        let mut waiting: Vec<Item> = queued(&self.f)
            .into_iter()
            .filter(|q| {
                q.get("kind").and_then(Value::as_str) == Some("recording")
                    && !truthy(q.get("upload"))
                    && truthy(q.get("file"))
                    && truthy(q.get("began"))
                    && truthy(q.get("ended"))
            })
            .collect();
        // (a join stopped half way, the PC turned off: what is in a joined one is done)
        let in_joined: HashSet<String> = waiting
            .iter()
            .flat_map(|q| q.get("parts").and_then(Value::as_array).into_iter().flatten().map(|x| text(x.get("file"))))
            .collect();
        for q in waiting.iter().filter(|q| !truthy(q.get("parts")) && in_joined.contains(&text(q.get("file")))) {
            self.mark_done(q, "joined", None);
        }
        waiting.retain(|q| truthy(q.get("parts")) || !in_joined.contains(&text(q.get("file"))));
        let rec_dir = self.rec_dir.clone();
        waiting.retain(|q| files_of(q).iter().all(|f| rec_dir.join(f).exists()));
        waiting.sort_by(|x, y| cmp_num(number(x.get("began")) - number(y.get("began"))));
        let mut groups: Vec<Vec<Item>> = vec![];
        for q in waiting {
            let joins = groups.last().and_then(|g| g.last()).is_some_and(|prev| {
                let (b, pb, pe) = (number(q.get("began")), number(prev.get("began")), number(prev.get("ended")));
                b >= pb && b - pe <= JOIN_GAP
            });
            match groups.last_mut() {
                Some(g) if joins => g.push(q),
                _ => groups.push(vec![q]),
            }
        }
        for grp in groups.iter().filter(|g| g.len() > 1) {
            if let Err(e) = self.join_group(grp) {
                self.log(&format!("Could not join the {} recordings from {} into one: {e}", grp.len(), text(grp[0].get("file"))));
            }
        }
    }

    fn join_group(&mut self, grp: &[Item]) -> Result<(), String> {
        let files: Vec<String> = grp.iter().flat_map(files_of).collect();
        let bufs = files.iter().map(|f| fs::read(self.rec_dir.join(f)).map_err(|e| e.to_string())).collect::<Result<Vec<_>, _>>()?;
        let j = join_ogg(&bufs)?;
        let (first, last) = (&grp[0], &grp[grp.len() - 1]);
        let key = format!("rec:{}+{}", files[0], files.len() - 1);
        let parts: Vec<Value> = files
            .iter()
            .enumerate()
            .map(|(k, file)| json!({ "file": file, "at": num(js::round(j.offsets[k] * 100.0) / 100.0) }))
            .collect();
        let added = grp
            .iter()
            .map(|q| if truthy(q.get("added")) { number(q.get("added")) } else { now() })
            .fold(f64::INFINITY, f64::min);
        let mut item = Map::new();
        item.insert("key".into(), json!(key));
        item.insert("kind".into(), json!("recording"));
        item.insert("file".into(), json!(files[0]));
        item.insert("parts".into(), Value::Array(parts));
        put(&mut item, "began", first.get("began").cloned());
        put(&mut item, "ended", last.get("ended").cloned());
        item.insert("seconds".into(), num(js::round(j.seconds * 10.0) / 10.0));
        item.insert("added".into(), num(added));
        put(&mut item, "info", if truthy(last.get("info")) { last.get("info").cloned() } else { first.get("info").cloned() });
        item.insert("found".into(), json!(grp.iter().any(|q| truthy(q.get("found")))));
        let p = self.work_dir(&item).join("recording.ogg");
        let tmp = with_ext(&p, ".tmp");
        let wrote = (|| -> io::Result<()> {
            if let Some(d) = p.parent() {
                fs::create_dir_all(d)?;
            }
            fs::write(&tmp, &j.buf)?;
            fs::rename(&tmp, &p)?;
            write_json(&queue_file(&self.f, &key), &Value::Object(item.clone())) // (the joined one first: then what it is made of is done)
        })();
        wrote.map_err(|e| e.to_string())?;
        for q in grp {
            self.mark_done(q, "joined", Some(&key));
        }
        self.log(&format!(
            "Joined {} recordings, {} to {}, into one to send ({} min)",
            files.len(),
            files[0],
            files[files.len() - 1],
            js_num(js::round(j.seconds / 60.0))
        ));
        Ok(())
    }

    // a joined recording made again (its work folder was cleared)
    fn rejoin(&self, item: &Item, p: &Path) -> Result<(), Fail> {
        let mut bufs = vec![];
        for x in item.get("parts").and_then(Value::as_array).into_iter().flatten() {
            let f = text(x.get("file"));
            match fs::read(self.rec_dir.join(&f)) {
                Ok(b) => bufs.push(b),
                Err(_) => return Err(Fail::gone(format!("the recording {f} is not there any more"))),
            }
        }
        let j = join_ogg(&bufs).map_err(Fail::new)?;
        if let Some(d) = p.parent() {
            fs::create_dir_all(d).map_err(Fail::io)?;
        }
        let tmp = with_ext(p, ".tmp");
        fs::write(&tmp, &j.buf).map_err(Fail::io)?;
        fs::rename(&tmp, p).map_err(Fail::io)
    }

    fn send(&mut self, item: &mut Item) -> Result<String, Fail> {
        let st = self.call("GET", "/status", Body::Nothing, None, false)?;
        if !truthy(st.get("accepting")) {
            return Ok("not taking".into());
        }
        let how = match st.get("mode").and_then(Value::as_str) {
            Some("stats") => "stats",
            Some("logs") => "logs",
            _ => "sent",
        };
        if how == "stats" && !truthy(item.get("upload")) {
            return self.send_stats(item);
        }
        let files = self.prepare(item, how == "sent")?;
        if !truthy(item.get("upload")) {
            let meta = read_json(&self.work_dir(item).join("meta.json")).filter(|m| truthy(Some(m)));
            let Some(meta) = meta else {
                item.insert("files".into(), Value::Null);
                self.save_item(item)?;
                return Err(Fail::new("the report was not made"));
            };
            let list: Vec<Value> = files
                .iter()
                .map(|f| {
                    let mut m = Map::new();
                    for k in ["name", "size", "sha256"] {
                        put(&mut m, k, f.get(k).cloned());
                    }
                    Value::Object(m)
                })
                .collect();
            let r = self.call("POST", "/reports", Body::Json(&json!({ "meta": meta, "files": list })), None, false)?;
            if !truthy(r.get("accepting")) {
                return Ok("not taking".into());
            }
            let mut up = Map::new();
            put(&mut up, "id", r.get("id").cloned());
            put(&mut up, "token", r.get("token").cloned());
            item.insert("upload".into(), Value::Object(up));
            self.save_item(item)?;
        }
        let up = item.get("upload").cloned().unwrap_or(Value::Null);
        let id = text(up.get("id"));
        let token = up.get("token").filter(|t| truthy(Some(t))).map(|t| text(Some(t)));
        let have = match self.call("GET", &format!("/reports/{id}/files"), Body::Nothing, token.as_deref(), false) {
            Ok(h) => h,
            Err(e) => {
                if e.status == 404 || e.status == 403 {
                    item.insert("upload".into(), Value::Null); // (made again)
                    self.save_item(item)?;
                }
                return Err(e);
            }
        };
        if !truthy(have.get("complete")) {
            let received = have.get("received").and_then(Value::as_object).cloned().unwrap_or_default();
            for f in &files {
                let name = text(f.get("name"));
                let Some(got) = received.get(&name) else { continue }; // (not in the report the server made)
                let mut at = if truthy(Some(got)) { number(Some(got)) } else { 0.0 };
                let size = number(f.get("size"));
                if at >= size {
                    continue;
                }
                let mut fh = File::open(text(f.get("path"))).map_err(Fail::io)?;
                while at < size {
                    if !self.enabled() {
                        return Err(Fail::cancel("turned off"));
                    }
                    let gentle = self.app_listening();
                    let n = (if gentle { GENTLE_PIECE } else { PIECE }).min(size - at);
                    let mut buf = vec![0u8; n as usize];
                    fh.seek(SeekFrom::Start(at as u64)).map_err(Fail::io)?;
                    if fill(&mut fh, &mut buf).map_err(Fail::io)? != buf.len() {
                        return Err(Fail::gone("the recording changed"));
                    }
                    let t0 = now();
                    let path = format!("/reports/{id}/files/{name}?offset={}", js_num(at));
                    let r = match self.call("PUT", &path, Body::Bytes(&buf), token.as_deref(), true) {
                        Ok(r) => r,
                        Err(e) => {
                            if e.status == 422 {
                                item.insert("files".into(), Value::Null); // (all of it again)
                                item.insert("upload".into(), Value::Null);
                                self.save_item(item)?;
                            }
                            return Err(e);
                        }
                    };
                    at = number(r.get("received"));
                    if gentle {
                        sleep_ms((n / GENTLE_RATE) * 1000.0 - (now() - t0));
                    }
                }
            }
        }
        self.call("POST", &format!("/reports/{id}/done"), Body::Json(&json!({})), token.as_deref(), false)?;
        Ok(how.into()) // (a choice made while it was half sent: the server kept what it takes)
    }

    // he takes statistics only: what the session was (how long, how much was heard and shown, the computer, the app's
    // use that day), counted here from the history; no recording, log or history goes, nor the words of a sentence
    fn send_stats(&mut self, item: &Item) -> Result<String, Fail> {
        let mut hist = String::new();
        for d in days_of(number(item.get("began")), number(item.get("ended"))) {
            hist += &read_text(&self.hist_dir.join(format!("{d}.jsonl")));
        }
        let mut meta = self.describe(item, &hist);
        if let Some(Value::Object(s)) = meta.get_mut("summary") {
            s.shift_remove("first");
        }
        let r = self.call("POST", "/reports", Body::Json(&json!({ "meta": meta, "files": [] })), None, false)?;
        if !truthy(r.get("accepting")) {
            return Ok("not taking".into());
        }
        if !truthy(r.get("complete")) {
            let token = r.get("token").filter(|t| truthy(Some(t))).map(|t| text(Some(t)));
            self.call("POST", &format!("/reports/{}/done", text(r.get("id"))), Body::Json(&json!({})), token.as_deref(), false)?;
        }
        Ok("stats".into())
    }

    // the files, made once (so that what is sent after a break is the same): the recording itself, and the log and
    // history of the recording's days as they are now (keys taken out)
    // (with_sound false: he takes no recordings now, so the recording is not read)
    fn prepare(&mut self, item: &mut Item, with_sound: bool) -> Result<Vec<Value>, Fail> {
        let sound = with_sound && item.get("kind").and_then(Value::as_str) == Some("recording");
        let is_rec = |f: &Value| f.get("name").and_then(Value::as_str) == Some("recording.ogg");
        if let Some(Value::Array(files)) = item.get("files") {
            let there = files.iter().all(|f| f.get("path").and_then(Value::as_str).is_some_and(|p| Path::new(p).exists()));
            if there && (!sound || truthy(item.get("upload")) || files.iter().any(is_rec)) {
                return Ok(if sound { files.clone() } else { files.iter().filter(|f| !is_rec(f)).cloned().collect() });
            }
        }
        let dir = self.work_dir(item);
        fs::create_dir_all(&dir).map_err(Fail::io)?;
        let mut files = vec![];
        if sound {
            let joined = truthy(item.get("parts"));
            let p = if joined { dir.join("recording.ogg") } else { self.rec_dir.join(text(item.get("file"))) };
            if joined && !p.exists() {
                self.rejoin(item, &p)?;
            }
            if settled(&p) == 0.0 {
                return Err(Fail::gone("the recording is not there any more"));
            }
            let size = fs::metadata(&p).map_err(Fail::io)?.len();
            let sha = hash_file(&p).map_err(Fail::io)?;
            files.push(json!({ "name": "recording.ogg", "path": p.to_string_lossy(), "size": size, "sha256": sha }));
        }
        let s = self.settings();
        let keys = self
            .a
            .root
            .as_ref()
            .and_then(|r| read_json(&r.join("bible-keys.json")))
            .filter(|v| truthy(Some(v)))
            .unwrap_or_else(|| json!({}));
        let secrets: Vec<String> = SECRET_KEYS
            .iter()
            .flat_map(|k| [s.get(*k), keys.get(*k)])
            .filter_map(|v| v.and_then(Value::as_str))
            .filter(|v| js::len16(v) >= 8)
            .map(str::to_string)
            .collect();
        let scrub = |t: &str| secrets.iter().fold(t.to_string(), |x, v| x.replace(v.as_str(), "[key]"));
        let (mut log_text, mut hist) = (String::new(), String::new());
        for d in days_of(number(item.get("began")), number(item.get("ended"))) {
            log_text += &format!("==== {d} ====\n");
            log_text += &read_text(&self.log_dir.join(format!("{d}.log")));
            hist += &read_text(&self.hist_dir.join(format!("{d}.jsonl")));
        }
        if truthy(item.get("parts")) {
            hist = place_in(item, &hist);
        }
        for (name, t) in [("log.txt.gz", scrub(&log_text)), ("history.jsonl.gz", scrub(&hist))] {
            let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(9));
            gz.write_all(t.as_bytes()).map_err(Fail::io)?;
            let buf = gz.finish().map_err(Fail::io)?;
            let p = dir.join(name);
            fs::write(&p, &buf).map_err(Fail::io)?;
            files.push(json!({ "name": name, "path": p.to_string_lossy(), "size": buf.len(), "sha256": hex(&Sha256::digest(&buf)) }));
        }
        let meta = self.describe(item, &hist);
        write_json(&dir.join("meta.json"), &Value::Object(meta)).map_err(Fail::io)?;
        item.insert("files".into(), Value::Array(files.clone()));
        self.save_item(item)?;
        Ok(files)
    }

    fn describe(&mut self, item: &Item, hist: &str) -> Item {
        let rows: Vec<Item> = hist
            .split('\n')
            .filter_map(|line| match serde_json::from_str::<Value>(line) {
                Ok(Value::Object(r)) if truthy(r.get("t")) => Some(r),
                _ => None, // (cut off)
            })
            .collect();
        let (began, ended) = (number(item.get("began")), number(item.get("ended")));
        let is = |r: &Item, t: &str| r.get("type").and_then(Value::as_str) == Some(t);
        let str_of = |r: &Item, k: &str| js::string_of(r.get(k).unwrap_or(&Value::Null));
        let span: Vec<&Item> = rows
            .iter()
            .filter(|r| {
                let t = number(r.get("t"));
                t >= began - 5000.0 && t <= ended + 5000.0
            })
            .collect();
        let n = |t: &str| span.iter().filter(|r| is(r, t)).count();
        let heard: Vec<&Item> = span.iter().copied().filter(|r| is(r, "heard")).collect();
        let words: usize = heard.iter().map(|r| js::words(&str_of(r, "text")).len()).sum();
        let shown_auto = span.iter().filter(|r| is(r, "shown") && str_of(r, "why").starts_with("auto")).count();
        let first = heard.first().map(|r| js::slice16(&str_of(r, "text"), 140).to_string()).unwrap_or_default();
        let summary = json!({ "heard": heard.len(), "words": words, "shown": n("shown"), "shownAuto": shown_auto,
            "cards": n("card"), "hymns": n("hymn"), "videos": n("video"), "songs": n("song"), "images": n("image"),
            "messages": n("message"), "first": first });
        // how the app was used: on how many days since when, and that day
        let mut hist_days: Vec<String> = fs::read_dir(&self.hist_dir)
            .map(|rd| rd.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|f| is_day_file(f)).collect())
            .unwrap_or_default();
        hist_days.sort();
        let day = ymd(began);
        let that: Vec<&Item> = rows.iter().filter(|r| ymd(date_num(r.get("t"))) == day).collect();
        let t_of = |r: &Item| r.get("t").cloned().unwrap_or(Value::Null);
        let mut listening: Vec<Value> = vec![];
        let mut since: Option<Value> = None;
        for r in &that {
            if is(r, "listen-on") && since.is_none() {
                since = Some(t_of(r));
            } else if is(r, "listen-off") {
                if let Some(s) = since.take() {
                    listening.push(json!([s, t_of(r)]));
                }
            }
        }
        if let Some(s) = since {
            listening.push(json!([s, null]));
        }
        let recordings: Vec<Value> = that
            .iter()
            .filter(|r| is(r, "record-off") && truthy(r.get("seconds")))
            .map(|r| json!([num(js::round(number(r.get("t")) - number(r.get("seconds")) * 1000.0)), t_of(r)]))
            .collect();
        let pairs = if recordings.is_empty() { &listening } else { &recordings };
        let secs = pairs.iter().fold(0.0, |x, p| {
            let end = p.get(1).filter(|v| truthy(Some(v))).map_or(ended, |v| number(Some(v)));
            x + (end - number(p.get(0))) / 1000.0
        });
        // all the app's use on this PC, from every day's history: hours recorded (or listened, with recording off),
        // recordings, times opened (only those lines are read: a year of history is read in about a second)
        let (mut rec_secs, mut listen_secs, mut recs, mut starts) = (0.0, 0.0, 0u64, 0u64);
        let parsed = |line: &str| serde_json::from_str::<Value>(line).ok().filter(|v| !v.is_null());
        for f in &hist_days[hist_days.len().saturating_sub(400)..] {
            let mut on: Option<f64> = None;
            for line in read_text(&self.hist_dir.join(f)).split('\n') {
                if line.contains("\"type\":\"record-off\"") {
                    if let Some(v) = parsed(line) {
                        rec_secs += or0(v.get("seconds"));
                        recs += 1;
                    }
                } else if line.contains("\"type\":\"start\"") {
                    starts += 1;
                } else if line.contains("\"type\":\"listen-on\"") {
                    if on.is_none() {
                        on = parsed(line).and_then(|v| v.get("t").filter(|t| truthy(Some(t))).map(|t| number(Some(t))));
                    }
                } else if line.contains("\"type\":\"listen-off\"") {
                    if let (Some(o), Some(v)) = (on, on.and_then(|_| parsed(line))) {
                        listen_secs += (number(v.get("t")) - o) / 1000.0;
                        on = None;
                    }
                }
            }
        }
        let hours = js::round(((if recs > 0 { rec_secs } else { listen_secs }) / 3600.0) * 10.0) / 10.0;
        let all = json!({ "hours": num(hours), "recordings": recs, "appStarts": starts, "days": hist_days.len() });
        let info = match item.get("info") {
            Some(v) if truthy(Some(v)) => v.clone(),
            _ => read_json(&self.f.info).filter(|v| truthy(Some(v))).unwrap_or_else(|| json!({})),
        };
        let st = read_json(&self.f.state).filter(|v| truthy(Some(v))).unwrap_or_else(|| json!({}));
        if self.details.is_none() {
            self.details = Some(computer_details());
        }
        let o = sys::os_facts();
        let mut report = Map::new();
        for k in ["kind", "file", "began", "ended", "seconds"] {
            put(&mut report, k, item.get(k).cloned());
        }
        report.insert("afterClosing".into(), json!(truthy(item.get("found"))));
        put(&mut report, "parts", item.get("parts").cloned());
        let mut app = match info.get("app") {
            Some(Value::Object(m)) => m.clone(),
            _ => Map::new(),
        };
        app.insert("version".into(), json!(self.a.version));
        put(&mut app, "install", st.get("install").cloned());
        let lan: Vec<Value> = o.lan.iter().map(|(n, a)| json!({ "name": n, "address": a })).collect();
        let offset = if local(began).is_some() { num(sys::offset_min(began as i64) as f64) } else { Value::Null };
        let computer = json!({ "name": o.name, "os": format!("{} {}", o.type_, o.release), "osVersion": o.version,
            "arch": arch(), "cpu": js::trim(&o.cpu), "cores": cores(), "ramGB": fixed1(o.total / 1_073_741_824.0),
            "freeRamGB": fixed1(o.free / 1_073_741_824.0), "uptimeH": fixed1(o.uptime / 3600.0), "timeZone": o.tz,
            "utcOffsetMin": offset, "locale": o.locale, "lan": lan, "details": self.details.clone() });
        let mut usage = Map::new();
        usage.insert("firstDay".into(), json!(hist_days.first().map(|d| js::slice16(d, 10).to_string()).unwrap_or_default()));
        usage.insert("daysUsed".into(), json!(hist_days.len()));
        usage.insert("appStarts".into(), Value::Array(that.iter().filter(|r| is(r, "start")).map(|r| t_of(r)).collect()));
        usage.insert("listening".into(), Value::Array(listening));
        usage.insert("recordings".into(), Value::Array(recordings));
        usage.insert("listeningMin".into(), num(js::round(secs / 60.0)));
        usage.insert("all".into(), all);
        put(&mut usage, "paid", info.get("paid").cloned());
        let pick = |k: &str| if truthy(info.get(k)) { info[k].clone() } else { json!({}) };
        let mut meta = Map::new();
        meta.insert("report".into(), Value::Object(report));
        meta.insert("app".into(), Value::Object(app));
        meta.insert("computer".into(), computer);
        meta.insert("speech".into(), pick("speech"));
        meta.insert("usage".into(), Value::Object(usage));
        meta.insert("summary".into(), summary);
        meta.insert("settings".into(), pick("settings"));
        meta
    }

    // off the queue, and remembered (so that it is not sent again)
    fn mark_done(&self, item: &Item, how: &str, into: Option<&str>) {
        let mut d = done_list(&self.f);
        let mut e = Map::new();
        put(&mut e, "key", item.get("key").cloned());
        put(&mut e, "file", item.get("file").cloned());
        e.insert("how".into(), json!(how));
        e.insert("at".into(), num(now()));
        if truthy(item.get("upload")) {
            put(&mut e, "id", item.get("upload").and_then(|u| u.get("id")).cloned());
        }
        put(&mut e, "into", into.map(|i| json!(i)));
        d.push(Value::Object(e));
        let keep = d.split_off(d.len().saturating_sub(DONE_KEEP));
        let _ = write_json(&self.f.done, &Value::Array(keep));
        let _ = fs::remove_file(queue_file(&self.f, &key_of(item)));
        rm_rf(&self.work_dir(item));
    }

    fn finish(&self, item: &Item, how: &str) {
        self.mark_done(item, how, None);
        let bytes: f64 = item
            .get("files")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|f| how != "logs" || f.get("name").and_then(Value::as_str) != Some("recording.ogg"))
            .map(|f| number(f.get("size")))
            .sum();
        let (l, mb) = (label(item), to_fixed1(bytes / 1_048_576.0));
        self.log(&match how {
            "sent" => format!("Sent {l} to the developer, with its log and history ({mb} MB)"),
            "logs" => format!(
                "Sent the log and history of {l} to the developer, without the recording (he takes no recordings now; {mb} MB)"
            ),
            "stats" => format!(
                "Sent the statistics of {l} to the developer (he takes statistics only now: no recording, log or history)"
            ),
            "not taking" => format!("The developer is not taking reports now: {l} was not sent"),
            _ => format!("{l} was not sent: {how}"),
        });
    }

    fn one(&mut self, item: &mut Item) {
        touch_lock(&self.f);
        let how = match self.send(item) {
            Ok(h) => h,
            Err(e) => {
                if e.cancelled {
                    return;
                }
                if e.status == 429 {
                    // the server has taken all it takes in a day from this place: nothing more is tried until it says
                    // (an hour without its word); no report is counted as failed
                    let wait = if e.retry_after > 0.0 { (e.retry_after * 1000.0).max(300_000.0).min(12.0 * 3_600_000.0) } else { FULL_WAIT };
                    let _ = write_json(&self.f.full, &json!({ "until": num(now() + wait), "why": js::slice16(&e.msg, 200) }));
                    self.log(&format!(
                        "The developer's server takes no more reports from here for now ({}); sending waits until {}",
                        e.msg,
                        time_string(now() + wait)
                    ));
                    return;
                }
                let tries = or0(item.get("tries")) + 1.0;
                item.insert("tries".into(), num(tries));
                let error = js::slice16(&e.msg, 200).to_string();
                item.insert("error".into(), json!(error));
                if e.gone {
                    e.msg
                } else if now() - or0(item.get("added")) > KEEP_TRYING {
                    format!("not sent in two weeks ({error})")
                } else {
                    let soon = tries <= RETRY.len() as f64;
                    let wait = if soon { RETRY[(tries.max(1.0) - 1.0) as usize] } else { 30.0 * 60_000.0 };
                    item.insert("next".into(), num(now() + wait));
                    if self.save_item(item).is_err() {
                        return;
                    }
                    self.log(&format!(
                        "Could not send {} to the developer yet ({error}); trying again {}",
                        label(item),
                        if soon { "soon" } else { "later" }
                    ));
                    return;
                }
            }
        };
        self.finish(item, &how);
    }

    /// Everything waiting, oldest first, until none is left (more can come meanwhile); a try that failed is waited for
    /// when it is due within five minutes, else it is left for the next sender. Err: why it stopped.
    pub fn run_all(&mut self) -> Result<(), String> {
        let t0 = now();
        if !take_lock(&self.f, 60.0 * 60_000.0).map_err(|e| e.to_string())? {
            return Ok(());
        }
        let _held = LockHeld(self.f.clone());
        if let Some(pid) = self.a.wait_pid.filter(|p| *p != 0) {
            gone(pid, 20_000.0); // closing: the app finishes the recording first
        }
        if self.a.scan {
            self.scan(self.a.closing).map_err(|e| e.to_string())?;
        }
        self.join_pieces();
        loop {
            if !self.enabled() || full_until(&self.f) != 0.0 {
                break;
            }
            let all = queued(&self.f);
            let t = now();
            let mut due: Vec<Item> = all.iter().filter(|q| or0(q.get("next")) <= t).cloned().collect();
            due.sort_by(|x, y| cmp_num(or0(x.get("added")) - or0(y.get("added"))));
            if !due.is_empty() {
                for mut item in due {
                    if full_until(&self.f) != 0.0 {
                        break;
                    }
                    self.one(&mut item);
                }
                continue;
            }
            let soon = all.iter().map(|q| or0(q.get("next"))).fold(f64::INFINITY, f64::min);
            if all.is_empty() || soon - now() > 5.0 * 60_000.0 || now() - t0 > 2.0 * 3_600_000.0 {
                break;
            }
            sleep_ms((soon - now() + 100.0).max(1000.0));
        }
        Ok(())
    }
}

// `--wait-pid 12` -> waitPid: "12"; `--scan` -> scan: true
fn parse_args(argv: &[String]) -> Map<String, Value> {
    let mut a = Map::new();
    let mut i = 0;
    while i < argv.len() {
        if let Some(k) = argv[i].strip_prefix("--") {
            let mut key = String::new();
            let mut chars = k.chars().peekable();
            while let Some(c) = chars.next() {
                if let (true, Some(&n)) = (c == '-', chars.peek()) {
                    if n.is_ascii_alphanumeric() || n == '_' {
                        key.push(n.to_ascii_uppercase());
                        chars.next();
                        continue;
                    }
                }
                key.push(c);
            }
            match argv.get(i + 1) {
                Some(v) if !v.starts_with("--") => {
                    a.insert(key, json!(v));
                    i += 1;
                }
                _ => {
                    a.insert(key, json!(true));
                }
            }
        }
        i += 1;
    }
    a
}

/// The sender on its own: the program's `main` calls this, first thing (before any window, port, lock or update is
/// looked at), when its arguments have `--send-reports`, and exits with what it answers:
///
/// ```text
/// <the program> --send-reports <data folder> --root <app folder> --settings <settings.json> --version <x.y.z>
///   --port <the app's port> --base <the developer's server> [--scan] [--closing] [--wait-pid <pid>]
/// ```
///
/// (all of `std::env::args()` may be given: what does not start with `--` is passed over). It sends what waits, then
/// answers 0; 2 when the data folder or settings.json is not given. It never runs more than three hours.
pub fn run_sender(args: &[String]) -> i32 {
    let a = parse_args(args);
    let s = |k: &str| match a.get(k) {
        Some(Value::String(v)) => Some(v.clone()),
        _ => None,
    };
    let (Some(data), Some(settings)) = (s("sendReports").or_else(|| s("data")), s("settings")) else { return 2 };
    // (never more than three hours)
    let _ = thread::Builder::new().name("reports-limit".into()).spawn(|| {
        thread::sleep(Duration::from_secs(3 * 3600));
        std::process::exit(0);
    });
    let base = s("base").unwrap_or_else(default_base);
    let mut sa = SenderArgs::new(data, settings, &base);
    sa.root = s("root").map(PathBuf::from);
    sa.version = s("version").unwrap_or_default();
    sa.port = s("port").map(|p| to_number(&p)).filter(|p| *p > 0.0 && *p <= 65535.0).map_or(0, |p| p as u16);
    sa.scan = truthy(a.get("scan"));
    sa.closing = truthy(a.get("closing"));
    sa.wait_pid = s("waitPid").map(|p| to_number(&p)).filter(|p| p.fract() == 0.0 && *p > 0.0 && *p <= f64::from(u32::MAX)).map(|p| p as u32);
    let logs = sa.data.join("logs");
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Sender::new(sa).run_all()));
    let why = match ran {
        Ok(Ok(())) => None,
        Ok(Err(e)) => Some(e),
        Err(p) => Some(p.downcast_ref::<&str>().map(|x| x.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_default()),
    };
    if let Some(e) = why {
        log_to(&logs, &format!("Sending to the developer stopped: {e}"));
    }
    0
}

//! The phone remote from any network (tunnel.js; the user, 5 Dec 2026: "use try cloudflare to set up a temporary tunnel
//! so the user can connect even if they are not on the same network"; the QR code in Settings → Phone remote opens it).
//!
//! A Cloudflare quick tunnel (trycloudflare.com: no account, a new address each time it starts) leads to a small server of
//! its own on this PC, on 127.0.0.1 only, which answers the remote's page and its two calls and nothing else, and only for
//! the long random code in the link (made afresh each time; the PIN is not taken there: four digits are guessed too easily
//! from the internet). The app's own server is never reached through it: cloudflared's requests come from 127.0.0.1,
//! which that server takes for this PC. That small server is the app server's tunnel port (`Server::tunnel_port()`,
//! answered by `Server::handle_tunnel`, which asks [`Tunnel::is_token`]); its port is given here as [`TunnelOptions::port`].
//!
//! The same tunnel opens a page that only adds pictures (24 Dec 2026, the user: the Images tab's QR code "should open using
//! the cloudflared temporary tunnel … not the full remote. So this should not include a pin"): one cloudflared (40 MB of
//! memory) for the two. Each has its own switch and its own code, and neither code opens the other: with "From any network"
//! off, the pictures' link leads to nothing of the remote or the viewer. And (26 Dec 2026) a third, in the same way: the page
//! that makes a phone the microphone.
//!
//! It opens by itself some seconds after the start and stays open (26 Dec 2026, the user: "Cloudflared should be downloaded and
//! used right away. Maybe even package it"): the links are there when they are asked for (`keep`). What it is open for is
//! still switched on by whoever asks for it.
//!
//! cloudflared: the one that comes with the app (engine\cloudflared; in a Mac's app beside the program), else one downloaded
//! once from Cloudflare's releases on GitHub into data\tools (on Windows its signature must be Cloudflare's, on a Mac too:
//! codesign), else the one installed on this PC (Program Files, Homebrew, the PATH). It ends with this program, however that
//! ends (`ends_with_us`).
use crate::updater::{CmdOut, RunFn};
use crate::{http_agent, js, lock};
use aca_host::{Host, Module, Request, Response};
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

/// Cloudflare's releases on GitHub: cloudflared is downloaded from here (the newest).
pub const RELEASES: &str = "https://github.com/cloudflare/cloudflared/releases/latest/download/";
/// The zone of the temporary addresses.
pub const ZONE: &str = "trycloudflare.com";
/// Why there is no address though Cloudflare gave one: it does not lead to this computer (a network that lets cloudflared's own
/// connection, port 7844, not through; or trouble at Cloudflare).
pub const NOT_LED: &str = "Cloudflare gave an address, but does not connect it to this computer";
/// Why there is no address: nobody could open the one Cloudflare gave, for half an hour.
pub const NOT_MADE: &str = "Cloudflare gave an address, but did not make it known";
/// What is said while Cloudflare takes its time.
pub const SLOW: &str = "Cloudflare is slow to open new links right now. It can take some minutes. The code comes by itself.";
/// cloudflared's file name on this system.
pub const EXE: &str = if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" };

/// The port of the tunnel's own server on 127.0.0.1 (the server's `tunnel_port()`), asked each time the tunnel opens.
pub type PortFn = Arc<dyn Fn() -> Option<u16> + Send + Sync>;
/// Told of each change, `{ state, message }` (the old `onChange`; the server's `tunnel_changed`). It must not call
/// `start`, `stop` or `renew` (it is called in their turn); `status` is fine.
pub type ChangeFn = Arc<dyn Fn(&Value) + Send + Sync>;

/// Whether an address (its name) can be reached by now; `None`: that cannot be asked from here.
pub type NamesFn = Arc<dyn Fn(&str) -> Option<bool> + Send + Sync>;
/// Whether Cloudflare can be reached at all (is there internet?).
pub type ReachFn = Arc<dyn Fn() -> bool + Send + Sync>;

/// The old code's waits, and two more.
#[derive(Clone, Debug, PartialEq)]
pub struct TunnelWaits {
    /// for Cloudflare's address once cloudflared runs (45 s)
    pub address: Duration,
    /// after that, for the address to be known, while it is said that it is not (30 minutes: Cloudflare took 4 to 18 s in
    /// December 2026, and on some days 2 to 22 minutes; another address would begin that wait again): no address then
    pub known: Duration,
    /// how long after it was given it is said that Cloudflare takes its time (20 s)
    pub slow: Duration,
    /// the wait when nothing of it can be asked from here (20 s): it counts as open then all the same
    pub unasked: Duration,
    /// once it is known, for Cloudflare to lead from it to this computer (5 minutes; once 45 s measured): no address then
    pub answers: Duration,
    /// before a tunnel that dropped is opened again (3 s)
    pub restart: Duration,
    /// after the app starts, before the tunnel is opened (1 s; and until the speech model is loaded, 30 s more at most)
    pub auto_start: Duration,
    /// kept open: how often it is looked whether there is internet again (20 s), and how long after Cloudflare gave no address
    /// it is asked again (1 minute, then twice as long each time, half an hour at most)
    pub look: Duration,
    pub refused: Duration,
}

impl Default for TunnelWaits {
    fn default() -> Self {
        TunnelWaits { address: Duration::from_secs(45), known: Duration::from_secs(30 * 60), slow: Duration::from_secs(20), unasked: Duration::from_secs(20), answers: Duration::from_secs(5 * 60), restart: Duration::from_secs(3), auto_start: Duration::from_secs(1), look: Duration::from_secs(20), refused: Duration::from_secs(60) }
    }
}

/// What the old `createTunnel(o)` took besides the data folder and the log (those come from the `Host`), and every
/// outside thing, which tests replace.
#[derive(Clone)]
pub struct TunnelOptions {
    /// The tunnel's own server (`None`, or `None` from it: the tunnel cannot open).
    pub port: Option<PortFn>,
    /// `None`: the change is sent to every console as the event `tunnel` (`Host::broadcast`); the app passes the
    /// server's `tunnel_changed`, which also moves the QR code on the screen to the new address.
    pub on_change: Option<ChangeFn>,
    /// Where cloudflared is downloaded from ([`RELEASES`]; the file's name is added).
    pub releases: String,
    /// When an address is known (asked of the servers that hold [`ZONE`]'s names; `None`: not asked, for a stand-in's).
    pub names: Option<NamesFn>,
    /// Whether the address leads to this computer (its page asked for there; `None`: not asked, for a stand-in's).
    pub answers: Option<NamesFn>,
    /// Where it is kept (`None`: `tools` in the data folder).
    pub tools: Option<PathBuf>,
    /// One installed on this PC is used (Program Files, Homebrew, the PATH); `false`: only its own copy (tests).
    pub system: bool,
    /// The program run as cloudflared (`None`: found as above, or downloaded). Tests: the stand-in.
    pub program: Option<PathBuf>,
    /// Runs PowerShell, codesign and tar to check and unpack a download (`None`: [`run_hidden`]).
    pub run: Option<RunFn>,
    pub waits: TunnelWaits,
    /// It opens by itself after the start, and stays open; `false`: only when it is asked for, or was on.
    pub at_start: bool,
    /// (`None`: a connection to Cloudflare is tried, and nothing asked.)
    pub reach: Option<ReachFn>,
}

impl Default for TunnelOptions {
    fn default() -> Self {
        TunnelOptions {
            port: None,
            on_change: None,
            releases: RELEASES.into(),
            names: Some(Arc::new(crate::names::asker(crate::names::PUBLIC, ZONE))),
            answers: Some(Arc::new(crate::names::answers(crate::names::PUBLIC, ZONE, crate::names::found_here))),
            tools: None,
            system: true,
            program: None,
            run: None,
            waits: TunnelWaits::default(),
            at_start: false,
            reach: None,
        }
    }
}

// one cloudflared started
struct Proc {
    n: u64,
    born: Instant,
    child: Mutex<Child>,
    // its two pipes still open
    pipes: Mutex<u8>,
    closed: Condvar,
    // how often its connection to Cloudflare was in the log
    told: AtomicU32,
}

struct St {
    state: &'static str,
    message: String,
    base: Option<String>,
    // the remote's code, the pictures', the microphone's
    token: Option<String>,
    pictures_token: Option<String>,
    mic_token: Option<String>,
    proc: Option<Arc<Proc>>,
    // what the cloudflared starting now wrote (the last 4000 letters)
    seen: String,
    // a cloudflared that stopped before giving its address: its number and why (for the start waiting on it)
    early: Option<(u64, String)>,
    // the start under way (the old `job`), how many there were, and the last one a stop broke off
    job: Option<u64>,
    jobs: u64,
    aborted: u64,
    // open for the remote ("From any network"), for the pictures, for the microphone, and kept open in any case
    wanted: bool,
    pictures: bool,
    mic: bool,
    kept: bool,
    // the app closes (or closed): not opened by itself
    closed: bool,
    restarts: u32,
    // those that dropped soon, one after another
    short: u32,
    // stop() calls: a start that sees this change was stopped meanwhile
    stops: u64,
    procs: u64,
}

// done once the state is unlocked, in order
enum Fx {
    Change(Value),
    Log(String),
    Kill(Arc<Proc>),
    Restart(Duration),
}

enum Fail {
    // stop() was called meanwhile: the state is left as stop() set it
    Stopped,
    Msg(String),
}

fn io_fail(e: std::io::Error) -> Fail {
    Fail::Msg(e.to_string())
}

struct Inner {
    host: Arc<dyn Host>,
    o: TunnelOptions,
    tools: PathBuf,
    // held while the state changes and its effects are done, so that they are told in the order they happened
    order: Mutex<()>,
    st: Mutex<St>,
    changed: Condvar,
}

/// The phone remote from any network: the old `createTunnel` (start, stop, renew, status, installed, isToken).
/// `Module`: `GET /api/tunnel` and `POST /api/tunnel` (on this PC only); its `start` opens the tunnel a second after the app
/// starts when `remoteTunnel` is on, its `stop` closes it.
#[derive(Clone)]
pub struct Tunnel(Arc<Inner>);

fn set(st: &mut St, fx: &mut Vec<Fx>, state: &'static str, message: &str) {
    st.state = state;
    st.message = message.to_string();
    fx.push(Fx::Change(json!({ "state": state, "message": message })));
}

fn close_in(st: &mut St, fx: &mut Vec<Fx>) {
    if let Some(p) = st.proc.take() {
        fx.push(Fx::Kill(p));
    }
    st.base = None;
    st.token = None;
    st.pictures_token = None;
    st.mic_token = None;
}
// anybody has it open
fn needed(st: &St) -> bool {
    st.wanted || st.pictures || st.mic || st.kept
}

// the state as one of them sees it: off while it is open for the others only
fn seen(st: &St, wanted: bool, page: &str, code: &Option<String>) -> Value {
    if !wanted {
        return json!({ "state": "off", "message": "", "url": null });
    }
    let url = match (&st.base, code) {
        (Some(b), Some(t)) if st.state == "on" => Value::String(format!("{b}{page}{t}")),
        _ => Value::Null,
    };
    json!({ "state": st.state, "message": st.message, "url": url })
}
fn status_of(st: &St) -> Value {
    seen(st, st.wanted, "/remote#t=", &st.token)
}
fn pictures_of(st: &St) -> Value {
    seen(st, st.pictures, "/add#", &st.pictures_token)
}
fn mic_of(st: &St) -> Value {
    seen(st, st.mic, "/mic#", &st.mic_token)
}
fn same_code(t: &str, code: &Option<String>) -> bool {
    let Some(tok) = code else { return false };
    t.len() == tok.len() && t.bytes().zip(tok.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0
}

fn is_current(st: &St, p: &Proc) -> bool {
    st.proc.as_ref().is_some_and(|q| q.n == p.n)
}

/// `https://<name>.trycloudflare.com`, the first in what cloudflared wrote (`/https:\/\/[a-z0-9-]+\.trycloudflare\.com/`).
/// Not api.trycloudflare.com: cloudflared names that one when it could not ask for a tunnel (no internet: `failed to
/// request quick Tunnel: Post "https://api.trycloudflare.com/tunnel": ...`), and the old code took it for the address.
fn address_in(s: &str) -> Option<String> {
    const HOST: &str = ".trycloudflare.com";
    for (i, _) in s.match_indices("https://") {
        let rest = &s[i + 8..];
        let n = rest.bytes().take_while(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-').count();
        if n > 0 && rest[n..].starts_with(HOST) && &rest[..n] != "api" {
            return Some(s[i..i + 8 + n + HOST.len()].to_string());
        }
    }
    None
}

// how cloudflared got on with its connection to Cloudflare, of a line it wrote. (Nothing else of what it writes: folders' names
// hold the Windows user's name.)
fn of_connection(line: &str) -> Option<String> {
    let l = line.trim_end();
    let (level, said) = [" INF ", " WRN ", " ERR "].iter().find_map(|k| Some((*k, l.split_once(*k)?.1)))?;
    let of = |k: &str| said.split_once(k).map_or("?", |(_, r)| r.split(' ').next().unwrap_or("?"));
    if said.starts_with("Registered tunnel connection") {
        return Some(format!("Tunnel: connected to Cloudflare ({}, {})", of(" location="), of(" protocol=")));
    }
    (said.contains("connIndex=") && (level != " INF " || said.contains("fallback"))).then(|| format!("Tunnel: {}", said.chars().take(180).collect::<String>()))
}

// `/\bO="?Cloudflare, Inc\.?"?/` on the signer's name
fn cloudflare_subject(s: &str) -> bool {
    s.match_indices("O=").any(|(i, _)| {
        let edge = s[..i].chars().last().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
        let rest = &s[i + 2..];
        edge && rest.strip_prefix('"').unwrap_or(rest).starts_with("Cloudflare, Inc")
    })
}

// `crypto.randomBytes(N).toString('base64url')`: 24 of them are 32 letters of A-Z a-z 0-9 - _, 12 are 16 (ring's random
// numbers, through rustls)
#[allow(deprecated)] // (ring's provider has no post-quantum key exchange; only its random numbers are used here)
fn random_code<const N: usize>() -> Result<String, Fail> {
    let mut b = [0u8; N];
    rustls::crypto::ring::default_provider()
        .secure_random
        .fill(&mut b)
        .map_err(|_| Fail::Msg("no random numbers on this computer".into()))?;
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut s = String::with_capacity(32);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (c.get(1).copied().unwrap_or(0) as u32) << 8 | c.get(2).copied().unwrap_or(0) as u32;
        for i in 0..=c.len() {
            s.push(A[(n >> (18 - 6 * i)) as usize & 63] as char);
        }
    }
    Ok(s)
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

fn is_local(req: &Request) -> bool {
    !req.outside && matches!(req.remote.as_str(), "::1" | "127.0.0.1" | "::ffff:127.0.0.1")
}

// `windowsHide: true`: no console window opens for it
fn hide(c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    let _ = c;
}

/// A program that ends with this one, also when this one is ended from outside (the Task Manager, a crash: until 26 Dec 2026
/// cloudflared went on by itself then, with its door to this computer). Windows: a job that ends with its last handle, which
/// this program holds. A Mac has none: a shell waits beside it for the pipe from this program to break, and stops it.
fn beside_us(bin: &Path) -> Command {
    #[cfg(unix)]
    {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", r#"exec 3<&0; (read x <&3 || kill -9 $$) >/dev/null 2>&1 & exec "$0" "$@" </dev/null 3<&-"#]).arg(bin).stdin(Stdio::piped());
        c
    }
    #[cfg(not(unix))]
    {
        let mut c = Command::new(bin);
        c.stdin(Stdio::null());
        c
    }
}
#[cfg(windows)]
fn ends_with_us(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::*;
    static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    // SAFETY: plain calls of Windows', with a structure that lives through the call; the job's handle is kept until the end
    unsafe {
        let job = *JOB.get_or_init(|| {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut l: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            l.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const l).cast(), size_of_val(&l) as u32);
            job as usize
        });
        AssignProcessToJobObject(job as _, child.as_raw_handle() as _);
    }
}
#[cfg(not(windows))]
fn ends_with_us(_: &Child) {}
// it was stopped, or ended by itself: nobody waits for it any more
fn let_go(child: &mut Child) {
    if let Some(mut i) = child.stdin.take() {
        let _ = i.write_all(b"\n");
    }
}

// a connection to where the addresses come from, and nothing asked (each one given counts: Cloudflare gives only so many)
fn cloudflare_reached() -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    let there = format!("api.{ZONE}:443").to_socket_addrs();
    there.is_ok_and(|mut a| a.any(|a| TcpStream::connect_timeout(&a, Duration::from_secs(3)).is_ok()))
}

fn set_exec(p: &Path) -> Result<(), Fail> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(p, fs::Permissions::from_mode(0o755)).map_err(io_fail)?;
    }
    #[cfg(not(unix))]
    let _ = p;
    Ok(())
}

/// A program's answer, with no window, given up (and the program stopped) after `ms`: the old `run` (execFile with
/// `windowsHide` and a timeout). Code 1 when it could not run or was stopped.
pub fn run_hidden(cmd: &str, args: &[String], ms: u64) -> CmdOut {
    let mut c = Command::new(cmd);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    hide(&mut c);
    let mut child = match c.spawn() {
        Ok(ch) => ch,
        Err(e) => return CmdOut { code: 1, out: String::new(), err: e.to_string() },
    };
    fn pipe(r: Option<impl Read + Send + 'static>) -> thread::JoinHandle<String> {
        thread::spawn(move || {
            let mut b = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut b);
            }
            String::from_utf8_lossy(&b).into_owned()
        })
    }
    let (out, err) = (pipe(child.stdout.take()), pipe(child.stderr.take()));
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
    let code = match status {
        Some(s) => s.code().unwrap_or(1),
        None => 1,
    };
    CmdOut { code, out: out.join().unwrap_or_default(), err: err.join().unwrap_or_default() }
}

impl Tunnel {
    pub fn new(host: Arc<dyn Host>, o: TunnelOptions) -> Tunnel {
        let tools = o.tools.clone().unwrap_or_else(|| host.data().join("tools"));
        let st = St {
            state: "off",
            message: String::new(),
            base: None,
            token: None,
            pictures_token: None,
            mic_token: None,
            proc: None,
            seen: String::new(),
            early: None,
            job: None,
            jobs: 0,
            aborted: 0,
            wanted: false,
            pictures: false,
            mic: false,
            kept: false,
            closed: false,
            restarts: 0,
            short: 0,
            stops: 0,
            procs: 0,
        };
        Tunnel(Arc::new(Inner { host, o, tools, order: Mutex::new(()), st: Mutex::new(st), changed: Condvar::new() }))
    }

    /// `{ state, message, url }`: `state` is off, starting, on or error; `url` is the remote's address with its code
    /// (`https://….trycloudflare.com/remote#t=…`) while it is on, else null.
    pub fn status(&self) -> Value {
        status_of(&lock(&self.0.st))
    }
    /// The same of the pictures' link: `url` is the page that adds pictures, with its own code
    /// (`https://….trycloudflare.com/add#…`).
    pub fn pictures(&self) -> Value {
        pictures_of(&lock(&self.0.st))
    }

    /// And of the page that makes a phone the microphone (`https://….trycloudflare.com/mic#…`).
    pub fn mic(&self) -> Value {
        mic_of(&lock(&self.0.st))
    }

    /// `isToken(code)`: the code in the link (the tunnel's server asks it for each call of the remote).
    pub fn is_token(&self, t: &str) -> bool {
        let st = lock(&self.0.st);
        st.wanted && same_code(t, &st.token)
    }
    /// The code in the pictures' link.
    pub fn is_pictures_code(&self, t: &str) -> bool {
        let st = lock(&self.0.st);
        st.pictures && same_code(t, &st.pictures_token)
    }
    /// The code in the microphone's link.
    pub fn is_mic_code(&self, t: &str) -> bool {
        let st = lock(&self.0.st);
        st.mic && same_code(t, &st.mic_token)
    }

    /// The cloudflared that comes with the app: in its engine folder; in a Mac's app beside the program.
    fn packed(&self) -> Option<PathBuf> {
        let mac = std::env::current_exe().ok().filter(|_| cfg!(target_os = "macos")).and_then(|e| Some(e.parent()?.join(EXE)));
        [Some(self.0.host.root().join("engine").join("cloudflared").join(EXE)), mac].into_iter().flatten().find(|f| f.is_file())
    }
    /// cloudflared on this PC: the one that comes with the app, its own copy in data\tools, else one installed (Program Files,
    /// Homebrew, the PATH).
    pub fn installed(&self) -> Option<PathBuf> {
        if let Some(p) = self.0.o.program.clone().or_else(|| self.packed()) {
            return Some(p);
        }
        let mut c = vec![self.0.tools.join(EXE)];
        if !self.0.o.system {
            return c.pop().filter(|f| f.is_file()); // (tests: only its own copy)
        }
        if cfg!(windows) {
            let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
            let pfs = [env("ProgramFiles(x86)"), env("ProgramFiles"), Some("C:\\Program Files (x86)".into()), Some("C:\\Program Files".into())];
            c.extend(pfs.into_iter().flatten().map(|pf| pf.join("cloudflared").join(EXE)));
        } else {
            c.extend(["/opt/homebrew/bin/cloudflared", "/usr/local/bin/cloudflared", "/usr/bin/cloudflared"].map(PathBuf::from));
        }
        if let Some(path) = std::env::var_os("PATH") {
            c.extend(std::env::split_paths(&path).filter(|d| d.has_root()).map(|d| d.join(EXE)));
        }
        c.into_iter().find(|f| f.is_file())
    }

    /// Opens the tunnel (or waits for the start under way) and answers `status()`: on with its address, or the error.
    /// Blocks until then: until the address works, which can take minutes.
    pub fn start(&self) -> Value {
        self.want(|st| &mut st.wanted);
        self.status()
    }
    /// The same for the pictures' link; answers `pictures()`.
    pub fn open_pictures(&self) -> Value {
        self.want(|st| &mut st.pictures);
        self.pictures()
    }
    /// And for the microphone's; answers `mic()`.
    pub fn open_mic(&self) -> Value {
        self.want(|st| &mut st.mic);
        self.mic()
    }
    fn want(&self, whose: fn(&mut St) -> &mut bool) {
        self.section(|st, fx| {
            let on = st.state == "on" && st.proc.is_some();
            // (open for the other already: this one's address is there from now on)
            if !std::mem::replace(whose(st), true) && on {
                fx.push(Fx::Change(json!({ "state": "on", "message": "" })));
            }
        });
        self.open();
    }
    // opened, or the start under way waited for
    fn open(&self) {
        let mut st = lock(&self.0.st);
        while let Some(id) = st.job {
            while st.job == Some(id) {
                st = self.0.changed.wait(st).unwrap_or_else(|e| e.into_inner());
            }
            // stopped while it was starting, and asked for again since (as "New link" does then): a start of its own.
            // (The old code waited for that start for ever.)
            if !(st.aborted == id && needed(&st)) {
                return;
            }
        }
        if !needed(&st) || (st.state == "on" && st.proc.is_some()) {
            return;
        }
        st.jobs += 1;
        let (id, stops) = (st.jobs, st.stops);
        st.job = Some(id);
        drop(st);
        let r = self.begin(stops);
        self.section(|st, fx| {
            match r {
                // (stopped meanwhile: left as stop() set it)
                Err(_) if st.stops != stops => st.aborted = id,
                Err(Fail::Stopped) => st.aborted = id,
                Err(Fail::Msg(m)) => {
                    close_in(st, fx);
                    fx.push(Fx::Log(format!("Tunnel: {m}")));
                    set(st, fx, "error", &m);
                }
                Ok(()) => {}
            }
            st.job = None;
        });
    }

    /// Closes the tunnel: cloudflared stopped, the link's code forgotten. Answers `status()`. (Open for something else too, or
    /// kept open: it stays, with a new code for the remote when that is turned on again.)
    pub fn stop(&self) -> Value {
        self.section(|st, fx| {
            st.wanted = false;
            if needed(st) {
                st.token = random_code::<24>().ok();
                fx.push(Fx::Change(json!({ "state": "off", "message": "" })));
            } else {
                Self::shut(st, fx);
            }
            status_of(st)
        })
    }
    fn shut(st: &mut St, fx: &mut Vec<Fx>) {
        st.stops += 1;
        close_in(st, fx);
        set(st, fx, "off", "");
    }

    /// "New link": the old one stops working, and there is another at once. What opens the remote is the code in its link, so that
    /// is what is new while the address works: another address can take Cloudflare minutes, and a phone may be speaking over this
    /// one. An address that does not lead here any more: a new one (the pictures' and the microphone's links get it with it).
    /// (30 Dec 2026, the user: "when I press new link, it doesn't create a new link": with the microphone's link opened before, the
    /// address stayed whether it worked or not.)
    pub fn renew(&self) -> Value {
        let base = {
            let st = lock(&self.0.st);
            st.base.clone().filter(|_| st.state == "on" && st.proc.is_some())
        };
        // (asked three times: cloudflared may be connecting again just then)
        let works = base.as_ref().zip(self.0.o.answers.as_ref()).is_some_and(|(b, leads)| {
            (0..3).any(|i| {
                thread::sleep(Duration::from_millis(if i > 0 { 700 } else { 0 }));
                leads(b.trim_start_matches("https://")) != Some(false)
            })
        });
        self.section(|st, fx| {
            if works && st.base == base && st.state == "on" {
                (st.wanted, st.token) = (true, random_code::<24>().ok());
                fx.push(Fx::Log("Tunnel: a new link for the remote, at the same address".into()));
                fx.push(Fx::Change(json!({ "state": "on", "message": "" })));
                return;
            }
            st.wanted = false;
            Self::shut(st, fx);
        });
        self.start()
    }
    /// The app closes: for all of them.
    pub fn close(&self) {
        self.section(|st, _| (st.pictures, st.mic, st.kept, st.closed) = (false, false, false, true));
        self.stop();
    }

    /// Kept open until the app closes. Without internet it is looked for quietly, and opened once it is back; when Cloudflare
    /// gives no address, it is asked again less and less often.
    fn keep(&self) {
        let w = &self.0.o.waits;
        let mut refused = 0;
        loop {
            let st = lock(&self.0.st);
            if st.closed {
                return;
            }
            let (closed, up) = (st.state == "off" || st.state == "error", st.state == "on");
            drop(st);
            let mut wait = w.look;
            if up {
                refused = 0;
            } else if closed && self.0.o.reach.as_ref().map_or_else(cloudflare_reached, |r| r()) {
                self.open();
                if lock(&self.0.st).state == "error" {
                    wait = (w.refused * 2u32.pow(refused)).min(w.refused * 30);
                    refused = (refused + 1).min(5);
                }
            }
            let st = lock(&self.0.st);
            drop(self.0.changed.wait_timeout_while(st, wait, |st| !st.closed));
        }
    }

    fn log(&self, text: &str) {
        self.0.host.log_line("app", text);
    }

    fn run(&self, cmd: &str, args: &[&str]) -> CmdOut {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        match &self.0.o.run {
            Some(run) => run(cmd, &args, 60000),
            None => run_hidden(cmd, &args, 60000),
        }
    }

    // changes the state, then tells what changed (in that order, the state unlocked)
    fn section<R>(&self, f: impl FnOnce(&mut St, &mut Vec<Fx>) -> R) -> R {
        let _order = lock(&self.0.order);
        let mut fx = Vec::new();
        let r = {
            let mut st = lock(&self.0.st);
            let r = f(&mut st, &mut fx);
            self.0.changed.notify_all();
            r
        };
        for e in fx {
            match e {
                Fx::Change(v) => match &self.0.o.on_change {
                    Some(tell) => tell(&v),
                    None => self.0.host.broadcast("tunnel", &v),
                },
                Fx::Log(t) => self.log(&t),
                Fx::Kill(p) => {
                    let mut c = lock(&p.child);
                    let _ = c.kill();
                    let_go(&mut c);
                }
                Fx::Restart(wait) => {
                    let t = self.clone();
                    thread::spawn(move || {
                        thread::sleep(wait);
                        t.open();
                    });
                }
            }
        }
        r
    }

    // the file's signature is Cloudflare's
    fn signed(&self, file: &Path) -> Result<(), Fail> {
        let f = file.to_string_lossy().into_owned();
        if cfg!(windows) {
            let q = f.replace('\'', "''");
            let script = format!(
                "$s = Get-AuthenticodeSignature -LiteralPath '{q}'; Write-Output ([string]$s.Status + '|' + $s.SignerCertificate.Subject)"
            );
            let r = self.run("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", &script]);
            let out = js::trim(&r.out);
            let mut parts = out.split('|');
            let (st, subject) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            if st != "Valid" {
                let st = if st.is_empty() { "no signature" } else { st };
                return Err(Fail::Msg(format!("the file downloaded is not signed as it should be ({})", js::trim(st))));
            }
            if !cloudflare_subject(subject) {
                return Err(Fail::Msg("the file downloaded is signed by someone other than Cloudflare".into()));
            }
            return Ok(());
        }
        if cfg!(target_os = "macos") {
            let v = self.run("codesign", &["--verify", "--strict", &f]);
            let d = self.run("codesign", &["-dv", "--verbose=2", &f]);
            if v.code != 0 || !format!("{}{}", d.err, d.out).contains("Authority=Developer ID Application: Cloudflare") {
                return Err(Fail::Msg("its signature is not Cloudflare's".into()));
            }
        }
        Ok(())
    }

    fn download(&self, stops: u64) -> Result<PathBuf, Fail> {
        let tools = &self.0.tools;
        fs::create_dir_all(tools).map_err(io_fail)?;
        let arch = if std::env::consts::ARCH == "aarch64" { "arm64" } else { "amd64" };
        let name = if cfg!(windows) {
            "cloudflared-windows-amd64.exe".to_string()
        } else if cfg!(target_os = "macos") {
            format!("cloudflared-darwin-{arch}.tgz")
        } else {
            format!("cloudflared-linux-{arch}")
        };
        let part = tools.join(format!("{name}.part"));
        self.section(|st, fx| {
            if st.stops != stops {
                return Err(Fail::Stopped);
            }
            set(st, fx, "starting", "Getting cloudflared from Cloudflare (once, about 40 MB)…");
            fx.push(Fx::Log(format!("Tunnel: downloading {name}")));
            Ok(())
        })?;
        // (the old fetch had no time limit: half an hour keeps a download that hangs from holding the start for ever)
        let res = http_agent(Some(Duration::from_secs(30 * 60)))
            .get(&format!("{}{name}", self.0.o.releases))
            .call()
            .map_err(|_| Fail::Msg("fetch failed".into()))?;
        let status = res.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(Fail::Msg(format!("the download failed (HTTP {status})")));
        }
        let r = self.put_in(res.into_body().into_reader(), &part, &name);
        let _ = fs::remove_file(&part);
        r
    }

    fn put_in(&self, mut body: impl Read, part: &Path, name: &str) -> Result<PathBuf, Fail> {
        let tools = &self.0.tools;
        {
            let mut f = fs::File::create(part).map_err(io_fail)?;
            std::io::copy(&mut body, &mut f).map_err(io_fail)?;
            f.flush().map_err(io_fail)?;
        }
        let out = tools.join(EXE);
        if name.ends_with(".tgz") {
            let (p, t) = (part.to_string_lossy().into_owned(), tools.to_string_lossy().into_owned());
            if self.run("tar", &["-xzf", &p, "-C", &t, "cloudflared"]).code != 0 {
                return Err(Fail::Msg("it could not be unpacked".into()));
            }
            set_exec(&out)?;
            if let Err(e) = self.signed(&out) {
                let _ = fs::remove_file(&out);
                return Err(e);
            }
        } else {
            if !cfg!(windows) {
                set_exec(part)?;
            }
            self.signed(part)?;
            fs::rename(part, &out).map_err(io_fail)?;
        }
        self.log("Tunnel: cloudflared is in data\\tools");
        Ok(out)
    }

    fn begin(&self, stops: u64) -> Result<(), Fail> {
        let bin = match self.installed() {
            Some(b) => b,
            None => self.download(stops)?,
        };
        let port = self.0.o.port.as_ref().and_then(|p| p()).ok_or_else(|| Fail::Msg("the tunnel's own port is not open".into()))?;
        let (token, pictures_token, mic_token) = (random_code::<24>()?, random_code::<12>()?, random_code::<12>()?);
        let empty = self.0.tools.join("cloudflared-quick.yml"); // (not the config of a tunnel set up on this PC for something else)
        fs::create_dir_all(&self.0.tools).map_err(io_fail)?;
        fs::write(&empty, "").map_err(io_fail)?;
        let (own, packed) = (bin == self.0.tools.join(EXE), self.packed().is_some_and(|p| p == bin));
        if packed {
            let _ = fs::remove_file(self.0.tools.join(EXE)); // (one downloaded before it came with the app: 50 MB)
        }
        self.section(|st, fx| {
            if st.stops != stops {
                return Err(Fail::Stopped);
            }
            (st.token, st.pictures_token, st.mic_token) = (Some(token), Some(pictures_token), Some(mic_token));
            set(st, fx, "starting", "Opening a temporary address on trycloudflare.com…");
            // (no folder names in the log: they hold the Windows user's name)
            let which = if packed { "it comes with the app" } else if own { "its copy in data\\tools" } else { "the one installed on this PC" };
            fx.push(Fx::Log(format!("Tunnel: starting cloudflared ({which})")));
            Ok(())
        })?;
        let mut cmd = beside_us(&bin);
        cmd.args(["tunnel", "--no-autoupdate", "--config"])
            .arg(&empty)
            .arg("--url")
            .arg(format!("http://127.0.0.1:{port}"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide(&mut cmd);
        // (its folder is not said: it holds the Windows user's name)
        let mut child = cmd.spawn().map_err(|e| Fail::Msg(format!("cloudflared could not be started ({e})")))?;
        ends_with_us(&child);
        let (out, err) = (child.stdout.take(), child.stderr.take());
        let mut spare = None;
        let proc = self.section(|st, _| {
            if st.stops != stops {
                spare = Some(child);
                return None;
            }
            st.procs += 1;
            let p = Arc::new(Proc { n: st.procs, born: Instant::now(), child: Mutex::new(child), pipes: Mutex::new(2), closed: Condvar::new(), told: AtomicU32::new(0) });
            st.proc = Some(p.clone());
            st.base = None;
            st.seen.clear();
            st.early = None;
            Some(p)
        });
        let Some(proc) = proc else {
            if let Some(mut c) = spare {
                let _ = c.kill();
                let_go(&mut c);
                let _ = c.wait();
            }
            return Err(Fail::Stopped);
        };
        let (t1, p1, t2, p2, t3, p3) = (self.clone(), proc.clone(), self.clone(), proc.clone(), self.clone(), proc.clone());
        thread::spawn(move || t1.read_pipe(&p1, out));
        thread::spawn(move || t2.read_pipe(&p2, err));
        thread::spawn(move || t3.watch(&p3));
        // its address, or why there is none
        let wait = self.0.o.waits.address;
        let deadline = Instant::now() + wait;
        let mut st: MutexGuard<'_, St> = lock(&self.0.st);
        loop {
            if !is_current(&st, &proc) {
                return match st.early.take() {
                    Some((n, m)) if n == proc.n => Err(Fail::Msg(m)),
                    _ => Err(Fail::Stopped),
                };
            }
            if let Some(base) = st.base.clone() {
                drop(st);
                return self.known(&proc, &base, stops);
            }
            let now = Instant::now();
            if now >= deadline {
                let secs = wait.as_millis() as f64 / 1000.0;
                return Err(Fail::Msg(format!("Cloudflare did not give an address in {secs} s (is there internet?)")));
            }
            st = match self.0.changed.wait_timeout(st, deadline - now) {
                Ok((g, _)) => g,
                Err(e) => e.into_inner().0,
            };
        }
    }

    // Cloudflare gives the address before anyone can reach it: 4 to 18 s before in the week of 24 Dec 2026, and on some days minutes. A
    // phone that asks for it too early is told there is no such name, and it and its network remember that for a minute: a QR code
    // scanned at once led nowhere. (30 Dec 2026, the user: "when I scanned it, it just showed This site can't be reached": the
    // address was not there for more than three minutes, and the code was shown after one all the same. It is Cloudflare's own
    // trouble that month, github.com/cloudflare/cloudflared/issues/1835: 2 to 22 minutes at busy hours.)
    // So the tunnel is open once the address is there (names.rs says who is asked, and why no other) and leads to this computer (26
    // Dec 2026: once 45 s later still; until then whoever opens it gets Cloudflare's error), however long that takes: another
    // address would begin the wait again. That it takes long is said, and written down.
    fn known(&self, proc: &Proc, base: &str, stops: u64) -> Result<(), Fail> {
        let same = |st: &St| st.stops == stops && is_current(st, proc);
        let (o, w, name, given) = (&self.0.o, &self.0.o.waits, base.trim_start_matches("https://"), Instant::now());
        // (a stand-in's is not asked)
        let ask = |of: &Option<NamesFn>| of.as_ref().map_or(Some(true), |a| a(name));
        // since when it is known; when it was said last that it does not work, and whether it ever was; when it is told next that it
        // takes long
        let (mut there, mut silent, mut no, mut tell) = (None::<Instant>, given, false, w.slow);
        loop {
            let named = if there.is_some() { Some(true) } else { ask(&o.names) };
            if named == Some(true) {
                there = there.or_else(|| Some(Instant::now()));
            }
            // (its page is asked for once the name is there, or where that cannot be asked)
            match if named == Some(false) { named } else { ask(&o.answers) } {
                Some(true) => break,
                Some(false) if there.is_some_and(|t| t.elapsed() >= w.answers) => return Err(Fail::Msg(NOT_LED.into())),
                Some(false) if given.elapsed() >= w.known => return Err(Fail::Msg(NOT_MADE.into())),
                Some(false) => (silent, no) = (Instant::now(), true),
                // (nobody can say: open all the same after a while. Not where it was said that it is not there: then the internet
                // went meanwhile)
                None if (there.is_some() || !no) && silent.elapsed() >= w.unasked => break,
                None => {}
            }
            if given.elapsed() >= tell {
                tell *= 2;
                self.section(|st, fx| {
                    if same(st) {
                        fx.push(Fx::Log(format!("Tunnel: the address does not work yet, {:.0} s after Cloudflare gave it", given.elapsed().as_secs_f64())));
                        if st.message != SLOW {
                            set(st, fx, "starting", SLOW);
                        }
                    }
                });
            }
            // (stopped or dropped meanwhile: at once)
            let st = lock(&self.0.st);
            let r = self.0.changed.wait_timeout_while(st, Duration::from_millis(if given.elapsed().as_secs() < 60 { 400 } else { 2000 }), |st| same(st));
            if r.is_ok_and(|(st, _)| !same(&st)) {
                return Err(Fail::Stopped);
            }
        }
        self.section(|st, fx| {
            if !same(st) {
                return Err(Fail::Stopped);
            }
            if o.names.is_some() || o.answers.is_some() {
                fx.push(Fx::Log(format!("Tunnel: the address works, {:.0} s after Cloudflare gave it", given.elapsed().as_secs_f64())));
            }
            set(st, fx, "on", "");
            Ok(())
        })
    }

    // what cloudflared writes (stdout and stderr): its address, once, and how it got on with its connection to Cloudflare
    fn read_pipe(&self, p: &Proc, pipe: Option<impl Read>) {
        if let Some(mut r) = pipe {
            let (mut buf, mut line) = ([0u8; 4096], String::new());
            while let Ok(n) = r.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let d = String::from_utf8_lossy(&buf[..n]);
                line.push_str(&d);
                while let Some(i) = line.find('\n') {
                    let l: String = line.drain(..=i).collect();
                    // (a line that goes bad for hours does not fill the log)
                    if let Some(l) = of_connection(&l).filter(|_| p.told.fetch_add(1, Relaxed) < 12) {
                        self.log(&l);
                    }
                }
                self.section(|st, fx| {
                    if !is_current(st, p) || st.base.is_some() {
                        return;
                    }
                    st.seen.push_str(&d);
                    st.seen = js::tail16(&st.seen, 4000).to_string();
                    if let Some(base) = address_in(&st.seen) {
                        st.base = Some(base.clone());
                        st.restarts = 0;
                        fx.push(Fx::Log(format!("Tunnel: {base}")));
                    }
                });
            }
        }
        let mut open = lock(&p.pipes);
        *open = open.saturating_sub(1);
        p.closed.notify_all();
    }

    // its end: before its address, the start waiting on it says why; after, the tunnel dropped and opens again
    fn watch(&self, p: &Proc) {
        let status = loop {
            // (the lock let go before the wait: stop() takes it to end the program)
            let r = lock(&p.child).try_wait();
            match r {
                Ok(Some(s)) => break Some(s),
                Ok(None) => thread::sleep(Duration::from_millis(100)),
                Err(_) => break None,
            }
        };
        let_go(&mut lock(&p.child));
        // (what it wrote last is read before its end is looked at)
        {
            let open = lock(&p.pipes);
            let _ = p.closed.wait_timeout_while(open, Duration::from_secs(2), |n| *n > 0);
        }
        #[cfg(windows)]
        let code = status.and_then(|s| s.code()).map(|c| (c as u32).to_string());
        #[cfg(not(windows))]
        let code = status.and_then(|s| s.code()).map(|c| c.to_string());
        let code = code.unwrap_or_else(|| "null".into());
        self.section(|st, fx| {
            if !is_current(st, p) {
                return; // (stopped here)
            }
            st.proc = None;
            if st.base.is_none() {
                let line = st.seen.split('\n').filter(|l| l.to_ascii_lowercase().contains("err")).last().unwrap_or("");
                st.early = Some((p.n, js::trim(&format!("cloudflared stopped ({code}): {line}")).to_string()));
                return;
            }
            fx.push(Fx::Log(format!("Tunnel: cloudflared stopped ({code})")));
            close_in(st, fx);
            let again = needed(st) && {
                st.restarts += 1;
                st.restarts <= 3
            };
            if again {
                // (one after another that drops at once: longer each time, before Cloudflare gives no more)
                st.short = if p.born.elapsed() < Duration::from_secs(60) { (st.short + 1).min(9) } else { 1 };
                set(st, fx, "starting", "The tunnel dropped: opening a new address…");
                fx.push(Fx::Restart(self.0.o.waits.restart * 2u32.pow(st.short - 1)));
            } else {
                set(st, fx, "error", "The tunnel stopped. Turn it on again.");
            }
        });
    }
}

impl Module for Tunnel {
    fn name(&self) -> &'static str {
        "tunnel"
    }

    /// `GET /api/tunnel`: `status()`; `POST /api/tunnel` `{ action: start | stop | renew }`: start and stop also turn
    /// `remoteTunnel` on or off (it opens with the app then); answers `status()`, after 3 s at most. On this PC only.
    fn handle(&self, req: &Request) -> Option<Response> {
        if req.path != "/api/tunnel" {
            return None;
        }
        match req.method.as_str() {
            "GET" => Some(if is_local(req) { Response::ok(&self.status()) } else { Response::error(403, "Only on this PC.") }),
            "POST" => {
                if !is_local(req) {
                    return Some(Response::error(403, "Only on this PC."));
                }
                let a = js::string_of(req.json().get("action").unwrap_or(&Value::Null));
                if a == "start" || a == "stop" {
                    self.0.host.change_settings(json!({ "remoteTunnel": a == "start" }));
                }
                // (an address can take minutes: what there is after some seconds is the answer, and each change is told)
                let soon = |f: fn(&Tunnel) -> Value| {
                    let (t, (tx, rx)) = (self.clone(), std::sync::mpsc::channel());
                    thread::spawn(move || tx.send(f(&t)));
                    rx.recv_timeout(Duration::from_secs(3)).unwrap_or_else(|_| self.status())
                };
                let st = match a.as_str() {
                    "start" => soon(Tunnel::start),
                    "stop" => Tunnel::stop(self),
                    "renew" => soon(Tunnel::renew),
                    _ => self.status(),
                };
                Some(Response::ok(&st))
            }
            _ => None,
        }
    }

    /// Opened a second after the app starts and kept open (`at_start`), and for the phone remote when that was on from any network.
    fn start(&self) {
        let (keep, remote) = (self.0.o.at_start, truthy(&self.0.host.setting("remoteTunnel")));
        if !keep && !remote {
            return;
        }
        let stops = self.section(|st, _| {
            st.closed = false;
            st.stops
        });
        let t = self.clone();
        thread::spawn(move || {
            thread::sleep(t.0.o.waits.auto_start);
            // (not beside the speech model being loaded: a slow computer's start is slow enough)
            let loading = || matches!(t.0.host.speech().status()["state"].as_str(), Some("starting" | "loading"));
            let until = Instant::now() + Duration::from_secs(30);
            while keep && Instant::now() < until && loading() && !lock(&t.0.st).closed {
                thread::sleep(Duration::from_millis(300));
            }
            // (turned off, or the app closing, in those seconds: it stays closed)
            let (stopped, closed) = {
                let mut st = lock(&t.0.st);
                st.kept = keep && !st.closed;
                (st.stops != stops, st.closed)
            };
            if !stopped && !closed && truthy(&t.0.host.setting("remoteTunnel")) {
                Tunnel::start(&t);
            }
            if keep {
                t.keep();
            }
        });
    }

    fn stop(&self) {
        self.close();
    }
}

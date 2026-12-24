//! The video view's proof (21 Dec 2026): an iced 0.14 daemon with a stand-in console window and a display window made
//! as aca-shell's program makes it, the view put in the display, measured, dropped and made again. Run it only under
//! the hidden-desktop helper (target/rel/hidden.exe): nothing on the real screens; the view is muted, and only
//! 127.0.0.1 is reachable from it.
//!
//!   video --out <folder> [--port 5320] [--display http://127.0.0.1:<port>] [--cycles 2] [--hold <s>]
//!         [--no-autoplay] [--focus-view] [--fake-missing]
//!
//! Without --display it serves a stand-in page on 127.0.0.1:<port> that reports back to it (its size, frames, the
//! visibility, a silent media element started without a gesture); with --display it loads the real display page of
//! a running headless program (a video put up on it first) and reads the page and the program's events. Everything
//! measured goes into <out>/result.json.
#[cfg(not(windows))]
fn main() {
    eprintln!("video: this proof runs on Windows (hidden.exe); see NOTES.md for a Mac");
}

#[cfg(windows)]
fn main() {
    std::process::exit(proof::main());
}

#[cfg(windows)]
mod proof {
    use aca_video::{Held, VideoEvent, VideoOptions};
    use iced::widget::{container, text};
    use iced::window::{self, Id};
    use iced::{Color, Element, Length, Size, Task};
    use serde_json::{Map, Value, json};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    use windows_sys::Win32::System::ProcessStatus::*;
    use windows_sys::Win32::System::Threading::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetActiveWindow, SetFocus};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    type Shared<T> = Arc<Mutex<T>>;
    fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn epoch_ms() -> f64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
    }
    fn ms(d: Duration) -> f64 {
        (d.as_secs_f64() * 10000.0).round() / 10.0
    }

    #[derive(Clone, Debug)]
    struct Args {
        out: PathBuf,
        port: u16,
        display: Option<String>,
        cycles: u32,
        hold: f64,
        autoplay: bool,
        focus_view: bool,
        fake_missing: bool,
        stress: u32,
    }

    // ------------------------------------------------------------------ the stand-in page and its server
    const PAGE: &str = r#"<!doctype html><html><head><meta charset="utf-8"><title>stand-in</title><style>
html, body { margin: 0; height: 100%; overflow: hidden; background: #123; }
#video { position: absolute; inset: 0; background: #000; }
#box { position: absolute; left: 8%; top: 12%; width: 34%; height: 34%; background: #c33; }
#n { position: absolute; right: 4vw; bottom: 4vh; color: #fff; font: 9vh sans-serif; }
#s { position: absolute; left: 8%; bottom: 8vh; color: #9cf; font: 4vh sans-serif; }
</style></head><body><div id="video"><div id="box"></div><div id="s"></div><div id="n">0</div></div><script>
const rep = (kind, o) => fetch('/report', { method: 'POST', headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify(Object.assign({ kind, at: Date.now() }, o || {})) }).catch(() => {});
const sizes = () => ({ w: innerWidth, h: innerHeight, dpr: devicePixelRatio, vis: document.visibilityState, focus: document.hasFocus() });
rep('hello', Object.assign({ desktop: !!window.vfDesktop, ua: navigator.userAgent }, sizes()));
document.getElementById('s').textContent = innerWidth + ' x ' + innerHeight + ' @' + devicePixelRatio;
let n = 0, first = 0;
const tick = () => { n++; if (!first) { first = Date.now(); setTimeout(() => rep('frames', Object.assign({ frames: n, ms: Date.now() - first, firstFrameAt: first }, sizes())), 1000); }
  document.getElementById('n').textContent = n; requestAnimationFrame(tick); };
requestAnimationFrame(tick);
addEventListener('resize', () => { document.getElementById('s').textContent = innerWidth + ' x ' + innerHeight + ' @' + devicePixelRatio; rep('resize', sizes()); });
document.addEventListener('visibilitychange', () => rep('visibility', sizes()));
// a media element started without a gesture: not muted (muted autoplay is always allowed), volume 0, every sample 0,
// and the view itself muted: silent three ways
function silence(secs) {
  const rate = 8000, n = rate * secs, b = new ArrayBuffer(44 + n * 2), d = new DataView(b), s = (o, t) => [...t].forEach((c, i) => d.setUint8(o + i, c.charCodeAt(0)));
  s(0, 'RIFF'); d.setUint32(4, 36 + n * 2, true); s(8, 'WAVEfmt '); d.setUint32(16, 16, true); d.setUint16(20, 1, true); d.setUint16(22, 1, true);
  d.setUint32(24, rate, true); d.setUint32(28, rate * 2, true); d.setUint16(32, 2, true); d.setUint16(34, 16, true); s(36, 'data'); d.setUint32(40, n * 2, true);
  return new Blob([b], { type: 'audio/wav' });
}
const a = new Audio(URL.createObjectURL(silence(1)));
a.volume = 0; a.muted = false; a.loop = true;
a.play().then(() => rep('media', { ok: true, muted: a.muted, volume: a.volume, paused: a.paused }),
              e => rep('media', { ok: false, error: e.name + ': ' + e.message, muted: a.muted }));
</script></body></html>"#;

    fn serve(port: u16, reports: Shared<Vec<Value>>, t0: Instant) -> std::io::Result<()> {
        let l = TcpListener::bind(("127.0.0.1", port))?;
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let r = reports.clone();
                std::thread::spawn(move || {
                    let _ = answer(s, r, t0);
                });
            }
        });
        Ok(())
    }
    fn answer(mut s: TcpStream, reports: Shared<Vec<Value>>, t0: Instant) -> std::io::Result<()> {
        let mut rd = BufReader::new(s.try_clone()?);
        let mut line = String::new();
        rd.read_line(&mut line)?;
        let mut parts = line.split_whitespace();
        let (method, path) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
        let mut len = 0usize;
        loop {
            let mut h = String::new();
            if rd.read_line(&mut h)? == 0 || h.trim().is_empty() {
                break;
            }
            if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                len = v.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0u8; len.min(1 << 20)];
        rd.read_exact(&mut body)?;
        let (status, kind, out) = match (method.as_str(), path.as_str()) {
            ("GET", "/standin") => ("200 OK", "text/html; charset=utf-8", PAGE.as_bytes().to_vec()),
            ("POST", "/report") => {
                let mut v: Value = serde_json::from_slice(&body).unwrap_or(json!({}));
                v["recv"] = json!(ms(t0.elapsed()));
                v["recvEpoch"] = json!(epoch_ms());
                lk(&reports).push(v);
                ("204 No Content", "text/plain", Vec::new())
            }
            _ => ("404 Not Found", "text/plain", b"not here".to_vec()),
        };
        write!(s, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", out.len())?;
        s.write_all(&out)
    }

    // ------------------------------------------------------------------ the real program (--display)
    fn http(base: &str, method: &str, path: &str, body: &str) -> Result<String, String> {
        let hp = base.trim_start_matches("http://").trim_end_matches('/');
        let mut s = TcpStream::connect(hp).map_err(|e| e.to_string())?;
        s.set_read_timeout(Some(Duration::from_secs(10))).ok();
        write!(s, "{method} {path} HTTP/1.1\r\nHost: {hp}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
            .map_err(|e| e.to_string())?;
        let mut out = String::new();
        s.read_to_string(&mut out).map_err(|e| e.to_string())?;
        Ok(out.split("\r\n\r\n").nth(1).unwrap_or("").to_string())
    }
    /// the program's event stream: video-status and screen events with the time they came
    fn listen(base: String, events: Shared<Vec<Value>>, t0: Instant) {
        std::thread::spawn(move || {
            let hp = base.trim_start_matches("http://").trim_end_matches('/').to_string();
            let Ok(mut s) = TcpStream::connect(&hp) else { return };
            let _ = write!(s, "GET /api/events HTTP/1.1\r\nHost: {hp}\r\nAccept: text/event-stream\r\n\r\n");
            let mut name = String::new();
            for line in BufReader::new(s).lines() {
                let Ok(line) = line else { break };
                if let Some(n) = line.strip_prefix("event: ") {
                    name = n.trim().to_string();
                } else if let Some(d) = line.strip_prefix("data: ") {
                    let data: Value = serde_json::from_str(d).unwrap_or(json!(d));
                    if name == "video-status" || name == "screen" {
                        lk(&events).push(json!({ "event": name, "data": data, "recv": ms(t0.elapsed()) }));
                    }
                }
            }
        });
    }
    /// run first in the real page: its event stream and when it put the video box up (read back with a script)
    const PROBE: &str = r#"(() => {
  if (window.top !== window) return;
  const p = window.__probe = { sources: [], opened: 0, events: {}, video: null };
  const ES = window.EventSource;
  window.EventSource = function (url, o) {
    const es = new ES(url, o);
    p.sources.push(String(url));
    es.addEventListener('open', () => { p.opened++; });
    const add = es.addEventListener.bind(es);
    es.addEventListener = (name, fn, opt) => add(name, e => { p.events[name] = (p.events[name] || 0) + 1; fn(e); }, opt);
    return es;
  };
  window.EventSource.prototype = ES.prototype;
  const look = () => {
    const v = document.getElementById('video'), c = v && v.querySelector('.cover');
    if (v && !v.hidden && !p.video) p.video = { at: Math.round(performance.now()), cover: c ? c.style.backgroundImage : null, cls: v.className };
    if (!p.video) requestAnimationFrame(look);
  };
  requestAnimationFrame(look);
})();"#;
    const READ: &str = r#"JSON.stringify({ ready: document.readyState, url: location.href, probe: window.__probe, desktop: !!window.vfDesktop,
  video: (v => v && { hidden: v.hidden, cls: v.className })(document.getElementById('video')),
  hint: document.getElementById('hint') && document.getElementById('hint').className, cursor: document.body.style.cursor,
  label: (document.getElementById('label') || {}).textContent, text: ((document.getElementById('text') || {}).textContent || '').slice(0, 120),
  vis: document.visibilityState, focus: document.hasFocus(), w: innerWidth, h: innerHeight, dpr: devicePixelRatio })"#;

    // ------------------------------------------------------------------ the system's side
    fn class(h: HWND) -> String {
        let mut c = [0u16; 128];
        let n = unsafe { GetClassNameW(h, c.as_mut_ptr(), 128) };
        String::from_utf16_lossy(&c[..n.max(0) as usize])
    }
    fn owner(h: HWND) -> u32 {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        pid
    }
    fn hwnd_of(h: isize) -> HWND {
        h as HWND
    }
    /// which window has the keyboard in this thread's input (the hidden desktop has no foreground window, but each
    /// thread's active and focus windows are kept)
    fn focus(names: &[(isize, &str)]) -> Value {
        let mut gi: GUITHREADINFO = unsafe { std::mem::zeroed() };
        gi.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        unsafe { GetGUIThreadInfo(GetCurrentThreadId(), &mut gi) };
        let name = |h: HWND| {
            if h.is_null() {
                return "none".to_string();
            }
            names.iter().find(|n| n.0 == h as isize).map_or_else(|| format!("{} of pid {}", class(h), owner(h)), |n| n.1.to_string())
        };
        json!({ "active": name(gi.hwndActive), "focus": name(gi.hwndFocus) })
    }
    fn client(h: isize) -> (i32, i32) {
        let mut r: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(hwnd_of(h), &mut r) };
        (r.right - r.left, r.bottom - r.top)
    }
    unsafe extern "system" fn each_child(h: HWND, data: LPARAM) -> windows_sys::core::BOOL {
        let v = unsafe { &mut *(data as *mut Vec<Value>) };
        let mut r: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetWindowRect(h, &mut r) };
        v.push(json!({ "class": class(h), "pid": owner(h), "visible": unsafe { IsWindowVisible(h) } != 0, "size": [r.right - r.left, r.bottom - r.top] }));
        1
    }
    fn children(h: isize) -> Vec<Value> {
        let mut v: Vec<Value> = Vec::new();
        unsafe { EnumChildWindows(hwnd_of(h), Some(each_child), &mut v as *mut Vec<Value> as LPARAM) };
        v
    }
    struct Proc {
        pid: u32,
        name: String,
        h: HANDLE,
    }
    impl Drop for Proc {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.h) };
        }
    }
    fn alive(p: &Proc) -> bool {
        unsafe { WaitForSingleObject(p.h, 0) == WAIT_TIMEOUT }
    }
    /// (working set, private bytes)
    fn mem(h: HANDLE) -> (u64, u64) {
        let mut m: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
        m.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        if unsafe { GetProcessMemoryInfo(h, &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb) } == 0 {
            return (0, 0);
        }
        (m.WorkingSetSize as u64, m.PrivateUsage as u64)
    }
    /// every process under this one (the view's browser and its children)
    fn tree() -> Vec<Proc> {
        let me = unsafe { GetCurrentProcessId() };
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let mut all = Vec::new();
        let mut e: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = unsafe { Process32FirstW(snap, &mut e) };
        while ok != 0 {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            all.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..n])));
            ok = unsafe { Process32NextW(snap, &mut e) };
        }
        unsafe { CloseHandle(snap) };
        let mut out: Vec<Proc> = Vec::new();
        let mut parents = vec![me];
        while let Some(p) = parents.pop() {
            for (pid, ppid, name) in &all {
                // (the view's own: msedgewebview2.exe; this program's console host is not counted)
                if *ppid == p && *pid != me && !out.iter().any(|x| x.pid == *pid) && name.eq_ignore_ascii_case("msedgewebview2.exe") {
                    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ | PROCESS_SYNCHRONIZE, 0, *pid) };
                    if !h.is_null() {
                        out.push(Proc { pid: *pid, name: name.clone(), h });
                        parents.push(*pid);
                    }
                }
            }
        }
        out
    }
    fn own_mem() -> (u64, u64) {
        mem(unsafe { GetCurrentProcess() })
    }
    fn mb(b: u64) -> f64 {
        (b as f64 / 1048576.0 * 10.0).round() / 10.0
    }

    // ------------------------------------------------------------------ the program
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Step {
        Boot,
        Create,
        Making,
        Wait,
        Look,
        Resize,
        Full,
        Windowed,
        Hold,
        Gone,
        Done,
        Stress,
        Drain,
    }
    #[derive(Debug, Clone)]
    enum Msg {
        Opened(bool, Id),
        Hwnd(bool, Option<isize>),
        Created(Result<Held, String>, f64),
        Tick,
        Beat,
    }
    struct Proof {
        a: Args,
        t0: Instant,
        console: Option<(Id, isize)>,
        display: Option<(Id, isize)>,
        view: Option<Held>,
        events: Shared<Vec<(Instant, VideoEvent)>>,
        reports: Shared<Vec<Value>>,
        evals: Shared<Vec<(String, String)>>,
        step: Step,
        at: Instant,
        cycle: Map<String, Value>,
        cycles: Vec<Value>,
        res: Map<String, Value>,
        procs: Vec<Proc>,
        created: Option<(Instant, f64)>,
        dropped: Option<Instant>,
        n: u32,
        // the interface thread's beat (a 10 ms timer): the longest gap between two beats, and where it was
        last_beat: Option<Instant>,
        gaps: Vec<(f64, String)>,
        // the stress run: when to drop this view, or wait for it to draw; when it was made
        drop_at: Option<Instant>,
        wait_shown: Option<Instant>,
        opened: Option<(Instant, f64)>,
        all: Vec<u32>,
    }

    fn opts(a: &Args) -> VideoOptions {
        let base = a.display.clone().unwrap_or_else(|| format!("http://127.0.0.1:{}", a.port));
        let mut o = VideoOptions::new(&base, &a.out);
        if a.display.is_none() {
            o.url = format!("{base}/standin");
        } else {
            o.extra_script = Some(PROBE.to_string());
        }
        o.offline = true;
        o.muted = true;
        o.autoplay = a.autoplay;
        o
    }

    impl Proof {
        fn go(&mut self, s: Step) {
            self.step = s;
            self.at = Instant::now();
        }
        fn since(&self) -> f64 {
            self.at.elapsed().as_secs_f64()
        }
        fn names(&self) -> Vec<(isize, &'static str)> {
            let mut v = Vec::new();
            if let Some(c) = self.console {
                v.push((c.1, "console"));
            }
            if let Some(d) = self.display {
                v.push((d.1, "display"));
            }
            v
        }
        fn reports_of(&self, kind: &str) -> Vec<Value> {
            lk(&self.reports).iter().filter(|r| r["kind"] == kind || r["event"] == kind).cloned().collect()
        }
        fn shown(&self) -> Option<f64> {
            lk(&self.events).iter().find_map(|(_, e)| match e {
                VideoEvent::Shown { ms, .. } => Some(*ms as f64),
                _ => None,
            })
        }
        fn eval(&self, tag: &str, js: &str) {
            let (evals, tag) = (self.evals.clone(), tag.to_string());
            if let Some(v) = &self.view {
                v.with(|v| v.eval(js, move |r| lk(&evals).push((tag.clone(), r))));
            }
        }
        fn evaluated(&self, tag: &str) -> Option<Value> {
            lk(&self.evals).iter().find(|e| e.0 == tag).map(|e| {
                let s: Value = serde_json::from_str(&e.1).unwrap_or(Value::Null);
                s.as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or(s)
            })
        }

        fn create(&mut self) -> Task<Msg> {
            let Some((did, _)) = self.display else { return Task::none() };
            lk(&self.events).clear();
            lk(&self.evals).clear();
            if self.a.display.is_none() {
                lk(&self.reports).clear();
            }
            // the console has the keyboard before each view is made (the full-screen steps leave it with the display)
            if let Some(c) = self.console {
                unsafe {
                    SetActiveWindow(hwnd_of(c.1));
                    SetFocus(hwnd_of(c.1));
                }
            }
            self.cycle.insert("focusBefore".into(), focus(&self.names()));
            self.cycle.insert("displayVisibleAtCreate".into(), json!(self.display.is_some_and(|d| unsafe { IsWindowVisible(hwnd_of(d.1)) } != 0)));
            eprintln!("making view {} at {} ms", self.n + 1, ms(self.t0.elapsed()));
            let (o, ev) = (opts(&self.a), self.events.clone());
            self.created = Some((Instant::now(), epoch_ms()));
            self.go(Step::Making);
            // (built with ACA_VIDEO_BARE set: the same program without the view, to weigh what the view adds)
            if option_env!("ACA_VIDEO_BARE").is_some() {
                return Task::done(Msg::Created(Err("built without the view (ACA_VIDEO_BARE)".into()), 0.0));
            }
            window::run(did, move |w| {
                let t = Instant::now();
                let r = aca_video::open(w, o, move |e| lk(&ev).push((Instant::now(), e)));
                (r.map_err(|e| format!("{e} [{e:?}]")), ms(t.elapsed()))
            })
            .map(|(r, ms)| Msg::Created(r, ms))
        }

        fn finish(&mut self) -> Task<Msg> {
            self.go(Step::Done);
            // how long the interface thread was held: the longest gaps between two beats of its 10 ms timer
            let mut g = self.gaps.clone();
            g.sort_by(|a, b| b.0.total_cmp(&a.0));
            self.res.insert("longestGapsMs".into(), json!(g.iter().take(8).map(|x| json!([x.0, x.1])).collect::<Vec<_>>()));
            self.res.insert("gapsOver100ms".into(), json!(self.gaps.iter().filter(|x| x.0 > 100.0).count()));
            self.res.insert("cycles".into(), json!(self.cycles));
            self.res.insert("seconds".into(), json!(ms(self.t0.elapsed()) / 1000.0));
            let text = serde_json::to_string_pretty(&Value::Object(self.res.clone())).unwrap_or_default();
            let _ = std::fs::create_dir_all(&self.a.out);
            let _ = std::fs::write(self.a.out.join("result.json"), &text);
            eprintln!("{text}");
            iced::exit()
        }

        fn measure(&mut self) {
            let (created, created_epoch) = self.created.unwrap_or((self.t0, 0.0));
            let ev: Vec<Value> = lk(&self.events).iter().map(|(t, e)| json!({ "ms": ms(t.duration_since(created)), "event": format!("{e:?}") })).collect();
            self.cycle.insert("events".into(), json!(ev));
            self.cycle.insert("shownMs".into(), json!(self.shown()));
            self.cycle.insert("focusAfter".into(), focus(&self.names()));
            if let Some(d) = self.display {
                let (w, h) = client(d.1);
                self.cycle.insert("displayClient".into(), json!([w, h]));
                self.cycle.insert("displayChildren".into(), json!(children(d.1)));
            }
            for k in ["hello", "frames", "media", "visibility"] {
                if let Some(r) = self.reports_of(k).first() {
                    self.cycle.insert(k.into(), r.clone());
                }
            }
            if let Some(f) = self.reports_of("frames").first().and_then(|f| f["firstFrameAt"].as_f64()) {
                self.cycle.insert("firstFrameMs".into(), json!(((f - created_epoch) * 10.0).round() / 10.0));
            }
            // the view's processes now: how many, their memory
            let pic = self.a.out.join(format!("preview-{}.png", self.n));
            if let Some(v) = &self.view {
                v.with(|v| v.capture_png(pic));
            }
            self.procs = tree();
            let mut rows = Vec::new();
            let (mut ws, mut pb) = (0u64, 0u64);
            for p in &self.procs {
                let (w, b) = mem(p.h);
                ws += w;
                pb += b;
                rows.push(json!({ "pid": p.pid, "name": p.name, "workingSetMB": mb(w), "privateMB": mb(b) }));
            }
            self.cycle.insert("processes".into(), json!(rows));
            self.cycle.insert("processesTotal".into(), json!({ "count": self.procs.len(), "workingSetMB": mb(ws), "privateMB": mb(pb) }));
            let (hw, hp) = own_mem();
            self.cycle.insert("hostNow".into(), json!({ "workingSetMB": mb(hw), "privateMB": mb(hp) }));
        }

        fn tick(&mut self) -> Task<Msg> {
            let s = self.since();
            match self.step {
                Step::Boot => {
                    let ready = self.console.is_some_and(|c| c.1 != 0) && self.display.is_some_and(|d| d.1 != 0);
                    if !ready || s < 1.0 {
                        return Task::none();
                    }
                    // the console has the keyboard, as the shell leaves it when the display opens
                    if let Some(c) = self.console {
                        unsafe {
                            SetActiveWindow(hwnd_of(c.1));
                            SetFocus(hwnd_of(c.1));
                        }
                    }
                    self.res.insert("focusBefore".into(), focus(&self.names()));
                    let (ws, pb) = own_mem();
                    self.res.insert("hostBefore".into(), json!({ "workingSetMB": mb(ws), "privateMB": mb(pb) }));
                    if self.a.fake_missing {
                        // the loader told to look in a folder with no WebView2 in it: as a PC without the runtime
                        let empty = self.a.out.join("no-webview2");
                        let _ = std::fs::create_dir_all(&empty);
                        unsafe { std::env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", &empty) };
                    }
                    if let Some(d) = &self.a.display {
                        let r = http(d, "POST", "/api/video", r#"{"action":"play","id":"aqz-KE-bpKQ","title":"Stand-in video","why":"video-proof"}"#);
                        self.res.insert("putUp".into(), json!(format!("{:?}", r.map(|b| b.chars().take(200).collect::<String>()))));
                    }
                    self.create()
                }
                Step::Create => self.create(),
                Step::Making | Step::Done => Task::none(),
                Step::Stress => self.stress_step(),
                Step::Drain => {
                    let left = tree();
                    if !left.is_empty() && s < 20.0 {
                        return Task::none();
                    }
                    self.res.insert("stressCycles".into(), json!(self.n));
                    self.res.insert("drawn".into(), json!(self.cycles.iter().filter(|c| !c["shownMs"].is_null()).count()));
                    self.res.insert("failed".into(), json!(self.cycles.iter().filter(|c| c["events"].as_array().is_some_and(|e| e.iter().any(|x| x.as_str().is_some_and(|x| x.starts_with("Failed"))))).count()));
                    self.res.insert("browserProcessesSeen".into(), json!(self.all.len()));
                    self.res.insert("processesLeftAfterDrain".into(), json!(left.iter().map(|p| p.pid).collect::<Vec<_>>()));
                    self.res.insert("drainMs".into(), json!(ms(self.at.elapsed())));
                    self.finish()
                }
                Step::Wait => {
                    let shown = self.shown().is_some();
                    let enough = if self.a.display.is_some() {
                        shown && s >= 4.0
                    } else {
                        shown && ["hello", "frames", "media"].iter().all(|k| !self.reports_of(k).is_empty())
                    };
                    if !(enough || s >= 15.0) {
                        return Task::none();
                    }
                    self.measure();
                    if self.a.display.is_some() {
                        self.eval("page", READ);
                        self.go(Step::Look);
                    } else if self.n == 1 {
                        self.go(Step::Resize);
                        if let Some(d) = self.display {
                            return window::resize(d.0, Size::new(1280.0, 720.0));
                        }
                    } else {
                        self.go(Step::Hold);
                    }
                    Task::none()
                }
                Step::Look => {
                    // the page as it is with the video up; then a message put up (the page follows the screen)
                    let base = self.a.display.clone().unwrap_or_default();
                    if s >= 1.0 && !lk(&self.evals).iter().any(|e| e.0 == "sent") {
                        lk(&self.evals).push(("sent".into(), "true".into()));
                        let _ = http(&base, "POST", "/api/message", r#"{"text":"A message while the view is up","title":"Proof"}"#);
                    }
                    if s >= 2.0 && !lk(&self.evals).iter().any(|e| e.0 == "message") {
                        self.eval("message", READ);
                    }
                    if s < 3.0 {
                        return Task::none();
                    }
                    self.cycle.insert("page".into(), self.evaluated("page").unwrap_or(Value::Null));
                    self.cycle.insert("pageAfterMessage".into(), self.evaluated("message").unwrap_or(Value::Null));
                    self.cycle.insert("programEvents".into(), json!(lk(&self.reports).clone()));
                    self.go(Step::Hold);
                    Task::none()
                }
                Step::Resize | Step::Full | Step::Windowed => {
                    if s < 1.5 {
                        return Task::none();
                    }
                    let Some(d) = self.display else { return Task::none() };
                    let (w, h) = client(d.1);
                    let last = self.reports_of("resize").last().cloned().unwrap_or(Value::Null);
                    let dpr = last["dpr"].as_f64().unwrap_or(0.0);
                    let page = (last["w"].as_f64().unwrap_or(0.0) * dpr, last["h"].as_f64().unwrap_or(0.0) * dpr);
                    let key = format!("{:?}", self.step).to_lowercase();
                    let kids = children(d.1);
                    self.cycle.insert(key, json!({ "client": [w, h], "page": last, "pagePx": [page.0, page.1],
                        "fits": (page.0 - w as f64).abs() <= 1.5 && (page.1 - h as f64).abs() <= 1.5, "container": kids.first().cloned() }));
                    match self.step {
                        Step::Resize => {
                            self.go(Step::Full);
                            window::set_mode(d.0, window::Mode::Fullscreen)
                        }
                        Step::Full => {
                            self.go(Step::Windowed);
                            window::set_mode(d.0, window::Mode::Windowed)
                        }
                        _ => {
                            self.go(Step::Hold);
                            Task::none()
                        }
                    }
                }
                Step::Hold => {
                    if self.t0.elapsed().as_secs_f64() < self.a.hold || (self.n > 1 && s < 0.5) {
                        return Task::none();
                    }
                    if let Some(d) = &self.a.display {
                        let _ = http(d, "POST", "/api/clear", "{}");
                    }
                    // the video leaves the screen: the view is dropped
                    let t = Instant::now();
                    self.view = None;
                    self.cycle.insert("dropMs".into(), json!(ms(t.elapsed())));
                    self.dropped = Some(t);
                    self.go(Step::Gone);
                    Task::none()
                }
                Step::Gone => {
                    let left: Vec<u32> = self.procs.iter().filter(|p| alive(p)).map(|p| p.pid).collect();
                    if !left.is_empty() && s < 15.0 {
                        return Task::none();
                    }
                    let gone = self.dropped.map_or(0.0, |d| ms(d.elapsed()));
                    self.cycle.insert("processesLeft".into(), json!(left));
                    self.cycle.insert("allGoneMs".into(), if left.is_empty() { json!(gone) } else { Value::Null });
                    if let Some(d) = self.display {
                        self.cycle.insert("displayChildrenAfter".into(), json!(children(d.1)));
                    }
                    self.cycle.insert("focusAfterDrop".into(), focus(&self.names()));
                    let (hw, hp) = own_mem();
                    self.cycle.insert("hostAfterDrop".into(), json!({ "workingSetMB": mb(hw), "privateMB": mb(hp) }));
                    self.cycles.push(Value::Object(std::mem::take(&mut self.cycle)));
                    self.procs.clear();
                    if self.n < self.a.cycles {
                        // (made again at once: a video put up just after another left)
                        if let Some(d) = &self.a.display {
                            let _ = http(d, "POST", "/api/video", r#"{"action":"play","id":"aqz-KE-bpKQ","title":"Stand-in video","why":"video-proof"}"#);
                        }
                        self.go(Step::Create);
                        Task::none()
                    } else {
                        self.finish()
                    }
                }
            }
        }

        /// the stress run's step: drop the view when its time came (or it drew), note the cycle, make the next
        fn stress_step(&mut self) -> Task<Msg> {
            let now = Instant::now();
            if self.view.is_some() {
                let shown = self.shown();
                let due = self.drop_at.is_some_and(|d| d <= now)
                    || (self.wait_shown.is_some() && shown.is_some())
                    || self.wait_shown.is_some_and(|d| d <= now);
                if !due {
                    return Task::none();
                }
                let (opened, build) = self.opened.unwrap_or((now, 0.0));
                let ev: Vec<String> = lk(&self.events).iter().map(|(_, e)| format!("{e:?}").chars().take(90).collect()).collect();
                let t = Instant::now();
                self.view = None;
                self.cycles.push(json!({ "cycle": self.n, "kind": self.n % 5, "openMs": build, "heldMs": ms(now.duration_since(opened)),
                    "shownMs": shown, "dropMs": ms(t.elapsed()), "events": ev }));
                // (each cycle as it ends: a run that freezes still shows how far it came)
                eprintln!("cycle {}", self.cycles.last().map(|c| c.to_string()).unwrap_or_default());
                // the view's processes so far (all of them are waited for at the end)
                for p in tree() {
                    if !self.all.contains(&p.pid) {
                        self.all.push(p.pid);
                    }
                }
                if self.n % 5 == 3 && self.n < self.a.stress {
                    return self.create();
                }
            }
            if self.n >= self.a.stress {
                self.go(Step::Drain);
                return Task::none();
            }
            self.create()
        }

        fn update(&mut self, m: Msg) -> Task<Msg> {
            match m {
                Msg::Tick => self.tick(),
                Msg::Beat => {
                    let now = Instant::now();
                    if let Some(l) = self.last_beat {
                        let g = ms(now.duration_since(l));
                        if g > 40.0 {
                            self.gaps.push((g, format!("{:?} cycle {}", self.step, self.n)));
                        }
                    }
                    self.last_beat = Some(now);
                    Task::none()
                }
                Msg::Opened(console, id) => {
                    let mut t = vec![window::run(id, |w| w.window_handle().ok().and_then(|h| hwnd_from(h.as_raw()))).map(move |h| Msg::Hwnd(console, h))];
                    if console {
                        self.console = Some((id, 0));
                        // the display, as aca-shell opens it (framed: one screen's case; 960 x 540)
                        let (did, open) = window::open(window::Settings { size: Size::new(960.0, 540.0), decorations: true, ..window::Settings::default() });
                        self.display = Some((did, 0));
                        t.push(open.map(|id| Msg::Opened(false, id)));
                    }
                    Task::batch(t)
                }
                Msg::Hwnd(console, h) => {
                    let h = h.unwrap_or(0);
                    if console {
                        self.console = self.console.map(|c| (c.0, h));
                    } else {
                        self.display = self.display.map(|d| (d.0, h));
                        self.at = Instant::now();
                    }
                    Task::none()
                }
                Msg::Created(r, build) => {
                    self.n += 1;
                    self.cycle.insert("cycle".into(), json!(self.n));
                    self.cycle.insert("buildMs".into(), json!(build));
                    match r {
                        Ok(h) if self.a.stress > 0 => {
                            // 0: dropped at once (before it is made); 1: 50-300 ms in; 2: once drawn; 3: once drawn, and
                            // another made straight away; 4: 0.8-1.5 s in
                            self.opened = Some((Instant::now(), build));
                            self.view = Some(h);
                            let (k, now) = (self.n % 5, Instant::now());
                            self.drop_at = match k {
                                0 => Some(now),
                                1 => Some(now + Duration::from_millis(50 + (self.n as u64 * 37) % 250)),
                                4 => Some(now + Duration::from_millis(800 + (self.n as u64 * 53) % 700)),
                                _ => None,
                            };
                            self.wait_shown = matches!(k, 2 | 3).then(|| now + Duration::from_secs(10));
                            self.go(Step::Stress);
                            self.stress_step()
                        }
                        Ok(h) => {
                            if self.a.focus_view {
                                // (the check's own counter-test: a view that does take the keyboard must be seen)
                                h.with(|v| v.focus());
                            }
                            self.cycle.insert("browserPid".into(), json!(h.with(|v| v.browser_pid())));
                            self.cycle.insert("dataFolder".into(), json!(h.with(|v| v.data_folder())));
                            self.view = Some(h);
                            self.go(Step::Wait);
                            Task::none()
                        }
                        Err(e) => {
                            self.cycle.insert("error".into(), json!(e));
                            self.cycles.push(Value::Object(std::mem::take(&mut self.cycle)));
                            self.finish()
                        }
                    }
                }
            }
        }

        fn view(&self, id: Id) -> Element<'_, Msg> {
            // the display draws black under a video (aca-display), the console a line
            let console = self.console.is_some_and(|c| c.0 == id);
            container(text(if console { "console (stand-in)" } else { "" }).color(Color::WHITE))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(if console { Color::from_rgb8(0x20, 0x24, 0x2c) } else { Color::BLACK }.into()),
                    ..container::Style::default()
                })
                .into()
        }
    }

    fn hwnd_from(h: raw_window_handle::RawWindowHandle) -> Option<isize> {
        match h {
            raw_window_handle::RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
            _ => None,
        }
    }

    fn parse() -> Result<Args, String> {
        let mut a = Args {
            out: PathBuf::from("target/rel/video-proof"),
            port: 5320,
            display: None,
            cycles: 2,
            hold: 9.0,
            autoplay: true,
            focus_view: false,
            fake_missing: false,
            stress: 0,
        };
        let mut it = std::env::args().skip(1);
        while let Some(k) = it.next() {
            let mut v = || it.next().ok_or(format!("{k} needs a value"));
            match k.as_str() {
                "--out" => a.out = PathBuf::from(v()?),
                "--port" => a.port = v()?.parse().map_err(|_| "--port")?,
                "--display" => a.display = Some(v()?),
                "--cycles" => a.cycles = v()?.parse().map_err(|_| "--cycles")?,
                "--hold" => a.hold = v()?.parse().map_err(|_| "--hold")?,
                "--no-autoplay" => a.autoplay = false,
                "--focus-view" => a.focus_view = true,
                "--fake-missing" => a.fake_missing = true,
                "--stress" => a.stress = v()?.parse().map_err(|_| "--stress")?,
                _ => return Err(format!("unknown argument {k}")),
            }
        }
        Ok(a)
    }

    pub fn main() -> i32 {
        let a = match parse() {
            Ok(a) => a,
            Err(e) => {
                eprintln!("video: {e}");
                return 2;
            }
        };
        let t0 = Instant::now();
        let reports: Shared<Vec<Value>> = Arc::new(Mutex::new(Vec::new()));
        match &a.display {
            None => {
                if let Err(e) = serve(a.port, reports.clone(), t0) {
                    eprintln!("video: 127.0.0.1:{}: {e}", a.port);
                    return 3;
                }
            }
            Some(base) => listen(base.clone(), reports.clone(), t0),
        }
        let mut res = Map::new();
        res.insert("args".into(), json!(format!("{a:?}")));
        res.insert("runtime".into(), json!(format!("{:?}", aca_video::runtime())));
        let slot = std::cell::RefCell::new(Some(Proof {
            a,
            t0,
            console: None,
            display: None,
            view: None,
            events: Arc::new(Mutex::new(Vec::new())),
            reports,
            evals: Arc::new(Mutex::new(Vec::new())),
            step: Step::Boot,
            at: Instant::now(),
            cycle: Map::new(),
            cycles: Vec::new(),
            res,
            procs: Vec::new(),
            created: None,
            dropped: None,
            n: 0,
            last_beat: None,
            gaps: Vec::new(),
            drop_at: None,
            wait_shown: None,
            opened: None,
            all: Vec::new(),
        }));
        let r = iced::daemon(
            move || match slot.borrow_mut().take() {
                Some(p) => {
                    let (_, open) = window::open(window::Settings { size: Size::new(480.0, 320.0), ..window::Settings::default() });
                    (p, open.map(|id| Msg::Opened(true, id)))
                }
                None => unreachable!("iced boots a daemon once"),
            },
            Proof::update,
            Proof::view,
        )
        .title(|p: &Proof, id: Id| if p.display.is_some_and(|d| d.0 == id) { "Arabic Church Assistant — Display".to_string() } else { "console (stand-in)".to_string() })
        .subscription(|_: &Proof| {
            iced::Subscription::batch([
                iced::time::every(Duration::from_millis(100)).map(|_| Msg::Tick),
                iced::time::every(Duration::from_millis(10)).map(|_| Msg::Beat),
            ])
        })
        .run();
        match r {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("video: {e}");
                1
            }
        }
    }
}

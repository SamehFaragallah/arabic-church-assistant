//! Who draws the windows (22 Dec 2026): the graphics card through Direct3D 12, once it has shown that it draws them
//! right, else the processor.
//!
//! Left to itself iced takes what wgpu lists first (Vulkan on Windows, then Direct3D 12, then OpenGL, then Windows' own
//! software card) and trusts it. On an old laptop (Intel HD Graphics 5500, its 2016 driver) that gave texts twice as
//! large in the wrong places and no icons. So on Windows:
//! - a real graphics card is tried before it is used for the first time: this program is started once more, hidden, with
//!   `--graphics-check`; it draws a test picture with the card and with the processor and compares them
//!   (`graphics_check`). Right: `WGPU_BACKEND=dx12` (the only switch iced 0.14 reads for it). Wrong, crashed, hung or
//!   too old for the library: `ICED_BACKEND=tiny-skia`, iced's own drawing on the processor, which is the same on every
//!   computer.
//! - the answer is kept in `<data>\graphics.json` for that card, its driver and this version of the app, so later starts
//!   do not wait for it (the first takes about a second, a few on an old laptop);
//! - `WGPU_BACKEND` or `ICED_BACKEND` set by a person always wins;
//! - a Mac is left alone (Metal).
//!
//! `choose()` is called in `main` before any thread exists (it sets an environment variable); `run` only reads what was
//! chosen and writes `line()` into the app's log. See NOTES.md.
use serde_json::{Value, json};
use std::path::{Path as FilePath, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// A graphics adapter as Windows lists it (DXGI).
#[derive(Debug, Clone, PartialEq)]
pub struct Adapter {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    /// its driver's version ("20.19.15.4531")
    pub driver: String,
    /// Windows' own software adapter (WARP, "Microsoft Basic Render Driver")
    pub software: bool,
}

impl Adapter {
    /// a graphics card, not one of Windows' own adapters (software, remote desktop: vendor 0x1414)
    pub fn real(&self) -> bool {
        !self.software && self.vendor != 0x1414
    }
}

/// Which way the windows are drawn.
#[derive(Debug, Clone, PartialEq)]
pub enum Path {
    /// `WGPU_BACKEND=dx12` set here: the graphics card, checked
    Direct3D12,
    /// `ICED_BACKEND=tiny-skia` set here: the processor
    Processor,
    /// one of the two was set before the program chose (by a person): left as it says
    Set(String),
    /// left to wgpu (a Mac: Metal)
    Wgpu,
}

/// The choice and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Graphics {
    pub path: Path,
    pub why: String,
}

impl Graphics {
    /// The app log's line.
    pub fn line(&self) -> String {
        match &self.path {
            Path::Direct3D12 => format!("Graphics: the graphics card (Direct3D 12): {}.", self.why),
            Path::Processor => format!("Graphics: drawn by the processor: {}.", self.why),
            Path::Set(v) => format!("Graphics: {v} was set before the program started."),
            Path::Wgpu => format!("Graphics: left to the drawing library: {}.", self.why),
        }
    }
}

/// What the check said of a card.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Verdict {
    pub ok: bool,
    /// the card the library took
    pub card: String,
    pub why: String,
    pub ms: u64,
    /// the same picture would come out again (not a crash or a hang, which may have been the moment's)
    pub sure: bool,
    /// from an earlier start
    pub kept: bool,
}

/// The cards' names and driver versions, each once: what a kept answer is good for.
fn cards(list: &[Adapter]) -> (String, String) {
    let (mut names, mut keys) = (Vec::<&str>::new(), Vec::<String>::new());
    for a in list.iter().filter(|a| a.real()) {
        // (Windows may list one card twice)
        let key = format!("{} {:04x}:{:04x} {}", a.name, a.vendor, a.device, a.driver);
        if !keys.contains(&key) {
            keys.push(key);
        }
        if !names.contains(&a.name.as_str()) {
            names.push(&a.name);
        }
    }
    (names.join(", "), keys.join("; "))
}

/// The choice from what was found (no system calls: the tests' table). `set`: `WGPU_BACKEND=…` / `ICED_BACKEND=…` as a
/// person set it; `found`: the adapters (None: not Windows; Err: Windows could not list them); `check`: asked only for
/// real cards, with their key and names.
pub fn decide(set: Option<&str>, found: Option<Result<Vec<Adapter>, String>>, check: impl FnOnce(&str, &str) -> Verdict) -> Graphics {
    if let Some(v) = set.map(str::trim).filter(|v| !v.is_empty()) {
        return Graphics { path: Path::Set(v.to_string()), why: "set by a person".into() };
    }
    let processor = |why: String| Graphics { path: Path::Processor, why };
    match found {
        None => Graphics { path: Path::Wgpu, why: "not Windows (a Mac draws with Metal)".into() },
        Some(Err(e)) => processor(e),
        Some(Ok(list)) => {
            let (names, key) = cards(&list);
            if names.is_empty() {
                let all: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
                return processor(if all.is_empty() { "Windows lists no graphics card".into() } else { format!("Windows lists no graphics card, only {}", all.join(", ")) });
            }
            let v = check(&key, &names);
            let when = if v.kept { "checked before".to_string() } else { format!("checked now in {} ms", v.ms) };
            if v.ok {
                Graphics { path: Path::Direct3D12, why: format!("{} ({when})", if v.card.is_empty() { &names } else { &v.card }) }
            } else {
                processor(format!("{names}: {} ({when})", v.why))
            }
        }
    }
}

/// What `choose` needs of the program.
#[derive(Debug, Clone, Default)]
pub struct Ask {
    /// the data folder (`graphics.json`)
    pub data: Option<PathBuf>,
    /// the app's version: a new one checks again
    pub version: String,
    /// the program that answers `--graphics-check` (None: the card is used unchecked, for the examples)
    pub exe: Option<PathBuf>,
}

/// The kept answers' file, in the data folder.
pub const FILE: &str = "graphics.json";
/// The longest a check may take: a driver that hangs is a card not to use.
const LONGEST: Duration = Duration::from_secs(20);
/// A crash or a hang is tried again at the next starts, until it has happened this often.
const TRIES: u64 = 3;

impl Ask {
    fn read(&self) -> Vec<Value> {
        let text = self.data.as_ref().and_then(|d| std::fs::read_to_string(d.join(FILE)).ok()).unwrap_or_default();
        serde_json::from_str::<Value>(&text).ok().and_then(|v| v.get("cards").and_then(Value::as_array).cloned()).unwrap_or_default()
    }
    fn write(&self, list: Vec<Value>) {
        let Some(d) = &self.data else { return };
        let _ = std::fs::create_dir_all(d);
        let text = serde_json::to_string_pretty(&json!({ "about": "Which graphics cards draw this app's windows right (checked once for each card, driver and version). Delete this file to check again.", "cards": list })).unwrap_or_default();
        let _ = std::fs::write(d.join(FILE), text);
    }
    /// The kept answer for this card, driver and version; else the check, and its answer kept.
    pub fn verdict(&self, key: &str, _names: &str) -> Verdict {
        let mut list = self.read();
        let mine = |v: &Value| v.get("card").and_then(Value::as_str) == Some(key) && v.get("version").and_then(Value::as_str) == Some(&self.version);
        let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let n = |v: &Value, k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
        let old = list.iter().find(|v| mine(v)).cloned();
        if let Some(o) = &old {
            let ok = o.get("ok").and_then(Value::as_bool).unwrap_or(false);
            let sure = o.get("sure").and_then(Value::as_bool).unwrap_or(false);
            if ok || sure || n(o, "tries") >= TRIES {
                return Verdict { ok, card: s(o, "used"), why: s(o, "why"), ms: n(o, "ms"), sure, kept: true };
            }
        }
        let Some(exe) = &self.exe else { return Verdict { ok: true, why: "not checked".into(), ..Verdict::default() } };
        let v = check_in(exe);
        list.retain(|v| !mine(v));
        // (another version's answers for the same card are over)
        list.retain(|v| v.get("card").and_then(Value::as_str) != Some(key));
        list.push(json!({ "card": key, "version": self.version, "ok": v.ok, "sure": v.sure, "used": v.card, "why": v.why, "ms": v.ms, "tries": old.map_or(0, |o| n(&o, "tries")) + 1 }));
        self.write(list);
        v
    }
}

/// The check in a process of its own: a driver that crashes or hangs is only that process's end.
pub fn check_in(exe: &FilePath) -> Verdict {
    check_within(exe, LONGEST)
}
/// … given up after `longest` (tests: a hang need not take the real 20 seconds).
pub fn check_within(exe: &FilePath, longest: Duration) -> Verdict {
    let t = Instant::now();
    let out = std::env::temp_dir().join(format!("aca-graphics-{}-{}.json", std::process::id(), t.elapsed().as_nanos()));
    let bad = |why: &str, sure: bool| Verdict { ok: false, why: why.into(), sure, ms: t.elapsed().as_millis() as u64, ..Verdict::default() };
    let mut c = std::process::Command::new(exe);
    c.arg(SWITCH).arg("dx12").arg(&out).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = match c.spawn() {
        Ok(c) => c,
        // (not the card's fault: not kept as an answer about it)
        Err(e) => return bad(&format!("the check could not be started: {e}"), false),
    };
    let ended = loop {
        match child.try_wait() {
            Ok(Some(_)) => break true,
            Ok(None) if t.elapsed() < longest => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let said = std::fs::read_to_string(&out).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let _ = std::fs::remove_file(&out);
    match said {
        Some(v) => Verdict {
            ok: v.get("ok").and_then(Value::as_bool).unwrap_or(false),
            card: v.get("card").and_then(Value::as_str).unwrap_or("").to_string(),
            why: v.get("why").and_then(Value::as_str).unwrap_or("").to_string(),
            ms: t.elapsed().as_millis() as u64,
            sure: true,
            kept: false,
        },
        None if ended => bad("its driver ended the test picture's program", false),
        None => bad(&format!("the test picture was not done after {} seconds", longest.as_secs()), false),
    }
}

/// The switch the program is started again with for the check: `--graphics-check dx12 <answer file>`.
pub const SWITCH: &str = "--graphics-check";

/// The check's own process, first thing in `main`: `args` after the switch. Its exit code.
pub fn check_process(args: &[String]) -> i32 {
    // (a driver that crashes: no "has stopped working" window)
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Diagnostics::Debug::SetErrorMode(0x0001 | 0x0002);
    }
    let v = crate::graphics_check::run(match args.first().map(String::as_str) {
        Some("vulkan") => wgpu::Backends::VULKAN,
        Some("gl") => wgpu::Backends::GL,
        _ => wgpu::Backends::DX12,
    });
    if let Some(p) = args.get(1) {
        let _ = std::fs::write(p, v.to_string());
    }
    if v.get("ok").and_then(Value::as_bool) == Some(true) { 0 } else { 1 }
}

static CHOSEN: OnceLock<Graphics> = OnceLock::new();

/// Chosen once, in `main` before any thread exists, because it sets an environment variable for iced.
pub fn choose(ask: &Ask) -> &'static Graphics {
    CHOSEN.get_or_init(|| {
        let set = ["ICED_BACKEND", "WGPU_BACKEND"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.trim().is_empty()).map(|v| format!("{k}={v}")));
        let found = (cfg!(windows) && set.is_none()).then(probe);
        let g = decide(set.as_deref(), found, |key, names| ask.verdict(key, names));
        // SAFETY: called in main before any other thread runs (if `run` calls it instead, Windows'
        // SetEnvironmentVariableW is itself thread-safe and Rust's own readers take std's environment lock)
        match g.path {
            Path::Direct3D12 => unsafe { std::env::set_var("WGPU_BACKEND", "dx12") },
            Path::Processor => unsafe { std::env::set_var("ICED_BACKEND", "tiny-skia") },
            _ => {}
        }
        g
    })
}

/// What was chosen, if it was.
pub fn chosen() -> Option<&'static Graphics> {
    CHOSEN.get()
}

/// The graphics adapters as Windows lists them, with their drivers' versions. Off Windows: an empty list.
pub fn probe() -> Result<Vec<Adapter>, String> {
    #[cfg(windows)]
    {
        win::adapters()
    }
    #[cfg(not(windows))]
    {
        Ok(vec![])
    }
}

#[cfg(windows)]
mod win {
    use super::Adapter;
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    use windows_sys::core::GUID;

    type CreateFactory = unsafe extern "system" fn(*const GUID, *mut *mut c_void) -> i32;
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    type EnumAdapters1 = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
    type GetDesc1 = unsafe extern "system" fn(*mut c_void, *mut Desc1) -> i32;
    type CheckInterfaceSupport = unsafe extern "system" fn(*mut c_void, *const GUID, *mut i64) -> i32;

    /// DXGI_ADAPTER_DESC1
    #[repr(C)]
    struct Desc1 {
        description: [u16; 128],
        vendor: u32,
        device: u32,
        subsys: u32,
        revision: u32,
        video: usize,
        system: usize,
        shared: usize,
        luid_low: u32,
        luid_high: i32,
        flags: u32,
    }
    const IID_IDXGI_FACTORY1: GUID = GUID::from_u128(0x770aae78_f26f_4dba_a829_253c83d1b387);
    const IID_IDXGI_DEVICE: GUID = GUID::from_u128(0x54ec77fa_1377_44e6_8c32_88fd5f44c84c);
    const DXGI_ERROR_NOT_FOUND: i32 = 0x887A_0002u32 as i32;
    const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 2;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    /// a COM method by its place in the object's table
    unsafe fn method<T: Copy>(obj: *mut c_void, index: usize) -> T {
        unsafe {
            let table = *(obj as *const *const usize);
            std::mem::transmute_copy(&*table.add(index))
        }
    }
    unsafe fn release(obj: *mut c_void) {
        if !obj.is_null() {
            unsafe { method::<Release>(obj, 2)(obj) };
        }
    }

    pub fn adapters() -> Result<Vec<Adapter>, String> {
        unsafe {
            // (it stays loaded: wgpu loads it again)
            let dxgi = LoadLibraryExW(wide("dxgi.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if dxgi.is_null() {
                return Err("DXGI is missing (dxgi.dll did not load)".into());
            }
            let Some(create_factory) = GetProcAddress(dxgi, c"CreateDXGIFactory1".as_ptr() as *const u8) else {
                return Err("DXGI is missing (no CreateDXGIFactory1)".into());
            };
            let create_factory: CreateFactory = std::mem::transmute(create_factory);
            let mut factory: *mut c_void = null_mut();
            let hr = create_factory(&IID_IDXGI_FACTORY1, &mut factory);
            if hr < 0 || factory.is_null() {
                return Err(format!("DXGI could not list the graphics adapters (0x{:08X})", hr as u32));
            }
            let mut out = Vec::new();
            for i in 0..32u32 {
                let mut adapter: *mut c_void = null_mut();
                // IDXGIFactory1::EnumAdapters1 (IUnknown 3 + IDXGIObject 4 + IDXGIFactory 5)
                let hr = method::<EnumAdapters1>(factory, 12)(factory, i, &mut adapter);
                if hr == DXGI_ERROR_NOT_FOUND || hr < 0 || adapter.is_null() {
                    break;
                }
                let mut d: Desc1 = std::mem::zeroed();
                // IDXGIAdapter1::GetDesc1 (IUnknown 3 + IDXGIObject 4 + IDXGIAdapter 3)
                if method::<GetDesc1>(adapter, 10)(adapter, &mut d) >= 0 {
                    let n = d.description.iter().position(|&c| c == 0).unwrap_or(d.description.len());
                    let software = d.flags & DXGI_ADAPTER_FLAG_SOFTWARE != 0;
                    // IDXGIAdapter::CheckInterfaceSupport (IUnknown 3 + IDXGIObject 4 + 2): the driver's version
                    let mut v = 0i64;
                    let driver = if method::<CheckInterfaceSupport>(adapter, 9)(adapter, &IID_IDXGI_DEVICE, &mut v) >= 0 {
                        format!("{}.{}.{}.{}", v >> 48 & 0xffff, v >> 32 & 0xffff, v >> 16 & 0xffff, v & 0xffff)
                    } else {
                        String::new()
                    };
                    out.push(Adapter {
                        name: String::from_utf16_lossy(&d.description[..n]).trim().to_string(),
                        vendor: d.vendor,
                        device: d.device,
                        driver,
                        software,
                    });
                }
                release(adapter);
            }
            release(factory);
            Ok(out)
        }
    }
}

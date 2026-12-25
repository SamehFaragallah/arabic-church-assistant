//! The acceptance robot (21 Dec 2026). It runs on a hidden Windows desktop (crates/shell/examples/hidden.rs starts it
//! there), starts the program under test on the same desktop, and takes commands on 127.0.0.1:<ctl> (HTTP GET, one at a
//! time): the program's windows, their pictures (PrintWindow), clicks, the wheel, keys and typed text (window messages
//! posted the way winit reads them, with the hook of src/lib.rs in the program's window thread), the close button.
//! The flows themselves: crates/qa/flows.sh (the command to run them is at its top).
//!
//!   qa --ctl 5381 --shots <folder> [--out <file>] -- <program> [arguments…]
//!
//! Commands (x, y in the window's own units as iced lays it out: physical pixels / its scale):
//!   /windows                                   the program's visible top-level windows
//!   /snap?w=console&name=a[&crop=x,y,w,h][&scale=0.5]   its picture into <shots>/<name>.png
//!   /click?w=..&x=..&y=..[&mods=shift|ctrl]    /move?w=..&x=..&y=..    /wheel?w=..&x=..&y=..&d=1 (one notch down; -1 up)
//!   /down?w=..&x=..&y=..   /up?w=..&x=..&y=.. (the button held and let go: a drag is /down, /move …, /up)
//!   /hand?w=..&x=..&y=..&x2=..&y2=..&ms=3000&hz=125[&under=1]   a drag by a hand, to and fro between the two: the mouse
//!     tells its place that many times a second, and as with a real one a window that is busy hears of the last place only.
//!     How often each window was drawn meanwhile, and the longest it waited. The window is over the others (under=1: not)
//!   /key?w=..&k=enter|esc|backspace|tab|left|right|up|down|home|end|delete|f2|f11|<one character>[&mods=ctrl|shift]
//!   /type?w=..&t=<text>                        each character as WM_KEYDOWN + WM_CHAR + WM_KEYUP
//!   /place?w=..&x=..&y=..&width=..&height=.. (physical pixels of all the screens, as a hand moves it: onto a screen with
//!     another scaling, too)   /show?w=..&how=max|normal   /maximize?w=.. (its maximize button)
//!   /focus?w=..  /close?w=.. (WM_CLOSE, as its close button)  /pixel?w=..&x=..&y=..  /alive  /quit
//! w: console (the main window), display, settings, or a part of a window's title.
#[cfg(not(windows))]
fn main() {
    eprintln!("qa: Windows only");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    std::process::exit(win::main());
}

#[cfg(windows)]
mod win {
    use serde_json::{Value, json};
    use std::collections::{HashMap, HashSet};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::ptr::null_mut;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Storage::Xps::PrintWindow;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::Threading::{OpenThread, ResumeThread, SuspendThread, THREAD_SUSPEND_RESUME};
    use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const MK_LBUTTON: usize = 1;
    const MK_SHIFT: usize = 4;
    const MK_CONTROL: usize = 8;
    const TITLE: &str = "Arabic Church Assistant";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    #[derive(Clone)]
    struct Win {
        h: HWND,
        tid: u32,
        title: String,
        rect: RECT,
        cw: i32,
        ch: i32,
        dpi: u32,
    }
    impl Win {
        fn scale(&self) -> f64 {
            self.dpi as f64 / 96.0
        }
        fn phys(&self, x: f64, y: f64) -> (i32, i32) {
            ((x * self.scale()).round() as i32, (y * self.scale()).round() as i32)
        }
        fn json(&self) -> Value {
            let r = self.rect;
            json!({ "hwnd": self.h as isize, "title": self.title, "rect": [r.left, r.top, r.right - r.left, r.bottom - r.top],
                "client": [self.cw, self.ch], "scale": self.scale(), "size": [(self.cw as f64 / self.scale()).round(), (self.ch as f64 / self.scale()).round()],
                "iconic": unsafe { IsIconic(self.h) } != 0 })
        }
    }

    struct Found {
        pid: u32,
        list: Vec<Win>,
    }
    unsafe extern "system" fn each(h: HWND, data: LPARAM) -> windows_sys::core::BOOL {
        let f = unsafe { &mut *(data as *mut Found) };
        let mut pid = 0u32;
        let tid = unsafe { GetWindowThreadProcessId(h, &mut pid) };
        if pid != f.pid || unsafe { IsWindowVisible(h) } == 0 {
            return 1;
        }
        let mut t = [0u16; 256];
        let n = unsafe { GetWindowTextW(h, t.as_mut_ptr(), 256) };
        let (mut r, mut c): (RECT, RECT) = unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
        unsafe {
            GetWindowRect(h, &mut r);
            GetClientRect(h, &mut c);
        }
        let dpi = unsafe { GetDpiForWindow(h) };
        let title = String::from_utf16_lossy(&t[..n.max(0) as usize]);
        f.list.push(Win { h, tid, title, rect: r, cw: c.right - c.left, ch: c.bottom - c.top, dpi: if dpi == 0 { 96 } else { dpi } });
        1
    }
    fn windows(pid: u32) -> Vec<Win> {
        let mut f = Found { pid, list: vec![] };
        unsafe { EnumWindows(Some(each), &mut f as *mut Found as LPARAM) };
        f.list
    }
    fn pick(pid: u32, w: &str) -> Option<Win> {
        let list = windows(pid);
        let area = |x: &Win| x.cw as i64 * x.ch as i64;
        match w {
            "" | "console" => list.into_iter().filter(|x| x.title == TITLE).max_by_key(area),
            "display" => list.into_iter().find(|x| x.title.contains("Display")),
            "settings" => list.into_iter().find(|x| x.title.contains("Settings")),
            other => list.into_iter().find(|x| x.title.contains(other)),
        }
    }

    /// the window's own picture (PW_CLIENTONLY | PW_RENDERFULLCONTENT), as crates/shell's print_window
    fn picture(w: &Win) -> Option<image::RgbaImage> {
        let (cw, ch) = (w.cw, w.ch);
        if cw <= 0 || ch <= 0 {
            return None;
        }
        unsafe {
            let screen = GetDC(null_mut());
            let mem = CreateCompatibleDC(screen);
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            (bi.bmiHeader.biWidth, bi.bmiHeader.biHeight, bi.bmiHeader.biPlanes, bi.bmiHeader.biBitCount) = (cw, -ch, 1, 32);
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut std::ffi::c_void = null_mut();
            let bmp = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let mut out = None;
            if !bmp.is_null() && !bits.is_null() {
                let old = SelectObject(mem, bmp as HGDIOBJ);
                if PrintWindow(w.h, mem, 1 | 2) != 0 {
                    let n = (cw * ch) as usize * 4;
                    let mut px = std::slice::from_raw_parts(bits as *const u8, n).to_vec();
                    for p in px.chunks_exact_mut(4) {
                        p.swap(0, 2);
                        p[3] = 255;
                    }
                    out = image::RgbaImage::from_raw(cw as u32, ch as u32, px);
                }
                SelectObject(mem, old);
                DeleteObject(bmp as HGDIOBJ);
            }
            DeleteDC(mem);
            ReleaseDC(null_mut(), screen);
            out
        }
    }

    /// messages posted while the window's thread is held, so they are read together in this order (winit looks ahead for
    /// the WM_CHAR of a WM_KEYDOWN)
    fn batch(w: &Win, msgs: &[(u32, usize, isize)]) {
        unsafe {
            let th = OpenThread(THREAD_SUSPEND_RESUME, 0, w.tid);
            if !th.is_null() {
                SuspendThread(th);
            }
            for &(m, wp, lp) in msgs {
                PostMessageW(w.h, m, wp, lp);
            }
            if !th.is_null() {
                ResumeThread(th);
                CloseHandle(th);
            }
        }
    }
    fn lp(x: i32, y: i32) -> isize {
        (((y as u16 as u32) << 16) | (x as u16 as u32)) as isize
    }

    struct Robot {
        pid: u32,
        shots: PathBuf,
        mods_msg: u32,
        hook: windows_sys::Win32::UI::WindowsAndMessaging::HOOKPROC,
        /// (counts the paints that are sent at once)
        hook2: windows_sys::Win32::UI::WindowsAndMessaging::HOOKPROC,
        hmod: HMODULE,
        hooked: HashSet<u32>,
        log: std::fs::File,
    }
    impl Robot {
        fn note(&mut self, s: &str) {
            let _ = writeln!(self.log, "{:.3} {s}", now());
        }
        /// the hook in the window's thread, once (it is loaded there the next time the thread reads a message)
        fn hooked(&mut self, w: &Win) -> bool {
            if self.hooked.contains(&w.tid) {
                return true;
            }
            if self.hook.is_none() || self.hmod.is_null() {
                return false;
            }
            let hh = unsafe { SetWindowsHookExW(WH_GETMESSAGE, self.hook, self.hmod as HINSTANCE, w.tid) };
            if hh.is_null() {
                let e = unsafe { GetLastError() };
                self.note(&format!("SetWindowsHookExW failed ({e})"));
                return false;
            }
            unsafe { SetWindowsHookExW(WH_CALLWNDPROC, self.hook2, self.hmod as HINSTANCE, w.tid) };
            self.hooked.insert(w.tid);
            unsafe { PostMessageW(w.h, WM_NULL, 0, 0) };
            std::thread::sleep(Duration::from_millis(200));
            self.note(&format!("hook set on thread {}", w.tid));
            true
        }
        fn mods(q: &HashMap<String, String>) -> usize {
            let m = q.get("mods").map(String::as_str).unwrap_or("");
            (if m.contains("shift") { 1 } else { 0 }) | (if m.contains("ctrl") { 2 } else { 0 })
        }
        fn click(&mut self, w: &Win, x: f64, y: f64, mods: usize, double: bool) {
            self.hooked(w);
            let (px, py) = w.phys(x, y);
            let l = lp(px, py);
            let mk = (if mods & 1 != 0 { MK_SHIFT } else { 0 }) | (if mods & 2 != 0 { MK_CONTROL } else { 0 });
            // a modifier goes down first, on its own: winit tells iced of it at a cursor move, and the console reads it
            // from its event subscription, which comes after the click's own message when both are in one batch
            if mods != 0 {
                batch(w, &[(self.mods_msg, mods, 0), (WM_MOUSEMOVE, mk, lp(px - 1, py))]);
                std::thread::sleep(Duration::from_millis(250));
            }
            let mut v = vec![(WM_MOUSEMOVE, mk, l)];
            for _ in 0..if double { 2 } else { 1 } {
                v.push((WM_LBUTTONDOWN, mk | MK_LBUTTON, l));
                v.push((WM_LBUTTONUP, mk, l));
            }
            batch(w, &v);
            if mods != 0 {
                std::thread::sleep(Duration::from_millis(250));
                batch(w, &[(self.mods_msg, 0, 0), (WM_MOUSEMOVE, 0, lp(px + 1, py))]);
            }
        }
        fn hand(&mut self, w: &Win, from: (f64, f64), to: (f64, f64), ms: f64, hz: f64, over: bool) -> Value {
            self.hooked(w);
            let count = |h: HWND, name: &str| unsafe { GetPropW(h, wide(name).as_ptr()) as usize };
            if over {
                // (at the top of the ordinary windows, as the one a person works in)
                let f = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                unsafe {
                    SetWindowPos(w.h, HWND_TOPMOST, 0, 0, 0, 0, f);
                    SetWindowPos(w.h, HWND_NOTOPMOST, 0, 0, 0, 0, f);
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            let (x, y) = w.phys(from.0, from.1);
            batch(w, &[(WM_MOUSEMOVE, 0, lp(x, y)), (WM_LBUTTONDOWN, MK_LBUTTON, lp(x, y))]);
            std::thread::sleep(Duration::from_millis(100));
            let all: Vec<Win> = windows(self.pid);
            let mut seen: Vec<(usize, usize, Instant, f64)> = all.iter().map(|w| { let n = count(w.h, "aca-qa-paints"); (n, n, Instant::now(), 0.0) }).collect();
            let (started, mut last, mut sent, mut told) = (Instant::now(), Instant::now(), 0usize, 0usize);
            let read = count(w.h, "aca-qa-moves");
            while started.elapsed().as_secs_f64() * 1000.0 < ms {
                if last.elapsed().as_secs_f64() >= 1.0 / hz {
                    last = Instant::now();
                    told += 1;
                    if count(w.h, "aca-qa-moves") >= sent {
                        // (to and fro, a second each way)
                        let t = started.elapsed().as_secs_f64() % 2.0;
                        let k = if t < 1.0 { t } else { 2.0 - t };
                        let (x, y) = w.phys(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
                        sent = count(w.h, "aca-qa-moves") + 1;
                        unsafe { PostMessageW(w.h, WM_MOUSEMOVE, MK_LBUTTON, lp(x, y)) };
                    }
                }
                for (w, s) in all.iter().zip(seen.iter_mut()) {
                    let n = count(w.h, "aca-qa-paints");
                    if n != s.1 {
                        (s.1, s.3, s.2) = (n, s.3.max(s.2.elapsed().as_secs_f64()), Instant::now());
                    }
                }
                std::thread::sleep(Duration::from_micros(500));
            }
            let secs = started.elapsed().as_secs_f64();
            let read = count(w.h, "aca-qa-moves") - read;
            let drawn: Vec<Value> = all.iter().zip(&seen).map(|(w, s)| json!({ "title": w.title, "a second": ((s.1 - s.0) as f64 / secs * 10.0).round() / 10.0,
                "longest wait ms": (s.3.max(s.2.elapsed().as_secs_f64()) * 1000.0).round() })).collect();
            let (x, y) = w.phys(to.0, to.1);
            batch(w, &[(WM_MOUSEMOVE, MK_LBUTTON, lp(x, y)), (WM_LBUTTONUP, 0, lp(x, y))]);
            json!({ "ok": true, "seconds": (secs * 10.0).round() / 10.0, "the mouse moved": told, "heard": read, "drawn": drawn })
        }
        fn key(&mut self, w: &Win, k: &str, mods: usize) -> Result<(), String> {
            self.hooked(w);
            let named: Option<(u16, bool)> = match k {
                "enter" => Some((VK_RETURN, false)),
                "esc" | "escape" => Some((VK_ESCAPE, false)),
                "backspace" => Some((VK_BACK, false)),
                "tab" => Some((VK_TAB, false)),
                "space" => Some((VK_SPACE, false)),
                "left" => Some((VK_LEFT, true)),
                "right" => Some((VK_RIGHT, true)),
                "up" => Some((VK_UP, true)),
                "down" => Some((VK_DOWN, true)),
                "home" => Some((VK_HOME, true)),
                "end" => Some((VK_END, true)),
                "delete" => Some((VK_DELETE, true)),
                "f2" => Some((VK_F2, false)),
                "f11" => Some((VK_F11, false)),
                _ => None,
            };
            let (vk, ext, ch) = match named {
                Some((vk, ext)) => (vk, ext, None),
                None => {
                    let mut it = k.chars();
                    let (Some(c), None) = (it.next(), it.next()) else { return Err(format!("unknown key {k:?}")) };
                    let vk = if c.is_ascii() { (unsafe { VkKeyScanW(c as u16) } & 0xff) as u16 } else { VK_PACKET };
                    (if vk == 0xff { VK_PACKET } else { vk }, false, Some(c))
                }
            };
            let sc = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as isize;
            let down = 1 | (sc << 16) | if ext { 1 << 24 } else { 0 };
            let up = down | (1 << 30) | (1 << 31);
            let mut v = vec![];
            if mods != 0 {
                v.push((self.mods_msg, mods, 0));
            }
            v.push((WM_KEYDOWN, vk as usize, down));
            if let (Some(c), false) = (ch, mods & 2 != 0) {
                let mut b = [0u16; 2];
                for u in c.encode_utf16(&mut b) {
                    v.push((WM_CHAR, *u as usize, down));
                }
            }
            v.push((WM_KEYUP, vk as usize, up));
            if mods != 0 {
                v.push((self.mods_msg, 0, 0));
            }
            batch(w, &v);
            Ok(())
        }

        fn run(&mut self, path: &str, q: &HashMap<String, String>) -> Result<Value, String> {
            let num = |k: &str| q.get(k).and_then(|v| v.parse::<f64>().ok()).ok_or(format!("{k}?"));
            let want = q.get("w").cloned().unwrap_or_default();
            let win = || pick(self.pid, &want).ok_or(format!("no window {want:?}"));
            match path {
                "/alive" => Ok(json!({ "ok": true })),
                "/windows" => Ok(json!({ "windows": windows(self.pid).iter().map(Win::json).collect::<Vec<_>>() })),
                "/snap" => {
                    let w = win()?;
                    let mut img = picture(&w).ok_or("PrintWindow gave nothing")?;
                    if let Some(c) = q.get("crop") {
                        let v: Vec<f64> = c.split(',').filter_map(|x| x.parse().ok()).collect();
                        if v.len() == 4 {
                            let s = w.scale();
                            let (x, y) = ((v[0] * s) as u32, (v[1] * s) as u32);
                            let (cw, ch) = (((v[2] * s) as u32).min(img.width().saturating_sub(x)), ((v[3] * s) as u32).min(img.height().saturating_sub(y)));
                            img = image::imageops::crop_imm(&img, x, y, cw.max(1), ch.max(1)).to_image();
                        }
                    }
                    if let Some(s) = q.get("scale").and_then(|v| v.parse::<f64>().ok()).filter(|s| *s > 0.0 && *s < 1.0) {
                        let (nw, nh) = (((img.width() as f64) * s) as u32, ((img.height() as f64) * s) as u32);
                        img = image::imageops::resize(&img, nw.max(1), nh.max(1), image::imageops::FilterType::Triangle);
                    }
                    let first = img.get_pixel(0, 0).0;
                    let blank = img.pixels().all(|p| p.0 == first);
                    let name = q.get("name").cloned().unwrap_or_else(|| "snap".into());
                    let file = self.shots.join(format!("{name}.png"));
                    img.save(&file).map_err(|e| e.to_string())?;
                    Ok(json!({ "file": file.display().to_string(), "w": img.width(), "h": img.height(), "blank": blank, "window": w.json() }))
                }
                "/pixel" => {
                    let w = win()?;
                    let img = picture(&w).ok_or("PrintWindow gave nothing")?;
                    let (x, y) = w.phys(num("x")?, num("y")?);
                    let p = img.get_pixel((x.max(0) as u32).min(img.width() - 1), (y.max(0) as u32).min(img.height() - 1)).0;
                    Ok(json!({ "rgb": [p[0], p[1], p[2]] }))
                }
                "/click" | "/dbl" => {
                    let w = win()?;
                    self.click(&w, num("x")?, num("y")?, Self::mods(q), path == "/dbl");
                    Ok(json!({ "ok": true }))
                }
                "/move" | "/down" | "/up" => {
                    let w = win()?;
                    self.hooked(&w);
                    let (x, y) = w.phys(num("x")?, num("y")?);
                    let mut v = vec![(WM_MOUSEMOVE, 0, lp(x, y))];
                    match path {
                        "/down" => v.push((WM_LBUTTONDOWN, MK_LBUTTON, lp(x, y))),
                        "/up" => v.push((WM_LBUTTONUP, 0, lp(x, y))),
                        _ => {}
                    }
                    batch(&w, &v);
                    Ok(json!({ "ok": true }))
                }
                "/hand" => {
                    let w = win()?;
                    Ok(self.hand(&w, (num("x")?, num("y")?), (num("x2")?, num("y2")?), num("ms").unwrap_or(3000.0), num("hz").unwrap_or(125.0).max(1.0), !q.contains_key("under")))
                }
                "/wheel" => {
                    let w = win()?;
                    self.hooked(&w);
                    let (x, y) = w.phys(num("x")?, num("y")?);
                    let mut pt = POINT { x, y };
                    unsafe { ClientToScreen(w.h, &mut pt) };
                    let d = (-num("d")? * 120.0) as i16;
                    batch(&w, &[(WM_MOUSEMOVE, 0, lp(x, y)), (WM_MOUSEWHEEL, (d as u16 as usize) << 16, lp(pt.x, pt.y))]);
                    Ok(json!({ "ok": true }))
                }
                "/key" => {
                    let w = win()?;
                    self.key(&w, q.get("k").map(String::as_str).unwrap_or(""), Self::mods(q))?;
                    Ok(json!({ "ok": true }))
                }
                "/type" => {
                    let w = win()?;
                    let t = q.get("t").cloned().unwrap_or_default();
                    for c in t.chars() {
                        self.key(&w, &c.to_string(), 0)?;
                        std::thread::sleep(Duration::from_millis(4));
                    }
                    Ok(json!({ "ok": true, "chars": t.chars().count() }))
                }
                "/place" => {
                    let w = win()?;
                    let (x, y, cx, cy) = (num("x")? as i32, num("y")? as i32, num("width")? as i32, num("height")? as i32);
                    let ok = unsafe { SetWindowPos(w.h, null_mut(), x, y, cx, cy, SWP_NOZORDER | SWP_NOACTIVATE) } != 0;
                    std::thread::sleep(Duration::from_millis(400));
                    let now = win()?;
                    Ok(json!({ "ok": ok, "window": now.json() }))
                }
                "/maximize" => {
                    // (what its maximize button sends)
                    let w = pick(self.pid, q.get("w").map_or("", String::as_str)).ok_or("no such window")?;
                    unsafe { PostMessageW(w.h, WM_SYSCOMMAND, SC_MAXIMIZE as usize, 0) };
                    Ok(json!({ "ok": true }))
                }
                "/show" => {
                    let w = win()?;
                    unsafe { ShowWindowAsync(w.h, if q.get("how").map(String::as_str) == Some("max") { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE }) };
                    std::thread::sleep(Duration::from_millis(400));
                    let now = win()?;
                    Ok(json!({ "ok": true, "window": now.json() }))
                }
                "/focus" => {
                    let w = win()?;
                    self.hooked(&w);
                    batch(&w, &[(WM_SETFOCUS, 0, 0)]);
                    Ok(json!({ "ok": true }))
                }
                "/close" => {
                    let w = win()?;
                    unsafe { PostMessageW(w.h, WM_CLOSE, 0, 0) };
                    Ok(json!({ "ok": true }))
                }
                _ => Err(format!("unknown command {path}")),
            }
        }
    }

    fn now() -> f64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
    }
    fn decode(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'+' => out.push(b' '),
                b'%' if i + 2 < b.len() => {
                    match std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()).ok_or(()) {
                        Ok(v) => {
                            out.push(v);
                            i += 2;
                        }
                        Err(_) => out.push(b'%'),
                    }
                }
                c => out.push(c),
            }
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }
    fn request(s: &mut TcpStream) -> Option<(String, HashMap<String, String>)> {
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 65536 {
            let n = s.read(&mut chunk).ok()?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        let text = String::from_utf8_lossy(&buf);
        let target = text.lines().next()?.split(' ').nth(1)?.to_string();
        let (path, query) = target.split_once('?').unwrap_or((&target, ""));
        let q = query.split('&').filter(|p| !p.is_empty()).filter_map(|p| p.split_once('=').map(|(k, v)| (decode(k), decode(v)))).collect();
        Some((path.to_string(), q))
    }
    fn answer(s: &mut TcpStream, code: u16, body: &Value) {
        let b = body.to_string();
        let _ = write!(s, "HTTP/1.1 {code} OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len());
    }

    pub fn main() -> i32 {
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let args: Vec<String> = std::env::args().skip(1).collect();
        let Some(split) = args.iter().position(|a| a == "--") else {
            eprintln!("qa --ctl <port> --shots <folder> [--out <file>] -- <program> [arguments…]");
            return 2;
        };
        let (opts, prog) = (&args[..split], &args[split + 1..]);
        let (mut ctl, mut shots, mut out) = (5381u16, PathBuf::from("shots"), None::<PathBuf>);
        let mut it = opts.iter();
        while let Some(k) = it.next() {
            let v = it.next().cloned().unwrap_or_default();
            match k.as_str() {
                "--ctl" => ctl = v.parse().unwrap_or(5381),
                "--shots" => shots = PathBuf::from(v),
                "--out" => out = Some(PathBuf::from(v)),
                _ => {
                    eprintln!("qa: unknown option {k}");
                    return 2;
                }
            }
        }
        let Some(exe) = prog.first() else {
            eprintln!("qa: no program");
            return 2;
        };
        let _ = std::fs::create_dir_all(&shots);
        let log = match std::fs::OpenOptions::new().create(true).append(true).open(shots.join("qa-robot.log")) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("qa: log: {e}");
                return 2;
            }
        };
        // the hook library beside this program (aca_qa.dll)
        let dll = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("aca_qa.dll"))).unwrap_or_default();
        let hmod = unsafe { LoadLibraryW(wide(&dll.display().to_string()).as_ptr()) };
        let named = |n: &std::ffi::CStr| {
            if hmod.is_null() { None } else { unsafe { std::mem::transmute::<FARPROC, HOOKPROC>(GetProcAddress(hmod, n.as_ptr() as *const u8)) } }
        };
        let (hook, hook2) = (named(c"qa_getmsg"), named(c"qa_callwnd"));
        // (without it no click arrives, and every answer still said ok: two runs of 22 Dec 2026 meant nothing)
        if hook.is_none() {
            eprintln!("qa: {} is not there (build with: cargo build -p aca-qa, without --bins): no click would arrive", dll.display());
            return 3;
        }
        let listener = match TcpListener::bind(("127.0.0.1", ctl)) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("qa: 127.0.0.1:{ctl}: {e}");
                return 3;
            }
        };
        let _ = listener.set_nonblocking(true);
        let mut cmd = Command::new(exe);
        cmd.args(&prog[1..]).stdin(Stdio::null());
        if let Some(o) = &out {
            if let (Ok(a), Ok(b)) = (std::fs::File::create(o), std::fs::OpenOptions::new().append(true).open(o)) {
                cmd.stdout(a).stderr(b);
            }
        }
        let mut child: Child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("qa: could not start {exe}: {e}");
                return 3;
            }
        };
        let mods_msg = unsafe { RegisterWindowMessageW(wide("aca-qa-mods").as_ptr()) };
        let mut r = Robot { pid: child.id(), shots, mods_msg, hook, hook2, hmod, hooked: HashSet::new(), log };
        r.note(&format!("started {exe} (pid {}), control on 127.0.0.1:{ctl}, hook {}", child.id(), if hook.is_some() { "loaded" } else { "MISSING" }));
        eprintln!("qa: started the program (pid {}); commands on 127.0.0.1:{ctl}", child.id());
        let started = Instant::now();
        let mut quitting: Option<Instant> = None;
        loop {
            if let Ok(Some(st)) = child.try_wait() {
                r.note(&format!("the program ended: {st}"));
                eprintln!("qa: the program ended ({st}) after {:.1} s", started.elapsed().as_secs_f64());
                return if quitting.is_some() { 0 } else { 4 };
            }
            if let Some(t) = quitting {
                if t.elapsed() > Duration::from_secs(25) {
                    r.note("the program did not end within 25 s of /quit: ended by the robot");
                    let _ = child.kill();
                    let _ = child.wait();
                    return 5;
                }
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            match listener.accept() {
                Ok((mut s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let Some((path, q)) = request(&mut s) else { continue };
                    if path == "/quit" {
                        answer(&mut s, 200, &json!({ "ok": true }));
                        r.note("quit asked: waiting for the program to end");
                        quitting = Some(Instant::now());
                        continue;
                    }
                    let t = Instant::now();
                    let res = r.run(&path, &q);
                    let line = format!("{path} {q:?} -> {} ({} ms)", match &res { Ok(v) => v.to_string(), Err(e) => format!("ERROR {e}") }, t.elapsed().as_millis());
                    r.note(&line.chars().take(600).collect::<String>());
                    match res {
                        Ok(v) => answer(&mut s, 200, &v),
                        Err(e) => answer(&mut s, 400, &json!({ "error": e })),
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => {
                    r.note(&format!("accept: {e}"));
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
}

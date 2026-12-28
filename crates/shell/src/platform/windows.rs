//! Windows: the screens (EnumDisplayMonitors + the monitors' own names and lasting ids from the display configuration),
//! windows placed in physical pixels, DisplaySwitch, SetThreadExecutionState, the common file dialogs, the clipboard,
//! ShellExecute, MessageBox, the tray (Shell_NotifyIcon on a thread of its own) and sleep notices.
use super::{Pick, Platform, SaveAs, Tray};
use crate::rules::{NativeBox, Rect, Screen, TrayItem, TrayMenu, Win};
use raw_window_handle::RawWindowHandle;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, OnceLock};
use windows_sys::Win32::Devices::Display::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DWMWA_BORDER_COLOR,
    DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties,
};
use windows_sys::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows_sys::core::GUID;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
fn from_wide(w: &[u16]) -> String {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..n])
}
fn rect(r: &RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}
fn hwnd_of(w: RawWindowHandle) -> Option<HWND> {
    match w {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}
/// FNV-1a: a lasting number for a monitor's device path (settings.displayId keeps it)
fn fnv(s: &str) -> i64 {
    let mut h: u32 = 0x811c9dc5;
    for b in s.to_lowercase().bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h as i64
}

#[derive(Default)]
pub struct Windows {
    awake: Mutex<bool>,
}

/// "\\.\DISPLAY1" -> (the monitor's own name, its device path), from the display configuration
fn monitor_names() -> HashMap<String, (String, String)> {
    let mut out = HashMap::new();
    unsafe {
        let (mut np, mut nm) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != ERROR_SUCCESS {
            return out;
        }
        let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = vec![std::mem::zeroed(); np as usize];
        let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = vec![std::mem::zeroed(); nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), null_mut()) != ERROR_SUCCESS {
            return out;
        }
        for p in paths.iter().take(np as usize) {
            let mut src: DISPLAYCONFIG_SOURCE_DEVICE_NAME = std::mem::zeroed();
            src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            src.header.size = std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            src.header.adapterId = p.sourceInfo.adapterId;
            src.header.id = p.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0 {
                continue;
            }
            let mut tgt: DISPLAYCONFIG_TARGET_DEVICE_NAME = std::mem::zeroed();
            tgt.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            tgt.header.size = std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
            tgt.header.adapterId = p.targetInfo.adapterId;
            tgt.header.id = p.targetInfo.id;
            if DisplayConfigGetDeviceInfo(&mut tgt.header) != 0 {
                continue;
            }
            // (Duplicate: two monitors on one source; the first keeps the name)
            out.entry(from_wide(&src.viewGdiDeviceName)).or_insert((from_wide(&tgt.monitorFriendlyDeviceName), from_wide(&tgt.monitorDevicePath)));
        }
    }
    out
}

unsafe extern "system" fn each_monitor(m: HMONITOR, _dc: HDC, _r: *mut RECT, data: LPARAM) -> windows_sys::core::BOOL {
    let list = unsafe { &mut *(data as *mut Vec<(MONITORINFOEXW, f64)>) };
    let mut mi: MONITORINFOEXW = unsafe { std::mem::zeroed() };
    mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(m, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO) } != 0 {
        let (mut x, mut y) = (96u32, 96u32);
        let dpi = if unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) } == 0 { x } else { 96 };
        list.push((mi, dpi as f64 / 96.0));
    }
    1
}

impl Platform for Windows {
    fn name(&self) -> &'static str {
        "win32"
    }
    fn screens(&self) -> Vec<Screen> {
        let mut list: Vec<(MONITORINFOEXW, f64)> = Vec::new();
        unsafe {
            EnumDisplayMonitors(null_mut(), null(), Some(each_monitor), &mut list as *mut _ as LPARAM);
        }
        let names = monitor_names();
        list.into_iter()
            .map(|(mi, scale)| {
                let dev = from_wide(&mi.szDevice);
                let (name, path) = names.get(&dev).cloned().unwrap_or_default();
                Screen {
                    id: fnv(if path.is_empty() { &dev } else { &path }),
                    name,
                    bounds: rect(&mi.monitorInfo.rcMonitor),
                    work_area: rect(&mi.monitorInfo.rcWork),
                    scale,
                    dip: scale,
                    primary: mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                }
            })
            .collect()
    }
    fn place(&self, window: RawWindowHandle, r: Rect) -> bool {
        let Some(h) = hwnd_of(window) else { return false };
        unsafe {
            let ok = SetWindowPos(h, null_mut(), r.x, r.y, r.width, r.height, SWP_NOZORDER | SWP_NOACTIVATE) != 0;
            // A window moved onto a screen of another scale is resized by the scale change inside that call
            // (WM_DPICHANGED: the screen number on the 100 % screen came out 200 px, not 300, on the first run of the
            // self-check, 21 Dec 2026): placed again, now on its screen, exactly.
            let mut now: RECT = std::mem::zeroed();
            if ok && GetWindowRect(h, &mut now) != 0 && rect(&now) != r {
                return SetWindowPos(h, null_mut(), r.x, r.y, r.width, r.height, SWP_NOZORDER | SWP_NOACTIVATE) != 0;
            }
            ok
        }
    }
    fn window(&self, window: RawWindowHandle) -> Option<Win> {
        let h = hwnd_of(window)?;
        let mut r: RECT = unsafe { std::mem::zeroed() };
        if unsafe { GetWindowRect(h, &mut r) } == 0 {
            return None;
        }
        let mut c: RECT = unsafe { std::mem::zeroed() };
        let inside = if unsafe { GetClientRect(h, &mut c) } == 0 { (0, 0) } else { (c.right - c.left, c.bottom - c.top) };
        Some(Win { rect: rect(&r), full_screen: false, minimized: unsafe { IsIconic(h) } != 0, maximized: unsafe { IsZoomed(h) } != 0, inside })
    }
    fn display_switch(&self, arg: &str) -> bool {
        use std::os::windows::process::CommandExt;
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        let exe = PathBuf::from(root).join("System32").join("DisplaySwitch.exe");
        // CREATE_NO_WINDOW
        std::process::Command::new(exe).arg(arg).creation_flags(0x0800_0000).spawn().is_ok()
    }
    fn keep_awake(&self, on: bool) {
        let mut a = self.awake.lock().unwrap_or_else(|e| e.into_inner());
        *a = on;
        // (kept while the calling thread lives, until it says otherwise: the program calls it on its interface thread)
        unsafe {
            SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS });
        }
    }
    fn pick(&self, owner: Option<isize>, what: Pick) -> Vec<PathBuf> {
        let (title, filter, many) = match what {
            Pick::Recording => (
                "Test with a recording or video",
                // (what crates\speech reads: symphonia has no WMA, AVI or WMV reader, GAPS.md 3)
                "Audio and video\0*.mp3;*.m4a;*.wav;*.mp4;*.mkv;*.mov;*.aac;*.ogg;*.opus;*.webm;*.flac\0All files\0*.*\0\0",
                false,
            ),
            Pick::Images => ("Add pictures", "Pictures\0*.jpg;*.jpeg;*.png;*.gif;*.webp;*.bmp\0All files\0*.*\0\0", true),
            Pick::Sounds => (
                "Add sounds",
                "Sounds and videos\0*.mp3;*.m4a;*.wma;*.wav;*.flac;*.ogg;*.opus;*.aac;*.aif;*.aiff;*.mp4;*.mkv;*.mov;*.webm;*.m4v;*.3gp;*.avi;*.wmv\0All files\0*.*\0\0",
                true,
            ),
            Pick::SoundSet => ("Import sounds", "All the sounds in one file\0*.zip;sounds.json\0All files\0*.*\0\0", false),
            Pick::SongDb => ("The song database", "Song database\0*.db;*.sqlite;*.sqlite3\0All files\0*.*\0\0", false),
        };
        let (t, f) = (wide(title), filter.encode_utf16().collect::<Vec<u16>>());
        let mut buf = vec![0u16; 65536];
        let mut o: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        o.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = owner.map_or(null_mut(), |h| h as HWND);
        o.lpstrFilter = f.as_ptr();
        o.lpstrFile = buf.as_mut_ptr();
        o.nMaxFile = buf.len() as u32;
        o.lpstrTitle = t.as_ptr();
        o.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | if many { OFN_ALLOWMULTISELECT } else { 0 };
        unsafe {
            CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
            if GetOpenFileNameW(&mut o) == 0 {
                return vec![];
            }
        }
        // one file: its whole path; several: the folder, then each name ("\0" between, "\0\0" at the end)
        let parts: Vec<String> = buf.split(|&c| c == 0).take_while(|p| !p.is_empty()).map(String::from_utf16_lossy).collect();
        match parts.as_slice() {
            [] => vec![],
            [one] => vec![PathBuf::from(one)],
            [dir, names @ ..] => names.iter().map(|n| PathBuf::from(dir).join(n)).collect(),
        }
    }
    fn save_as(&self, owner: Option<isize>, what: SaveAs, name: &str) -> Option<PathBuf> {
        let (title, filter, ext) = match what {
            SaveAs::Text => ("Save as text", "Text\0*.txt\0All files\0*.*\0\0", "txt"),
            SaveAs::Sounds => ("Export the sounds", "All the sounds in one file\0*.zip\0\0", "zip"),
        };
        let mut buf = vec![0u16; 4096];
        for (i, c) in name.encode_utf16().take(4000).enumerate() {
            buf[i] = c;
        }
        let f: Vec<u16> = filter.encode_utf16().collect();
        let (t, ext) = (wide(title), wide(ext));
        let mut o: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        o.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = owner.map_or(null_mut(), |h| h as HWND);
        o.lpstrFilter = f.as_ptr();
        o.lpstrFile = buf.as_mut_ptr();
        o.nMaxFile = buf.len() as u32;
        o.lpstrTitle = t.as_ptr();
        o.lpstrDefExt = ext.as_ptr();
        o.Flags = OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        unsafe {
            CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
            if GetSaveFileNameW(&mut o) == 0 {
                return None;
            }
        }
        Some(from_wide(&buf).into())
    }
    fn clipboard_png(&self) -> Option<Vec<u8>> {
        // CF_DIB -> a BMP file -> PNG
        let dib = unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return None;
            }
            let h = GetClipboardData(8);
            let mut out = None;
            if !h.is_null() {
                let p = GlobalLock(h) as *const u8;
                if !p.is_null() {
                    out = Some(std::slice::from_raw_parts(p, GlobalSize(h)).to_vec());
                    GlobalUnlock(h);
                }
            }
            CloseClipboard();
            out?
        };
        if dib.len() < 40 {
            return None;
        }
        let u32_at = |i: usize| u32::from_le_bytes([dib[i], dib[i + 1], dib[i + 2], dib[i + 3]]);
        let (hdr, bits, comp, used) = (u32_at(0), u16::from_le_bytes([dib[14], dib[15]]) as u32, u32_at(16), u32_at(32));
        let colors = if used != 0 { used } else if bits <= 8 { 1 << bits } else { 0 };
        let masks = if comp == 3 && hdr == 40 { 12 } else { 0 };
        let off = 14 + hdr + masks + colors * 4;
        let mut bmp = Vec::with_capacity(dib.len() + 14);
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&((dib.len() + 14) as u32).to_le_bytes());
        bmp.extend_from_slice(&[0, 0, 0, 0]);
        bmp.extend_from_slice(&off.to_le_bytes());
        bmp.extend_from_slice(&dib);
        let img = image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp).ok()?;
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
        Some(png)
    }
    fn copy_text(&self, text: &str) -> bool {
        let w = wide(text);
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return false;
            }
            EmptyClipboard();
            let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
            let mut ok = false;
            if !h.is_null() {
                let p = GlobalLock(h) as *mut u16;
                if !p.is_null() {
                    std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                    GlobalUnlock(h);
                    // CF_UNICODETEXT: the clipboard owns it now
                    ok = !SetClipboardData(13, h).is_null();
                }
                if !ok {
                    GlobalFree(h);
                }
            }
            CloseClipboard();
            ok
        }
    }
    fn open(&self, target: &str) -> bool {
        let (op, t) = (wide("open"), wide(target));
        unsafe { ShellExecuteW(null_mut(), op.as_ptr(), t.as_ptr(), null(), null(), SW_SHOWNORMAL) as isize > 32 }
    }
    fn ask_quit(&self, owner: Option<isize>, b: &NativeBox) -> usize {
        // (MessageBox has no buttons of our own words: OK is "Quit Arabic Church Assistant")
        let text = wide(&format!("{}\n\n{}", b.message, b.detail));
        let title = wide(b.title);
        let def = if b.default_id == 1 { MB_DEFBUTTON2 } else { MB_DEFBUTTON1 };
        let r = unsafe { MessageBoxW(owner.map_or(null_mut(), |h| h as HWND), text.as_ptr(), title.as_ptr(), MB_OKCANCEL | MB_ICONQUESTION | def) };
        if r == IDOK { 0 } else { 1 }
    }
    fn tray(&self, menu: TrayMenu, on: Arc<dyn Fn(TrayItem) + Send + Sync>) -> Option<Box<dyn Tray>> {
        let shared = Arc::new(Mutex::new(TrayState { menu, on, hwnd: 0 }));
        let s2 = shared.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("aca-tray".into()).spawn(move || tray_thread(s2, tx)).ok()?;
        let hwnd = rx.recv_timeout(std::time::Duration::from_secs(5)).ok()??;
        Some(Box::new(WinTray { shared, hwnd }))
    }
    fn on_sleep(&self, on: Arc<dyn Fn(bool) + Send + Sync>) {
        static SLEEP: OnceLock<Arc<dyn Fn(bool) + Send + Sync>> = OnceLock::new();
        if SLEEP.set(on).is_err() {
            return;
        }
        unsafe extern "system" fn power(_ctx: *const c_void, kind: u32, _setting: *const c_void) -> u32 {
            if let Some(f) = SLEEP.get() {
                match kind {
                    PBT_APMSUSPEND => f(true),
                    PBT_APMRESUMESUSPEND | PBT_APMRESUMEAUTOMATIC => f(false),
                    _ => {}
                }
            }
            0
        }
        // (the parameters stay for as long as the program runs)
        let params: &'static mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS =
            Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(power), Context: null_mut() }));
        let mut handle: *mut c_void = null_mut();
        unsafe {
            PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK, params as *mut _ as HANDLE, &mut handle);
        }
    }
    fn allow_foreground(&self) {
        unsafe {
            AllowSetForegroundWindow(u32::MAX);
        }
    }
    fn keep_from_keyboard(&self, window: RawWindowHandle, on: bool) -> bool {
        hwnd_of(window).is_some_and(|h| keys::keep(h, on))
    }
    fn mirror(&self, source: isize, dest: isize) -> Option<Box<dyn super::Mirror>> {
        let mut id = 0isize;
        let r = unsafe { DwmRegisterThumbnail(dest as HWND, source as HWND, &mut id) };
        (r >= 0 && id != 0).then(|| Box::new(Thumbnail(id)) as Box<dyn super::Mirror>)
    }
    fn double_click_ms(&self) -> u64 {
        unsafe { GetDoubleClickTime() as u64 }
    }
    fn on_kept(&self, on: Arc<dyn Fn(crate::platform::KeptEvent) + Send + Sync>) {
        let _ = keys::ON.set(on);
    }
    fn kept_from_keyboard(&self) -> usize {
        keys::KEPT.load(Ordering::Relaxed)
    }
    fn mark_full_screen(&self, window: RawWindowHandle, on: bool, _own: bool) -> bool {
        hwnd_of(window).is_some_and(|h| taskbar_mark(h, on))
    }
    fn plain_edges(&self, window: RawWindowHandle) {
        let Some(h) = hwnd_of(window) else { return };
        // (Windows 10 knows neither attribute: it says so and nothing changes)
        let (none, square): (u32, i32) = (DWMWA_COLOR_NONE, DWMWCP_DONOTROUND);
        unsafe {
            DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR as u32, &none as *const u32 as *const c_void, 4);
            DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &square as *const i32 as *const c_void, 4);
        }
    }
    fn bring_forward(&self, window: RawWindowHandle) -> bool {
        let Some(h) = hwnd_of(window) else { return false };
        // (no SendInput: winit's focus_window taps Alt to get past Windows' foreground rule, and that tap woke the
        // sleeping screens of the developer's PC, 21 Dec 2026: the "screen drops")
        unsafe {
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            SetForegroundWindow(h);
        }
        true
    }
    fn raise(&self, window: RawWindowHandle) -> bool {
        // (HWND_TOP alone left another window above it on the hidden desktop, 21 Dec 2026: put in the always-on-top
        // band and straight back out, it lands at the top of the ordinary windows; still never activated)
        let f = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        hwnd_of(window).is_some_and(|h| unsafe {
            SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, f);
            SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, f) != 0
        })
    }
    fn seen(&self, window: RawWindowHandle) -> Option<bool> {
        hwnd_of(window).map(|h| unsafe { IsWindowVisible(h) != 0 })
    }
    fn redraw(&self, window: RawWindowHandle) {
        if let Some(h) = hwnd_of(window) {
            unsafe { RedrawWindow(h, null(), null_mut(), RDW_INVALIDATE | RDW_INTERNALPAINT) };
        }
    }
    fn draw_while_moving(&self, long: std::time::Duration) {
        fair::for_now(long);
    }
    fn screen_messages(&self, on: Arc<dyn Fn(String) + Send + Sync>) -> bool {
        static SAID: OnceLock<Arc<dyn Fn(String) + Send + Sync>> = OnceLock::new();
        if SAID.set(on).is_err() {
            return false;
        }
        unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            let say = |m: String| {
                if let Some(f) = SAID.get() {
                    f(m)
                }
            };
            match msg {
                WM_DISPLAYCHANGE => say(format!("WM_DISPLAYCHANGE ({}×{}, {} bits)", lp & 0xffff, (lp >> 16) & 0xffff, wp)),
                WM_SETTINGCHANGE if wp as u32 == SPI_SETWORKAREA => say("WM_SETTINGCHANGE (a work area)".into()),
                _ => {}
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        // a top-level window that is never shown: Windows sends WM_DISPLAYCHANGE to every top-level window (a message-only
        // window, like the tray's, gets no broadcasts)
        std::thread::Builder::new()
            .name("aca-screen-messages".into())
            .spawn(|| unsafe {
                let inst = GetModuleHandleW(null());
                let class = wide("AcaScreenMessages");
                let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: inst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), inst, null());
                if hwnd.is_null() {
                    return;
                }
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })
            .is_ok()
    }
}

/// The desktop's own live picture of a window (the taskbar's), in another window.
struct Thumbnail(isize);
impl super::Mirror for Thumbnail {
    fn show(&self, at: Option<(Rect, Rect)>) {
        let r = |r: Rect| RECT { left: r.x, top: r.y, right: r.x + r.width, bottom: r.y + r.height };
        let (to, from) = at.map_or_else(Default::default, |(a, b)| (a, b));
        let p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_VISIBLE | if at.is_some() { DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY } else { 0 },
            rcDestination: r(to),
            rcSource: r(from),
            opacity: 255,
            fVisible: at.is_some() as i32,
            fSourceClientAreaOnly: 1,
        };
        unsafe { DwmUpdateThumbnailProperties(self.0, &p) };
    }
}
impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe { DwmUnregisterThumbnail(self.0) };
    }
}

// ------------------------------------------------------------------ a window that never takes the keyboard

/// A window hook on the interface thread (WH_CBT) refuses to activate or focus any window marked with the property
/// `AcaKeepFromKeyboard`: winit shows a window with SW_SHOW and makes it full screen without SWP_NOACTIVATE
/// (`window_state.rs:327-337, 406-430`), so the display took the keyboard from the console each time it opened.
mod keys {
    use super::*;
    pub static KEPT: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        static HOOKED: Cell<bool> = const { Cell::new(false) };
    }
    fn prop() -> &'static [u16] {
        static P: OnceLock<Vec<u16>> = OnceLock::new();
        P.get_or_init(|| wide("AcaKeepFromKeyboard"))
    }
    unsafe extern "system" fn cbt(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 && (code as u32 == HCBT_ACTIVATE || code as u32 == HCBT_SETFOCUS) {
            let h = wp as HWND;
            if !h.is_null() && !unsafe { GetPropW(h, prop().as_ptr()) }.is_null() {
                KEPT.fetch_add(1, Ordering::Relaxed);
                // (nonzero: the activation or the focus is refused; the window is still shown, moved and drawn)
                return 1;
            }
        }
        unsafe { CallNextHookEx(null_mut(), code, wp, lp) }
    }
    /// A click on a kept window is not an activation either (MA_NOACTIVATE): the click itself still comes (the
    /// display's double-click). Common Controls 6's subclassing (the program's manifest has it: aca-video needs it).
    pub static ON: OnceLock<Arc<dyn Fn(crate::platform::KeptEvent) + Send + Sync>> = OnceLock::new();
    thread_local! {
        /// the last button press: (time, x, y) on the screen
        static LAST: Cell<Option<(u32, i32, i32)>> = const { Cell::new(None) };
    }
    unsafe extern "system" fn sub(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
        let tell = |e| {
            if let Some(f) = ON.get() {
                f(e)
            }
        };
        match msg {
            WM_MOUSEACTIVATE if kept(h) => return MA_NOACTIVATE as LRESULT,
            // (the double-click seen here, by the system's own time and distance: a window that is never active gets
            // real clicks, 21 Dec 2026: the mouse_area's double-click did not toggle on the real screen)
            WM_LBUTTONDOWN => {
                let (t, mut p) = (unsafe { GetMessageTime() } as u32, POINT { x: (lp & 0xffff) as i16 as i32, y: ((lp >> 16) & 0xffff) as i16 as i32 });
                unsafe { ClientToScreen(h, &mut p) };
                let (dt, dx, dy) = unsafe { (GetDoubleClickTime(), GetSystemMetrics(SM_CXDOUBLECLK), GetSystemMetrics(SM_CYDOUBLECLK)) };
                let double = LAST.with(|l| l.get()).is_some_and(|(t0, x0, y0)| t.wrapping_sub(t0) <= dt && (p.x - x0).abs() <= dx / 2 && (p.y - y0).abs() <= dy / 2);
                LAST.with(|l| l.set(if double { None } else { Some((t, p.x, p.y)) }));
                if double {
                    tell(crate::platform::KeptEvent::DoubleClick);
                    // (the second press is not passed on: iced does not see a double-click of its own)
                    return 0;
                }
            }
            WM_ACTIVATE if kept(h) && ((wp & 0xffff) as u32 == WA_ACTIVE || (wp & 0xffff) as u32 == WA_CLICKACTIVE) => tell(crate::platform::KeptEvent::Activated),
            // (the maximize button, a double-click on the title bar)
            WM_SYSCOMMAND if (wp & 0xfff0) as u32 == SC_MAXIMIZE => {
                tell(crate::platform::KeptEvent::Maximize);
                return 0;
            }
            _ => {}
        }
        unsafe { DefSubclassProc(h, msg, wp, lp) }
    }
    fn kept(h: HWND) -> bool {
        !unsafe { GetPropW(h, prop().as_ptr()) }.is_null()
    }
    /// On the window's own thread (the hook sees that thread's windows only). `on`: kept from the keyboard; else like
    /// any window again (a display that is an ordinary window on the only screen).
    pub fn keep(h: HWND, on: bool) -> bool {
        unsafe {
            if GetWindowThreadProcessId(h, null_mut()) != GetCurrentThreadId() {
                return false;
            }
            // (the subclass stays in both states: the double-click is seen by the window itself, kept or a window;
            // iced's own did not fire for a real double-click, 21 Dec 2026)
            SetWindowSubclass(h, Some(sub), 1, 0);
            if !on {
                RemovePropW(h, prop().as_ptr());
                return true;
            }
            let hooked = HOOKED.with(|c| {
                if !c.get() && !SetWindowsHookExW(WH_CBT, Some(cbt), null_mut(), GetCurrentThreadId()).is_null() {
                    c.set(true);
                }
                c.get()
            });
            SetWindowSubclass(h, Some(sub), 1, 0);
            hooked && SetPropW(h, prop().as_ptr(), 1usize as HANDLE) != 0
        }
    }
}

// ------------------------------------------------------------------ every window drawn while the mouse moves

/// Windows hands out a paint last, when nothing else waits for the thread, and to the window that lies on top. While
/// something is dragged in the console it asks to be drawn again with each move of the mouse, so the display's window
/// under it was not drawn until the mouse rested (24 Dec 2026, the user: "the main screen does not show it until I let
/// go"; measured: 4 s without a draw while the console was drawn 240 times a second). Here, before a move is read, the
/// windows that wait to be drawn are drawn, every 15 ms at most, as long as one of them has something new to show (`until`:
/// a list scrolled in the console is not held up by a display that stays as it is).
mod fair {
    use super::*;
    use std::time::{Duration, Instant};
    const EVERY: Duration = Duration::from_millis(15);
    thread_local! {
        static HOOKED: Cell<bool> = const { Cell::new(false) };
        static UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
        static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
        static DRAWING: Cell<bool> = const { Cell::new(false) };
    }
    unsafe extern "system" fn each(h: HWND, _data: LPARAM) -> windows_sys::core::BOOL {
        // (a window that does not wait for a paint gets none; a web view inside one is another process's)
        unsafe { RedrawWindow(h, null(), null_mut(), RDW_UPDATENOW | RDW_NOCHILDREN) };
        1
    }
    unsafe extern "system" fn read(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 && wp as u32 == PM_REMOVE && lp != 0 {
            let m = unsafe { (*(lp as *const MSG)).message };
            let moves = matches!(m, WM_MOUSEMOVE | WM_INPUT | WM_POINTERUPDATE | WM_TOUCH | WM_MOUSEWHEEL | WM_MOUSEHWHEEL);
            if moves && !DRAWING.get() && UNTIL.get().is_some_and(|u| Instant::now() < u) && LAST.get().is_none_or(|t| t.elapsed() >= EVERY) {
                DRAWING.set(true);
                unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), 0) };
                DRAWING.set(false);
                LAST.set(Some(Instant::now()));
            }
        }
        unsafe { CallNextHookEx(null_mut(), code, wp, lp) }
    }
    /// On the interface thread: for so long from now.
    pub fn for_now(long: Duration) {
        UNTIL.set(Some(Instant::now() + long));
        if !HOOKED.get() {
            HOOKED.set(!unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(read), null_mut(), GetCurrentThreadId()) }.is_null());
        }
    }
}

// ------------------------------------------------------------------ the taskbar told a window fills its screen

const CLSID_TASKBAR_LIST: GUID = GUID::from_u128(0x56FDF344_FD6D_11d0_958A_006097C9A090);
const IID_ITASKBAR_LIST2: GUID = GUID::from_u128(0x602D4995_B13A_429b_A66E_1935E44F4317);
thread_local! {
    static TASKBAR: Cell<*mut c_void> = const { Cell::new(null_mut()) };
}
/// a COM method by its place in the object's table
unsafe fn com<T: Copy>(obj: *mut c_void, index: usize) -> T {
    unsafe {
        let table = *(obj as *const *const usize);
        std::mem::transmute_copy(&*table.add(index))
    }
}
/// ITaskbarList2::MarkFullscreenWindow, as winit does for its own full screen (`window.rs:1463-1496`); the object is
/// made once on this thread (COM: winit has started it on the interface thread; S_FALSE then).
fn taskbar_mark(h: HWND, on: bool) -> bool {
    type HrInit = unsafe extern "system" fn(*mut c_void) -> i32;
    type Mark = unsafe extern "system" fn(*mut c_void, HWND, windows_sys::core::BOOL) -> i32;
    unsafe {
        let mut p = TASKBAR.with(|c| c.get());
        if p.is_null() {
            CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
            let mut out: *mut c_void = null_mut();
            if CoCreateInstance(&CLSID_TASKBAR_LIST, null_mut(), CLSCTX_INPROC_SERVER, &IID_ITASKBAR_LIST2, &mut out) < 0 || out.is_null() {
                return false;
            }
            if com::<HrInit>(out, 3)(out) < 0 {
                return false;
            }
            TASKBAR.with(|c| c.set(out));
            p = out;
        }
        com::<Mark>(p, 8)(p, h, on as i32) >= 0
    }
}

// ------------------------------------------------------------------ the tray, on a thread of its own

const WM_TRAY: u32 = WM_APP + 1;
const WM_TRAY_SET: u32 = WM_APP + 2;

struct TrayState {
    menu: TrayMenu,
    on: Arc<dyn Fn(TrayItem) + Send + Sync>,
    hwnd: isize,
}
static TRAY: OnceLock<Mutex<Option<Arc<Mutex<TrayState>>>>> = OnceLock::new();
fn tray_state() -> Option<Arc<Mutex<TrayState>>> {
    TRAY.get()?.lock().ok()?.clone()
}

struct WinTray {
    shared: Arc<Mutex<TrayState>>,
    hwnd: isize,
}
impl Tray for WinTray {
    fn set(&self, menu: TrayMenu) {
        if let Ok(mut s) = self.shared.lock() {
            s.menu = menu;
        }
        unsafe {
            PostMessageW(self.hwnd as HWND, WM_TRAY_SET, 0, 0);
        }
    }
}
impl Drop for WinTray {
    fn drop(&mut self) {
        unsafe {
            PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
        }
    }
}

/// the app's icon at the tray's size (the .ico's PNG nearest to it)
fn small_icon() -> HICON {
    let ico: &[u8] = include_bytes!("../../assets/icon.ico");
    let want = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let n = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut best: Option<(i32, usize, usize)> = None;
    for i in 0..n {
        let e = 6 + 16 * i;
        if e + 16 > ico.len() {
            break;
        }
        let size = if ico[e] == 0 { 256 } else { ico[e] as i32 };
        let len = u32::from_le_bytes([ico[e + 8], ico[e + 9], ico[e + 10], ico[e + 11]]) as usize;
        let off = u32::from_le_bytes([ico[e + 12], ico[e + 13], ico[e + 14], ico[e + 15]]) as usize;
        let score = if size >= want { size - want } else { 1000 + want - size };
        if off + len <= ico.len() && best.is_none_or(|b| score < b.0) {
            best = Some((score, off, len));
        }
    }
    let Some((_, off, len)) = best else { return null_mut() };
    unsafe { CreateIconFromResourceEx(ico[off..].as_ptr(), len as u32, 1, 0x0003_0000, want, want, LR_DEFAULTCOLOR) }
}

fn notify_data(hwnd: HWND, tip: &str, icon: HICON) -> NOTIFYICONDATAW {
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = 1;
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = WM_TRAY;
    d.hIcon = icon;
    for (i, c) in tip.encode_utf16().take(127).enumerate() {
        d.szTip[i] = c;
    }
    d
}

static ICON: OnceLock<isize> = OnceLock::new();
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

fn tip() -> String {
    tray_state().and_then(|s| s.lock().ok().map(|s| s.menu.tooltip.clone())).unwrap_or_default()
}

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let icon = ICON.get().copied().unwrap_or(0) as HICON;
    match msg {
        WM_TRAY => {
            let ev = (lp & 0xffff) as u32;
            if ev == WM_LBUTTONUP {
                if let Some(s) = tray_state() {
                    let on = s.lock().ok().map(|s| s.on.clone());
                    if let Some(on) = on {
                        on(TrayItem::ShowConsole);
                    }
                }
            } else if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                tray_menu(hwnd);
            }
            0
        }
        WM_TRAY_SET => {
            let d = notify_data(hwnd, &tip(), icon);
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
            0
        }
        WM_CLOSE => {
            let d = notify_data(hwnd, "", icon);
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &d);
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => {
            // Explorer started again: the icon again
            if TASKBAR_CREATED.get().is_some_and(|&m| m != 0 && m == msg) {
                let d = notify_data(hwnd, &tip(), icon);
                unsafe { Shell_NotifyIconW(NIM_ADD, &d) };
                return 0;
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
    }
}

fn tray_menu(hwnd: HWND) {
    let Some(s) = tray_state() else { return };
    let Some((items, on)) = s.lock().ok().map(|s| (s.menu.items.clone(), s.on.clone())) else { return };
    unsafe {
        let m = CreatePopupMenu();
        if m.is_null() {
            return;
        }
        for (i, (item, label)) in items.iter().enumerate() {
            if *item == TrayItem::Separator {
                AppendMenuW(m, MF_SEPARATOR, 0, null());
            } else {
                let w = wide(label);
                AppendMenuW(m, MF_STRING, i + 1, w.as_ptr());
            }
        }
        let mut pt: POINT = std::mem::zeroed();
        GetCursorPos(&mut pt);
        // (the menu closes when clicked elsewhere only if its window is in front)
        SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
        DestroyMenu(m);
        if chosen > 0 {
            if let Some((item, _)) = items.get(chosen as usize - 1) {
                on(*item);
            }
        }
    }
}

fn tray_thread(shared: Arc<Mutex<TrayState>>, ready: std::sync::mpsc::Sender<Option<isize>>) {
    let slot = TRAY.get_or_init(|| Mutex::new(None));
    if let Ok(mut s) = slot.lock() {
        *s = Some(shared.clone());
    }
    unsafe {
        let inst = GetModuleHandleW(null());
        let class = wide("AcaTray");
        let wc = WNDCLASSW { lpfnWndProc: Some(tray_proc), hInstance: inst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), inst, null());
        if hwnd.is_null() {
            let _ = ready.send(None);
            return;
        }
        let _ = TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        let icon = *ICON.get_or_init(|| small_icon() as isize) as HICON;
        if let Ok(mut s) = shared.lock() {
            s.hwnd = hwnd as isize;
        }
        let d = notify_data(hwnd, &tip(), icon);
        Shell_NotifyIconW(NIM_ADD, &d);
        let _ = ready.send(Some(hwnd as isize));
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    if let Ok(mut s) = slot.lock() {
        *s = None;
    }
}

// ------------------------------------------------------------------ the self-check's other window

/// Another program's window over `r` (the self-check: a window Windows puts back on a returning screen), shown without
/// the keyboard, on a thread of its own; its handle.
pub fn stand_in(r: Rect) -> Option<isize> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let inst = GetModuleHandleW(null());
        let class = wide("AcaStandIn");
        let wc = WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: inst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let h = CreateWindowExW(WS_EX_NOACTIVATE, class.as_ptr(), class.as_ptr(), WS_POPUP, r.x, r.y, r.width, r.height, null_mut(), null_mut(), inst, null());
        let _ = tx.send(if h.is_null() { None } else { Some(h as isize) });
        if h.is_null() {
            return;
        }
        ShowWindow(h, SW_SHOWNOACTIVATE);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_CLOSE {
                DestroyWindow(h);
                break;
            }
            DispatchMessageW(&msg);
        }
    });
    rx.recv_timeout(std::time::Duration::from_secs(3)).ok().flatten()
}
/// A window's rectangle and whether it has a title bar (WS_CAPTION), as the system has them (the self-check).
pub fn frame_of(h: isize) -> Option<(Rect, bool)> {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetWindowRect(h as HWND, &mut r) } == 0 {
        return None;
    }
    let style = unsafe { GetWindowLongW(h as HWND, GWL_STYLE) } as u32;
    Some((rect(&r), style & WS_CAPTION == WS_CAPTION))
}
/// Close a window made by `stand_in`.
pub fn close_window(h: isize) {
    unsafe { PostMessageW(h as HWND, WM_CLOSE, 0, 0) };
}
/// Whether window `a` is above window `b` in the desktop's order (None: neither found).
pub fn above(a: isize, b: isize) -> Option<bool> {
    unsafe {
        let mut h = GetTopWindow(null_mut());
        while !h.is_null() {
            if h as isize == a {
                return Some(true);
            }
            if h as isize == b {
                return Some(false);
            }
            h = GetWindow(h, GW_HWNDNEXT);
        }
    }
    None
}

// ------------------------------------------------------------------ a window's children (the self-check)

/// The classes of a window's child windows, in the system's order (the video's view: `WRY_WEBVIEW`, `Chrome_*`).
pub fn child_classes(hwnd: isize) -> Vec<String> {
    unsafe extern "system" fn each(h: HWND, data: LPARAM) -> windows_sys::core::BOOL {
        let list = unsafe { &mut *(data as *mut Vec<String>) };
        let mut buf = [0u16; 128];
        let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32) };
        list.push(String::from_utf16_lossy(&buf[..n.max(0) as usize]));
        1
    }
    let mut out: Vec<String> = Vec::new();
    unsafe { EnumChildWindows(hwnd as HWND, Some(each), &mut out as *mut _ as LPARAM) };
    out
}

// ------------------------------------------------------------------ a window's own picture (the self-check)

/// The same, again and again (the display's for a TV, tv.rs): what it is drawn into is kept from one to the next. BGRX.
#[derive(Default)]
pub struct Grab {
    size: (i32, i32),
    dc: isize,
    bmp: isize,
    bits: usize,
}
impl Grab {
    pub fn take(&mut self, hwnd: isize) -> Option<(u32, u32, &[u8])> {
        use windows_sys::Win32::Storage::Xps::PrintWindow;
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            if GetClientRect(hwnd as HWND, &mut r) == 0 || r.right <= 0 || r.bottom <= 0 {
                return None;
            }
            if self.size != (r.right, r.bottom) {
                self.free();
                let screen = GetDC(null_mut());
                let mut bi: BITMAPINFO = std::mem::zeroed();
                bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                (bi.bmiHeader.biWidth, bi.bmiHeader.biHeight, bi.bmiHeader.biPlanes, bi.bmiHeader.biBitCount) = (r.right, -r.bottom, 1, 32);
                bi.bmiHeader.biCompression = BI_RGB;
                let mut bits: *mut c_void = null_mut();
                let (dc, bmp) = (CreateCompatibleDC(screen), CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0));
                ReleaseDC(null_mut(), screen);
                (self.dc, self.bmp, self.bits) = (dc as isize, bmp as isize, bits as usize);
                if dc.is_null() || bmp.is_null() || bits.is_null() {
                    self.free();
                    return None;
                }
                SelectObject(dc, bmp as HGDIOBJ);
                self.size = (r.right, r.bottom);
            }
            // PW_CLIENTONLY | PW_RENDERFULLCONTENT
            if PrintWindow(hwnd as HWND, self.dc as _, 1 | PW_RENDERFULLCONTENT) == 0 {
                return None;
            }
            Some((r.right as u32, r.bottom as u32, std::slice::from_raw_parts(self.bits as *const u8, (r.right * r.bottom) as usize * 4)))
        }
    }
    fn free(&mut self) {
        unsafe {
            if self.dc != 0 {
                DeleteDC(self.dc as _);
            }
            if self.bmp != 0 {
                DeleteObject(self.bmp as HGDIOBJ);
            }
        }
        (self.size, self.dc, self.bmp, self.bits) = ((0, 0), 0, 0, 0);
    }
}
impl Drop for Grab {
    fn drop(&mut self) {
        self.free();
    }
}

/// A window's client area as the system has it (PrintWindow with full content: what the desktop's compositor holds of
/// it, DirectX content too), RGBA. Independent of iced, so the self-check can compare it with iced's own picture.
/// Call it off the window's own thread (PrintWindow may send it a message).
pub fn print_window(hwnd: isize) -> Option<(u32, u32, Vec<u8>)> {
    use windows_sys::Win32::Storage::Xps::PrintWindow;
    let h = hwnd as HWND;
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetClientRect(h, &mut r) == 0 {
            return None;
        }
        let (w, ht) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || ht <= 0 {
            return None;
        }
        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        (bi.bmiHeader.biWidth, bi.bmiHeader.biHeight, bi.bmiHeader.biPlanes, bi.bmiHeader.biBitCount) = (w, -ht, 1, 32);
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = null_mut();
        let bmp = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut out = None;
        if !bmp.is_null() && !bits.is_null() {
            let old = SelectObject(mem, bmp as HGDIOBJ);
            // PW_CLIENTONLY | PW_RENDERFULLCONTENT
            if PrintWindow(h, mem, 1 | PW_RENDERFULLCONTENT) != 0 {
                let n = (w * ht) as usize * 4;
                let mut px = std::slice::from_raw_parts(bits as *const u8, n).to_vec();
                for p in px.chunks_exact_mut(4) {
                    p.swap(0, 2);
                    p[3] = 255;
                }
                out = Some((w as u32, ht as u32, px));
            }
            SelectObject(mem, old);
            DeleteObject(bmp as HGDIOBJ);
        }
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
        out
    }
}

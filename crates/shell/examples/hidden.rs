//! Real windows nobody sees (21 Dec 2026): a program started on a Windows desktop of its own that is never switched
//! to, so nothing it opens shows on this PC's screens or takes the keyboard. Every run of the real windows by a worker
//! goes through this.
//!
//!   hidden [--seconds 60] [--out <file>] [--snap <seconds>:<folder>]... -- <program> [arguments…]
//!
//! It makes a desktop (CreateDesktopW, a new name each run, never SwitchDesktop), starts the program on it
//! (STARTUPINFOW.lpDesktop) inside a job object that ends every process of its tree when the helper ends, waits at
//! most --seconds (then ends them all: exit code 124), says the program's exit code and whether any process of its
//! tree is still alive after it, and closes the desktop. --out: the program's output into that file (else this one's).
//! --snap: at that many seconds after the start, the desktop's windows (title, class, rect, visible, process) into
//! `<folder>/snap-<seconds>.json`, and each visible window's own content (PrintWindow) as `snap-<seconds>-<n>.png`.
#[cfg(not(windows))]
fn main() {
    eprintln!("hidden: Windows only");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    std::process::exit(win::main());
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::path::PathBuf;
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::StationsAndDesktops::*;
    use windows_sys::Win32::System::Threading::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    /// one argument as the C runtime reads it back
    fn quote(a: &str) -> String {
        if !a.is_empty() && !a.contains([' ', '\t', '"']) {
            return a.to_string();
        }
        let (mut s, mut bs) = (String::from("\""), 0);
        for c in a.chars() {
            match c {
                '\\' => bs += 1,
                '"' => {
                    s.push_str(&"\\".repeat(bs * 2 + 1));
                    s.push('"');
                    bs = 0;
                }
                _ => {
                    s.push_str(&"\\".repeat(bs));
                    s.push(c);
                    bs = 0;
                }
            }
        }
        s.push_str(&"\\".repeat(bs * 2));
        s.push('"');
        s
    }
    fn active(job: HANDLE) -> u32 {
        let mut a: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            QueryInformationJobObject(job, JobObjectBasicAccountingInformation, &mut a as *mut _ as *mut c_void, std::mem::size_of_val(&a) as u32, null_mut())
        };
        if ok != 0 { a.ActiveProcesses } else { 0 }
    }

    struct Found {
        list: Vec<(HWND, u32, String, String, RECT, bool)>,
    }
    unsafe extern "system" fn each(h: HWND, data: LPARAM) -> windows_sys::core::BOOL {
        let f = unsafe { &mut *(data as *mut Found) };
        let (mut t, mut c) = ([0u16; 256], [0u16; 128]);
        let (nt, nc) = unsafe { (GetWindowTextW(h, t.as_mut_ptr(), 256), GetClassNameW(h, c.as_mut_ptr(), 128)) };
        let mut r: RECT = unsafe { std::mem::zeroed() };
        let mut pid = 0u32;
        unsafe {
            GetWindowRect(h, &mut r);
            GetWindowThreadProcessId(h, &mut pid);
        }
        let vis = unsafe { IsWindowVisible(h) } != 0;
        f.list.push((h, pid, String::from_utf16_lossy(&t[..nt.max(0) as usize]), String::from_utf16_lossy(&c[..nc.max(0) as usize]), r, vis));
        1
    }

    /// the desktop's windows and the visible ones' pictures, from a thread moved onto that desktop
    /// --end-session: what Windows does as the user signs out, to every top-level window of the program: asked
    /// (WM_QUERYENDSESSION), then told (WM_ENDSESSION, TRUE), ENDSESSION_LOGOFF, each answer printed.
    const END: &str = "<end-session>";
    fn end_session(desk: isize, pid: u32) {
        let t = std::thread::spawn(move || {
            let d = desk as HDESK;
            unsafe { SetThreadDesktop(d) };
            let mut f = Found { list: Vec::new() };
            unsafe { EnumDesktopWindows(d, Some(each), &mut f as *mut Found as LPARAM) };
            let mine: Vec<(HWND, String)> = f.list.iter().filter(|w| w.1 == pid).map(|w| (w.0, w.3.clone())).collect();
            for (msg, wp, name) in [(WM_QUERYENDSESSION, 0usize, "WM_QUERYENDSESSION"), (WM_ENDSESSION, 1usize, "WM_ENDSESSION")] {
                for (h, class) in &mine {
                    let mut r: usize = 0;
                    let ok = unsafe { SendMessageTimeoutW(*h, msg, wp, ENDSESSION_LOGOFF as isize, SMTO_ABORTIFHUNG, 5000, &mut r) };
                    eprintln!("hidden: {name} to {class}: answered {r} (sent: {})", ok != 0);
                }
            }
        });
        let _ = t.join();
    }

    fn snap(desk: isize, at: f64, folder: PathBuf) {
        let _ = std::fs::create_dir_all(&folder);
        let t = std::thread::spawn(move || {
            let d = desk as HDESK;
            if unsafe { SetThreadDesktop(d) } == 0 {
                eprintln!("hidden: snap: SetThreadDesktop failed ({})", unsafe { GetLastError() });
            }
            let mut f = Found { list: Vec::new() };
            unsafe { EnumDesktopWindows(d, Some(each), &mut f as *mut Found as LPARAM) };
            let mut rows = Vec::new();
            let mut n = 0;
            for (h, pid, title, class, r, vis) in &f.list {
                let mut picture = serde_json::Value::Null;
                if *vis && r.right > r.left && r.bottom > r.top {
                    n += 1;
                    if let Some((w, ht, px)) = aca_shell::platform::print_window(*h as isize) {
                        let name = format!("snap-{at}-{n}.png");
                        if image::RgbaImage::from_raw(w, ht, px).is_some_and(|i| i.save(folder.join(&name)).is_ok()) {
                            picture = serde_json::json!(name);
                        }
                    }
                }
                rows.push(serde_json::json!({ "hwnd": *h as isize, "pid": pid, "title": title, "class": class, "visible": vis,
                    "rect": [r.left, r.top, r.right - r.left, r.bottom - r.top], "picture": picture }));
            }
            let text = serde_json::to_string_pretty(&serde_json::json!({ "at": at, "windows": rows })).unwrap_or_default();
            let _ = std::fs::write(folder.join(format!("snap-{at}.json")), text);
            eprintln!("hidden: snap at {at} s: {} windows ({} visible)", f.list.len(), n);
        });
        let _ = t.join();
    }

    pub fn main() -> i32 {
        // (its snapshots in physical pixels, as the program's own report)
        unsafe {
            windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let args: Vec<String> = std::env::args().skip(1).collect();
        let Some(split) = args.iter().position(|a| a == "--") else {
            eprintln!("hidden [--seconds 60] [--out <file>] [--snap <seconds>:<folder>]... -- <program> [arguments…]");
            return 2;
        };
        let (opts, prog) = (&args[..split], &args[split + 1..]);
        if prog.is_empty() {
            eprintln!("hidden: no program");
            return 2;
        }
        let mut seconds = 60.0f64;
        let mut out: Option<std::fs::File> = None;
        let mut snaps: Vec<(f64, PathBuf)> = Vec::new();
        let mut it = opts.iter();
        while let Some(k) = it.next() {
            let v = it.next().cloned().unwrap_or_default();
            match k.as_str() {
                "--seconds" => seconds = v.parse().unwrap_or(60.0),
                "--out" => match std::fs::File::create(&v) {
                    Ok(f) => out = Some(f),
                    Err(e) => {
                        eprintln!("hidden: --out {v}: {e}");
                        return 2;
                    }
                },
                "--end-session" => match v.parse::<f64>() {
                    Ok(s) => snaps.push((s, PathBuf::from(END))),
                    Err(_) => {
                        eprintln!("hidden: --end-session <seconds>");
                        return 2;
                    }
                },
                "--snap" => match v.split_once(':').and_then(|(s, f)| Some((s.parse::<f64>().ok()?, PathBuf::from(f)))) {
                    Some(s) => snaps.push(s),
                    None => {
                        eprintln!("hidden: --snap <seconds>:<folder>");
                        return 2;
                    }
                },
                _ => {
                    eprintln!("hidden: unknown option {k}");
                    return 2;
                }
            }
        }
        snaps.sort_by(|a, b| a.0.total_cmp(&b.0));
        let cmdline = prog.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ");
        let name = format!("aca-hidden-{}", std::process::id());
        unsafe {
            let desk = CreateDesktopW(wide(&name).as_ptr(), null(), null(), 0, GENERIC_ALL, null());
            if desk.is_null() {
                eprintln!("hidden: CreateDesktopW failed ({})", GetLastError());
                return 3;
            }
            let job = CreateJobObjectW(null(), null());
            let mut lim: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            lim.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, &lim as *const _ as *const c_void, std::mem::size_of_val(&lim) as u32);
            // the program's output: the file, else this program's own (made inheritable)
            let (o, e) = match &out {
                Some(f) => (f.as_raw_handle() as HANDLE, f.as_raw_handle() as HANDLE),
                None => (std::io::stdout().as_raw_handle() as HANDLE, std::io::stderr().as_raw_handle() as HANDLE),
            };
            for h in [o, e] {
                SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
            }
            let mut lp_desk = wide(&format!("WinSta0\\{name}"));
            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
            si.lpDesktop = lp_desk.as_mut_ptr();
            si.dwFlags = STARTF_USESTDHANDLES;
            (si.hStdInput, si.hStdOutput, si.hStdError) = (null_mut(), o, e);
            let mut cmd = wide(&cmdline);
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            // CREATE_SUSPENDED until it is in the job; CREATE_NO_WINDOW: no console window for a console program
            if CreateProcessW(null(), cmd.as_mut_ptr(), null(), null(), 1, CREATE_SUSPENDED | CREATE_NO_WINDOW, null(), null(), &si, &mut pi) == 0 {
                eprintln!("hidden: CreateProcessW failed ({}): {cmdline}", GetLastError());
                CloseHandle(job);
                CloseDesktop(desk);
                return 3;
            }
            if AssignProcessToJobObject(job, pi.hProcess) == 0 {
                eprintln!("hidden: AssignProcessToJobObject failed ({}): its children may outlive it", GetLastError());
            }
            ResumeThread(pi.hThread);
            eprintln!("hidden: started on desktop {name} (pid {}), at most {seconds} s: {cmdline}", pi.dwProcessId);
            let start = Instant::now();
            let deadline = start + Duration::from_secs_f64(seconds);
            let mut next = 0;
            let code = loop {
                let now = Instant::now();
                if next < snaps.len() && now >= start + Duration::from_secs_f64(snaps[next].0) {
                    if snaps[next].1 == PathBuf::from(END) {
                        end_session(desk as isize, pi.dwProcessId);
                    } else {
                        snap(desk as isize, snaps[next].0, snaps[next].1.clone());
                    }
                    next += 1;
                    continue;
                }
                let until = snaps.get(next).map_or(deadline, |s| (start + Duration::from_secs_f64(s.0)).min(deadline));
                let wait = until.saturating_duration_since(now).as_millis().min(u32::MAX as u128) as u32;
                if WaitForSingleObject(pi.hProcess, wait) == WAIT_OBJECT_0 {
                    let mut c = 0u32;
                    GetExitCodeProcess(pi.hProcess, &mut c);
                    eprintln!("hidden: the program ended by itself after {:.1} s, exit code {c}", start.elapsed().as_secs_f64());
                    break c as i32;
                }
                if Instant::now() >= deadline {
                    eprintln!("hidden: time ran out ({seconds} s): ending it and its children");
                    TerminateJobObject(job, 124);
                    WaitForSingleObject(pi.hProcess, 5000);
                    break 124;
                }
            };
            // anything of its tree still alive? (given 3 s to end)
            let t = Instant::now();
            while active(job) > 0 && t.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(100));
            }
            let left = active(job);
            if left > 0 {
                eprintln!("hidden: {left} process(es) of its tree were still running: ended");
                TerminateJobObject(job, 125);
            } else {
                eprintln!("hidden: no process of its tree is left");
            }
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
            CloseHandle(job);
            if CloseDesktop(desk) == 0 {
                eprintln!("hidden: CloseDesktop failed ({})", GetLastError());
            }
            if left > 0 && code == 0 { 125 } else { code }
        }
    }
}

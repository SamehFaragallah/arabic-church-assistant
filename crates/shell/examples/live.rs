//! Does Windows show one window live inside another (DwmRegisterThumbnail), for the console's preview of a video (23 Dec
//! 2026)? A window with the program's own video view playing a real film (no sound), a second window over it showing it
//! small. It needs the real desktop (a hidden one is not composed): it is in the corner of the main screen for some
//! seconds, never taking the keyboard.
//!
//!   live <film.mp4> <folder for the pictures> [covered|beside|minimized]
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    let a: Vec<String> = std::env::args().collect();
    run::go(&a[1], &a[2], a.get(3).map_or("covered", |s| s));
}

#[cfg(windows)]
mod run {
    use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
    use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Dwm::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    struct Win(HWND);
    impl HasWindowHandle for Win {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let h = Win32WindowHandle::new(std::num::NonZeroIsize::new(self.0 as isize).ok_or(HandleError::Unavailable)?);
            Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(h)) })
        }
    }
    fn window(name: &str, x: i32, y: i32, w: i32, h: i32) -> HWND {
        unsafe {
            let (inst, class) = (GetModuleHandleW(null()), wide("AcaLiveProof"));
            let wc = WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: inst, lpszClassName: class.as_ptr(), hbrBackground: GetStockObject(BLACK_BRUSH) as HBRUSH, ..std::mem::zeroed() };
            RegisterClassW(&wc);
            let h = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOPMOST, class.as_ptr(), wide(name).as_ptr(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, x, y, w, h, null_mut(), null_mut(), inst, null());
            ShowWindow(h, SW_SHOWNOACTIVATE);
            h
        }
    }
    /// The page and the film (with ranges, as a browser asks for them).
    fn serve(film: String) -> u16 {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let film = film.clone();
                std::thread::spawn(move || {
                    let mut r = BufReader::new(s);
                    loop {
                        let (mut first, mut range) = (String::new(), None);
                        if r.read_line(&mut first).unwrap_or(0) == 0 {
                            return;
                        }
                        loop {
                            let mut l = String::new();
                            if r.read_line(&mut l).unwrap_or(0) == 0 || l.trim().is_empty() {
                                break;
                            }
                            if let Some(v) = l.to_lowercase().strip_prefix("range: bytes=") {
                                range = v.trim().split('-').next().and_then(|n| n.parse::<u64>().ok());
                            }
                        }
                        let w = r.get_mut();
                        if first.contains("/film") {
                            let mut f = std::fs::File::open(&film).unwrap();
                            let all = f.metadata().unwrap().len();
                            let from = range.unwrap_or(0).min(all - 1);
                            let n = (all - from).min(2_000_000);
                            let mut b = vec![0u8; n as usize];
                            f.seek(SeekFrom::Start(from)).unwrap();
                            f.read_exact(&mut b).unwrap();
                            let _ = write!(w, "HTTP/1.1 206 Partial Content\r\nContent-Type: video/mp4\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {from}-{}/{all}\r\nContent-Length: {n}\r\n\r\n", from + n - 1);
                            if w.write_all(&b).is_err() {
                                return;
                            }
                        } else {
                            let page = "<!doctype html><body style='margin:0;background:#000;overflow:hidden'><div id=video><video src=/film autoplay muted loop style='width:100vw;height:100vh;object-fit:contain'></video></div><script>setInterval(()=>{const v=document.querySelector('video');window.chrome.webview.postMessage('at '+v.currentTime.toFixed(2)+' frames '+v.getVideoPlaybackQuality().totalVideoFrames+' '+document.visibilityState)},1000)</script>";
                            let _ = write!(w, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{page}", page.len());
                        }
                    }
                });
            }
        });
        port
    }
    /// What the screen shows there.
    fn screen(r: &RECT) -> Vec<u8> {
        unsafe {
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let dc = GetDC(null_mut());
            let mem = CreateCompatibleDC(dc);
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            (bi.bmiHeader.biWidth, bi.bmiHeader.biHeight, bi.bmiHeader.biPlanes, bi.bmiHeader.biBitCount) = (w, -h, 1, 32);
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            SelectObject(mem, bmp as HGDIOBJ);
            BitBlt(mem, 0, 0, w, h, dc, r.left, r.top, SRCCOPY | CAPTUREBLT);
            let out = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            DeleteDC(mem);
            DeleteObject(bmp as HGDIOBJ);
            ReleaseDC(null_mut(), dc);
            out
        }
    }
    pub fn go(film: &str, out: &str, how: &str) {
        unsafe { windows_sys::Win32::System::Ole::OleInitialize(null_mut()) };
        let port = serve(film.to_string());
        let data = std::path::Path::new(out).join("webview-data");
        let a = window("a display", 60, 60, 976, 579);
        let (bx, by) = if how == "beside" { (1080, 60) } else { (40, 40) };
        let b = window("the controls", bx, by, 1040, 660);
        let mut o = aca_video::VideoOptions::new(&format!("http://127.0.0.1:{port}"), &data);
        o.url = format!("http://localhost:{port}/page");
        o.muted = true;
        let said = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let s2 = said.clone();
        let _view = aca_video::open(&Win(a), o, move |e| s2.borrow_mut().push(format!("{e:?}"))).expect("a view");
        let mut thumb = 0isize;
        let r = unsafe { DwmRegisterThumbnail(b, a, &mut thumb) };
        println!("registered: {r:#x}");
        let dest = RECT { left: 40, top: 40, right: 40 + 480, bottom: 40 + 270 };
        let p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: dest,
            rcSource: unsafe { std::mem::zeroed() },
            opacity: 255,
            fVisible: 1,
            fSourceClientAreaOnly: 1,
        };
        println!("placed: {:#x}", unsafe { DwmUpdateThumbnailProperties(thumb, &p) });
        let mut size: SIZE = unsafe { std::mem::zeroed() };
        unsafe { DwmQueryThumbnailSourceSize(thumb, &mut size) };
        println!("the source is {}x{}", size.cx, size.cy);
        let mut at = POINT { x: dest.left, y: dest.top };
        unsafe { ClientToScreen(b, &mut at) };
        let shown = RECT { left: at.x, top: at.y, right: at.x + 480, bottom: at.y + 270 };
        let start = Instant::now();
        let (mut last, mut n, mut moving) = (Vec::new(), 0, 0);
        let mut next = Duration::from_secs(4);
        while start.elapsed() < Duration::from_secs(12) {
            unsafe {
                let mut m: MSG = std::mem::zeroed();
                while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            if how == "minimized" && n == 4 && unsafe { IsIconic(a) } == 0 {
                unsafe { ShowWindow(a, SW_SHOWMINNOACTIVE) };
            }
            if start.elapsed() > next {
                next += Duration::from_millis(500);
                let px = screen(&shown);
                let light = px.chunks_exact(4).filter(|p| p[0] as u32 + p[1] as u32 + p[2] as u32 > 60).count();
                let off = if last.is_empty() { 0 } else { px.chunks_exact(4).zip(<[u8]>::chunks_exact(&last, 4)).filter(|(a, b)| a[1].abs_diff(b[1]) > 8).count() };
                println!("{:.1} s: {light} light points, {off} changed", start.elapsed().as_secs_f32());
                moving += (off > 50) as i32;
                if n == 3 || n == 8 {
                    let rgb: Vec<u8> = px.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
                    let _ = image::save_buffer(format!("{out}/live-{how}-{n}.png"), &rgb, 480, 270, image::ColorType::Rgb8);
                }
                last = px;
                n += 1;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        println!("moving in {moving} of {n} looks");
        unsafe { DwmUnregisterThumbnail(thumb) };
        for s in said.borrow().iter().rev().take(4) {
            println!("  {s}");
        }
        unsafe {
            DestroyWindow(b);
        }
    }
}

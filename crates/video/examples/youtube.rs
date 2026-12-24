//! What YouTube answers in the app's own video view (22 Dec 2026, when it asked this PC to "Sign in to confirm you're
//! not a bot" and the page said the owner did not allow it). Opens any page in the view (muted, online), waits, then
//! prints what the page says, what it posted, and saves a picture of it. Run it only under the hidden-desktop helper:
//!
//!   hidden.exe --seconds 40 --out h.out -- youtube.exe --url http://localhost:5390/ --out <folder> [--secs 14]
//!             [--js "<expression>"] [--profile <folder>] [--script <file>] (run first in the page and in its frames)
//!             [--sign-in yes|out] (YouTube's sign-in or sign-out as the program opens it, instead of --url)
//!
//! On a Mac (24 Dec 2026), the Sounds tab's own window with a real video, pressed by a script, against a running program's
//! server; put into an app with the program's bundle identifier, so that a person's sign-in there counts (tools/mac-sound.sh):
//!
//!   youtube --base http://127.0.0.1:5072 --sound <video id> --script <file> --out <folder> [--secs 40]
#[cfg(not(any(windows, target_os = "macos")))]
fn main() {
    eprintln!("youtube: this check runs on Windows (hidden.exe) and on a Mac");
}

#[cfg(target_os = "macos")]
fn main() {
    use aca_video::{VideoOptions, VideoView};
    use block2::RcBlock;
    use objc2::{MainThreadMarker, MainThreadOnly, class, msg_send, rc::Retained, runtime::NSObject};
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEventMask, NSImage, NSView, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSData, NSDate, NSDefaultRunLoopMode, NSError, NSPoint, NSRect, NSSize, NSString, ns_string};
    use raw_window_handle::{AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
    use std::path::PathBuf;
    use std::ptr::NonNull;
    use std::time::{Duration, Instant};

    let (mut base, mut id, mut out, mut secs, mut script) = (String::new(), String::new(), PathBuf::from("."), 40.0f64, String::new());
    let mut it = std::env::args().skip(1);
    while let (Some(k), Some(v)) = (it.next(), it.next()) {
        match k.as_str() {
            "--base" => base = v,
            "--sound" => id = v,
            "--out" => out = PathBuf::from(v),
            "--secs" => secs = v.parse().unwrap_or(secs),
            "--script" => script = std::fs::read_to_string(&v).expect("the script"),
            _ => panic!("what is {k}?"),
        }
    }
    let mtm = MainThreadMarker::new().expect("the first thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let at = NSRect::new(NSPoint::new(120.0, 120.0), NSSize::new(1100.0, 700.0));
    let window = unsafe { NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), at, NSWindowStyleMask::Titled, NSBackingStoreType::Buffered, false) };
    unsafe { window.setReleasedWhenClosed(false) };
    window.orderFrontRegardless();
    let whole: Retained<NSView> = window.contentView().expect("its view");
    struct Win(NonNull<std::ffi::c_void>);
    impl HasWindowHandle for Win {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::AppKit(AppKitWindowHandle::new(self.0))) })
        }
    }
    let mut o = VideoOptions::sound(&base, &out, &id, "");
    o.extra_script = Some(o.extra_script.unwrap_or_default() + "\n" + &script);
    println!("{}", o.url);
    let t0 = Instant::now();
    let win = Win(NonNull::new(Retained::as_ptr(&whole) as *mut _).expect("a view"));
    let view = VideoView::new(&win, o, move |e| println!("{:6} ms  {e:?}", t0.elapsed().as_millis())).expect("the web view");
    let mut asked = false;
    while t0.elapsed().as_secs_f64() < secs {
        let until = NSDate::dateWithTimeIntervalSinceNow(0.01);
        if let Some(e) = app.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, Some(&until), unsafe { NSDefaultRunLoopMode }, true) {
            app.sendEvent(&e);
        }
        if !asked && t0.elapsed().as_secs_f64() > secs - 2.0 {
            asked = true;
            view.eval("JSON.stringify(window.log || null)", |r| println!("page: {r}"));
            // (WebKit's own picture of the page: no leave to record the screen is needed)
            if let Some(page) = whole.subviews().iter().find(|s| unsafe { msg_send![&**s, isKindOfClass: class!(WKWebView)] }) {
                let file = out.join("page.png").to_string_lossy().into_owned();
                let done = RcBlock::new(move |i: *mut NSImage, _: *mut NSError| unsafe {
                    let Some(i) = i.as_ref() else { return println!("no picture") };
                    let tiff: Option<Retained<NSData>> = msg_send![i, TIFFRepresentation];
                    let rep: Option<Retained<NSObject>> = msg_send![class!(NSBitmapImageRep), imageRepWithData: tiff.as_deref()];
                    let none: Retained<NSObject> = msg_send![class!(NSDictionary), dictionary];
                    let png: Option<Retained<NSData>> = rep.and_then(|r| msg_send![&*r, representationUsingType: 4usize, properties: &*none]);
                    let ok: bool = png.is_some_and(|p| msg_send![&*p, writeToFile: &*NSString::from_str(&file), atomically: true]);
                    println!("the page's picture: {ok}");
                });
                let _: () = unsafe { msg_send![&*page, takeSnapshotWithConfiguration: None::<&NSObject>, completionHandler: &*done] };
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let _ = ns_string!("");
    drop(view);
}

#[cfg(windows)]
fn main() {
    use aca_video::{VideoOptions, VideoView};
    use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
    use std::num::NonZeroIsize;
    use std::path::PathBuf;
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    struct Win(isize);
    impl HasWindowHandle for Win {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let h = Win32WindowHandle::new(NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?);
            Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(h)) })
        }
    }
    let (mut url, mut out, mut secs, mut js, mut profile) = (String::new(), PathBuf::from("."), 14.0f64, "JSON.stringify(window.log||null)".to_string(), None);
    let (mut script, mut sign_in, mut sign_out) = (None, false, false);
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let v = it.next().unwrap_or_default();
        match k.as_str() {
            "--url" => url = v,
            "--out" => out = PathBuf::from(v),
            "--secs" => secs = v.parse().unwrap_or(secs),
            "--js" => js = v,
            "--profile" => profile = Some(PathBuf::from(v)),
            "--script" => script = std::fs::read_to_string(&v).ok(),
            "--sign-in" => (sign_in, sign_out) = (true, v == "out"),
            _ => {
                eprintln!("what is {k}?");
                std::process::exit(2)
            }
        }
    }
    let _ = std::fs::create_dir_all(&out);
    let class: Vec<u16> = "aca-youtube-check\0".encode_utf16().collect();
    let hwnd = unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let inst = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(DefWindowProcW);
        (wc.hInstance, wc.lpszClassName) = (inst, class.as_ptr());
        RegisterClassW(&wc);
        CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 1300, 760, null_mut(), null_mut(), inst, null())
    };
    let mut o = VideoOptions::new("http://localhost", &out);
    (o.url, o.muted, o.offline) = (url.clone(), true, false);
    if let Some(p) = profile {
        o.data_dir = p;
    }
    o.extra_script = script;
    if sign_in {
        o = VideoOptions { data_dir: o.data_dir, ..if sign_out { VideoOptions::sign_out(&out) } else { VideoOptions::sign_in(&out) } };
        url = o.url.clone();
    }
    let t0 = Instant::now();
    let view = VideoView::new(&Win(hwnd as isize), o, move |e| println!("{:6} ms  {e:?}", t0.elapsed().as_millis()));
    let view = match view {
        Ok(v) => v,
        Err(e) => {
            println!("no view: {e}");
            std::process::exit(1)
        }
    };
    println!("{url}");
    let (mut asked, mut msg) = (false, unsafe { std::mem::zeroed::<MSG>() });
    while t0.elapsed().as_secs_f64() < secs {
        while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if !asked && t0.elapsed().as_secs_f64() > secs - 2.0 {
            asked = true;
            view.eval(&js, |r| println!("page: {r}"));
            view.capture_png(out.join("page.png"));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(view);
}

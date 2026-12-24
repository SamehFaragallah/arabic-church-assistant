//! Windows without waiting (21 Dec 2026, evening): the view made with WebView2's own completed handlers, which arrive
//! through the interface thread's message loop (winit pumps it), so `open` returns at once and nothing here ever waits
//! for WebView2. (wry's Windows code waits in `wait_with_pump` with no time limit: in the shell's hidden runs one view in
//! five held the whole program for ever.) The view goes straight into the display window (no container window of our
//! own: WebView2's windows leave with `Close`), kept the window's size by a hook on its WM_SIZE.
use super::{SCRIPT, VideoError, VideoEvent, VideoOptions, allowed, args, origin, refused, signed_in};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::OnceLock;
use std::time::Instant;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, ExecuteScriptCompletedHandler, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler, ProcessFailedEventHandler, SourceChangedEventHandler, WebMessageReceivedEventHandler,
    take_pwstr,
};
use windows::Win32::Foundation::{E_POINTER, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, IsWindow, SIZE_MINIMIZED, WM_MOVE, WM_NCDESTROY, WM_SIZE};
use windows::core::{BOOL, HSTRING, Interface, PCSTR, PCWSTR, PWSTR, w};

type Emit = Rc<dyn Fn(VideoEvent)>;

struct St {
    parent: HWND,
    o: VideoOptions,
    started: Instant,
    /// false once the owner dropped the view: nothing is told after that
    alive: Rc<Cell<bool>>,
    emit: Emit,
    env: Option<ICoreWebView2Environment>,
    ctl: Option<ICoreWebView2Controller>,
    wv: Option<ICoreWebView2>,
}

/// The web view inside a window (Windows). Not `Send`: made, used and dropped on the interface thread.
pub struct VideoView {
    st: Rc<RefCell<St>>,
    started: Instant,
}

fn ms(t: Instant) -> u128 {
    t.elapsed().as_millis()
}
fn client(parent: HWND) -> RECT {
    let mut r = RECT::default();
    let _ = unsafe { GetClientRect(parent, &mut r) };
    RECT { left: 0, top: 0, right: (r.right - r.left).max(1), bottom: (r.bottom - r.top).max(1) }
}

impl VideoView {
    /// Starts making the view inside `parent` and returns at once: the view comes later (`VideoEvent::Note`s as it is
    /// made, `Shown` when the page drew, `Failed` if it could not be made). Only a missing WebView2, a window that is
    /// not a window, or a folder that cannot be made answer here.
    pub fn new<W: HasWindowHandle + ?Sized>(parent: &W, o: VideoOptions, on_event: impl Fn(VideoEvent) + 'static) -> Result<VideoView, VideoError> {
        let started = Instant::now();
        super::runtime()?;
        let handle = parent.window_handle().map_err(|e| VideoError::Window(e.to_string()))?;
        let RawWindowHandle::Win32(h) = handle.as_raw() else { return Err(VideoError::Window("not a Windows window".into())) };
        let parent = HWND(h.hwnd.get() as *mut _);
        let mut o = o;
        // (an absolute folder: WebView2 took a relative one from the exe's own folder)
        o.data_dir = std::path::absolute(&o.data_dir).unwrap_or(o.data_dir);
        std::fs::create_dir_all(&o.data_dir).map_err(|e| VideoError::Failed(format!("{}: {e}", o.data_dir.display())))?;
        let alive = Rc::new(Cell::new(true));
        let (on, a) = (Rc::new(on_event), alive.clone());
        let emit: Emit = Rc::new(move |e| {
            if a.get() {
                on(e)
            }
        });
        let folder = HSTRING::from(o.data_dir.as_os_str());
        let options = CoreWebView2EnvironmentOptions::default();
        unsafe { options.set_additional_browser_arguments(args(&o)) };
        let st = Rc::new(RefCell::new(St { parent, o, started, alive, emit, env: None, ctl: None, wv: None }));
        let weak = Rc::downgrade(&st);
        let done = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |r, env| {
            env_made(&weak, r.and_then(|_| env.ok_or_else(|| E_POINTER.into())));
            Ok(())
        }));
        unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, &ICoreWebView2EnvironmentOptions::from(options), &done) }
            .map_err(|e| VideoError::Failed(e.message()))?;
        Ok(VideoView { st, started })
    }

    /// The view put to the window's size now (it follows the window by itself).
    pub fn fit(&self) {
        let s = self.st.borrow();
        if let Some(c) = &s.ctl {
            let _ = unsafe { c.SetBounds(client(s.parent)) };
        }
    }
    /// When `new` began.
    pub fn started(&self) -> Instant {
        self.started
    }
    /// The view exists (WebView2 made it; the page may still be loading).
    pub fn ready(&self) -> bool {
        self.st.borrow().wv.is_some()
    }
    /// The view's browser process (the others are its children).
    pub fn browser_pid(&self) -> Option<u32> {
        let wv = self.st.borrow().wv.clone()?;
        let mut pid = 0u32;
        unsafe { wv.BrowserProcessId(&mut pid) }.ok()?;
        (pid != 0).then_some(pid)
    }
    /// WebView2's user-data folder as the view uses it.
    pub fn data_folder(&self) -> Option<String> {
        let env = self.st.borrow().env.clone()?.cast::<ICoreWebView2Environment7>().ok()?;
        let mut p = PWSTR::null();
        unsafe { env.UserDataFolder(&mut p) }.ok()?;
        Some(take_pwstr(p))
    }
    /// Runs a script in the page; `done` gets its result as JSON (tests). Nothing when the view is not made yet.
    pub fn eval(&self, js: &str, done: impl Fn(String) + Send + 'static) {
        let Some(wv) = self.st.borrow().wv.clone() else { return };
        let h = ExecuteScriptCompletedHandler::create(Box::new(move |r, json| {
            if r.is_ok() {
                done(json);
            }
            Ok(())
        }));
        let _ = unsafe { wv.ExecuteScript(&HSTRING::from(js), &h) };
    }
    /// The keyboard given to the view (tests: the counter-check that a view taking it is seen).
    pub fn focus(&self) {
        if let Some(c) = self.st.borrow().ctl.clone() {
            let _ = unsafe { c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
    }
    /// What the view drew, as a PNG file (tests: PrintWindow does not get WebView2's drawing on a hidden desktop).
    pub fn capture_png(&self, path: std::path::PathBuf) {
        if let Some(wv) = self.st.borrow().wv.clone() {
            super::wv2::capture(&wv, path);
        }
    }
    /// Kept on this thread for a caller that can only carry `Send` values (iced's `window::run` closure).
    pub fn hold(self) -> super::Held {
        super::hold_view(self)
    }
}

impl Drop for VideoView {
    fn drop(&mut self) {
        // nothing is told any more; our hook off the window; the page closed (WebView2's windows leave the display and
        // its processes end by themselves); a view still being made is closed as soon as WebView2 hands it over
        let (ctl, parent) = {
            let mut s = self.st.borrow_mut();
            s.alive.set(false);
            s.wv = None;
            s.env = None;
            (s.ctl.take(), s.parent)
        };
        unhook(parent);
        if let Some(c) = ctl {
            let _ = unsafe { c.Close() };
        }
    }
}

fn env_made(weak: &Weak<RefCell<St>>, r: windows::core::Result<ICoreWebView2Environment>) {
    // (dropped meanwhile: the environment is let go here and its browser process ends)
    let Some(st) = weak.upgrade() else { return };
    let (parent, emit, started) = {
        let s = st.borrow();
        (s.parent, s.emit.clone(), s.started)
    };
    let env = match r {
        Ok(e) => e,
        Err(e) => return emit(VideoEvent::Failed(VideoError::Failed(format!("WebView2 did not start: {}", e.message())))),
    };
    emit(VideoEvent::Note(format!("WebView2 started after {} ms", ms(started))));
    if !unsafe { IsWindow(Some(parent)) }.as_bool() {
        return emit(VideoEvent::Failed(VideoError::Window("the display window was closed".into())));
    }
    let w2 = weak.clone();
    let done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |r, c| {
        ctl_made(&w2, r.and_then(|_| c.ok_or_else(|| E_POINTER.into())));
        Ok(())
    }));
    let asked = (|| unsafe {
        let env10 = env.cast::<ICoreWebView2Environment10>()?;
        let co = env10.CreateCoreWebView2ControllerOptions()?;
        // black from the view's first frame: no white flash
        if let Ok(o3) = co.cast::<ICoreWebView2ControllerOptions3>() {
            o3.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { R: 0, G: 0, B: 0, A: 255 })?;
        }
        env10.CreateCoreWebView2ControllerWithOptions(parent, &co, &done)
    })();
    match asked {
        Ok(()) => st.borrow_mut().env = Some(env),
        Err(e) => emit(VideoEvent::Failed(VideoError::Failed(e.message()))),
    }
}

fn ctl_made(weak: &Weak<RefCell<St>>, r: windows::core::Result<ICoreWebView2Controller>) {
    let Some(st) = weak.upgrade() else {
        // the owner let it go while WebView2 was making it: closed at once
        if let Ok(c) = r {
            let _ = unsafe { c.Close() };
        }
        return;
    };
    let (parent, emit, started, o, live) = {
        let s = st.borrow();
        (s.parent, s.emit.clone(), s.started, s.o.clone(), s.alive.get())
    };
    let ctl = match r {
        Ok(c) => c,
        Err(e) => return emit(VideoEvent::Failed(VideoError::Failed(format!("WebView2 did not make the view: {}", e.message())))),
    };
    if !live {
        let _ = unsafe { ctl.Close() };
        return;
    }
    let wv = match unsafe { ctl.CoreWebView2() } {
        Ok(w) => w,
        Err(e) => {
            let _ = unsafe { ctl.Close() };
            return emit(VideoEvent::Failed(VideoError::Failed(e.message())));
        }
    };
    if let Err(e) = unsafe { setup(parent, &ctl, &wv, &o, &emit, started) } {
        let _ = unsafe { ctl.Close() };
        return emit(VideoEvent::Failed(VideoError::Failed(e.message())));
    }
    hook(parent, ctl.clone());
    {
        let mut s = st.borrow_mut();
        s.ctl = Some(ctl);
        s.wv = Some(wv);
    }
    emit(VideoEvent::Note(format!("the view was made after {} ms", ms(started))));
}

/// Everything wry did, and what we added: settings, the page's messages, the rules, then the scripts and the page.
unsafe fn setup(parent: HWND, ctl: &ICoreWebView2Controller, wv: &ICoreWebView2, o: &VideoOptions, emit: &Emit, started: Instant) -> windows::core::Result<()> {
    unsafe {
        ctl.SetBounds(client(parent))?;
        let s = wv.Settings()?;
        s.SetIsStatusBarEnabled(false)?;
        s.SetAreDefaultContextMenusEnabled(false)?;
        s.SetIsZoomControlEnabled(false)?;
        s.SetAreDevToolsEnabled(false)?;
        // a page that does not load stays black (no "Hmm, can't reach this page"); the sign-in says it
        s.SetIsBuiltInErrorPageEnabled(o.sign_in)?;
        if let Ok(s3) = s.cast::<ICoreWebView2Settings3>() {
            s3.SetAreBrowserAcceleratorKeysEnabled(o.sign_in)?;
        }
        if let Ok(s4) = s.cast::<ICoreWebView2Settings4>() {
            s4.SetIsGeneralAutofillEnabled(false)?;
            s4.SetIsPasswordAutosaveEnabled(false)?;
        }
        if let Ok(s5) = s.cast::<ICoreWebView2Settings5>() {
            s5.SetIsPinchZoomEnabled(false)?;
        }
        if let Ok(s6) = s.cast::<ICoreWebView2Settings6>() {
            s6.SetIsSwipeNavigationEnabled(false)?;
        }
        // YouTube's sign-in counts inside our page too (its player is a frame there): Edge's tracking protection may keep
        // a frame's sign-in from it. This profile only ever shows YouTube.
        if let Ok(p) = wv.cast::<ICoreWebView2_13>().and_then(|w| w.Profile()).and_then(|p| p.cast::<ICoreWebView2Profile3>()) {
            let _ = p.SetPreferredTrackingPreventionLevel(COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE);
        }
        // a file dropped on the display is not opened
        if let Ok(c4) = ctl.cast::<ICoreWebView2Controller4>() {
            c4.SetAllowExternalDrop(false)?;
        }
        if o.muted || o.sign_in {
            if let Ok(w8) = wv.cast::<ICoreWebView2_8>() {
                w8.SetIsMuted(true)?;
            }
        }
        let mut token = 0i64;
        let (e1, t1) = (emit.clone(), started);
        wv.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, a| {
                let Some(a) = a else { return Ok(()) };
                let mut p = PWSTR::null();
                if a.TryGetWebMessageAsString(&mut p).is_ok() {
                    let m = take_pwstr(p);
                    let at = t1.elapsed().as_millis() as u64;
                    e1(match m.as_str() {
                        "shown" => VideoEvent::Shown { ms: at, video: true },
                        "shown-page" => VideoEvent::Shown { ms: at, video: false },
                        "toggle-full-screen" => VideoEvent::ToggleFullScreen,
                        "leave-full-screen" => VideoEvent::LeaveFullScreen,
                        _ => VideoEvent::Page(m),
                    });
                }
                Ok(())
            })),
            &mut token,
        )?;
        // the page may only stay on the app's own server (a file dropped on it, a link): nothing else is opened; the
        // sign-in goes where Google takes it, over https
        let home = if o.sign_in { "https://".to_string() } else { origin(&o.url) };
        let (e2, t2, sign_in) = (emit.clone(), started, o.sign_in);
        wv.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, a| {
                let Some(a) = a else { return Ok(()) };
                let mut p = PWSTR::null();
                a.Uri(&mut p)?;
                if allowed(&home, &take_pwstr(p)) {
                    if !sign_in {
                        e2(VideoEvent::Note(format!("the display page began loading after {} ms", t2.elapsed().as_millis())));
                    }
                } else {
                    a.SetCancel(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        wv.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |w, a| {
                if let Some(a) = a {
                    a.SetHandled(true)?;
                    // (a step of the sign-in that asks for a window of its own: in this one)
                    if let (true, Some(w)) = (sign_in, w) {
                        let mut p = PWSTR::null();
                        a.Uri(&mut p)?;
                        let u = take_pwstr(p);
                        if u.starts_with("https://") {
                            w.Navigate(&HSTRING::from(u))?;
                        }
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        // no browser prompt ever: autoplay yes, the rest no (the page asks for nothing else)
        wv.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, a| {
                let Some(a) = a else { return Ok(()) };
                let mut k = COREWEBVIEW2_PERMISSION_KIND::default();
                a.PermissionKind(&mut k)?;
                a.SetState(if k == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY { COREWEBVIEW2_PERMISSION_STATE_ALLOW } else { COREWEBVIEW2_PERMISSION_STATE_DENY })?;
                Ok(())
            })),
            &mut token,
        )?;
        let e3 = emit.clone();
        wv.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, a| {
                let Some(a) = a else { return Ok(()) };
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                a.ProcessFailedKind(&mut kind)?;
                let what = match kind {
                    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => "the browser process ended",
                    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => "the page's process ended",
                    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE => "the page stopped answering",
                    COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED => return Ok(()), // (WebView2 starts it again itself)
                    COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED => "YouTube's frame's process ended",
                    _ => "a helper process ended",
                };
                e3(VideoEvent::Crashed(what.to_string()));
                Ok(())
            })),
            &mut token,
        )?;
        let (e4, t4) = (emit.clone(), started);
        wv.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |w, a| {
                let Some(a) = a else { return Ok(()) };
                let mut ok = BOOL::default();
                a.IsSuccess(&mut ok)?;
                if sign_in {
                    // (only where it is now: YouTube's own page means the sign-in is over)
                    let mut p = PWSTR::null();
                    if let (true, Some(w)) = (ok.as_bool(), w) {
                        w.Source(&mut p)?;
                        if signed_in(&take_pwstr(p)) {
                            e4(VideoEvent::SignedIn);
                        }
                    }
                    return Ok(());
                }
                let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                a.WebErrorStatus(&mut status)?;
                if ok.as_bool() {
                    e4(VideoEvent::Note(format!("the display page finished loading after {} ms", t4.elapsed().as_millis())));
                } else if status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                    // (a navigation our rule refused is not a failure)
                    e4(VideoEvent::LoadFailed(format!("the display page did not load (WebView2 error {})", status.0)));
                }
                Ok(())
            })),
            &mut token,
        )?;
        if sign_in {
            // (Google's pages change their address without loading: looked at each time it changes, said once)
            let (e5, said) = (emit.clone(), Cell::new(false));
            wv.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |w, _| {
                    let mut p = PWSTR::null();
                    if let Some(w) = w {
                        w.Source(&mut p)?;
                        if refused(&take_pwstr(p)) && !said.replace(true) {
                            e5(VideoEvent::Note("Google does not let this window sign in".into()));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        // the scripts first (each added before the next step), then the page
        let mut scripts = if o.sign_in { vec![] } else { vec![SCRIPT.to_string()] };
        scripts.extend(o.extra_script.clone());
        add_then_go(wv.clone(), scripts, o.url.clone());
        ctl.SetIsVisible(true)?;
        if o.sign_in {
            // (a person types here)
            let _ = ctl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
        Ok(())
    }
}

fn add_then_go(wv: ICoreWebView2, mut scripts: Vec<String>, url: String) {
    if scripts.is_empty() {
        let _ = unsafe { wv.Navigate(&HSTRING::from(url)) };
        return;
    }
    let s = scripts.remove(0);
    let w2 = wv.clone();
    let done = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |_, _| {
        add_then_go(w2.clone(), std::mem::take(&mut scripts), url.clone());
        Ok(())
    }));
    let _ = unsafe { wv.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(s), &done) };
}

// ------------------------------------------------------------------ the size hook
// SetWindowSubclass and its kin by ordinal from comctl32.dll (410-413): by name only Common Controls 6 has them, and a
// program without that in its manifest would not start at all (0xC0000139, seen 21 Dec with wry, which imports them by
// name). By ordinal they are in every comctl32.
type Proc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM, usize, usize) -> LRESULT;
struct Cc {
    set: unsafe extern "system" fn(HWND, Proc, usize, usize) -> BOOL,
    get: unsafe extern "system" fn(HWND, Proc, usize, *mut usize) -> BOOL,
    remove: unsafe extern "system" fn(HWND, Proc, usize) -> BOOL,
    def: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
}
fn cc() -> Option<&'static Cc> {
    static CC: OnceLock<Option<Cc>> = OnceLock::new();
    CC.get_or_init(|| unsafe {
        let m = LoadLibraryW(w!("comctl32.dll")).ok()?;
        let f = |n: usize| GetProcAddress(m, PCSTR(n as *const u8));
        Some(Cc {
            set: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(f(410)?),
            get: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(f(411)?),
            remove: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(f(412)?),
            def: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(f(413)?),
        })
    })
    .as_ref()
}
const ID: usize = 0x4143_5632; // "ACV2"

fn hook(parent: HWND, ctl: ICoreWebView2Controller) {
    let Some(c) = cc() else { return };
    let data = Box::into_raw(Box::new(ctl));
    if !unsafe { (c.set)(parent, size_hook, ID, data as usize) }.as_bool() {
        drop(unsafe { Box::from_raw(data) });
    }
}
fn unhook(parent: HWND) {
    let Some(c) = cc() else { return };
    let mut data = 0usize;
    unsafe {
        if (c.get)(parent, size_hook, ID, &mut data).as_bool() {
            let _ = (c.remove)(parent, size_hook, ID);
            if data != 0 {
                drop(Box::from_raw(data as *mut ICoreWebView2Controller));
            }
        }
    }
}
unsafe extern "system" fn size_hook(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, data: usize) -> LRESULT {
    unsafe {
        let Some(c) = cc() else { return LRESULT(0) };
        let ctl = data as *const ICoreWebView2Controller;
        match msg {
            WM_SIZE if wparam.0 != SIZE_MINIMIZED as usize && !ctl.is_null() => {
                let _ = (*ctl).SetBounds(client(hwnd));
            }
            WM_MOVE if !ctl.is_null() => {
                let _ = (*ctl).NotifyParentWindowPositionChanged();
            }
            WM_NCDESTROY => {
                let _ = (c.remove)(hwnd, size_hook, ID);
                if !ctl.is_null() {
                    drop(Box::from_raw(data as *mut ICoreWebView2Controller));
                }
            }
            _ => {}
        }
        (c.def)(hwnd, msg, wparam, lparam)
    }
}

//! A YouTube video on the display (21 Dec 2026): a small web view inside the display window, only while a video is on
//! the screen, showing the kept web display page (`web/display.html`), which already plays YouTube in step with the
//! server (play, pause, seek, volume from the console and the phone; it reports `video-status` back). The view is
//! destroyed when the video leaves the screen, so its memory is paid only while a video plays.
//!
//! wry: Windows' WebView2 (Microsoft Edge's engine, part of Windows 11) and a Mac's WKWebView. The old app did this
//! with its Electron display window (electron/main.js: `/display?video=1&desktop=1`, autoplay without a gesture,
//! the page's `window.vfDesktop`); see NOTES.md for how the shell joins it at its SEAM(video).
use raw_window_handle::HasWindowHandle;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(not(windows))]
use std::time::Instant;

/// What the operator is told when Windows has no WebView2 (one line; Windows 11 has it, an old Windows 10 may not).
pub const NO_RUNTIME: &str = "Videos need Microsoft Edge WebView2, which is not on this PC: install the free \
WebView2 Runtime from Microsoft (https://go.microsoft.com/fwlink/p/?LinkId=2124703), then play the video again.";

/// Why there is no view (`Display`: one line for the operator).
#[derive(Debug, Clone, PartialEq)]
pub enum VideoError {
    /// Windows has no WebView2 runtime (the line is `NO_RUNTIME`; the system's own words after it in the log)
    NoRuntime(String),
    /// the window's handle is not one a web view can be put in
    Window(String),
    /// the web view could not be made
    Failed(String),
}
impl std::fmt::Display for VideoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VideoError::NoRuntime(_) => f.write_str(NO_RUNTIME),
            VideoError::Window(e) => write!(f, "The video could not be put in the display window ({e})."),
            VideoError::Failed(e) => write!(f, "The video could not be shown ({e})."),
        }
    }
}
impl std::error::Error for VideoError {}

/// What the view tells its owner (called on the interface thread, while the window's messages are handled).
#[derive(Debug, Clone, PartialEq)]
pub enum VideoEvent {
    /// the page has drawn (it is black until then): milliseconds since `VideoView::new` began; `video`: with the
    /// video box up (false: 3 s after loading without one, e.g. the video left meanwhile; the page as it is)
    Shown { ms: u64, video: bool },
    /// a double-click on the video, its full-screen button or F11: the display's full screen on or off (the page's
    /// vfDesktop.toggleDisplayFullscreen)
    ToggleFullScreen,
    /// Esc on the video: out of full screen
    LeaveFullScreen,
    /// the page did not load (the app's server did not answer): what the web view said
    LoadFailed(String),
    /// a process of the web view stopped (Electron's render-process-gone): the owner makes the view again
    Crashed(String),
    /// anything else the page posted with `window.ipc.postMessage` (tests)
    Page(String),
    /// for the log: how the making goes (WebView2 started, the view made, the page began / finished loading)
    Note(String),
    /// the view could not be made after all (`open` had already answered): the error's `Display` is the operator's line
    Failed(VideoError),
    /// the sign-in window (`VideoOptions::sign_in`): signed in, YouTube's own page came up
    SignedIn,
}

/// How the view is made.
#[derive(Debug, Clone)]
pub struct VideoOptions {
    /// the page: `page_url(base)`
    pub url: String,
    /// WebView2's user-data folder (the app: `<data folder>\webview`), never beside the exe
    pub data_dir: PathBuf,
    /// only 127.0.0.1 is reachable (the app's `--offline`, and every test)
    pub offline: bool,
    /// a video starts with sound without a click (as Electron's `autoplay-policy`); tests turn it off to show it matters
    pub autoplay: bool,
    /// the view's sound off (tests: nothing may be heard)
    pub muted: bool,
    /// more script run first in the page (tests' probes)
    pub extra_script: Option<String>,
    /// not the display's page but YouTube's own sign-in, for a person to use: any https page, the keyboard, no script
    pub sign_in: bool,
}

impl VideoOptions {
    /// The display page of the app's server at `base` (`http://127.0.0.1:<port>`), its folder `<data>\webview`.
    ///
    /// The page is opened by the name `localhost`, as the old app's was: YouTube plays some videos only on a page that
    /// has a name, not a bare number (22 Dec 2026). The view is told that the name is 127.0.0.1 (`args`), so it never
    /// tries IPv6 first.
    pub fn new(base: &str, data: &Path) -> VideoOptions {
        // (tests: a stand-in for YouTube's player, on this computer)
        let player = std::env::var("ACA_VIDEO_PLAYER").ok().filter(|p| p.starts_with("http://localhost:")).map(|p| format!("&player={p}"));
        VideoOptions {
            url: page_url(&base.replacen("//127.0.0.1", "//localhost", 1)) + player.as_deref().unwrap_or(""),
            data_dir: data.join("webview"),
            offline: false,
            autoplay: true,
            muted: false,
            extra_script: None,
            sign_in: false,
        }
    }
    /// YouTube's sign-in, in the same browser profile the display plays its videos with (`<data>\webview`): a person
    /// signs in there themselves; the program sees nothing of it but that YouTube's page came up after it (`SignedIn`).
    pub fn sign_in(data: &Path) -> VideoOptions {
        VideoOptions { url: SIGN_IN.to_string(), sign_in: true, ..VideoOptions::new("http://localhost", data) }
    }
    /// The same window signing out: YouTube's own page comes up after it (`SignedIn` as well).
    pub fn sign_out(data: &Path) -> VideoOptions {
        VideoOptions { url: SIGN_OUT.to_string(), ..VideoOptions::sign_in(data) }
    }
}

/// YouTube's own way out of the account (Settings: "Sign out").
pub const SIGN_OUT: &str = "https://www.youtube.com/logout";
/// Google's own sign-in page for YouTube, and back to YouTube.
pub const SIGN_IN: &str = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2F";

/// YouTube's own page after the sign-in (not the sign-in's last steps on the way to it).
pub fn signed_in(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://www.youtube.com/") else { return false };
    let path = rest.split(['?', '#']).next().unwrap_or("");
    path.is_empty() || path == "feed" || path.starts_with("feed/") || path == "watch"
}

/// Google's page that says no: it does not let people sign in in every program's window. (The operator has another
/// button then: the video in the computer's own browser.)
pub fn refused(url: &str) -> bool {
    url.starts_with("https://accounts.google.") && url.split(['?', '#']).next().is_some_and(|p| p.ends_with("/rejected") || p.contains("/rejected/"))
}

/// The address the old Electron display window loaded (main.js): `video=1` plays videos whatever the layout,
/// `desktop=1` with `window.vfDesktop` (given by the view, as preload.js did) means no "Double-click for full screen"
/// hint, a double-click toggles the display's full screen and the pointer hides after 2 s still.
pub fn page_url(base: &str) -> String {
    format!("{}/display?video=1&desktop=1", base.trim_end_matches('/'))
}

/// The web view's engine on this computer (WebView2's version on Windows), or why there is none.
pub fn runtime() -> Result<String, VideoError> {
    #[cfg(windows)]
    return wv2::version().map_err(VideoError::NoRuntime);
    // (a Mac's WKWebView is part of macOS)
    #[cfg(not(windows))]
    Ok("WKWebView".into())
}

/// Run first in the page (the top document only; it runs in YouTube's frame too and does nothing there):
/// - black until the page shows the video: the whole page hidden on black until `#video` is up (the page's own
///   gradient and the empty slide never show), then two frames later `shown` is posted (and 3 s after loading at the
///   latest, with whatever the page shows then);
/// - `window.vfDesktop` as the old preload.js gave the display window (`toggleDisplayFullscreen`);
/// - YouTube's frame takes no pointer: no hover title, tooltip or "Watch on YouTube" over the video, the page's own
///   pointer rule (hidden after 2 s still) and double-click work over the video too; no scroll bars;
/// - the display's full-screen button at the lower right while the mouse moves (the page lies over the display's own one,
///   which looks the same: crates/shell, `full_button`): `acaFull(words, full)` from the program says what it says (null:
///   no button, on a projector it fills); F11 and Esc do what they do on the display.
///
/// And in YouTube's frame: when it shows words instead of the video (a sign-in asked for, a video that cannot be played),
/// they go to the page (`acaYouTube`; web/display.html tells the operator). The screen's sign-in link, not its words, says
/// that a sign-in is asked for: the words are in the computer's language.
const SCRIPT: &str = r#"(() => {
  if (window.top !== window) {
    if (!/(^|\.)youtube(-nocookie)?\.com$/.test(location.hostname)) return;
    let told = '';
    new MutationObserver(() => {
      const box = document.querySelector('.interstitialViewModelModelContainer, .ytp-error');
      const words = box && box.innerText.trim().split('\n')[0].slice(0, 200);
      if (!words) return;
      let status = '';
      try { status = document.getElementById('movie_player').getPlayerResponse().playabilityStatus.status; } catch (e) {}
      const signIn = status === 'LOGIN_REQUIRED' || !!box.querySelector('a[href^="https://accounts.google.com/"]');
      if (words + signIn === told) return;
      told = words + signIn;
      window.top.postMessage({ acaYouTube: { says: words, signIn } }, '*');
    }).observe(document, { subtree: true, childList: true });
    // A Mac that saves power (Low Power Mode, which a laptop may turn on by itself without its charger) or runs hot starts no
    // video that nobody pressed. A person did, in the program: it is told, and presses here (press_play in this file).
    const play = HTMLMediaElement.prototype.play;
    let refused = false;
    HTMLMediaElement.prototype.play = function () {
      const r = play.apply(this, arguments);
      if (r && r.catch) r.catch(e => { if (e.name === 'NotAllowedError' && !refused) { refused = true; window.top.postMessage({ acaPress: 'ask' }, '*'); } });
      return r;
    };
    addEventListener('message', e => {
      if (e.source !== window.top || !e.data || e.data.acaPress !== 'now') return;
      refused = false;
      const p = document.getElementById('movie_player'), v = document.querySelector('video');
      if (p && p.playVideo) p.playVideo();
      if (v && v.paused) v.play().catch(() => {});
    });
    return;
  }
  // (WebView2's own channel on Windows; wry's window.ipc on a Mac)
  const post = m => { try { (window.ipc || window.chrome.webview).postMessage(m); } catch (e) {} };
  let presses = 0;
  addEventListener('message', e => { if (e.data && e.data.acaPress === 'ask' && window.ipc && presses++ < 5) post('press-play'); });
  Object.defineProperty(window, 'acaPress', { value: () => document.querySelectorAll('iframe').forEach(f => f.contentWindow.postMessage({ acaPress: 'now' }, '*')) });
  const keep = '.video iframe { pointer-events: none !important; } ::-webkit-scrollbar { display: none !important; }';
  let sheet;
  try {
    sheet = new CSSStyleSheet();
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  } catch (e) {
    // (an older Mac's WebKit, before Safari 16.4)
    const own = document.createElement('style');
    document.documentElement.append(own);
    sheet = { replaceSync: css => { own.textContent = css; } };
  }
  sheet.replaceSync('html { background: #000 !important; } body { visibility: hidden !important; } ' + keep);
  Object.defineProperty(window, 'vfDesktop', { value: Object.freeze({
    platform: navigator.platform.startsWith('Mac') ? 'darwin' : 'win32',
    toggleDisplayFullscreen: () => post('toggle-full-screen'),
  }) });
  // the display's full-screen button
  let words = null, full = false, button = null, idle;
  const corners = out => '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="'
    + (out ? 'M8 3H5a2 2 0 0 0-2 2v3M16 3h3a2 2 0 0 1 2 2v3M8 21H5a2 2 0 0 1-2-2v-3M16 21h3a2 2 0 0 0 2-2v-3' : 'M8 3v3a2 2 0 0 1-2 2H3M16 3v3a2 2 0 0 0 2 2h3M8 21v-3a2 2 0 0 0-2-2H3M16 21v-3a2 2 0 0 1 2-2h3') + '"/></svg>';
  const see = on => { if (button) { button.style.opacity = on && words ? 1 : 0; button.style.pointerEvents = on && words ? 'auto' : 'none'; } };
  const draw = () => {
    if (!button) {
      button = document.createElement('button');
      button.style.cssText = 'position:fixed;right:20px;bottom:20px;z-index:2147483647;display:flex;align-items:center;gap:9px;padding:9px 14px;border:1px solid rgba(255,255,255,.24);'
        + 'border-radius:8px;background:rgba(24,26,32,.88);color:#fff;font:500 14px/1.45 "IBM Plex Sans","IBM Plex Sans Arabic","Segoe UI",sans-serif;cursor:pointer;transition:opacity .15s';
      button.addEventListener('mouseenter', () => { button.style.background = 'rgba(58,62,72,.95)'; });
      button.addEventListener('mouseleave', () => { button.style.background = 'rgba(24,26,32,.88)'; });
      // (a second press of the same double-click is not another one)
      button.addEventListener('click', e => { e.stopPropagation(); if (e.detail < 2) post('toggle-full-screen'); });
      button.addEventListener('dblclick', e => e.stopPropagation());
      (document.body || document.documentElement).append(button);
    }
    button.dir = /[\u0600-\u06ff]/.test(words) ? 'rtl' : 'ltr';
    button.innerHTML = corners(!full);
    button.append(words);
  };
  Object.defineProperty(window, 'acaFull', { value: (w, f) => { words = w; full = f; if (words) draw(); see(false); } });
  addEventListener('mousemove', () => { if (!words) return; see(true); clearTimeout(idle); idle = setTimeout(() => see(false), 2000); }, true);
  addEventListener('keydown', e => {
    if (e.key !== 'F11' && e.key !== 'Escape') return;
    e.preventDefault();
    post(e.key === 'F11' ? 'toggle-full-screen' : 'leave-full-screen');
  }, true);
  let shown = false;
  const reveal = video => {
    if (shown) return;
    shown = true;
    sheet.replaceSync(keep);
    requestAnimationFrame(() => requestAnimationFrame(() => post(video ? 'shown' : 'shown-page')));
  };
  const up = () => { const v = document.getElementById('video'); return !!v && !v.hidden; };
  // (seen as it happens: with YouTube out of reach the page takes the video box down again within the same frame)
  new MutationObserver((_, mo) => { if (up()) { mo.disconnect(); reveal(true); } })
    .observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['hidden'] });
  // no video box 3 s after the page loaded: the page as it is, as the old display window showed it
  addEventListener('DOMContentLoaded', () => setTimeout(() => reveal(up()), 3000));
})();"#;

mod capture;
#[cfg(windows)]
mod win2;
#[cfg(windows)]
pub use win2::VideoView;

/// The web view inside a window. Not `Send`: made, used and dropped on the interface thread (iced's `update` and
/// `window::run` run there). Dropping it closes the page and destroys the view; its browser processes end by themselves
/// within a few seconds (see NOTES.md for the measured times).
#[cfg(not(windows))]
pub struct VideoView {
    view: wry::WebView,
    #[cfg(windows)]
    fit: Option<win::Fit>,
    started: Instant,
}

#[cfg(not(windows))]
impl VideoView {
    /// Makes the view inside `parent` (the display window: its raw handle, e.g. from iced's `window::run`), filling it
    /// and following its size, black until the page has drawn, never taking the keyboard. `on_event` is called on this
    /// thread.
    pub fn new<W: HasWindowHandle + ?Sized>(parent: &W, o: VideoOptions, on_event: impl Fn(VideoEvent) + 'static) -> Result<VideoView, VideoError> {
        let started = Instant::now();
        runtime()?;
        let handle = parent.window_handle().map_err(|e| VideoError::Window(e.to_string()))?;
        // (an absolute folder: WebView2's browser process does not read a relative one from this program's folder)
        let mut o = o;
        o.data_dir = std::path::absolute(&o.data_dir).unwrap_or(o.data_dir);
        std::fs::create_dir_all(&o.data_dir).map_err(|e| VideoError::Failed(format!("{}: {e}", o.data_dir.display())))?;
        let on: Rc<dyn Fn(VideoEvent)> = Rc::new(on_event);
        // (a panic inside the library is an Err for the operator, never the program's end)
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(&handle, &o, on.clone(), started)));
        let view = match made {
            Ok(r) => r?,
            Err(_) => return Err(VideoError::Failed("the web view stopped while it was being made".into())),
        };
        #[allow(unused_mut)]
        let mut v = VideoView { view, #[cfg(windows)] fit: None, started };
        #[cfg(windows)]
        {
            v.fit = win::after(&handle, &v.view, &o, on);
        }
        Ok(v)
    }

    /// The view made again at the window's size now (Windows and a Mac follow the window by themselves; for a shell
    /// that wants to be sure after a full-screen change).
    pub fn fit(&self) {
        #[cfg(windows)]
        if let Some(f) = &self.fit {
            f.now();
        }
    }
    /// When `new` began.
    pub fn started(&self) -> Instant {
        self.started
    }
    /// wry's view (tests: scripts, the focus).
    pub fn webview(&self) -> &wry::WebView {
        &self.view
    }
    /// The view's browser process (Windows; the others are its children).
    pub fn browser_pid(&self) -> Option<u32> {
        #[cfg(windows)]
        return win::browser_pid(&self.view);
        #[cfg(not(windows))]
        None
    }
    /// WebView2's user-data folder as the view uses it (Windows).
    pub fn data_folder(&self) -> Option<String> {
        #[cfg(windows)]
        return win::data_folder(&self.view);
        #[cfg(not(windows))]
        None
    }
    /// Kept on this thread for a caller that can only carry `Send` values (iced's `window::run` closure): see `Held`.
    pub fn hold(self) -> Held {
        hold_view(self)
    }
    /// The view exists (always, the old way: `new` waited for it).
    pub fn ready(&self) -> bool {
        true
    }
    /// Runs a script in the page; `done` gets its result as JSON (tests).
    pub fn eval(&self, js: &str, done: impl Fn(String) + Send + 'static) {
        let _ = self.view.evaluate_script_with_callback(js, done);
    }
    /// The keyboard given to the view (tests).
    pub fn focus(&self) {
        let _ = self.view.focus();
    }
    /// What the view drew, as a PNG file (tests).
    pub fn capture_png(&self, path: PathBuf) {
        #[cfg(windows)]
        {
            use wry::WebViewExtWindows;
            wv2::capture(&self.view.webview(), path);
        }
        #[cfg(not(windows))]
        let _ = path;
    }
}

/// `Held` for a view (both ways of making it).
pub(crate) fn hold_view(v: VideoView) -> Held {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    HELD.with(|h| h.borrow_mut().push((id, v)));
    Held(Arc::new(HeldIn { id, thread: std::thread::current().id() }))
}

#[cfg(not(windows))]
impl Drop for VideoView {
    fn drop(&mut self) {
        // our size hook off the window first; then wry closes the page and destroys its window (the field's drop)
        #[cfg(windows)]
        if let Some(f) = self.fit.take() {
            f.detach();
        }
    }
}

/// `VideoView::new` then `hold`: what the shell calls inside `window::run` (whose closure and answer must be `Send`).
pub fn open<W: HasWindowHandle + ?Sized>(parent: &W, o: VideoOptions, on_event: impl Fn(VideoEvent) + 'static) -> Result<Held, VideoError> {
    VideoView::new(parent, o, on_event).map(VideoView::hold)
}

static NEXT: AtomicU64 = AtomicU64::new(1);
thread_local! {
    static HELD: RefCell<Vec<(u64, VideoView)>> = const { RefCell::new(Vec::new()) };
}

/// A view kept on the interface thread, as a value that can travel in a message. The view lives until the last clone
/// is dropped, which must happen on that thread (iced's `update`); dropped on another thread it would stay until the
/// program ends.
#[derive(Clone)]
pub struct Held(Arc<HeldIn>);
struct HeldIn {
    id: u64,
    thread: std::thread::ThreadId,
}
impl Held {
    /// The view, on the interface thread (None elsewhere, or when it is gone).
    pub fn with<R>(&self, f: impl FnOnce(&VideoView) -> R) -> Option<R> {
        if std::thread::current().id() != self.0.thread {
            return None;
        }
        HELD.with(|h| h.borrow().iter().find(|x| x.0 == self.0.id).map(|x| f(&x.1)))
    }
}
impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Held({})", self.0.id)
    }
}
impl Drop for HeldIn {
    fn drop(&mut self) {
        if std::thread::current().id() != self.thread {
            return;
        }
        // (taken out first: wry's drop runs outside the borrow)
        let v = HELD.try_with(|h| {
            let mut h = h.borrow_mut();
            h.iter().position(|x| x.0 == self.id).map(|i| h.remove(i).1)
        });
        drop(v);
    }
}

fn args(o: &VideoOptions) -> String {
    // wry's own (no mini menu, no SmartScreen), Electron's (autoplay-policy; the display is never slowed when it is
    // covered or in the background: main.js's switches and backgroundThrottling false), no browser traffic of its own
    let mut a = String::from(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-background-timer-throttling \
         --disable-renderer-backgrounding --disable-backgrounding-occluded-windows --disable-background-networking \
         --disable-component-update --no-pings",
    );
    if o.autoplay {
        a.push_str(" --autoplay-policy=no-user-gesture-required");
    }
    if o.offline {
        // every name but this PC's unknown, and anything else sent to a closed port: only this PC is reached
        a.push_str(" --proxy-server=http://127.0.0.1:9 \"--host-resolver-rules=MAP localhost 127.0.0.1 , MAP * ~NOTFOUND , EXCLUDE 127.0.0.1\"");
    } else {
        // (the app's own page is at localhost: at 127.0.0.1 at once, without asking for ::1 first)
        a.push_str(" \"--host-resolver-rules=MAP localhost 127.0.0.1\"");
    }
    a
}

/// The page may only stay on the app's own server (a file dropped on it, a link): nothing else is opened.
fn allowed(home: &str, url: &str) -> bool {
    url == "about:blank" || url.starts_with(home)
}
/// The same on a Mac, which asks for the pages inside the page as well (YouTube's player in its frame, and the frames in
/// that) without saying which it is. Our own page never leaves itself, and nothing in it is a link.
#[cfg_attr(windows, allow(dead_code))]
fn allowed_mac(home: &str, url: &str) -> bool {
    allowed(home, url) || url.starts_with("about:") || url.starts_with("https://")
}
fn origin(url: &str) -> String {
    match url.find("://").map(|i| i + 3) {
        Some(s) => match url[s..].find('/') {
            Some(e) => url[..s + e + 1].to_string(),
            None => format!("{url}/"),
        },
        None => url.to_string(),
    }
}

/// A Mac: YouTube's player stands in a frame of our own page, and Safari's engine takes the cookies of a site in a frame for
/// a tracker's and keeps them back. So the sign-in never reached the player, and YouTube asked for it again after every
/// sign-in (24 Dec 2026, on a real Mac). It is turned off for the app's own web store, which only ever opens YouTube; Safari's
/// is another. There is no public name for it in a program that is not a browser: the store is asked whether it knows it.
#[cfg(target_os = "macos")]
fn let_the_sign_in_reach_the_player() -> bool {
    use objc2::runtime::{AnyClass, NSObject, NSObjectProtocol};
    use objc2::{msg_send, rc::Retained, sel};
    let Some(class) = AnyClass::get(c"WKWebsiteDataStore") else { return false };
    // SAFETY: on the interface thread, as the making is; both names take and give what WebKit's own headers say
    unsafe {
        let store: Option<Retained<NSObject>> = msg_send![class, defaultDataStore];
        let Some(store) = store.filter(|s| s.respondsToSelector(sel!(_setResourceLoadStatisticsEnabled:))) else { return false };
        let _: () = msg_send![&*store, _setResourceLoadStatisticsEnabled: false];
    }
    true
}

/// A Mac: Safari's engine stops drawing a page whose window is covered. With one screen the console covers the display, so
/// the video never said that it drew: no live preview, and after 8 s the view was made again and the video began again
/// (24 Dec 2026). On Windows it is a switch (`--disable-backgrounding-occluded-windows` above); this is WebKit's.
#[cfg(target_os = "macos")]
fn keep_drawing_when_covered(view: &objc2_app_kit::NSView) {
    use objc2::{msg_send, runtime::NSObjectProtocol, sel};
    if view.respondsToSelector(sel!(_setWindowOcclusionDetectionEnabled:)) {
        // SAFETY: WebKit's own setting of this view, which says that it knows it
        let _: () = unsafe { msg_send![view, _setWindowOcclusionDetectionEnabled: false] };
        // (it looks at the setting only when something about the view changes: macOS 15 had already found the window covered)
        view.setHidden(true);
        view.setHidden(false);
    }
}

/// A Mac: Play pressed in the page for the person who pressed it in the program (a script handed to a web view counts as its
/// person's doing, and goes on with the page's message into YouTube's frame). Safari's engine had not let the video begin:
/// it starts none that nobody pressed while the Mac saves power or runs hot (24 Dec 2026: the user's, off its charger).
#[cfg(target_os = "macos")]
fn press_play(view: &objc2_app_kit::NSView) {
    use objc2::{msg_send, runtime::NSObject};
    let js = objc2_foundation::NSString::from_str("window.acaPress && acaPress()");
    let told: Option<&block2::Block<dyn Fn(*mut NSObject, *mut NSObject)>> = None;
    // SAFETY: WKWebView's own public call, on the interface thread
    let _: () = unsafe { msg_send![view, evaluateJavaScript: &*js, completionHandler: told] };
}

#[cfg(not(windows))]
fn build(handle: &raw_window_handle::WindowHandle<'_>, o: &VideoOptions, on: Rc<dyn Fn(VideoEvent)>, started: Instant) -> Result<wry::WebView, VideoError> {
    #[cfg(target_os = "macos")]
    if !let_the_sign_in_reach_the_player() {
        on(VideoEvent::Note("this Mac keeps YouTube's sign-in from its player".into()));
    }
    let mut ctx = wry::WebContext::new(Some(o.data_dir.clone()));
    let sign_in = o.sign_in;
    let home = if sign_in { "https://".to_string() } else { origin(&o.url) };
    let (ipc, load) = (on.clone(), on.clone());
    // (the view itself, for what its page asks; held weakly: the page's messages belong to it)
    #[cfg(target_os = "macos")]
    let itself: Rc<std::cell::RefCell<Option<objc2::rc::Weak<objc2_app_kit::NSView>>>> = Rc::default();
    #[cfg(target_os = "macos")]
    let me = itself.clone();
    let mut b = wry::WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url(&o.url)
        .with_background_color((0, 0, 0, 255))
        .with_visible(true)
        // (a person types in the sign-in)
        .with_focused(sign_in)
        .with_autoplay(o.autoplay)
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_back_forward_navigation_gestures(false)
        .with_clipboard(false)
        // (in YouTube's frame too: its words)
        .with_initialization_script_for_main_only(if sign_in { "" } else { SCRIPT }, false)
        .with_ipc_handler(move |r| {
            #[cfg(target_os = "macos")]
            if r.body() == "press-play" {
                if let Some(v) = me.borrow().as_ref().and_then(|v| v.load()) {
                    ipc(VideoEvent::Note("the Mac let no video begin by itself (it saves power, or runs hot): Play is pressed for you".into()));
                    press_play(&v);
                }
                return;
            }
            let e = match r.body().as_str() {
                "shown" => VideoEvent::Shown { ms: started.elapsed().as_millis() as u64, video: true },
                "shown-page" => VideoEvent::Shown { ms: started.elapsed().as_millis() as u64, video: false },
                "toggle-full-screen" => VideoEvent::ToggleFullScreen,
                "leave-full-screen" => VideoEvent::LeaveFullScreen,
                m => VideoEvent::Page(m.to_string()),
            };
            ipc(e);
        })
        .with_on_page_load_handler(move |e, url| {
            if sign_in {
                if matches!(e, wry::PageLoadEvent::Finished) && signed_in(&url) {
                    load(VideoEvent::SignedIn);
                } else if matches!(e, wry::PageLoadEvent::Finished) && refused(&url) {
                    load(VideoEvent::Note("Google does not let this window sign in".into()));
                }
                return;
            }
            let what = if matches!(e, wry::PageLoadEvent::Started) { "began" } else { "finished" };
            load(VideoEvent::Note(format!("the display page {what} loading after {} ms", started.elapsed().as_millis())));
        })
        .with_navigation_handler(move |url| allowed_mac(&home, &url))
        // (the display is never slowed: covered, on another Space, the program behind another one)
        .with_background_throttling(wry::BackgroundThrottlingPolicy::Disabled)
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        // (no browser prompt ever: autoplay yes, the rest no; the page asks for nothing else)
        .with_permission_handler(|k| match k {
            wry::PermissionKind::Autoplay => wry::PermissionResponse::Allow,
            _ => wry::PermissionResponse::Deny,
        });
    if let Some(s) = &o.extra_script {
        // (in YouTube's frame, which is where it does something: on a Mac only when asked, on Windows always. A video's sound
        // never came on a Mac, 24 Dec 2026)
        b = b.with_initialization_script_for_main_only(s.as_str(), false);
    }
    #[cfg(target_os = "macos")]
    {
        use wry::WebViewBuilderExtDarwin;
        b = b.with_on_web_content_process_terminate_handler(move || on(VideoEvent::Crashed("the page's process stopped".into())));
    }
    #[cfg(windows)]
    let made = {
        use wry::WebViewBuilderExtWindows;
        let (w, h) = win::client_size(handle);
        b.with_additional_browser_args(args(o))
            .with_browser_accelerator_keys(false)
            .with_default_context_menus(false)
            // a child view the window's size, kept so by our own size hook (wry's "fill the window" mode leaves its
            // own window behind in the display when dropped)
            .with_bounds(wry::Rect { position: wry::dpi::PhysicalPosition::new(0, 0).into(), size: wry::dpi::PhysicalSize::new(w, h).into() })
            .build_as_child(handle)
    };
    #[cfg(not(windows))]
    let made = {
        let _ = args(o);
        // a Mac: a child of the window's own view, as large as it and following its size. (Not wry's own mode for a whole
        // window: it puts a view of its own in place of the window's and leaves it there when the web view goes, so after
        // its first video the display would have stayed black.)
        b.with_accept_first_mouse(false).build_as_child(handle).inspect(|v| {
            #[cfg(target_os = "macos")]
            {
                use objc2_app_kit::{NSAutoresizingMaskOptions as Mask, NSView};
                use wry::WebViewExtMacOS;
                let v = v.webview();
                let v: &NSView = &v;
                *itself.borrow_mut() = Some(objc2::rc::Weak::new(v));
                keep_drawing_when_covered(v);
                // SAFETY: on the interface thread, as the making is
                if let Some(whole) = unsafe { v.superview() } {
                    v.setFrame(whole.bounds());
                }
                v.setAutoresizingMask(Mask::ViewWidthSizable | Mask::ViewHeightSizable);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = v;
        })
    };
    made.map_err(|e| VideoError::Failed(e.to_string()))
}

/// WebView2's version and its own picture of the page (both ways of making the view)
#[cfg(windows)]
mod wv2 {
    use webview2_com::CapturePreviewCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows::Win32::System::Com::STREAM_SEEK_SET;

    /// WebView2's version (what wry's webview_version does, without its Linux feature): answers at once
    pub fn version() -> Result<String, String> {
        let mut v = windows::core::PWSTR::null();
        unsafe { GetAvailableCoreWebView2BrowserVersionString(windows::core::PCWSTR::null(), &mut v) }.map_err(|e| e.message())?;
        let s = webview2_com::take_pwstr(v);
        if s.trim().is_empty() { Err("no version".into()) } else { Ok(s) }
    }
    /// what the view drew, into a PNG file (tests)
    pub fn capture(wv: &ICoreWebView2, path: std::path::PathBuf) {
        let Some(stream) = (unsafe { windows::Win32::UI::Shell::SHCreateMemStream(None) }) else { return };
        let s2 = stream.clone();
        let done = CapturePreviewCompletedHandler::create(Box::new(move |r| {
            r?;
            unsafe { s2.Seek(0, STREAM_SEEK_SET, None)? };
            let (mut out, mut buf) = (Vec::new(), vec![0u8; 1 << 16]);
            loop {
                let mut n = 0u32;
                let _ = unsafe { s2.Read(buf.as_mut_ptr() as *mut _, buf.len() as u32, Some(&mut n)) };
                if n == 0 {
                    break;
                }
                out.extend_from_slice(&buf[..n as usize]);
            }
            let _ = std::fs::write(&path, out);
            Ok(())
        }));
        let _ = unsafe { wv.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &done) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses() {
        assert_eq!(page_url("http://127.0.0.1:5320/"), "http://127.0.0.1:5320/display?video=1&desktop=1");
        assert_eq!(origin("http://127.0.0.1:5320/display?video=1"), "http://127.0.0.1:5320/");
        let home = origin(&page_url("http://127.0.0.1:5320"));
        assert!(allowed(&home, "http://127.0.0.1:5320/display?video=1&desktop=1"));
        assert!(!allowed(&home, "http://127.0.0.1:53200/x"));
        assert!(!allowed(&home, "https://www.youtube.com/watch?v=x"));
        assert!(!allowed(&home, "file:///C:/Users/x.mp4"));
        for (u, yes) in [
            ("http://127.0.0.1:5320/display?video=1&desktop=1", true), ("https://www.youtube.com/embed/x?autoplay=1", true), ("about:srcdoc", true),
            ("file:///Users/x/x.mp4", false), ("http://127.0.0.1:53200/x", false), ("http://example.com/", false),
        ] {
            assert_eq!(allowed_mac(&home, u), yes, "{u}");
        }
        let o = VideoOptions { offline: true, ..VideoOptions::new("http://127.0.0.1:5320", Path::new("d")) };
        assert!(args(&o).contains("--autoplay-policy=no-user-gesture-required") && args(&o).contains("EXCLUDE 127.0.0.1"));
        // the page by a name (YouTube), the name known without asking
        assert_eq!(o.url, "http://localhost:5320/display?video=1&desktop=1");
        let on = VideoOptions::new("http://127.0.0.1:5320", Path::new("d"));
        assert!(args(&on).contains("MAP localhost 127.0.0.1") && !args(&on).contains("NOTFOUND"));
        // the sign-in window shares the display's browser profile: the same folder and the same switches
        let s = VideoOptions::sign_in(Path::new("d"));
        assert_eq!((s.data_dir.clone(), args(&s)), (on.data_dir.clone(), args(&on)));
        for (u, yes) in [
            ("https://www.youtube.com/", true), ("https://www.youtube.com/?themeRefresh=1", true), ("https://www.youtube.com/feed/subscriptions", true),
            ("https://www.youtube.com/signin?action_handle_signin=true&next=%2F", false), ("https://accounts.google.com/ServiceLogin?service=youtube", false),
            ("https://accounts.youtube.com/accounts/SetSID", false), ("https://www.youtube.com.evil.example/", false),
        ] {
            assert_eq!(signed_in(u), yes, "{u}");
        }
        for (u, no) in [
            ("https://accounts.google.com/v3/signin/rejected?continue=https%3A%2F%2Fwww.youtube.com%2F&rrk=46", true), ("https://accounts.google.com/signin/rejected", true),
            ("https://accounts.google.com/v3/signin/identifier?continue=x%2Frejected", false), ("https://www.youtube.com/rejected", false),
        ] {
            assert_eq!(refused(u), no, "{u}");
        }
        assert_eq!(o.data_dir, Path::new("d").join("webview"));
        assert!(VideoError::NoRuntime("x".into()).to_string().starts_with("Videos need Microsoft Edge WebView2"));
    }
}

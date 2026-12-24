//! The display's picture on a Mac while a video plays there: live in the console's preview (`Platform::mirror`), and for a TV
//! (`Grab`, tv.rs). WebKit gives a picture of the video's page when asked, moving video and all, without the leave to record
//! the screen that a Mac asks for anything else that looks at windows. (Windows' desktop draws one window in another by
//! itself: windows.rs.)
use super::Mirror;
use crate::rules::Rect;
use block2::RcBlock;
use dispatch2::{DispatchQueue, run_on_main};
use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{MainThreadMarker, MainThreadOnly, class, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSImage, NSView, NSViewLayerContentsRedrawPolicy};
use objc2_foundation::{NSError, NSNumber, NSPoint, NSRect, NSSize};
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// The preview's pictures: 15 a second at most, and in at most a third of the time.
const EACH: Duration = Duration::from_millis(66);
/// A TV's pictures are this wide at most.
const TV: f64 = 1280.0;

/// The view behind a window's number (its content view), while it is there.
fn view_of(h: isize, mtm: MainThreadMarker) -> Option<Retained<NSView>> {
    NSApplication::sharedApplication(mtm).windows().iter().filter_map(|w| w.contentView()).find(|v| Retained::as_ptr(v) as isize == h)
}
/// The video's page in it, while one is up.
fn page_in(v: &NSView) -> Option<Retained<NSView>> {
    v.subviews().iter().find(|s| unsafe { msg_send![&**s, isKindOfClass: class!(WKWebView)] })
}
/// The page as it is now, `width` points wide; `done` is called on the interface thread.
fn snapshot(page: &NSView, width: f64, done: impl Fn(Option<Retained<NSImage>>) + 'static) {
    let told = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| done(unsafe { Retained::retain(image) }));
    // SAFETY: WebKit's own calls, on the interface thread; the block is kept until it was called
    unsafe {
        let how: Retained<NSObject> = msg_send![class!(WKSnapshotConfiguration), new];
        let _: () = msg_send![&*how, setSnapshotWidth: &*NSNumber::new_f64(width)];
        let _: () = msg_send![&*how, setAfterScreenUpdates: false];
        let _: () = msg_send![page, takeSnapshotWithConfiguration: &*how, completionHandler: &*told];
    }
}

// ------------------------------------------------------------------ in the console's preview

define_class!(
    /// The picture over the preview: the mouse goes through it.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "AcaPicture"]
    struct Picture;

    impl Picture {
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _: NSPoint) -> *mut NSView {
            null_mut()
        }
    }
);

struct Follow {
    page: Retained<NSView>,
    view: Retained<Picture>,
    /// how wide the whole page is in the preview (points)
    wide: Cell<f64>,
    seen: Cell<bool>,
    gone: Cell<bool>,
    /// which of its times in sight this is: the pictures of an earlier one stop
    turn: Cell<u32>,
}
struct Live(Rc<Follow>);

pub fn mirror(display: isize, console: isize) -> Option<Box<dyn Mirror>> {
    let mtm = MainThreadMarker::new()?;
    let (page, console) = (page_in(&*view_of(display, mtm)?)?, view_of(console, mtm)?);
    let view: Retained<Picture> = unsafe { msg_send![Picture::alloc(mtm), init] };
    view.setWantsLayer(true);
    view.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::Never);
    view.setHidden(true);
    console.addSubview(&view);
    Some(Box::new(Live(Rc::new(Follow { page, view, wide: Cell::new(0.0), seen: Cell::default(), gone: Cell::default(), turn: Cell::default() }))))
}
impl Mirror for Live {
    fn show(&self, at: Option<(Rect, Rect)>) {
        let f = &self.0;
        let Some((at, of)) = at else {
            f.seen.set(false);
            f.view.setHidden(true);
            return;
        };
        // (the console's view counts from its top, as the rules do; a layer's part of its picture from the bottom)
        f.view.setFrame(NSRect::new(NSPoint::new(at.x as f64, at.y as f64), NSSize::new(at.width as f64, at.height as f64)));
        let all = f.page.bounds().size;
        let (w, h) = (all.width.max(1.0), all.height.max(1.0));
        let part = NSRect::new(
            NSPoint::new(of.x as f64 / w, 1.0 - (of.y + of.height) as f64 / h),
            NSSize::new(of.width as f64 / w, of.height as f64 / h),
        );
        if let Some(l) = f.view.layer() {
            let _: () = unsafe { msg_send![&*l, setContentsRect: part] };
        }
        f.wide.set((at.width as f64 * w / of.width.max(1) as f64).round());
        f.view.setHidden(false);
        if !f.seen.replace(true) {
            f.turn.set(f.turn.get() + 1);
            next(f.clone(), f.turn.get());
        }
    }
}
impl Drop for Live {
    fn drop(&mut self) {
        self.0.gone.set(true);
        self.0.view.removeFromSuperview();
    }
}

/// The interface thread's own things handed from one of its turns to a later one.
struct Mine<T>(T);
unsafe impl<T> Send for Mine<T> {}
impl<T> Mine<T> {
    fn take(self) -> T {
        self.0
    }
}
/// One picture, and the next after it, for as long as the preview is seen.
fn next(f: Rc<Follow>, turn: u32) {
    if f.gone.get() || !f.seen.get() || f.turn.get() != turn {
        return;
    }
    let (t, me) = (Instant::now(), f.clone());
    snapshot(&f.page, f.wide.get(), move |image| {
        if me.gone.get() {
            return;
        }
        if let (Some(i), Some(l)) = (&image, me.view.layer()) {
            let _: () = unsafe { msg_send![&*l, setContents: &**i] };
        }
        let took = t.elapsed();
        let (wait, again) = (EACH.saturating_sub(took).max(took * 2), Mine(me.clone()));
        if let Ok(when) = wait.try_into() {
            let _ = DispatchQueue::main().after(when, move || next(again.take(), turn));
        }
    });
}

// ------------------------------------------------------------------ for a TV

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageGetWidth(i: *const c_void) -> usize;
    fn CGImageGetHeight(i: *const c_void) -> usize;
    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGColorSpaceRelease(s: *mut c_void);
    fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bits: usize, row: usize, space: *mut c_void, info: u32) -> *mut c_void;
    fn CGContextDrawImage(c: *mut c_void, r: NSRect, i: *const c_void);
    fn CGContextRelease(c: *mut c_void);
}
/// (width, height, BGRX)
type Pixels = (u32, u32, Vec<u8>);
fn pixels(image: &NSImage) -> Option<Pixels> {
    // SAFETY: the image lives through this; what is made here is let go here; the buffer is as large as said
    unsafe {
        let i = image.CGImageForProposedRect_context_hints(null_mut(), None, None)?;
        let i: *const c_void = Retained::as_ptr(&i).cast();
        let (w, h) = (CGImageGetWidth(i), CGImageGetHeight(i));
        if w == 0 || h == 0 {
            return None;
        }
        let mut px = vec![0u8; w * h * 4];
        let space = CGColorSpaceCreateDeviceRGB();
        // (kCGImageAlphaNoneSkipFirst, kCGBitmapByteOrder32Little)
        let c = CGBitmapContextCreate(px.as_mut_ptr().cast(), w, h, 8, w * 4, space, 6 | 2 << 12);
        CGColorSpaceRelease(space);
        if c.is_null() {
            return None;
        }
        CGContextDrawImage(c, NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w as f64, h as f64)), i);
        CGContextRelease(c);
        Some((w as u32, h as u32, px))
    }
}

/// The display's picture, again and again, from a thread of its own (tv.rs).
#[derive(Default)]
pub struct Grab {
    last: Option<Pixels>,
}
impl Grab {
    /// None: no display, or no video on it.
    pub fn take(&mut self, display: isize) -> Option<(u32, u32, &[u8])> {
        let (tx, rx) = channel();
        let asked = run_on_main(move |mtm| {
            let Some(page) = view_of(display, mtm).and_then(|v| page_in(&v)) else { return false };
            let scale = page.window().map_or(1.0, |w| w.backingScaleFactor());
            snapshot(&page, page.bounds().size.width.min(TV / scale), move |image| {
                let _ = tx.send(image.and_then(|i| pixels(&i)));
            });
            true
        });
        if !asked {
            return None;
        }
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(Some(p)) => self.last = Some(p),
            // (one that did not come in time: the last one stands)
            Ok(None) | Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
        }
        self.last.as_ref().map(|(w, h, px)| (*w, *h, px.as_slice()))
    }
}

//! The display's own picture, for a TV (24 Dec 2026, the user cast to a Chromecast: "when I opened a video, it got stuck and
//! would not show the video, but only one frame from it"). The browser that casts opens web/display.html with nobody signed in
//! to YouTube, which then shows a video's first picture and no more. So while a video plays such a page shows what the
//! program's display shows (crates/app/src/tv.rs sends it): here is which window that is, and its picture.
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};

pub use crate::platform::Grab;

static DISPLAY: AtomicIsize = AtomicIsize::new(0);
/// The display's window, while it is open (always None on a Mac: nothing takes its picture there yet).
pub fn display() -> Option<isize> {
    Some(DISPLAY.load(Relaxed)).filter(|h| *h != 0)
}
pub(crate) fn display_is(h: Option<isize>) {
    DISPLAY.store(h.unwrap_or(0), Relaxed);
}

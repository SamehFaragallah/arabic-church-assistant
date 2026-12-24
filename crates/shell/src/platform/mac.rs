//! A Mac. NOT COMPILED, NOT TESTED (written on Windows; build it on the user's Mac and check each piece).
//! The screens and window placing through AppKit (objc2); the rest through the Mac's own command-line tools
//! (caffeinate, osascript, pbcopy, open), which keeps this small. No tray (the old app's was a menu-bar icon: left for
//! later) and no sleep notices (NSWorkspace's would need an observer object: left for later).
use super::{Pick, Platform, Tray};
use crate::rules::{NativeBox, Rect, Screen, TrayItem, TrayMenu, Win};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSView};
use objc2_foundation::{NSNumber, NSPoint, NSRect, NSSize, NSString};
use raw_window_handle::RawWindowHandle;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Mac {
    caffeinate: Mutex<Option<Child>>,
}

/// AppKit counts y up from the bottom of the main screen; the rules count down from its top.
fn flip(r: NSRect, main_h: f64) -> Rect {
    Rect::new(r.origin.x.round() as i32, (main_h - r.origin.y - r.size.height).round() as i32, r.size.width.round() as i32, r.size.height.round() as i32)
}

fn osascript(script: &str) -> Option<String> {
    let out = Command::new("osascript").arg("-e").arg(script).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}
fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

impl Platform for Mac {
    fn name(&self) -> &'static str {
        "darwin"
    }
    fn screens(&self) -> Vec<Screen> {
        let Some(mtm) = MainThreadMarker::new() else { return vec![] };
        let all = NSScreen::screens(mtm);
        let main_h = all.iter().next().map_or(0.0, |s| s.frame().size.height);
        all.iter()
            .enumerate()
            .map(|(i, s)| {
                let id = unsafe { s.deviceDescription().objectForKey(&NSString::from_str("NSScreenNumber")) }
                    .and_then(|n| n.downcast::<NSNumber>().ok())
                    .map_or(i as i64, |n| n.unsignedIntValue() as i64);
                Screen {
                    id,
                    name: s.localizedName().to_string(),
                    bounds: flip(s.frame(), main_h),
                    work_area: flip(s.visibleFrame(), main_h),
                    scale: s.backingScaleFactor(),
                    dip: 1.0,
                    primary: i == 0,
                }
            })
            .collect()
    }
    fn place(&self, window: RawWindowHandle, r: Rect) -> bool {
        let RawWindowHandle::AppKit(h) = window else { return false };
        let Some(mtm) = MainThreadMarker::new() else { return false };
        let main_h = NSScreen::screens(mtm).iter().next().map_or(0.0, |s| s.frame().size.height);
        let view: &NSView = unsafe { h.ns_view.cast().as_ref() };
        let Some(w) = view.window() else { return false };
        let frame = NSRect::new(NSPoint::new(r.x as f64, main_h - r.y as f64 - r.height as f64), NSSize::new(r.width as f64, r.height as f64));
        w.setFrame_display(frame, true);
        true
    }
    fn window(&self, window: RawWindowHandle) -> Option<Win> {
        let RawWindowHandle::AppKit(h) = window else { return None };
        let mtm = MainThreadMarker::new()?;
        let main_h = NSScreen::screens(mtm).iter().next().map_or(0.0, |s| s.frame().size.height);
        let view: &NSView = unsafe { h.ns_view.cast().as_ref() };
        let w = view.window()?;
        let rect = flip(w.frame(), main_h);
        // (its title is 28 pt high)
        Some(Win { rect, full_screen: false, minimized: w.isMiniaturized(), maximized: w.isZoomed(), inside: (rect.width, (rect.height - 28).max(0)) })
    }
    fn display_switch(&self, _arg: &str) -> bool {
        false
    }
    fn keep_awake(&self, on: bool) {
        let mut c = self.caffeinate.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut old) = c.take() {
            let _ = old.kill();
            let _ = old.wait();
        }
        if on {
            // -d: the screens awake too; -w: ends with this program
            *c = Command::new("caffeinate").args(["-d", "-i", "-w", &std::process::id().to_string()]).stdin(Stdio::null()).spawn().ok();
        }
    }
    fn pick(&self, _owner: Option<isize>, what: Pick) -> Vec<PathBuf> {
        let (prompt, many) = match what {
            Pick::Recording => ("Test with a recording or video", false),
            Pick::Images => ("Add pictures", true),
            Pick::Sounds => ("Add sounds", true),
            Pick::SongDb => ("The song database", false),
        };
        let script = if many {
            format!("set fs to choose file with prompt {} with multiple selections allowed\nset out to \"\"\nrepeat with f in fs\nset out to out & POSIX path of f & linefeed\nend repeat\nreturn out", quote(prompt))
        } else {
            format!("POSIX path of (choose file with prompt {})", quote(prompt))
        };
        osascript(&script).map(|s| s.lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect()).unwrap_or_default()
    }
    fn save(&self, _owner: Option<isize>, name: &str, bytes: &[u8]) -> bool {
        osascript(&format!("POSIX path of (choose file name with prompt \"Save as text\" default name {})", quote(name)))
            .is_some_and(|p| std::fs::write(p, bytes).is_ok())
    }
    fn clipboard_png(&self) -> Option<Vec<u8>> {
        // the clipboard's picture as PNG data, written to a file by AppleScript
        let tmp = std::env::temp_dir().join(format!("aca-paste-{}.png", std::process::id()));
        let script = format!(
            "set p to (the clipboard as «class PNGf»)\nset f to open for access (POSIX file {}) with write permission\nset eof f to 0\nwrite p to f\nclose access f",
            quote(&tmp.to_string_lossy())
        );
        osascript(&script)?;
        let png = std::fs::read(&tmp).ok();
        let _ = std::fs::remove_file(&tmp);
        png
    }
    fn copy_text(&self, text: &str) -> bool {
        use std::io::Write;
        let Ok(mut c) = Command::new("pbcopy").stdin(Stdio::piped()).spawn() else { return false };
        let ok = c.stdin.take().is_some_and(|mut i| i.write_all(text.as_bytes()).is_ok());
        c.wait().is_ok_and(|s| s.success()) && ok
    }
    fn open(&self, target: &str) -> bool {
        Command::new("open").arg(target).status().is_ok_and(|s| s.success())
    }
    fn ask_quit(&self, _owner: Option<isize>, b: &NativeBox) -> usize {
        let script = format!(
            "button returned of (display dialog {} buttons {{{}, {}}} default button {} cancel button {} with title {} with icon caution)",
            quote(&format!("{}\n\n{}", b.message, b.detail)),
            quote(b.buttons[1]),
            quote(b.buttons[0]),
            quote(b.buttons[b.default_id]),
            quote(b.buttons[b.cancel_id]),
            quote(b.title)
        );
        if osascript(&script).as_deref() == Some(b.buttons[0]) { 0 } else { 1 }
    }
    fn tray(&self, _menu: TrayMenu, _on: Arc<dyn Fn(TrayItem) + Send + Sync>) -> Option<Box<dyn Tray>> {
        None
    }
    fn on_sleep(&self, _on: Arc<dyn Fn(bool) + Send + Sync>) {}
}

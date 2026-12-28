//! A Mac, through AppKit (objc2): its screens and the windows on them, the file panels, the clipboard, the menu bar and
//! the icon in it, sleep, and what the Mac asks of the whole program (Quit, a click in the Dock, shutting down).
//! 24 Dec 2026: built and run on GitHub's Mac (tools/mac-look.sh).
//!
//! The display covers the projector as a plain window over that screen's menu bar, never as one of the Mac's own full
//! screens (a Space): those slide in and out, black out the other screens when "Displays have separate Spaces" is off,
//! and told the app of a change of the screens each time (3.4.28 went round that every second).
use super::{AppAsk, Pick, Platform, SaveAs, Tray};
use crate::rules::{NativeBox, Rect, Screen, TrayItem, TrayMenu, Win};
use aca_ui::i18n::t;
use block2::RcBlock;
use dispatch2::{DispatchQueue, run_on_main};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{AllocAnyThread, DefinedClass, Encode, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::{
    NSActivityOptions, NSAppleEventManager, NSArray, NSData, NSDictionary, NSNotification, NSNumber, NSPoint, NSProcessInfo, NSRect, NSSize, NSString, NSUInteger,
};
use raw_window_handle::RawWindowHandle;
use std::cell::RefCell;
use std::ffi::{CString, c_void};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

#[derive(Default)]
pub struct Mac {
    awake: Mutex<Option<Awake>>,
}

/// What keeps the Mac awake while it is held. (NSProcessInfo and what it gives may be used on any thread.)
struct Awake(Retained<ProtocolObject<dyn NSObjectProtocol>>);
unsafe impl Send for Awake {}

// ------------------------------------------------------------------ screens and windows

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGGetActiveDisplayList(most: u32, ids: *mut u32, n: *mut u32) -> i32;
    fn CGDisplayBounds(id: u32) -> NSRect;
    fn CGDisplayCopyDisplayMode(id: u32) -> *mut c_void;
    fn CGDisplayModeGetPixelWidth(mode: *mut c_void) -> usize;
    fn CGDisplayModeRelease(mode: *mut c_void);
}

/// AppKit counts y up from the bottom of the main screen; the rules count down from its top.
fn flip(r: NSRect, main_h: f64) -> Rect {
    Rect::new(r.origin.x.round() as i32, (main_h - r.origin.y - r.size.height).round() as i32, r.size.width.round() as i32, r.size.height.round() as i32)
}
fn main_height(mtm: MainThreadMarker) -> f64 {
    NSScreen::screens(mtm).iter().next().map_or(0.0, |s| s.frame().size.height)
}
/// The window behind a handle, on the interface thread.
fn ns_window(h: RawWindowHandle) -> Option<(Retained<NSWindow>, MainThreadMarker)> {
    let RawWindowHandle::AppKit(h) = h else { return None };
    let mtm = MainThreadMarker::new()?;
    // SAFETY: the window library's own view, alive while its window is (the caller has the window)
    let view: &NSView = unsafe { h.ns_view.cast().as_ref() };
    Some((view.window()?, mtm))
}
/// `f` on the interface thread, soon.
fn later(f: impl FnOnce(MainThreadMarker) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        if let Some(mtm) = MainThreadMarker::new() {
            f(mtm);
        }
    });
}
/// `f` on the interface thread once the program has finished launching (until then the menu bar is not its own, and the
/// window library puts in its own menu as the last thing).
fn when_launched(f: impl FnOnce(MainThreadMarker) + Send + 'static) {
    std::thread::spawn(move || {
        // (a program that is not in an app never says so: 5 s)
        for _ in 0..50 {
            if run_on_main(|_| NSRunningApplication::currentApplication().isFinishedLaunching()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        run_on_main(f);
    });
}
fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

// ------------------------------------------------------------------ the menu bar and the icon in it

struct TargetIvars {
    on: Box<dyn Fn(isize)>,
}
define_class!(
    /// What the menus' own items tell (their tags).
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AcaMenuTarget"]
    #[ivars = TargetIvars]
    struct Target;

    impl Target {
        #[unsafe(method(chosen:))]
        fn chosen(&self, item: &NSMenuItem) {
            (self.ivars().on)(item.tag());
        }
    }
    unsafe impl NSObjectProtocol for Target {}
);
impl Target {
    fn new(mtm: MainThreadMarker, on: impl Fn(isize) + 'static) -> Retained<Target> {
        let this = Self::alloc(mtm).set_ivars(TargetIvars { on: Box::new(on) });
        unsafe { msg_send![super(this), init] }
    }
}

/// The menus' things, on the interface thread. (An item only knows its target weakly: kept here.)
#[derive(Default)]
struct Ui {
    targets: Vec<Retained<Target>>,
    edit: Option<Retained<NSMenuItem>>,
    icon: Option<(Retained<NSStatusItem>, Vec<Retained<NSMenuItem>>)>,
    menu: Option<TrayMenu>,
}
thread_local! {
    static UI: RefCell<Ui> = RefCell::default();
}

fn item(mtm: MainThreadMarker, title: &str, action: Sel, key: &str) -> Retained<NSMenuItem> {
    // SAFETY: the actions are AppKit's own, or `chosen:` with its target
    unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &ns(title), Some(action), &ns(key)) }
}
/// a menu of the menu bar
fn menu(mtm: MainThreadMarker, title: &str, items: &[Option<Retained<NSMenuItem>>]) -> (Retained<NSMenuItem>, Retained<NSMenu>) {
    let m = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns(title));
    for i in items {
        match i {
            Some(i) => m.addItem(i),
            None => m.addItem(&NSMenuItem::separatorItem(mtm)),
        }
    }
    let top = NSMenuItem::new(mtm);
    top.setTitle(&ns(title));
    top.setSubmenu(Some(&m));
    (top, m)
}
const NAME: &str = "Arabic Church Assistant";
const SETTINGS: isize = 1;

/// The menu bar: the app's own menu and the windows'. (Edit only while it is of use: `edit_menu`.)
fn menu_bar(mtm: MainThreadMarker, on: Arc<dyn Fn(AppAsk) + Send + Sync>) {
    let target = Target::new(mtm, move |tag| {
        if tag == SETTINGS {
            on(AppAsk::Settings);
        }
    });
    let settings = item(mtm, &format!("{}…", t("Settings")), sel!(chosen:), ",");
    settings.setTag(SETTINGS);
    unsafe { settings.setTarget(Some(&target)) };
    let others = item(mtm, "Hide Others", sel!(hideOtherApplications:), "h");
    others.setKeyEquivalentModifierMask(NSEventModifierFlags::Command | NSEventModifierFlags::Option);
    let (services, services_menu) = menu(mtm, "Services", &[]);
    let (first, _) = menu(
        mtm,
        NAME,
        &[
            Some(item(mtm, &format!("About {NAME}"), sel!(orderFrontStandardAboutPanel:), "")),
            None,
            Some(settings),
            None,
            Some(services),
            None,
            Some(item(mtm, &format!("Hide {NAME}"), sel!(hide:), "h")),
            Some(others),
            Some(item(mtm, "Show All", sel!(unhideAllApplications:), "")),
            None,
            // (`applicationShouldTerminate:`, below: it asks first)
            Some(item(mtm, &format!("Quit {NAME}"), sel!(terminate:), "q")),
        ],
    );
    let (windows, windows_menu) = menu(
        mtm,
        "Window",
        &[
            Some(item(mtm, "Minimize", sel!(performMiniaturize:), "m")),
            Some(item(mtm, "Zoom", sel!(performZoom:), "")),
            Some(item(mtm, "Close", sel!(performClose:), "w")),
            None,
            Some(item(mtm, "Bring All to Front", sel!(arrangeInFront:), "")),
        ],
    );
    let bar = NSMenu::new(mtm);
    bar.addItem(&first);
    bar.addItem(&windows);
    let app = NSApplication::sharedApplication(mtm);
    app.setMainMenu(Some(&bar));
    app.setServicesMenu(Some(&services_menu));
    app.setWindowsMenu(Some(&windows_menu));
    UI.with_borrow_mut(|u| u.targets.push(target));
}
/// The Edit menu in the menu bar, or out of it.
fn edit(mtm: MainThreadMarker, on: bool) {
    let Some(bar) = NSApplication::sharedApplication(mtm).mainMenu() else { return };
    let had = UI.with_borrow_mut(|u| u.edit.take());
    let now = match (had, on) {
        (None, true) => {
            let (top, _) = menu(
                mtm,
                "Edit",
                &[
                    Some(item(mtm, "Undo", sel!(undo:), "z")),
                    None,
                    Some(item(mtm, "Cut", sel!(cut:), "x")),
                    Some(item(mtm, "Copy", sel!(copy:), "c")),
                    Some(item(mtm, "Paste", sel!(paste:), "v")),
                    Some(item(mtm, "Select All", sel!(selectAll:), "a")),
                ],
            );
            bar.insertItem_atIndex(&top, 1);
            Some(top)
        }
        (Some(top), false) => {
            bar.removeItem(&top);
            None
        }
        (had, _) => had,
    };
    UI.with_borrow_mut(|u| u.edit = now);
}

/// The icon in the menu bar (the old app's tray): made once the program has launched, with the menu as it is then.
struct MenuBarIcon;
impl Tray for MenuBarIcon {
    fn set(&self, menu: TrayMenu) {
        later(move |mtm| {
            UI.with_borrow_mut(|u| {
                if let Some((icon, items)) = &u.icon {
                    say(mtm, icon, items, &menu);
                }
                u.menu = Some(menu);
            });
        });
    }
}
impl Drop for MenuBarIcon {
    fn drop(&mut self) {
        later(|_| {
            if let Some((icon, _)) = UI.with_borrow_mut(|u| u.icon.take()) {
                NSStatusBar::systemStatusBar().removeStatusItem(&icon);
            }
        });
    }
}
/// The icon's words as they are now.
fn say(mtm: MainThreadMarker, icon: &NSStatusItem, items: &[Retained<NSMenuItem>], menu: &TrayMenu) {
    for (i, (_, words)) in items.iter().zip(&menu.items) {
        if !words.is_empty() {
            i.setTitle(&ns(&t(words)));
        }
    }
    if let Some(b) = icon.button(mtm) {
        b.setToolTip(Some(&ns(&menu.tooltip)));
    }
}
fn icon_made(mtm: MainThreadMarker, on: Arc<dyn Fn(TrayItem) + Send + Sync>) {
    let Some(now) = UI.with_borrow(|u| u.menu.clone()) else { return };
    // (which item it is, the menu says: "Start listening" is "Stop listening" once it listens)
    let target = Target::new(mtm, move |tag| {
        let chosen = UI.with_borrow(|u| u.menu.as_ref().and_then(|m| m.items.get(tag as usize)).map(|i| i.0));
        if let Some(i) = chosen {
            on(i);
        }
    });
    let items: Vec<Retained<NSMenuItem>> = now
        .items
        .iter()
        .enumerate()
        .map(|(n, (what, words))| {
            if *what == TrayItem::Separator {
                return NSMenuItem::separatorItem(mtm);
            }
            let i = item(mtm, &t(words), sel!(chosen:), "");
            i.setTag(n as isize);
            unsafe { i.setTarget(Some(&target)) };
            i
        })
        .collect();
    let m = NSMenu::new(mtm);
    items.iter().for_each(|i| m.addItem(i));
    let icon = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(b) = icon.button(mtm) {
        let picture = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(include_bytes!("../../assets/icon.png")));
        if let Some(p) = &picture {
            p.setSize(NSSize::new(18.0, 18.0));
        }
        b.setImage(picture.as_deref());
    }
    icon.setMenu(Some(&m));
    say(mtm, &icon, &items, &now);
    UI.with_borrow_mut(|u| {
        u.targets.push(target);
        u.icon = Some((icon, items));
    });
}

// ------------------------------------------------------------------ what the Mac asks of the whole program

static ASK: OnceLock<Arc<dyn Fn(AppAsk) + Send + Sync>> = OnceLock::new();

/// Quit from the menu bar, the Dock or another program: asked first, as the console's close button does (never at once:
/// ⌘Q is next to ⌘W, and the projector goes black with it). When the Mac shuts down or its person logs out there is no
/// time to ask: everything is shut, then the program may go.
extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: &AnyObject) -> NSUInteger {
    let Some(on) = ASK.get() else { return 1 };
    // (the quit event then carries its reason: 'why?')
    let why = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent().and_then(|e| {
        let d: Option<Retained<NSObject>> = unsafe { msg_send![&*e, attributeDescriptorForKeyword: u32::from_be_bytes(*b"why?")] };
        d
    });
    if why.is_some() {
        on(AppAsk::Ending);
        return 1;
    }
    on(AppAsk::Quit);
    0
}
extern "C-unwind" fn should_reopen(_: &AnyObject, _: Sel, _: &AnyObject, _: Bool) -> Bool {
    if let Some(on) = ASK.get() {
        on(AppAsk::Show);
    }
    Bool::NO
}
extern "C-unwind" fn yes(_: &AnyObject, _: Sel, _: &AnyObject) -> Bool {
    Bool::YES
}
/// The window library's own delegate does not have these: added to its class.
fn delegate_taught(mtm: MainThreadMarker) -> bool {
    let app = NSApplication::sharedApplication(mtm);
    let Some(d) = app.delegate() else { return false };
    let class: &AnyClass = unsafe { msg_send![&*d, class] };
    let add = |name: Sel, imp: Imp, types: String| {
        let Ok(types) = CString::new(types) else { return false };
        // SAFETY: the functions above, with the types they have
        unsafe { objc2::ffi::class_addMethod(std::ptr::from_ref(class).cast_mut(), name, imp, types.as_ptr()) }.as_bool()
    };
    let (b, n) = (Bool::ENCODING, NSUInteger::ENCODING);
    let ok = unsafe {
        add(
            sel!(applicationShouldTerminate:),
            std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> NSUInteger, Imp>(should_terminate),
            format!("{n}@:@"),
        ) & add(
            sel!(applicationShouldHandleReopen:hasVisibleWindows:),
            std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, Bool) -> Bool, Imp>(should_reopen),
            format!("{b}@:@{b}"),
        ) & add(
            sel!(applicationSupportsSecureRestorableState:),
            std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> Bool, Imp>(yes),
            format!("{b}@:@"),
        )
    };
    // (told again, so that nothing it remembers of the delegate is old)
    app.setDelegate(None);
    app.setDelegate(Some(&d));
    ok
}

impl Platform for Mac {
    fn name(&self) -> &'static str {
        "darwin"
    }
    fn screens(&self) -> Vec<Screen> {
        let Some(mtm) = MainThreadMarker::new() else { return vec![] };
        let main_h = main_height(mtm);
        NSScreen::screens(mtm)
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let id = s.deviceDescription().objectForKey(&ns("NSScreenNumber")).and_then(|n| n.downcast::<NSNumber>().ok()).map_or(i as i64, |n| n.unsignedIntValue() as i64);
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
    fn screens_mark(&self) -> Option<String> {
        let (mut ids, mut n) = ([0u32; 16], 0u32);
        let mut mark = String::new();
        // SAFETY: CoreGraphics' own calls, from any thread; the mode is let go once read
        unsafe {
            if CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut n) == 0 {
                for id in &ids[..n as usize] {
                    let (b, mode) = (CGDisplayBounds(*id), CGDisplayCopyDisplayMode(*id));
                    let mut wide = 0;
                    if !mode.is_null() {
                        wide = CGDisplayModeGetPixelWidth(mode);
                        CGDisplayModeRelease(mode);
                    }
                    mark += &format!("{id}:{},{} {}x{} {wide};", b.origin.x, b.origin.y, b.size.width, b.size.height);
                }
            }
        }
        Some(mark)
    }
    fn place(&self, window: RawWindowHandle, r: Rect) -> bool {
        let Some((w, mtm)) = ns_window(window) else { return false };
        let y = main_height(mtm) - r.y as f64 - r.height as f64;
        w.setFrame_display(NSRect::new(NSPoint::new(r.x as f64, y), NSSize::new(r.width as f64, r.height as f64)), true);
        true
    }
    fn window(&self, window: RawWindowHandle) -> Option<Win> {
        let (w, mtm) = ns_window(window)?;
        let inside = w.contentRectForFrameRect(w.frame()).size;
        Some(Win {
            rect: flip(w.frame(), main_height(mtm)),
            full_screen: w.styleMask().contains(NSWindowStyleMask::FullScreen),
            minimized: w.isMiniaturized(),
            maximized: w.isZoomed(),
            inside: (inside.width.round() as i32, inside.height.round() as i32),
        })
    }
    fn mark_full_screen(&self, window: RawWindowHandle, on: bool, own: bool) -> bool {
        let Some((w, mtm)) = ns_window(window) else { return false };
        w.setHasShadow(!on);
        if on && own {
            // over the projector's menu bar, and left there by Mission Control. Another program's own full screen on the
            // projector (a slide show) still goes over it.
            let one_space = !NSScreen::screensHaveSeparateSpaces(mtm);
            w.setCollectionBehavior(
                NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle
                    | if one_space { NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary } else { NSWindowCollectionBehavior::FullScreenNone },
            );
            w.setLevel(NSMainMenuWindowLevel + 1);
        } else {
            w.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenNone);
            w.setLevel(NSNormalWindowLevel);
        }
        // on the only screen: the menu bar and the Dock out of the way while this program is in front (⌘Tab leaves it)
        NSApplication::sharedApplication(mtm).setPresentationOptions(if on && !own {
            NSApplicationPresentationOptions::AutoHideDock | NSApplicationPresentationOptions::AutoHideMenuBar
        } else {
            NSApplicationPresentationOptions::Default
        });
        true
    }
    fn display_gone(&self) {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).setPresentationOptions(NSApplicationPresentationOptions::Default);
        }
    }
    fn plain_edges(&self, window: RawWindowHandle) {
        if let Some((w, _)) = ns_window(window) {
            w.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenNone);
        }
    }
    fn over_all(&self, window: RawWindowHandle) {
        if let Some((w, _)) = ns_window(window) {
            w.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::Stationary | NSWindowCollectionBehavior::IgnoresCycle);
            w.setLevel(NSMainMenuWindowLevel + 2);
        }
    }
    fn raise(&self, window: RawWindowHandle) -> bool {
        ns_window(window).map(|(w, _)| w.orderFrontRegardless()).is_some()
    }
    fn seen(&self, window: RawWindowHandle) -> Option<bool> {
        ns_window(window).map(|(w, _)| w.isVisible() || w.isMiniaturized())
    }
    /// (Only while this program is in front: another one is never pushed away.)
    fn bring_forward(&self, window: RawWindowHandle) -> bool {
        let Some((w, mtm)) = ns_window(window) else { return false };
        if NSApplication::sharedApplication(mtm).isActive() && !w.isMiniaturized() {
            w.makeKeyAndOrderFront(None);
        }
        true
    }
    fn mirror(&self, source: isize, dest: isize) -> Option<Box<dyn super::Mirror>> {
        super::mac_picture::mirror(source, dest)
    }
    fn display_switch(&self, _arg: &str) -> bool {
        false
    }
    fn keep_awake(&self, on: bool) {
        let mut a = self.awake.lock().unwrap_or_else(|e| e.into_inner());
        let me = NSProcessInfo::processInfo();
        if on && a.is_none() {
            let why = NSActivityOptions::UserInitiated | NSActivityOptions::IdleDisplaySleepDisabled;
            *a = Some(Awake(me.beginActivityWithOptions_reason(why, &ns("Listening during a service"))));
        } else if !on && let Some(old) = a.take() {
            // SAFETY: what beginActivity gave, once
            unsafe { me.endActivity(&old.0) };
        }
    }
    fn pick(&self, _owner: Option<isize>, what: Pick) -> Vec<PathBuf> {
        let (title, kinds, many) = match what {
            Pick::Recording => ("Test with a recording or video", "mp3 m4a wav mp4 mkv mov aac ogg opus webm flac", false),
            Pick::Images => ("Add pictures", "jpg jpeg png gif webp bmp", true),
            Pick::Sounds => ("Add sounds", "mp3 m4a wav flac ogg opus aac aif aiff mp4 mkv mov webm m4v 3gp", true),
            Pick::SoundSet => ("Choose the file that was made with Export", "zip json", false),
            Pick::SongDb => ("The song database", "db sqlite sqlite3", false),
        };
        run_on_main(move |mtm| {
            let p = NSOpenPanel::openPanel(mtm);
            p.setMessage(Some(&ns(&t(title))));
            p.setCanChooseFiles(true);
            // (Safari unpacks a zip file it downloads: the folder is all there is of it then)
            p.setCanChooseDirectories(what == Pick::SoundSet);
            p.setAllowsMultipleSelection(many);
            let kinds: Vec<_> = kinds.split(' ').map(ns).collect();
            // (old, but its successor needs macOS 11 and knows no mkv or opus; without it every file can be chosen)
            #[allow(deprecated)]
            if p.respondsToSelector(sel!(setAllowedFileTypes:)) {
                p.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&kinds)));
            }
            if p.runModal() != NSModalResponseOK {
                return vec![];
            }
            p.URLs().iter().filter_map(|u| u.path()).map(|p| PathBuf::from(p.precomposedStringWithCanonicalMapping().to_string())).collect()
        })
    }
    fn save_as(&self, _owner: Option<isize>, what: SaveAs, name: &str) -> Option<PathBuf> {
        run_on_main(move |mtm| {
            let p = NSSavePanel::savePanel(mtm);
            p.setMessage(Some(&ns(&t(if what == SaveAs::Text { "Save as text" } else { "All the sounds with their settings, in one file" }))));
            p.setNameFieldStringValue(&ns(name));
            // (a name typed without its ending is given it, before the panel asks about a file that is there already)
            #[allow(deprecated)]
            if what == SaveAs::Sounds && p.respondsToSelector(sel!(setAllowedFileTypes:)) {
                p.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&[ns("zip")])));
            }
            if p.runModal() != NSModalResponseOK {
                return None;
            }
            p.URL().and_then(|u| u.path()).map(|p| PathBuf::from(p.to_string()))
        })
    }
    fn clipboard_png(&self) -> Option<Vec<u8>> {
        run_on_main(|_| {
            let c = NSPasteboard::generalPasteboard();
            // SAFETY: AppKit's own names
            let (png, tiff, file) = unsafe { (NSPasteboardTypePNG, NSPasteboardTypeTIFF, NSPasteboardTypeFileURL) };
            if let Some(d) = c.dataForType(png) {
                return Some(d.to_vec());
            }
            // (a file copied in the Finder has its icon as the picture)
            if c.dataForType(file).is_some() {
                return None;
            }
            let rep = NSBitmapImageRep::imageRepWithData(&*c.dataForType(tiff)?)?;
            unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }.map(|d| d.to_vec())
        })
    }
    fn copy_text(&self, text: &str) -> bool {
        run_on_main(|_| {
            let c = NSPasteboard::generalPasteboard();
            c.clearContents();
            c.setString_forType(&ns(text), unsafe { NSPasteboardTypeString })
        })
    }
    fn open(&self, target: &str) -> bool {
        Command::new("/usr/bin/open").arg(target).status().is_ok_and(|s| s.success())
    }
    fn ask_quit(&self, _owner: Option<isize>, b: &NativeBox) -> usize {
        let b = b.clone();
        run_on_main(move |mtm| {
            let a = NSAlert::new(mtm);
            a.setMessageText(&ns(&t(b.message)));
            a.setInformativeText(&ns(&t(b.detail)));
            for (i, w) in b.buttons.iter().enumerate() {
                let key = if i == b.default_id { "\r" } else if i == b.cancel_id { "\u{1b}" } else { "" };
                a.addButtonWithTitle(&ns(&t(w))).setKeyEquivalent(&ns(key));
            }
            usize::try_from(a.runModal() - NSAlertFirstButtonReturn).ok().filter(|i| *i < b.buttons.len()).unwrap_or(b.cancel_id)
        })
    }
    fn tray(&self, menu: TrayMenu, on: Arc<dyn Fn(TrayItem) + Send + Sync>) -> Option<Box<dyn Tray>> {
        later(move |_| UI.with_borrow_mut(|u| u.menu = Some(menu)));
        when_launched(move |mtm| icon_made(mtm, on));
        Some(Box::new(MenuBarIcon))
    }
    fn on_app(&self, on: Arc<dyn Fn(AppAsk) + Send + Sync>) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        if ASK.set(on.clone()).is_err() {
            return;
        }
        // (else a Mac set to "prefer tabs" may put Settings into the console's window)
        NSWindow::setAllowsAutomaticWindowTabbing(false, mtm);
        delegate_taught(mtm);
        when_launched(move |mtm| menu_bar(mtm, on));
    }
    fn edit_menu(&self, on: bool) {
        later(move |mtm| edit(mtm, on));
    }
    fn on_sleep(&self, on: Arc<dyn Fn(bool) + Send + Sync>) {
        let centre = NSWorkspace::sharedWorkspace().notificationCenter();
        for (name, going) in unsafe { [(NSWorkspaceWillSleepNotification, true), (NSWorkspaceDidWakeNotification, false)] } {
            let on = on.clone();
            let told = RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| on(going));
            // SAFETY: the block is kept by the centre, and may be called on any thread
            let token = unsafe { centre.addObserverForName_object_queue_usingBlock(Some(name), None, None, &told) };
            // (for as long as the program runs)
            std::mem::forget(token);
        }
    }
}

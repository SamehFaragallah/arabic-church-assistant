//! The program driven through `update` with a fake system and no window at all: screens plugged in and out, the
//! display opened and closed, quitting asked and answered, Settings opened and closed, a second copy, the numbers,
//! the console's and Settings' `Shell` calls; then each window's `view` drawn with iced's headless renderer into
//! tests/shots/ (console with the live preview, Settings with the preview, the display, a screen number).
use aca_client::Event;
use aca_shell::platform::Fake;
use aca_shell::rules::{DisplayWay, Kind, Rect, Screen, matching};
use aca_shell::{App, Cmd, Msg, Options};
use iced::advanced::renderer::{self, Headless};
use iced::window;
use iced::{Font, Pixels, Size};
use iced_runtime::user_interface::{self, UserInterface};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn scr(id: i64, x: i32, w: i32, h: i32, primary: bool) -> Screen {
    Screen { id, name: String::new(), bounds: Rect::new(x, 0, w, h), work_area: Rect::new(x, 0, w, h - 40), scale: 1.0, dip: 1.0, primary }
}
fn laptop() -> Screen {
    scr(11, 0, 1920, 1080, true)
}
fn projector() -> Screen {
    scr(22, 1920, 1280, 720, false)
}

fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("target").join("rel").join("scratch").join(name);
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::create_dir_all(&d);
    d
}

fn app(fake: Arc<Fake>, data: PathBuf) -> App {
    let mut o = Options::new("http://127.0.0.1:9", data.clone(), data, Box::new(aca_console::NoBrain));
    o.platform = Some(fake);
    o.no_events = true;
    o.offline = true;
    // (these tables follow winit's full screen; the composed display has its own test)
    o.display_way = Some(DisplayWay::FullScreen);
    App::new(o).0
}
fn ev(a: &mut App, name: &str, data: Value) {
    let _ = a.update(Msg::Event(Event { name: name.into(), data }));
}
fn later(ms: u64) -> Msg {
    Msg::Tick(Instant::now() + Duration::from_millis(ms))
}
fn journal(a: &mut App) -> Vec<String> {
    std::mem::take(&mut a.journal)
}
fn has(j: &[String], s: &str) -> bool {
    j.iter().any(|l| l.contains(s))
}

#[test]
fn a_service_from_start_to_quit() {
    let fake = Arc::new(Fake::with(vec![laptop(), projector()]));
    let mut a = app(fake.clone(), scratch("service"));
    assert!(!a.booted && a.crec.is_none());
    // the server's settings: the console opens on the main screen, the display 1.5 s later on the projector
    ev(&mut a, "settings", json!({ "displayAutoOpen": true, "displayId": "", "consoleDisplayId": "" }));
    let c = a.crec.expect("the console");
    assert_eq!(c.win.rect, Rect::new(180, 30, 1560, 980));
    assert!(has(&journal(&mut a), "open console"));
    let _ = a.update(Msg::Opened(Kind::Console, c.id));
    assert_eq!(journal(&mut a), vec!["Bounds(Console, Rect { x: 180, y: 30, width: 1560, height: 980 })", "Maximize(Console, true)"]);
    let _ = a.update(later(1000));
    assert!(a.drec.is_none());
    let _ = a.update(later(1600));
    let d = a.drec.expect("the display");
    assert!(a.d_own);
    assert!(has(&journal(&mut a), "full screen on its own screen"));
    let _ = a.update(Msg::Opened(Kind::Display, d.id));
    let j = journal(&mut a);
    assert_eq!(&j[..3], ["Bounds(Display, Rect { x: 1920, y: 0, width: 1280, height: 720 })", "FullScreen(Display, true)", "Focus(Console)"]);
    assert!(a.d_full);
    // the console's Display options list
    let desk = a.desk();
    let rows = aca_console::Shell::displays(&*desk);
    assert_eq!(rows.iter().map(|r| (r.number, r.console, r.display)).collect::<Vec<_>>(), vec![(1, true, false), (2, false, true)]);
    assert!(aca_console::Shell::display_open(&*desk));

    // the projector taken out: after the reports settle, the display is made again as a window on the laptop
    fake.set_screens(vec![laptop()]);
    let _ = a.update(Msg::Cmd(Cmd::LookAtScreens));
    let _ = a.update(later(300));
    assert!(a.drec.is_some_and(|r| r.id == d.id), "not before 800 ms");
    let _ = a.update(later(900));
    let j = journal(&mut a);
    assert!(has(&j, "The screens changed (one taken out)"), "{j:?}");
    assert!(has(&j, "RemakeDisplay") && has(&j, "in a window: there is one screen"), "{j:?}");
    let d2 = a.drec.expect("made again");
    assert!(d2.id != d.id && !a.d_own && !a.d_full);
    let _ = a.update(Msg::Opened(Kind::Display, d2.id));
    assert!(has(&journal(&mut a), "Bounds(Display, Rect { x: 940, y: 20, width: 960, height: 540 })"));
    // plugged in again: back to the projector, full screen
    fake.set_screens(vec![laptop(), projector()]);
    let _ = a.update(Msg::Cmd(Cmd::LookAtScreens));
    let _ = a.update(later(900));
    let d3 = a.drec.expect("made again");
    assert!(a.d_own);
    let _ = a.update(Msg::Opened(Kind::Display, d3.id));
    assert!(has(&journal(&mut a), "FullScreen(Display, true)"));
    // a work area alone (the taskbar moved): nothing
    let mut s = vec![laptop(), projector()];
    s[0].work_area.height = 1000;
    fake.set_screens(s);
    let _ = a.update(Msg::Cmd(Cmd::LookAtScreens));
    let _ = a.update(later(900));
    assert!(!has(&journal(&mut a), "The screens changed"));

    // Settings → Show the display on: the main screen (the console's): a window there
    ev(&mut a, "settings", json!({ "displayAutoOpen": true, "displayId": "11" }));
    assert!(has(&journal(&mut a), "RemakeDisplay"));
    // the display closed by hand, and opened from the tray
    let d4 = a.drec.expect("open");
    let _ = a.update(Msg::Win(d4.id, window::Event::Closed));
    assert!(a.drec.is_none() && has(&journal(&mut a), "The display window was closed."));
    assert!(!aca_console::Shell::display_open(&*desk));
    let _ = a.update(Msg::Cmd(Cmd::OpenDisplay));
    assert!(a.drec.is_some());

    // listening: the PC kept awake, the tray says so
    ev(&mut a, "speech", json!({ "listening": true }));
    ev(&mut a, "speech", json!({ "listening": true }));
    ev(&mut a, "speech", json!({ "listening": false }));
    assert_eq!(fake.calls().iter().filter(|c| c.starts_with("keep_awake")).collect::<Vec<_>>(), vec!["keep_awake true", "keep_awake false"]);
    let menus = fake.tray_menus.lock().map(|m| m.clone()).unwrap_or_default();
    assert!(menus.iter().any(|m| m.tooltip == "Arabic Church Assistant — listening"));

    // a second copy started: the console to the front
    let _ = a.update(Msg::Cmd(Cmd::ShowConsole));
    assert!(has(&journal(&mut a), "cmd ShowConsole"));

    // closing the console before it was ever drawn: the system's box at once; Cancel keeps it
    let _ = a.update(Msg::Win(c.id, window::Event::CloseRequested));
    assert!(has(&journal(&mut a), "native box false"));
    let _ = a.update(Msg::QuitBox(1));
    assert!(!a.quit.quitting);
    // drawn: the console's own question; No, then Yes
    let _ = a.update(Msg::Win(c.id, window::Event::RedrawRequested(Instant::now())));
    ev(&mut a, "speech", json!({ "listening": true }));
    let _ = a.update(Msg::Win(c.id, window::Event::CloseRequested));
    assert!(has(&journal(&mut a), "ask console true"));
    assert_eq!(a.quit.due(), None, "acknowledged at once");
    let _ = a.update(later(2000));
    assert!(!has(&journal(&mut a), "native box"));
    let _ = a.update(Msg::Cmd(Cmd::QuitAnswer(false)));
    assert!(!a.quit.quitting);
    let _ = a.update(Msg::Win(c.id, window::Event::CloseRequested));
    let _ = a.update(Msg::Cmd(Cmd::QuitAnswer(true)));
    assert!(a.quit.quitting && has(&journal(&mut a), "quit"));
    assert_eq!(fake.calls().last().map(String::as_str), Some("keep_awake false"));
}

#[test]
fn display_options_settings_and_numbers() {
    let fake = Arc::new(Fake::with(vec![laptop(), projector()]));
    let data = scratch("options");
    let mut a = app(fake.clone(), data.clone());
    // no settings from the server: the console opens all the same after 3 s
    let _ = a.update(later(3100));
    let c = a.crec.expect("console");
    let _ = a.update(Msg::Cmd(Cmd::OpenDisplay));
    let d = a.drec.expect("display");
    let _ = a.update(Msg::Opened(Kind::Display, d.id));
    journal(&mut a);
    // the controls to the projector: maximized there; the display goes to the laptop (the other screen)
    let _ = a.update(Msg::Cmd(Cmd::ConsoleTo(22)));
    let j = journal(&mut a);
    assert_eq!(&j[1..5], ["Maximize(Console, false)", "Bounds(Console, Rect { x: 1920, y: 0, width: 1280, height: 680 })", "Maximize(Console, true)", "Focus(Console)"]);
    assert!(has(&j, "PlaceDisplay") && has(&j, "Bounds(Display, Rect { x: 0, y: 0, width: 1920, height: 1080 })"), "{j:?}");
    let _ = a.update(Msg::Cmd(Cmd::ConsoleTo(404)));
    assert_eq!(journal(&mut a), vec!["cmd ConsoleTo(404)"]);
    // the display was full screen on the projector: out of it, then (1.5 s at most, for a Mac) on the laptop
    assert!(!a.d_full && has(&j, "LeaveFullScreen(Display"));
    let _ = a.update(later(1600));
    assert!(a.d_full && has(&journal(&mut a), "FullScreen(Display, true)"));
    // a double-click on the display: out of full screen and back
    let _ = a.update(Msg::Cmd(Cmd::ToggleFullScreen));
    assert!(!a.d_full);
    let _ = a.update(Msg::Cmd(Cmd::ToggleFullScreen));
    assert!(a.d_full);
    // each screen's number for 3 s
    let _ = a.update(Msg::Cmd(Cmd::ScreenNumbers));
    assert_eq!(a.numbers.iter().map(|n| (n.1.number, n.1.rect)).collect::<Vec<_>>(), vec![(1, Rect::new(810, 390, 300, 300)), (2, Rect::new(2410, 210, 300, 300))]);
    let _ = a.update(Msg::Cmd(Cmd::ScreenNumbers));
    assert_eq!(a.numbers.len(), 2, "the old ones go first");
    let _ = a.update(later(3100));
    assert!(a.numbers.is_empty());
    // Settings opens once; pressed again it comes to the front at the part asked
    let _ = a.update(Msg::Cmd(Cmd::OpenSettings("engine".into())));
    let s = a.srec.expect("settings");
    let _ = a.update(Msg::Cmd(Cmd::OpenSettings("feedback".into())));
    assert_eq!(a.srec.map(|r| r.id), Some(s.id));
    assert_eq!(journal(&mut a).iter().filter(|l| *l == "open settings").count(), 1);
    // Show the tutorial: Settings closes, the console to the front (SEAM(welcome))
    let _ = a.update(Msg::Cmd(Cmd::ShowTutorial));
    assert!(has(&journal(&mut a), "The tutorial was asked for"));
    let _ = a.update(Msg::Win(s.id, window::Event::Closed));
    assert!(a.settings.is_none() && a.srec.is_none());
    // what the pages ask of the program
    let desk = a.desk();
    assert!(aca_console::Shell::screen_mode(&*desk, "extend"));
    assert!(!aca_console::Shell::screen_mode(&*desk, "sideways"));
    aca_console::Shell::open_folder(&*desk, "logs");
    aca_console::Shell::open_in_browser(&*desk, "/cast");
    aca_console::Shell::open_in_browser(&*desk, "//evil.example");
    aca_console::Shell::open_external(&*desk, "http://not-https.example");
    aca_console::Shell::open_external(&*desk, "https://www.youtube.com/watch?v=x");
    assert!(aca_settings::Shell::copy(&*desk, "http://192.168.1.5:5050/viewer"));
    let calls = fake.take_calls();
    assert_eq!(
        calls,
        vec![
            "on_sleep".to_string(),
            "DisplaySwitch /extend".to_string(),
            format!("open {}", data.join("logs").display()),
            "open http://127.0.0.1:9/cast".into(),
            "open https://www.youtube.com/watch?v=x".into(),
            "copy http://192.168.1.5:5050/viewer".into(),
        ]
    );
    assert!(data.join("logs").is_dir());
    assert_eq!(aca_settings::Shell::displays(&*desk).iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["11", "22"]);
    // the page-local values, kept in the data folder
    aca_settings::Shell::set_local(&*desk, "vf-settings-folded", "[\"videos\"]");
    assert_eq!(aca_settings::Shell::get_local(&*desk, "vf-settings-folded").as_deref(), Some("[\"videos\"]"));
    let again = app(fake.clone(), data.clone());
    assert_eq!(aca_settings::Shell::get_local(&*again.desk(), "vf-settings-folded").as_deref(), Some("[\"videos\"]"));
    assert!(aca_console::Shell::video_thumb(&*desk, "dQw4w9WgXcQ").is_none(), "offline: no pictures");
    // the tray's Quit: no question
    let _ = a.update(Msg::Cmd(Cmd::Quit("the tray's Quit".into())));
    assert!(a.quit.quitting && a.crec.is_some_and(|r| r.id == c.id));
}

// ------------------------------------------------------------------ pictures

fn shot(a: &App, id: window::Id, w: u32, h: u32, name: &str) {
    let mut r = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(13.0), None)).expect("a renderer");
    let theme = a.theme(id);
    let mut cache = user_interface::Cache::default();
    for _ in 0..2 {
        let ui = UserInterface::build(a.view(id), Size::new(w as f32, h as f32), cache, &mut r);
        cache = ui.into_cache();
    }
    let mut ui = UserInterface::build(a.view(id), Size::new(w as f32, h as f32), cache, &mut r);
    ui.draw(&mut r, &theme, &renderer::Style { text_color: aca_ui::theme::TEXT }, iced::mouse::Cursor::Unavailable);
    let px = r.screenshot(Size::new(w, h), 1.0, iced::Color::from_rgb8(0x40, 0x40, 0x40));
    let img = image::RgbaImage::from_raw(w, h, px).expect("pixels");
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("shots").join(format!("{name}.png"));
    let _ = std::fs::create_dir_all(out.with_file_name(""));
    image::DynamicImage::ImageRgba8(img).to_rgb8().save(&out).expect("saved");
}

#[test]
fn pictures_of_each_window() {
    aca_ui::fonts::load().expect("fonts");
    let fake = Arc::new(Fake::with(vec![laptop(), projector()]));
    let mut a = app(fake, scratch("shots"));
    let settings = json!({ "uiLang": "en", "displayAutoOpen": true, "font": "naskh", "background": "dark", "showEnglish": true, "transition": "none" });
    ev(&mut a, "settings", settings.clone());
    let verse = json!({ "type": "show", "at": 5, "ref": { "book": 43, "chapter": 3, "verse": 16 }, "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16",
        "verses": [{ "n": 16, "text": "لِأَنَّهُ هَكَذَا أَحَبَّ ٱللَّهُ ٱلْعَالَمَ حَتَّى بَذَلَ ٱبْنَهُ ٱلْوَحِيدَ، لِكَيْ لَا يَهْلِكَ كُلُّ مَنْ يُؤْمِنُ بِهِ، بَلْ تَكُونُ لَهُ ٱلْحَيَاةُ ٱلْأَبَدِيَّةُ." }],
        "en": [{ "n": 16, "text": "For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life." }],
        "enVersion": "KJV" });
    ev(&mut a, "screen", verse.clone());
    for (name, data) in [("settings", settings), ("screen", verse), ("speech", json!({ "state": "ready", "listening": true, "model": "Sameh's AI Speech Model" }))] {
        let _ = a.update(Msg::Console(aca_console::Message::Event(Event { name: name.into(), data })));
    }
    let c = a.crec.expect("console").id;
    shot(&a, c, 1400, 860, "console");
    let _ = a.update(Msg::Cmd(Cmd::OpenDisplay));
    let d = a.drec.expect("display").id;
    shot(&a, d, 1280, 720, "display");
    let _ = a.update(Msg::Cmd(Cmd::OpenSettings(String::new())));
    let s = a.srec.expect("settings").id;
    shot(&a, s, 1280, 800, "settings");
    let _ = a.update(Msg::Cmd(Cmd::ScreenNumbers));
    let n = a.numbers.first().map(|n| n.0).expect("a number");
    shot(&a, n, 300, 300, "number");
}

// ------------------------------------------------------------------ a screen that drops out (21 Dec 2026)

fn named(id: i64, name: &str, b: Rect, work_h: i32, scale: f64, primary: bool) -> Screen {
    Screen { id, name: name.into(), bounds: b, work_area: Rect::new(b.x, b.y, b.width, work_h), scale, dip: scale, primary }
}
fn oled(work_h: i32) -> Screen {
    named(3084952784, "MAG321UX OLED", Rect::new(0, 0, 3840, 2160), work_h, 1.5, true)
}
fn vg(x: i32, y: i32, w: i32, h: i32, work_h: i32, primary: bool) -> Screen {
    named(2840008377, "VG259QM", Rect::new(x, y, w, h), work_h, 1.0, primary)
}
fn logged(o: &mut Options) -> Arc<std::sync::Mutex<Vec<String>>> {
    let lines = Arc::new(std::sync::Mutex::new(Vec::new()));
    let l = lines.clone();
    o.log = Some(Arc::new(move |m: &str| l.lock().expect("log").push(m.to_string())));
    lines
}
/// the program at the developer's two screens: the console maximized on the OLED, the display full screen on the VG259QM
fn at_the_two_screens(fake: Arc<Fake>, way: DisplayWay, name: &str) -> (App, Arc<std::sync::Mutex<Vec<String>>>) {
    let data = scratch(name);
    let mut o = Options::new("http://127.0.0.1:9", data.clone(), data, Box::new(aca_console::NoBrain));
    o.platform = Some(fake);
    (o.no_events, o.offline, o.display_way) = (true, true, Some(way));
    let log = logged(&mut o);
    let mut a = App::new(o).0;
    ev(&mut a, "settings", json!({ "displayAutoOpen": true, "displayId": "", "consoleDisplayId": "" }));
    let c = a.crec.expect("console");
    let _ = a.update(Msg::Opened(Kind::Console, c.id));
    let _ = a.update(later(1600));
    let d = a.drec.expect("display");
    let _ = a.update(Msg::Opened(Kind::Display, d.id));
    (a, log)
}

/// The 5:30 PM sequence through the program (R1): nothing moved while the OLED was away, then the console back on
/// it and the display left full screen on the VG259QM; every change of the screens in the log with both lists.
#[test]
fn the_main_screen_drops_out_through_the_program() {
    let fake = Arc::new(Fake::with(vec![oled(2088), vg(3840, 535, 1920, 1080, 1032, false)]));
    let (mut a, log) = at_the_two_screens(fake.clone(), DisplayWay::FullScreen, "blip");
    let c = a.crec.expect("console").id;
    assert!(a.d_full && a.d_own);
    assert_eq!(a.drec.map(|r| r.win.rect), Some(Rect::new(3840, 535, 1920, 1080)));
    assert_eq!(a.keeper.console(), Some(3084952784));
    journal(&mut a);
    // the OLED gone: Windows moves the console to the VG259QM before the screens are read again
    fake.set_screens(vec![vg(0, 0, 1024, 768, 768, true)]);
    let _ = a.update(Msg::Read(c, Some(aca_shell::rules::Win { rect: Rect::new(-8, -8, 1040, 744), maximized: true, ..Default::default() })));
    let _ = a.update(Msg::Cmd(Cmd::LookAtScreens));
    let _ = a.update(later(900));
    fake.set_screens(vec![vg(0, 0, 1920, 1080, 1032, true)]);
    let _ = a.update(Msg::Read(c, Some(aca_shell::rules::Win { rect: Rect::new(-8, -8, 1936, 1048), maximized: true, ..Default::default() })));
    let _ = a.update(Msg::Cmd(Cmd::LookAtScreens));
    let _ = a.update(later(1800));
    let during = journal(&mut a);
    assert!(has(&during, "MAG321UX OLED, the console's screen, is gone: nothing is moved for 8 s"), "{during:?}");
    for no in ["RemakeDisplay", "Bounds(", "FullScreen(", "LeaveFullScreen(", "Maximize("] {
        assert!(!has(&during, no), "{no} while the OLED was away: {during:?}");
    }
    assert_eq!(a.keeper.console(), Some(3084952784), "the console still belongs on the OLED");
    // both back as before; the console left on the VG259QM by Windows
    fake.set_screens(vec![oled(2160), vg(3840, 535, 1920, 1080, 1080, false)]);
    let _ = a.update(Msg::Read(c, Some(aca_shell::rules::Win { rect: Rect::new(3832, 527, 1936, 1048), maximized: true, ..Default::default() })));
    let _ = a.update(Msg::Cmd(Cmd::LookAtScreens));
    let _ = a.update(later(2700));
    let back = journal(&mut a);
    assert!(has(&back, "is back: the console goes back on it"), "{back:?}");
    assert!(has(&back, "Bounds(Console, Rect { x: 750, y: 345, width: 2340, height: 1470 })"), "{back:?}");
    for no in ["RemakeDisplay", "Bounds(Display", "FullScreen(Display", "LeaveFullScreen(Display"] {
        assert!(!has(&back, no), "{no}: {back:?}");
    }
    assert!(a.d_full && a.d_own);
    assert_eq!(a.drec.map(|r| r.win.rect), Some(Rect::new(3840, 535, 1920, 1080)));
    let log = log.lock().expect("log").clone();
    assert!(has(&log, "The display window: fullscreen"), "{log:?}");
    assert!(
        has(&log, "The screens changed (one taken out, bounds, workArea): they were MAG321UX OLED 3840×2160 at 0,0 150 % main; VG259QM 1920×1080 at 3840,535 100 %; now VG259QM 1024×768 at 0,0 100 % main."),
        "{log:?}"
    );
    assert!(has(&log, "The screens followed: the console not maximized; the console to 750,345 2340×1470; the console maximized."), "{log:?}");
}

/// ACA_DISPLAY_WINDOW=composed: the display fills its screen a pixel past a free side, never winit's full screen,
/// marked for the taskbar; it follows Display options and the double-click as the full-screen way does.
#[test]
fn the_composed_display() {
    let fake = Arc::new(Fake::with(vec![oled(2088), vg(3840, 535, 1920, 1080, 1032, false)]));
    let (mut a, log) = at_the_two_screens(fake, DisplayWay::Composed, "composed");
    assert_eq!(a.way, DisplayWay::Composed);
    assert!(a.d_full && a.d_own);
    assert_eq!(a.drec.map(|r| r.win.rect), Some(Rect::new(3840, 535, 1920, 1081)));
    let c = a.crec.expect("console").id;
    let j = journal(&mut a);
    assert!(has(&j, "composed Rect { x: 3840, y: 535, width: 1920, height: 1081 }"), "{j:?}");
    assert!(has(&log.lock().expect("log"), "The display window: composed"));
    // the double-click: out of it and back
    let _ = a.update(Msg::Cmd(Cmd::ToggleFullScreen));
    assert!(!a.d_full);
    let _ = a.update(Msg::Cmd(Cmd::ToggleFullScreen));
    assert!(a.d_full);
    // the controls to the VG259QM: the display to the OLED at once (nothing to wait for), its bottom a pixel past
    journal(&mut a);
    let _ = a.update(Msg::Cmd(Cmd::ConsoleTo(2840008377)));
    let j = journal(&mut a);
    assert!(has(&j, "composed Rect { x: 0, y: 0, width: 3840, height: 2161 }"), "{j:?}");
    assert!(a.d_full && a.drec.is_some_and(|r| r.win.rect == Rect::new(0, 0, 3840, 2161)));
    assert_eq!(a.keeper.console(), Some(2840008377));
    let _ = c;
}

/// The projector takes another resolution while the display fills it (24 Dec 2026): the display fills it again, straight
/// away, without its frame in between; and once it does, it is left alone.
#[test]
fn the_projector_takes_another_resolution() {
    let fake = Arc::new(Fake::with(vec![oled(2088), vg(3840, 535, 1024, 768, 768, false)]));
    let (mut a, log) = at_the_two_screens(fake.clone(), DisplayWay::Composed, "resolution");
    assert_eq!(a.drec.map(|r| r.win.rect), Some(Rect::new(3840, 535, 1024, 769)));
    journal(&mut a);
    fake.set_screens(vec![oled(2088), vg(3840, 535, 1920, 1080, 1032, false)]);
    let _ = a.update(Msg::Cmd(Cmd::LookAtScreens));
    let _ = a.update(later(900));
    let j = journal(&mut a);
    assert!(has(&j, "composed Rect { x: 3840, y: 535, width: 1920, height: 1081 }") && !has(&j, "windowed"), "{j:?}");
    assert!(a.d_full && !a.d_framed && a.drec.is_some_and(|r| r.win.rect == Rect::new(3840, 535, 1920, 1081)));
    assert!(has(&log.lock().expect("log"), "The screens changed (bounds"), "said in the log");
    // (moved a little in the system's arrangement too)
    fake.set_screens(vec![oled(2088), vg(3840, 0, 1920, 1080, 1032, false)]);
    let _ = a.update(Msg::Cmd(Cmd::LookAtScreens));
    let _ = a.update(later(1900));
    assert!(has(&journal(&mut a), "composed Rect { x: 3840, y: 0, width: 1920, height: 1081 }"));
    let _ = a.update(Msg::Cmd(Cmd::OpenDisplay));
    assert!(!has(&journal(&mut a), "composed"), "asked for again: it fills its screen already");
}

/// The display opened by itself (displayAutoOpen) and asked for again (Display options, the self-check) before iced
/// has made it: one window, placed and made full screen when it opens (21 Dec 2026: the second ask's placing was
/// dropped by iced and the full screen landed on the main screen).
#[test]
fn the_display_asked_again_while_it_opens() {
    let fake = Arc::new(Fake::with(vec![oled(2088), vg(3840, 535, 1920, 1080, 1032, false)]));
    let mut a = app(fake, scratch("again"));
    ev(&mut a, "settings", json!({ "displayAutoOpen": true, "displayId": "", "consoleDisplayId": "" }));
    let c = a.crec.expect("console");
    let _ = a.update(Msg::Opened(Kind::Console, c.id));
    let _ = a.update(later(1600));
    let d = a.drec.expect("display");
    journal(&mut a);
    let _ = a.update(Msg::Cmd(Cmd::OpenDisplay));
    assert_eq!(journal(&mut a), vec!["cmd OpenDisplay"], "nothing done to a window not made yet");
    assert_eq!(a.drec.map(|r| r.id), Some(d.id));
    let _ = a.update(Msg::Opened(Kind::Display, d.id));
    let j = journal(&mut a);
    assert_eq!(&j[..3], ["Bounds(Display, Rect { x: 3840, y: 535, width: 1920, height: 1080 })", "FullScreen(Display, true)", "Focus(Console)"]);
}

/// The screens change again while the display is being made (24 Dec 2026, 2:14 AM: two screens that came back one after the
/// other, half a second apart). It is made again at once, and the new one is the one that is shown: it stayed hidden for
/// good, the projector dark and the console as if all were well.
#[test]
fn the_screens_change_while_the_display_is_made() {
    let fake = Arc::new(Fake::with(vec![vg(0, 0, 1920, 1080, 1032, true)]));
    let (mut a, log) = at_the_two_screens(fake.clone(), DisplayWay::Composed, "while-made");
    let _ = a.update(Msg::Cmd(Cmd::CloseDisplay));
    let old = a.drec.expect("display").id;
    let _ = a.update(Msg::Win(old, window::Event::Closed));
    assert!(a.drec.is_none());
    let _ = a.update(Msg::Cmd(Cmd::OpenDisplay));
    let first = a.drec.expect("display").id;
    fake.set_screens(vec![oled(2088), vg(3840, 535, 1920, 1080, 1032, false)]);
    let _ = a.update(Msg::Cmd(Cmd::LookAtScreens));
    journal(&mut a);
    let _ = a.update(Msg::Opened(Kind::Display, first));
    let second = a.drec.expect("display").id;
    assert_ne!(first, second, "made again: it has a screen of its own now");
    let _ = a.update(Msg::Opened(Kind::Display, first));
    let _ = a.update(Msg::Opened(Kind::Display, second));
    let j = journal(&mut a);
    assert!(has(&j, &format!("display shown {second:?}")), "{j:?}");
    assert!(a.d_full && a.d_own, "{:?}", log.lock().expect("log"));
}

/// Whatever the screens do, and whenever (24 Dec 2026): made-up evenings of screens that come and go while the display is
/// made, closed, taken out of full screen and has a video. Once the screens are at rest, a display that is open was shown,
/// and fills the screen that is not the console's.
#[test]
fn whatever_the_screens_do_the_display_is_seen() {
    let two = || vec![oled(2088), vg(3840, 535, 1920, 1080, 1032, false)];
    let sets = [
        two(),
        vec![vg(0, 0, 1920, 1080, 1032, true)],
        vec![vg(0, 0, 1024, 768, 768, true)],
        vec![oled(2088)],
        vec![oled(2160), vg(3840, 535, 1024, 768, 768, false)],
        vec![vg(0, 0, 1920, 1080, 1032, true), named(3084952784, "MAG321UX OLED", Rect::new(1920, 0, 3840, 2160), 2160, 1.5, false)],
    ];
    // (the same evenings each time: xorshift)
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut any = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 20) as usize % n
    };
    let data = scratch("evenings");
    let screen = |a: &mut App, data: Value| ev(a, "screen", data);
    // (EVENINGS=20000: more of them, now and then)
    let evenings = std::env::var("EVENINGS").ok().and_then(|n| n.parse().ok()).unwrap_or(600);
    for evening in 0..evenings {
        let fake = Arc::new(Fake::with(sets[any(sets.len())].clone()));
        let mut o = Options::new("http://127.0.0.1:9", data.clone(), data.clone(), Box::new(aca_console::NoBrain));
        o.platform = Some(fake.clone());
        (o.no_events, o.offline, o.display_way) = (true, true, Some(DisplayWay::Composed));
        let mut a = App::new(o).0;
        ev(&mut a, "settings", json!({ "displayAutoOpen": true, "displayId": "", "consoleDisplayId": "" }));
        let c = a.crec.expect("console").id;
        let _ = a.update(Msg::Opened(Kind::Console, c));
        // each window opens once, some time after it was asked for
        let mut made = Vec::new();
        let mut opens = |a: &mut App| {
            if let Some(d) = a.drec.filter(|d| !made.contains(&d.id)) {
                made.push(d.id);
                let _ = a.update(Msg::Opened(Kind::Display, d.id));
            }
            made.clone()
        };
        let (from, mut at, mut did, mut seen) = (Instant::now(), 0, Vec::new(), Vec::new());
        let mut made_now = Vec::new();
        for _ in 0..any(24) + 4 {
            match any(14) {
                n @ 0..=3 => {
                    let s = any(sets.len());
                    // the console's screen gone, and now and then for no reason: the system puts the console on the main one,
                    // before the program has read the screens again
                    let at = a.crec.map(|r| r.win.rect).unwrap_or_default();
                    let moved = n == 0 || matching(&sets[s], &at).is_none();
                    did.push(format!("screens {s}{}", if moved { ", the console moved" } else { "" }));
                    fake.set_screens(sets[s].clone());
                    if let Some(m) = sets[s].iter().find(|x| x.primary).filter(|_| moved) {
                        let w = m.work_area;
                        let _ = a.update(Msg::Read(c, Some(win(Rect::new(w.x - 8, w.y - 8, w.width + 16, w.height + 16), true, (w.width, w.height)))));
                    }
                    let _ = a.update(Msg::Cmd(Cmd::ScreenMessage("WM_DISPLAYCHANGE".into())));
                    let _ = a.update(Msg::Cmd(Cmd::LookAtScreens));
                }
                4..=6 => {
                    at += 50 + any(1800) as u64;
                    did.push(format!("at {at}"));
                    let _ = a.update(Msg::Tick(from + Duration::from_millis(at)));
                }
                7 | 8 => {
                    did.push("opens".into());
                    made_now = opens(&mut a);
                }
                9 => {
                    did.push("asked for".into());
                    let _ = a.update(Msg::Cmd(Cmd::OpenDisplay));
                }
                10 => {
                    if let Some(d) = a.drec.filter(|d| made_now.contains(&d.id)) {
                        did.push("closed".into());
                        let _ = a.update(Msg::Cmd(Cmd::CloseDisplay));
                        let _ = a.update(Msg::Win(d.id, window::Event::Closed));
                    }
                }
                11 => {
                    did.push("double-click".into());
                    let _ = a.update(Msg::Cmd(Cmd::ToggleFullScreen));
                }
                12 => {
                    did.push("a video".into());
                    screen(&mut a, json!({ "type": "video", "at": 0, "video": { "id": "abcdefghijk", "title": "A song" } }));
                }
                _ => {
                    did.push("no video".into());
                    screen(&mut a, json!({ "type": "clear" }));
                }
            }
            seen.extend(journal(&mut a));
        }
        screen(&mut a, json!({ "type": "clear" }));
        // both screens there, for good
        fake.set_screens(two());
        let _ = a.update(Msg::Cmd(Cmd::ScreenMessage("WM_DISPLAYCHANGE".into())));
        let _ = a.update(Msg::Cmd(Cmd::LookAtScreens));
        let _ = a.update(Msg::Cmd(Cmd::OpenDisplay));
        for _ in 0..40 {
            at += 1000;
            let _ = a.update(Msg::Tick(from + Duration::from_millis(at)));
            opens(&mut a);
        }
        if !a.d_full {
            let _ = a.update(Msg::Cmd(Cmd::ToggleFullScreen));
        }
        seen.extend(journal(&mut a));
        let d = a.drec.expect("the display was asked for");
        let shown = has(&seen, &format!("display shown {:?}", d.id));
        let on = a.keeper.console();
        let screens = two();
        let other = screens.iter().find(|s| Some(s.id) != on).expect("another screen");
        let fills = a.d_own && a.d_full && d.win.rect == aca_shell::rules::composed_rect(other, &screens);
        let at = a.crec.map(|r| r.win.rect).unwrap_or_default();
        let home = matching(&screens, &at).map(|s| s.id) == on;
        assert!(
            shown && fills && home,
            "evening {evening}: shown {shown}, console at {at:?} (its screen: {on:?}), display {:?} own {} full {}\n{did:?}\n{seen:#?}",
            d.win.rect,
            a.d_own,
            a.d_full
        );
    }
}

/// This PC's screens waking up, 23 Dec 2026, 1:26 AM: the program had put the console back on its own screen, and Windows
/// moved it off again 0.4 s later. That is not somebody's hand: back once more; a second move is.
#[test]
fn windows_moves_the_console_after_the_change() {
    let second = || vg(3840, 535, 1920, 1080, 1032, false);
    let fake = Arc::new(Fake::with(vec![oled(2088), second()]));
    let (mut a, log) = at_the_two_screens(fake.clone(), DisplayWay::Composed, "late-move");
    let c = a.crec.expect("console").id;
    let _ = a.update(Msg::Cmd(Cmd::ConsoleTo(2840008377)));
    let _ = a.update(Msg::Read(c, Some(win(Rect::new(3832, 527, 1936, 1048), true, (1920, 1009)))));
    // the main screen drops out and comes back
    let now = [vec![vg(0, 0, 1920, 1080, 1032, true)], vec![oled(2088), second()]];
    for list in now {
        fake.set_screens(list.clone());
        let _ = a.update(Msg::Cmd(Cmd::Screens(list)));
        let _ = a.update(later(900));
        let _ = a.update(later(6000));
    }
    journal(&mut a);
    let late = Msg::Read(c, Some(win(Rect::new(-11, -11, 3862, 2110), true, (3840, 2054))));
    let _ = a.update(late.clone());
    let j = journal(&mut a);
    assert!(has(&j, "Bounds(Console, Rect { x: 4020") && has(&j, "Maximize(Console, true)"), "{j:?}");
    assert_eq!(a.keeper.console(), Some(2840008377));
    assert!(has(&log.lock().expect("log"), "Windows moved the console after the screens changed"));
    let _ = a.update(late);
    assert_eq!(a.keeper.console(), Some(3084952784), "moved again: it belongs there now");
}

// ------------------------------------------------------------------ 23 Dec 2026: the display on the only screen, and live in the preview

/// The program with one screen (a laptop with no projector), its console and the display opened by hand.
fn on_one_screen(way: DisplayWay, name: &str) -> (App, Arc<Fake>, Arc<std::sync::Mutex<Vec<String>>>) {
    let fake = Arc::new(Fake::with(vec![named(11, "", Rect::new(0, 0, 1920, 1080), 1040, 1.25, true)]));
    let data = scratch(name);
    let mut o = Options::new("http://127.0.0.1:9", data.clone(), data, Box::new(aca_console::NoBrain));
    o.platform = Some(fake.clone());
    (o.no_events, o.offline, o.display_way) = (true, true, Some(way));
    let log = logged(&mut o);
    let mut a = App::new(o).0;
    ev(&mut a, "settings", json!({ "displayAutoOpen": false, "displayId": "", "consoleDisplayId": "", "welcomeSeen": true }));
    let c = a.crec.expect("console");
    let _ = a.update(Msg::Opened(Kind::Console, c.id));
    let _ = a.update(Msg::Hwnd(Some(100)));
    let _ = a.update(Msg::Cmd(Cmd::OpenDisplay));
    let d = a.drec.expect("display");
    let _ = a.update(Msg::Opened(Kind::Display, d.id));
    let _ = a.update(Msg::Guarded(d.id, false, Some(200)));
    (a, fake, log)
}
fn win(r: Rect, maximized: bool, inside: (i32, i32)) -> aca_shell::rules::Win {
    aca_shell::rules::Win { rect: r, maximized, inside, ..Default::default() }
}

/// The user's laptop: the display's maximize button fills the screen, taskbar and title bar gone; Esc, F11, its button and
/// a double-click bring the window back to where it was.
#[test]
fn full_screen_on_the_only_screen() {
    use aca_shell::platform::KeptEvent;
    let (mut a, _, log) = on_one_screen(DisplayWay::Composed, "onescreen");
    let d = a.drec.expect("display").id;
    assert!(!a.d_full && !a.d_own && a.d_framed, "a window with a title bar");
    assert!(has(&journal(&mut a), "display raised"), "asked for by hand: seen over the console");
    let moved = Rect::new(300, 200, 900, 560);
    let _ = a.update(Msg::Read(d, Some(win(moved, false, (884, 521)))));
    let _ = a.update(Msg::Cmd(Cmd::Kept(KeptEvent::Maximize)));
    assert!(a.d_full && !a.d_framed);
    assert_eq!(a.drec.map(|r| r.win.rect), Some(Rect::new(0, 0, 1920, 1081)), "all of the screen, over the taskbar");
    let _ = a.update(Msg::DisplayKey(d, false));
    assert!(!a.d_full && a.d_framed);
    assert_eq!(a.drec.map(|r| r.win.rect), Some(moved), "Esc: the window where it was");
    let _ = a.update(Msg::DisplayKey(d, false));
    assert!(!a.d_full, "Esc again does nothing");
    // dragged to the top of the screen: Windows maximizes it; the window it was before is what comes back
    let _ = a.update(Msg::Read(d, Some(win(Rect::new(-9, -9, 1938, 1058), true, (1920, 1009)))));
    assert!(a.d_full);
    let _ = a.update(Msg::DisplayKey(d, true));
    assert_eq!((a.d_full, a.drec.map(|r| r.win.rect)), (false, Some(moved)), "F11");
    // its own button, whose second press (a double-click) is not another one; later a double-click is
    let _ = a.update(Msg::Full);
    let _ = a.update(Msg::Cmd(Cmd::Kept(KeptEvent::DoubleClick)));
    assert!(a.d_full, "one press of the button, however quick");
    std::thread::sleep(Duration::from_millis(650));
    let _ = a.update(Msg::Cmd(Cmd::Kept(KeptEvent::DoubleClick)));
    assert!(!a.d_full);
    let _ = a.update(Msg::Cmd(Cmd::DisplayFull));
    assert!(a.d_full, "Display options");
    let said = log.lock().expect("log").join("\n");
    for how in ["(its maximize button)", "(Esc)", "(maximized)", "(F11)", "(its button)", "(double-click)", "(Display options)"] {
        assert!(said.contains(how), "{how} is in the log: {said}");
    }
}

/// The keys while the display fills the only screen: the console's own shortcuts work there; Esc and F11 are the display's.
#[test]
fn the_keys_on_the_display() {
    use iced::keyboard::{Key, Modifiers, key::Named};
    let (mut a, _, _) = on_one_screen(DisplayWay::Composed, "keys");
    let d = a.drec.expect("display").id;
    let key = |k: Key| Msg::Console(aca_console::Message::Key(k, Modifiers::empty(), false));
    let view = |a: &App| a.console.as_ref().expect("console").probe()["view"].clone();
    let live = |a: &mut App| {
        let _ = a.update(Msg::Console(aca_console::Message::Frame(aca_console::FrameMsg::View(aca_console::View::Live))));
    };
    let _ = a.update(Msg::Win(d, window::Event::Focused));
    let _ = a.update(key(Key::Character("b".into())));
    assert_eq!(view(&a), json!("Bible"), "B opens the Bible, as in the console");
    // a settings window's keys are its own
    live(&mut a);
    let _ = a.update(Msg::Cmd(Cmd::OpenSettings(String::new())));
    let s = a.srec.expect("settings").id;
    let _ = a.update(Msg::Win(s, window::Event::Focused));
    let _ = a.update(key(Key::Character("b".into())));
    assert_eq!(view(&a), json!("Live"), "not from Settings");
    // Esc on the display is not the console's Clear: it takes the display out of full screen, and nothing else
    let _ = a.update(Msg::Win(d, window::Event::Focused));
    let _ = a.update(Msg::Full);
    let _ = a.update(key(Key::Named(Named::Escape)));
    let _ = a.update(Msg::DisplayKey(d, false));
    assert!(!a.d_full);
}

/// A video on the display: live in the console's preview once it has drawn, taken away while a menu is over it, and gone
/// with the video.
#[test]
fn a_video_is_live_in_the_preview() {
    aca_ui::fonts::load().expect("fonts");
    let (mut a, fake, log) = on_one_screen(DisplayWay::Composed, "live");
    let (c, d) = (a.crec.expect("console").id, a.drec.expect("display").id);
    let _ = a.update(Msg::Read(c, Some(win(Rect::new(0, 0, 1920, 1040), true, (1920, 1000)))));
    let _ = a.update(Msg::Read(d, Some(win(Rect::new(1000, 30, 960, 579), false, (960, 540)))));
    let mirrors = |f: &Fake| std::mem::take(&mut *f.mirrors.lock().expect("mirrors"));
    let video = |id: &str| json!({ "type": "video", "at": 0, "video": { "id": id, "title": "A song" } });
    let up = |a: &mut App, data: Value| {
        ev(a, "screen", data.clone());
        let _ = a.update(Msg::Console(aca_console::Message::Event(Event { name: "screen".into(), data })));
    };
    let mut r = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(13.0), Some("tiny-skia"))).expect("a renderer");
    let mut cache = user_interface::Cache::default();
    // the console looked at, as before each drawing: 1920 x 1000 points at 125 %
    let mut look = |a: &App| {
        let mut ui = UserInterface::build(a.view(c), Size::new(1536.0, 800.0), std::mem::take(&mut cache), &mut r);
        let now = iced::Event::Window(window::Event::RedrawRequested(Instant::now()));
        let _ = ui.update(&[now], iced::mouse::Cursor::Unavailable, &mut r, &mut iced::advanced::clipboard::Null, &mut Vec::new());
        cache = ui.into_cache();
    };
    up(&mut a, video("first"));
    look(&a);
    assert!(mirrors(&fake).is_empty(), "the video's page has not drawn yet: its picture");
    let _ = a.update(Msg::Cmd(Cmd::Video(aca_video::VideoEvent::Shown { ms: 900, video: true })));
    look(&a);
    let m = mirrors(&fake);
    assert_eq!(m.first().map(String::as_str), Some("mirror 200 in 100"), "{m:?}");
    assert!(m.len() == 2 && m[1].starts_with("mirror at ") && m[1].ends_with(" of 0,0 960x540"), "{m:?}");
    // (the right column, under the bar: 16:9, in the window's own points)
    let at: Vec<i32> = m[1]["mirror at ".len()..].split([',', 'x', ' ']).take(4).filter_map(|n| n.parse().ok()).collect();
    assert!(at[0] > 1400 && at[0] + at[2] <= 1920 && at[1] > 60 && (at[2] as f32 / at[3] as f32 - 16.0 / 9.0).abs() < 0.02, "{at:?}");
    look(&a);
    assert!(mirrors(&fake).is_empty(), "nothing is done again for nothing");
    // another video while it plays: it stays (the page changes, not the window)
    up(&mut a, video("second"));
    look(&a);
    assert!(mirrors(&fake).is_empty() && a.spot.is_shown());
    // a menu over it: away; closed: back; the Listen menu, at the left, does not touch it
    let menu = |a: &mut App, m: aca_console::Menu| {
        let _ = a.update(Msg::Console(aca_console::Message::Frame(aca_console::FrameMsg::MenuToggle(m))));
    };
    menu(&mut a, aca_console::Menu::Display);
    look(&a);
    assert_eq!(mirrors(&fake), ["mirror not seen"]);
    menu(&mut a, aca_console::Menu::Display);
    look(&a);
    assert_eq!(mirrors(&fake), [m[1].clone()]);
    menu(&mut a, aca_console::Menu::Input);
    look(&a);
    assert!(mirrors(&fake).is_empty() && a.spot.is_shown());
    menu(&mut a, aca_console::Menu::Input);
    // the question before quitting lies over everything
    let _ = a.update(Msg::Console(aca_console::Message::AskQuit(false)));
    look(&a);
    assert_eq!(mirrors(&fake), ["mirror not seen"]);
    let _ = a.update(Msg::Cmd(Cmd::QuitAnswer(false)));
    let _ = a.update(Msg::Console(aca_console::Message::Frame(aca_console::FrameMsg::Quit(false))));
    look(&a);
    assert!(a.spot.is_shown());
    mirrors(&fake);
    // the video leaves the screen
    up(&mut a, json!({ "type": "clear" }));
    assert_eq!(mirrors(&fake), ["mirror gone"]);
    assert!(has(&log.lock().expect("log"), "The preview shows the display live."));
}

/// A Mac (24 Dec 2026, what GitHub's Mac showed): the console fills its screen's room without the Mac's own "zoom", also after its
/// screen took another resolution; the display is exactly the projector; ⌘Q asks as the console's close button does.
#[test]
fn on_a_mac() {
    let screen = |w: i32, h: i32| Screen { work_area: Rect::new(0, 25, w, h - 25), dip: 1.0, scale: 2.0, ..scr(1, 0, w, h, true) };
    let tv = |x: i32| Screen { dip: 1.0, scale: 1.0, ..scr(2, x, 1280, 720, false) };
    let fake = Arc::new(Fake { mac: true, ..Fake::with(vec![screen(1512, 982)]) });
    let mut a = app(fake.clone(), scratch("mac"));
    a.way = DisplayWay::Composed;
    ev(&mut a, "settings", json!({ "displayAutoOpen": true, "displayId": "", "consoleDisplayId": "" }));
    let c = a.crec.expect("the console").id;
    let _ = a.update(Msg::Opened(Kind::Console, c));
    let room = Rect::new(0, 25, 1512, 957);
    assert_eq!(a.crec.map(|r| r.win.rect), Some(room), "its screen's whole room");
    let _ = a.update(Msg::Win(c, window::Event::RedrawRequested(std::time::Instant::now())));
    let _ = a.update(Msg::Read(c, Some(win(room, true, (1512, 929)))));
    // a projector plugged in, and the Mac's own screen in another resolution with it; the Mac moves the console about
    fake.set_screens(vec![screen(1920, 1080), tv(1920)]);
    let _ = a.update(Msg::Read(c, Some(win(Rect::new(628, 25, 1560, 980), false, (1560, 952)))));
    let _ = a.update(Msg::Cmd(Cmd::LookAtScreens));
    let _ = a.update(later(900));
    let j = journal(&mut a);
    assert_eq!(a.crec.map(|r| r.win.rect), Some(Rect::new(0, 25, 1920, 1055)), "{j:?}");
    let _ = a.update(later(1600));
    let d = a.drec.expect("the display").id;
    let _ = a.update(Msg::Opened(Kind::Display, d));
    assert!(a.d_own && a.d_full);
    assert_eq!(a.drec.map(|r| r.win.rect), Some(Rect::new(1920, 0, 1280, 720)), "exactly the projector");
    // a console a person made smaller stays as it was made
    let small = Rect::new(100, 100, 1100, 700);
    let _ = a.update(Msg::Read(c, Some(win(small, false, (1100, 672)))));
    fake.set_screens(vec![screen(1920, 1080)]);
    let _ = a.update(Msg::Cmd(Cmd::LookAtScreens));
    let _ = a.update(later(2900));
    assert_eq!(a.crec.map(|r| r.win.rect), Some(small));
    assert!(!a.d_own, "the projector gone: a window");
    // ⌘Q: asked first; and again after a no
    for _ in 0..2 {
        journal(&mut a);
        let _ = a.update(Msg::Cmd(Cmd::CloseAsked));
        assert!(a.quit.asking() && has(&journal(&mut a), "ask console false") && a.crec.is_some());
        let _ = a.update(Msg::Cmd(Cmd::QuitAnswer(false)));
    }
    let _ = a.update(Msg::Cmd(Cmd::CloseAsked));
    let _ = a.update(Msg::Cmd(Cmd::QuitAnswer(true)));
    assert!(a.quit.quitting);
}

/// A picture moved in the console: the display shows it so at once, and what the server says of it, a step behind, does not
/// put it back (24 Dec 2026, the user: "I want the main screen to also show as I move it live").
#[test]
fn the_display_follows_a_picture_as_it_is_moved() {
    use aca_console::Framing;
    use aca_display::Screen as Up;
    let mut a = app(Arc::new(Fake::with(vec![laptop(), projector()])), scratch("framing"));
    let up = |a: &App| match &a.display.st.screen {
        Some(Up::Image { name, zoom, x, y, turn, .. }) => (name.clone(), *zoom, *x, *y, *turn, a.display.st.still),
        s => panic!("not a picture: {s:?}"),
    };
    let said = |name: &str, x: f64| json!({ "type": "image", "image": { "name": name, "zoom": 2, "x": x, "y": 0.5 } });
    let f = |x: f64, held: bool| Framing { name: "a.png".into(), turn: 1, zoom: 2.0, x, y: 0.5, held };
    // (one that reads no pictures: its state is looked at, and what is read is shared with the other tests)
    a.display = Default::default();
    ev(&mut a, "screen", said("a.png", 0.5));
    assert_eq!(up(&a), ("a.png".into(), 2.0, 0.5, 0.5, 0, false));
    let t = Instant::now();
    a.display.framing(&f(0.7, true), t);
    assert_eq!(up(&a), ("a.png".into(), 2.0, 0.7, 0.5, 1, true));
    // the server, a step behind
    a.display.screen(&said("a.png", 0.6), t + Duration::from_millis(100));
    assert_eq!(up(&a), ("a.png".into(), 2.0, 0.7, 0.5, 1, true));
    // let go: it is where it is; a second later whoever moves it is followed again (the phone, another window)
    a.display.framing(&f(0.7, false), t + Duration::from_millis(200));
    assert!(!up(&a).5);
    a.display.screen(&said("a.png", 0.2), t + Duration::from_millis(1200));
    assert_eq!(up(&a), ("a.png".into(), 2.0, 0.2, 0.5, 0, false));
    // another picture is up: this one's framing is not its
    a.display.framing(&f(0.9, true), t + Duration::from_millis(1300));
    a.display.screen(&said("b.png", 0.4), t + Duration::from_millis(1350));
    assert_eq!(up(&a), ("b.png".into(), 2.0, 0.4, 0.5, 0, false));
    a.display.framing(&f(0.9, true), t + Duration::from_millis(1400));
    assert_eq!(up(&a).2, 0.4);
}

/// A picture goes up once it is read, aside: what was on the screen stays until then, nothing stands still (24 Dec 2026: a
/// phone's photograph takes a tenth of a second and more to read).
#[test]
fn a_picture_goes_up_once_it_is_read() {
    use aca_display::Screen as Up;
    let data = scratch("aside");
    std::fs::create_dir_all(data.join("images")).unwrap();
    for (n, c) in [("one.png", [200, 0, 0]), ("two.png", [0, 200, 0])] {
        image::RgbImage::from_pixel(2400, 1200, image::Rgb(c)).save(data.join("images").join(n)).unwrap();
    }
    std::fs::write(data.join("images").join("broken.jpg"), b"no picture at all").unwrap();
    let mut a = app(Arc::new(Fake::with(vec![laptop(), projector()])), data);
    let picture = |n: &str| json!({ "type": "image", "image": { "name": n, "zoom": 1, "x": 0.5, "y": 0.5 } });
    let up = |a: &App| match &a.display.st.screen {
        Some(Up::Image { name, zoom, .. }) => format!("{name} {zoom}"),
        Some(Up::Show { label_en, .. }) => label_en.clone(),
        s => format!("{s:?}"),
    };
    // (its reader tells the program, whose messages no window takes here: told by the test)
    let wait = |a: &mut App, want: &str| {
        let t = Instant::now();
        while up(a) != want && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5));
            let _ = a.update(Msg::Cmd(Cmd::PreviewPicture));
        }
        assert_eq!(up(a), want);
    };
    ev(&mut a, "screen", json!({ "type": "show", "labelEn": "John 3:16", "verses": [{ "n": 16, "text": "كلمة" }] }));
    let t = Instant::now();
    ev(&mut a, "screen", picture("one.png"));
    let took = t.elapsed();
    assert!(took < Duration::from_millis(30), "it stood still for {took:?}");
    assert_eq!(up(&a), "John 3:16");
    // (framed in the console meanwhile)
    a.display.framing(&aca_console::Framing { name: "one.png".into(), turn: 0, zoom: 2.0, x: 0.5, y: 0.5, held: false }, Instant::now());
    wait(&mut a, "one.png 2");
    // two pressed quickly: the last one; and a verse in between is not covered by a picture that was still on its way
    ev(&mut a, "screen", picture("two.png"));
    ev(&mut a, "screen", json!({ "type": "show", "labelEn": "John 3:17", "verses": [] }));
    std::thread::sleep(Duration::from_millis(400));
    let _ = a.update(Msg::Cmd(Cmd::PreviewPicture));
    assert_eq!(up(&a), "John 3:17");
    ev(&mut a, "screen", picture("two.png"));
    wait(&mut a, "two.png 1");
    // one that cannot be read does not keep the old one up for ever
    ev(&mut a, "screen", picture("broken.jpg"));
    wait(&mut a, "broken.jpg 1");
}

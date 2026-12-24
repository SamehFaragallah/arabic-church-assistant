//! The screen rules of electron/main.js (aca_shell::rules), table by table. The old app had no tests of its own for
//! them (its test folder holds none of these names); 3.4.29's check against "a stand-in for Electron that behaves like
//! a Mac" is written again here (`mac_full_screen_goes_in_once`).
use aca_shell::rules::*;
use std::path::Path;
use std::time::{Duration, Instant};

fn scr(id: i64, x: i32, y: i32, w: i32, h: i32, scale: f64, primary: bool) -> Screen {
    // a taskbar 48 css px high along the bottom
    let tb = (48.0 * scale).round() as i32;
    Screen { id, name: String::new(), bounds: Rect::new(x, y, w, h), work_area: Rect::new(x, y, w, h - tb), scale, dip: scale, primary }
}
fn laptop() -> Screen {
    scr(11, 0, 0, 1920, 1080, 1.0, true)
}
fn projector() -> Screen {
    scr(22, 1920, 0, 1280, 720, 1.0, false)
}
fn win(r: Rect) -> Win {
    Win { rect: r, ..Win::default() }
}
fn world<'a>(screens: &'a [Screen], console: Option<Win>, display: Option<DisplayWin>, display_id: &'a str, console_id: &'a str) -> World<'a> {
    World { screens, console, display, display_id, console_display_id: console_id, video: false }
}
const ON_LAPTOP: Rect = Rect::new(0, 0, 1920, 1032);

#[test]
fn which_screen_is_whose() {
    let one = [laptop()];
    let two = [laptop(), projector()];
    let three = [laptop(), scr(33, -1280, 0, 1280, 1024, 1.0, false), projector()];
    // (screens, console window, displayId, consoleDisplayId) -> (target, own)
    let table: Vec<(&[Screen], Option<Rect>, &str, &str, i64, bool)> = vec![
        (&one, Some(ON_LAPTOP), "", "", 11, false),
        (&one, None, "", "", 11, false),
        (&two, Some(ON_LAPTOP), "", "", 22, true),
        (&two, None, "", "", 22, true),
        // chosen in Settings: that one, even the console's own
        (&two, Some(ON_LAPTOP), "11", "", 11, false),
        (&two, Some(ON_LAPTOP), "22", "", 22, true),
        // a chosen screen that is not there: as Automatic
        (&two, Some(ON_LAPTOP), "999", "", 22, true),
        // the controls on the projector: the display goes to the other screen, the main one
        (&two, Some(Rect::new(1920, 0, 1280, 680)), "", "", 11, true),
        // three screens: the first that is neither the main one nor the console's, in the system's order
        (&three, Some(ON_LAPTOP), "", "", 33, true),
        (&three, Some(Rect::new(1920, 0, 1280, 680)), "", "", 33, true),
        (&three, Some(Rect::new(-1280, 0, 1280, 980)), "", "", 22, true),
    ];
    for (i, (screens, console, did, cid, want, own)) in table.into_iter().enumerate() {
        let w = world(screens, console.map(win), None, did, cid);
        let (d, o) = w.display_own_screen().expect("a screen");
        assert_eq!((d.id, o), (want, own), "row {i}");
        assert_eq!(w.target_display().map(|s| s.id), Some(want), "row {i}");
    }
    assert!(world(&[], None, None, "", "").display_own_screen().is_none());
}

#[test]
fn the_screens_listed_from_the_left() {
    let mut a = laptop();
    a.name = "Built-in Retina".into();
    let screens = [projector(), scr(33, -1280, 200, 1280, 1024, 1.0, false), a];
    let w = world(&screens, Some(win(ON_LAPTOP)), None, "", "");
    let rows = w.displays();
    let got: Vec<(i64, u32, &str, bool, bool, bool)> = rows.iter().map(|r| (r.id, r.number, r.label.as_str(), r.primary, r.console, r.display)).collect();
    assert_eq!(
        got,
        vec![
            (33, 1, "Screen 1 — 1280×1024", false, false, false),
            (11, 2, "Built-in Retina — 1920×1080 (main screen)", true, true, false),
            (22, 3, "Screen 3 — 1280×720", false, false, true),
        ]
    );
    // the display open somewhere else: where it is now
    let d = DisplayWin { win: Win { rect: Rect::new(-1280, 200, 1280, 1024), full_screen: true, ..Win::default() }, own: true };
    let rows = world(&screens, Some(win(ON_LAPTOP)), Some(d), "", "").displays();
    assert_eq!(rows.iter().filter(|r| r.display).map(|r| r.id).collect::<Vec<_>>(), vec![33]);
    // same x: from the top
    let stacked = [scr(1, 0, 1080, 1920, 1080, 1.0, false), scr(2, 0, 0, 1920, 1080, 1.0, true)];
    let rows = world(&stacked, None, None, "", "").displays();
    assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), vec![2, 1]);
}

#[test]
fn mixed_scales_in_css_pixels() {
    // a laptop at 200 % (physical 2880 x 1800) and a projector at 100 % to its right
    let screens = [scr(1, 0, 0, 2880, 1800, 2.0, true), scr(2, 2880, 0, 1920, 1080, 1.0, false)];
    let w = world(&screens, Some(win(Rect::new(0, 0, 2880, 1704))), None, "", "");
    let rows = w.displays();
    assert_eq!(rows[0].label, "Screen 1 — 1440×900 (main screen)");
    assert_eq!(rows[1].label, "Screen 2 — 1920×1080");
    // the console: at most 1560 x 980 css px = 3120 x 1960 here, so the whole work area
    assert_eq!(World::console_rect(&screens[0]), Rect::new(0, 0, 2880, 1704));
    assert_eq!(World::console_rect(&screens[1]), Rect::new(2880 + 180, 26, 1560, 980));
    // the numbers: 300 css px in the middle of each screen
    let n = w.screen_numbers();
    assert_eq!(n.len(), 2);
    assert_eq!((n[0].number, n[0].rect, n[0].size.as_str()), (1, Rect::new(1140, 600, 600, 600), "1440×900"));
    assert_eq!((n[1].number, n[1].rect, n[1].size.as_str()), (2, Rect::new(2880 + 810, 390, 300, 300), "1920×1080"));
    // the display sharing a 200 % screen: half its work area, 20 css px from the top right
    let one = [screens[0].clone()];
    let d = DisplayWin { win: win(Rect::new(10, 10, 800, 450)), own: false };
    let acts = world(&one, Some(win(Rect::new(0, 0, 2880, 1704))), Some(d), "", "").place_display();
    assert_eq!(acts, vec![Act::Bounds(Kind::Display, Rect::new(2880 - 1440 - 40, 40, 1440, 810))]);
}

#[test]
fn the_console_where_it_starts_and_moves() {
    let two = [laptop(), projector()];
    assert_eq!(world(&two, None, None, "", "").console_start(), Some(Rect::new(180, 26, 1560, 980)));
    assert_eq!(world(&two, None, None, "", "22").console_start(), Some(Rect::new(1920, 0, 1280, 672)));
    assert_eq!(world(&two, None, None, "", "404").console_start(), Some(Rect::new(180, 26, 1560, 980)));
    // placeConsole: not open, or no such screen: false
    assert_eq!(world(&two, None, None, "", "").place_console("22"), None);
    assert_eq!(world(&two, Some(win(ON_LAPTOP)), None, "", "").place_console("404"), None);
    let c = Win { rect: ON_LAPTOP, full_screen: true, minimized: true, maximized: true, ..Win::default() };
    assert_eq!(
        world(&two, Some(c), None, "", "").place_console("22"),
        Some(vec![
            Act::FullScreen(Kind::Console, false),
            Act::Restore(Kind::Console),
            Act::Maximize(Kind::Console, false),
            Act::Bounds(Kind::Console, Rect::new(1920, 0, 1280, 672)),
            Act::Maximize(Kind::Console, true),
            Act::Focus(Kind::Console),
            Act::PlaceDisplay,
        ])
    );
    assert_eq!(world(&two, Some(win(ON_LAPTOP)), None, "", "").place_console("11").map(|a| a.len()), Some(5));
}

#[test]
fn place_display_table() {
    let one = [laptop()];
    let two = [laptop(), projector()];
    let full_on = |r: Rect| DisplayWin { win: Win { rect: r, full_screen: true, ..Win::default() }, own: true };
    let framed = |r: Rect| DisplayWin { win: win(r), own: false };
    let proj = Rect::new(1920, 0, 1280, 720);
    let corner = Rect::new(1920 - 960 - 20, 20, 960, 540);
    let table: Vec<(&str, &[Screen], Option<DisplayWin>, bool, Vec<Act>)> = vec![
        ("nothing open", &two, None, false, vec![]),
        ("full screen on the projector already: left as it is", &two, Some(full_on(proj)), false, vec![]),
        ("composed on it, a pixel past its bottom: left as it is", &two, Some(full_on(Rect::new(1920, 0, 1280, 721))), false, vec![]),
        ("full screen on it as it was before its resolution changed", &two, Some(full_on(Rect::new(1920, 0, 1024, 769))), false,
            vec![Act::LeaveFullScreen(Kind::Display, vec![Act::Bounds(Kind::Display, proj), Act::FullScreen(Kind::Display, true)])]),
        ("on the projector, not full screen", &two, Some(DisplayWin { win: win(proj), own: true }), false,
            vec![Act::Bounds(Kind::Display, proj), Act::FullScreen(Kind::Display, true)]),
        ("full screen on the wrong screen", &two, Some(full_on(ON_LAPTOP)), false,
            vec![Act::LeaveFullScreen(Kind::Display, vec![Act::Bounds(Kind::Display, proj), Act::FullScreen(Kind::Display, true)])]),
        ("one screen: a window at the top right", &one, Some(framed(Rect::new(0, 0, 800, 600))), false, vec![Act::Bounds(Kind::Display, corner)]),
        ("one screen, full screen by a double-click", &one, Some(DisplayWin { win: Win { rect: ON_LAPTOP, full_screen: true, ..Win::default() }, own: false }), false,
            vec![Act::LeaveFullScreen(Kind::Display, vec![Act::Bounds(Kind::Display, corner)])]),
        ("projector plugged in: made again", &two, Some(framed(Rect::new(0, 0, 800, 600))), false, vec![Act::RemakeDisplay]),
        ("projector taken out: made again", &one, Some(full_on(proj)), false, vec![Act::RemakeDisplay]),
        ("projector plugged in under a video: moved, not made again", &two, Some(framed(Rect::new(0, 0, 800, 600))), true,
            vec![Act::Bounds(Kind::Display, proj), Act::FullScreen(Kind::Display, true)]),
        ("projector taken out under a video: a window", &one, Some(full_on(proj)), true,
            vec![Act::LeaveFullScreen(Kind::Display, vec![Act::Bounds(Kind::Display, corner)])]),
    ];
    for (what, screens, d, video, want) in table {
        let mut w = world(screens, Some(win(ON_LAPTOP)), d, "", "");
        w.video = video;
        assert_eq!(w.place_display(), want, "{what}");
    }
    // openDisplay: open already -> placed and shown without the focus; else the window's kind
    let w = world(&two, Some(win(ON_LAPTOP)), Some(full_on(proj)), "", "");
    assert_eq!(w.reopen_display(), Some(vec![Act::ShowInactive(Kind::Display)]));
    let w = world(&two, Some(win(ON_LAPTOP)), None, "", "");
    assert_eq!(w.reopen_display(), None);
    assert_eq!(w.open_display_spec(), (true, "The display window was opened (full screen on its own screen)."));
    assert_eq!(world(&one, Some(win(ON_LAPTOP)), None, "", "").open_display_spec().0, false);
}

#[test]
fn matching_screen() {
    let two = [laptop(), projector()];
    let m = |r: Rect| matching(&two, &r).map(|s| s.id);
    assert_eq!(m(Rect::new(1800, 0, 400, 300)), Some(22)); // more of it on the projector
    assert_eq!(m(Rect::new(1700, 0, 400, 300)), Some(11));
    assert_eq!(m(Rect::new(5000, 100, 10, 10)), Some(22)); // off every screen: the nearest
    assert_eq!(m(Rect::new(-900, 100, 10, 10)), Some(11));
}

#[test]
fn what_the_system_reports() {
    let two = [laptop(), projector()];
    let one = [laptop()];
    assert_eq!(reports(&one, &two), vec!["one plugged in"]);
    assert_eq!(reports(&two, &one), vec!["one taken out"]);
    let mut moved = two.clone();
    moved[1].bounds.x = 1900;
    moved[1].work_area.x = 1900;
    assert_eq!(reports(&two, &moved), vec!["bounds, workArea"]);
    let mut menu = two.clone();
    menu[1].work_area.height = 720;
    assert_eq!(reports(&two, &menu), vec!["workArea"]);
    let mut scaled = two.clone();
    scaled[0].scale = 1.25;
    assert_eq!(reports(&two, &scaled), vec!["scaleFactor"]);
    assert!(reports(&two, &two).is_empty());
    // the key: ids, places, sizes, scales (not work areas), sorted
    assert_eq!(screens_key(&two), "11:0,0,1920x1080@1|22:1920,0,1280x720@1");
    assert_eq!(screens_key(&menu), screens_key(&two));
    assert_eq!(screens_key(&scaled), "11:0,0,1920x1080@1.25|22:1920,0,1280x720@1");
}

#[test]
fn reports_that_come_together_are_one() {
    let t0 = Instant::now();
    let ms = |n: u64| t0 + Duration::from_millis(n);
    let one = [laptop()];
    let two = [laptop(), projector()];
    let mut w = ScreenWatch::new(&one);
    assert_eq!(w.fire(ms(0), &two), Watch::Nothing); // nothing reported yet
    w.report(ms(0), "one plugged in");
    w.report(ms(300), "bounds, workArea");
    assert_eq!(w.due(), Some(ms(1100)));
    assert_eq!(w.fire(ms(1099), &two), Watch::Nothing);
    assert_eq!(w.fire(ms(1100), &two), Watch::Changed("The screens changed (bounds, workArea): the display goes where it should.".into()));
    assert_eq!(w.due(), None);
    // only a work area (a Mac's menu bar hidden by full screen): nothing
    let mut menu = two.clone();
    menu[1].work_area.height = 720;
    w.report(ms(2000), "workArea");
    assert_eq!(w.fire(ms(2800), &menu), Watch::Nothing);
}

#[test]
fn screens_that_keep_changing_wait_until_they_settle() {
    let t0 = Instant::now();
    let s = |n: u64| t0 + Duration::from_secs(n);
    let one = [laptop()];
    let two = [laptop(), projector()];
    let mut w = ScreenWatch::new(&one);
    let mut got = Vec::new();
    // a flaky cable: in and out every 2 s
    for i in 0..7u64 {
        w.report(s(2 * i), if i % 2 == 0 { "one plugged in" } else { "one taken out" });
        let now = s(2 * i) + Duration::from_millis(800);
        got.push(match w.fire(now, if i % 2 == 0 { &two } else { &one }) {
            Watch::Changed(_) => "placed",
            Watch::Settling(Some(_)) => "settling, noted",
            Watch::Settling(None) => "settling",
            Watch::Nothing => "nothing",
        });
    }
    assert_eq!(got, vec!["placed", "placed", "placed", "placed", "settling, noted", "settling", "settling"]);
    // quiet for 5 s after the last (12.8 s): placed once more, and that is all
    assert_eq!(w.due(), Some(s(17) + Duration::from_millis(800)));
    assert_eq!(w.fire(s(17), &two), Watch::Nothing);
    assert_eq!(w.fire(s(18), &two), Watch::Changed("The screens have settled: the display goes where it should.".into()));
    assert_eq!((w.due(), w.fire(s(19), &two)), (None, Watch::Nothing));
    // quiet for 20 s: the next change is followed again
    w.report(s(40), "one taken out");
    assert!(matches!(w.fire(s(40) + Duration::from_millis(800), &one), Watch::Changed(_)));
}

/// 3.4.29 (13 Dec 2026): a Mac hides a screen's menu bar while a window is full screen on it, and tells that as a
/// change of the screens. 3.4.28 then left full screen and went back in, over and over (22 times in 14 s in the old
/// check); now the display goes full screen once. A projector plugged in and taken out still moves the display there
/// and back.
#[test]
fn mac_full_screen_goes_in_once() {
    let mut m = Mac::new();
    // the projector plugged in: the display is made again, full screen there, once
    m.screens.push(projector());
    m.step("one plugged in");
    assert_eq!((m.remade, m.full, m.placed), (1, 1, 1));
    let d = m.display.expect("open");
    assert!(d.own && d.win.full_screen && d.win.rect == projector().bounds);
    // taken out: back in a window on the laptop
    m.screens.retain(|s| s.id != 22);
    m.now += Duration::from_secs(30);
    m.step("one taken out");
    let d = m.display.expect("open");
    assert_eq!((m.remade, m.full), (2, 1));
    assert!(!d.own && !d.win.full_screen && d.win.rect == Rect::new(940, 20, 960, 540));
}

/// A stand-in for a Mac: full screen hides the menu bar of its screen (its work area grows) and is reported as a change
/// of the screens; leaving full screen shows it again.
struct Mac {
    screens: Vec<Screen>,
    display: Option<DisplayWin>,
    watch: ScreenWatch,
    now: Instant,
    full: i32,
    remade: i32,
    placed: i32,
}
impl Mac {
    fn new() -> Mac {
        let screens = vec![laptop()];
        let watch = ScreenWatch::new(&screens);
        Mac { screens, display: Some(DisplayWin { win: win(Rect::new(940, 20, 960, 540)), own: false }), watch, now: Instant::now(), full: 0, remade: 0, placed: 0 }
    }
    fn world(&self) -> World<'_> {
        World { screens: &self.screens, console: Some(win(ON_LAPTOP)), display: self.display, display_id: "", console_display_id: "", video: false }
    }
    fn apply(&mut self, acts: Vec<Act>) -> Vec<&'static str> {
        let mut said = Vec::new();
        let mut todo = acts;
        while !todo.is_empty() {
            match todo.remove(0) {
                Act::RemakeDisplay => {
                    self.remade += 1;
                    self.display = None;
                    let (own, _) = self.world().open_display_spec();
                    self.display = Some(DisplayWin { win: win(Rect::new(100, 100, 800, 600)), own });
                    todo.extend(self.world().place_display());
                }
                Act::Bounds(Kind::Display, r) => {
                    if let Some(d) = self.display.as_mut() {
                        d.win.rect = r;
                    }
                }
                Act::FullScreen(Kind::Display, on) => {
                    let Some(d) = self.display.as_mut() else { continue };
                    d.win.full_screen = on;
                    if on {
                        self.full += 1;
                    }
                    let r = d.win.rect;
                    for s in self.screens.iter_mut() {
                        if s.bounds.area_with_rect(&r) {
                            s.work_area = if on { s.bounds } else { Rect::new(s.bounds.x, s.bounds.y + 25, s.bounds.width, s.bounds.height - 25) };
                            said.push("workArea");
                        }
                    }
                }
                Act::LeaveFullScreen(Kind::Display, then) => {
                    if let Some(d) = self.display.as_mut() {
                        d.win.full_screen = false;
                    }
                    said.push("workArea");
                    todo.splice(0..0, then);
                }
                _ => {}
            }
        }
        said
    }
    /// a report, then up to 14 s of what follows (each report settled 800 ms later)
    fn step(&mut self, why: &str) {
        let mut why = why.to_string();
        for _ in 0..14 {
            self.watch.report(self.now, &why);
            self.now += Duration::from_millis(1000);
            let screens = self.screens.clone();
            match self.watch.fire(self.now, &screens) {
                Watch::Changed(_) => {
                    self.placed += 1;
                    let acts = self.world().place_display();
                    match self.apply(acts).first() {
                        Some(s) => why = s.to_string(),
                        None => break,
                    }
                }
                _ => break,
            }
        }
    }
}

trait Overlaps {
    fn area_with_rect(&self, r: &Rect) -> bool;
}
impl Overlaps for Rect {
    fn area_with_rect(&self, r: &Rect) -> bool {
        r.x < self.x + self.width && self.x < r.x + r.width && r.y < self.y + self.height && self.y < r.y + r.height
    }
}

#[test]
fn leaving_full_screen_waits_for_a_mac() {
    let t0 = Instant::now();
    let l = Leaving::new(Kind::Display, vec![Act::FullScreen(Kind::Display, true)], t0);
    assert!(!l.ready(t0 + Duration::from_millis(1499), false));
    assert!(l.ready(t0 + Duration::from_millis(10), true));
    assert!(l.ready(t0 + Duration::from_millis(1500), false));
}

#[test]
fn quit_flow() {
    let t0 = Instant::now();
    let ms = |n: u64| t0 + Duration::from_millis(n);
    // the console's own question, answered
    let mut q = QuitFlow::default();
    assert_eq!(q.close_asked(ms(0), true, true), QuitAct::AskConsole(true));
    q.ack();
    assert_eq!(q.due(), None);
    assert_eq!(q.tick(ms(5000)), QuitAct::Nothing);
    assert_eq!(q.answer(false), QuitAct::Nothing);
    assert!(!q.quitting);
    assert_eq!(q.close_asked(ms(6000), true, false), QuitAct::AskConsole(false));
    q.ack();
    assert_eq!(q.answer(true), QuitAct::Close);
    assert!(q.quitting);
    // quitting: the window just closes
    assert_eq!(q.close_asked(ms(7000), true, false), QuitAct::Close);
    // the console never says its question is up: the system's box after 1.5 s
    let mut q = QuitFlow::default();
    q.close_asked(ms(0), true, false);
    assert_eq!(q.due(), Some(ms(1500)));
    assert_eq!(q.tick(ms(1499)), QuitAct::Nothing);
    assert_eq!(q.tick(ms(1500)), QuitAct::NativeBox(false));
    assert_eq!(q.tick(ms(4000)), QuitAct::Nothing);
    assert_eq!(q.native_answer(1), QuitAct::Nothing);
    assert_eq!(q.native_answer(0), QuitAct::Close);
    // the console not ready (loading, crashed): the box at once
    let mut q = QuitFlow::default();
    assert_eq!(q.close_asked(ms(0), false, true), QuitAct::NativeBox(true));
    // Windows shutting down, the tray's Quit: no question
    let mut q = QuitFlow::default();
    q.quit_now();
    assert_eq!(q.close_asked(ms(0), true, true), QuitAct::Close);
    // the box's words
    let b = native_box(true);
    assert_eq!((b.message, b.default_id, b.cancel_id), ("Arabic Church Assistant is listening. Stop listening and quit?", 1, 1));
    let b = native_box(false);
    assert_eq!((b.message, b.default_id, b.buttons[0]), ("Quit Arabic Church Assistant?", 0, "Quit Arabic Church Assistant"));
    assert_eq!(b.detail, "The display window and the display links (OBS, other PCs) close too.");
}

#[test]
fn awake_tray_and_what_pages_may_ask() {
    let mut a = Awake::default();
    assert_eq!([a.speech(false), a.speech(true), a.speech(true), a.speech(false)], [None, Some(true), None, Some(false)]);
    let m = tray_menu(false, false);
    assert_eq!(m.tooltip, "Arabic Church Assistant");
    assert_eq!(m.items.iter().map(|i| i.1).collect::<Vec<_>>(), vec!["Show the console", "Open the display", "Start listening", "", "Quit Arabic Church Assistant"]);
    let m = tray_menu(true, true);
    assert_eq!(m.tooltip, "Arabic Church Assistant — listening");
    assert_eq!((m.items[1].1, m.items[2].1), ("Close the display", "Stop listening"));
    assert_eq!(screen_mode_arg("extend", "win32"), Some("/extend"));
    assert_eq!(screen_mode_arg("clone", "win32"), Some("/clone"));
    assert_eq!(screen_mode_arg("mirror", "win32"), None);
    assert_eq!(screen_mode_arg("extend", "darwin"), None);
    assert_eq!(screen_mode_note("clone", "/clone"), "Screens: Duplicate (Windows' DisplaySwitch /clone).");
    for (p, ok) in [("/cast", true), ("/cast?x=1&y=a.b", true), ("/display-2/x_y", true), ("//evil.example", false), ("/a b", false), ("https://x", false), ("/é", false), ("", false)] {
        assert_eq!(app_path_ok(p), ok, "{p}");
    }
    assert!(external_ok("https://www.youtube.com/watch?v=x") && !external_ok("http://x") && !external_ok("file:///c:/"));
    let (d, r) = (Path::new("D"), Path::new("R"));
    assert_eq!(folder("history", d, r), d.join("history"));
    assert_eq!(folder("logs", d, r), d.join("logs"));
    assert_eq!(folder("recordings", d, r), d.join("recordings"));
    assert_eq!(folder("engine", d, r), r.join("engine"));
    assert_eq!(folder("app", d, r), r.to_path_buf());
    assert_eq!(folder("../x", d, r), r.to_path_buf());
    assert_eq!([js_round(2.5), js_round(-0.5), js_round(-1.5), js_round(0.49)], [3, 0, -1, 0]);
}

// ------------------------------------------------------------------ a screen that drops out (21 Dec 2026)

fn named(id: i64, name: &str, b: Rect, work_h: i32, scale: f64, primary: bool) -> Screen {
    Screen { id, name: name.into(), bounds: b, work_area: Rect::new(b.x, b.y, b.width, work_h), scale, dip: scale, primary }
}
const OLED: i64 = 3084952784;
const VG: i64 = 2840008377;
/// the developer's screens as the 5:30 PM journal has them (target\rel\win-check-2\windows.json)
fn oled(work_h: i32) -> Screen {
    named(OLED, "MAG321UX OLED", Rect::new(0, 0, 3840, 2160), work_h, 1.5, true)
}
fn vg(x: i32, y: i32, w: i32, h: i32, work_h: i32, primary: bool) -> Screen {
    named(VG, "VG259QM", Rect::new(x, y, w, h), work_h, 1.0, primary)
}

/// The program's way through a change of the screens, without windows: reports settled by `ScreenWatch`, then the
/// `Keeper` (or, `old`, placeDisplay straight away as before), the acts applied to a console and a display.
struct Sim {
    screens: Vec<Screen>,
    console: Win,
    display: Option<DisplayWin>,
    watch: ScreenWatch,
    keeper: Keeper,
    old: bool,
    t0: Instant,
    /// (seconds, act) for every act done because of a change
    done: Vec<(f64, String)>,
    notes: Vec<String>,
}
impl Sim {
    fn new(screens: Vec<Screen>, old: bool) -> Sim {
        let mut s = Sim {
            watch: ScreenWatch::new(&screens),
            keeper: Keeper::new(),
            console: Win::default(),
            display: None,
            screens,
            old,
            t0: Instant::now(),
            done: Vec::new(),
            notes: Vec::new(),
        };
        // the start: the console maximized on the main screen, the display opened where the rules say
        let w = s.world();
        let r = w.console_start().expect("a screen");
        let on = matching(&s.screens, &r).map(|x| x.id);
        s.keeper.made(on, &s.screens.clone());
        s.console = Win { rect: r, maximized: true, ..Win::default() };
        s.remake(0.0);
        s.done.clear();
        s
    }
    fn at(&self, secs: f64) -> Instant {
        self.t0 + Duration::from_secs_f64(secs)
    }
    fn world(&self) -> World<'_> {
        World { screens: &self.screens, console: Some(self.console), display: self.display, display_id: "", console_display_id: "", video: false }
    }
    fn remake(&mut self, secs: f64) {
        let (own, _) = self.world().open_display_spec();
        self.display = Some(DisplayWin { win: win(Rect::new(100, 100, 960, 540)), own });
        let acts = self.world().place_display();
        self.apply(acts, secs);
    }
    fn apply(&mut self, acts: Vec<Act>, secs: f64) {
        for a in acts {
            self.done.push((secs, a.to_string()));
            match a {
                Act::Bounds(Kind::Console, r) => self.console.rect = r,
                Act::Maximize(Kind::Console, on) => self.console.maximized = on,
                Act::FullScreen(Kind::Console, on) => self.console.full_screen = on,
                Act::Bounds(Kind::Display, r) => {
                    if let Some(d) = self.display.as_mut() {
                        d.win.rect = r;
                    }
                }
                Act::FullScreen(Kind::Display, on) => {
                    if let Some(d) = self.display.as_mut() {
                        d.win.full_screen = on;
                    }
                }
                Act::LeaveFullScreen(Kind::Display, then) => {
                    if let Some(d) = self.display.as_mut() {
                        d.win.full_screen = false;
                    }
                    self.apply(then, secs);
                }
                Act::RemakeDisplay => self.remake(secs),
                Act::PlaceDisplay => {
                    let more = self.world().place_display();
                    self.apply(more, secs);
                }
                _ => {}
            }
        }
    }
    /// Windows' own doing: the screens as they are now (seen by the 1.5 s read), and where it put the console
    fn system(&mut self, secs: f64, screens: Vec<Screen>, console: Option<Rect>) {
        if let Some(r) = console {
            self.console.rect = r;
        }
        for why in reports(&self.screens, &screens) {
            self.watch.report(self.at(secs), &why);
        }
        self.screens = screens;
    }
    /// the program's 250 ms timer, from `from` to `to` seconds
    fn run(&mut self, from: f64, to: f64) {
        let mut t = from;
        while t <= to + 1e-9 {
            let now = self.at(t);
            if self.watch.due().is_some_and(|d| d <= now) {
                let screens = self.screens.clone();
                if let Watch::Changed(n) = self.watch.fire(now, &screens) {
                    self.notes.push(n);
                    if self.old {
                        self.apply(vec![Act::PlaceDisplay], t);
                    } else {
                        let on = matching(&self.screens, &self.console.rect).map(|s| s.id);
                        let s = self.keeper.settled(now, &screens, on);
                        self.settled(s, t);
                    }
                }
            }
            if !self.old && self.keeper.due().is_some_and(|d| d <= now) {
                let screens = self.screens.clone();
                if let Some(s) = self.keeper.expired(now, &screens) {
                    if self.watch.storming(now) {
                        self.watch.again(now);
                    } else {
                        self.settled(s, t);
                    }
                }
            }
            t += 0.25;
        }
    }
    fn settled(&mut self, s: Settled, secs: f64) {
        match s {
            Settled::Hold { note, .. } => self.notes.push(note),
            Settled::Place { console_to, note } => {
                self.notes.push(note);
                let mut acts = console_to.and_then(|id| self.world().return_console(id)).unwrap_or_default();
                acts.push(Act::PlaceDisplay);
                self.apply(acts, secs);
            }
        }
    }
    fn console_on(&self) -> Option<i64> {
        matching(&self.screens, &self.console.rect).map(|s| s.id)
    }
    fn display_on(&self) -> Option<(i64, bool)> {
        let d = self.display?;
        matching(&self.screens, &d.win.rect).map(|s| (s.id, d.win.full_screen))
    }
}

/// The 5:30 PM sequence (R1): the display full screen on the VG259QM; the OLED (the console's screen) reported gone
/// for about 3 s (the VG259QM alone at 0,0, 1024x768 then 1920x1080, as the main screen), Windows moving the console
/// to it; then both back as before with the console left on the VG259QM. It must end with the console maximized on
/// the OLED and the display filling the VG259QM, and nothing moved by us while the OLED was away. The old rule on the
/// same sequence ends as it did (display on the OLED, console on the projector).
#[test]
fn the_main_screen_drops_out_for_three_seconds() {
    let start = vec![oled(2088), vg(3840, 535, 1920, 1080, 1032, false)];
    for old in [false, true] {
        let mut s = Sim::new(start.clone(), old);
        assert_eq!(s.console_on(), Some(OLED));
        assert_eq!(s.display_on(), Some((VG, true)));
        s.run(0.0, 3.9);
        s.system(4.0, vec![vg(0, 0, 1024, 768, 768, true)], Some(Rect::new(-8, -8, 1040, 744)));
        s.run(4.0, 5.4);
        s.system(5.5, vec![vg(0, 0, 1920, 1080, 1032, true)], Some(Rect::new(-8, -8, 1936, 1048)));
        s.run(5.5, 6.9);
        let during: Vec<String> = s.done.iter().map(|d| d.1.clone()).collect();
        s.system(7.0, vec![oled(2160), vg(3840, 535, 1920, 1080, 1080, false)], Some(Rect::new(3832, 527, 1936, 1048)));
        s.run(7.0, 8.4);
        // the taskbars come back: work areas only
        s.system(8.5, vec![oled(2088), vg(3840, 535, 1920, 1080, 1032, false)], None);
        s.run(8.5, 20.0);
        if old {
            assert!(!during.is_empty(), "the old rule moved the display while the OLED was away");
            assert_eq!((s.console_on(), s.display_on()), (Some(VG), Some((OLED, true))), "as at 5:30 PM");
            continue;
        }
        assert!(during.is_empty(), "nothing moved while the OLED was away: {during:?}");
        assert!(s.notes.iter().any(|n| n.contains("MAG321UX OLED, the console's screen, is gone: nothing is moved for 8 s")), "{:?}", s.notes);
        assert!(s.notes.iter().any(|n| n.contains("is back: the console goes back on it")), "{:?}", s.notes);
        assert_eq!(s.console_on(), Some(OLED));
        assert!(s.console.maximized);
        assert_eq!(s.console.rect, World::console_rect(&oled(2160)));
        assert_eq!(s.display_on(), Some((VG, true)));
        assert_eq!(s.display.map(|d| (d.own, d.win.rect)), Some((true, Rect::new(3840, 535, 1920, 1080))));
        // what was done, and when: only at 8 s (the reports of 7.0 s settled at 7.8 s; the timer goes every 250 ms):
        // the console back on the OLED, and the display, already full screen on the VG259QM, left as it is
        assert_eq!(
            s.done,
            vec![
                (8.0, "the console not maximized".to_string()),
                (8.0, "the console to 750,345 2340×1470".to_string()),
                (8.0, "the console maximized".to_string()),
                (8.0, "the display placed".to_string()),
            ]
        );
    }
}

/// R2: a projector really taken out and plugged in again is followed as by the old rule, act for act; R3 for it: the
/// operator's screen is never left covered.
#[test]
fn a_projector_out_and_in_as_before() {
    for screens in [vec![laptop(), projector()], vec![oled(2088), vg(3840, 535, 1920, 1080, 1032, false)]] {
        let (main, other) = (screens[0].clone(), screens[1].clone());
        let mut runs = Vec::new();
        for old in [true, false] {
            let mut s = Sim::new(screens.clone(), old);
            s.system(1.0, vec![main.clone()], None);
            s.run(1.0, 4.0);
            let out = (s.display_on(), s.display.map(|d| d.own));
            // one screen: a framed window, not over the whole console's screen
            assert_eq!(out, (Some((main.id, false)), Some(false)));
            s.system(30.0, vec![main.clone(), other.clone()], None);
            s.run(30.0, 33.0);
            assert_eq!(s.display_on(), Some((other.id, true)));
            assert_eq!(s.console_on(), Some(main.id));
            runs.push(s.done.clone());
        }
        assert_eq!(runs[0], runs[1], "the same acts at the same times");
    }
}

/// R3: the console's screen gone for good. Held for 8 s, then the old rule: the display never stays full screen on
/// the screen Windows moved the console to.
#[test]
fn the_console_screen_gone_for_good() {
    let side = named(33, "Side", Rect::new(-1280, 0, 1280, 1024), 984, 1.0, false);
    // two screens: one left, the display a framed window on it after the hold
    let mut s = Sim::new(vec![laptop(), projector()], false);
    s.system(1.0, vec![named(22, "", Rect::new(0, 0, 1280, 720), 680, 1.0, true)], Some(Rect::new(0, 0, 1280, 680)));
    s.run(1.0, 9.5);
    assert!(s.done.is_empty(), "held: {:?}", s.done);
    s.run(9.5, 12.0);
    assert_eq!(s.display_on(), Some((22, false)));
    assert_eq!(s.display.map(|d| d.own), Some(false));
    // three screens: the console moved to the projector by Windows; the display goes to the third
    let mut s = Sim::new(vec![laptop(), side.clone(), projector()], false);
    assert_eq!(s.display_on(), Some((33, true)));
    s.system(1.0, vec![side.clone(), named(22, "", Rect::new(1920, 0, 1280, 720), 680, 1.0, true)], Some(Rect::new(1920, 0, 1280, 680)));
    s.run(1.0, 12.0);
    assert_eq!(s.console_on(), Some(22));
    assert_eq!(s.display_on(), Some((33, true)));
    // later the laptop comes back: the console goes back on it
    s.system(40.0, vec![laptop(), side, projector()], None);
    s.run(40.0, 43.0);
    assert_eq!(s.console_on(), Some(11));
    assert_eq!(s.display_on(), Some((33, true)));
}

/// R4: screens that keep changing are left alone until they settle, the hold's end too.
#[test]
fn a_flaky_main_screen_is_left_until_it_settles() {
    let mut s = Sim::new(vec![laptop(), projector()], false);
    let gone = vec![named(22, "", Rect::new(0, 0, 1280, 720), 680, 1.0, true)];
    for i in 0..6 {
        let t = 1.0 + 2.0 * i as f64;
        s.system(t, if i % 2 == 0 { gone.clone() } else { vec![laptop(), projector()] }, None);
        s.run(t, t + 1.9);
    }
    // in and out three times: held, back (the console was never moved), held, back, then the storm: nothing more
    assert!(s.done.iter().all(|d| d.1 == "the display placed"), "{:?}", s.done);
    assert!(s.watch.storming(s.at(12.0)));
    let before = s.done.len();
    s.run(13.0, 40.0);
    assert!(s.done.iter().all(|d| d.1 == "the display placed"), "{:?}", s.done);
    // once they have settled the display is where it should be
    assert_eq!(s.done.len(), before + 1, "{:?}", s.done);
    assert_eq!((s.console_on(), s.display_on()), (Some(11), Some((22, true))));
    // the same, ending with the console's screen gone: held, given up on, and the display off the operator's screen
    let mut s = Sim::new(vec![laptop(), projector()], false);
    for i in 0..7 {
        let t = 1.0 + 2.0 * i as f64;
        s.system(t, if i % 2 == 0 { gone.clone() } else { vec![laptop(), projector()] }, Some(if i % 2 == 0 { Rect::new(0, 0, 1280, 680) } else { ON_LAPTOP }));
        s.run(t, t + 1.9);
    }
    s.run(15.0, 60.0);
    assert_eq!((s.console_on(), s.display_on()), (Some(22), Some((22, false))), "{:?} {:?}", s.done, s.notes);
}

#[test]
fn the_composed_display_rectangle() {
    let (o, v) = (oled(2088), vg(3840, 535, 1920, 1080, 1032, false));
    let both = [o.clone(), v.clone()];
    // the developer's PC: the VG259QM's left side touches the OLED, its bottom is free
    assert_eq!(composed_rect(&v, &both), Rect::new(3840, 535, 1920, 1081));
    // the OLED: the VG259QM is on its right, nothing below it
    assert_eq!(composed_rect(&o, &both), Rect::new(0, 0, 3840, 2161));
    // a screen with another below: the right; with others below and right: the left; then the top
    let a = named(1, "", Rect::new(0, 0, 1920, 1080), 1040, 1.0, true);
    let below = named(2, "", Rect::new(0, 1080, 1920, 1080), 1040, 1.0, false);
    let right = named(3, "", Rect::new(1920, 0, 1920, 1080), 1040, 1.0, false);
    let left = named(4, "", Rect::new(-1920, 0, 1920, 1080), 1040, 1.0, false);
    let above = named(5, "", Rect::new(0, -1080, 1920, 1080), 1040, 1.0, false);
    assert_eq!(composed_rect(&a, &[a.clone(), below.clone()]), Rect::new(0, 0, 1921, 1080));
    assert_eq!(composed_rect(&a, &[a.clone(), below.clone(), right.clone()]), Rect::new(-1, 0, 1921, 1080));
    assert_eq!(composed_rect(&a, &[a.clone(), below.clone(), right.clone(), left.clone()]), Rect::new(0, -1, 1920, 1081));
    // every side touches a screen: a pixel short at the bottom
    assert_eq!(composed_rect(&a, &[a.clone(), below, right, left, above]), Rect::new(0, 0, 1920, 1079));
    // corners only touch: still free
    let corner = named(6, "", Rect::new(1920, 1080, 800, 600), 560, 1.0, false);
    assert_eq!(composed_rect(&a, &[a.clone(), corner]), Rect::new(0, 0, 1920, 1081));
    // the way from the environment
    // (composed unless asked otherwise: Windows since the visible runs of 21 Dec 2026, 8:10 PM, a Mac since 24 Dec)
    let own = if cfg!(any(windows, target_os = "macos")) { DisplayWay::Composed } else { DisplayWay::FullScreen };
    assert_eq!(DisplayWay::from_env(None), own);
    assert_eq!(DisplayWay::from_env(Some("fullscreen")), DisplayWay::FullScreen);
    assert_eq!(DisplayWay::from_env(Some(" Composed ")), DisplayWay::Composed);
    assert_eq!(DisplayWay::from_env(Some("other")), own);
}

#[test]
fn the_screens_and_acts_in_words() {
    assert_eq!(
        describe(&[oled(2088), vg(3840, 535, 1920, 1080, 1032, false)]),
        "MAG321UX OLED 3840×2160 at 0,0 150 % main; VG259QM 1920×1080 at 3840,535 100 %"
    );
    assert_eq!(describe(&[]), "none");
    assert_eq!(describe(&[laptop()]), "screen 11 1920×1080 at 0,0 100 % main");
    let r = Rect::new(3840, 535, 1920, 1080);
    assert_eq!(Act::Bounds(Kind::Display, r).to_string(), "the display to 3840,535 1920×1080");
    assert_eq!(
        Act::LeaveFullScreen(Kind::Display, vec![Act::Bounds(Kind::Display, r), Act::FullScreen(Kind::Display, true)]).to_string(),
        "the display out of full screen, then the display to 3840,535 1920×1080, then the display full screen"
    );
    assert_eq!(Act::Maximize(Kind::Console, true).to_string(), "the console maximized");
    assert_eq!(Act::RemakeDisplay.to_string(), "the display made again");
}

/// "make sure this sizes well and works on all scaling options" (22 Dec 2026): on every common screen at every scaling
/// Windows offers it, each window opens inside its screen, and may be made no larger than the screen by its own least size.
#[test]
fn every_window_fits_every_screen() {
    let screens = [(1280, 720), (1280, 800), (1366, 768), (1600, 900), (1920, 1080), (1920, 1200), (2256, 1504), (2560, 1440), (2560, 1600), (2880, 1800), (3840, 2160)];
    let mut small = 0;
    for (w, h) in screens {
        for k in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0, 3.5] {
            if (w as f64 / k) < 700.0 {
                continue; // (Windows does not offer it: under 700 px of width)
            }
            // a taskbar of 48 px at the bottom, and the screen to the right of another one
            let bar = (48.0 * k) as i32;
            let s = Screen { id: 1, bounds: Rect::new(1920, 0, w, h), work_area: Rect::new(1920, 0, w, h - bar), scale: k, dip: k, ..Screen::default() };
            let room = (s.work_area.width as f64 / k, s.work_area.height as f64 / k);
            for size in [CONSOLE_MAX, (SETTINGS_SIZE.0 as f64, SETTINGS_SIZE.1 as f64), SIGN_IN_SIZE] {
                let r = middle(&s, size);
                let wa = s.work_area;
                assert!(r.x >= wa.x && r.y >= wa.y && r.x + r.width <= wa.x + wa.width && r.y + r.height <= wa.y + wa.height, "{w}x{h} at {k}: {r:?} of {wa:?}");
                // as large as wanted when there is room
                assert!((r.width - s.px(size.0).min(wa.width)).abs() <= 1 && (r.height - s.px(size.1).min(wa.height)).abs() <= 1);
            }
            for min in [CONSOLE_MIN, SETTINGS_MIN, SIGN_IN_MIN] {
                let (mw, mh) = min_inside(&s, min);
                assert!(mw <= min.0 && mh <= min.1);
                assert!((mw + 16.0) as f64 <= room.0 + 0.01 && (mh + 40.0) as f64 <= room.1 + 0.01, "{w}x{h} at {k}: at least {mw}x{mh} in {room:?}");
                if (mw, mh) != min {
                    small += 1;
                } else {
                    assert!(room.0 >= min.0 as f64 && room.1 >= min.1 as f64);
                }
            }
        }
    }
    assert!(small > 10, "some screens are smaller than the least size: {small}");
}

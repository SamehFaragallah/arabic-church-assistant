//! Every sample state parses and lays out at 1920x1080, 1280x720 and 1024x768 with no text outside the window, and
//! the fitting rule's numbers are written to tests/fit-table.md (copied into NOTES.md).
use aca_display::layout::{Plan, plan};
use aca_display::state::{DisplayState, Screen};
use std::fmt::Write as _;
use std::path::PathBuf;

fn states() -> Vec<(String, PathBuf)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("states");
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
        .expect("states folder")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| (p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), p))
        .collect();
    v.sort();
    v
}

#[test]
fn every_state_lays_out_inside_the_window() {
    aca_ui::fonts::load().expect("fonts");
    let list = states();
    assert!(list.len() >= 20, "{} states", list.len());
    let mut table = String::from("| state | window | fs (vh) | text px | lines | English lines | height / limit |\n|---|---|---|---|---|---|---|\n");
    for (name, path) in &list {
        let st = DisplayState::from_file(path).expect("parses");
        assert!(st.screen.is_some(), "{name}");
        for (w, h) in [(1920.0f32, 1080.0f32), (1280.0, 720.0), (1024.0, 768.0)] {
            match plan(&st, w, h) {
                Plan::Slide { blocks, fit, lower, width, .. } => {
                    assert!(width <= w, "{name}");
                    let mut y = 0.0;
                    for b in &blocks {
                        assert!(b.width <= w && b.width > 0.0, "{name}: a block {} wide", b.width);
                        for (t, x0, x1) in b.para.lines(Some(b.width)) {
                            assert!(x0 >= -0.5 && x1 <= b.width + 0.5, "{name} {w}x{h}: a line from {x0} to {x1} in {}: {t}", b.width);
                        }
                        y += b.top + b.height;
                    }
                    assert!(fit.height <= fit.limit + 0.5 || fit.fs_vh <= 1.5 + 1e-3, "{name} {w}x{h}: {fit:?}");
                    assert!(y <= h, "{name} {w}x{h}: the slide is {y} tall");
                    if fit.at_most {
                        assert_eq!(fit.fs_vh, if lower { 5.2 } else { 12.0 }, "{name}: a short verse stops at the largest size");
                    }
                    writeln!(table, "| {name} | {w}x{h} | {:.3} | {:.1} | {} | {} | {:.0} / {:.0} |", fit.fs_vh, fit.font_px, fit.lines, fit.en_lines, fit.height, fit.limit).ok();
                }
                Plan::Picture { path, .. } => {
                    let p = path.expect("a picture path");
                    assert!(aca_display::widgets::load_picture(&p, 0, false).is_some(), "{name}: {}", p.display());
                }
                Plan::Link { url, .. } => {
                    let (_, n) = aca_display::widgets::qr(&url).expect("a QR code");
                    assert!(n >= 21 + 4, "{name}: {n}");
                }
                Plan::Black => assert!(matches!(st.screen, Some(Screen::Video { .. }))),
                Plan::Nothing => assert!(matches!(st.screen, Some(Screen::Clear))),
            }
        }
    }
    std::fs::write(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("fit-table.md"), &table).ok();
    println!("{table}");
}

#[test]
fn bad_fields_fall_back() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/states/bad-fields.json");
    let st = DisplayState::from_file(&path).expect("parses");
    let s = &st.settings;
    assert_eq!((s.text_size(), s.line_spacing(), s.transition_ms(), s.background()), (1.0, 1.0, 450.0, "dark"));
    assert_eq!(s.font().key, "naskh");
    assert!(s.show_reference(), "0 is not false: the reference stays (c.showReference !== false)");
    let Some(Screen::Show { verses, en, label, .. }) = &st.screen else { panic!("a verse") };
    assert_eq!((verses.len(), en.len(), label.as_str()), (3, 0, "42"));
    assert_eq!(verses[1].text, "");
    // an older screen coming late is left out
    let mut st = DisplayState::default();
    assert!(st.apply_screen(&serde_json::json!({ "type": "clear", "at": 20 })));
    assert!(!st.apply_screen(&serde_json::json!({ "type": "message", "at": 10, "text": "x" })));
    assert_eq!(aca_display::layout::repeat_mark("هللويا ×2"), ("هللويا", Some("2")));
    assert_eq!(aca_display::layout::repeat_mark("هللويا×2"), ("هللويا×2", None));
}

/// 26 Dec 2026, the user: "give me the option in settings to disable the song name and chorus words at the bottom to save space
/// so the text can be bigger", and of the letters "it should be a control of how bold it is"
#[test]
fn a_songs_name_off_and_letters_bolder() {
    aca_ui::fonts::load().expect("fonts");
    let song = |cfg: serde_json::Value| {
        let mut st = DisplayState::default();
        st.apply_settings(&cfg);
        st.apply_screen(&serde_json::json!({ "type": "lyrics", "at": 1, "song": { "title": "\u{0627}\u{0633}\u{0645}", "tag": "\u{0627}\u{0644}\u{0642}\u{0631}\u{0627}\u{0631}",
            "lines": ["\u{0633}\u{0628}\u{062D}\u{0648}\u{0627} \u{0627}\u{0644}\u{0631}\u{0628}", "\u{064A}\u{0627} \u{0643}\u{0644} \u{0627}\u{0644}\u{0623}\u{0645}\u{0645}", "\u{0628}\u{0627}\u{0631}\u{0643}\u{0648}\u{0627}", "\u{0627}\u{0633}\u{0645}\u{0647}"] } }));
        let Plan::Slide { blocks, fit, .. } = plan(&st, 1920.0, 1080.0) else { panic!("a slide") };
        let ink = blocks[0].para.lines(Some(blocks[0].width)).iter().map(|l| l.2 - l.1).fold(0.0, f32::max);
        (blocks.len(), fit.font_px, ink)
    };
    let (n, size, ink) = song(serde_json::json!({}));
    let (n2, larger, _) = song(serde_json::json!({ "showSongName": false, "textSize": 1.5 }));
    let with = song(serde_json::json!({ "textSize": 1.5 })).1;
    assert_eq!((n, n2), (2, 1));
    assert!(larger > with * 1.05 && with > size * 0.99, "{size}, {with}, then {larger}");
    // (the reference after a verse is another switch)
    assert_eq!(song(serde_json::json!({ "showReference": false })).0, 2);
    // a little bolder: thicker strokes, the letters where they were; from 1 on the font's own bold
    assert_eq!(song(serde_json::json!({ "textBold": 0.6 })), (2, size, ink));
    let bold = song(serde_json::json!({ "textBold": 1 })).2;
    assert!(bold > ink * 1.01, "{ink} then {bold}: the bold letters of the font");
    let f = aca_ui::fonts::arabic_font("naskh");
    assert_eq!((f.at(0.0), f.at(1.0)), ((400, 0.0), (700, 0.0)));
    assert!(f.at(0.5).1 > 0.01 && f.at(2.0) == (700, f.bolder));
    // out of its range, or not a number
    let st = |v: serde_json::Value| { let mut s = DisplayState::default(); s.apply_settings(&serde_json::json!({ "textBold": v })); s.settings.boldness() };
    assert_eq!([st(9.into()), st((-1).into()), st("x".into()), st(serde_json::Value::Null)], [2.0, 0.0, 0.0, 0.0]);
}

/// The Tasbe7na app's look (26 Dec 2026): sizes and places as on its own second screen (tasbe7na.com/web at 1280 x 720), the
/// brackets where a repeated part begins and ends, a long verse whole on one slide
#[test]
fn the_look_of_tasbe7na() {
    aca_ui::fonts::load().expect("fonts");
    let make = |cfg: serde_json::Value, sc: serde_json::Value| {
        let mut st = DisplayState::default();
        st.apply_settings(&serde_json::json!({ "slideLook": "tasbe7na" }));
        st.apply_settings(&cfg);
        st.apply_screen(&sc);
        st
    };
    let slide = |st: &DisplayState| match plan(st, 1920.0, 1080.0) { Plan::Slide { blocks, fit, corner, .. } => (blocks, fit, corner), _ => panic!("a slide") };
    let none = serde_json::json!({});
    // a song: (words)2 over two lines, its verse's number before it; not the song's name
    let song = |lines: serde_json::Value, look: serde_json::Value| serde_json::json!({ "type": "lyrics", "at": 1, "song": { "title": "x", "tag": "y", "lines": lines, "look": look } });
    let two = song(serde_json::json!(["\u{0627}\u{0644}\u{0644}\u{0647} \u{0645}\u{0639}\u{0646}\u{0627}", "\u{0643}\u{0644} \u{064A}\u{0648}\u{0645} ×2"]), serde_json::json!({ "lead": "1", "chorus": false, "marks": [[0, 5, 0], [1, 6, 2]] }));
    let words = |st: &DisplayState| {
        let Some(Screen::Lyrics { lines, lead, chorus, marks, .. }) = &st.screen else { panic!("a song") };
        aca_display::tasbe7na::song(lines, lead, *chorus, marks, &aca_display::tasbe7na::ink(&st.settings)).iter().map(|s| s.text.clone()).collect::<Vec<_>>().concat()
    };
    let st = make(none.clone(), two);
    assert_eq!(words(&st), "(1)\u{a0}\u{0627}\u{0644}\u{0644}\u{0647} (\u{0645}\u{0639}\u{0646}\u{0627}\n\u{0643}\u{0644} \u{064A}\u{0648}\u{0645})2");
    let (b, fit, corner) = slide(&st);
    assert_eq!((b.len(), corner.is_none(), fit.lines, fit.at_most), (1, true, 2, true));
    assert!((fit.font_px - 216.0).abs() < 0.01, "a fifth of the height: {}", fit.font_px);
    // one whose places are not known: the whole line; a long one: smaller, never higher than the screen
    let st = make(none.clone(), song(serde_json::json!(["\u{0643}\u{0644} ×3"]), serde_json::Value::Null));
    assert_eq!(words(&st), "(\u{0643}\u{0644})3");
    let st = make(none.clone(), song(serde_json::json!(["\u{0643}\u{0644}", "\u{0643}\u{0644}", "\u{0643}\u{0644}", "\u{0643}\u{0644}", "\u{0643}\u{0644}"]), serde_json::Value::Null));
    let (_, fit, _) = slide(&st);
    assert!(fit.font_px < 152.0 && fit.font_px > 148.0 && fit.height <= 1080.0, "{fit:?}");
    // a verse: its number before it, the chapter in the corner in their digits; the reference off: neither
    let verse = |t: String| serde_json::json!({ "type": "show", "at": 1, "label": "\u{064A}\u{0648}\u{062D}\u{0646}\u{0627} \u{0663}: \u{0661}\u{0666}", "verses": [{ "n": 16, "text": t }] });
    let st = make(none.clone(), verse("\u{0644}\u{0623}\u{0646}\u{0647}".into()));
    let (b, fit, corner) = slide(&st);
    let (corner, left) = corner.expect("the chapter");
    assert_eq!(corner.para.lines(None)[0].0.trim_matches('\u{200f}'), "\u{064A}\u{0648}\u{062D}\u{0646}\u{0627} 3");
    assert!((left - 20.0).abs() < 0.01 && (fit.font_px - 172.8).abs() < 0.01 && b.len() == 1, "{left} {fit:?}");
    assert!(slide(&make(serde_json::json!({ "showReference": false }), verse("\u{0644}\u{0623}\u{0646}\u{0647}".into()))).2.is_none());
    // the longest: all of it on one slide
    let long = "\u{0641}\u{064A} \u{0627}\u{0644}\u{0628}\u{062F}\u{0621} \u{062E}\u{0644}\u{0642} ".repeat(28);
    let (b, fit, _) = slide(&make(none.clone(), verse(long)));
    assert!(fit.lines >= 5 && fit.height <= 1080.0 && fit.font_px > 90.0, "{fit:?}");
    assert!(b[0].para.lines(Some(b[0].width)).iter().all(|l| l.1 >= -0.5 && l.2 <= b[0].width + 0.5));
    // over green: a black edge under every letter
    assert!(slide(&make(serde_json::json!({ "background": "green" }), verse("\u{0644}\u{0623}\u{0646}\u{0647}".into()))).0[0].over.is_some());
    // as a lower third: our own box, in its font
    let st = make(serde_json::json!({ "layout": "lower" }), verse("\u{0644}\u{0623}\u{0646}\u{0647}".into()));
    assert!(matches!(plan(&st, 1920.0, 1080.0), Plan::Slide { lower: true, corner: None, .. }) && st.settings.font().key == "jomhuria");
}

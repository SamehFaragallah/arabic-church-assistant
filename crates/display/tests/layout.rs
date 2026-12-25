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
                Plan::Slide { blocks, fit, lower, width } => {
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

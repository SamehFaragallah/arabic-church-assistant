//! The zoom change between verses is drawn as a zoom (display.html TRANSITIONS.zoom: in from scale(.9), out to
//! scale(1.06)), and a picture covering a box keeps its middle there (CSS background-size: cover). 21 Dec 2026.
use aca_display::widgets::{Place, place};
use aca_display::{Anim, DisplayState, Transition, plan, view};
use iced::advanced::renderer::{self, Headless};
use iced::{Color, Element, Size};
use iced_runtime::user_interface::{self, UserInterface};
use serde_json::json;
use std::time::{Duration, Instant};

fn transition(kind: &str, was_on: bool, t0: Instant) -> Transition {
    let mut st = DisplayState::default();
    st.apply_settings(&json!({ "transition": kind, "transitionMs": 1000 }));
    Transition::new(&st, was_on, t0)
}

#[test]
fn zoom_scales() {
    let t0 = Instant::now();
    let tr = transition("zoom", false, t0);
    let (_, a) = tr.at(t0, 1920.0, 1080.0);
    assert!((a.scale - 0.9).abs() < 0.01, "comes in from scale(.9): {}", a.scale);
    let (_, a) = tr.at(t0 + Duration::from_millis(500), 1920.0, 1080.0);
    assert!(a.scale > 0.9 && a.scale < 1.0, "on its way: {}", a.scale);
    let (_, a) = tr.at(t0 + Duration::from_millis(1100), 1920.0, 1080.0);
    assert_eq!(a.scale, 1.0);
    let leave = transition("zoom", true, t0);
    let (old, a) = leave.at(t0 + Duration::from_millis(400), 1920.0, 1080.0);
    assert!(old && a.scale > 1.0 && a.scale <= 1.06, "the old one grows as it leaves: {}", a.scale);
    // the other kinds do not scale
    let (_, a) = transition("rise", false, t0).at(t0 + Duration::from_millis(100), 1920.0, 1080.0);
    assert_eq!(a.scale, 1.0);
}

#[test]
fn cover_fills_the_box_from_the_middle() {
    let r = place(Place::Cover, 320.0, 180.0, 400.0, 400.0);
    assert!((r.height - 400.0).abs() < 0.01 && r.width > 400.0, "{r:?}");
    assert!((r.x + r.width / 2.0 - 200.0).abs() < 0.01 && (r.y).abs() < 0.01, "{r:?}");
}

/// A change moves the slide as it stands: its lines are not broken elsewhere while it goes (23 Dec 2026: the sideways
/// change was made with the slide's margins, so the words were set again, narrower, until it stood still).
#[test]
fn a_change_moves_the_slide_as_it_is() {
    aca_ui::fonts::load().unwrap();
    let mut r = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia"))).unwrap();
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/states/verse-en.json");
    for layout in ["full", "lower"] {
        let mut st = DisplayState::from_file(&path).unwrap();
        st.apply_settings(&json!({ "layout": layout, "background": "black" }));
        let (w, h) = (1280u32, 720u32);
        let p = plan(&st, w as f32, h as f32);
        let mut draw = |anim: Anim| {
            let e: Element<'_, (), iced::Theme, iced::Renderer> = view(&st, &p, w as f32, h as f32, anim);
            let mut ui = UserInterface::build(e, Size::new(w as f32, h as f32), user_interface::Cache::default(), &mut r);
            ui.draw(&mut r, &iced::Theme::Dark, &renderer::Style { text_color: Color::WHITE }, iced::mouse::Cursor::Unavailable);
            r.screenshot(Size::new(w, h), 1.0, Color::BLACK)
        };
        let still = draw(Anim::default());
        for (dx, dy) in [(-200i32, 0i32), (96, 0), (0, 40), (0, -100)] {
            let moved = draw(Anim { dx: dx as f32, dy: dy as f32, ..Anim::default() });
            // (each square of 16 points of the slide at rest, where the change has it now)
            for y in (0..h as i32 - 16).step_by(16) {
                for x in (0..w as i32 - 16).step_by(16) {
                    let (mx, my) = (x + dx, y + dy);
                    if mx < 0 || my < 0 || mx + 16 > w as i32 || my + 16 > h as i32 {
                        continue;
                    }
                    let mean = |px: &[u8], x: i32, y: i32| (0..256).map(|i| px[(((y + i / 16) * w as i32 + x + i % 16) * 4) as usize] as i32).sum::<i32>() / 256;
                    let d = (mean(&still, x, y) - mean(&moved, mx, my)).abs();
                    assert!(d <= 40, "{layout}, moved by {dx},{dy}: the square at {x},{y} differs by {d}");
                }
            }
        }
    }
}

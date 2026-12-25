//! A picture on the display, drawn by the processor: turned, moved by a hand (there at once), framed by a button (it glides).
use aca_display::{Anim, DisplayState, plan, view};
use iced::advanced::clipboard;
use iced::advanced::renderer::{self, Headless};
use iced::{Color, Font, Pixels, Size, Theme, mouse, window};
use iced_runtime::user_interface::{Cache, State, UserInterface};
use serde_json::json;
use std::time::{Duration, Instant};

const W: u32 = 640;
const H: u32 = 360;

/// Its window, frame after frame.
struct Win {
    r: iced::Renderer,
    cache: Option<Cache>,
}
impl Win {
    fn new() -> Win {
        let r = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(16.0), Some("tiny-skia"))).expect("the processor");
        Win { r, cache: Some(Cache::default()) }
    }
    /// One frame: its points, and whether another is asked for.
    fn frame(&mut self, st: &DisplayState, at: Instant) -> (Vec<u8>, bool) {
        let p = plan(st, W as f32, H as f32);
        let mut ui = UserInterface::build(view::<()>(st, &p, W as f32, H as f32, Anim::default()), Size::new(W as f32, H as f32), self.cache.take().unwrap_or_default(), &mut self.r);
        let mut out = Vec::new();
        let (state, _) = ui.update(&[iced::Event::Window(window::Event::RedrawRequested(at))], mouse::Cursor::Unavailable, &mut self.r, &mut clipboard::Null, &mut out);
        ui.draw(&mut self.r, &Theme::Dark, &renderer::Style { text_color: Color::WHITE }, mouse::Cursor::Unavailable);
        self.cache = Some(ui.into_cache());
        let px = self.r.screenshot(Size::new(W, H), 1.0, Color::BLACK);
        (px, matches!(state, State::Updated { redraw_request: window::RedrawRequest::NextFrame, .. }))
    }
}
/// (the last picture read is kept, for all of the program: one test at a time)
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn shown(name: &str, turn: u8, zoom: f64, x: f64, y: f64) -> DisplayState {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("aca-display-pictures");
    let file = dir.join(name);
    if !file.is_file() {
        // (red, green / blue, white: 400 x 200)
        std::fs::create_dir_all(&dir).expect("a folder");
        image::RgbImage::from_fn(400, 200, |x, y| {
            image::Rgb(match (x < 200, y < 100) {
                (true, true) => [255, 0, 0],
                (false, true) => [0, 255, 0],
                (true, false) => [0, 0, 255],
                (false, false) => [255, 255, 255],
            })
        })
        .save(&file)
        .expect("written");
    }
    let mut st = DisplayState { images_dir: Some(dir), ..DisplayState::default() };
    st.apply_screen(&json!({ "type": "image", "image": { "name": name, "zoom": zoom, "x": x, "y": y, "turn": turn } }));
    st
}
fn at(px: &[u8], x: u32, y: u32) -> char {
    let i = ((y * W + x) * 4) as usize;
    match (px[i] > 128, px[i + 1] > 128, px[i + 2] > 128) {
        (true, true, true) => 'w',
        (true, false, false) => 'r',
        (false, true, false) => 'g',
        (false, false, true) => 'b',
        (false, false, false) => '.',
        _ => '?',
    }
}

#[test]
fn turned() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let shown = |turn, zoom, x, y| shown("turned.png", turn, zoom, x, y);
    // (whole: 640 x 320 lying, 180 x 360 standing in the middle)
    for (turn, seen, beside) in [(0, "rgbw", 'r'), (1, "brwg", '.'), (2, "wbgr", 'w'), (3, "gwrb", '.')] {
        let (px, _) = Win::new().frame(&shown(turn, 1.0, 0.5, 0.5), Instant::now());
        let (dx, dy) = if turn % 2 == 0 { (200, 100) } else { (60, 120) };
        let got: String = [(320 - dx, 180 - dy), (320 + dx, 180 - dy), (320 - dx, 180 + dy), (320 + dx, 180 + dy)].iter().map(|(x, y)| at(&px, *x, *y)).collect();
        assert_eq!((got.as_str(), at(&px, 100, 60)), (seen, beside), "turn {turn}");
    }
}

#[test]
fn a_button_glides_and_a_hand_does_not() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let t = Instant::now();
    let shown = |turn, zoom, x, y| shown("glides.png", turn, zoom, x, y);
    let (from, to) = (shown(0, 2.0, 0.0, 0.0), shown(0, 2.0, 1.0, 1.0));
    let there = Win::new().frame(&to, t).0;
    // a button: the first frame is where it was, more are asked for, and it arrives (the clock is the computer's own)
    let mut w = Win::new();
    let start = w.frame(&from, Instant::now()).0;
    let (px, more) = w.frame(&to, Instant::now());
    assert!(more, "nothing asked for the next frame: it stayed where it was until something else drew the window");
    assert!(px != there);
    std::thread::sleep(Duration::from_millis(120));
    let (px, more) = w.frame(&to, Instant::now());
    assert!(more && px != there && px != start, "on its way");
    std::thread::sleep(Duration::from_millis(280));
    let (px, more) = w.frame(&to, Instant::now());
    assert!(!more && px == there);
    // a hand: at once
    let mut held = to.clone();
    held.still = true;
    let mut w = Win::new();
    w.frame(&from, Instant::now());
    let (px, more) = w.frame(&held, Instant::now());
    assert!(!more && px == there);
    // let go: it is there already
    assert!(!w.frame(&to, Instant::now()).1);
    // another way up is another picture: no glide either
    let (px, more) = w.frame(&shown(1, 2.0, 1.0, 1.0), Instant::now());
    assert!(!more && px == Win::new().frame(&shown(1, 2.0, 1.0, 1.0), t).0);
}

/// (by hand: cargo test … -p aca-display --test pictures -- --ignored --nocapture) how long the processor takes for a frame
/// of a large picture on a 1080p projector
#[test]
#[ignore]
fn how_long_the_processor_takes() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("aca-display-pictures");
    std::fs::create_dir_all(&dir).expect("a folder");
    let file = dir.join("large.jpg");
    image::RgbImage::from_fn(4000, 3000, |x, y| image::Rgb([(x / 16) as u8, (y / 12) as u8, (x * y / 50000) as u8])).save(&file).expect("written");
    let (w, h) = (1920.0, 1080.0);
    let mut r = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(16.0), Some("tiny-skia"))).expect("the processor");
    let mut cache = Some(Cache::default());
    for (what, zoom, still) in [("read and first drawn", 1.0, true), ("whole", 1.0, true), ("zoomed, at rest", 2.0, false), ("zoomed, moved by a hand", 2.0, true)] {
        let mut took = Vec::new();
        for i in 0..6 {
            let mut st = shown("large.jpg", 0, zoom, 0.3 + i as f64 / 50.0, 0.4);
            st.still = still;
            let t = Instant::now();
            let p = plan(&st, w, h);
            let mut ui = UserInterface::build(view::<()>(&st, &p, w, h, Anim::default()), Size::new(w, h), cache.take().unwrap_or_default(), &mut r);
            let mut out = Vec::new();
            let _ = ui.update(&[iced::Event::Window(window::Event::RedrawRequested(Instant::now()))], mouse::Cursor::Unavailable, &mut r, &mut clipboard::Null, &mut out);
            ui.draw(&mut r, &Theme::Dark, &renderer::Style { text_color: Color::WHITE }, mouse::Cursor::Unavailable);
            cache = Some(ui.into_cache());
            let _ = r.screenshot(Size::new(w as u32, h as u32), 1.0, Color::BLACK);
            took.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        println!("{what}: {}", took.iter().map(|t| format!("{t:.0}")).collect::<Vec<_>>().join(" "));
    }
}

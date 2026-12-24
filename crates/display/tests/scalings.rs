//! "Make sure this sizes well and works on all scaling options" (the user, 22 Dec 2026): on a projector the slide is the
//! same whatever scaling Windows has for it. A slide's sizes are parts of the window, so the same 1920 x 1080 points must
//! hold the same picture at 100, 125, 150 ... 300 %. Compared by squares of 16 points, as `both_ways.rs`.
use aca_display::{Anim, DisplayState, plan, view};
use iced::advanced::renderer::{self, Headless};
use iced::{Color, Element, Size};
use iced_runtime::user_interface::{self, UserInterface};
use std::path::PathBuf;

const W: u32 = 1920;
const H: u32 = 1080;

fn draw(r: &mut iced::Renderer, st: &DisplayState, scale: f32) -> Vec<u8> {
    let (w, h) = (W as f32 / scale, H as f32 / scale);
    let mut px = vec![];
    // (twice: a picture may reach the card's memory only after the first drawing that asked for it)
    for _ in 0..2 {
        let p = plan(st, w, h);
        let e: Element<'_, (), iced::Theme, iced::Renderer> = view(st, &p, w, h, Anim::default());
        let mut ui = UserInterface::build(e, Size::new(w, h), user_interface::Cache::default(), r);
        ui.draw(r, &iced::Theme::Dark, &renderer::Style { text_color: Color::WHITE }, iced::mouse::Cursor::Unavailable);
        px = r.screenshot(Size::new(W, H), scale, Color::BLACK);
    }
    px
}

/// the most a square of 16 points differs (of 255), and where
fn most(a: &[u8], b: &[u8]) -> (i32, u32, u32) {
    let mut worst = (0, 0, 0);
    for sy in 0..H / 16 {
        for sx in 0..W / 16 {
            let mut d = [0i32; 3];
            for y in sy * 16..sy * 16 + 16 {
                for x in sx * 16..sx * 16 + 16 {
                    let i = ((y * W + x) * 4) as usize;
                    (0..3).for_each(|c| d[c] += a[i + c] as i32 - b[i + c] as i32);
                }
            }
            let m = d.iter().map(|v| (v / 256).abs()).max().unwrap_or(0);
            if m > worst.0 {
                worst = (m, sx * 16, sy * 16);
            }
        }
    }
    worst
}

fn every_scaling(by: &str) {
    aca_ui::fonts::load().unwrap();
    let Some(mut r) = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some(by))) else {
        return eprintln!("no {by} here: not compared");
    };
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("states");
    let (mut seen, mut wrong) = (0, vec![]);
    for f in std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
        let st = DisplayState::from_file(&f).unwrap();
        let name = f.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let one = draw(&mut r, &st, 1.0);
        for k in [1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0] {
            let (m, x, y) = most(&one, &draw(&mut r, &st, k));
            // (letters stand on whole points, and a paragraph is a whole number of px high, which at 300 % is 3 points: a
            // stroke or the lower third's gold line may be that much further at another scaling)
            if m > 40.max((k * 18.0) as i32) {
                wrong.push(format!("{name} at {} %: a square at {x},{y} differs by {m} of 255", k * 100.0));
            }
            seen += 1;
        }
    }
    assert!(seen > 100, "{seen} pictures");
    assert!(wrong.is_empty(), "{} of {seen}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn by_the_graphics_card() {
    every_scaling("wgpu");
}
#[test]
fn by_the_processor() {
    every_scaling("tiny-skia");
}

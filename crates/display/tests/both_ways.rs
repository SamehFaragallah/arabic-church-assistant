//! Every kind of slide drawn by the graphics card and by the processor (an old PC or laptop whose card cannot be used,
//! 22 Dec 2026): the same picture. Compared by squares of 16 pixels: the edges of letters are smoothed a little
//! differently, a picture or a text in another place is not that.
use aca_display::{Anim, DisplayState, plan, view};
use iced::advanced::renderer::{self, Headless};
use iced::{Color, Element, Size};
use iced_runtime::user_interface::{self, UserInterface};
use std::path::PathBuf;

const W: u32 = 1280;
const H: u32 = 720;

fn draw(r: &mut iced::Renderer, st: &DisplayState) -> Vec<u8> {
    let mut px = vec![];
    // (twice: a picture may reach the card's memory only after the first drawing that asked for it)
    for _ in 0..2 {
        let p = plan(st, W as f32, H as f32);
        let e: Element<'_, (), iced::Theme, iced::Renderer> = view(st, &p, W as f32, H as f32, Anim::default());
        let mut ui = UserInterface::build(e, Size::new(W as f32, H as f32), user_interface::Cache::default(), r);
        ui.draw(r, &iced::Theme::Dark, &renderer::Style { text_color: Color::WHITE }, iced::mouse::Cursor::Unavailable);
        px = r.screenshot(Size::new(W, H), 1.0, Color::BLACK);
    }
    px
}

#[test]
fn the_card_and_the_processor_draw_the_same_slides() {
    aca_ui::fonts::load().unwrap();
    let make = |by| iced::futures::executor::block_on(<iced::Renderer as Headless>::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some(by)));
    let Some(mut card) = make("wgpu") else { return eprintln!("no graphics card here: not compared") };
    let mut soft = make("tiny-skia").expect("the processor");
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("states");
    let mut seen = 0;
    for f in std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
        let st = DisplayState::from_file(&f).unwrap();
        let (a, b) = (draw(&mut card, &st), draw(&mut soft, &st));
        let mut most = 0;
        for sy in 0..H / 16 {
            for sx in 0..W / 16 {
                let mut d = [0i32; 3];
                for y in sy * 16..sy * 16 + 16 {
                    for x in sx * 16..sx * 16 + 16 {
                        let i = ((y * W + x) * 4) as usize;
                        (0..3).for_each(|c| d[c] += a[i + c] as i32 - b[i + c] as i32);
                    }
                }
                most = most.max(d.iter().map(|v| (v / 256).abs()).max().unwrap_or(0));
            }
        }
        assert!(most <= 16, "{}: a square differs by {most} of 255", f.display());
        seen += 1;
    }
    assert!(seen > 15, "{seen} slides");
}

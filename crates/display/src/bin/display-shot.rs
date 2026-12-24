//! display-shot <state.json> [--size 1920x1080] [--out-size 960x540] [--by processor|card] --shot out.png
//! Draws the display for a state and saves the picture, with no window at all: iced's headless renderer (graphics
//! card, else the processor) draws the same widgets the display window shows.
//! (21 Dec 2026: an iced window made with `visible: false` is never drawn on Windows, so its screenshot came out
//! blank; a window off the screen would take the focus from whoever is working at the computer, so none is opened.)
use aca_display::{Anim, DisplayState, plan, view};
use iced::advanced::renderer::{self, Headless};
use iced::{Color, Element, Size};
use iced_runtime::user_interface::{self, UserInterface};
use std::path::PathBuf;

fn size_arg(args: &[String], flag: &str) -> Option<(u32, u32)> {
    let v = args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1))?;
    let (w, h) = v.split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

fn fail(e: impl std::fmt::Display) -> ! {
    eprintln!("{e}");
    std::process::exit(1)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (Some(state), Some(shot)) = (args.get(1).filter(|a| !a.starts_with("--")), args.iter().position(|a| a == "--shot").and_then(|i| args.get(i + 1))) else {
        eprintln!("display-shot <state.json> [--size 1920x1080] [--out-size 960x540] --shot out.png");
        std::process::exit(2);
    };
    aca_ui::fonts::load().unwrap_or_else(|e| fail(format!("fonts: {e}")));
    let st = DisplayState::from_file(&PathBuf::from(state)).unwrap_or_else(|e| fail(e));
    let (w, h) = size_arg(&args, "--size").unwrap_or((1920, 1080));
    let (ow, oh) = size_arg(&args, "--out-size").unwrap_or((w, h));
    let (fw, fh) = (w as f32, h as f32);
    let by = args.iter().position(|a| a == "--by").and_then(|i| args.get(i + 1)).map(|b| if b == "processor" { "tiny-skia" } else { "wgpu" });
    let mut r = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(iced::Font::DEFAULT, iced::Pixels(16.0), by))
        .unwrap_or_else(|| fail("no renderer"));
    let p = plan(&st, fw, fh);
    let element: Element<'_, (), iced::Theme, iced::Renderer> = view(&st, &p, fw, fh, Anim::default());
    let mut ui = UserInterface::build(element, Size::new(fw, fh), user_interface::Cache::default(), &mut r);
    ui.draw(&mut r, &iced::Theme::Dark, &renderer::Style { text_color: Color::WHITE }, iced::mouse::Cursor::Unavailable);
    let px = r.screenshot(Size::new(ow, oh), ow as f32 / fw, Color::BLACK);
    let img = image::RgbaImage::from_raw(ow, oh, px).unwrap_or_else(|| fail("the picture had no pixels"));
    let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
    rgb.save(shot).unwrap_or_else(|e| fail(format!("{shot}: {e}")));
    println!("saved {shot} ({ow}x{oh}, drawn at {w}x{h} by {})", r.name());
}

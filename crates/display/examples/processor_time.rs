//! How long the processor takes to draw one frame of the display (22 Dec 2026: an old laptop that cannot use its
//! graphics card), while a verse changes and when only a part changed.  processor_time <state.json> [1920x1080]
use aca_display::{Anim, DisplayState, plan, view};
use iced::advanced::renderer::{self, Headless};
use iced::{Color, Element, Rectangle, Size};
use iced_renderer::fallback;
use iced_runtime::user_interface::{self, UserInterface};
use iced_tiny_skia::graphics::Viewport;
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    aca_ui::fonts::load().unwrap();
    let st = DisplayState::from_file(&std::path::PathBuf::from(&a[0])).unwrap();
    let (w, h) = a.get(1).and_then(|s| s.split_once('x')).map_or((1920u32, 1080u32), |(w, h)| (w.parse().unwrap(), h.parse().unwrap()));
    let mut r = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia"))).unwrap();
    let mut px = tiny_skia::Pixmap::new(w, h).unwrap();
    let mut mask = tiny_skia::Mask::new(w, h).unwrap();
    let p = plan(&st, w as f32, h as f32);
    let (mut build, mut paint) = (vec![], vec![]);
    let mut cache = user_interface::Cache::default();
    for i in 0..24 {
        let k = i as f32 / 23.0;
        let t = Instant::now();
        let e: Element<'_, (), iced::Theme, iced::Renderer> = view(&st, &p, w as f32, h as f32, Anim { opacity: k, dy: (1.0 - k) * 24.0, ..Anim::default() });
        let mut ui = UserInterface::build(e, Size::new(w as f32, h as f32), cache, &mut r);
        ui.draw(&mut r, &iced::Theme::Dark, &renderer::Style { text_color: Color::WHITE }, iced::mouse::Cursor::Unavailable);
        cache = ui.into_cache();
        build.push(t.elapsed().as_secs_f64() * 1000.0);
        let fallback::Renderer::Secondary(s) = &mut r else { panic!() };
        let t = Instant::now();
        s.draw(&mut px.as_mut(), &mut mask, &Viewport::with_physical_size(Size::new(w, h), 1.0), &[Rectangle::with_size(Size::new(w as f32, h as f32))], Color::BLACK);
        paint.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let mid = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        (v[v.len() / 2], v[v.len() - 1])
    };
    let (b, p) = (mid(&mut build), mid(&mut paint));
    println!("{w}x{h}: laid out in {:.1} ms (most {:.1}), painted in {:.1} ms (most {:.1})", b.0, b.1, p.0, p.1);
}

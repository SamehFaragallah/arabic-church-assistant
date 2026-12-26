//! The graphics card's memory for letters, one for all the windows: however full it is, a window shows its own letters.
//! The user's projector, 26 Dec 2026, a verse larger than any before it ("when text size goes above 140 %"): the letters'
//! bodies were right, and in the places of their dots and of the reference stood bits of the console's words. Small letters
//! had taken every row of that memory, nothing was high enough for the new ones, and iced drew the frame from the places
//! of an earlier one. Here the memory is made small, so that it is full after a few frames instead of a long service.

use aca_ui::{Align, Dir, para};
use iced::advanced::renderer::{self, Headless};
use iced::widget::{column, container};
use iced::{Color, Element, Font, Length, Pixels, Size, Theme};
use iced_runtime::user_interface::{self, UserInterface};

type El = Element<'static, (), Theme, iced::Renderer>;
const WIDE: Size<u32> = Size { width: 1920, height: 1080 };
const VERSE: &str = "\u{0641}\u{0633}\u{062A}\u{0644}\u{062F} \u{0627}\u{0628}\u{0646}\u{0627} \u{0648}\u{062A}\u{062F}\u{0639}\u{0648} \u{0627}\u{0633}\u{0645}\u{0647} \u{064A}\u{0633}\u{0648}\u{0639}";

fn engine() -> Option<iced_wgpu::Engine> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends: wgpu::Backends::PRIMARY, ..Default::default() });
    let ad = iced::futures::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
    let limits = wgpu::Limits { max_bind_groups: 2, max_non_sampler_bindings: 2048, ..wgpu::Limits::downlevel_defaults() };
    let (device, queue) = iced::futures::executor::block_on(ad.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() })).ok()?;
    Some(iced_wgpu::Engine::new(&ad, device, queue, wgpu::TextureFormat::Bgra8UnormSrgb, None, iced_wgpu::graphics::Shell::headless()))
}
fn window(e: &iced_wgpu::Engine) -> iced::Renderer {
    iced_renderer::fallback::Renderer::Primary(iced_wgpu::Renderer::new(e.clone(), Font::DEFAULT, Pixels(13.0)))
}
fn shot(r: &mut iced::Renderer, page: El) -> Vec<u8> {
    let mut ui = UserInterface::build(page, Size::new(WIDE.width as f32, WIDE.height as f32), user_interface::Cache::default(), r);
    ui.draw(r, &Theme::Dark, &renderer::Style { text_color: Color::WHITE }, iced::mouse::Cursor::Unavailable);
    r.screenshot(WIDE, 1.0, Color::BLACK)
}
/// The console: many small words, others in every frame.
fn console(n: usize) -> El {
    let line = |k: usize| -> El {
        let words = "ghi blg \u{0627}\u{0644}\u{0644}\u{0647} \u{0645}\u{0639}\u{0646}\u{0627} the quick brown fox jumps over the lazy dog, ";
        para(format!("{n} {k} {}", words.repeat(3))).size(13.0 + (n * 40 + k) as f32 * 0.013 % 7.0).width(Length::Fill).into()
    };
    column((0..40).map(line)).width(Length::Fill).into()
}
/// The projector: a verse in large letters.
fn projector(size: f32) -> El {
    container(para(VERSE).size(size).font(aca_ui::fonts::font(aca_ui::fonts::NASKH, 400)).dir(Dir::Rtl).align(Align::Center).width(Length::Fill)).padding(10).into()
}

#[test]
fn a_verse_larger_than_any_before_it_has_its_own_letters() {
    aca_ui::fonts::load().unwrap();
    let Some(e) = engine() else {
        eprintln!("no graphics card here: not tested");
        return;
    };
    let (mut desk, mut wall) = (window(&e), window(&e));
    let mut n = 0;
    let mut wrong = vec![];
    for size in [100.0, 200.0, 260.0, 300.0, 330.0] {
        for _ in 0..6 {
            n += 1;
            shot(&mut desk, console(n));
        }
        // the same picture from a memory of its own
        let own = |page: El| shot(&mut window(&engine().unwrap()), page);
        if shot(&mut wall, projector(size)) != own(projector(size)) {
            wrong.push(format!("the verse at {size}"));
        }
        if size > 280.0 && shot(&mut desk, console(n)) != own(console(n)) {
            wrong.push(format!("the console after the verse at {size}"));
        }
        n += 1;
        shot(&mut desk, console(n));
        // (the verse stands: drawn again after the console's words)
        if shot(&mut wall, projector(size)) != own(projector(size)) {
            wrong.push(format!("the verse at {size}, drawn again"));
        }
    }
    assert!(wrong.is_empty(), "letters of another window: {wrong:?}");
}

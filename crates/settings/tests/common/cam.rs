//! A window of any size and scale drawn without a screen (iced_test's simulator draws only at twice the size), and its
//! picture written as a PNG. Used for the pictures beside the old page's.
#![allow(dead_code)]
use iced::advanced::{clipboard, mouse::Cursor, renderer};
use iced::{Element, Event, Point, Size, Theme, mouse, window};
use iced_runtime::user_interface::{Cache, UserInterface};
use std::path::Path;

pub struct Cam<'a, M> {
    ui: UserInterface<'a, M, Theme, iced::Renderer>,
    renderer: iced::Renderer,
    size: Size,
    pub cursor: Cursor,
    pub messages: Vec<M>,
}

impl<'a, M> Cam<'a, M> {
    /// `backend`: "wgpu" (the graphics card), "tiny-skia" (the processor) or none (what there is).
    pub fn new(size: Size, backend: Option<&str>, view: Element<'a, M>) -> Cam<'a, M> {
        use iced::advanced::renderer::Headless;
        let font = aca_ui::fonts::font(aca_ui::fonts::PLEX, 400);
        let mut renderer = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(font, 16.into(), backend)).expect("a renderer");
        let ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
        Cam { ui, renderer, size, cursor: Cursor::Unavailable, messages: Vec::new() }
    }
    pub fn send(&mut self, events: &[Event]) {
        let _ = self.ui.update(events, self.cursor, &mut self.renderer, &mut clipboard::Null, &mut self.messages);
    }
    pub fn point(&mut self, p: Point) {
        self.cursor = Cursor::Available(p);
        self.send(&[Event::Mouse(mouse::Event::CursorMoved { position: p })]);
    }
    pub fn wheel(&mut self, at: Point, y: f32) {
        self.point(at);
        self.send(&[Event::Mouse(mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -y } })]);
    }
    /// Where the box with this id is laid out (in its column's own coordinates: not scrolled).
    pub fn find(&mut self, id: &str) -> Option<iced::Rectangle> {
        struct Find(iced::advanced::widget::Id, Option<iced::Rectangle>);
        impl iced::advanced::widget::Operation for Find {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
                operate(self);
            }
            fn container(&mut self, id: Option<&iced::advanced::widget::Id>, bounds: iced::Rectangle) {
                if id == Some(&self.0) {
                    self.1 = Some(bounds);
                }
            }
        }
        let mut f = Find(id.to_string().into(), None);
        self.ui.operate(&self.renderer, &mut f);
        f.1
    }
    /// What a task of the screen does to it (a list scrolled).
    pub fn operate(&mut self, op: &mut dyn iced::advanced::widget::Operation) {
        self.ui.operate(&self.renderer, op);
    }
    pub fn click(&mut self) {
        self.send(&[Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)), Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))]);
    }
    /// Its picture: the points in RGBA, and how many across and down.
    pub fn shot(&mut self, scale: f32) -> (Vec<u8>, u32, u32) {
        use iced::advanced::renderer::Headless;
        self.send(&[Event::Window(window::Event::RedrawRequested(std::time::Instant::now()))]);
        let theme = aca_ui::theme::theme();
        self.ui.draw(&mut self.renderer, &theme, &renderer::Style { text_color: aca_ui::theme::TEXT }, self.cursor);
        let (w, h) = ((self.size.width * scale).round() as u32, (self.size.height * scale).round() as u32);
        (self.renderer.screenshot(Size::new(w, h), scale, aca_ui::theme::BG), w, h)
    }
}

pub fn write_png(path: &Path, rgba: &[u8], w: u32, h: u32) {
    let mut enc = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.write_header().unwrap().write_image_data(rgba).unwrap();
}

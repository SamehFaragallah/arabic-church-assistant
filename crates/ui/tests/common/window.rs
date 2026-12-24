//! A window drawn by the processor, frame after frame, as its compositor does it (vendor/iced_tiny_skia,
//! `window/compositor.rs`): only what changed is drawn again. `whole` draws the same frame from nothing. The two must be
//! the same, point for point, whatever was scrolled, typed or pointed at before (23 Dec 2026: white dots over the tabs on
//! the left of Settings, bits of letters that had been drawn outside their own box).
#![allow(dead_code)]
use iced::advanced::renderer::{self, Headless};
use iced::advanced::{clipboard, mouse::Cursor};
use iced::{Color, Element, Event, Point, Rectangle, Size, Theme, mouse, window};
use iced_renderer::fallback;
use iced_runtime::user_interface::{Cache, UserInterface};
use iced_tiny_skia::Layer;
use iced_tiny_skia::graphics::{Viewport, damage};
use tiny_skia::Pixmap;

pub struct Window {
    pub renderer: iced::Renderer,
    cache: Option<Cache>,
    pub px: Pixmap,
    last: Option<Vec<Layer>>,
    pub size: Size,
    pub scale: f32,
    pub cursor: Cursor,
    pub theme: Theme,
    pub ground: Color,
    /// how much of the window the last frame drew again (1: all of it)
    pub drawn: f32,
    /// how long it took, in ms: the view laid out and its layers made, then the points drawn
    pub took: (f32, f32),
}

impl Window {
    /// `size`: in px, the window's inside at `scale`.
    pub fn new(size: Size, scale: f32, font: iced::Font, theme: Theme, ground: Color) -> Window {
        let renderer = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(font, 16.into(), Some("tiny-skia"))).expect("the processor's renderer");
        let (w, h) = ((size.width * scale).round() as u32, (size.height * scale).round() as u32);
        Window { renderer, cache: Some(Cache::default()), px: Pixmap::new(w, h).expect("a picture"), last: None, size, scale, cursor: Cursor::Unavailable, theme, ground, drawn: 0.0, took: (0.0, 0.0) }
    }
    fn viewport(&self) -> Viewport {
        Viewport::with_physical_size(Size::new(self.px.width(), self.px.height()), self.scale)
    }
    /// The view with these events happening to it, then drawn: into the window, only what changed.
    pub fn frame<M>(&mut self, view: Element<'_, M, Theme, iced::Renderer>, events: &[Event]) -> Vec<M> {
        let mut said = Vec::new();
        let start = std::time::Instant::now();
        let mut ui = UserInterface::build(view, self.size, self.cache.take().unwrap_or_default(), &mut self.renderer);
        for e in events {
            if let Event::Mouse(mouse::Event::CursorMoved { position }) = e {
                self.cursor = Cursor::Available(*position);
            }
            let _ = ui.update(std::slice::from_ref(e), self.cursor, &mut self.renderer, &mut clipboard::Null, &mut said);
        }
        let _ = ui.update(&[Event::Window(window::Event::RedrawRequested(std::time::Instant::now()))], self.cursor, &mut self.renderer, &mut clipboard::Null, &mut said);
        ui.draw(&mut self.renderer, &self.theme, &renderer::Style { text_color: Color::WHITE }, self.cursor);
        self.cache = Some(ui.into_cache());
        let viewport = self.viewport();
        let all = Rectangle::with_size(viewport.logical_size());
        let fallback::Renderer::Secondary(soft) = &mut self.renderer else { panic!("not the processor's renderer") };
        let now = soft.layers().to_vec();
        let parts = match &self.last {
            Some(last) => damage::group(damage::diff(last, &now, |l| vec![l.bounds], Layer::damage), all),
            None => vec![all],
        };
        self.drawn = parts.iter().map(|p| p.area()).sum::<f32>() / all.area();
        let mut mask = tiny_skia::Mask::new(self.px.width(), self.px.height()).expect("a mask");
        let made = start.elapsed();
        soft.draw(&mut self.px.as_mut(), &mut mask, &viewport, &parts, self.ground);
        self.took = (made.as_secs_f32() * 1000.0, (start.elapsed() - made).as_secs_f32() * 1000.0);
        self.last = Some(now);
        said
    }
    /// The last frame drawn from nothing.
    pub fn whole(&mut self) -> Pixmap {
        let mut px = Pixmap::new(self.px.width(), self.px.height()).expect("a picture");
        let mut mask = tiny_skia::Mask::new(px.width(), px.height()).expect("a mask");
        let viewport = self.viewport();
        let all = [Rectangle::with_size(viewport.logical_size())];
        let fallback::Renderer::Secondary(soft) = &mut self.renderer else { panic!("not the processor's renderer") };
        soft.draw(&mut px.as_mut(), &mut mask, &viewport, &all, self.ground);
        px
    }
    /// Where the window is not what it would be drawn from nothing: how many points, and the box round them (in px).
    pub fn left_behind(&mut self) -> Option<(usize, Rectangle)> {
        let whole = self.whole();
        differ(&self.px, &whole, self.scale)
    }
}

/// Points that differ by more than a rounding, and the box round them (in px).
pub fn differ(a: &Pixmap, b: &Pixmap, scale: f32) -> Option<(usize, Rectangle)> {
    let w = a.width() as usize;
    let (mut n, mut x0, mut y0, mut x1, mut y1) = (0, usize::MAX, usize::MAX, 0, 0);
    for (i, (p, q)) in a.pixels().iter().zip(b.pixels()).enumerate() {
        let off = p.red().abs_diff(q.red()).max(p.green().abs_diff(q.green())).max(p.blue().abs_diff(q.blue()));
        if off > 6 {
            let (x, y) = (i % w, i / w);
            (n, x0, y0, x1, y1) = (n + 1, x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
        }
    }
    let at = |v: usize| v as f32 / scale;
    (n > 0).then(|| (n, Rectangle { x: at(x0), y: at(y0), width: at(x1 - x0), height: at(y1 - y0) }))
}

pub fn moved(x: f32, y: f32) -> Event {
    Event::Mouse(mouse::Event::CursorMoved { position: Point::new(x, y) })
}
pub fn wheel(down: f32) -> Event {
    Event::Mouse(mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -down } })
}
/// The window as a PNG.
pub fn save(px: &Pixmap, path: &std::path::Path) {
    // (tiny-skia's own order is red first; the window's is blue first)
    let mut out = px.clone();
    for p in out.data_mut().chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    out.save_png(path).expect("a PNG");
}

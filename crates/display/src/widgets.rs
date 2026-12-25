//! A picture drawn into any rectangle of its box (placed and zoomed as the page did, or stretched), clipped to the box;
//! the dark background's gradient; the QR code.
use iced::advanced::image::{self as aimage, FilterMethod, Handle};
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{Tree, Widget};
use iced::{Element, Length, Rectangle, Size, Theme, mouse};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// the whole box
    Stretch,
    /// zoom 1: the whole picture, as large as the box holds; more: that much larger, with the point x, y of the
    /// picture (0 to 1 across and down) in the middle of the box, as far as the picture reaches (placePicture())
    Zoom { zoom: f32, x: f32, y: f32 },
    /// the whole box covered, the picture's middle in the box's middle (CSS background-size: cover)
    Cover,
}

/// Where a picture `iw` x `ih` goes in a box `bw` x `bh` (from the box's top left).
pub fn place(p: Place, iw: f32, ih: f32, bw: f32, bh: f32) -> Rectangle {
    match p {
        Place::Stretch => Rectangle { x: 0.0, y: 0.0, width: bw, height: bh },
        Place::Zoom { zoom, x, y } => {
            let s = (bw / iw).min(bh / ih) * zoom;
            let (w, h) = (iw * s, ih * s);
            let at = |size: f32, view: f32, c: f32| if size <= view { (view - size) / 2.0 } else { 0f32.min((view - size).max(view / 2.0 - c * size)) };
            Rectangle { x: at(w, bw, x), y: at(h, bh, y), width: w, height: h }
        }
        Place::Cover => {
            let s = (bw / iw).max(bh / ih);
            let (w, h) = (iw * s, ih * s);
            Rectangle { x: (bw - w) / 2.0, y: (bh - h) / 2.0, width: w, height: h }
        }
    }
}

/// A picture's framing changing on the screen glides there in 0.35 s (display.html: `transition: transform .35s
/// cubic-bezier(.2, .7, .2, 1)`), kept in the widget's own state; frames are asked for only while it moves.
#[derive(Debug, Default)]
struct Glide {
    from: Option<Rectangle>,
    to: Option<Rectangle>,
    size: (f32, f32),
    /// the picture it is, kept ready to be drawn
    pic: Option<aimage::Id>,
    _held: Option<aimage::Allocation>,
    start: Option<std::time::Instant>,
}
const GLIDE_S: f32 = 0.35;
impl Glide {
    fn at(&self, now: std::time::Instant) -> Option<Rectangle> {
        let (to, from, start) = (self.to?, self.from.unwrap_or(self.to?), self.start?);
        let p = (now.saturating_duration_since(start).as_secs_f32() / GLIDE_S).min(1.0);
        let k = crate::view::ease_move(p);
        let l = |a: f32, b: f32| a + (b - a) * k;
        Some(Rectangle { x: l(from.x, to.x), y: l(from.y, to.y), width: l(from.width, to.width), height: l(from.height, to.height) })
    }
    fn moving(&self, now: std::time::Instant) -> bool {
        self.start.is_some_and(|s| now.saturating_duration_since(s).as_secs_f32() < GLIDE_S) && self.from != self.to
    }
}

pub struct Picture {
    handle: Handle,
    size: (f32, f32),
    place: Place,
    filter: FilterMethod,
    width: Length,
    height: Length,
    /// the dark background: drawn by the processor it is made at the window's own size (`gradient_at`)
    ground: bool,
    /// moved by a hand: drawn where it is, without a glide there
    still: bool,
}

impl Picture {
    pub fn new(handle: Handle, iw: u32, ih: u32, place: Place) -> Self {
        Picture { handle, size: (iw.max(1) as f32, ih.max(1) as f32), place, filter: FilterMethod::Linear, width: Length::Fill, height: Length::Fill, ground: false, still: false }
    }
    pub fn still(mut self, on: bool) -> Self {
        self.still = on;
        self
    }
    /// The dark background (`gradient`).
    pub fn ground() -> Self {
        Picture { ground: true, ..Picture::new(gradient(), GROUND.0, GROUND.1, Place::Stretch) }
    }
    pub fn nearest(mut self) -> Self {
        self.filter = FilterMethod::Nearest;
        self
    }
}

impl<M, T> Widget<M, T, iced::Renderer> for Picture {
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<std::cell::RefCell<Glide>>()
    }
    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(std::cell::RefCell::new(Glide::default()))
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        l: Layout<'_>,
        _c: mouse::Cursor,
        renderer: &iced::Renderer,
        _cb: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, M>,
        _v: &Rectangle,
    ) {
        if let (iced::Event::Window(iced::window::Event::RedrawRequested(now)), Place::Zoom { .. }) = (event, self.place) {
            let mut g = tree.state.downcast_ref::<std::cell::RefCell<Glide>>().borrow_mut();
            let size = (l.bounds().width, l.bounds().height);
            let r = place(self.place, self.size.0, self.size.1, size.0, size.1);
            let same = g.pic == Some(self.handle.id());
            if g.to != Some(r) || !same {
                // (a new framing: from where it is drawn now; another picture, the box resized or a hand moving it: at once.
                // Seen here and not as it is drawn: drawn first, it stayed where it was until something else drew the window)
                g.from = if same && g.size == size && !self.still { g.at(*now).or(Some(r)) } else { Some(r) };
                (g.to, g.size, g.start) = (Some(r), size, Some(*now));
            }
            if !same {
                // (on the graphics card before it is drawn: left to itself a large picture came a moment after a black screen)
                use iced::advanced::image::Renderer as _;
                (g.pic, g._held) = (Some(self.handle.id()), renderer.load_image(&self.handle).ok());
            }
            if g.moving(*now) {
                shell.request_redraw();
            }
        }
    }
    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }
    fn layout(&mut self, _tree: &mut Tree, _r: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(self.width, self.height, Size::ZERO))
    }
    fn draw(&self, t: &Tree, renderer: &mut iced::Renderer, _th: &T, _s: &renderer::Style, layout: Layout<'_>, _c: mouse::Cursor, viewport: &Rectangle) {
        use iced::advanced::image::Renderer as _;
        let b = layout.bounds();
        let Some(clip) = b.intersection(viewport) else { return };
        let mut r = place(self.place, self.size.0, self.size.1, b.width, b.height);
        if let Place::Zoom { .. } = self.place {
            let g = t.state.downcast_ref::<std::cell::RefCell<Glide>>().borrow();
            if g.to == Some(r) {
                r = g.at(std::time::Instant::now()).unwrap_or(r);
            }
        }
        let mut img = aimage::Image::new(self.handle.clone());
        img.filter_method = self.filter;
        // (stretching the small picture over the whole screen smoothly took the processor 15 ms a frame, most of a change
        // from one verse to the next on an old laptop: 22 Dec 2026)
        if self.ground && matches!(renderer, iced_renderer::fallback::Renderer::Secondary(_)) {
            img = aimage::Image::new(gradient_at(b.width.round().clamp(1.0, 4096.0) as u32, b.height.round().clamp(1.0, 4096.0) as u32));
            img.filter_method = FilterMethod::Nearest;
        }
        renderer.draw_image(img, Rectangle { x: b.x + r.x, y: b.y + r.y, ..r }, clip);
    }
}

impl<'a, M: 'a, T: 'a> From<Picture> for Element<'a, M, T, iced::Renderer> {
    fn from(p: Picture) -> Self {
        Element::new(p)
    }
}

/// A picture file read into memory, and which it is.
struct Kept {
    path: PathBuf,
    /// (another file by the same name is another picture)
    saved: Option<std::time::SystemTime>,
    turn: u8,
    /// at most so many pixels wide and high: for the display, or for a small preview
    side: u32,
    /// none: it cannot be read
    px: Option<Pixels>,
}
type Pixels = (Handle, u32, u32);
/// The picture on the screen, and the one that goes up after it.
static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
fn kept<R>(f: impl FnOnce(&mut Vec<Kept>) -> R) -> R {
    f(&mut KEPT.lock().unwrap_or_else(|e| e.into_inner()))
}
fn saved(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}
const fn side(preview: bool) -> u32 {
    if preview { 2048 } else { 4096 }
}

/// Whether a picture is read already (or cannot be): `load_picture` answers at once.
pub fn picture_ready(path: &Path, turn: u8, preview: bool) -> bool {
    let (saved, side) = (saved(path), side(preview));
    kept(|k| k.iter().any(|k| k.path == path && k.saved == saved && k.turn == turn && k.side == side))
}

/// A picture file read into memory, upright and turned, and kept: at most 4096 px a side for the display, 2048 for a small
/// preview. (Reading a phone's photograph takes a tenth of a second and more: the program does it aside, `Shown::reader`.)
pub fn load_picture(path: &Path, turn: u8, preview: bool) -> Option<Pixels> {
    let (saved, side) = (saved(path), side(preview));
    let this = |k: &&Kept| k.path == path && k.saved == saved;
    if let Some(px) = kept(|k| k.iter().filter(this).find(|k| k.turn == turn && k.side == side).map(|k| k.px.clone())) {
        return px;
    }
    // (the one that is up, turned, or the preview's: not read from the file again)
    let from = kept(|k| k.iter().filter(this).filter(|k| k.side >= side).min_by_key(|k| k.side).and_then(|k| Some((k.px.as_ref()?.0.clone(), k.turn))));
    let rgba = match from {
        Some((Handle::Rgba { width, height, pixels, .. }, was)) => image::RgbaImage::from_raw(width, height, pixels.to_vec()).map(|px| {
            let most = px.width().max(px.height());
            let px = if most > side {
                let to = |v: u32| ((v as u64 * side as u64 / most as u64) as u32).max(1);
                image::imageops::thumbnail(&px, to(px.width()), to(px.height()))
            } else {
                px
            };
            aca_picture::turned(px, (turn + 4 - was) % 4)
        }),
        _ => aca_picture::open(path, turn, Some((side, side))),
    };
    let px = rgba.map(|px| {
        let (w, h) = px.dimensions();
        (Handle::from_rgba(w, h, px.into_raw()), w, h)
    });
    kept(|k| {
        k.retain(|k| !(k.path == path && (k.side == side || k.saved != saved)));
        k.push(Kept { path: path.to_path_buf(), saved, turn, side, px: px.clone() });
        // (two pictures: the one that is up while the next is read)
        let mut files: Vec<PathBuf> = Vec::new();
        for x in k.iter().rev() {
            if !files.contains(&x.path) {
                files.push(x.path.clone());
            }
        }
        files.truncate(2);
        k.retain(|x| files.contains(&x.path));
    });
    px
}
/// Only this picture is kept (none: nothing is): what was on the screen before it is gone from there.
pub fn keep_only(path: Option<&Path>) {
    kept(|k| k.retain(|k| Some(k.path.as_path()) == path));
}

/// The dark background: radial-gradient(ellipse at 50% 30%, #1d2230 0%, #0b0d12 70%). An ellipse sized to the
/// farthest corner has radii 1.2693 w and 0.7616 h there, so one picture stretched to any window is the same.
pub fn gradient() -> Handle {
    static G: OnceLock<Handle> = OnceLock::new();
    G.get_or_init(|| ground_picture(GROUND.0, GROUND.1)).clone()
}
const GROUND: (u32, u32) = (480, 270);

/// The same at a window's own size, for the processor (the display's and the console's two small ones are kept).
fn gradient_at(w: u32, h: u32) -> Handle {
    static KEPT: Mutex<Vec<((u32, u32), Handle)>> = Mutex::new(Vec::new());
    let Ok(mut kept) = KEPT.lock() else { return gradient() };
    if let Some((_, g)) = kept.iter().find(|k| k.0 == (w, h)) {
        return g.clone();
    }
    let g = ground_picture(w, h);
    if kept.len() >= 6 {
        kept.remove(0);
    }
    kept.push(((w, h), g.clone()));
    g
}

fn ground_picture(w: u32, h: u32) -> Handle {
    let (a, b) = ([0x1d as f32, 0x22 as f32, 0x30 as f32], [0x0b as f32, 0x0d as f32, 0x12 as f32]);
    // (an ellipse to the farthest corner, CSS's own choice: in the proportions of one to the farthest sides, 0.5 and 0.7
    // of the page, through the corner. It was drawn too wide and too low until 22 Dec 2026: a band across, not a glow)
    let (rx, ry) = (0.5 * std::f32::consts::SQRT_2, 0.7 * std::f32::consts::SQRT_2);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32 - 0.5;
            let v = (y as f32 + 0.5) / h as f32 - 0.3;
            let t = ((u / rx).powi(2) + (v / ry).powi(2)).sqrt();
            let k = (t / 0.7).min(1.0);
            for i in 0..3 {
                px.push((a[i] + (b[i] - a[i]) * k).round() as u8);
            }
            px.push(255);
        }
    }
    Handle::from_rgba(w, h, px)
}

/// The QR code of a text (byte mode, error correction M, a border of 2: as the page's qr.js), one pixel a module,
/// and its size in modules.
pub fn qr(text: &str) -> Option<(Handle, u32)> {
    use qrcode::{EcLevel, QrCode, Version, bits::Bits};
    static LAST: OnceLock<Mutex<Option<(String, Handle, u32)>>> = OnceLock::new();
    let last = LAST.get_or_init(|| Mutex::new(None));
    if let Some((t, h, n)) = last.lock().ok()?.as_ref() {
        if t == text {
            return Some((h.clone(), *n));
        }
    }
    let code = (1..=40).find_map(|v| {
        let mut bits = Bits::new(Version::Normal(v));
        bits.push_byte_data(text.as_bytes()).ok()?;
        bits.push_terminator(EcLevel::M).ok()?;
        QrCode::with_bits(bits, EcLevel::M).ok()
    })?;
    let n = code.width() as u32;
    let border = 2u32;
    let size = n + 2 * border;
    let colors = code.to_colors();
    let mut px = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let dark = x >= border && y >= border && x < n + border && y < n + border
                && colors[((y - border) * n + (x - border)) as usize] == qrcode::Color::Dark;
            px.extend_from_slice(if dark { &[0, 0, 0, 255] } else { &[255, 255, 255, 255] });
        }
    }
    let handle = Handle::from_rgba(size, size, px);
    if let Ok(mut l) = last.lock() {
        *l = Some((text.to_string(), handle.clone(), size));
    }
    Some((handle, size))
}

/// Words, and some of them again a little to the right (`layout::Block::over`).
pub struct Twice<'a, M> {
    parts: [Element<'a, M>; 2],
    right: f32,
}
impl<'a, M: 'a> Twice<'a, M> {
    pub fn new(words: impl Into<Element<'a, M>>, again: impl Into<Element<'a, M>>, right: f32) -> Self {
        Twice { parts: [words.into(), again.into()], right }
    }
}
impl<M> Widget<M, Theme, iced::Renderer> for Twice<'_, M> {
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }
    fn diff(&self, t: &mut Tree) {
        t.diff_children(&self.parts);
    }
    fn size(&self) -> Size<Length> {
        self.parts[0].as_widget().size()
    }
    fn layout(&mut self, t: &mut Tree, r: &iced::Renderer, l: &layout::Limits) -> layout::Node {
        let n: Vec<layout::Node> = self.parts.iter_mut().zip(&mut t.children).map(|(p, t)| p.as_widget_mut().layout(t, r, l)).collect();
        layout::Node::with_children(n[0].size(), n)
    }
    fn draw(&self, t: &Tree, r: &mut iced::Renderer, th: &Theme, s: &renderer::Style, l: Layout<'_>, c: mouse::Cursor, v: &Rectangle) {
        use iced::advanced::Renderer as _;
        self.parts[0].as_widget().draw(&t.children[0], r, th, s, l.child(0), c, v);
        r.with_translation(iced::Vector::new(self.right, 0.0), |r| self.parts[1].as_widget().draw(&t.children[1], r, th, s, l.child(1), c, v));
    }
}
impl<'a, M: 'a> From<Twice<'a, M>> for Element<'a, M> {
    fn from(w: Twice<'a, M>) -> Self {
        Element::new(w)
    }
}

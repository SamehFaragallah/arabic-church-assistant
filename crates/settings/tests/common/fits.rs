//! Does a screen fit its window (22 Dec 2026: "make sure this sizes well and works on all scaling options")? A view is laid
//! out as in a window of a size, with no window, and every box of it is looked at: what hangs out of the box it is in at its
//! side or under it, what lies on its neighbour, which words are cut.
#![allow(dead_code)]
use iced::advanced::widget::Tree;
use iced::advanced::{layout, renderer};
use iced::{Element, Rectangle, Size, Theme};

/// The windows to try (px inside the frame): a 1366x768 laptop at 100 and 125 %, 1080p at 125, 150, 175 and 200 %, larger
/// ones; and the smallest Settings can be.
pub const SIZES: [(f32, f32); 10] =
    [(1366.0, 700.0), (1536.0, 790.0), (1280.0, 650.0), (1097.0, 565.0), (1093.0, 555.0), (960.0, 500.0), (860.0, 480.0), (1920.0, 1010.0), (2560.0, 1370.0), (3840.0, 2080.0)];
/// Windows' own steps
pub const SCALES: [f32; 8] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0];

pub fn renderer() -> iced::Renderer {
    use renderer::Headless;
    iced::futures::executor::block_on(<iced::Renderer as Headless>::new(aca_ui::fonts::font(aca_ui::fonts::PLEX, 400), 16.into(), Some("tiny-skia"))).expect("a renderer")
}
/// Where everything of a view is in a window of this size.
pub fn laid_out<M>(r: &iced::Renderer, mut view: Element<'_, M, Theme, iced::Renderer>, size: Size) -> layout::Node {
    let mut tree = Tree::new(&view);
    view.as_widget_mut().layout(&mut tree, r, &layout::Limits::new(Size::ZERO, size))
}

#[derive(Default)]
pub struct Found {
    /// what is wrong: in words, with where it is
    pub wrong: Vec<String>,
    /// lines that were too long and end in "…": where, and how wide the room was
    pub cut: Vec<Rectangle>,
}
fn part(a: Rectangle, b: Rectangle) -> Option<Rectangle> {
    a.intersection(&b).filter(|i| i.width > 1.5 && i.height > 1.5)
}
fn holds(a: Rectangle, b: Rectangle) -> bool {
    b.x >= a.x - 1.0 && b.y >= a.y - 1.0 && b.x + b.width <= a.x + a.width + 1.0 && b.y + b.height <= a.y + a.height + 1.0
}
/// `scrolls`: a box as large as this one is a part that scrolls: what it holds may be higher. `hangs`: a small part that is
/// meant to hang over its box (a badge over a corner, the ✕).
pub fn look(n: &layout::Node, scrolls: &dyn Fn(Size) -> bool, hangs: &dyn Fn(Size) -> bool) -> Found {
    let mut out = Found::default();
    walk(n, 0.0, 0.0, scrolls, hangs, &mut out);
    out
}
fn walk(n: &layout::Node, x: f32, y: f32, scrolls: &dyn Fn(Size) -> bool, hangs: &dyn Fn(Size) -> bool, out: &mut Found) {
    let b = n.bounds();
    let me = Rectangle { x: x + b.x, y: y + b.y, ..b };
    let kids: Vec<Rectangle> = n.children().iter().map(|c| Rectangle { x: me.x + c.bounds().x, y: me.y + c.bounds().y, ..c.bounds() }).collect();
    let leaf = |i: usize| n.children()[i].children().is_empty();
    // (snap.rs: a line that is cut is its words and the "…" beside them)
    if kids.len() == 2 && leaf(0) && leaf(1) && kids[1].width < 16.0 && (kids[0].y - kids[1].y).abs() < 1.5 && (kids[0].width > me.width + 0.5 || part(kids[0], kids[1]).is_some()) {
        out.cut.push(me);
        return;
    }
    // (a paragraph's own box is rounded up from the letters, to 2 px)
    let slack = if kids.len() == 1 && leaf(0) { 2.6 } else { 1.0 };
    let say = |r: Rectangle| format!("{:.0},{:.0} {:.0}x{:.0}", r.x, r.y, r.width, r.height);
    for (i, k) in kids.iter().enumerate() {
        if !hangs(k.size()) {
            let (left, right) = (me.x - k.x, k.x + k.width - me.x - me.width);
            if left > slack || right > slack {
                out.wrong.push(format!("hangs out at the side by {:.1}: {} in {}", left.max(right), say(*k), say(me)));
            }
            let under = k.y + k.height - me.y - me.height;
            if under > slack && !scrolls(me.size()) {
                out.wrong.push(format!("hangs out below by {under:.1}: {} in {}", say(*k), say(me)));
            }
        }
        for o in &kids[i + 1..] {
            if part(*k, *o).is_some() && !holds(*k, *o) && !holds(*o, *k) && !hangs(k.size()) && !hangs(o.size()) {
                out.wrong.push(format!("lies on its neighbour: {} and {}", say(*k), say(*o)));
            }
        }
    }
    for c in n.children() {
        walk(c, me.x, me.y, scrolls, hangs, out);
    }
}

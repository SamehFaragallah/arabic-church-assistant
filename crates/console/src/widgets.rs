//! What the page's stylesheet did that iced's own widgets do not. Two kinds:
//! - ways of placing parts (`Of<P>`: one widget, and a small struct for each way, `Place`): words and boxes one after
//!   another, from the right in Arabic (`flow`), lines of parts of which some grow (`wrap`, `one_line`), two parts that
//!   share the width (`share`), as many columns as fit (`auto_grid`), a part kept at the foot (`at_foot`), a head and a foot round a list
//!   (`at_rest`), a share of the height at most (`at_most`), a width or a height at least (`at_least`, `tall_at_least`), a
//!   picture's proportions (`aspect`), boxes drawn under a part (`started_box`, `focus_box`, `under_mouse`), a sentence and
//!   the small boxes after its last word (`sentence`);
//! - parts with a manner of their own: another look under the mouse (`hover`), a menu under its button (`drop`), words cut
//!   with "…" (`clamp`), a head that stays while its list scrolls (`sticky`), heavier words (`heavy`), an icon on whole
//!   pixels (`Icon`), a dashed box (`Dashed`), a dot that beats (`Pulse`).
use crate::Message;
use aca_ui::Para;
use iced::advanced::graphics::text::{Version, font_system};
use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{self, Operation, Tree, Widget};
use iced::advanced::{Clipboard, Shell, overlay};
use iced::border::Radius;
use iced::{Border, Color, Element, Event, Length, Padding, Point, Rectangle, Renderer, Size, Theme, Vector, mouse};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

type El<'a> = Element<'a, Message>;
const NO_END: f32 = f32::INFINITY;
/// where a part goes that is left out: only the parts in sight are drawn and pressed
const OUT: Point = Point::new(-10_000.0, 0.0);

fn hash_of(x: &impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}
/// (a font that comes in later changes what fits)
fn font_version() -> Option<Version> {
    font_system().read().ok().map(|f| f.version())
}
fn quad(r: &mut Renderer, bounds: Rectangle, fill: Color, line: Color, radius: impl Into<Radius>) {
    use iced::advanced::Renderer as _;
    let border = Border { color: line, width: if line.a > 0.0 { 1.0 } else { 0.0 }, radius: radius.into() };
    if fill.a > 0.0 || line.a > 0.0 {
        r.fill_quad(Quad { bounds, border, ..Quad::default() }, fill);
    }
}

// ================================================================== placing parts
/// lays part `i` out between two sizes
type Lay<'l> = &'l mut dyn FnMut(usize, Size, Size) -> Node;

/// A way of placing `n` parts; the rest of a widget is the same for all of them (`Of`).
trait Place {
    /// where the parts go in a place this large at most (least: what it must fill)
    fn place(&self, n: usize, lay: Lay<'_>, most: Size, least: Size) -> Node;
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }
    /// what is drawn under the parts (on: what it minds is so)
    fn under(&self, _r: &mut Renderer, _b: Rectangle, _on: bool) {}
    fn minds(&self) -> Minds {
        Minds::Nothing
    }
}
/// what `Place::under` looks at: the mouse over it, a text box in it typed in
#[derive(Clone, Copy, PartialEq, Eq)]
enum Minds {
    Nothing,
    Mouse,
    Typing,
}
struct Of<'a, P> {
    parts: Vec<El<'a>>,
    how: P,
}
fn of<'a, P: Place + 'a>(parts: Vec<El<'a>>, how: P) -> El<'a> {
    Element::new(Of { parts, how })
}
fn node(size: Size, parts: Vec<Node>) -> Node {
    Node::with_children(size, parts)
}
fn typed_in(tree: &Tree) -> bool {
    use iced::advanced::text::Renderer as TextRenderer;
    type Input = iced::widget::text_input::State<<Renderer as TextRenderer>::Paragraph>;
    (tree.tag == widget::tree::Tag::of::<Input>() && tree.state.downcast_ref::<Input>().is_focused()) || tree.children.iter().any(typed_in)
}

impl<P: Place> Of<'_, P> {
    fn is_on(&self, tree: &Tree, b: Rectangle, cursor: mouse::Cursor) -> bool {
        match self.how.minds() {
            Minds::Nothing => false,
            Minds::Mouse => cursor.is_over(b),
            Minds::Typing => tree.children.iter().any(typed_in),
        }
    }
}
impl<P: Place> Widget<Message, Theme, Renderer> for Of<'_, P> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<bool>()
    }
    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(false)
    }
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }
    fn size(&self) -> Size<Length> {
        self.how.size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &Limits) -> Node {
        let (parts, trees) = (&mut self.parts, &mut tree.children);
        let n = parts.len();
        self.how.place(n, &mut |i, least, most| parts[i].as_widget_mut().layout(&mut trees[i], r, &Limits::new(least, most)), limits.max(), limits.min())
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        for ((p, t), l) in self.parts.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            p.as_widget_mut().operate(t, l, r, op);
        }
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, vp: &Rectangle) {
        for ((p, t), l) in self.parts.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            p.as_widget_mut().update(t, event, l, cursor, r, cb, shell, vp);
        }
        if self.how.minds() != Minds::Nothing {
            let now = self.is_on(tree, layout.bounds(), cursor);
            let was = tree.state.downcast_mut::<bool>();
            if *was != now {
                *was = now;
                shell.request_redraw();
            }
        }
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &Renderer) -> mouse::Interaction {
        self.parts.iter().zip(&tree.children).zip(layout.children()).map(|((p, t), l)| p.as_widget().mouse_interaction(t, l, cursor, vp, r)).max().unwrap_or_default()
    }
    /// (only the parts in sight)
    fn draw(&self, tree: &Tree, r: &mut Renderer, th: &Theme, st: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        self.how.under(r, layout.bounds(), self.is_on(tree, layout.bounds(), cursor));
        for ((p, t), l) in self.parts.iter().zip(&tree.children).zip(layout.children()) {
            if l.bounds().intersects(vp) {
                p.as_widget().draw(t, r, th, st, l, cursor, vp);
            }
        }
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, r: &Renderer, vp: &Rectangle, tr: Vector) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(&mut self.parts, tree, layout, r, vp, tr)
    }
}

/// Parts one after another as words in a sentence are: from the left, or from the right in an Arabic one, on another
/// line when there is no room, each in the middle of its line's height. gap: between two parts, two lines.
pub fn flow<'a>(parts: Vec<El<'a>>, rtl: bool, gap: [f32; 2]) -> El<'a> {
    of(parts, Flow { rtl, gap, grow: vec![], mid: false })
}
/// The same with each line in the middle (`text-align: center`)
pub fn flow_mid<'a>(parts: Vec<El<'a>>, rtl: bool, gap: [f32; 2]) -> El<'a> {
    of(parts, Flow { rtl, gap, grow: vec![], mid: true })
}
/// The same for `flex-wrap: wrap` with parts that grow: each of those has a least width, and they share what is left of
/// their line (a spacer: a part that grows from 0)
pub fn wrap<'a>(parts: Vec<(El<'a>, Option<f32>)>, gap: [f32; 2]) -> El<'a> {
    let (parts, grow) = parts.into_iter().unzip();
    of(parts, Flow { rtl: false, gap, grow, mid: false })
}
struct Flow {
    rtl: bool,
    gap: [f32; 2],
    grow: Vec<Option<f32>>,
    mid: bool,
}
impl Place for Flow {
    fn place(&self, n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
        let (w, [gx, gy]) = (most.width, self.gap);
        let grows = |i: usize| self.grow.get(i).copied().flatten();
        let mut nodes: Vec<Node> = (0..n).map(|i| grows(i).map_or_else(|| lay(i, Size::ZERO, Size::new(w, NO_END)), |b| Node::new(Size::new(b, 0.0)))).collect();
        let (mut y, mut from) = (0.0f32, 0usize);
        while from < n {
            let (mut to, mut used) = (from, 0.0f32);
            while to < n {
                let more = nodes[to].size().width + if to == from { 0.0 } else { gx };
                if to > from && used + more > w + 0.5 {
                    break;
                }
                (used, to) = (used + more, to + 1);
            }
            let more = (w - used).max(0.0) / (from..to).filter(|&i| grows(i).is_some()).count().max(1) as f32;
            for i in from..to {
                if let Some(b) = grows(i) {
                    nodes[i] = lay(i, Size::new(b + more, 0.0), Size::new(b + more, NO_END));
                }
            }
            let h = nodes[from..to].iter().map(|p| p.size().height).fold(0.0, f32::max);
            let mut x = if self.mid { (w - used).max(0.0) / 2.0 } else { 0.0 };
            for p in &mut nodes[from..to] {
                let s = p.size();
                p.move_to_mut(Point::new(if self.rtl { w - x - s.width } else { x }, y + (h - s.height) / 2.0));
                x += s.width + gx;
            }
            (y, from) = (y + h + gy, to);
        }
        node(Size::new(w, (y - gy).max(0.0)), nodes)
    }
}

/// A line of parts, one of which (`grows`) has what the others leave; in a place narrower than `whole`, the part `spare`
/// is left out (the app's name in the top bar of a narrow window, so that the search keeps its room; by the window's
/// width alone, or every button would jump when "Start listening" becomes "Listening")
pub fn one_line<'a>(parts: Vec<El<'a>>, grows: usize, whole: f32, spare: usize, gap: f32) -> El<'a> {
    struct Line {
        grows: usize,
        whole: f32,
        spare: usize,
        gap: f32,
    }
    impl Place for Line {
        fn place(&self, n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let mut nodes: Vec<Node> = (0..n).map(|i| if i == self.grows { Node::default() } else { lay(i, Size::ZERO, most) }).collect();
            let left = |out: bool| most.width - (0..n).filter(|&i| !(out && i == self.spare)).map(|i| nodes[i].size().width + self.gap).sum::<f32>() + self.gap;
            let out = most.width < self.whole;
            let w = left(out).max(0.0);
            nodes[self.grows] = lay(self.grows, Size::new(w, 0.0), Size::new(w, most.height));
            let mut x = 0.0;
            for (i, p) in nodes.iter_mut().enumerate() {
                let s = p.size();
                if out && i == self.spare {
                    p.move_to_mut(OUT);
                    continue;
                }
                p.move_to_mut(Point::new(x, (most.height - s.height) / 2.0));
                x += s.width + self.gap;
            }
            node(most, nodes)
        }
    }
    of(parts, Line { grows, whole, spare, gap })
}

/// The first of these that has room in its line, else the last one (buttons with their words, or with their icons alone).
pub fn first_that_fits<'a>(parts: Vec<El<'a>>) -> El<'a> {
    struct First;
    impl Place for First {
        fn size(&self) -> Size<Length> {
            Size::new(Length::Shrink, Length::Shrink)
        }
        fn place(&self, n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let mut nodes: Vec<Node> = (0..n).map(|i| lay(i, Size::ZERO, Size::new(NO_END, most.height))).collect();
            let one = nodes.iter().position(|p| p.size().width <= most.width + 0.5).unwrap_or(n - 1);
            let size = nodes[one].size();
            nodes.iter_mut().enumerate().filter(|(i, _)| *i != one).for_each(|(_, p)| p.move_to_mut(OUT));
            node(size, nodes)
        }
    }
    of(parts, First)
}

/// Only in a place at least `w` wide: what a small window can do without for a while.
pub fn from_width<'a>(w: f32, child: impl Into<El<'a>>) -> El<'a> {
    struct From(f32);
    impl Place for From {
        fn size(&self) -> Size<Length> {
            Size::new(Length::Shrink, Length::Shrink)
        }
        fn place(&self, _n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let one = lay(0, Size::ZERO, most);
            if most.width < self.0 { node(Size::ZERO, vec![one.move_to(OUT)]) } else { node(one.size(), vec![one]) }
        }
    }
    of(vec![child.into()], From(w))
}

/// The head of a card: its kind, what follows it (the time), and a part at the line's end (the ×). The last two have their
/// width first and the kind what is left, its words cut to that (`clamp`); each in the middle of the line's height.
pub fn head_line<'a>(kind: impl Into<El<'a>>, then: impl Into<El<'a>>, end: impl Into<El<'a>>, gap: f32) -> El<'a> {
    struct Head(f32);
    impl Place for Head {
        fn place(&self, _n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let mut at = |i: usize, w: f32| lay(i, Size::ZERO, Size::new(w.max(0.0), NO_END));
            let end = at(2, most.width);
            let then = at(1, most.width - end.size().width - self.0);
            let kind = at(0, most.width - end.size().width - then.size().width - 2.0 * self.0);
            let h = [&kind, &then, &end].iter().map(|p| p.size().height).fold(0.0, f32::max);
            let xs = [0.0, kind.size().width + self.0, most.width - end.size().width];
            let parts = [kind, then, end].into_iter().zip(xs).map(|(p, x)| {
                let y = (h - p.size().height) / 2.0;
                p.move_to(Point::new(x, y))
            });
            node(Size::new(most.width, h), parts.collect())
        }
    }
    of(vec![kind.into(), then.into(), end.into()], Head(gap))
}

/// Two parts that share the width between them when each has the least it wants, both as tall as the taller; else one
/// under the other
pub fn share<'a>(a: impl Into<El<'a>>, b: impl Into<El<'a>>, least: (f32, f32), gap: f32) -> El<'a> {
    struct Share {
        least: (f32, f32),
        gap: f32,
    }
    impl Place for Share {
        fn place(&self, _n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let (w, (la, lb)) = (most.width, self.least);
            let mut at = |i: usize, w: f32, h: f32| lay(i, Size::new(w, h), Size::new(w, NO_END));
            if w >= la + lb + self.gap {
                let more = (w - la - lb - self.gap) / 2.0;
                let (wa, wb) = (la + more, lb + more);
                let h = at(0, wa, 0.0).size().height.max(at(1, wb, 0.0).size().height);
                return node(Size::new(w, h), vec![at(0, wa, h), at(1, wb, h).move_to(Point::new(wa + self.gap, 0.0))]);
            }
            let (a, b) = (at(0, w, 0.0), at(1, w, 0.0));
            let y = a.size().height + self.gap;
            node(Size::new(w, y + b.size().height), vec![a, b.move_to(Point::new(0.0, y))])
        }
    }
    of(vec![a.into(), b.into()], Share { least, gap })
}

/// CSS grid `repeat(auto-fill, minmax(min, 1fr))`: as many equal columns as fit, each row as tall as its tallest part.
/// gap: between two columns, two rows.
pub fn auto_grid<'a>(parts: Vec<El<'a>>, min: f32, gap: [f32; 2]) -> El<'a> {
    grid(parts, move |w| ((w + gap[0]) / (min + gap[0])).floor() as usize, gap)
}
/// The same with so many columns
pub fn grid_of<'a>(parts: Vec<El<'a>>, cols: usize, gap: [f32; 2]) -> El<'a> {
    grid(parts, move |_| cols, gap)
}
fn grid<'a>(parts: Vec<El<'a>>, cols: impl Fn(f32) -> usize + 'static, gap: [f32; 2]) -> El<'a> {
    struct Grid<F> {
        cols: F,
        gap: [f32; 2],
    }
    impl<F: Fn(f32) -> usize> Place for Grid<F> {
        fn place(&self, n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let (w, [gx, gy]) = (most.width, self.gap);
            let cols = (self.cols)(w).max(1);
            let cw = ((w - gx * (cols as f32 - 1.0)) / cols as f32).max(1.0);
            let (mut y, mut nodes) = (0.0f32, Vec::with_capacity(n));
            for from in (0..n).step_by(cols) {
                let to = (from + cols).min(n);
                let mut row: Vec<Node> = (from..to).map(|i| lay(i, Size::new(cw, 0.0), Size::new(cw, NO_END))).collect();
                let h = row.iter().map(|p| p.size().height).fold(0.0, f32::max);
                // (each as tall as its row: align-items: stretch)
                for (k, p) in row.iter_mut().enumerate() {
                    if p.size().height < h - 0.5 {
                        *p = lay(from + k, Size::new(cw, h), Size::new(cw, h));
                    }
                    p.move_to_mut(Point::new((cw + gx) * k as f32, y));
                }
                nodes.append(&mut row);
                y += h + gy;
            }
            node(Size::new(w, (y - gy).max(0.0)), nodes)
        }
    }
    of(parts, Grid { cols, gap })
}

/// One part under another, the second at the foot of the place when there is room to spare (`margin-top: auto`)
pub fn at_foot<'a>(min_h: f32, top: impl Into<El<'a>>, foot: impl Into<El<'a>>) -> El<'a> {
    struct Foot(f32);
    impl Place for Foot {
        fn place(&self, _n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let w = most.width;
            let (top, foot) = (lay(0, Size::ZERO, Size::new(w, NO_END)), lay(1, Size::ZERO, Size::new(w, NO_END)));
            let y = top.size().height.max((self.0 - foot.size().height).floor());
            node(Size::new(w, y + foot.size().height), vec![top, foot.move_to(Point::new(0.0, y))])
        }
    }
    of(vec![top.into(), foot.into()], Foot(min_h))
}

/// The rail: its tabs under one another, `tab` large each or lower when the window is (a low one with banners up), and a
/// part at the foot, left out when there is no room for it
pub fn rail<'a>(tabs: Vec<El<'a>>, foot: impl Into<El<'a>>, tab: [f32; 2], gap: f32) -> El<'a> {
    struct Rail {
        tab: [f32; 2],
        gap: f32,
    }
    impl Place for Rail {
        fn size(&self) -> Size<Length> {
            Size::new(Length::Fill, Length::Fill)
        }
        fn place(&self, n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let (tabs, [w, h], gap) = (n - 1, self.tab, self.gap);
            let h = h.min((most.height - gap * (tabs as f32 - 1.0)) / tabs as f32).max(1.0);
            let mut nodes: Vec<Node> = (0..tabs).map(|i| lay(i, Size::new(w, h), Size::new(w, h)).move_to(Point::new((most.width - w) / 2.0, (h + gap) * i as f32))).collect();
            let foot = lay(tabs, Size::ZERO, Size::new(most.width, NO_END));
            let (used, y) = ((h + gap) * tabs as f32, most.height - foot.size().height);
            let at = if y >= used { Point::new((most.width - foot.size().width) / 2.0, y) } else { OUT };
            nodes.push(foot.move_to(at));
            node(most, nodes)
        }
    }
    of(tabs.into_iter().chain([foot.into()]).collect(), Rail { tab, gap })
}

/// Parts over one another at the foot of their place, the last lowest; the first ones are left out when there is no room
pub fn stack_up<'a>(parts: Vec<El<'a>>, gap: f32) -> El<'a> {
    struct Up(f32);
    impl Place for Up {
        fn size(&self) -> Size<Length> {
            Size::new(Length::Fill, Length::Fill)
        }
        fn place(&self, n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let mut nodes: Vec<Node> = (0..n).map(|i| lay(i, Size::ZERO, Size::new(most.width, NO_END))).collect();
            let (mut y, mut full) = (most.height, false);
            for p in nodes.iter_mut().rev() {
                y -= p.size().height;
                full = full || y < 0.0;
                p.move_to_mut(if full { OUT } else { Point::new(0.0, y) });
                y -= self.0;
            }
            node(most, nodes)
        }
    }
    of(parts, Up(gap))
}

/// A head, a list and a foot, no taller together than their place: the list has what the other two leave, and no more
/// than it needs (`max-height` on a column whose middle scrolls)
pub fn at_rest<'a>(head: impl Into<El<'a>>, list: impl Into<El<'a>>, foot: impl Into<El<'a>>) -> El<'a> {
    struct Rest;
    impl Place for Rest {
        fn place(&self, _n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let mut at = |i: usize, h: f32| lay(i, Size::ZERO, Size::new(most.width, h));
            let (head, foot) = (at(0, most.height), at(2, most.height));
            let list = at(1, (most.height - head.size().height - foot.size().height).max(0.0));
            let (y1, y2) = (head.size().height, head.size().height + list.size().height);
            let h = y2 + foot.size().height;
            node(Size::new(most.width, h), vec![head, list.move_to(Point::new(0.0, y1)), foot.move_to(Point::new(0.0, y2))])
        }
    }
    of(vec![head.into(), list.into(), foot.into()], Rest)
}

/// A part no taller than this share of the height its place has left (`max-height: 45%`)
pub fn at_most<'a>(share: f32, child: impl Into<El<'a>>) -> El<'a> {
    struct Most(f32);
    impl Place for Most {
        fn place(&self, _n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let p = lay(0, Size::ZERO, Size::new(most.width, if most.height.is_finite() { most.height * self.0 } else { most.height }));
            node(p.size(), vec![p])
        }
    }
    of(vec![child.into()], Most(share))
}

/// A part at least this wide, what is in it in the middle (`min-width`)
pub fn at_least<'a>(w: f32, child: impl Into<El<'a>>) -> El<'a> {
    struct Least(f32);
    impl Place for Least {
        fn size(&self) -> Size<Length> {
            Size::new(Length::Shrink, Length::Shrink)
        }
        fn place(&self, _n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let p = lay(0, Size::ZERO, most);
            let s = p.size();
            let w = s.width.max(self.0);
            node(Size::new(w, s.height), vec![p.move_to(Point::new((w - s.width) / 2.0, 0.0))])
        }
    }
    of(vec![child.into()], Least(w))
}
/// A part at least this tall, what is in it in the middle (`min-height`)
pub fn tall_at_least<'a>(h: f32, child: impl Into<El<'a>>) -> El<'a> {
    struct Tall(f32);
    impl Place for Tall {
        fn place(&self, _n: usize, lay: Lay<'_>, most: Size, least: Size) -> Node {
            let p = lay(0, Size::ZERO, most);
            let h = p.size().height.max(self.0).max(least.height);
            let y = (h - p.size().height) / 2.0;
            node(Size::new(most.width, h), vec![p.move_to(Point::new(0.0, y))])
        }
    }
    of(vec![child.into()], Tall(h))
}

fn line_of(p: &Para) -> f32 {
    p.get_size() * p.get_line_height()
}
/// a paragraph's size with its height not rounded up
fn true_height(s: Size, line: f32) -> Size {
    Size::new(s.width, (s.height / line + 0.01).floor().max(1.0) * line)
}
/// A paragraph as tall as its lines are: aca_ui's own is rounded up to a whole pixel, and a list of many small lines grew
/// by several
pub fn snug<'a>(p: Para) -> El<'a> {
    struct Snug {
        line: f32,
        size: Size<Length>,
    }
    impl Place for Snug {
        fn size(&self) -> Size<Length> {
            self.size
        }
        fn place(&self, _n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let p = lay(0, Size::ZERO, most);
            node(true_height(p.size(), self.line), vec![p])
        }
    }
    let how = Snug { line: line_of(&p), size: Widget::<Message, Theme, Renderer>::size(&p) };
    of(vec![p.into()], how)
}

/// A part as wide as its place and as tall as `ratio` makes it (`aspect-ratio: 16 / 9`)
pub fn aspect<'a>(ratio: f32, child: impl Into<El<'a>>) -> El<'a> {
    struct Ratio(f32);
    impl Place for Ratio {
        fn place(&self, _n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let s = Size::new(most.width, most.width / self.0);
            node(s, vec![lay(0, Size::ZERO, s)])
        }
    }
    of(vec![child.into()], Ratio(ratio))
}

/// A box with a coloured start, 4 px (`border-left`), and a line round the rest, 1 px, its corners round
pub fn started_box<'a>(child: impl Into<El<'a>>, pad: Padding, colors: (Color, Color, Color), radius: f32) -> El<'a> {
    struct Started {
        pad: Padding,
        /// its fill, its line, its start
        colors: (Color, Color, Color),
        radius: f32,
    }
    impl Place for Started {
        fn place(&self, _n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let p = self.pad;
            let (x, y) = (p.left + 4.0, p.top + 1.0);
            let n = lay(0, Size::ZERO, Size::new((most.width - x - p.right - 1.0).max(0.0), NO_END));
            node(Size::new(most.width, n.size().height + y + p.bottom + 1.0), vec![n.move_to(Point::new(x, y))])
        }
        fn under(&self, r: &mut Renderer, b: Rectangle, _on: bool) {
            let ((fill, line, edge), q, no) = (self.colors, self.radius, Color::TRANSPARENT);
            let side = |l: f32, r: f32| Radius { top_left: l, bottom_left: l, top_right: r, bottom_right: r };
            quad(r, Rectangle { width: b.width.min(4.0 + 2.0 * q), ..b }, edge, no, side(q, 0.0));
            quad(r, Rectangle { x: b.x + 4.0, width: b.width - 4.0, ..b }, line, no, side(0.0, q));
            quad(r, Rectangle { x: b.x + 4.0, y: b.y + 1.0, width: b.width - 5.0, height: b.height - 2.0 }, fill, no, side(1.5, q - 1.0));
        }
    }
    of(vec![child.into()], Started { pad, colors, radius })
}

/// A button the Enter key presses: a gold ring round it (`:focus-visible`: 2 px, 1 px off it), which takes no room
pub fn ringed<'a>(child: impl Into<El<'a>>, ring: Color) -> El<'a> {
    struct Ring(Color);
    impl Place for Ring {
        fn size(&self) -> Size<Length> {
            Size::new(Length::Shrink, Length::Shrink)
        }
        fn place(&self, _n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let p = lay(0, Size::ZERO, most);
            node(p.size(), vec![p])
        }
        fn under(&self, r: &mut Renderer, b: Rectangle, _on: bool) {
            use iced::advanced::Renderer as _;
            let border = Border { color: self.0, width: 2.0, radius: 7.0.into() };
            r.fill_quad(Quad { bounds: b.expand(3.0), border, ..Quad::default() }, Color::TRANSPARENT);
        }
    }
    of(vec![child.into()], Ring(ring))
}

/// one part as it is, over something drawn
struct Under {
    fill: Color,
    line: Color,
    typing: Color,
    radius: f32,
    minds: Minds,
    size: Size<Length>,
}
impl Place for Under {
    fn size(&self) -> Size<Length> {
        self.size
    }
    fn place(&self, _n: usize, lay: Lay<'_>, most: Size, least: Size) -> Node {
        let p = lay(0, least, most);
        node(p.size(), vec![p])
    }
    fn under(&self, r: &mut Renderer, b: Rectangle, on: bool) {
        match self.minds {
            Minds::Typing => quad(r, b, self.fill, if on { self.typing } else { self.line }, self.radius),
            _ if on => quad(r, b, self.fill, Color::TRANSPARENT, self.radius),
            _ => {}
        }
    }
    fn minds(&self) -> Minds {
        self.minds
    }
}
/// a part with a fill under it while the mouse is on it (`:hover`)
pub fn under_mouse<'a>(child: impl Into<El<'a>>, fill: Color, radius: f32) -> El<'a> {
    let child = child.into();
    let size = child.as_widget().size();
    of(vec![child], Under { fill, line: Color::TRANSPARENT, typing: Color::TRANSPARENT, radius, minds: Minds::Mouse, size })
}
/// a part in a box: its fill, its line, and its line while one types in it (`:focus-within`)
pub fn focus_box<'a>(child: impl Into<El<'a>>, fill: Color, line: Color, typing: Color, radius: f32) -> El<'a> {
    let child = child.into();
    let size = child.as_widget().size();
    of(vec![child], Under { fill, line, typing, radius, minds: Minds::Typing, size })
}

thread_local! {
    /// where each sentence's last line ends, and which line it is: (left, right, how many lines), by its words and width
    static LAST_LINE: RefCell<HashMap<u64, (f32, f32, usize)>> = RefCell::new(HashMap::new());
}
/// A sentence and the small boxes after its last word (.transcript .hit: inline-block, 6 px from what is before and
/// after it, on the next line when it does not fit). top: how far down its line a box starts.
pub fn sentence<'a>(said: &str, make: impl Fn(String) -> Para, rtl: bool, top: f32, chips: Vec<El<'a>>, with: impl FnOnce(Para) -> El<'a>) -> El<'a> {
    struct Said {
        key: u64,
        para: Para,
        rtl: bool,
        top: f32,
    }
    const GAP: f32 = 6.0;
    impl Place for Said {
        fn place(&self, n: usize, lay: Lay<'_>, most: Size, _least: Size) -> Node {
            let w = most.width;
            let mut nodes = vec![lay(0, Size::ZERO, Size::new(w, NO_END))];
            let mut h = nodes[0].size().height;
            if n > 1 {
                let line_h = self.para.get_size() * self.para.get_line_height();
                let (x0, x1, count) = LAST_LINE.with(|c| {
                    let mut c = c.borrow_mut();
                    if c.len() > 2000 {
                        c.clear();
                    }
                    *c.entry(hash_of(&(self.key, w.to_bits()))).or_insert_with(|| {
                        let l = self.para.lines(Some(w));
                        l.last().map_or((w, 0.0, 1), |x| (x.1, x.2, l.len()))
                    })
                });
                let (mut line, mut x) = (count - 1, if self.rtl { x0 } else { x1 });
                for i in 1..n {
                    let p = lay(i, Size::ZERO, Size::new((w - 2.0 * GAP).max(20.0), NO_END));
                    let cw = p.size().width;
                    let fits = if self.rtl { x - cw - 2.0 * GAP >= -0.5 } else { x + cw + 2.0 * GAP <= w + 0.5 };
                    if !fits {
                        (line, x) = (line + 1, if self.rtl { w } else { 0.0 });
                    }
                    let left = if self.rtl { x - GAP - cw } else { x + GAP };
                    x = if self.rtl { left - GAP } else { left + cw + GAP };
                    h = h.max((line + 1) as f32 * line_h);
                    nodes.push(p.move_to(Point::new(left, line as f32 * line_h + self.top)));
                }
            }
            node(Size::new(w, h), nodes)
        }
    }
    let para = make(said.to_string());
    let how = Said { key: hash_of(&(said, format!("{:?}", font_version()))), para: para.clone(), rtl, top };
    of(std::iter::once(with(para)).chain(chips).collect(), how)
}

thread_local! {
    /// where the mouse is over the part `beside_mouse` is around, from its top left
    static MOUSE_AT: std::cell::Cell<Point> = const { std::cell::Cell::new(Point::ORIGIN) };
}
pub fn mouse_at() -> Point {
    MOUSE_AT.with(|c| c.get())
}
/// A part, and a small box over it beside a place in it: under it, or over it where there is no room (what to do with words
/// chosen in the transcript). What is under the box hears nothing of the mouse on it. Where the mouse is over the part is kept
/// (`mouse_at`), without a word to the program each time it moves.
pub fn beside_mouse<'a>(part: impl Into<El<'a>>, small: Option<El<'a>>, at: Point) -> El<'a> {
    let open = small.is_some();
    Element::new(Beside { parts: [part.into(), small.unwrap_or_else(|| iced::widget::Space::new().into())], open, at })
}
struct Beside<'a> {
    parts: [El<'a>; 2],
    open: bool,
    at: Point,
}
impl Beside<'_> {
    fn over(&self, layout: Layout<'_>, cursor: mouse::Cursor) -> bool {
        self.open && cursor.is_over(layout.child(1).bounds())
    }
}
impl Widget<Message, Theme, Renderer> for Beside<'_> {
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }
    fn size(&self) -> Size<Length> {
        self.parts[0].as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &Limits) -> Node {
        let a = self.parts[0].as_widget_mut().layout(&mut tree.children[0], r, limits);
        let s = a.size();
        let b = self.parts[1].as_widget_mut().layout(&mut tree.children[1], r, &Limits::new(Size::ZERO, s));
        let (w, h) = (b.size().width, b.size().height);
        let x = (self.at.x - w / 2.0).min(s.width - w - 8.0).max(8.0);
        let y = if self.at.y + 22.0 + h <= s.height - 8.0 { self.at.y + 22.0 } else { (self.at.y - 22.0 - h).max(8.0) };
        node(s, vec![a, b.move_to(Point::new(x, y))])
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        self.parts[0].as_widget_mut().operate(&mut tree.children[0], layout.child(0), r, op);
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, vp: &Rectangle) {
        if let Some(p) = cursor.position_in(layout.bounds()) {
            MOUSE_AT.with(|c| c.set(p));
        }
        let over = self.over(layout, cursor);
        if self.open {
            self.parts[1].as_widget_mut().update(&mut tree.children[1], event, layout.child(1), cursor, r, cb, shell, vp);
        }
        // (a turn of the wheel on the box still turns the list)
        if !over || matches!(event, Event::Mouse(mouse::Event::WheelScrolled { .. })) {
            self.parts[0].as_widget_mut().update(&mut tree.children[0], event, layout.child(0), cursor, r, cb, shell, vp);
        }
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &Renderer) -> mouse::Interaction {
        let i = usize::from(self.over(layout, cursor));
        self.parts[i].as_widget().mouse_interaction(&tree.children[i], layout.child(i), cursor, vp, r)
    }
    fn draw(&self, tree: &Tree, r: &mut Renderer, th: &Theme, st: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        use iced::advanced::Renderer as _;
        let under = if self.over(layout, cursor) { mouse::Cursor::Unavailable } else { cursor };
        self.parts[0].as_widget().draw(&tree.children[0], r, th, st, layout.child(0), under, vp);
        if self.open {
            r.with_layer(*vp, |r| self.parts[1].as_widget().draw(&tree.children[1], r, th, st, layout.child(1), cursor, vp));
        }
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, r: &Renderer, vp: &Rectangle, tr: Vector) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(&mut self.parts, tree, layout, r, vp, tr)
    }
}

/// A list scrolled to the part with this id in it (scrollIntoView): to the middle of what is seen, or to its top
pub fn show_item(scroll: &'static str, item: &'static str, middle: bool) -> iced::Task<Message> {
    use widget::Id;
    use widget::operation::{Outcome, Scrollable, scrollable};
    struct Find {
        scroll: Id,
        item: Id,
        middle: bool,
        view: Option<Rectangle>,
        at: Option<Rectangle>,
    }
    impl Operation<Message> for Find {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Message>)) {
            operate(self);
        }
        fn scrollable(&mut self, id: Option<&Id>, bounds: Rectangle, _c: Rectangle, _t: Vector, _s: &mut dyn Scrollable) {
            if id == Some(&self.scroll) {
                self.view = Some(bounds);
            }
        }
        fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
            if id == Some(&self.item) {
                self.at = Some(bounds);
            }
        }
        fn finish(&self) -> Outcome<Message> {
            let (Some(v), Some(at)) = (self.view, self.at) else { return Outcome::None };
            let y = if self.middle { at.y - v.y + at.height / 2.0 - v.height / 2.0 } else { at.y - v.y - 12.0 };
            Outcome::Chain(Box::new(scrollable::scroll_to(self.scroll.clone(), scrollable::AbsoluteOffset { x: None, y: Some(y.max(0.0)) })))
        }
    }
    iced::advanced::widget::operate(Find { scroll: Id::new(scroll), item: Id::new(item), middle, view: None, at: None })
}

// ================================================================== parts with a manner of their own
/// Two looks of the same part: as it is, and as it is with the mouse over it (`:hover` with another colour for the words)
struct Hover<'a> {
    parts: [El<'a>; 2],
}
pub fn hover<'a>(off: impl Into<El<'a>>, on: impl Into<El<'a>>) -> El<'a> {
    Element::new(Hover { parts: [off.into(), on.into()] })
}
impl Widget<Message, Theme, Renderer> for Hover<'_> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<usize>()
    }
    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(0usize)
    }
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }
    fn size(&self) -> Size<Length> {
        self.parts[0].as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &Limits) -> Node {
        let nodes: Vec<Node> = self.parts.iter_mut().zip(&mut tree.children).map(|(p, t)| p.as_widget_mut().layout(t, r, limits)).collect();
        node(nodes[0].size(), nodes)
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        self.parts[0].as_widget_mut().operate(&mut tree.children[0], layout.child(0), r, op);
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, vp: &Rectangle) {
        let i = usize::from(cursor.is_over(layout.bounds()));
        let was = tree.state.downcast_mut::<usize>();
        if *was != i {
            *was = i;
            shell.request_redraw();
        }
        // (a button let go outside: the one that was pressed hears of it too)
        if i == 0 && matches!(event, Event::Mouse(mouse::Event::ButtonReleased(_))) {
            self.parts[1].as_widget_mut().update(&mut tree.children[1], event, layout.child(1), cursor, r, cb, shell, vp);
        }
        self.parts[i].as_widget_mut().update(&mut tree.children[i], event, layout.child(i), cursor, r, cb, shell, vp);
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &Renderer) -> mouse::Interaction {
        let i = usize::from(cursor.is_over(layout.bounds()));
        self.parts[i].as_widget().mouse_interaction(&tree.children[i], layout.child(i), cursor, vp, r)
    }
    fn draw(&self, tree: &Tree, r: &mut Renderer, th: &Theme, st: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        let i = usize::from(cursor.is_over(layout.bounds()));
        self.parts[i].as_widget().draw(&tree.children[i], r, th, st, layout.child(i), cursor, vp);
    }
}

/// A menu under the button that opens it (.menu: 6 px under it, from its left edge or to its right one), over
/// everything else. A click anywhere else closes it, and does what it would have done with the menu closed.
struct Drop<'a> {
    parts: [El<'a>; 2],
    open: bool,
    end: bool,
    close: Message,
}
pub fn drop<'a>(button: impl Into<El<'a>>, menu: Option<El<'a>>, end: bool, close: Message) -> El<'a> {
    let open = menu.is_some();
    Element::new(Drop { parts: [button.into(), menu.unwrap_or_else(|| iced::widget::Space::new().into())], open, end, close })
}
impl Widget<Message, Theme, Renderer> for Drop<'_> {
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }
    fn size(&self) -> Size<Length> {
        self.parts[0].as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &Limits) -> Node {
        let b = self.parts[0].as_widget_mut().layout(&mut tree.children[0], r, limits);
        node(b.size(), vec![b])
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        self.parts[0].as_widget_mut().operate(&mut tree.children[0], layout.child(0), r, op);
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, vp: &Rectangle) {
        self.parts[0].as_widget_mut().update(&mut tree.children[0], event, layout.child(0), cursor, r, cb, shell, vp);
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &Renderer) -> mouse::Interaction {
        self.parts[0].as_widget().mouse_interaction(&tree.children[0], layout.child(0), cursor, vp, r)
    }
    fn draw(&self, tree: &Tree, r: &mut Renderer, th: &Theme, st: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        self.parts[0].as_widget().draw(&tree.children[0], r, th, st, layout.child(0), cursor, vp);
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, r: &Renderer, vp: &Rectangle, tr: Vector) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let [button, menu] = &mut self.parts;
        let (first, rest) = tree.children.split_at_mut(1);
        if !self.open {
            return button.as_widget_mut().overlay(&mut first[0], layout.child(0), r, vp, tr);
        }
        // (its place, for what Windows draws over the window: under its button, as wide as the widest menu, down to the foot)
        let at = layout.bounds() + tr;
        crate::cover::note(Rectangle { x: if self.end { at.x + at.width - 400.0 } else { at.x - 10.0 }, y: at.y + at.height, width: 410.0, height: 10_000.0 });
        Some(overlay::Element::new(Box::new(DropOver { menu, tree: &mut rest[0], at: layout.bounds() + tr, end: self.end, close: self.close.clone(), viewport: *vp })))
    }
}
struct DropOver<'a, 'b> {
    menu: &'b mut El<'a>,
    tree: &'b mut Tree,
    /// the button
    at: Rectangle,
    end: bool,
    close: Message,
    viewport: Rectangle,
}
impl overlay::Overlay<Message, Theme, Renderer> for DropOver<'_, '_> {
    /// (the whole window, with the menu in it: its shadow is drawn around it)
    fn layout(&mut self, r: &Renderer, bounds: Size) -> Node {
        let top = self.at.y + self.at.height + 6.0;
        let most = Size::new((bounds.width - 16.0).max(0.0), (bounds.height - top - 8.0).max(80.0));
        let m = self.menu.as_widget_mut().layout(self.tree, r, &Limits::new(Size::ZERO, most));
        let w = m.size().width;
        let x = if self.end { self.at.x + self.at.width - w } else { self.at.x };
        node(bounds, vec![m.move_to(Point::new(x.min(bounds.width - w - 8.0).max(8.0), top))])
    }
    fn update(&mut self, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, Message>) {
        let m = layout.child(0);
        self.menu.as_widget_mut().update(self.tree, event, m, cursor, r, cb, shell, &layout.bounds());
        if let Event::Mouse(mouse::Event::ButtonPressed(_)) = event {
            // (its own button closes it by itself; a list chosen from takes the click first)
            if !shell.is_event_captured() && cursor.position().is_some_and(|p| !m.bounds().contains(p) && !self.at.contains(p)) {
                shell.publish(self.close.clone());
            }
        }
    }
    fn draw(&self, r: &mut Renderer, th: &Theme, st: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor) {
        self.menu.as_widget().draw(self.tree, r, th, st, layout.child(0), cursor, &layout.bounds());
    }
    fn operate(&mut self, layout: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        self.menu.as_widget_mut().operate(self.tree, layout.child(0), r, op);
    }
    fn mouse_interaction(&self, layout: Layout<'_>, cursor: mouse::Cursor, r: &Renderer) -> mouse::Interaction {
        let m = layout.child(0);
        if !cursor.is_over(m.bounds()) {
            return mouse::Interaction::None;
        }
        self.menu.as_widget().mouse_interaction(self.tree, m, cursor, &layout.bounds(), r).max(mouse::Interaction::Idle)
    }
    fn overlay<'c>(&'c mut self, layout: Layout<'c>, r: &Renderer) -> Option<overlay::Element<'c, Message, Theme, Renderer>> {
        self.menu.as_widget_mut().overlay(self.tree, layout.child(0), r, &self.viewport, Vector::ZERO)
    }
}

fn para_layout(p: &mut Para, tree: &mut Tree, r: &Renderer, limits: &Limits) -> Node {
    Widget::<Message, Theme, Renderer>::layout(p, tree, r, limits)
}

/// Words that have only so many lines (one: `text-overflow: ellipsis`; more: `-webkit-line-clamp`): what does not fit
/// is cut with "…" where it stops fitting. `make` gives the paragraph for the words left.
struct Clamp<'a> {
    text: String,
    lines: usize,
    make: Box<dyn Fn(String) -> Para + 'a>,
    shown: Para,
}
pub fn clamp<'a>(text: impl Into<String>, lines: usize, make: impl Fn(String) -> Para + 'a) -> El<'a> {
    let text = text.into();
    let shown = make(text.clone());
    Element::new(Clamp { text, lines, make: Box::new(make), shown })
}
/// what was cut, for these words in this width
#[derive(Default)]
struct Cut {
    key: u64,
    fonts: Option<Version>,
    text: Option<String>,
}
impl Clamp<'_> {
    fn para(&self, t: String) -> Para {
        if self.lines == 1 { (self.make)(t).no_wrap() } else { (self.make)(t) }
    }
    fn fits(&self, t: String, w: f32) -> bool {
        let m = self.para(t).measure(if self.lines == 1 { None } else { Some(w) });
        if self.lines == 1 { m.ink_w <= w + 0.5 } else { m.lines <= self.lines }
    }
    fn cut(&self, w: f32) -> Option<String> {
        if self.fits(self.text.clone(), w) {
            return None;
        }
        let ends: Vec<usize> = self.text.char_indices().map(|(i, _)| i).collect();
        let at = |n: usize| format!("{}…", self.text[..ends.get(n).copied().unwrap_or(0)].trim_end());
        let (mut lo, mut hi) = (0usize, ends.len().saturating_sub(1));
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if self.fits(at(mid), w) { lo = mid } else { hi = mid - 1 }
        }
        Some(at(lo))
    }
}
impl Widget<Message, Theme, Renderer> for Clamp<'_> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<Cut>()
    }
    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(Cut::default())
    }
    fn children(&self) -> Vec<Tree> {
        let p = &self.shown;
        vec![Tree { tag: Widget::<Message, Theme, Renderer>::tag(p), state: Widget::<Message, Theme, Renderer>::state(p), children: vec![] }]
    }
    fn diff(&self, tree: &mut Tree) {
        if tree.children.is_empty() {
            tree.children = self.children();
        }
    }
    fn size(&self) -> Size<Length> {
        Widget::<Message, Theme, Renderer>::size(&self.shown)
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &Limits) -> Node {
        let w = limits.max().width;
        if w.is_finite() {
            let (key, fonts) = (hash_of(&(&self.text, w.to_bits(), self.shown.get_size().to_bits())), font_version());
            let st = tree.state.downcast_mut::<Cut>();
            if st.key != key || st.fonts != fonts {
                *st = Cut { key, fonts, text: self.cut(w) };
            }
            let t = st.text.clone().unwrap_or_else(|| self.text.clone());
            self.shown = self.para(t);
        }
        let n = para_layout(&mut self.shown, &mut tree.children[0], r, limits);
        Node::new(true_height(n.size(), line_of(&self.shown)))
    }
    fn draw(&self, tree: &Tree, r: &mut Renderer, th: &Theme, st: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        Widget::<Message, Theme, Renderer>::draw(&self.shown, &tree.children[0], r, th, st, layout, cursor, vp);
    }
}

/// Words a little heavier than their font's heaviest, as a browser draws a weight the font has not got (700 of IBM
/// Plex Sans, which comes in 400, 500 and 600): drawn twice, a part of a pixel apart
struct Heavy(Para);
pub fn heavy<'a>(para: Para) -> El<'a> {
    Element::new(Heavy(para))
}
impl Widget<Message, Theme, Renderer> for Heavy {
    fn tag(&self) -> widget::tree::Tag {
        Widget::<Message, Theme, Renderer>::tag(&self.0)
    }
    fn state(&self) -> widget::tree::State {
        Widget::<Message, Theme, Renderer>::state(&self.0)
    }
    fn size(&self) -> Size<Length> {
        Widget::<Message, Theme, Renderer>::size(&self.0)
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &Limits) -> Node {
        para_layout(&mut self.0, tree, r, limits)
    }
    fn draw(&self, tree: &Tree, r: &mut Renderer, th: &Theme, st: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        use iced::advanced::Renderer as _;
        let once = |r: &mut Renderer| Widget::<Message, Theme, Renderer>::draw(&self.0, tree, r, th, st, layout, cursor, vp);
        once(r);
        r.with_translation(Vector::new(self.0.get_size() / 34.0, 0.0), once);
    }
}

/// A list whose head stays at its top while the rest scrolls under it (`position: sticky`); the head takes no clicks
struct Sticky<'a> {
    parts: [El<'a>; 2],
}
pub fn sticky<'a>(head: impl Into<El<'a>>, rest: impl Into<El<'a>>) -> El<'a> {
    Element::new(Sticky { parts: [head.into(), rest.into()] })
}
impl Sticky<'_> {
    /// (what lies under the head is not pressed through it)
    fn seen(layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) -> mouse::Cursor {
        let under = cursor.position().is_some_and(|p| p.y < vp.y + layout.child(0).bounds().height);
        if under { mouse::Cursor::Unavailable } else { cursor }
    }
}
impl Widget<Message, Theme, Renderer> for Sticky<'_> {
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &Limits) -> Node {
        let w = limits.max().width;
        let l = Limits::new(Size::ZERO, Size::new(w, NO_END));
        let mut n: Vec<Node> = self.parts.iter_mut().zip(&mut tree.children).map(|(p, t)| p.as_widget_mut().layout(t, r, &l)).collect();
        let y = n[0].size().height;
        n[1].move_to_mut(Point::new(0.0, y));
        node(Size::new(w, y + n[1].size().height), n)
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        self.parts[1].as_widget_mut().operate(&mut tree.children[1], layout.child(1), r, op);
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, vp: &Rectangle) {
        self.parts[1].as_widget_mut().update(&mut tree.children[1], event, layout.child(1), Self::seen(layout, cursor, vp), r, cb, shell, vp);
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &Renderer) -> mouse::Interaction {
        self.parts[1].as_widget().mouse_interaction(&tree.children[1], layout.child(1), Self::seen(layout, cursor, vp), vp, r)
    }
    fn draw(&self, tree: &Tree, r: &mut Renderer, th: &Theme, st: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        use iced::advanced::Renderer as _;
        self.parts[1].as_widget().draw(&tree.children[1], r, th, st, layout.child(1), Self::seen(layout, cursor, vp), vp);
        let head = layout.child(0);
        let down = Vector::new(0.0, (vp.y - layout.bounds().y).max(0.0));
        r.with_layer(Rectangle { height: head.bounds().height, ..*vp }, |r| {
            r.with_translation(down, |r| self.parts[0].as_widget().draw(&tree.children[0], r, th, st, head, mouse::Cursor::Unavailable, &head.bounds()));
        });
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, r: &Renderer, vp: &Rectangle, tr: Vector) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.parts[1].as_widget_mut().overlay(&mut tree.children[1], layout.child(1), r, vp, tr)
    }
}

/// A small picture in one colour (.ic), drawn on whole pixels. iced paints it at its size rounded up and puts it in a place
/// rounded edge by edge: 13 px at 125 % is 17 points painted and 16 shown, and the row left out is the middle one (the
/// cross of the Windows sign, the point of a chevron). A picture of 4, 8, 12, 16 … px is a whole number of points at
/// 100, 125, 150, 175 and 200 %, so each lies in the next such box (`Icon::boxed`), drawn in it as large as it was and a
/// whole number of px from its corner (at 100 % it is then the same picture as without the box).
pub struct Icon {
    /// made with `Icon::view_box` for this size
    pub handle: iced::advanced::svg::Handle,
    pub size: f32,
    pub color: Color,
}
impl Icon {
    /// the box's side, and how far inside it the picture begins
    pub fn boxed(size: f32) -> (f32, f32) {
        let w = (size / 4.0).ceil() * 4.0;
        (w, ((w - size) / 2.0).floor())
    }
    /// the viewBox that draws an `n` x `n` picture `size` px large in its box
    pub fn view_box(n: f32, size: f32) -> String {
        let (w, at) = Icon::boxed(size);
        format!("{0} {0} {1} {1}", -at * n / size, w * n / size)
    }
}
impl Widget<Message, Theme, Renderer> for Icon {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.size), Length::Fixed(self.size))
    }
    fn layout(&mut self, _t: &mut Tree, _r: &Renderer, _l: &Limits) -> Node {
        Node::new(Size::new(self.size, self.size))
    }
    fn draw(&self, _t: &Tree, r: &mut Renderer, _th: &Theme, _st: &renderer::Style, layout: Layout<'_>, _c: mouse::Cursor, vp: &Rectangle) {
        use iced::advanced::svg::Renderer as _;
        let (b, (w, at)) = (layout.bounds(), Icon::boxed(self.size));
        // (0.02: a place on a half pixel is rounded to the even one by one side and to the odd one by another)
        let b = Rectangle { x: b.x - at + 0.02, y: b.y - at + 0.02, width: w, height: w };
        let Some(clip) = b.expand(1.0).intersection(vp) else { return };
        r.draw_svg(iced::advanced::svg::Svg::new(self.handle.clone()).color(self.color), b, clip);
    }
}

/// A box with a dashed line round it, 1 px (`border: 1px dashed`), as large as its place
pub struct Dashed {
    pub fill: Color,
    pub line: Color,
    pub radius: f32,
}
impl Widget<Message, Theme, Renderer> for Dashed {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }
    fn layout(&mut self, _t: &mut Tree, _r: &Renderer, l: &Limits) -> Node {
        Node::new(l.max())
    }
    fn draw(&self, _t: &Tree, r: &mut Renderer, _th: &Theme, _st: &renderer::Style, layout: Layout<'_>, _c: mouse::Cursor, _v: &Rectangle) {
        const DASH: f32 = 3.0;
        let b = layout.bounds();
        quad(r, b, self.fill, Color::TRANSPARENT, self.radius);
        let mut dash = |x: f32, y: f32, w: f32, h: f32| quad(r, Rectangle { x, y, width: w, height: h }, self.line, Color::TRANSPARENT, 0.0);
        let mut at = self.radius;
        while at < b.width - self.radius {
            let w = DASH.min(b.width - self.radius - at);
            dash(b.x + at, b.y, w, 1.0);
            dash(b.x + at, b.y + b.height - 1.0, w, 1.0);
            at += 2.0 * DASH;
        }
        at = self.radius;
        while at < b.height - self.radius {
            let h = DASH.min(b.height - self.radius - at);
            dash(b.x, b.y + at, 1.0, h);
            dash(b.x + b.width - 1.0, b.y + at, 1.0, h);
            at += 2.0 * DASH;
        }
    }
}

/// A round dot that fades to 30 % and back (@keyframes pulse), once in `secs`. It asks for no frame of its own while
/// one listens (the level meter draws the window ten times a second already); `own`: it does (the seconds of starting).
pub struct Pulse {
    pub color: Color,
    pub back: Color,
    pub d: f32,
    pub secs: f32,
    pub own: bool,
}
impl Widget<Message, Theme, Renderer> for Pulse {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.d), Length::Fixed(self.d))
    }
    fn layout(&mut self, _t: &mut Tree, _r: &Renderer, _l: &Limits) -> Node {
        Node::new(Size::new(self.d, self.d))
    }
    fn update(&mut self, _t: &mut Tree, event: &Event, _l: Layout<'_>, _c: mouse::Cursor, _r: &Renderer, _cb: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, _v: &Rectangle) {
        if let (true, Event::Window(iced::window::Event::RedrawRequested(now))) = (self.own, event) {
            shell.request_redraw_at(*now + std::time::Duration::from_millis(100));
        }
    }
    fn draw(&self, _t: &Tree, r: &mut Renderer, _th: &Theme, _st: &renderer::Style, layout: Layout<'_>, _c: mouse::Cursor, _v: &Rectangle) {
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() % 600_000);
        let k = 0.65 + 0.35 * ((ms as f32 / 1000.0 / self.secs).fract() * std::f32::consts::TAU).cos();
        let mix = |a: f32, b: f32| a * k + b * (1.0 - k);
        let c = Color { r: mix(self.color.r, self.back.r), g: mix(self.color.g, self.back.g), b: mix(self.color.b, self.back.b), a: 1.0 };
        quad(r, layout.bounds(), c, Color::TRANSPARENT, self.d / 2.0);
    }
}

macro_rules! an_element {
    ($($t:ident),*) => {
        $(impl<'a> From<$t> for El<'a> {
            fn from(w: $t) -> Self {
                Element::new(w)
            }
        })*
    };
}
an_element!(Icon, Dashed, Pulse);

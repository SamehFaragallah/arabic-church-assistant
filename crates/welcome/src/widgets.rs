//! What the old page drew with CSS that iced has no word for: a part that hangs over its box (a negative margin: the
//! ✕ in the corner), a page whose picture gives way when the window is low, the gold rings and numbered badges of the
//! pictures (box-shadow rings outside a box, a number placed over its corner), dashed lines (the drop zone, the part of a
//! picture on the screen) and the gold note's edge.
use crate::look::{GOLD, GOLD_16, GOLD_LINE, PANEL, RADIUS, over};
use crate::snap::{line, scale};
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, Scrollable};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Shell, overlay};
use iced::widget::canvas;
use iced::{Border, Color, Element, Event, Length, Point, Rectangle, Renderer, Shadow, Size, Theme, Vector, mouse};
use std::cell::Cell;
use std::rc::Rc;

// ---------------------------------------------------------------------------------------------------- Bleed

/// A part laid out at its own size but taking less room: it hangs over its box by `[top, right, bottom, left]`.
pub struct Bleed<'a, M> {
    content: Element<'a, M>,
    edges: [f32; 4],
}

pub fn bleed<'a, M>(content: impl Into<Element<'a, M>>, edges: [f32; 4]) -> Bleed<'a, M> {
    Bleed { content: content.into(), edges }
}

impl<'a, M> Widget<M, Theme, Renderer> for Bleed<'a, M> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let [t, r, b, l] = self.edges;
        let n = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, &limits.loose());
        let s = n.size();
        layout::Node::with_children(Size::new((s.width - l - r).max(0.0), (s.height - t - b).max(0.0)), vec![n.move_to(Point::new(-l, -t))])
    }
    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        if let Some(l) = layout.children().next() {
            self.content.as_widget().draw(&tree.children[0], renderer, theme, style, l, cursor, viewport);
        }
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        if let Some(l) = layout.children().next() {
            self.content.as_widget_mut().operate(&mut tree.children[0], l, renderer, operation);
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        if let Some(l) = layout.children().next() {
            self.content.as_widget_mut().update(&mut tree.children[0], event, l, cursor, renderer, clipboard, shell, viewport);
        }
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
        match layout.children().next() {
            Some(l) => self.content.as_widget().mouse_interaction(&tree.children[0], l, cursor, viewport, renderer),
            None => mouse::Interaction::None,
        }
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, renderer: &Renderer, viewport: &Rectangle, translation: Vector) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        let l = layout.children().next()?;
        self.content.as_widget_mut().overlay(&mut tree.children[0], l, renderer, viewport, translation)
    }
}

impl<'a, M: 'a> From<Bleed<'a, M>> for Element<'a, M> {
    fn from(b: Bleed<'a, M>) -> Self {
        Element::new(b)
    }
}

// ---------------------------------------------------------------------------------------------------- Sheet, Board, Crop

/// How high a page may be: said by the box, read by the page in it (what scrolls is laid out without an end).
pub type Room = Rc<Cell<f32>>;

/// A page of the box above its last line: its parts under each other, 20 px between them, 28 px over them and 32 beside
/// them. When the window is a little lower than the page, a picture of the app gives the room it has to spare (`gives`: which
/// part, and how much at most) and nothing has to scroll, as on a 1366x768 laptop; else the page scrolls and is whole. (The
/// browser cut the picture as far as it had to: `overflow: hidden` in a column that may not be higher than the window.)
pub struct Sheet<'a, M> {
    parts: Vec<Element<'a, M>>,
    gives: Gives,
    room: Room,
}
pub type Gives = Option<(usize, f32)>;
pub fn sheet<'a, M>(parts: Vec<Element<'a, M>>, gives: Gives, room: Room) -> Sheet<'a, M> {
    Sheet { parts, gives, room }
}
pub const GAP: f32 = 20.0;
/// the box's room inside, over and under, and at its sides
pub const ROUND: (f32, f32) = (28.0, 32.0);

impl<M> Widget<M, Theme, Renderer> for Sheet<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let (count, w) = (self.parts.len(), (limits.max().width - 2.0 * ROUND.1).max(0.0));
        let mut lay = |k: usize, h: f32| self.parts[k].as_widget_mut().layout(&mut tree.children[k], renderer, &layout::Limits::with_compression(Size::ZERO, Size::new(w, h), Size::new(false, true)));
        let mut nodes: Vec<layout::Node> = (0..count).map(|k| lay(k, f32::INFINITY)).collect();
        let high = |nodes: &[layout::Node]| nodes.iter().map(|n| n.size().height).sum::<f32>() + GAP * nodes.len().saturating_sub(1) as f32 + ROUND.0;
        let over = high(&nodes) - self.room.get();
        if let Some((k, most)) = self.gives.filter(|(k, _)| *k < nodes.len())
            && over > 0.0
            && over <= most
        {
            nodes[k] = lay(k, nodes[k].size().height - over - 0.01);
        }
        let h = high(&nodes);
        let mut y = ROUND.0;
        for n in &mut nodes {
            *n = n.clone().move_to(Point::new(ROUND.1, y));
            y += n.size().height + GAP;
        }
        layout::Node::with_children(Size::new(limits.max().width, h), nodes)
    }
    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        for ((p, t), l) in self.parts.iter().zip(&tree.children).zip(layout.children()) {
            p.as_widget().draw(t, renderer, theme, style, l, cursor, viewport);
        }
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        for ((p, t), l) in self.parts.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            p.as_widget_mut().operate(t, l, renderer, operation);
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        for ((p, t), l) in self.parts.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            p.as_widget_mut().update(t, event, l, cursor, renderer, clipboard, shell, viewport);
        }
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
        self.parts.iter().zip(&tree.children).zip(layout.children()).map(|((p, t), l)| p.as_widget().mouse_interaction(t, l, cursor, viewport, renderer)).max().unwrap_or_default()
    }
}
impl<'a, M: 'a> From<Sheet<'a, M>> for Element<'a, M> {
    fn from(s: Sheet<'a, M>) -> Self {
        Element::new(s)
    }
}

/// Scrolls a page to its top or to its end: where the button is that the keyboard is on. (Nothing happens on a page that is
/// all in view.)
pub struct IntoView {
    pub id: iced::widget::Id,
    pub top: bool,
}
impl<T: Send + 'static> Operation<T> for IntoView {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }
    fn scrollable(&mut self, id: Option<&iced::widget::Id>, bounds: Rectangle, content: Rectangle, _: Vector, state: &mut dyn Scrollable) {
        if id == Some(&self.id) {
            let y = if self.top { 0.0 } else { (content.height - bounds.height).max(0.0) };
            state.scroll_to(AbsoluteOffset { x: None, y: Some(y) });
        }
    }
}

/// The box's page and its last line, with the page's button: when all of it does not fit the page scrolls and the last line
/// stays where it is (22 Dec 2026: "Continue" always in view, on every screen; the old box scrolled as a whole).
pub struct Board<'a, M> {
    page: Element<'a, M>,
    foot: Element<'a, M>,
    room: Room,
}
pub fn board<'a, M>(page: impl Into<Element<'a, M>>, foot: impl Into<Element<'a, M>>, room: Room) -> Board<'a, M> {
    Board { page: page.into(), foot: foot.into(), room }
}
impl<M> Widget<M, Theme, Renderer> for Board<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.page), Tree::new(&self.foot)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.page, &self.foot]);
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let max = limits.max();
        let shrink = |h: f32| layout::Limits::with_compression(Size::ZERO, Size::new(max.width, h), Size::new(false, true));
        let foot = self.foot.as_widget_mut().layout(&mut tree.children[1], renderer, &shrink(f32::INFINITY));
        let left = (max.height - foot.size().height).max(0.0);
        self.room.set(left);
        let page = self.page.as_widget_mut().layout(&mut tree.children[0], renderer, &shrink(left));
        let h = page.size().height;
        layout::Node::with_children(Size::new(max.width, h + foot.size().height), vec![page, foot.move_to(Point::new(0.0, h))])
    }
    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        for ((p, t), l) in [&self.page, &self.foot].into_iter().zip(&tree.children).zip(layout.children()) {
            p.as_widget().draw(t, renderer, theme, style, l, cursor, viewport);
        }
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        for ((p, t), l) in [&mut self.page, &mut self.foot].into_iter().zip(&mut tree.children).zip(layout.children()) {
            p.as_widget_mut().operate(t, l, renderer, operation);
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        for ((p, t), l) in [&mut self.page, &mut self.foot].into_iter().zip(&mut tree.children).zip(layout.children()) {
            p.as_widget_mut().update(t, event, l, cursor, renderer, clipboard, shell, viewport);
        }
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
        [&self.page, &self.foot].into_iter().zip(&tree.children).zip(layout.children()).map(|((p, t), l)| p.as_widget().mouse_interaction(t, l, cursor, viewport, renderer)).max().unwrap_or_default()
    }
}
impl<'a, M: 'a> From<Board<'a, M>> for Element<'a, M> {
    fn from(b: Board<'a, M>) -> Self {
        Element::new(b)
    }
}

/// A picture drawn only inside its box (`overflow: hidden`), which is as high as the room it is given. In it, it is as high
/// as it wants; or, with (least, most), as high as the box between the two.
pub struct Crop<'a, M> {
    content: Element<'a, M>,
    tall: Option<(f32, f32)>,
}
pub fn crop<'a, M>(content: impl Into<Element<'a, M>>, tall: Option<(f32, f32)>) -> Crop<'a, M> {
    Crop { content: content.into(), tall }
}
impl<M> Widget<M, Theme, Renderer> for Crop<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let room = limits.max();
        let inner = match self.tall {
            Some((least, most)) => {
                let s = Size::new(room.width, room.height.clamp(least, most));
                layout::Limits::new(s, s)
            }
            None => layout::Limits::with_compression(Size::new(room.width, 0.0), Size::new(room.width, f32::INFINITY), Size::new(false, true)),
        };
        let n = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, &inner);
        layout::Node::with_children(Size::new(room.width, n.size().height.min(room.height)), vec![n])
    }
    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        use iced::advanced::Renderer as _;
        if let (Some(l), Some(v)) = (layout.children().next(), layout.bounds().intersection(viewport)) {
            renderer.with_layer(v, |r| self.content.as_widget().draw(&tree.children[0], r, theme, style, l, cursor, &v));
        }
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        if let Some(l) = layout.children().next() {
            self.content.as_widget_mut().operate(&mut tree.children[0], l, renderer, operation);
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        if let Some(l) = layout.children().next() {
            self.content.as_widget_mut().update(&mut tree.children[0], event, l, cursor, renderer, clipboard, shell, viewport);
        }
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
        layout.children().next().map_or(mouse::Interaction::None, |l| self.content.as_widget().mouse_interaction(&tree.children[0], l, cursor, viewport, renderer))
    }
}
impl<'a, M: 'a> From<Crop<'a, M>> for Element<'a, M> {
    fn from(h: Crop<'a, M>) -> Self {
        Element::new(h)
    }
}

// ---------------------------------------------------------------------------------------------------- Mark

/// Where a badge sits: over the top right corner (`.wm-n { top: -10px; right: -10px }`), or the top left one
/// (`.wm-search .wm-n { top: -8px; left: -10px }`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    TopRight,
    TopLeft,
}

/// A box with rings drawn outside it (CSS `box-shadow: 0 0 0 2px gold, 0 0 0 6px …`: each ring `(how far out, colour)`,
/// outermost last) and a badge over a corner, drawn above what is around it. Neither takes room.
pub struct Mark<'a, M> {
    content: Element<'a, M>,
    badge: Option<Element<'a, M>>,
    corner: Corner,
    /// the box has a border of 1 px: the badge's place is counted from inside it (`position: absolute` in the box)
    edge: bool,
    rings: Vec<(f32, Color)>,
    radius: f32,
}

pub fn mark<'a, M>(content: impl Into<Element<'a, M>>) -> Mark<'a, M> {
    Mark { content: content.into(), badge: None, corner: Corner::TopRight, edge: false, rings: Vec::new(), radius: 0.0 }
}

impl<'a, M> Mark<'a, M> {
    pub fn badge(mut self, b: impl Into<Element<'a, M>>, corner: Corner, edge: bool) -> Self {
        self.badge = Some(b.into());
        self.corner = corner;
        self.edge = edge;
        self
    }
    /// rings out to `far` px in `color`, one after the other (the first nearest the box)
    pub fn rings(mut self, rings: &[(f32, Color)], radius: f32) -> Self {
        self.rings = rings.to_vec();
        self.radius = radius;
        self
    }
}

fn grow(r: Rectangle, by: f32) -> Rectangle {
    Rectangle { x: r.x - by, y: r.y - by, width: r.width + 2.0 * by, height: r.height + 2.0 * by }
}

impl<'a, M> Widget<M, Theme, Renderer> for Mark<'a, M> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn children(&self) -> Vec<Tree> {
        let mut v = vec![Tree::new(&self.content)];
        if let Some(b) = &self.badge {
            v.push(Tree::new(b));
        }
        v
    }
    fn diff(&self, tree: &mut Tree) {
        match &self.badge {
            Some(b) => tree.diff_children(&[&self.content, b]),
            None => tree.diff_children(std::slice::from_ref(&self.content)),
        }
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let n = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        let s = n.size();
        let mut kids = vec![n];
        if let (Some(b), Some(t)) = (self.badge.as_mut(), tree.children.get_mut(1)) {
            let bn = b.as_widget_mut().layout(t, renderer, &layout::Limits::new(Size::ZERO, Size::new(f32::INFINITY, f32::INFINITY)));
            let w = bn.size().width;
            let e = if self.edge { line(1.0) } else { 0.0 };
            let at = match self.corner {
                Corner::TopRight => Point::new(s.width - e - w + 10.0, e - 10.0),
                Corner::TopLeft => Point::new(e - 10.0, e - 8.0),
            };
            kids.push(bn.move_to(at));
        }
        layout::Node::with_children(s, kids)
    }
    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        use iced::advanced::Renderer as _;
        let mut kids = layout.children();
        let Some(cl) = kids.next() else { return };
        let b = cl.bounds();
        let mut near = 0.0;
        let mut quads = Vec::new();
        for (far, color) in &self.rings {
            quads.push((*far, *far - near, *color));
            near = *far;
        }
        for (far, width, color) in quads.into_iter().rev().filter(|q| q.2.a > 0.0) {
            renderer.fill_quad(
                Quad {
                    bounds: grow(b, far),
                    border: Border { color, width, radius: (self.radius + far).into() },
                    shadow: Shadow::default(),
                    snap: true,
                },
                Color::TRANSPARENT,
            );
        }
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, cl, cursor, viewport);
        if let (Some(badge), Some(bl), Some(bt)) = (&self.badge, kids.next(), tree.children.get(1)) {
            renderer.with_layer(*viewport, |r| badge.as_widget().draw(bt, r, theme, style, bl, cursor, viewport));
        }
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        if let Some(l) = layout.children().next() {
            self.content.as_widget_mut().operate(&mut tree.children[0], l, renderer, operation);
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        if let Some(l) = layout.children().next() {
            self.content.as_widget_mut().update(&mut tree.children[0], event, l, cursor, renderer, clipboard, shell, viewport);
        }
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
        match layout.children().next() {
            Some(l) => self.content.as_widget().mouse_interaction(&tree.children[0], l, cursor, viewport, renderer),
            None => mouse::Interaction::None,
        }
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, renderer: &Renderer, viewport: &Rectangle, translation: Vector) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        let l = layout.children().next()?;
        self.content.as_widget_mut().overlay(&mut tree.children[0], l, renderer, viewport, translation)
    }
}

impl<'a, M: 'a> From<Mark<'a, M>> for Element<'a, M> {
    fn from(m: Mark<'a, M>) -> Self {
        Element::new(m)
    }
}

// ---------------------------------------------------------------------------------------------------- Dashed

/// The browser's dashes for a line `len` long and `w` thick (both in points of the screen): how long a dash is and the
/// gap after it. A dash is three times as long as the line is thick and its gap twice (two and one for a line of three
/// points or more), and the gap is stretched so that whole dashes fill the line: from its first point to its last, or
/// all round it (`round`).
pub fn dashes(len: f32, w: f32, round: bool) -> (f32, f32) {
    let (dash, gap) = if w >= 3.0 { (w * 2.0, w) } else { (w * 3.0, w * 2.0) };
    let room = if round { len } else { len + gap };
    let few = (room / (dash + gap)).floor().max(1.0);
    let gap_of = |n: f32| (len - n * dash) / if round { n } else { (n - 1.0).max(1.0) };
    let (a, b) = (gap_of(few), gap_of(few + 1.0));
    (dash, if b <= 0.0 || (a - gap).abs() < (b - gap).abs() { a } else { b })
}

/// The drop zone's edge: one point, dashed, round at its corners (`border: 1px dashed`).
struct DashedBox {
    color: Color,
    radius: f32,
}
impl<M> canvas::Program<M> for DashedBox {
    type State = ();
    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(renderer, bounds.size());
        let (w, s) = (line(1.0), scale());
        let (bw, bh, r) = (bounds.width - w, bounds.height - w, self.radius - w / 2.0);
        let path = canvas::Path::rounded_rectangle(Point::new(w / 2.0, w / 2.0), Size::new(bw, bh), r.into());
        let (on, off) = dashes((2.0 * (bw + bh) - (8.0 - std::f32::consts::TAU) * r) * s, w * s, true);
        let dash = [on / s, off / s];
        f.stroke(&path, canvas::Stroke { width: w, line_dash: canvas::LineDash { segments: &dash, offset: 0 }, ..canvas::Stroke::default() }.with_color(self.color));
        vec![f.into_geometry()]
    }
}
/// …as a layer over a box of its size
pub fn dashed_box<'a, M: 'a>(color: Color, radius: f32) -> Element<'a, M> {
    canvas(DashedBox { color, radius }).width(Length::Fill).height(Length::Fill).into()
}

/// The part of a picture that goes on the screen (`.wm-on`): a dashed frame of 2 px, and all the picture round it darker
/// (`box-shadow: 0 0 0 999px`).
pub struct Part {
    pub part: Rectangle,
    pub color: Color,
    pub veil: Color,
}
impl<M> Widget<M, Theme, Renderer> for Part {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }
    fn draw(&self, _: &Tree, renderer: &mut Renderer, _: &Theme, _: &renderer::Style, layout: Layout<'_>, _: mouse::Cursor, _: &Rectangle) {
        use iced::advanced::Renderer as _;
        let (b, s) = (layout.bounds(), scale());
        let p = self.part;
        let mut put = |x: f32, y: f32, width: f32, height: f32, c: Color| {
            if width > 0.0 && height > 0.0 {
                renderer.fill_quad(Quad { bounds: Rectangle { x: b.x + x, y: b.y + y, width, height }, ..Quad::default() }, c);
            }
        };
        put(0.0, 0.0, b.width, p.y, self.veil);
        put(0.0, p.y + p.height, b.width, b.height - p.y - p.height, self.veil);
        put(0.0, p.y, p.x, p.height, self.veil);
        put(p.x + p.width, p.y, b.width - p.x - p.width, p.height, self.veil);
        let w = line(2.0);
        for (len, down) in [(p.width, false), (p.height, true)] {
            let (on, off) = dashes(len * s, w * s, false);
            let mut at = 0.0;
            while at < len * s - 0.5 {
                let (from, to) = ((at.round()) / s, ((at + on).round() / s).min(len));
                if down {
                    put(p.x, p.y + from, w, to - from, self.color);
                    put(p.x + p.width - w, p.y + from, w, to - from, self.color);
                } else {
                    put(p.x + from, p.y, to - from, w, self.color);
                    put(p.x + from, p.y + p.height - w, to - from, w, self.color);
                }
                at += on + off;
            }
        }
    }
}
impl<'a, M: 'a> From<Part> for Element<'a, M> {
    fn from(p: Part) -> Self {
        Element::new(p)
    }
}

// ---------------------------------------------------------------------------------------------------- Callout

/// The back of the gold note (`.callout`), under what is in it: gold and see-through on the box it is in, with a thin
/// gold line round it and an edge of 4 px in full gold where it starts (`ar`: at its right).
pub struct NoteBack {
    pub ar: bool,
}
impl<M> Widget<M, Theme, Renderer> for NoteBack {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }
    fn draw(&self, _: &Tree, renderer: &mut Renderer, _: &Theme, _: &renderer::Style, layout: Layout<'_>, _: mouse::Cursor, _: &Rectangle) {
        use iced::advanced::Renderer as _;
        let b = layout.bounds();
        // (three plain boxes, one on the other, their colours worked out: the whole in full gold where the note starts and
        // in the line's colour for the rest of it, then the inside, which leaves the edges of both)
        let back = over(GOLD_16, PANEL);
        let (thin, thick) = (line(1.0), line(4.0));
        let radius = |start: f32, end: f32| {
            let (l, r) = if self.ar { (end, start) } else { (start, end) };
            iced::border::Radius { top_left: l, top_right: r, bottom_right: r, bottom_left: l }
        };
        let mut put = |start: f32, end: f32, by: f32, radius: iced::border::Radius, c: Color| {
            let (l, r) = if self.ar { (end, start) } else { (start, end) };
            let bounds = Rectangle { x: b.x + l, y: b.y + by, width: b.width - l - r, height: b.height - 2.0 * by };
            renderer.fill_quad(Quad { bounds, border: Border { color: Color::TRANSPARENT, width: 0.0, radius }, ..Quad::default() }, c);
        };
        put(0.0, b.width - 4.0 * RADIUS, 0.0, radius(RADIUS, 0.0), GOLD);
        put(RADIUS - thin, 0.0, 0.0, radius(0.0, RADIUS), over(GOLD_LINE, back));
        // (inside, the page's corners at the thick edge were 2 px across and 5 down: a round one of 3 is as near)
        put(thick, thin, thin, radius(RADIUS / 2.0, RADIUS - thin), back);
    }
}
impl<'a, M: 'a> From<NoteBack> for Element<'a, M> {
    fn from(n: NoteBack) -> Self {
        Element::new(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dashes_fill_their_line() {
        // (the picture's part on the screen, 150 x 84 px at 150 %: 225 points across and 126 down, 3 thick)
        for (len, w) in [(225.0f32, 3.0f32), (126.0, 3.0), (150.0, 2.0), (84.0, 2.0), (313.0, 1.0)] {
            let (on, off) = dashes(len, w, false);
            let n = (len + off) / (on + off);
            assert!((n - n.round()).abs() < 1e-3, "{len} x {w}: a dash at each end ({n})");
            assert!(off > 0.4 * on && off < on, "{on} on, {off} off");
            // all round a box: as many gaps as dashes
            let (on, off) = dashes(len, w, true);
            let n = len / (on + off);
            assert!((n - n.round()).abs() < 1e-3, "{len} x {w} round: {n}");
        }
        assert_eq!(dashes(225.0, 3.0, false), (6.0, 3.125));
    }
}

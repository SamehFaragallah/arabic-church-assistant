//! The Sounds tab's tiles, which a hand can put in another order (23 Dec 2026): as many columns as fit; a tile held and
//! moved a few pixels is lifted and follows the mouse, the others make room and the place it goes to is lined in gold. Let go
//! in the list it is there (`SndMsg::Put`); outside the list, or with Esc, it goes back. Near the list's top or bottom edge
//! the list scrolls. A press that does not move is the tile's own, as if this were not there.
//!
//! And the box a name is typed in on its tile (`NameBox`): Esc leaves the name as it was, a press anywhere else keeps it.
use crate::sounds::SndMsg;
use crate::ui::El;
use crate::{Message, sounds};
use aca_ui::theme as th;
use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, overlay};
use iced::keyboard::{self, key::Named};
use iced::{Border, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector, mouse, window};
use std::time::Instant;

/// a tile's least width, the space between two, and round them all
const LEAST: f32 = 200.0;
const GAP: f32 = 10.0;
const PAD: f32 = 12.0;
/// how far the mouse goes before a press is a drag
const FAR: f32 = 6.0;
/// how near an edge the list scrolls, and how fast at most (px a second)
const EDGE: f32 = 44.0;
const FAST: f32 = 900.0;

pub(crate) struct Tiles<'a> {
    pub parts: Vec<El<'a>>,
    /// whose tile each is
    pub ids: Vec<String>,
    /// the one whose name is being typed: a press on another one only ends that
    pub naming: Option<usize>,
}

/// what the hand does
#[derive(Default)]
enum Hand {
    #[default]
    Free,
    /// pressed there
    Down(String, Point),
    Up(Held),
}
/// a tile that is lifted: taken so far from its corner, held there, over the list or not; the last frame the list scrolled in
struct Held {
    id: String,
    grip: Vector,
    at: Point,
    inside: bool,
    frame: Option<Instant>,
}

impl Tiles<'_> {
    fn columns(&self, w: f32) -> (usize, f32) {
        let w = w - 2.0 * PAD;
        let n = (((w + GAP) / (LEAST + GAP)).floor() as usize).max(1);
        (n, ((w - GAP * (n as f32 - 1.0)) / n as f32).max(1.0))
    }
    /// the place in the order under this point (they are all as high)
    fn place(&self, layout: Layout<'_>, p: Point) -> usize {
        let (b, (n, w)) = (layout.bounds(), self.columns(layout.bounds().width));
        let h = layout.child(0).bounds().height;
        let at = |x: f32, one: f32| ((x - PAD + GAP / 2.0) / (one + GAP)).floor().max(0.0) as usize;
        (at(p.y - b.y, h) * n + at(p.x - b.x, w).min(n - 1)).min(self.parts.len() - 1)
    }
    fn of(&self, id: &str) -> Option<usize> {
        self.ids.iter().position(|x| x == id)
    }
}
fn say(shell: &mut Shell<'_, Message>, m: SndMsg) {
    shell.publish(Message::Sounds(m));
}

impl Widget<Message, Theme, Renderer> for Tiles<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Hand>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Hand::Free)
    }
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, l: &Limits) -> Node {
        let w = l.max().width;
        let (n, one) = self.columns(w);
        let limits = Limits::new(Size::new(one, 0.0), Size::new(one, f32::INFINITY));
        let nodes: Vec<Node> = self.parts.iter_mut().zip(&mut tree.children).map(|(p, t)| p.as_widget_mut().layout(t, r, &limits)).collect();
        let h = nodes.iter().map(|x| x.size().height).fold(0.0, f32::max);
        let at = |i: usize| Point::new(PAD + (i % n) as f32 * (one + GAP), PAD + (i / n) as f32 * (h + GAP));
        let rows = nodes.len().div_ceil(n) as f32;
        let nodes = nodes.into_iter().enumerate().map(|(i, x)| x.move_to(at(i))).collect();
        Node::with_children(Size::new(w, (rows * (h + GAP) - GAP).max(0.0) + 2.0 * PAD), nodes)
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        for ((p, t), l) in self.parts.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            p.as_widget_mut().operate(t, l, r, op);
        }
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, vp: &Rectangle) {
        let Tree { state, children, .. } = tree;
        let hand = state.downcast_mut::<Hand>();
        // (beside the list too: a hand goes where it goes)
        let at = cursor.land().position();
        if let Hand::Up(h) = &mut *hand {
            // what is held is not there any more; the window is left for another one; Esc
            let gone = self.of(&h.id).is_none();
            let left = matches!(event, Event::Window(window::Event::Unfocused));
            let esc = matches!(event, Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(Named::Escape), .. }));
            if gone || left || esc {
                *hand = Hand::Free;
                say(shell, SndMsg::Lift(None));
                if esc {
                    shell.capture_event();
                }
                return;
            }
            if let Some(p) = at.filter(|p| *p != h.at && matches!(event, Event::Mouse(_) | Event::Window(window::Event::RedrawRequested(_)))) {
                (h.at, h.inside) = (p, vp.contains(p));
                shell.request_redraw();
            }
            match event {
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    say(shell, SndMsg::Lift(None));
                    // (told by whom it goes before: the list may be another by then)
                    if h.inside {
                        let to = self.place(layout, h.at);
                        let before = self.ids.iter().filter(|x| **x != h.id).nth(to).cloned();
                        say(shell, SndMsg::Put(std::mem::take(&mut h.id), before));
                    }
                    *hand = Hand::Free;
                    shell.capture_event();
                }
                Event::Mouse(mouse::Event::WheelScrolled { .. }) => {}
                Event::Mouse(_) => shell.capture_event(),
                Event::Window(window::Event::RedrawRequested(now)) => {
                    // near the top or the bottom of what is seen, with more beyond it
                    let b = layout.bounds();
                    let (up, down) = (h.at.y - vp.y, vp.y + vp.height - h.at.y);
                    let near = |d: f32| ((EDGE - d) / EDGE).clamp(0.0, 1.0) * if d > -EDGE { 1.0 } else { 0.0 };
                    let v = if h.at.x < vp.x || h.at.x > vp.x + vp.width {
                        0.0
                    } else if near(up) > 0.0 && vp.y > b.y + 0.5 {
                        -near(up)
                    } else if near(down) > 0.0 && vp.y + vp.height < b.y + b.height - 0.5 {
                        near(down)
                    } else {
                        0.0
                    };
                    let since = h.frame.map_or(0.016, |f| (*now - f).as_secs_f32().min(0.1));
                    h.frame = (v != 0.0).then_some(*now);
                    if v != 0.0 {
                        say(shell, SndMsg::Scroll(v * FAST * since));
                        shell.request_redraw();
                    }
                    // (each part's own look, with no mouse over it)
                    for ((p, t), l) in self.parts.iter_mut().zip(children).zip(layout.children()) {
                        p.as_widget_mut().update(t, event, l, mouse::Cursor::Unavailable, r, cb, shell, vp);
                    }
                }
                _ => {}
            }
            return;
        }
        // moved far enough: lifted, and the press is no press any more
        if let (Hand::Down(id, from), Event::Mouse(mouse::Event::CursorMoved { .. }), Some(p)) = (&*hand, event, at)
            && p.distance(*from) > FAR
        {
            let up = self.of(id).map(|i| {
                let up = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
                self.parts[i].as_widget_mut().update(&mut children[i], &up, layout.child(i), mouse::Cursor::Unavailable, r, cb, shell, vp);
                say(shell, SndMsg::Lift(Some(id.clone())));
                shell.request_redraw();
                shell.capture_event();
                Held { id: id.clone(), grip: *from - layout.child(i).bounds().position(), at: p, inside: vp.contains(p), frame: None }
            });
            *hand = up.map_or(Hand::Free, Hand::Up);
            return;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(b)) => {
                let on = cursor.position().and_then(|p| layout.children().position(|l| l.bounds().contains(p)).map(|i| (i, p)));
                if let Some(k) = self.naming {
                    // (a name is being typed: a press on another tile keeps it and does nothing more)
                    self.parts[k].as_widget_mut().update(&mut children[k], event, layout.child(k), cursor, r, cb, shell, vp);
                    if on.is_some_and(|(i, _)| i != k) {
                        shell.capture_event();
                    }
                    return;
                }
                *hand = match on {
                    // (its two small buttons are no handle)
                    Some((i, p)) if *b == mouse::Button::Left && !sounds::corner(layout.child(i).bounds()).contains(p) => Hand::Down(self.ids[i].clone(), p),
                    _ => Hand::Free,
                };
            }
            Event::Mouse(mouse::Event::ButtonReleased(_)) => *hand = Hand::Free,
            _ => {}
        }
        for ((p, t), l) in self.parts.iter_mut().zip(children).zip(layout.children()) {
            p.as_widget_mut().update(t, event, l, cursor, r, cb, shell, vp);
        }
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &Renderer) -> mouse::Interaction {
        if let Hand::Up(h) = tree.state.downcast_ref::<Hand>() {
            return if h.inside { mouse::Interaction::Grabbing } else { mouse::Interaction::NoDrop };
        }
        self.parts.iter().zip(&tree.children).zip(layout.children()).map(|((p, t), l)| p.as_widget().mouse_interaction(t, l, cursor, vp, r)).max().unwrap_or_default()
    }
    fn draw(&self, tree: &Tree, r: &mut Renderer, theme: &Theme, st: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        let one = |r: &mut Renderer, i: usize, by: Vector, cursor: mouse::Cursor| {
            let l = layout.child(i);
            // (only the ones in sight)
            if (l.bounds() + by).intersects(vp) {
                let draw = |r: &mut Renderer| self.parts[i].as_widget().draw(&tree.children[i], r, theme, st, l, cursor, &(*vp - by));
                if by == Vector::ZERO { draw(r) } else { r.with_translation(by, draw) }
            }
        };
        let up = match tree.state.downcast_ref::<Hand>() {
            Hand::Up(h) => self.of(&h.id).map(|i| (i, h)),
            _ => None,
        };
        let Some((i, h)) = up else { return (0..self.parts.len()).for_each(|k| one(r, k, Vector::ZERO, cursor)) };
        // where it will be, and the others round it
        let slot = |k: usize| layout.child(k).bounds();
        let to = if h.inside { self.place(layout, h.at) } else { i };
        let border = Border { color: th::GOLD, width: 1.0, radius: th::RADIUS.into() };
        r.fill_quad(Quad { bounds: slot(to), border, ..Quad::default() }, th::GOLD_SOFT);
        for (j, k) in (0..self.parts.len()).filter(|k| *k != i).enumerate() {
            let there = if j < to { j } else { j + 1 };
            one(r, k, slot(there).position() - slot(k).position(), mouse::Cursor::Unavailable);
        }
        r.with_layer(*vp, |r| one(r, i, h.at - h.grip - slot(i).position(), mouse::Cursor::Unavailable));
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, r: &Renderer, vp: &Rectangle, tr: Vector) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        // (no words beside a tile that is held)
        if let Hand::Up(_) = tree.state.downcast_ref::<Hand>() {
            return None;
        }
        overlay::from_children(&mut self.parts, tree, layout, r, vp, tr)
    }
}
impl<'a> From<Tiles<'a>> for El<'a> {
    fn from(w: Tiles<'a>) -> Self {
        El::new(w)
    }
}

/// The box a sound's name is typed in on its own tile.
pub(crate) struct NameBox<'a>(pub El<'a>);
impl Widget<Message, Theme, Renderer> for NameBox<'_> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.0)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.0));
    }
    fn size(&self) -> Size<Length> {
        self.0.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, l: &Limits) -> Node {
        let node = self.0.as_widget_mut().layout(&mut tree.children[0], r, l);
        Node::with_children(node.size(), vec![node])
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        self.0.as_widget_mut().operate(&mut tree.children[0], layout.child(0), r, op);
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, vp: &Rectangle) {
        match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(Named::Escape), .. }) => {
                say(shell, SndMsg::NameLeave);
                shell.capture_event();
                return;
            }
            Event::Mouse(mouse::Event::ButtonPressed(_)) if !cursor.is_over(layout.bounds()) => say(shell, SndMsg::NameKeep),
            _ => {}
        }
        self.0.as_widget_mut().update(&mut tree.children[0], event, layout.child(0), cursor, r, cb, shell, vp);
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &Renderer) -> mouse::Interaction {
        self.0.as_widget().mouse_interaction(&tree.children[0], layout.child(0), cursor, vp, r)
    }
    fn draw(&self, tree: &Tree, r: &mut Renderer, theme: &Theme, st: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        self.0.as_widget().draw(&tree.children[0], r, theme, st, layout.child(0), cursor, vp);
    }
}
impl<'a> From<NameBox<'a>> for El<'a> {
    fn from(w: NameBox<'a>) -> Self {
        El::new(w)
    }
}

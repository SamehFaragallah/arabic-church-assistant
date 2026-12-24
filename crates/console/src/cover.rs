//! What lies over the page for a moment: a menu, the search's results, a question, the cards at the corner. The program
//! may have Windows draw a picture over the console's window (the display live in the preview, crates/shell/src/live.rs),
//! and nothing of ours is seen over that: it is taken away while one of these is in its way (23 Dec 2026).
//!
//! Each notes its place whenever the window is looked at (iced asks every part for its overlay then, before it is drawn).
use crate::Message;
use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::renderer;
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, overlay};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector, mouse};
use std::cell::RefCell;

type El<'a> = Element<'a, Message>;

thread_local! {
    static OVER: RefCell<Vec<Rectangle>> = const { RefCell::new(Vec::new()) };
}
/// A new look at the window begins.
pub fn clear() {
    OVER.with(|o| o.borrow_mut().clear());
}
/// The places noted since, in px of the window.
pub fn places() -> Vec<Rectangle> {
    OVER.with(|o| o.borrow().clone())
}
pub(crate) fn note(r: Rectangle) {
    OVER.with(|o| o.borrow_mut().push(r));
}

/// The same part, its place noted.
pub(crate) fn cover<'a>(e: impl Into<El<'a>>) -> El<'a> {
    Element::new(Cover(e.into()))
}
struct Cover<'a>(El<'a>);

impl Widget<Message, Theme, Renderer> for Cover<'_> {
    fn tag(&self) -> tree::Tag {
        self.0.as_widget().tag()
    }
    fn state(&self) -> tree::State {
        self.0.as_widget().state()
    }
    fn children(&self) -> Vec<Tree> {
        self.0.as_widget().children()
    }
    fn diff(&self, tree: &mut Tree) {
        self.0.as_widget().diff(tree);
    }
    fn size(&self) -> Size<Length> {
        self.0.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.0.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &Limits) -> Node {
        self.0.as_widget_mut().layout(tree, r, limits)
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        self.0.as_widget_mut().operate(tree, layout, r, op);
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, vp: &Rectangle) {
        self.0.as_widget_mut().update(tree, event, layout, cursor, r, cb, shell, vp);
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &Renderer) -> mouse::Interaction {
        self.0.as_widget().mouse_interaction(tree, layout, cursor, vp, r)
    }
    fn draw(&self, tree: &Tree, r: &mut Renderer, th: &Theme, st: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        self.0.as_widget().draw(tree, r, th, st, layout, cursor, vp);
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, r: &Renderer, vp: &Rectangle, tr: Vector) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        note(layout.bounds() + tr);
        self.0.as_widget_mut().overlay(tree, layout, r, vp, tr)
    }
}

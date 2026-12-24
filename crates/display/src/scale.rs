//! A slide drawn moved, and larger or smaller around its middle: the changes between verses (display.html's transforms).
//! Only its drawing: its words stay laid out as they are at rest (moved by its margins, the sideways change broke the
//! lines elsewhere while it went, and set the words again each frame: 23 Dec 2026).
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Renderer as _};
use iced::advanced::widget::{Tree, Widget};
use iced::{Element, Length, Rectangle, Size, Transformation, Vector, mouse};

pub struct Moved<'a, M> {
    content: Element<'a, M>,
    scale: f32,
    by: Vector,
}

impl<'a, M> Moved<'a, M> {
    pub fn new(content: impl Into<Element<'a, M>>, scale: f32, by: Vector) -> Self {
        Moved { content: content.into(), scale, by }
    }
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for Moved<'_, M> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn layout(&mut self, tree: &mut Tree, r: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], r, limits)
    }
    fn draw(&self, tree: &Tree, renderer: &mut iced::Renderer, th: &iced::Theme, s: &renderer::Style, layout: Layout<'_>, c: mouse::Cursor, viewport: &Rectangle) {
        let b = layout.bounds();
        if (self.scale - 1.0).abs() < 0.0005 && self.by == Vector::ZERO {
            return self.content.as_widget().draw(&tree.children[0], renderer, th, s, layout, c, viewport);
        }
        let (cx, cy) = (b.x + b.width / 2.0, b.y + b.height / 2.0);
        let t = Transformation::translate(cx + self.by.x, cy + self.by.y) * Transformation::scale(self.scale) * Transformation::translate(-cx, -cy);
        renderer.with_layer(*viewport, |r| {
            r.with_transformation(t, |r| self.content.as_widget().draw(&tree.children[0], r, th, s, layout, c, viewport));
        });
    }
}

impl<'a, M: 'a> From<Moved<'a, M>> for Element<'a, M> {
    fn from(s: Moved<'a, M>) -> Self {
        Element::new(s)
    }
}

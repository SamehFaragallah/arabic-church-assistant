//! The display live in the console's preview while a video plays (23 Dec 2026, the user: "I want this to show the live
//! preview or the video, not just the first image"). Windows draws it itself: one window shown small inside another
//! (`Platform::mirror`, DwmRegisterThumbnail), at the video's own pace and at no cost to the program, also when the
//! display is behind the console on the only screen; on a Mac the video's page is asked for its picture, 15 times a second
//! (mac_picture.rs). It lies over everything the program draws in the window, so it is there only while nothing of ours is
//! over the preview (`aca_console::cover`); under it, and where there is no such picture (a minimized display, a menu
//! open), the video's still picture stands as before.
use crate::platform::Mirror;
use crate::rules::Rect;
use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector, mouse};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Where the preview is in the console's window, and the picture of the display shown there.
#[derive(Default)]
pub struct Spot {
    mirror: RefCell<Option<Box<dyn Mirror>>>,
    /// the windows it is for: (the display's, the console's)
    pair: Cell<Option<(isize, isize)>>,
    /// the window's points to a px, and the size of the display's inside in its own points
    scale: Cell<f32>,
    source: Cell<(i32, i32)>,
    /// the preview's place and the part of it in sight, in px, as this look at the window found it
    found: Cell<Option<(Rectangle, Rectangle)>>,
    shown: Cell<Option<(Rect, Rect)>>,
}

impl Spot {
    pub fn pair(&self) -> Option<(isize, isize)> {
        self.pair.get()
    }
    /// The windows it is for from now on (none: taken away), and Windows' picture (none: it has none).
    pub fn set(&self, pair: Option<(isize, isize)>, mirror: Option<Box<dyn Mirror>>) {
        self.pair.set(pair);
        self.shown.set(None);
        *self.mirror.borrow_mut() = mirror;
    }
    pub fn measures(&self, scale: f32, source: (i32, i32)) {
        self.scale.set(scale);
        self.source.set(source);
    }
    /// It is in the window now (tests, the log).
    pub fn is_shown(&self) -> bool {
        self.shown.get().is_some()
    }
    fn begin(&self) {
        self.found.set(None);
        aca_console::cover::clear();
    }
    fn settle(&self) {
        let place = self.found.get().filter(|(_, seen)| aca_console::cover::places().iter().all(|c| c.intersection(seen).is_none())).and_then(|(all, seen)| parts(all, seen, self.scale.get(), self.source.get()));
        if place != self.shown.get()
            && let Some(m) = &*self.mirror.borrow()
        {
            m.show(place);
            self.shown.set(place);
        }
    }
}

/// Where in the console's inside the picture goes, and which part of the display's inside: the largest 16:9 in its middle
/// (a video fills just that, whatever the window's shape), and of it what stands in `seen` when the preview is partly
/// scrolled away.
fn parts(all: Rectangle, seen: Rectangle, scale: f32, (w, h): (i32, i32)) -> Option<(Rect, Rect)> {
    if w < 16 || h < 9 || all.width < 1.0 || all.height < 1.0 || scale <= 0.0 {
        return None;
    }
    let (w, h) = (w as f32, h as f32);
    let (sw, sh) = if w * 9.0 > h * 16.0 { (h * 16.0 / 9.0, h) } else { (w, w * 9.0 / 16.0) };
    let (sx, sy) = ((w - sw) / 2.0, (h - sh) / 2.0);
    let whole = |x: f32, y: f32, x2: f32, y2: f32| {
        let (x, y, x2, y2) = (x.round() as i32, y.round() as i32, x2.round() as i32, y2.round() as i32);
        (x2 > x && y2 > y).then(|| Rect::new(x, y, x2 - x, y2 - y))
    };
    let at = whole(seen.x * scale, seen.y * scale, (seen.x + seen.width) * scale, (seen.y + seen.height) * scale)?;
    let share = |v: f32, from: f32, size: f32| ((v - from) / size).clamp(0.0, 1.0);
    let of = whole(
        sx + sw * share(seen.x, all.x, all.width),
        sy + sh * share(seen.y, all.y, all.height),
        sx + sw * share(seen.x + seen.width, all.x, all.width),
        sy + sh * share(seen.y + seen.height, all.y, all.height),
    )?;
    Some((at, of))
}

/// What a part does when the window is looked at (iced asks every part for its overlay before each drawing).
enum Role {
    /// the preview's picture: its place noted
    Preview,
    /// the whole window: afterwards the picture is put there, moved, or taken away
    Window,
}
/// A part of the window, drawn as it is.
pub struct Look<'a, M> {
    content: Element<'a, M>,
    role: Role,
    spot: Rc<Spot>,
}
/// The console's preview of what is on the screen.
pub fn preview<'a, M: 'a>(content: impl Into<Element<'a, M>>, spot: &Rc<Spot>) -> Element<'a, M> {
    Element::new(Look { content: content.into(), role: Role::Preview, spot: spot.clone() })
}
/// The console's whole window.
pub fn window<'a, M: 'a>(content: impl Into<Element<'a, M>>, spot: &Rc<Spot>) -> Element<'a, M> {
    Element::new(Look { content: content.into(), role: Role::Window, spot: spot.clone() })
}

impl<M> Widget<M, Theme, Renderer> for Look<'_, M> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }
    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }
    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }
    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &Limits) -> Node {
        self.content.as_widget_mut().layout(tree, r, limits)
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        self.content.as_widget_mut().operate(tree, layout, r, op);
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, r: &Renderer, cb: &mut dyn Clipboard, shell: &mut Shell<'_, M>, vp: &Rectangle) {
        self.content.as_widget_mut().update(tree, event, layout, cursor, r, cb, shell, vp);
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle, r: &Renderer) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(tree, layout, cursor, vp, r)
    }
    fn draw(&self, tree: &Tree, r: &mut Renderer, th: &Theme, st: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, vp: &Rectangle) {
        self.content.as_widget().draw(tree, r, th, st, layout, cursor, vp);
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, r: &Renderer, vp: &Rectangle, tr: Vector) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        let Look { content, role, spot } = self;
        match role {
            Role::Preview => {
                let all = layout.bounds() + tr;
                // (`vp`: the window, or the list it scrolls in)
                spot.found.set(all.intersection(vp).map(|seen| (all, seen)));
                content.as_widget_mut().overlay(tree, layout, r, vp, tr)
            }
            Role::Window => {
                spot.begin();
                let over = content.as_widget_mut().overlay(tree, layout, r, vp, tr);
                spot.settle();
                over
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_of_the_display_that_is_shown() {
        let r = |x: f32, y: f32, width: f32, height: f32| Rectangle { x, y, width, height };
        let all = r(1000.0, 100.0, 320.0, 180.0);
        // a 16:9 display, all of the preview in sight
        assert_eq!(parts(all, all, 1.25, (1920, 1080)), Some((Rect::new(1250, 125, 400, 225), Rect::new(0, 0, 1920, 1080))));
        // 16:10 and 4:3: the middle, where the video is; a wide window: its middle
        assert_eq!(parts(all, all, 1.0, (1280, 800)).map(|p| p.1), Some(Rect::new(0, 40, 1280, 720)));
        assert_eq!(parts(all, all, 1.0, (1024, 768)).map(|p| p.1), Some(Rect::new(0, 96, 1024, 576)));
        assert_eq!(parts(all, all, 1.0, (2000, 540)).map(|p| p.1), Some(Rect::new(520, 0, 960, 540)));
        // half scrolled away at the top: the lower half of both
        assert_eq!(parts(all, r(1000.0, 190.0, 320.0, 90.0), 1.0, (1920, 1080)), Some((Rect::new(1000, 190, 320, 90), Rect::new(0, 540, 1920, 540))));
        assert_eq!(parts(all, all, 1.0, (0, 0)), None);
    }
}

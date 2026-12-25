//! The windows drawn by the processor (iced's tiny-skia renderer): what an old PC or laptop gets when its graphics card
//! cannot be used (22 Dec 2026). It draws again only the parts that changed, so a text beside a change must come out
//! whole each time.
use aca_ui::{Align, Dir, Para, Span, para};
use iced::advanced::renderer::{self, Headless};
use iced::widget::{column, container, row, stack, text, text_input};
use iced::{Color, Element, Font, Pixels, Rectangle, Size, Theme};
use iced_renderer::fallback;
use iced_runtime::user_interface::{self, UserInterface};
use iced_tiny_skia::graphics::Viewport;

#[path = "common/window.rs"]
mod window;
use window::{Window, moved, wheel};

const W: u32 = 900;
const H: u32 = 700;
const SCALE: f32 = 1.25;

fn renderer() -> iced::Renderer {
    aca_ui::fonts::load().expect("fonts");
    iced::futures::executor::block_on(<iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(13.0), Some("tiny-skia"))).expect("the processor's renderer")
}

/// The widgets drawn into `px`, only inside `parts` (logical pixels), as the window's compositor does it.
fn draw(r: &mut iced::Renderer, what: fn() -> Element<'static, (), Theme, iced::Renderer>, px: &mut tiny_skia::Pixmap, parts: &[Rectangle]) {
    let size = Size::new(W as f32 / SCALE, H as f32 / SCALE);
    let mut ui = UserInterface::build(what(), size, user_interface::Cache::default(), r);
    ui.draw(r, &Theme::Dark, &renderer::Style { text_color: Color::WHITE }, iced::mouse::Cursor::Unavailable);
    let fallback::Renderer::Secondary(soft) = r else { panic!("not the processor's renderer") };
    let mut mask = tiny_skia::Mask::new(W, H).expect("a mask");
    soft.draw(&mut px.as_mut(), &mut mask, &Viewport::with_physical_size(Size::new(W, H), SCALE), parts, Color::BLACK);
}

fn texts() -> Element<'static, (), Theme, iced::Renderer> {
    let naskh = aca_ui::fonts::font(aca_ui::fonts::NASKH, 400);
    let long = "لأنه هكذا أحب الله العالم حتى بذل ابنه الوحيد، لكي لا يهلك كل من يؤمن به، بل تكون له الحياة الأبدية. لأنه لم يرسل الله ابنه إلى العالم ليدين العالم، بل ليخلص به العالم.";
    column![
        para(long).font(naskh).size(26.0).line_height(1.7).dir(Dir::Rtl).align(Align::Natural).width(420.0),
        para("For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life.")
            .size(20.0)
            .align(Align::Center)
            .width(420.0),
        Para::rich(vec![Span::new("Romans 8:28 "), Span::new("KJV").scale(0.6).raise(0.3), Span::new(" and we know that all things work together for good")])
            .size(20.0)
            .width(iced::Length::Shrink),
    ]
    .spacing(12)
    .into()
}

/// Our texts beside iced's own (a search box's words, a plain text), each in a place wider than its words.
fn beside_boxes() -> Element<'static, (), Theme, iced::Renderer> {
    let line = |n: usize| row![text_input("Search settings", "").width(240), para(format!("Fold all {n}")).size(20.0).width(iced::Length::Fill), text("plain").size(18), para("Show its log").size(20.0).width(iced::Length::Fill)].spacing(14);
    column((0..12).map(|n| line(n).into())).spacing(10).into()
}

/// A box with a soft shadow over dimmed texts: the welcome over the console, a menu.
fn a_box_over_all() -> Element<'static, (), Theme, iced::Renderer> {
    use iced::{Background, Border, Length, Shadow, Vector};
    let dim = container(text("")).width(Length::Fill).height(Length::Fill).style(|_| container::background(Color { a: 0.4, ..Color::BLACK }));
    let page = container(column![para("What the app does").size(24.0), para("Continue (2)").size(18.0)].spacing(200)).padding(30).width(380).height(330).style(|_| container::Style {
        background: Some(Background::Color(Color::from_rgb8(120, 120, 130))),
        border: Border { radius: 12.0.into(), ..Border::default() },
        // (strong enough that twice of it is seen by the test)
        shadow: Shadow { color: Color { a: 0.95, ..Color::BLACK }, offset: Vector::new(0.0, 12.0), blur_radius: 40.0 },
        ..Default::default()
    });
    let light = container(text("")).width(Length::Fill).height(Length::Fill).style(|_| container::background(Color::from_rgb8(200, 200, 200)));
    stack![light, texts(), dim, container(page).center(Length::Fill)].into()
}

#[test]
fn a_change_beside_a_text_leaves_the_text_whole() {
    whole_beside_changes(texts);
}
/// 22 Dec 2026: with a countdown on its button the welcome went black, a little more each second (vendor/README.md,
/// `draw_shadow`: the whole shadow was drawn over the window again for every small change).
#[test]
fn a_shadow_is_drawn_once() {
    whole_beside_changes(a_box_over_all);
}
/// 22 Dec 2026: "/" and "Fold all" beside a search box went missing in a small or a moved window (vendor/README.md,
/// `draw_text`: a text of iced's own narrowed the mask for the ones after it).
#[test]
fn a_text_after_a_search_box_is_drawn_too() {
    whole_beside_changes(beside_boxes);
}
fn whole_beside_changes(texts: fn() -> Element<'static, (), Theme, iced::Renderer>) {
    let mut r = renderer();
    let mut whole = tiny_skia::Pixmap::new(W, H).expect("a picture");
    let all = [Rectangle::with_size(Size::new(W as f32 / SCALE, H as f32 / SCALE))];
    draw(&mut r, texts, &mut whole, &all);
    let ink = |p: &tiny_skia::Pixmap| p.pixels().iter().filter(|c| c.red() > 60).count();
    assert!(ink(&whole) > 5000, "the texts are drawn: {} pixels", ink(&whole));
    // a strip 14 px tall wiped and drawn again at every place down the window, and a narrow one across it
    for step in 0..36 {
        let y = step as f32 * 15.0;
        for part in [Rectangle { x: 0.0, y, width: 700.0, height: 14.0 }, Rectangle { x: 300.0, y, width: 60.0, height: 9.0 }] {
            let mut again = whole.clone();
            draw(&mut r, texts, &mut again, &[part]);
            let off = again.pixels().iter().zip(whole.pixels()).filter(|(a, b)| a.red().abs_diff(b.red()) > 40).count();
            assert!(off < 12, "{off} pixels came out otherwise after the part {part:?} was drawn again");
        }
    }
}

/// A frame with nothing changed has nothing to draw again (vendor/README.md: the library said every text of ours had
/// changed on every frame, so a moving level meter had the whole window drawn again).
#[test]
fn nothing_changed_is_nothing_to_draw() {
    use iced_tiny_skia::graphics::damage;
    let mut r = renderer();
    let size = Size::new(W as f32 / SCALE, H as f32 / SCALE);
    let mut cache = user_interface::Cache::default();
    let mut frames = Vec::new();
    for _ in 0..2 {
        let mut ui = UserInterface::build(texts(), size, cache, &mut r);
        ui.draw(&mut r, &Theme::Dark, &renderer::Style { text_color: Color::WHITE }, iced::mouse::Cursor::Unavailable);
        cache = ui.into_cache();
        let fallback::Renderer::Secondary(soft) = &mut r else { panic!("not the processor's renderer") };
        frames.push(soft.layers().to_vec());
    }
    let changed = damage::diff(&frames[0], &frames[1], |l| vec![l.bounds], iced_tiny_skia::Layer::damage);
    assert!(changed.is_empty(), "{changed:?}");
}

// ------------------------------------------------------------------ 23 Dec 2026: words that ran out of their box

const PRAYER: &str = "المجد للآب والابن والروح القدس الآن وكل أوان وإلى دهر الدهور آمين";
const GLORY: &str = "glory be to the Father and to the Son and to the Holy Spirit, now and ever and unto the ages of ages";

/// A tab on the left, and on the right a list that scrolls: boxes with a line too long for them, as the set prayers of
/// Settings, a button beside each.
fn prayers(size: f32) -> Element<'static, (), Theme, iced::Renderer> {
    use iced::widget::scrollable;
    use iced::{Background, Border, Length};
    let naskh = aca_ui::fonts::font(aca_ui::fonts::NASKH, 400);
    let field = move |said: &'static str, dir: Dir| {
        container(para(said).font(naskh).size(size).dir(dir).align(Align::Natural).no_wrap().color(Color::WHITE))
            .width(200)
            .height(34)
            .center_y(34)
            .clip(true)
            .style(|_| container::Style { background: Some(Background::Color(Color::from_rgb8(16, 17, 20))), border: Border { color: Color::from_rgb8(50, 52, 58), width: 1.0, radius: 4.0.into() }, ..Default::default() })
    };
    let one = move |n: usize| row![field(if n % 2 == 0 { PRAYER } else { GLORY }, if n % 2 == 0 { Dir::Rtl } else { Dir::Ltr }), para(format!("Ignore {n}")).size(14.0)].spacing(20);
    let list = scrollable(column((0..24).map(|n| one(n).into())).spacing(9).padding(20)).height(Length::Fill).width(Length::Fill);
    let tabs = column((0..9).map(|n| container(para(format!("Tab {n}")).size(15.0)).padding(8).width(Length::Fill).style(move |_| container::background(Color::from_rgb8(if n == 3 { 40 } else { 18 }, 36, 28))).into())).spacing(14).padding(12).width(170);
    row![tabs, list].into()
}

fn on_dark(size: Size, scale: f32) -> Window {
    aca_ui::fonts::load().expect("fonts");
    Window::new(size, scale, aca_ui::fonts::font(aca_ui::fonts::PLEX, 400), Theme::Dark, Color::from_rgb8(10, 11, 13))
}

/// On the laptop the set prayers ran out of their boxes over what stood beside them, and bits of their letters stayed as
/// white dots over the tabs (vendor/README.md: a text's own edge was not looked at).
#[test]
fn a_line_too_long_stays_in_its_box() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut w = on_dark(Size::new(700.0, 420.0), scale);
        w.frame(prayers(16.0), &[]);
        for step in 0..14 {
            let light = |x0: f32, x1: f32| {
                let across = w.px.width() as usize;
                w.px.pixels().iter().enumerate().filter(|(i, p)| {
                    let x = (i % across) as f32 / scale;
                    x > x0 && x < x1 && p.red() > 150
                }).count()
            };
            // the room between the tabs' words and the boxes, and between a box and its button
            assert_eq!(light(110.0, 189.0), 0, "over the tabs, at {scale}, after {step} steps");
            assert_eq!(light(391.0, 409.0), 0, "beside the boxes, at {scale}, after {step} steps");
            assert!(light(192.0, 388.0) > 500, "the prayers are drawn, at {scale}");
            let left = w.left_behind();
            assert!(left.is_none(), "{left:?} at {scale} after {step} steps");
            w.frame(prayers(16.0), &[moved(300.0, 200.0), wheel(if step < 9 { 37.0 } else { -61.0 })]);
        }
    }
}

/// A text that changes in a list that is scrolled is drawn again where it stands (it was drawn again where it would stand
/// unscrolled, and the old words stayed under the new).
#[test]
fn a_change_in_a_scrolled_list_is_seen() {
    use iced::Length;
    use iced::widget::scrollable;
    let view = |n: usize| -> Element<'static, (), Theme, iced::Renderer> {
        scrollable(column((0..40).map(|i| para(format!("Row {i}: {} of 9", if i == 25 { n } else { 0 })).size(18.0).width(Length::Fill).into())).spacing(6)).height(Length::Fill).width(Length::Fill).into()
    };
    let mut w = on_dark(Size::new(420.0, 300.0), 1.25);
    w.frame(view(0), &[]);
    w.frame(view(0), &[moved(100.0, 100.0), wheel(620.0)]);
    for n in 1..9 {
        w.frame(view(n), &[]);
        assert!(w.drawn > 0.0 && w.drawn < 0.3, "{} of the window was drawn again", w.drawn);
        assert!(w.left_behind().is_none(), "{:?} for {n}", w.left_behind());
    }
}

/// A picture that covers its box does not run out of it, and its corners are round (as on the graphics card).
#[test]
fn a_picture_stays_in_its_box() {
    use iced::widget::image;
    use iced::{ContentFit, Length};
    let view = || -> Element<'static, (), Theme, iced::Renderer> {
        let tall = image::Handle::from_rgba(40, 160, vec![255u8; 40 * 160 * 4]);
        container(image(tall).width(120).height(60).content_fit(ContentFit::Cover).border_radius(12.0)).center(Length::Fill).into()
    };
    let mut w = on_dark(Size::new(300.0, 200.0), 1.0);
    w.frame(view(), &[]);
    let at = |x: usize, y: usize| w.px.pixels()[y * 300 + x].red();
    // the box is 120 x 60 in the middle: 90..210, 70..130
    assert_eq!((at(150, 71), at(150, 128), at(91, 100), at(208, 100)), (255, 255, 255, 255), "inside");
    assert!(at(150, 68) < 20 && at(150, 131) < 20 && at(88, 100) < 20, "outside");
    assert!(at(91, 71) < 40 && at(208, 71) < 40 && at(91, 128) < 40 && at(208, 128) < 40, "the corners");
}

/// Most pictures are put on the window by a way of our own, four times as fast as tiny-skia's (24 Dec 2026: a picture moved
/// live on the projector): the same points, whatever its size, wherever it stands, and in a part of the window drawn again.
#[test]
fn a_picture_the_quick_way_is_the_same_picture() {
    use iced::Length;
    use iced::widget::{image, pin};
    // (soft shapes, no two rows or columns the same)
    let px: Vec<u8> = (0..61 * 97u32)
        .flat_map(|i| {
            let (x, y) = ((i % 97) as f32, (i / 97) as f32);
            let wave = |a: f32| ((a.sin() + 1.0) * 127.0) as u8;
            [wave(x / 9.0), wave(y / 7.0 + 1.0), wave((x + y) / 11.0), 255]
        })
        .collect();
    let handle = image::Handle::from_rgba(97, 61, px);
    let mut at_most = (0, 0);
    for (w, h, x, y) in [(97.0, 61.0, 40.0, 30.0), (97.0, 61.0, 40.3, 30.7), (300.0, 190.0, -50.0, -20.0), (301.7, 188.2, 13.4, 22.9), (31.0, 20.0, 60.5, 60.5), (900.0, 700.0, -400.0, -300.0), (240.0, 8.0, 10.0, 90.0)] {
        for nearest in [false, true] {
            // (0.999: not wholly there, so drawn as before)
            let view = |opacity: f32| -> Element<'static, (), Theme, iced::Renderer> {
                let filter = if nearest { image::FilterMethod::Nearest } else { image::FilterMethod::Linear };
                let pic = image(handle.clone()).width(w).height(h).content_fit(iced::ContentFit::Fill).filter_method(filter).opacity(opacity);
                container(pin(pic).x(x).y(y)).width(Length::Fill).height(Length::Fill).clip(true).into()
            };
            let (mut quick, mut slow) = (on_dark(Size::new(320.0, 210.0), 1.25), on_dark(Size::new(320.0, 210.0), 1.25));
            quick.frame(view(1.0), &[]);
            slow.frame(view(0.999), &[]);
            let (mut off, mut most) = (0, 0);
            for (p, q) in quick.px.pixels().iter().zip(slow.px.pixels()) {
                let d = p.red().abs_diff(q.red()).max(p.green().abs_diff(q.green())).max(p.blue().abs_diff(q.blue()));
                most = most.max(d);
                off += (d > 4) as usize;
            }
            at_most = (at_most.0.max(off), at_most.1.max(most));
            // (at the very edge of one of the picture's points the two may take its neighbour)
            let few = if nearest { quick.px.pixels().len() / 100 } else { 0 };
            assert!(off <= few, "{w} x {h} at {x}, {y}, nearest {nearest}: {off} points differ, by {most} at most, {:?}", window::differ(&quick.px, &slow.px, 1.0));
            assert_eq!(quick.left_behind(), None);
        }
    }
    println!("points that differ: {} at most, by {}", at_most.0, at_most.1);
}

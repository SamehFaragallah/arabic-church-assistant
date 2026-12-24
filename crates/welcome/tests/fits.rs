#![recursion_limit = "512"]
//! Every page of the welcome, the tutorial and the Soniox steps in every window it can be in, at every scale of Windows, in
//! English and in Arabic: nothing hangs out of its box or lies on its neighbour, and the page's button is always in view
//! (crates/settings/tests/common/fits.rs).
mod common;
#[path = "../../settings/tests/common/cam.rs"]
mod cam;
#[path = "../../settings/tests/common/fits.rs"]
mod fits;
use aca_ui::i18n::Lang;
use aca_welcome::{Act, Message, Page, Seen, StandIn, Welcome};
use common::*;
use iced::advanced::layout::Node;
use iced::widget::{Space, container};
use iced::{Element, Length, Rectangle, Size};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The page's buttons (44 px high), where they stand in the window.
fn buttons(n: &Node, x: f32, y: f32, out: &mut Vec<Rectangle>) {
    let b = n.bounds();
    let (x, y) = (x + b.x, y + b.y);
    if (b.height - 44.0).abs() < 1.0 && b.width > 60.0 && b.width < 400.0 {
        out.push(Rectangle { x, y, ..b });
    }
    n.children().iter().for_each(|c| buttons(c, x, y, out));
}

#[test]
fn every_window_and_scale_holds_all_of_it() {
    let _l = words_lock();
    aca_ui::fonts::load().expect("fonts");
    let r = fits::renderer();
    let s = stand("auto");
    let mut wrong: BTreeMap<String, usize> = BTreeMap::new();
    for (lang, l) in [(Lang::En, "en"), (Lang::Ar, "ar")] {
        let (mut w, t) = Welcome::replay(s.client(), Arc::new(StandIn::default()));
        run(&mut w, t);
        let mut acts = vec![Act::Pick(lang), Act::Go, Act::Go, Act::Go, Act::Go, Act::Guide(0)];
        acts.extend([Act::Go; 5]);
        for a in std::iter::once(None).chain(acts.into_iter().map(Some)) {
            if let Some(a) = a {
                send(&mut w, Message::Act(a));
            }
            for (ww, h) in fits::SIZES {
                for scale in fits::SCALES {
                    let size = Size::new(ww, h);
                    send(&mut w, Message::Seen(Seen::Scale(scale)));
                    let below: Element<'_, Message> = container(Space::new()).width(Length::Fill).height(Length::Fill).into();
                    let n = fits::laid_out(&r, w.over(below, |m| m), size);
                    let name = format!("{l} {ww}x{h} {:?}", w.page());
                    // (the page scrolls; a picture is cut at its bottom in a low window. The ✕ and the numbered discs hang over)
                    let f = fits::look(&n, &|b| b.width > 680.0 || (b.width - 229.5).abs() < 1.5, &|k| (k.width - 32.0).abs() < 1.1 && (k.height - 32.0).abs() < 1.1 || (k.width - 20.0).abs() < 1.1 && (k.height - 20.0).abs() < 1.1);
                    for x in f.wrong {
                        *wrong.entry(format!("{name}: {x}")).or_default() += 1;
                    }
                    if w.page() != Page::Language {
                        let mut b = Vec::new();
                        buttons(&n, 0.0, 0.0, &mut b);
                        if b.is_empty() || b.iter().any(|b| b.y < 0.0 || b.y + b.height > h || b.x < 0.0 || b.x + b.width > ww) {
                            *wrong.entry(format!("{name}: its button is not in view: {b:?}")).or_default() += 1;
                        }
                    }
                }
            }
        }
    }
    wrong.iter().take(80).for_each(|(k, n)| println!("WRONG {k} (at {n} scales)"));
    assert!(wrong.is_empty(), "{} things do not fit", wrong.len());
}

/// Two windows at once on two screens (the tutorial over the console, the Soniox steps over Settings), and a window that comes
/// onto a screen of another scale: each is drawn by its own scale, point for point as if it were alone and always there.
#[test]
fn each_window_goes_by_its_own_screen() {
    let _l = words_lock();
    aca_ui::fonts::load().expect("fonts");
    let s = stand("auto");
    let size = Size::new(1093.0, 555.0);
    let tutorial = |scale: f32| {
        let (mut w, t) = Welcome::replay(s.client(), Arc::new(StandIn::default()));
        run(&mut w, t);
        send(&mut w, Message::Seen(Seen::Scale(scale)));
        send(&mut w, Message::Act(Act::Pick(Lang::En)));
        send(&mut w, Message::Act(Act::Go));
        w
    };
    let steps = |scale: f32| {
        let (mut w, _) = Welcome::soniox(s.client(), Arc::new(StandIn::default()), Lang::Ar);
        send(&mut w, Message::Seen(Seen::Scale(scale)));
        send(&mut w, Message::Act(Act::Guide(3)));
        w
    };
    let up = |w: &'static Welcome| {
        let below: Element<'static, Message> = container(Space::new()).width(Length::Fill).height(Length::Fill).into();
        cam::Cam::new(size, Some("tiny-skia"), w.over(below, |m| m))
    };
    let keep = |w: Welcome| -> &'static Welcome { Box::leak(Box::new(w)) };
    let (a, b) = (keep(tutorial(1.5)), keep(steps(1.0)));
    let (alone_a, alone_b) = (up(a).shot(1.5).0, up(b).shot(1.0).0);
    let (mut ca, mut cb) = (up(a), up(b));
    for _ in 0..2 {
        assert!(ca.shot(1.5).0 == alone_a, "the tutorial at 150 % beside another window at 100 %");
        assert!(cb.shot(1.0).0 == alone_b, "the steps at 100 % beside another window at 150 %");
    }
    // moved to another screen, or its scale changed
    for (from, to) in [(1.0, 1.5), (1.5, 1.25), (1.25, 2.0), (2.0, 1.0), (1.0, 1.75), (1.75, 3.0)] {
        for make in [&tutorial as &dyn Fn(f32) -> Welcome, &steps] {
            let mut w = make(from);
            let _ = up(keep(make(from))).shot(from);
            send(&mut w, Message::Seen(Seen::Scale(to)));
            assert!(up(keep(w)).shot(to).0 == up(keep(make(to))).shot(to).0, "from {from} to {to}");
        }
    }
}

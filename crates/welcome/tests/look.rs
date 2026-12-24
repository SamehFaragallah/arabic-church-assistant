#![recursion_limit = "512"]
//! Pictures of the welcome beside the old page's (22 Dec 2026): see "The look beside the old page" in
//! crates/settings/NOTES.md. Ignored unless asked for.
//!   ACA_LOOK_OUT=<folder> [ACA_LOOK_ONLY=<part of a name>] cargo test --profile fast -p aca-welcome --test look -- --ignored
mod common;
#[path = "../../settings/tests/common/cam.rs"]
mod cam;
use aca_ui::i18n::Lang;
use aca_welcome::{Act, Message, StandIn, Welcome};
use common::*;
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::{Space, container};
use iced::{Element, Length, Point, Size};
use std::path::PathBuf;
use std::sync::Arc;

struct Out {
    dir: PathBuf,
    only: String,
    scale: f32,
    size: (f32, f32),
    backend: Option<String>,
}
impl Out {
    fn ask() -> Out {
        aca_ui::fonts::load().expect("fonts");
        let o = Out {
            dir: PathBuf::from(std::env::var("ACA_LOOK_OUT").expect("ACA_LOOK_OUT")),
            only: std::env::var("ACA_LOOK_ONLY").unwrap_or_default(),
            scale: std::env::var("ACA_LOOK_SCALE").ok().and_then(|v| v.parse().ok()).unwrap_or(1.5),
            size: std::env::var("ACA_LOOK_SIZE").ok().and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))).unwrap_or((1536.0, 821.0)),
            backend: std::env::var("ACA_LOOK_BACKEND").ok(),
        };
        std::fs::create_dir_all(&o.dir).unwrap();
        aca_welcome::set_scale(o.scale);
        o
    }
    fn shoot(&self, w: &Welcome, name: &str) {
        self.shoot_on(w, name, None)
    }
    /// …over a screen of one colour
    fn shoot_on(&self, w: &Welcome, name: &str, on: Option<iced::Color>) {
        if !name.contains(&self.only) {
            return;
        }
        let below: Element<'_, Message> = container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style { background: on.map(iced::Background::Color), ..Default::default() })
            .into();
        // (whole points of the screen high, as the browser's window was)
        let size = Size::new(self.size.0, (self.size.1 * self.scale).round() / self.scale);
        let mut c = cam::Cam::new(size, self.backend.as_deref(), w.over(below, |m| m));
        c.point(Point::new(-10.0, -10.0));
        let (px, pw, ph) = c.shot(self.scale);
        cam::write_png(&self.dir.join(format!("{name}.png")), &px, pw, ph);
        println!("new {name}");
    }
}
fn go(w: &mut Welcome, a: Act) {
    send(w, Message::Act(a));
}

#[test]
#[ignore]
fn pictures_beside_the_old_page() {
    let _l = words_lock();
    let o = Out::ask();
    for (lang, code) in [(Lang::En, "en"), (Lang::Ar, "ar")] {
        let s = stand("auto");
        let (mut w, _) = first(&s);
        if lang == Lang::En {
            o.shoot(&w, "w-01-language");
        }
        go(&mut w, Act::Pick(lang));
        o.shoot(&w, &format!("{code}-w-02-waiting"));
        for name in ["02-what", "03-search", "04-images", "05-remote", "06-help"] {
            if name != "02-what" {
                go(&mut w, Act::Go);
            }
            wait_out(&mut w);
            o.shoot(&w, &format!("{code}-w-{name}"));
        }
        go(&mut w, Act::Guide(0));
        for i in 0..6 {
            o.shoot(&w, &format!("{code}-w-{:02}-soniox-{}", 7 + i, i + 1));
            go(&mut w, Act::Go);
        }
        let shell = Arc::new(StandIn::default());
        let (mut r, t) = Welcome::replay(s.client(), shell.clone());
        run(&mut r, t);
        if lang == Lang::En {
            o.shoot(&r, "w-13-again-language");
        }
        go(&mut r, Act::Pick(lang));
        o.shoot(&r, &format!("{code}-w-14-again-what"));
        let (mut a, t) = Welcome::soniox(s.client(), shell, lang);
        run(&mut a, t);
        o.shoot(&a, &format!("{code}-w-15-alone-1"));
        for _ in 0..5 {
            go(&mut a, Act::Go);
        }
        o.shoot(&a, &format!("{code}-w-16-alone-6"));
    }
}

/// The pointer on each kind of button, the keyboard's ring on each, and the box's shadow
#[test]
#[ignore]
fn pictures_of_its_states() {
    let _l = words_lock();
    let o = Out::ask();
    let s = stand("auto");
    let shell = Arc::new(StandIn::default());
    let again = || {
        let (mut w, t) = Welcome::replay(s.client(), shell.clone());
        run(&mut w, t);
        w
    };
    let tab = |w: &mut Welcome, times: usize, shift: bool| {
        for _ in 0..times {
            let m = if shift { Modifiers::SHIFT } else { Modifiers::empty() };
            send(w, Message::Key(iced::window::Id::unique(), Key::Named(Named::Tab), m));
        }
    };
    for (lang, code) in [(Lang::En, "en"), (Lang::Ar, "ar")] {
        let help = || {
            let mut w = again();
            go(&mut w, Act::Pick(lang));
            (0..4).for_each(|_| go(&mut w, Act::Go));
            w
        };
        let steps = || {
            let mut w = help();
            go(&mut w, Act::Guide(0));
            w
        };
        let hover = |w: &mut Welcome, a: Act| {
            send(w, Message::Hover(a, true));
        };
        let mut w = again();
        go(&mut w, Act::Pick(lang));
        hover(&mut w, Act::Close);
        o.shoot(&w, &format!("{code}-x-01-hover-x"));
        let mut w = help();
        hover(&mut w, Act::Guide(0));
        o.shoot(&w, &format!("{code}-x-02-hover-soniox"));
        for (n, a) in [("03-hover-tour", Act::Tour), ("04-hover-site", Act::Site)] {
            let mut w = steps();
            hover(&mut w, a);
            o.shoot(&w, &format!("{code}-x-{n}"));
        }
        for (n, times) in [("05-tab-step", 4), ("06-tab-link", 9)] {
            let mut w = steps();
            tab(&mut w, times, false);
            o.shoot(&w, &format!("{code}-x-{n}"));
        }
        let mut w = steps();
        tab(&mut w, 1, false);
        tab(&mut w, 1, true);
        o.shoot(&w, &format!("{code}-x-07-tab-next"));
        let mut w = help();
        tab(&mut w, 1, true);
        o.shoot(&w, &format!("{code}-x-08-tab-soniox"));
    }
    let mut w = again();
    send(&mut w, Message::Hover(Act::Pick(Lang::Ar), true));
    o.shoot(&w, "x-09-hover-ar");
    let mut w = again();
    tab(&mut w, 1, false);
    o.shoot(&w, "x-10-tab-ar");
    o.shoot_on(&again(), "x-11-shadow", Some(iced::Color::WHITE));
}

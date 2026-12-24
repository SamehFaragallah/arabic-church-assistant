#![recursion_limit = "512"]
//! Settings in a window drawn by the processor (23 Dec 2026, the user's laptop: long prayers ran out of their boxes, white
//! dots over the tabs on the left). All of it is scrolled through, pointed at and typed in, and after every step the window
//! must be what it would be drawn from nothing.
mod common;
#[path = "../../ui/tests/common/window.rs"]
mod window;
use aca_client::Event;
use aca_settings::{Message, Seen, Settings};
use aca_ui::i18n::{Lang, set_lang};
use common::*;
use iced::Size;
use serde_json::json;
use window::{Window, moved, wheel};

/// The set prayers as the program has them (crates/quotes, `default_phrases`): all but one longer than their box.
fn prayers() -> serde_json::Value {
    json!({ "custom": false, "phrases": [
        { "text": "باسم الآب والابن والروح القدس الإله الواحد آمين", "action": "ignore" },
        { "text": "المجد للآب والابن والروح القدس الآن وكل أوان وإلى دهر الداهرين آمين", "action": "ignore" },
        { "text": "in the name of the Father and of the Son and of the Holy Spirit", "action": "ignore" },
        { "text": "glory be to the Father and to the Son and to the Holy Spirit", "action": "ignore" },
        { "text": "نعمة ربنا يسوع المسيح ومحبة الله الآب وشركة وعطية وموهبة الروح القدس تكون مع جميعكم", "action": "card", "ref": "2 Corinthians 13:14" },
        { "text": "تكون معكم وتدوم فيكم من الآن وإلى أبد الدهور وكل شعب الرب قال آمين", "action": "ignore" },
        { "text": "قدوس قدوس قدوس رب الجنود مجده ملء كل الأرض", "action": "card", "ref": "Isaiah 6:3" }
    ] })
}
fn listening() -> Event {
    Event {
        name: "speech".into(),
        data: json!({ "state": "listening", "ready": true, "device": "cpu", "where": "processor (SamehASR, 4-bit)", "speed": 0.27, "listening": true,
            "input": { "kind": "mic", "name": "" }, "inputState": { "kind": "mic", "ok": true, "raw": true, "name": "Windows default microphone" } }),
    }
}

fn through(lang: Lang, (w, h): (f32, f32), scale: f32) {
    let s = stand();
    s.answer("GET /api/phrases", 200, prayers());
    let _w = words_lock();
    aca_ui::fonts::load().expect("fonts");
    let (mut st, _) = boot(&s);
    set_lang(lang);
    let size = Size::new(w, h);
    let say = |st: &mut Settings, m: Vec<Message>| m.into_iter().for_each(|m| send(st, m));
    say(&mut st, vec![Message::Seen(Seen::Size(size)), Message::Seen(Seen::Scale(scale)), Message::Event(listening())]);
    let mut win = Window::new(size, scale, aca_ui::fonts::font(aca_ui::fonts::PLEX, 400), aca_ui::theme::theme(), aca_ui::theme::BG);
    let mut least = 1.0f32;
    let mut look = |st: &mut Settings, win: &mut Window, events: &[iced::Event], what: &str| {
        let said = win.frame(st.view(), events);
        least = least.min(win.drawn);
        if let Some((n, at)) = win.left_behind() {
            if let Ok(to) = std::env::var("ACA_LEFT") {
                window::save(&win.px, std::path::Path::new(&to));
            }
            panic!("{lang:?} {w}x{h} at {scale}: {n} points left behind in {at:?}, {what}");
        }
        say(st, said);
    };
    look(&mut st, &mut win, &[], "first");
    // (the middle of the settings: to their end and back; steps of no whole number of points)
    let mid = (w * 0.45, h * 0.6);
    let mut step = |st: &mut Settings, win: &mut Window, down: f32, n: usize| {
        for i in 0..n {
            look(st, win, &[moved(mid.0, mid.1), wheel(down)], &format!("{down} px at a time, the {i}th"));
        }
    };
    step(&mut st, &mut win, 313.0, 26);
    step(&mut st, &mut win, -411.0, 9);
    // the mouse over everything, a click on a tab
    for i in 0..14 {
        look(&mut st, &mut win, &[moved(20.0 + (i * 41) as f32 % w, 60.0 + (i * 67) as f32 % (h - 60.0))], "the mouse moves");
    }
    let press = |b: bool| {
        use iced::mouse::{Button::Left, Event as M};
        iced::Event::Mouse(if b { M::ButtonPressed(Left) } else { M::ButtonReleased(Left) })
    };
    look(&mut st, &mut win, &[moved(90.0, 200.0), press(true), press(false)], "a tab is pressed");
    // what changes by itself while it is open: the engine's words
    for i in 1..6 {
        let mut e = listening();
        e.data["speed"] = json!(0.1 * i as f64);
        say_event(&mut st, e);
        look(&mut st, &mut win, &[], "the engine's words change");
    }
    assert!(least < 0.5, "only what changed is drawn again: at least {least} of the window");
    set_lang(Lang::En);
}
fn say_event(st: &mut Settings, e: Event) {
    send(st, Message::Event(e));
}

/// How long a frame takes while Settings is scrolled (`--ignored --nocapture`, alone): on this PC; the user's laptop takes
/// four to five times as long.
#[test]
#[ignore = "a measurement"]
fn how_long_a_scroll_takes() {
    let s = stand();
    s.answer("GET /api/phrases", 200, prayers());
    let _w = words_lock();
    aca_ui::fonts::load().expect("fonts");
    let (mut st, _) = boot(&s);
    let size = Size::new(1253.0, 797.0);
    for m in [Message::Seen(Seen::Size(size)), Message::Seen(Seen::Scale(1.25)), Message::Event(listening())] {
        send(&mut st, m);
    }
    let mut win = Window::new(size, 1.25, aca_ui::fonts::font(aca_ui::fonts::PLEX, 400), aca_ui::theme::theme(), aca_ui::theme::BG);
    win.frame(st.view(), &[]);
    for down in [57.0, -57.0] {
        let (mut made, mut drawn, mut part) = (0.0, 0.0, 0.0);
        for _ in 0..120 {
            let said = win.frame(st.view(), &[moved(560.0, 480.0), wheel(down)]);
            said.into_iter().for_each(|m| drop(st.update(m)));
            (made, drawn, part) = (made + win.took.0, drawn + win.took.1, part + win.drawn);
        }
        println!("{down} px at a time: laid out in {:.1} ms, drawn in {:.1} ms ({:.0} % of the window)", made / 120.0, drawn / 120.0, part / 1.2);
    }
}

#[test]
fn the_users_window() {
    through(Lang::En, (1253.0, 797.0), 1.25);
}
#[test]
fn the_users_window_in_arabic() {
    through(Lang::Ar, (1253.0, 797.0), 1.25);
}
#[test]
fn a_small_window() {
    through(Lang::En, (860.0, 480.0), 1.75);
}
#[test]
fn a_large_window() {
    through(Lang::Ar, (1536.0, 824.0), 1.5);
}

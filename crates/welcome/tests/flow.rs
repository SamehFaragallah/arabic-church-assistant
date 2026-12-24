//! The pages in their order and what each choice saves, against a stand-in server on 127.0.0.1 (the old welcome.js
//! and app.js: the language at once with `uiLang`, `welcomeSeen: true` at the end of the first start, nothing else).
mod common;
use aca_ui::i18n::Lang;
use aca_welcome::{Act, Kind, Message, Outcome, Page, StandIn, Welcome, owed};
use common::*;
use iced::keyboard::{Key, Modifiers, key::Named};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn act(w: &mut Welcome, a: Act) -> Vec<Outcome> {
    send(w, Message::Act(a))
}
fn key(w: &mut Welcome, k: Named, shift: bool) -> Vec<Outcome> {
    send(w, Message::Key(iced::window::Id::unique(), Key::Named(k), if shift { Modifiers::SHIFT } else { Modifiers::empty() }))
}
fn posts(s: &Stand) -> Vec<serde_json::Value> {
    s.take().into_iter().filter(|r| r.0 == "POST").map(|r| json!([r.1, r.2])).collect()
}

#[test]
fn owed_only_while_the_settings_say_it_was_not_read() {
    assert!(owed(&json!({ "welcomeSeen": false })));
    assert!(!owed(&json!({ "welcomeSeen": true })));
    assert!(!owed(&json!({})));
    assert!(!owed(&json!(null)));
}

#[test]
fn the_first_start_in_its_order_and_what_it_saves() {
    let s = stand("auto");
    let (mut w, shell) = first(&s);
    // what starting asks: the speech model's state (the line about the model on this computer)
    assert_eq!(s.take().into_iter().map(|r| format!("{} {}", r.0, r.1)).collect::<Vec<_>>(), ["GET /api/model"]);
    assert_eq!((w.kind(), w.page(), w.lang()), (Kind::First, Page::Language, None));
    assert!(!w.closable());
    assert_eq!(w.acts(), [Act::Pick(Lang::En), Act::Pick(Lang::Ar)]);
    assert_eq!(w.focused(), Some(Act::Pick(Lang::En)));
    // it cannot be closed or skipped: Esc, a ✕ and Continue do nothing here
    assert!(key(&mut w, Named::Escape, false).is_empty());
    assert!(act(&mut w, Act::Close).is_empty());
    assert!(act(&mut w, Act::Go).is_empty());
    assert_eq!(w.page(), Page::Language);
    assert!(w.is_up());

    // Arabic: saved at once, and the first page of explanation waits 3 seconds
    assert!(act(&mut w, Act::Pick(Lang::Ar)).is_empty());
    assert_eq!(posts(&s), [json!(["/api/settings", { "uiLang": "ar" }])]);
    assert_eq!((w.page(), w.lang()), (Page::What, Some(Lang::Ar)));
    assert!(w.model_line(), "the model is here and Automatic listens: the page says so");
    assert_eq!(w.waiting(), 3);
    assert!(!w.acts().contains(&Act::Go));
    act(&mut w, Act::Go);
    assert_eq!(w.page(), Page::What, "Continue is off while it counts");
    send(&mut w, Message::Tick(Instant::now() + Duration::from_millis(1200)));
    assert_eq!(w.waiting(), 2);
    send(&mut w, Message::Tick(Instant::now() + Duration::from_millis(2100)));
    assert_eq!(w.waiting(), 1);
    wait_out(&mut w);
    assert_eq!(w.waiting(), 0);
    assert_eq!(w.focused(), Some(Act::Go), "the keyboard goes to Continue when it can be pressed");

    // the pages in their order, each waiting
    for want in [Page::Search, Page::Images, Page::Remote, Page::Help] {
        assert!(act(&mut w, Act::Go).is_empty());
        assert_eq!(w.page(), want);
        assert_eq!(w.waiting(), 3, "{want:?} waits");
        act(&mut w, Act::Go);
        assert_eq!(w.page(), want, "{want:?}: Continue off while it counts");
        wait_out(&mut w);
    }
    assert_eq!(w.acts(), [Act::Guide(0), Act::Go]);
    assert!(posts(&s).is_empty(), "nothing else is saved on the way");

    // Start: gone at once, and welcomeSeen saved
    let out = act(&mut w, Act::Go);
    assert_eq!(out, [Outcome::Done]);
    assert!(!w.is_up());
    assert_eq!(posts(&s), [json!(["/api/settings", { "welcomeSeen": true }])]);
    assert_eq!(w.saved(), [json!({ "uiLang": "ar" }), json!({ "welcomeSeen": true })]);
    // finished: nothing more happens
    assert!(act(&mut w, Act::Go).is_empty());
    assert!(key(&mut w, Named::Enter, false).is_empty());
    assert!(shell.calls().is_empty());
}

#[test]
fn english_and_the_soniox_steps_from_the_last_page() {
    let s = stand("local");
    let (mut w, shell) = first(&s);
    s.take();
    act(&mut w, Act::Pick(Lang::En));
    assert_eq!(posts(&s), [json!(["/api/settings", { "uiLang": "en" }])]);
    assert!(w.model_line(), "On this PC with the model here: said too");
    for _ in 0..4 {
        wait_out(&mut w);
        act(&mut w, Act::Go);
    }
    assert_eq!(w.page(), Page::Help);
    // the steps open from Help at once (no wait there)
    act(&mut w, Act::Guide(0));
    assert_eq!(w.page(), Page::Guide(0));
    assert_eq!(w.waiting(), 0);
    assert_eq!(w.acts(), [Act::Tour, Act::Guide(0), Act::Guide(1), Act::Guide(2), Act::Guide(3), Act::Guide(4), Act::Guide(5), Act::Write, Act::Site, Act::Go]);
    act(&mut w, Act::Site);
    assert_eq!(shell.calls(), ["open_external https://soniox.com"]);
    // Write to the developer: the tutorial stays; the program opens Settings at its form
    assert_eq!(act(&mut w, Act::Write), [Outcome::WriteToDeveloper]);
    assert!(w.is_up());
    // Next through the steps, Back, a step by its bar
    for i in 1..6 {
        act(&mut w, Act::Go);
        assert_eq!(w.page(), Page::Guide(i));
    }
    assert!(w.acts().contains(&Act::Prev) && !w.acts().contains(&Act::Site));
    act(&mut w, Act::Prev);
    assert_eq!(w.page(), Page::Guide(4));
    act(&mut w, Act::Guide(2));
    assert_eq!(w.page(), Page::Guide(2));
    act(&mut w, Act::Guide(5));
    // the last step's button: Back to the tutorial; Help comes back and Start does not wait (helpRead)
    act(&mut w, Act::Go);
    assert_eq!(w.page(), Page::Help);
    assert_eq!(w.waiting(), 0);
    // and Back to the tutorial at the top does the same
    act(&mut w, Act::Guide(3));
    act(&mut w, Act::Tour);
    assert_eq!(w.page(), Page::Help);
    assert_eq!(act(&mut w, Act::Go), [Outcome::Done]);
    assert_eq!(posts(&s), [json!(["/api/settings", { "welcomeSeen": true }])]);
}

#[test]
fn opened_again_it_has_a_close_and_does_not_wait() {
    let s = stand("soniox");
    let shell = Arc::new(StandIn::default());
    let (mut w, t) = Welcome::replay(s.client(), shell.clone());
    run(&mut w, t);
    s.take();
    assert_eq!(w.kind(), Kind::Replay);
    assert!(w.closable());
    assert_eq!(w.acts(), [Act::Close, Act::Pick(Lang::En), Act::Pick(Lang::Ar)]);
    act(&mut w, Act::Pick(Lang::En));
    assert!(!w.model_line(), "Soniox listens: no line about the model on this computer");
    for want in [Page::What, Page::Search, Page::Images, Page::Remote, Page::Help] {
        assert_eq!(w.page(), want);
        assert_eq!(w.waiting(), 0, "{want:?} does not wait");
        assert_eq!(w.acts().first(), Some(&Act::Close));
        if want != Page::Help {
            act(&mut w, Act::Go);
        }
    }
    // Esc closes it; nothing but the language was saved
    assert_eq!(key(&mut w, Named::Escape, false), [Outcome::Done]);
    assert!(!w.is_up());
    assert_eq!(posts(&s), [json!(["/api/settings", { "uiLang": "en" }])]);

    // the ✕ on its first page closes it too, and nothing is saved
    let (mut w, t) = Welcome::replay(s.client(), shell);
    run(&mut w, t);
    s.take();
    assert_eq!(act(&mut w, Act::Close), [Outcome::Done]);
    assert!(posts(&s).is_empty());
}

#[test]
fn the_soniox_steps_alone() {
    let s = stand("auto");
    let shell = Arc::new(StandIn::default());
    let (mut w, t) = Welcome::soniox(s.client(), shell.clone(), Lang::Ar);
    run(&mut w, t);
    assert_eq!((w.kind(), w.page(), w.lang()), (Kind::Soniox, Page::Guide(0), Some(Lang::Ar)));
    // no Back to the tutorial: a ✕ instead
    assert_eq!(w.acts()[..2], [Act::Close, Act::Guide(0)]);
    // Write to the developer: the steps close, and Settings opens its form
    assert_eq!(act(&mut w, Act::Write), [Outcome::Done, Outcome::WriteToDeveloper]);
    assert!(!w.is_up());

    let (mut w, t) = Welcome::soniox(s.client(), shell.clone(), Lang::En);
    run(&mut w, t);
    for _ in 0..5 {
        act(&mut w, Act::Go);
    }
    assert_eq!(w.page(), Page::Guide(5));
    assert!(act(&mut w, Act::Tour).is_empty(), "no tutorial to go back to");
    assert_eq!(act(&mut w, Act::Go), [Outcome::Done], "the last step's button is Done");
    // nothing asked of the server, nothing saved
    assert!(s.take().is_empty());
    assert!(shell.calls().is_empty());
}

#[test]
fn the_keyboard_stays_in_the_box() {
    let s = stand("auto");
    let (mut w, _) = first(&s);
    // Tab: English, Arabic, English again; Shift+Tab back; Enter picks
    assert_eq!(w.focused(), Some(Act::Pick(Lang::En)));
    key(&mut w, Named::Tab, false);
    assert_eq!(w.focused(), Some(Act::Pick(Lang::Ar)));
    key(&mut w, Named::Tab, false);
    assert_eq!(w.focused(), Some(Act::Pick(Lang::En)));
    key(&mut w, Named::Tab, true);
    assert_eq!(w.focused(), Some(Act::Pick(Lang::Ar)));
    key(&mut w, Named::Enter, false);
    assert_eq!((w.page(), w.lang()), (Page::What, Some(Lang::Ar)));
    // while it counts, Enter does nothing
    key(&mut w, Named::Enter, false);
    assert_eq!(w.page(), Page::What);
    wait_out(&mut w);
    key(&mut w, Named::Space, false);
    assert_eq!(w.page(), Page::Search);
    // keys of another window are not its own once it knows its window
    wait_out(&mut w);
    let mine = iced::window::Id::unique();
    w.in_window(mine);
    send(&mut w, Message::Key(iced::window::Id::unique(), Key::Named(Named::Enter), Modifiers::empty()));
    assert_eq!(w.page(), Page::Search);
    send(&mut w, Message::Key(mine, Key::Named(Named::Enter), Modifiers::empty()));
    assert_eq!(w.page(), Page::Images);
}

#[test]
fn a_setting_not_saved_is_said() {
    let s = stand("auto");
    s.answer("POST /api/settings", 500, json!({ "error": "The disk is full" }));
    let (mut w, _) = first(&s);
    let out = act(&mut w, Act::Pick(Lang::En));
    assert_eq!(out, [Outcome::NotSaved("The disk is full".into())]);
    assert_eq!(w.page(), Page::What, "it goes on");
}

#[test]
fn no_model_line_without_an_answer() {
    // /api/model failing: no line, and the welcome works
    let s = stand("auto");
    s.answer("GET /api/model", 500, json!({ "error": "busy" }));
    let (mut w, _) = first(&s);
    send(&mut w, Message::Act(Act::Pick(Lang::En)));
    assert!(!w.model_line());
    assert_eq!(w.page(), Page::What);
}

/// The gold ring round the button the keyboard is on, as the browser showed it (22 Dec 2026, tried on the old page with
/// real clicks: tests/look/ring.py of crates/settings)
#[test]
fn the_ring_shows_as_the_browser_showed_it() {
    // the first start: there at once, and it stays while the button that has it is the one clicked
    let s = stand("auto");
    let (mut w, _) = first(&s);
    assert!(w.ring_shows(), "English is lit");
    act(&mut w, Act::Pick(Lang::En));
    assert!(!w.ring_shows(), "Continue is off while it counts");
    for _ in 0..4 {
        wait_out(&mut w);
        assert!(w.ring_shows());
        act(&mut w, Act::Go);
    }
    wait_out(&mut w);
    // another button clicked: gone, and the next pages do not bring it back
    act(&mut w, Act::Guide(0));
    assert_eq!((w.focused(), w.ring_shows()), (Some(Act::Go), false));
    act(&mut w, Act::Go);
    assert!(!w.ring_shows());
    // a key brings it back
    key(&mut w, Named::Enter, false);
    assert_eq!((w.page(), w.ring_shows()), (Page::Guide(2), true));
    act(&mut w, Act::Site);
    act(&mut w, Act::Prev);
    assert!(!w.ring_shows());
    key(&mut w, Named::Tab, false);
    assert!(w.ring_shows());

    // Arabic picked: another button than the one that was lit
    let (mut w, _) = first(&s);
    act(&mut w, Act::Pick(Lang::Ar));
    wait_out(&mut w);
    assert_eq!((w.focused(), w.ring_shows()), (Some(Act::Go), false));

    // opened from Settings with a click: not there until a key is pressed
    let shell = Arc::new(StandIn::default());
    let (w, _) = Welcome::replay(s.client(), shell.clone());
    assert!(!w.ring_shows());
    let (mut w, _) = Welcome::soniox(s.client(), shell, Lang::En);
    assert_eq!((w.focused(), w.ring_shows()), (Some(Act::Go), false));
    key(&mut w, Named::Tab, true);
    assert!(w.ring_shows());
}

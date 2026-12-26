//! The small parts of the glue: what the 250 ms interval sets (the speech model's tuning, the slider), the cards that
//! go to noteCard, when the console is asked for ticks, the set prayers from the 'phrases' event.
mod common;
use aca_brain::{AutoBrain, Prebuilt};
use aca_console::Brain;
use aca_console::model::{Card, VRef};
use common::*;
use serde_json::json;

fn send<T: Send>() {}

#[test]
fn glue() {
    let mut c = Checks::default();
    send::<AutoBrain>();
    let b0 = AutoBrain::new(None);
    c.eq("no Bible yet: no ticks wanted", b0.ticks(), false);
    let mut k = Page::new(json!({}));
    c.eq("the Bible in: ticks wanted (director.tick once a second, the song clock every 250 ms)", k.b.ticks(), true);
    // the speech model in use: SongClock.tuning and Detector.tuning (app.js 2186-2187)
    k.b.speech_model("Sameh's AI Speech Model");
    let d = k.b.director.as_ref().map(|d| d.detector.opts.short_run_ms);
    c.eq("the model on this PC: short runs (6 s) and words lead the song clock", (d, k.b.song_clock.opts.words_led), (Some(6000.0), true));
    k.b.speech_model("Google (Chrome)");
    c.eq("… Google: neither, its words come 0.6 s late", (k.b.director.as_ref().map(|d| d.detector.opts.short_run_ms), k.b.song_clock.opts.words_led, k.b.song_clock.opts.lat), (Some(0.0), false, 0.6));
    // … known before the Bible (the 'speech' event before /api/bible/ar, as at the program's start), and another Arabic
    // Bible chosen later: the Detector made then has the tuning too (the page's interval tuned whatever detector there was)
    let w = &*WORLD;
    let mut b1 = AutoBrain::new(None).prebuilt(Prebuilt { quotes: w.qi.clone(), second: None, english: None });
    b1.speech_model("Sameh's AI Speech Model");
    b1.bible(w.ar.clone(), None);
    c.eq("the model known first: the Detector made after it has short runs", b1.director.as_ref().map(|d| d.detector.opts.short_run_ms), Some(6000.0));
    b1.bible(std::sync::Arc::new(bible("ar_svd.json")), None);
    c.eq("another Arabic Bible: its new Detector has them too", b1.director.as_ref().map(|d| d.detector.opts.short_run_ms), Some(6000.0));
    // the slider (songEarly): -2..4, 1 when not set, 0 when not a number
    for (v, want) in [(json!(9), 4.0), (json!(-5), -2.0), (json!(null), 1.0), (json!("abc"), 0.0), (json!("2"), 2.0), (json!(true), 1.0)] {
        k.b.settings(&desk_settings(json!({ "songEarly": v })));
        k.wait(0.25);
        c.eq(&format!("songEarly {v}"), k.b.song_clock.opts.early, want);
    }
    // catchQuotes from the menu reaches the detector at once
    k.b.settings(&desk_settings(json!({ "catchQuotes": false })));
    c.eq("catchQuotes off: detector.opts.quotes", k.b.director.as_ref().map(|d| d.detector.opts.quotes), Some(false));
    k.b.settings(&desk_settings(json!({})));
    // noteCard: a card made by hand is noted (the time of the last verse found); the rules' own were noted by them
    let t0 = k.b.director.as_ref().map(|d| d.last_verse_at).unwrap_or(0.0);
    k.wait(5.0);
    let r = VRef::new(43, 3, Some(16), None).lang("ar");
    let rules = Card { r: r.clone(), source: "quote".into(), auto: Some(false), label: r.label(), label_en: r.label_en(), ..Card::default() };
    k.b.note_card(&rules);
    c.eq("a card of the rules given back: not noted again", k.b.director.as_ref().map(|d| d.last_verse_at), Some(t0));
    let hand = Card { auto: None, source: "manual".into(), ..rules.clone() };
    k.b.note_card(&hand);
    c.eq("a card made by hand: noted", k.b.director.as_ref().map(|d| (d.last_verse_at, d.last_card.as_ref().map(|c| c.verse))), Some((k.ms(), Some(Some(16)))));
    // the set prayers from the 'phrases' event: a list replaces them (a prayer of this church is not a quote)
    let mut p = Page::new(json!({}));
    p.b.phrases(&json!([{ "name": "صلاة الكنيسة", "text": "لانه هكذا احب الله العالم حتى بذل ابنه الوحيد لكي لا يهلك كل من يؤمن به" }]));
    p.say("لانه هكذا احب الله العالم حتى بذل ابنه الوحيد لكي لا يهلك كل من يؤمن به", 2.0);
    c.ok("a set prayer of the church: not put up as a quote", p.shows.iter().all(|s| s.why != "auto-quote"));
    c.done("glue");
}

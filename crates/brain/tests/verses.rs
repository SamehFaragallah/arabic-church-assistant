//! The verse rules through the page's glue: the old app's fixtures (test/fixtures, copied into the director crate) fed
//! sentence by sentence to the brain, the screen's echo coming back from a stand-in server; the cards and screens that
//! come out are what the old checks expect of the Director (test/director.test.js, ported in crates/director).
mod common;
use aca_console::{Act, Brain};
use common::*;
use serde_json::json;

const JOHN: u8 = 43;
const PSALMS: u8 = 19;

#[test]
fn sermon_clips() {
    let mut c = Checks::default();
    let k = Page::replay("john4-elevenlabs.jsonl", json!({}), |_| {}); // John 4:3-17 read aloud; ElevenLabs Live
    c.eq(
        "John 4 reading (ElevenLabs): every verse from 3 to 17 goes up",
        k.covered(JOHN, 4).into_iter().filter(|&v| v <= 17).collect::<Vec<_>>(),
        range(3, 17),
    );
    c.ok("… most of them as the verse before ends", k.shows.iter().filter(|s| s.why == "end-of-verse").count() >= 10);
    c.ok("… and nothing but John 4", k.shows.iter().all(|s| s.r.book == JOHN && s.r.chapter == 4));
    // every verse put up also came back from the server, and the cards the rules made went to note_card
    c.ok("… the screen ends on a verse of John 4", k.screen["type"] == "show" && k.screen["ref"]["chapter"] == 4);
    let s = Page::replay("john4-local-sentences.jsonl", json!({}), |_| {});
    c.eq(
        "John 4 reading (model on this PC, sentences only): every verse from 3 to 17",
        s.covered(JOHN, 4).into_iter().filter(|&v| v <= 17).collect::<Vec<_>>(),
        range(3, 17),
    );
    let off = Page::replay("john4-elevenlabs.jsonl", json!({ "autoShow": false, "autoShowQuotes": false, "readAlong": false }), |_| {});
    c.eq("(the Automatic boxes off: nothing goes up)", off.shows.len(), 0);
    c.ok("… the verses are still found: cards", !off.cards.is_empty() && off.cards.iter().all(|x| x.auto == Some(false)));
    for (file, name) in [("habakkuk-psalm46-local.jsonl", "model on this PC"), ("habakkuk-psalm46-elevenlabs.jsonl", "ElevenLabs")] {
        let k = Page::replay(file, json!({}), |_| {}); // «ارجع معايا لحبقوك 3 17» … «مزمور 46 الله لنا ملجأ»
        let (hab, ps) = (k.at("Habakkuk 3:17"), k.at("Psalms 46:1"));
        c.ok(&format!("Habakkuk 3:17 as soon as it is announced ({name})"), hab.is_some_and(|h| h < 30.0));
        c.ok(&format!("Psalm 46:1 from its opening words ({name})"), ps.is_some_and(|p| p < 125.0));
        c.ok(&format!("… and no other book on the screen ({name})"), k.shows.iter().all(|s| [35, PSALMS].contains(&s.r.book)));
    }
    c.done("sermon clips");
}

#[test]
fn soniox_evenings() {
    let mut c = Checks::default();
    let lead = json!({ "readLead": 1 });
    let j = Page::replay("james2-soniox-live.jsonl", lead.clone(), |_| {});
    let q = j.shows.first().map(|s| (s.label.clone(), s.why.clone(), s.t < 1000.0 + 26.5));
    c.eq("a quote goes up while it is still being said (its sentence ended at 27.1 s)", q, Some(("James 2:16".to_string(), "auto-quote".to_string(), true)));
    c.eq("the chapter is followed to its last verse", j.covered(59, 2), range(16, 26));
    c.eq(
        "the last verse ended: the screen did not go on into the next chapter",
        j.shows.iter().filter(|s| s.t < 1000.0 + 112.0).last().map(|s| s.label.clone()),
        Some("James 2:26".to_string()),
    );
    let n = Page::replay("john3-soniox-live.jsonl", lead.clone(), |_| {});
    c.eq("said in two breaths: up before the sentence ended", n.shows.first().map(|s| (s.label.clone(), s.t < 1000.0 + 10.0)), Some(("John 3:16".to_string(), true)));
    c.eq("\"Next verse\" and the reading are followed", n.covered(JOHN, 3), range(16, 24));
    c.eq(
        // (no card either since 23 Dec 2026: the words said for it are as much the verse's on the screen)
        "a verse of the reading in other words does not pull the screen to Mark 1:14",
        (n.labels().contains(&"Mark 1:14".to_string()), n.last_label(), n.cards.iter().filter(|x| x.label_en == "Mark 1:14").count()),
        (false, Some("John 3:24".to_string()), 0),
    );
    let o = Page::replay("1john4-soniox-live.jsonl", lead, |k| k.show(vr(62, 4, 13), "operator"));
    c.eq(
        "a verse read to its end in another translation is not taken for \"he has stopped\"",
        (
            o.shows.iter().any(|s| s.why == "reading-stopped"),
            o.covered(62, 4).into_iter().filter(|&v| (13..=20).contains(&v)).collect::<Vec<_>>(),
            o.shows.last().is_some_and(|s| s.r.verse.unwrap_or(0) >= 20),
        ),
        (false, range(13, 20), true),
    );
    c.done("Soniox evenings");
}

/// how much of the time was the verse being read the one on the screen (truth: when each verse is read)
fn in_step(file: &str, over: serde_json::Value) -> (f64, f64, Page) {
    let k = Page::replay(&format!("{file}.jsonl"), over, |_| {});
    let text = std::fs::read_to_string(fixture(&format!("{file}.truth.json"))).unwrap_or_default();
    let truth: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap_or_default();
    let (mut n, mut on, mut ahead) = (0u64, 0u64, 0u64);
    for u in truth.iter().filter(|u| u.get("ref").and_then(|r| r.as_str()).is_some()) {
        let r: Vec<i64> = u["ref"].as_str().unwrap_or("").split(':').map(|x| x.parse().unwrap_or(0)).collect();
        let (b, ch, v) = (r[0], r[1], r[2]);
        let (start, end) = (u["start"].as_f64().unwrap_or(0.0), u["end"].as_f64().unwrap_or(0.0));
        let mut t = start;
        while t <= end {
            let s = k.shows.iter().take_while(|x| x.t - 1000.0 <= t).last();
            n += 1;
            if let Some(s) = s.filter(|s| s.r.book as i64 == b && s.r.chapter == ch) {
                let sv = s.r.verse.unwrap_or(0);
                if v >= sv && v <= s.r.end() {
                    on += 1;
                } else if sv > v {
                    ahead += 1;
                }
            }
            t += 0.1;
        }
    }
    ((100.0 * on as f64 / n.max(1) as f64).round(), (100.0 * ahead as f64 / n.max(1) as f64).round(), k)
}

#[test]
fn readings_in_step() {
    let mut c = Checks::default();
    let (on, ahead, k) = in_step("readings-local-live", json!({}));
    c.ok(&format!("six readings, spoken: the right verse is up 93% of the time or more ({on}%), ahead under 5% ({ahead}%)"), on >= 93.0 && ahead < 5.0);
    c.eq(
        "… John 3:6 and 3:4 never go up, and John 3:15 only in its own passage",
        k.labels().iter().filter(|l| ["John 3:6", "John 3:4", "John 3:15"].contains(&l.as_str())).count(),
        1,
    );
    let (jon, jahead, _) = in_step("john4-local-live", json!({}));
    c.ok(&format!("John 4 read in a sermon: the right verse up 88% of the time or more ({jon}%), ahead under 5% ({jahead}%)"), jon >= 88.0 && jahead < 5.0);
    let (eon, _, e) = in_step("ezekiel37-interpreted-live", json!({}));
    c.eq("an interpreted reading: every verse from 1 to 14 goes up", e.covered(26, 37), range(1, 14));
    c.ok(&format!("… the verse read is the one up 80% of the time or more ({eon}%)"), eon >= 80.0);
    c.done("readings in step");
}

#[test]
fn next_verse_hold_and_back() {
    let mut c = Checks::default();
    // "the next verse" after a verse put up by hand
    let mut k = Page::new(json!({}));
    k.show(vr(JOHN, 3, 16), "card");
    k.say("العدد اللي بعده", 3.0);
    c.eq("«العدد اللي بعده»: John 3:17 goes up", k.shows.last().map(|s| (s.label.clone(), s.why.clone())), Some(("John 3:17".to_string(), "spoken-next".to_string())));
    k.say("والعدد اللي قبله", 3.0);
    c.eq("… and «اللي قبله»: back to John 3:16", k.last_label(), Some("John 3:16".to_string()));
    // a reference said: up by itself, the card says so
    let mut r = Page::new(json!({}));
    r.say("افتحوا معايا رسالة رومية الاصحاح الثامن العدد الثامن والعشرين", 2.0);
    c.eq("a reference said goes up by itself", r.last_label(), Some("Romans 8:28".to_string()));
    c.eq("… its card went up", r.cards.last().map(|x| (x.label_en.clone(), x.source.clone(), x.auto)), Some(("Romans 8:28".to_string(), "reference".to_string(), Some(true))));
    // Hold: the card comes, the screen does not move, and the card says why
    let mut h = Page::new(json!({}));
    h.b.hold(true);
    h.say("افتحوا معايا رسالة رومية الاصحاح الثامن العدد الثامن والعشرين", 2.0);
    c.eq("Hold: nothing goes up", h.shows.len(), 0);
    c.eq("… the card is there, not up, held", h.cards.last().map(|x| (x.label_en.clone(), x.auto, x.held.is_some())), Some(("Romans 8:28".to_string(), Some(false), true)));
    h.b.hold(false);
    h.say("افتحوا معايا انجيل يوحنا الاصحاح الثالث العدد السادس عشر", 4.0);
    c.eq("Hold off again: the next reference goes up", h.last_label(), Some("John 3:16".to_string()));
    // Back: the verse the operator took off is not put straight back by the rules
    let mut b = Page::new(json!({}));
    b.say("افتحوا معايا انجيل يوحنا الاصحاح الثالث العدد السادس عشر", 2.0);
    c.eq("John 3:16 up", b.last_label(), Some("John 3:16".to_string()));
    b.set_screen(json!({ "type": "clear", "back": true, "by": "operator" }));
    let n0 = b.shows.len();
    b.say("لانه هكذا احب الله العالم حتى بذل ابنه الوحيد", 3.0);
    c.eq("Back pressed: the same verse quoted again a moment later stays a card", b.shows.len(), n0);
    c.done("next verse, Hold and Back");
}

#[test]
fn automatic_boxes_one_by_one() {
    let mut c = Checks::default();
    let reference = "افتحوا معايا رسالة رومية الاصحاح الثامن العدد الثامن والعشرين";
    let quote = "لانه هكذا احب الله العالم حتى بذل ابنه الوحيد لكي لا يهلك كل من يؤمن به";
    // all on
    let mut k = Page::new(json!({}));
    k.say(reference, 2.0);
    k.say(quote, 30.0);
    c.eq("all on: the reference and the quote go up", k.labels(), vec!["Romans 8:28".to_string(), "John 3:16".to_string()]);
    // Show references by themselves off
    let mut a = Page::new(json!({ "autoShow": false }));
    a.say(reference, 2.0);
    a.say(quote, 30.0);
    c.eq("autoShow off: the reference stays a card, the quote goes up", a.labels(), vec!["John 3:16".to_string()]);
    c.ok("… the reference's card: not up", a.cards.iter().any(|x| x.label_en == "Romans 8:28" && x.auto == Some(false)));
    // Show quotes by themselves off
    let mut q = Page::new(json!({ "autoShowQuotes": false }));
    q.say(reference, 2.0);
    q.say(quote, 30.0);
    c.eq("autoShowQuotes off: the reference goes up, the quote stays a card", q.labels(), vec!["Romans 8:28".to_string()]);
    c.ok("… the quote's card: not up", q.cards.iter().any(|x| x.label_en == "John 3:16" && x.auto == Some(false)));
    // Catch quotes off (the Automatic menu's box: detector.opts.quotes)
    let mut n = Page::new(json!({ "catchQuotes": false }));
    n.say(quote, 2.0);
    c.eq("catchQuotes off: no card for a quote", n.cards.iter().filter(|x| x.source == "quote").count(), 0);
    n.b.settings(&desk_settings(json!({ "catchQuotes": true })));
    n.say("وايضا مكتوب: لانه هكذا احب الله العالم حتى بذل ابنه الوحيد لكي لا يهلك كل من يؤمن به", 120.0);
    c.ok("… turned on again from the menu: the quote is caught", n.cards.iter().any(|x| x.source == "quote"));
    // Follow the reading off
    let mut r = Page::new(json!({ "readAlong": false, "autoShowQuotes": false }));
    r.show(vr(JOHN, 3, 16), "card");
    r.read("لانه هكذا احب الله العالم حتى بذل ابنه الوحيد لكي لا يهلك كل من يؤمن به بل تكون له الحياة الابدية", 0.3);
    r.say("لانه هكذا احب الله العالم حتى بذل ابنه الوحيد لكي لا يهلك كل من يؤمن به بل تكون له الحياة الابدية", 0.3);
    r.read("لانه لم يرسل الله ابنه الى العالم ليدين العالم بل ليخلص به العالم", 0.3);
    c.eq("readAlong off: the screen stays on John 3:16 while 3:17 is read", r.last_label(), Some("John 3:16".to_string()));
    let mut f = Page::new(json!({ "autoShowQuotes": false }));
    f.show(vr(JOHN, 3, 16), "card");
    f.read("لانه هكذا احب الله العالم حتى بذل ابنه الوحيد لكي لا يهلك كل من يؤمن به بل تكون له الحياة الابدية", 0.3);
    f.say("لانه هكذا احب الله العالم حتى بذل ابنه الوحيد لكي لا يهلك كل من يؤمن به بل تكون له الحياة الابدية", 0.3);
    f.read("لانه لم يرسل الله ابنه الى العالم ليدين العالم بل ليخلص به العالم", 0.3);
    c.eq("… readAlong on: it follows into John 3:17 (quotes not shown by themselves in both)", f.shows.last().map(|s| (s.label.clone(), s.why == "read-along" || s.why == "end-of-verse")), Some(("John 3:17".to_string(), true)));
    c.done("the Automatic boxes, one by one");
}

#[test]
fn a_picture_on_the_screen() {
    let mut c = Checks::default();
    for kind in ["image", "link"] {
        let mut k = Page::new(json!({}));
        k.set_screen(json!({ "type": kind, "image": { "name": "giving.png" }, "link": { "url": "http://x" }, "by": "operator" }));
        k.say("افتحوا معايا رسالة رومية الاصحاح الثامن العدد الثامن والعشرين", 2.0);
        k.say("لانه هكذا احب الله العالم حتى بذل ابنه الوحيد لكي لا يهلك كل من يؤمن به", 30.0);
        c.eq(&format!("a {kind} up: nothing goes up by itself over it"), k.shows.len(), 0);
        c.ok(&format!("… the cards still come ({kind})"), k.cards.len() >= 2 && k.cards.iter().all(|x| x.auto == Some(false)));
        k.show(vr(JOHN, 3, 16), "card");
        c.eq(&format!("… the operator can still put a verse up ({kind})"), k.last_label(), Some("John 3:16".to_string()));
    }
    c.done("a picture on the screen");
}

#[test]
fn indexes_not_ready_yet() {
    let mut c = Checks::default();
    // before the Bible: nothing heard, a verse put up by hand as the rules would
    let srv = Srv::default();
    let src: std::sync::Arc<dyn aca_brain::Source> = std::sync::Arc::new(srv);
    let mut b = aca_brain::AutoBrain::with_clock(Some(src), aca_brain::Clock::manual(1_000_000.0));
    let h = b.final_text("افتحوا معايا انجيل يوحنا الاصحاح الثالث العدد السادس عشر", false, None, 1_000_000.0);
    c.eq("no Bible yet: nothing found", (h.found.len(), h.acts.len()), (0, 0));
    c.eq("… a passage shown by hand: its first verse", b.show(&aca_console::model::VRef::new(43, 3, Some(1), Some(10)), "card").map(|r| (r.verse, r.verse_end)), Some((Some(1), None)));
    c.eq("… ready (nothing to prepare)", b.ready(), (true, true));
    // the real way: the Bible in, the indexes built in the background
    let mut k = Page::with(json!({}), Srv::default(), false);
    c.eq("Bible in, indexes building: not ready", k.b.ready(), (false, false));
    let quote = "لانه هكذا احب الله العالم حتى بذل ابنه الوحيد لكي لا يهلك كل من يؤمن به";
    k.say(quote, 1.0);
    c.eq("… a quote is not caught yet", k.cards.iter().filter(|x| x.source == "quote").count(), 0);
    k.say("افتحوا معايا رسالة رومية الاصحاح الثامن العدد الثامن والعشرين", 2.0);
    c.eq("… a reference needs no index: it goes up", k.last_label(), Some("Romans 8:28".to_string()));
    k.b.settle();
    c.eq("built: ready", k.b.ready(), (true, true));
    let asked = k.srv.asked.lock().map(|a| a.clone()).unwrap_or_default();
    c.eq(
        "… asked of the server: the set prayers, which translations, then each (loadEnglish)",
        asked,
        vec!["/api/phrases", "/api/status", "/api/bible/en?v=kjv", "/api/bible/en?v=bsb", "/api/bible/en?v=web", "/api/bible/en?v=asv"],
    );
    k.say(quote, 200.0);
    c.ok("… the quote is caught now", k.cards.iter().any(|x| x.source == "quote" && x.label_en == "John 3:16"));
    k.say("For God so loved the world that he gave his only begotten Son", 200.0);
    c.ok("… and an English one", k.cards.iter().any(|x| x.label_en == "John 3:16" && x.r.lang.as_deref() == Some("en")));
    // a PC with only the KJV: the English asked for again 2 minutes later, once
    let mut o = Page::with(json!({}), Srv { english: vec!["kjv"], ..Srv::default() }, false);
    o.b.settle();
    let n0 = o.srv.asked.lock().map(|a| a.len()).unwrap_or(0);
    o.wait(121.0);
    o.b.settle();
    o.wait(200.0);
    o.b.settle();
    let a = o.srv.asked.lock().map(|a| a[n0..].to_vec()).unwrap_or_default();
    c.eq("only the KJV here: asked again once, 2 minutes on", a, vec!["/api/status", "/api/bible/en?v=kjv"]);
    let _ = Act::Warm(vr(1, 1, 1), false);
    c.done("indexes not ready yet");
}

#![recursion_limit = "512"]
//! Every state of Settings in every window it can be in, at every scale of Windows, in English and in Arabic: nothing hangs
//! out of its box or lies on its neighbour (tests/common/fits.rs).
mod common;
#[path = "common/cam.rs"]
mod cam;
#[path = "common/fits.rs"]
mod fits;
use aca_client::Event;
use aca_settings::{Message, Seen, Settings};
use aca_ui::i18n::{Lang, set_lang};
use common::*;
use iced::Size;
use serde_json::json;
use std::collections::BTreeMap;

fn states(st: &mut Settings, name: &str) {
    match name {
        "soniox" => {
            send(st, Message::Choose("speechProvider", "soniox".into()));
            send(st, Message::Seen(Seen::Size(Size::new(1280.0, 900.0))));
        }
        "everything open" => {
            send(st, Message::Choose("speechProvider", "local".into()));
            send(st, Message::EngLog);
            send(st, Message::EnPick);
            send(st, Message::FbOpen);
            send(st, Message::TunnelToggle(true));
            send(st, Message::PhoneMic);
            send(st, Message::Event(Event { name: "speech".into(), data: json!({ "state": "listening", "ready": true, "inputState": { "kind": "mic", "ok": true, "raw": false, "name": "Microphone Array (Intel® Smart Sound Technology for Digital Microphones)" } }) }));
        }
        "a banner and a search" => send(st, Message::Search("the".into())),
        "a question" => send(st, Message::PhReset),
        _ => {}
    }
}

#[test]
fn every_window_and_scale_holds_all_of_it() {
    let s = stand();
    s.answer("POST /api/mic/link", 200, json!({ "state": "on", "message": "", "url": "https://quiet-river.trycloudflare.com/mic#abcdefghijklmnop", "phone": false }));
    let _w = words_lock();
    aca_ui::fonts::load().expect("fonts");
    let r = fits::renderer();
    let mut wrong: BTreeMap<String, usize> = BTreeMap::new();
    let mut cut: BTreeMap<String, usize> = BTreeMap::new();
    for (lang, l) in [(Lang::En, "en"), (Lang::Ar, "ar")] {
        for state in ["", "soniox", "everything open", "a banner and a search", "a question"] {
            let (mut st, _) = boot(&s);
            set_lang(lang);
            states(&mut st, state);
            for (w, h) in fits::SIZES {
                for scale in fits::SCALES {
                    let size = Size::new(w, h);
                    send(&mut st, Message::Seen(Seen::Size(size)));
                    send(&mut st, Message::Seen(Seen::Scale(scale)));
                    let n = fits::laid_out(&r, st.view(), size);
                    // (the columns, the rail, the list of translations and the log scroll)
                    let f = fits::look(&n, &|b| b.height > 100.0 && (b.height > h - 80.0 || (b.height - 320.0).abs() < 4.0 || (b.height - 220.0).abs() < 30.0), &|_| false);
                    for x in f.wrong {
                        *wrong.entry(format!("{l} {w}x{h} {state}: {x}")).or_default() += 1;
                    }
                    for c in f.cut {
                        *cut.entry(format!("{l} {w}x{h} {state}: cut in {:.0} px at {:.0},{:.0}", c.width, c.x, c.y)).or_default() += 1;
                    }
                }
            }
        }
    }
    set_lang(Lang::En);
    if std::env::var("ACA_FITS").is_ok() {
        cut.iter().for_each(|(k, n)| println!("CUT {k} ({n})"));
    }
    wrong.iter().take(400).for_each(|(k, n)| println!("WRONG {k} (at {n} scales)"));
    assert!(wrong.is_empty(), "{} things do not fit", wrong.len());
}

/// The window comes onto a screen of another scale, or is made narrower or wider while it is open: it is then drawn point for
/// point as one that was always so.
#[test]
fn a_changed_scale_or_size_leaves_nothing_behind() {
    let s = stand();
    let _w = words_lock();
    aca_ui::fonts::load().expect("fonts");
    let shot = |st: &Settings, size: Size, scale: f32| cam::Cam::new(size, Some("tiny-skia"), st.view()).shot(scale).0;
    let set = |st: &mut Settings, size: Size, scale: f32| {
        send(st, Message::Seen(Seen::Size(size)));
        send(st, Message::Seen(Seen::Scale(scale)));
    };
    let (mut st, _) = boot(&s);
    let wins = [((1280.0, 650.0), 1.0), ((1280.0, 650.0), 1.5), ((960.0, 500.0), 1.5), ((960.0, 500.0), 2.0), ((860.0, 480.0), 1.25), ((1097.0, 565.0), 1.75), ((1280.0, 650.0), 1.0)];
    for ((w, h), scale) in wins {
        let size = Size::new(w, h);
        set(&mut st, size, scale);
        let (mut new, _) = boot(&s);
        set(&mut new, size, scale);
        assert!(shot(&st, size, scale) == shot(&new, size, scale), "{w}x{h} at {scale}");
    }
}

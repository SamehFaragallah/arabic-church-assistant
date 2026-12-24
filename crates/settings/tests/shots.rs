#![recursion_limit = "512"]
//! Pictures of each part in English and in Arabic, drawn by iced_test's simulator with no window (tests/shots/,
//! 1280x800), and the rows table written into NOTES.md.
mod common;
#[path = "common/cam.rs"]
mod cam;
use aca_client::Event;
use aca_settings::{Message, MAIN_PARTS, rows};
use common::*;
use serde_json::json;
use std::path::PathBuf;

fn shots_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("shots")
}

/// The simulator draws at twice the size: read its PNG back and halve it (2x2 averaged) to 1280x800.
fn halve(from: &std::path::Path, to: &std::path::Path) {
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(from).unwrap()));
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let (w, h) = (info.width as usize, info.height as usize);
    let (nw, nh) = (w / 2, h / 2);
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            for c in 0..4 {
                let px = |dx: usize, dy: usize| buf[((2 * y + dy) * w + 2 * x + dx) * 4 + c] as u32;
                out[(y * nw + x) * 4 + c] = ((px(0, 0) + px(1, 0) + px(0, 1) + px(1, 1) + 2) / 4) as u8;
            }
        }
    }
    let file = std::fs::File::create(to).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), nw as u32, nh as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_compression(png::Compression::High);
    let mut wr = enc.write_header().unwrap();
    wr.write_image_data(&out).unwrap();
}

#[test]
fn pictures_of_each_part_in_english_and_arabic() {
    let _w = words_lock();
    aca_ui::fonts::load().expect("fonts");
    let tmp = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("settings-shots");
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::create_dir_all(shots_dir()).unwrap();
    let sides = ["preview", "feedback", "remote", "viewer", "preview", "preview", "remote", "viewer"];
    for lang in ["en", "ar"] {
        let mut d = defaults();
        d["uiLang"] = json!(lang);
        d["cardOnly"] = json!(["43:3:16"]);
        let s = stand_with(d);
        let (mut st, _) = boot(&s);
        // what the page showed live: playlists, the tunnel on (its QR), the log open, a level on the microphone
        send(&mut st, Message::Event(Event { name: "videos".into(), data: json!({ "playlists": [
            { "id": "PL1", "title": "ترانيم الكنيسة", "videos": [1, 2, 3, 4], "fetchedAt": 1766300000000u64 },
            { "id": "PL2", "title": "Worship songs", "videos": [1, 2], "partial": true, "error": "YouTube did not answer" }
        ] }) }));
        send(&mut st, Message::TunnelToggle(true));
        send(&mut st, Message::EngLog);
        send(&mut st, Message::Event(Event { name: "level".into(), data: json!({ "db": -20, "speech": 1 }) }));
        send(&mut st, Message::Tick);
        if lang == "ar" {
            send(&mut st, Message::FbOpen);
        }
        for (i, main) in MAIN_PARTS.iter().enumerate() {
            let side = sides[i];
            // (the tabs of the parts in view lit, as scrolling there lights them)
            send(&mut st, Message::Tab(main));
            send(&mut st, Message::Tab(side));
            let settings = iced::Settings { default_font: aca_ui::fonts::font(aca_ui::fonts::PLEX, 400), default_text_size: 13.into(), ..Default::default() };
            let mut sim = iced_test::Simulator::with_size(settings, (1280.0, 800.0), st.view_at(main, side));
            let snap = sim.snapshot(&aca_ui::theme::theme()).expect("a picture");
            let raw = tmp.join(format!("{lang}-{main}.png"));
            // (matches_image writes the picture when there is none: <name>-<renderer>.png)
            for e in std::fs::read_dir(&tmp).unwrap().flatten() {
                if e.file_name().to_string_lossy().starts_with(&format!("{lang}-{main}-")) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            assert!(snap.matches_image(&raw).unwrap());
            let made = std::fs::read_dir(&tmp)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&format!("{lang}-{main}-"))))
                .expect("the picture");
            halve(&made, &shots_dir().join(format!("{lang}-{}-{main}.png", i + 1)));
        }
    }
    aca_ui::i18n::set_lang(aca_ui::i18n::Lang::En);
}

#[test]
fn the_rows_table_in_notes() {
    let mut t = String::from("| Part | Row (i18n key) | Setting | Control | Shown | Sends |\n|---|---|---|---|---|---|\n");
    for r in rows() {
        let esc = |s: &str| s.replace('|', "\\|");
        t += &format!("| {} | {} | {} | {} | {} | {} |\n", r.part, esc(r.label), esc(r.key), esc(r.control), esc(r.shown), esc(r.sends));
    }
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("NOTES.md");
    // (the notes are not in the repository)
    let Ok(read) = std::fs::read_to_string(&p) else { return };
    // (a file saved with Windows' line ends once got the table again at each run)
    let notes = read.replace("\r\n", "\n");
    let (a, b) = ("<!-- rows -->\n", "<!-- /rows -->");
    let new = match (notes.find(a), notes.find(b)) {
        (Some(i), Some(j)) if j > i => format!("{}{a}{t}{}", &notes[..i], &notes[j..]),
        _ => format!("{notes}\n## Every row\n{a}{t}{b}\n"),
    };
    if new != read {
        std::fs::write(&p, new).unwrap();
    }
}

/// The ✕ in the search box (the browser's own of a search box): there only when something is typed, and it clears it
#[test]
fn the_search_box_is_cleared_with_the_mouse() {
    let s = stand();
    let _w = words_lock();
    aca_ui::fonts::load().expect("fonts");
    let (mut st, _) = boot(&s);
    let press = |st: &aca_settings::Settings| -> Vec<Message> {
        let mut c = cam::Cam::new(iced::Size::new(1424.0, 971.0), Some("tiny-skia"), st.view());
        c.point(iced::Point::new(897.0, 40.0));
        c.click();
        std::mem::take(&mut c.messages)
    };
    assert!(!press(&st).iter().any(|m| matches!(m, Message::SearchEscape)), "nothing to clear");
    send(&mut st, Message::Search("phone".into()));
    let m = press(&st);
    assert!(m.iter().any(|m| matches!(m, Message::SearchEscape)), "{m:?}");
    send(&mut st, Message::SearchEscape);
    assert!(!press(&st).iter().any(|m| matches!(m, Message::SearchEscape)));
}

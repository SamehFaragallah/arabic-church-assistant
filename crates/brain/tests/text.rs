//! The brain's own Arabic words (21 Dec 2026): src/lib.rs had them saved as UTF-8 twice («كلمه ولحن» was
//! "ÙÙÙÙ ÙÙØ­Ù", the phone's «ترنيمة» cue likewise), so a song's YouTube search asked for junk and a hymn asked for
//! on the phone lost its cue word.
mod common;

use aca_console::model::Vid;
use aca_console::{Act, Brain};
use common::*;
use serde_json::json;

/// letters of the Arabic block and spaces only
fn arabic_words(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().all(|c| c == ' ' || ('\u{0621}'..='\u{064A}').contains(&c))
}

#[test]
fn kalima_is_arabic() {
    assert!(arabic_words(aca_brain::KALIMA), "KALIMA is {:?}", aca_brain::KALIMA);
    assert_eq!(aca_brain::KALIMA, "كلمه ولحن");
}

#[test]
fn no_text_saved_twice_as_utf8() {
    // a character of U+00C2..U+00EF followed by one of U+0080..U+00BF is what UTF-8 read as Latin-1 looks like
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut bad = vec![];
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
        for (n, line) in text.lines().enumerate() {
            let cs: Vec<char> = line.chars().collect();
            if cs.windows(2).any(|w| ('\u{00C2}'..='\u{00EF}').contains(&w[0]) && ('\u{0080}'..='\u{00BF}').contains(&w[1])) {
                bad.push(format!("{}:{}", e.file_name().to_string_lossy(), n + 1));
            }
        }
    }
    assert!(bad.is_empty(), "text saved as UTF-8 twice: {bad:?}");
}

/// the phone's typed or spoken hymn title is read after «ترنيمة», as app.js 3086 did: a title of our playlists is
/// found as named (cued), and its card's note quotes what was heard with real quotation marks
#[test]
fn phone_hymn_is_cued() {
    let mut k = Page::new(json!({}));
    let ours: Vec<Vid> = [("qaVid00001", "سلامك فاق العقول - موسيقى وكلمات"), ("qaVid00002", "يا راويني يا يسوع بحنانك")]
        .iter()
        .filter_map(|(id, t)| Vid::from_json(&json!({ "id": id, "title": t, "playlist": "QA" })))
        .collect();
    k.b.playlists(&ours);
    k.b.settle();
    let v = k.b.voice_video("سلامك فاق العقول");
    assert_eq!(v.map(|v| v.id), Some("qaVid00001".to_string()));
    let acts = k.b.tick(1000.0);
    let card = acts.iter().find_map(|a| if let Act::VideoCard(c) = a { Some(c.clone()) } else { None });
    let Some(card) = card else { panic!("no video card") };
    assert_eq!(card["cued"], json!(true), "{card}");
    let note = card["note"].as_str().unwrap_or("");
    assert!(note.starts_with("Heard: “") && note.contains("”"), "{note}");
}

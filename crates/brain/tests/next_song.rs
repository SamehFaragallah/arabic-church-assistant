//! One song straight after another (26 Dec 2026, the user: "Find song while text is being written, even if currently singing a
//! different song, because with a live singer, they usually go straight from one song to another"): the next one's card while
//! its first line is still being sung, with the song before on the screen; its slides stay as they are. The words as a live
//! singer was heard.
mod common;
use aca_console::{Act, Brain};
use common::*;
use serde_json::{Value, json};

const KING: i64 = 117; // «ملك الملوك وجلالك»
const RISE: i64 = 794; // «لينا حق نقوم»
const FILL: i64 = 5; // «أنا هاملا الكون ترنيم» (its number: `id`)

fn page(over: Value) -> Page {
    let mut k = Page::new(over);
    k.b.lyrics(SONGS.lyrics.clone(), SONGS.slides.clone(), &SONGS.passes);
    k.b.settle();
    k
}
fn id(title: &str) -> i64 {
    SONGS.lyrics.songs.iter().find(|s| s.title == title).map_or(0, |s| s.id)
}
/// the song cards so far: "title", or "title again"
fn cards(k: &Page) -> Vec<String> {
    let title = |v: &Value| v["song"]["title"].as_str().unwrap_or("").to_string();
    k.song_cards().iter().filter_map(|v| match v["op"].as_str() {
        Some("new") => Some(title(v)),
        Some("again") => Some(title(v) + " again"),
        _ => None,
    }).collect()
}
/// the band plays, and a song's words are put on the screen
fn on_the_screen(song: i64) -> Page {
    let mut k = page(json!({ "songFollow": true }));
    k.band = Some(0.9);
    k.wait(4.0);
    let s = k.slide_screen(song, 0, "operator");
    k.set_screen(s);
    k
}
/// a line sung, a word a second, the preview of each; the last one stays a moment
fn sing(k: &mut Page, words: &str) {
    k.read(words, 1.0);
    k.hear(words, 1.0);
}
fn slides(k: &Page) -> usize {
    k.acts.iter().filter(|a| matches!(a, Act::Slide { .. })).count()
}

#[test]
fn the_next_song_with_one_on_the_screen() {
    let mut k = on_the_screen(KING);
    sing(&mut k, "ملك الملوك وجلالك مال الوجود حوالينا");
    k.say("ملك الملوك وجلالك مال الوجود حوالينا.", 0.5);
    assert_eq!(cards(&k), [] as [&str; 0], "the song on the screen makes no card");
    let (n, at) = (slides(&k), k.b.song_up().map(|s| (s.id, s.slide)));
    // no pause and no announcement: the next one's first line, four words of it
    sing(&mut k, "ولينا حق نقوم نقوم نرنم");
    assert_eq!(cards(&k), ["لينا حق نقوم"], "before its sentence ends");
    assert_eq!((slides(&k), k.b.song_up().map(|s| (s.id, s.slide))), (n, at), "the slides stay where they are");
    // its finished sentence makes no second one
    k.say("ولينا حق نقوم نقوم نرنم لك لينا حق اليوم.", 0.5);
    assert_eq!(cards(&k), ["لينا حق نقوم"]);
}

#[test]
fn a_song_sung_again_comes_back_to_the_top() {
    let mut k = page(json!({}));
    k.band = Some(0.9);
    k.wait(4.0);
    sing(&mut k, "ملك الملوك وجلالك مال الوجود حوالينا");
    k.say("ملك الملوك وجلالك مال الوجود حوالينا.", 0.5);
    sing(&mut k, "ولينا حق نقوم نقوم نرنم");
    k.say("ولينا حق نقوم نقوم نرنم لك.", 0.5);
    k.wait(31.0);
    sing(&mut k, "وجبال بتدوب قدامك اسمك عالي يا فادينا");
    assert_eq!(cards(&k), ["ملك الملوك وجلالك", "لينا حق نقوم", "ملك الملوك وجلالك again"]);
}

#[test]
fn two_songs_with_the_same_line() {
    // («من حقي أهتف وأغني» begins two of them: both have a card, once)
    let mut k = page(json!({}));
    k.band = Some(0.9);
    k.wait(4.0);
    sing(&mut k, "من حقي أهتف وأغني");
    let c = cards(&k);
    assert!(c.len() == 2 && c.contains(&"سدد ديني".to_string()) && c.contains(&"شايل الشيله يسوع عني".to_string()), "{c:?}");
    sing(&mut k, "من حقي أهتف وأغني صنعت الشر وعفا عني");
    assert!(!cards(&k).iter().skip(2).any(|x| !x.starts_with("سدد ديني")), "{:?}", cards(&k));
}

#[test]
fn talk_and_a_misheard_line() {
    // the song on the screen, its line heard badly, and what a leader says between two lines
    let mut k = on_the_screen(RISE);
    for x in ["لينا حد نقوم نقوم نقوم ونجنب لك", "ميلنا كغنم فضل الله حط عليه", "يلا نسمعكم كلكم مع بعض"] {
        sing(&mut k, x);
        k.say(x, 0.5);
    }
    assert_eq!(cards(&k), [] as [&str; 0]);
    // no music, nothing on the screen: four words that are a song's line too are not enough before the sentence ends
    let mut k = page(json!({}));
    sing(&mut k, "وانا بقول لكم ملك الملوك وجلالك");
    assert_eq!(cards(&k), [] as [&str; 0]);
}

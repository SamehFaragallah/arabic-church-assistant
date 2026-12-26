//! A reference on the screen while its sentence is still being said (26 Dec 2026, the user: "if a verse reference is found
//! mentioned before the sentence ends, show it"): one card for it, up as soon as it is certain, and the finished sentence
//! changes nothing.
mod common;
use common::Desk;
use serde_json::json;

fn desk() -> Desk {
    Desk::new(json!({}))
}

#[test]
fn up_before_the_sentence_ends_with_one_card() {
    let mut k = desk();
    for x in ["عشان كده في يوحنا 14:27", "عشان كده في يوحنا 14:27 بيقول"] {
        k.hear(x, 1.0);
    }
    assert_eq!(k.labels(), ["John 14:27"]);
    k.say("عشان كده في يوحنا 14:27 بيقول لهم ايه", 1.0);
    assert_eq!((k.labels(), k.cards.len()), (vec!["John 14:27".to_string()], 1), "one card, once on the screen");
    // the number went on: the right verse at once, in place of the other
    let mut k = desk();
    for x in ["نقرا رومية 8:1", "نقرا رومية 8:1", "نقرا رومية 8:31"] {
        k.hear(x, 1.0);
    }
    assert_eq!(k.labels(), ["Romans 8:1", "Romans 8:31"]);
}

#[test]
fn taken_off_the_screen_it_stays_off() {
    // the operator takes it off while the sentence goes on
    let mut k = desk();
    for x in ["في يوحنا 14:27 بيقول", "في يوحنا 14:27 بيقول لهم"] {
        k.hear(x, 1.0);
    }
    assert_eq!(k.labels(), ["John 14:27"]);
    k.d.on_screen("clear", None, false);
    for i in 0..10 {
        k.hear(&format!("في يوحنا 14:27 بيقول لهم كلام كتير {}", "وبعدين ".repeat(i)), 1.0);
    }
    k.say("في يوحنا 14:27 بيقول لهم كلام كتير وبعدين", 1.0);
    assert_eq!(k.labels(), ["John 14:27"]);
    // «the next one, 3:17»: the one that was named, and not the one after it
    let mut k = desk();
    k.say("يوحنا 3 16", 1.0);
    for x in ["الآية اللي بعدها يوحنا 3 17 يا اخوه", "الآية اللي بعدها يوحنا 3 17 يا اخوه اسمعوا"] {
        k.hear(x, 1.0);
    }
    k.say("الآية اللي بعدها يوحنا 3 17 يا اخوه اسمعوا", 1.0);
    assert_eq!(k.labels(), ["John 3:16", "John 3:17"]);
}

#[test]
fn one_number_for_chapter_and_verse() {
    // «رومية 51», no such chapter: a card, and on the screen with the verse's own words
    let mut k = desk();
    k.say("نقرا في رومية 51 يا اخوه", 1.0);
    assert_eq!((k.labels().len(), k.cards.len()), (0, 1));
    k.say("رومية 51 اذ قد تبررنا", 12.0);
    assert_eq!(k.labels(), ["Romans 5:1"]);
}

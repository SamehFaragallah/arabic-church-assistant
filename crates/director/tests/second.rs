//! The second look (aca-quotes' second.rs) among the screen rules, 26 Dec 2026: a card for a verse the other rules did not find, none for talk that shares a
//! few words with one, and a place whose book was not understood. Each with the second look and without it.
mod common;
use aca_quotes::SecondLook;
use common::{Desk, WORLD};
use serde_json::json;
use std::sync::{Arc, LazyLock};

static SECOND: LazyLock<Arc<SecondLook>> = LazyLock::new(|| Arc::new(SecondLook::new(&WORLD.ar)));

fn desk(with: bool) -> Desk {
    let mut k = Desk::new(json!({}));
    if with {
        k.d.detector.set_second_look(SECOND.clone());
    }
    k
}
/// the cards of these sentences ("Psalms 147:3", "+" when it went up by itself) and what went up, without the second look and with it
fn both(lines: &[&str]) -> [(Vec<String>, Vec<String>); 2] {
    [false, true].map(|with| {
        let mut k = desk(with);
        for x in lines {
            k.say(x, 6.0);
        }
        (k.cards.iter().map(|c| format!("{}{}", c.label, if c.auto { "+" } else { "" })).collect(), k.labels())
    })
}
fn none() -> Vec<String> {
    Vec::new()
}

#[test]
fn a_verse_nothing_else_found() {
    // three words of Psalm 147:3, one of them heard differently
    let [without, with] = both(&["الرب يشفي المنكسرين القلوب النهارده"]);
    assert_eq!((without, with), ((none(), none()), (vec!["Psalms 147:3".to_string()], none())), "a card, not on the screen");
    // everyday talk: nothing, either way
    for x in ["هنتقابل الساعة 9:30 الصبح ان شاء الله", "كل واحد فيكم ياخد معاه خبز ومية ويمشي في الطريق", "وبعدين قام وراح الى بيته ومعاه الرجال كلهم في الليل"] {
        assert_eq!(both(&[x]), [(none(), none()), (none(), none())], "{x}");
    }
}

#[test]
fn certain_a_moment_later_it_goes_up_with_no_second_card() {
    let mut k = desk(true);
    k.say("الرب يشفي المنكسرين القلوب", 6.0);
    assert_eq!((k.card_labels(), k.labels()), (vec!["Psalms 147:3".to_string()], none()));
    k.say("يشفي المنكسري القلوب ويجبر كسرهم", 6.0);
    assert_eq!((k.card_labels(), k.labels()), (vec!["Psalms 147:3".to_string()], vec!["Psalms 147:3".to_string()]));
    // named: up, and still one card
    let mut k = desk(true);
    k.say("الرب يشفي المنكسرين القلوب", 6.0);
    k.say("مزمور 147 عدد 3", 3.0);
    assert_eq!((k.card_labels(), k.labels()), (vec!["Psalms 147:3".to_string()], vec!["Psalms 147:3".to_string()]));
    // on the screen, said again: nothing new
    k.say("الرب يشفي المنكسرين القلوب", 100.0);
    assert_eq!(k.card_labels(), ["Psalms 147:3"]);
}

#[test]
fn talk_that_shares_a_few_words_with_a_verse() {
    let [without, with] = both(&["هو عمل عيد الفصح تذكار خروج بني اسرائيل من مصر"]);
    assert_eq!((without.0, with.0), (vec!["Numbers 33:3".to_string()], none()), "held back");
    // the verse in the speaker's own words is not (Luke 15:31)
    let [without, with] = both(&["قال له يا ابني انت معايا على طول وكل حاجة عندي هي ليك"]);
    assert_eq!((without.0, with.0), (vec!["Luke 15:31".to_string()], vec!["Luke 15:31".to_string()]));
    // … nor a quote that goes up by itself
    let [without, with] = both(&["لانه هكذا احب الله العالم حتى بذل ابنه الوحيد"]);
    assert_eq!(without, with);
    assert_eq!(with.1, ["John 3:16"]);
}

#[test]
fn a_place_whose_book_was_not_understood() {
    // two books have a 54:4, the Psalms and Isaiah, and these words are Isaiah's
    let [without, with] = both(&["في أصحاح 54 عدد 4 بيقول لها تنسين خزي صباك"]);
    assert_eq!((without.0, with), (none(), (vec!["Isaiah 54:4?".to_string()], none())));
    // «مزمور» written «مضبوط»: Hebrews 11 is open, and 11:1 went up instead
    let [_, with] = both(&["تعالوا نقرا عبرانيين 11 عدد 6", "نفتح مع بعض على مضبوط 118 من عدد واحد لعدد تسعة"]);
    assert_eq!(with.1, ["Hebrews 11:6", "Psalms 118:1"]);
}

#[test]
fn not_over_a_song_nor_in_a_chapter_being_read() {
    let mut k = desk(true);
    k.on_screen("video", None, false);
    k.say("الرب يشفي المنكسرين القلوب", 6.0);
    assert_eq!(k.card_labels(), none());
    let mut k = desk(true);
    k.d.sung = true;
    k.say("الرب يشفي المنكسرين القلوب", 6.0);
    assert_eq!(k.card_labels(), none());
    // read verse by verse: what the reader says is followed, with no cards beside
    let read = ["مزمور 23 عدد 1", "الرب راعي فلا يعوزني شيء", "في مراع خضر يربضني الى مياه الراحة يوردني", "يرد نفسي يهديني الى سبل البر من اجل اسمه", "ايضا اذا سرت في وادي ظل الموت لا اخاف شرا لانك انت معي"];
    let [without, with] = both(&read);
    assert_eq!(without, with);
}

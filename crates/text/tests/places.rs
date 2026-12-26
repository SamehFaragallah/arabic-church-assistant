//! Places said with no book's name that was understood, and «مزمور» written as two everyday words (26 Dec 2026)
use aca_text::{PlaceAlone, find_refs_said, places_alone, tokenize};

fn refs(x: &str) -> Vec<(Option<u8>, Option<i64>, Option<i64>, Option<i64>, bool)> {
    find_refs_said(&tokenize(x)).0.iter().map(|r| (r.book, r.chapter, r.verse, r.verse_end, r.probable == Some(true) || r.psalm_guess == Some(true))).collect()
}
fn alone(x: &str) -> Vec<(i64, i64, Option<i64>)> {
    let t = tokenize(x);
    places_alone(&t, &find_refs_said(&t).0, x).iter().map(|p: &PlaceAlone| (p.chapter, p.verse, p.verse_end)).collect()
}

#[test]
fn a_psalm_written_as_everyday_words() {
    // with the verse's word: the psalm, for certain
    assert_eq!(refs("نفتح مع بعض على مضبوط 118 من عدد واحد لعدد تسعة"), [(Some(19), Some(118), Some(1), Some(9), false)]);
    assert_eq!(refs("نقرا موضوع 34 عدد 6"), [(Some(19), Some(34), Some(6), None, false)]);
    // two numbers only: a guess
    assert_eq!(refs("المرنم كاتب في موضوع 40:8"), [(Some(19), Some(40), Some(8), None, true)]);
    // the words themselves
    for x in ["الموضوع 3 حاجات", "ده موضوع 2025", "مضبوط 100 في المية", "موضوع واحد", "مضبوط يا اخويا", "موضوع 7", "الموضوع التالت"] {
        assert_eq!(refs(x), [], "{x}");
    }
    // a number only the Psalms have, the word before it not a name
    assert_eq!(refs("هناخد 119 من عدد 9 لعدد 16"), [(Some(19), Some(119), Some(9), Some(16), true)]);
    assert_eq!(refs("هناخد من عدد 9 لعدد 16"), [(None, None, Some(9), Some(16), false)]);
}

#[test]
fn a_place_alone() {
    assert_eq!(alone("بصوا كده في اصحاح 22 عدد 14"), [(22, 14, None)]);
    assert_eq!(alone("في 21 اية عدد ستة"), [(21, 6, None)]);
    assert_eq!(alone("النهارده 12 وعدد واحد"), [(12, 1, None)]);
    assert_eq!(alone("الاصحاح السابع ايه 37"), [(7, 37, None)]);
    assert_eq!(alone("هنقرا 5:21 ل 33"), [(5, 21, Some(33))]);
    assert_eq!(alone("هنقرا 14/6 معايا"), [(14, 6, None)]);
    // a book is named, or there is no place at all
    for x in ["يوحنا 3:16", "يوحنا اصحاح 3 عدد 16", "عدد 15 عدد 16", "الساعة 9:30 الصبح", "بكره صباحا 10:15", "عندي 3 اولاد", "من 20 ل 30", "في 5 وعشرين دقيقة", "7 8"] {
        assert_eq!(alone(x), [], "{x}");
    }
}

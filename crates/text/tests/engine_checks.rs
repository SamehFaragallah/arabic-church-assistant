//! The checks of the old app's test/engine.test.js that call this crate's part of the engine (the Detector's own
//! checks belong to aca-quotes), with the real Bibles from data/.

use aca_text::*;

fn data(f: &str) -> String {
    std::fs::read_to_string(format!("{}/../../data/{f}", env!("CARGO_MANIFEST_DIR"))).expect("a Bible file in data/")
}
fn num(s: &str) -> Option<i64> {
    parse_number(&tokenize(s), 0).map(|n| n.value)
}
fn nav(s: &str) -> Option<&'static str> {
    detect_nav(s).map(|d| match d {
        NavDir::Next => "next",
        NavDir::Prev => "prev",
    })
}
fn passage(book: u8, chapter: i64, verse: i64, verse_end: Option<i64>) -> Option<Passage> {
    Some(Passage { book, chapter: Some(chapter), verse: Some(verse), verse_end })
}

#[test]
fn numbers() {
    assert_eq!(num("ستة عشر"), Some(16), "num 16 words");
    assert_eq!(num("السادس عشر"), Some(16), "num 16 ordinal");
    assert_eq!(num("ستاشر"), Some(16), "num 16 egyptian");
    assert_eq!(num("ثمانية وعشرين"), Some(28), "num 28");
    assert_eq!(num("الثالث والعشرون"), Some(23), "num 23 ordinal");
    assert_eq!(num("مية وتسعتاشر"), Some(119), "num 119");
    assert_eq!(num("المئة والتاسع عشر"), Some(119), "num 119 msa");
    assert_eq!(num("الحادي عشر"), Some(11), "num 11");
    assert_eq!(num("اثنا عشر"), Some(12), "num 12");
    assert_eq!(num("١٦"), Some(16), "num digits");
    assert_eq!(num("الأول"), Some(1), "num first");
}

#[test]
fn text() {
    assert_eq!(strip_tashkeel("لِأَنَّهُ هَكَذَا أَحَبَّ ٱللَّهُ"), "لأنه هكذا أحب الله", "strip tashkeel");
    assert_eq!(normalize("لِأَنَّهُ هَكَذَا أَحَبَّ ٱللَّهُ ٱلْعَالَمَ"), "لانه هكذا احب الله العالم", "normalize tashkeel");
    assert_eq!(normalize("ترنیمة ربي حلو - الحیاة"), "ترنيمه ربي حلو الحياه", "Persian letters in titles are read");
    assert_eq!(lev_max("حمدن", "حمد", 1), 1, "levMax: one letter");
    assert_eq!(lev_max("هعدي", "هدعي", 1), 1, "levMax: two letters swapped");
    assert_eq!(lev_max("سلام", "كلام", 0), -1, "levMax: too far");
}

#[test]
fn search_box() {
    let bible = Bible::from_json(&data("en_kjv.json")).expect("KJV");
    assert_eq!(parse_query("رومية ٨ من ٢٨ لآخر الأصحاح", Some(&bible)), passage(45, 8, 28, Some(39)), "query end");
    assert_eq!(parse_query("1 cor 13:4-7", Some(&bible)), passage(46, 13, 4, Some(7)), "english search");
    assert_eq!(parse_query("john 3 16", Some(&bible)), passage(43, 3, 16, None), "english john");
}

#[test]
fn spoken_next_verse() {
    let checks: &[(&str, &str, Option<&str>)] = &[
        ("nav next", "تعالوا نشوف العدد اللي بعده", Some("next")),
        ("nav next msa", "ونقرأ الآية التالية", Some("next")),
        ("nav next gai", "العدد الجاي بيقول", Some("next")),
        ("nav prev", "ارجعوا للعدد اللي قبله", Some("prev")),
        ("nav prev msa", "كما قرأنا في الآية السابقة", Some("prev")),
        ("nav none", "واللي بعده جه وقال", None),
        ("bare next: end of sentence", "نقرا اللي بعده", Some("next")),
        ("bare next: and the next", "واللي بعده", Some("next")),
        ("Google mishearing: Nexus 1", "Nexus 1.", Some("next")),
        ("Google mishearing: next word", "next word", Some("next")),
        ("Google mishearing: «اكس بوكس»", "اكس بوكس", Some("next")),
        ("Google mishearing: «نكسبر»", "نكسبر", Some("next")),
        ("not a command: the next word is love", "the next word is love", None),
        ("bare next: feminine", "طب اللي بعدها", Some("next")),
        ("bare next: goes on reading", "اللي بعده بيقول لأن الله", Some("next")),
        ("bare next: with vocative", "يلا اللي بعده يا جماعة", Some("next")),
        ("bare next: reading noun", "نشوف الكلام اللي بعده", Some("next")),
        ("one word: التالي", "التالي", Some("next")),
        ("one word: Next.", "Next.", Some("next")),
        ("one word: السابق", "السابق", Some("prev")),
        ("… not among other words", "التالي هو أهم حاجة في الموضوع", None),
        ("talk about the screen", "بصي يا مينا لما اقول اللي بعده بيجي اللي بعده", None),
        ("bare prev", "نرجع للي قبله", Some("prev")),
        ("bare next: «اللي بعديها» 1", "اللي بعديها.", Some("next")),
        ("bare next: «اللي بعديها» 2", "الآية اللي بعديها", Some("next")),
        ("bare next: «اللي بعديها» 3", "نرجع للي قبليها", Some("prev")),
        ("not in the one after it", "أهو في المزمور ده بس مش في اللي بعديها.", None),
        ("talk about the screen, two sentences", "بص يا مينا، لما أقول اللي بعديه بيجي. اللي بعده.", None),
        ("bare: the next day", "واليوم اللي بعده راحوا", None),
        ("bare: the king after him", "والملك اللي بعده", None),
        ("bare: the one after him came", "واللي بعده جه وعمل كده", None),
        ("bare: mid-sentence", "اللي بعده في الطابور كان مستني", None),
        ("nav none 2", "عدد كبير من الناس جم بعد كده", None),
        ("en nav next", "let's read the next verse", Some("next")),
        ("en nav prev", "go back to the previous verse", Some("prev")),
    ];
    for &(name, text, want) in checks {
        assert_eq!(nav(text), want, "{name}");
    }
    let bare = |s: &str| detect_nav_detail(s).map(|d| d.bare);
    assert_eq!([bare("واللي بعده"), bare("العدد اللي بعده")], [Some(true), Some(false)], "bare flag");
}

#[test]
fn bibles() {
    let svd = Bible::from_json(&data("ar_svd.json")).expect("SVD");
    assert!(svd.verse(43, 3, 16).is_some_and(|v| !v.is_empty()), "real John 3:16 exists");
    for f in ["ar_vandyke.json", "ar_svd.json", "en_kjv.json", "en_bsb.json", "en_web.json", "en_asv.json"] {
        let b = Bible::from_json(&data(f)).expect(f);
        assert_eq!((b.chapter_count(1), b.chapter_count(19), b.verse_count(19, 119), b.chapter_count(43)), (50, 150, 176, 21), "{f}");
        assert_eq!(b.has_tashkeel, f == "ar_vandyke.json" || f == "ar_svd.json" && svd.has_tashkeel, "{f}");
        assert_eq!(b.next(43, 3, 36), Some(VersePos { book: 43, chapter: 4, verse: 1 }), "{f}");
        assert_eq!(b.prev(43, 4, 1), Some(VersePos { book: 43, chapter: 3, verse: 36 }), "{f}");
        assert_eq!(b.next(66, 22, 21), None, "{f}");
        assert!(b.valid(19, Some(150), Some(6)) && !b.valid(19, Some(151), None) && !b.valid(43, None, None), "{f}");
    }
}

#[test]
fn labels() {
    let p = Passage { book: 43, chapter: Some(3), verse: Some(16), verse_end: Some(18) };
    assert_eq!(ref_label(&p, true, false), "John 3:16-18");
    assert_eq!(ref_label(&p, false, false), "يوحنا ٣: ١٦-١٨");
    assert_eq!(ref_label(&Passage { book: 19, chapter: Some(23), verse: None, verse_end: None }, false, true), "المزامير 23");
    assert!(is_long_ref(Some(1), Some(4)) && !is_long_ref(Some(1), Some(3)) && !is_long_ref(Some(1), None));
}

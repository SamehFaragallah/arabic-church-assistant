//! References as people say them (24 Dec 2026, the Christmas Eve service): the sentences are that evening's, as this PC's
//! model heard them and as Soniox did.
mod common;
use aca_quotes::{Detector, DetectorOpts, FuzzyQuoteIndex, QuoteIndex};
use aca_text::Bible;
use common::*;
use std::sync::{Arc, LazyLock};

static BIBLE: LazyLock<Arc<Bible>> = LazyLock::new(|| arc_bible("ar_vandyke.json"));
static QUOTES: LazyLock<Arc<QuoteIndex>> = LazyLock::new(|| {
    let mut q = QuoteIndex::default();
    q.build(&[&BIBLE]);
    Arc::new(q)
});
static FUZZY: LazyLock<Arc<FuzzyQuoteIndex>> = LazyLock::new(|| {
    let mut f = FuzzyQuoteIndex::default();
    f.build(&BIBLE);
    Arc::new(f)
});

fn det() -> Detector {
    let mut d = Detector::new(BIBLE.clone(), DetectorOpts::default());
    d.set_quote_index(QUOTES.clone());
    d.set_fuzzy_quote_index(FUZZY.clone());
    d
}
/// the cards of these finished sentences, 3 s apart: "John 1:14", "?" when it is one to check, "(quote)"
fn cards(d: &mut Detector, from: f64, finals: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, f) in finals.iter().enumerate() {
        for c in d.process_final(f, from + i as f64 * 3000.0) {
            out.push(format!("{}{}{}", c.label_en, if c.probable { "?" } else { "" }, if c.source == aca_quotes::Source::Quote { " (quote)" } else { "" }));
        }
    }
    out
}
fn has(v: &[String], x: &str) -> bool {
    v.iter().any(|y| y == x)
}

#[test]
fn chapter_and_verse_turned_round() {
    let c = cards(&mut det(), 1000.0, &["ولكن يعطيك السيد نفسه آية على العذراء تحمل وترد ابنة تتوج اسمها عمان الأشعياء 14/7"]);
    assert!(has(&c, "Isaiah 7:14") && !c.iter().any(|x| x.contains("14:7")), "{c:?}");
    // the verse in the sentence before
    let c = cards(&mut det(), 1000.0, &["ولكن يعطيكم السيد نفسه آية ها العذراء تحبل وتلد ابنا وتدعو اسمه عمانوئيل", "أشعياء 14/7"]);
    assert!(!c.iter().any(|x| x.contains("14:7")), "{c:?}");
    // said as it is
    assert_eq!(cards(&mut det(), 1000.0, &["نقرا في أشعياء 14/7"]), ["Isaiah 14:7"]);
    assert_eq!(cards(&mut det(), 1000.0, &["في اشعياء 7 14"]), ["Isaiah 7:14"]);
}

#[test]
fn the_book_named_last() {
    // Isaiah 7 was on the screen
    for finals in [
        &["ميخا", "بيتكلم في اصحاح خمسه وعدد اثنين عن مكان ميلاده"][..],
        &["ميخا بيتكلم في إصحاح خمسة وعدد اثنين عن مكان ميلاده."][..],
        &["نبوة ميخا يا اخوه", "في الاصحاح الخامس وعدد اتنين"][..],
    ] {
        let mut d = det();
        d.set_context(23, 7, 1000.0, Some(14), false);
        assert_eq!(cards(&mut d, 3000.0, finals), ["Micah 5:2"], "{finals:?}");
    }
    // Luke 1 announced, and Luke 1:1 up; then John's gospel, a verse of it, and «عدد 14»
    let said = ["طب وانجيل يوحنا ايه رايكم؟", "ده انا وصلت منه ااا", "الاسبوع اللي قبل اللي فات", "في البدء كان الكلمة صح", "والكلمة كان عند الله", "طب ما يوحنا حكى بس حكى عن",
        "ازليه الرب يسوع صح", "وابتدى يتكلم عن الميلاد في ايه عدد 14"];
    let mut d = det();
    d.set_context(42, 1, 1000.0, Some(1), false);
    let c = cards(&mut d, 60000.0, &said);
    assert!(has(&c, "John 1:14?") && !c.iter().any(|x| x.starts_with("Luke")), "{c:?}");
    // … and with the verse of John on the screen (clear quotes go up by themselves): certain
    let mut d = det();
    d.set_context(42, 1, 1000.0, Some(1), false);
    cards(&mut d, 60000.0, &said[..5]);
    d.set_context(43, 1, 73000.0, Some(1), true);
    let c = cards(&mut d, 75000.0, &said[5..]);
    assert!(has(&c, "John 1:14"), "{c:?}");
}

#[test]
fn what_stays_as_it_was() {
    let at = |book: u8, chapter: i64, finals: &[&str]| {
        let mut d = det();
        d.set_context(book, chapter, 1000.0, Some(1), false);
        cards(&mut d, 3000.0, finals)
    };
    // the man, not his letter; a verse quoted in the middle of the chapter being read
    assert_eq!(at(1, 27, &["يعقوب قال لأبوه في الاصحاح ده", "عدد 19"]), ["Genesis 27:19"]);
    assert_eq!(at(1, 27, &["يعقوب بيقول لابوه في اصحاح 27 عدد 19"]), ["Genesis 27:19"]);
    let c = at(1, 49, &["لأنه هكذا أحب الله العالم حتى بذل ابنه الوحيد", "عدد 5"]);
    assert!(has(&c, "Genesis 49:5"), "{c:?}");
    assert_eq!(at(23, 7, &["عدد 14"]), ["Isaiah 7:14"]);
}

#[test]
fn a_word_twice_and_an_and() {
    let one = |t: &str| cards(&mut det(), 1000.0, &[t]);
    assert_eq!(one("في كورنثوس بيتكلم عنه في كورنثوس الثاني اصحاح اصحاح 8 عدد 9"), ["2 Corinthians 8:9"]);
    assert_eq!(one("ثلاثين ابن نور تسميه يسوع لوقا واحد وواحد وتلاتين"), ["Luke 1:31"]);
    // (Luke has a chapter 10 too: a card to check)
    assert_eq!(one("لوكا 2 و10"), ["Luke 2:10?"]);
    assert_eq!(one("القدس تحل عليك لو جا واحد خمسة وتلاتين"), ["Luke 1:35?"]);
    assert_eq!(one("لو جا واحد من الشباب"), Vec::<String>::new());
    // two chapters, psalms
    assert_eq!(one("هنقرا متى 5 و6"), ["Matthew 5"]);
    assert_eq!(one("مزمور 23 و 91"), ["Psalms 23"]);
}

#[test]
fn a_particle_more_or_less() {
    let c = cards(&mut det(), 1000.0, &["ده اعطينا بيوت مش بيت يقول ليس له ايه اين يسند راسه ااا"]);
    assert!(has(&c, "Matthew 8:20 (quote)") || has(&c, "Luke 9:58 (quote)"), "{c:?}");
    let c = cards(&mut det(), 1000.0, &["صعد ليصلي إلى جبل زي ولا فارق معاه يقول للثعالب أوجرة وطيور السما ليها وليها أنا ما ليش"]);
    assert!(has(&c, "Matthew 8:20 (quote)") || has(&c, "Luke 9:58 (quote)"), "{c:?}");
}

#[test]
fn three_words_of_what_is_written() {
    let tuned = || {
        let mut d = det();
        d.opts.tune(Detector::tuning("Sameh's AI Speech Model"));
        d
    };
    let mut d = tuned();
    let mut c = Vec::new();
    for (i, x) in ["واديتني برك", "مكتوب عنك احزانا حملها", "اوجاعا نتحملها", "حملت كل اوجاعنا واحزاننا"].iter().enumerate() {
        c.extend(d.process_final(x, 60000.0 + i as f64 * 3000.0));
    }
    assert_eq!(c.iter().map(|c| c.label_en.as_str()).collect::<Vec<_>>(), ["Isaiah 53:4"]);
    assert!(c[0].joined, "a card, never on the screen by itself");
    // the same words in talk
    let mut d = tuned();
    let c: Vec<String> = ["شال عنهم", "احزانا حملها", "اوجاعا نتحملها"].iter().enumerate().flat_map(|(i, x)| d.process_final(x, 60000.0 + i as f64 * 3000.0)).map(|c| c.label_en).collect();
    assert!(c.is_empty(), "{c:?}");
}

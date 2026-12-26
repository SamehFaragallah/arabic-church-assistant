//! References while their sentence is still being said (26 Dec 2026, the user: "While the AI model is writing the text, if a
//! verse reference is found mentioned before the sentence ends, show it"), and those that came as one number or in two
//! pieces. The words as they came from a livestream, or made up like them.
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
/// what each of these previews gives, a second apart: "John 3:16" certain, "John 3:16?" its card, "+" its card came before
fn live(d: &mut Detector, from: f64, seg: f64, previews: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, x) in previews.iter().enumerate() {
        let e = d.references_live(x, Some(seg), from + i as f64 * 1000.0);
        out.push(e.iter().map(|e| format!("{}{}{}", e.card.label_en, if e.sure { "" } else { "?" }, if e.has_card { "+" } else { "" })).collect::<Vec<_>>().join(" "));
    }
    out
}
fn finals(d: &mut Detector, text: &str, now: f64) -> Vec<String> {
    d.process_final(text, now).into_iter().filter(|c| c.source != aca_quotes::Source::Quote).map(|c| format!("{}{}", c.label_en, if c.probable { "?" } else { "" })).collect()
}

#[test]
fn at_the_very_end_of_two_previews() {
    // «رومية 5:1» stood at the end of two previews, then the finished sentence had «رومية 51»: it never came up
    let mut d = det();
    let p = ["بعد ما اختبر المخلص", "بعد ما اختبر المخلص رومية 5:1", "بعد ما اختبر المخلص رومية 5:1"];
    assert_eq!(live(&mut d, 1000.0, 1.0, &p), ["", "", "Romans 5:1"]);
    assert_eq!(finals(&mut d, "بعد ما اختبر المخلص رومية 51 اذ قد تبررنا", 4000.0), [] as [&str; 0]);
    // previews that come faster than words are said: not yet
    let mut d = det();
    let n = |d: &mut Detector, t: f64| d.references_live("نقرا في رومية 5:1", Some(1.0), t).iter().filter(|e| e.sure).count();
    assert_eq!((n(&mut d, 1000.0), n(&mut d, 1200.0), n(&mut d, 1400.0), n(&mut d, 1650.0)), (0, 0, 0, 1));
}

#[test]
fn a_number_that_goes_on() {
    // («واحد» … «وتلاتين»; and as the model writes it)
    let p = ["رومية 8:1", "رومية 8:1", "رومية 8:31", "رومية 8:31 وبعدين", "رومية 8:31 وبعدين نكمل"];
    assert_eq!(live(&mut det(), 1000.0, 1.0, &p), ["", "Romans 8:1", "Romans 8:31", "", ""]);
    // a place that is not there is none
    let p = ["رومية 8:133", "رومية 8:133", "رومية 8:131 يقول"];
    assert_eq!(live(&mut det(), 1000.0, 1.0, &p), ["", "", ""]);
    // a passage whose end is still to come
    let p = ["نقرا متى 5 من 3 ل", "نقرا متى 5 من 3 ل", "نقرا متى 5 من 3 ل 12 كلنا", "نقرا متى 5 من 3 ل 12 كلنا مع بعض"];
    assert_eq!(live(&mut det(), 1000.0, 1.0, &p), ["", "", "Matthew 5:3-12?", "Matthew 5:3-12+"]);
}

#[test]
fn a_card_first_then_the_screen() {
    let mut d = det();
    let p = ["في يوحنا 14:27", "في يوحنا 14:27 بيقول", "في يوحنا 14:27 بيقول لهم", "في يوحنا 14:27 بيقول لهم ايه"];
    assert_eq!(live(&mut d, 1000.0, 1.0, &p), ["John 14:27?", "John 14:27+", "", ""]);
    // … and not again: not twelve seconds on in a long sentence, and not when it ends
    assert_eq!(live(&mut d, 13000.0, 1.0, &["في يوحنا 14:27 بيقول لهم ايه يا اخوه"]), [""]);
    assert_eq!(finals(&mut d, "في يوحنا 14:27 بيقول لهم ايه يا اخوه", 14000.0), [] as [&str; 0]);
    assert!(d.said_early);
    // said again in another sentence it is meant
    assert_eq!(finals(&mut d, "نرجع ليوحنا 14:27", 24000.0), ["John 14:27"]);
    // a first card is not the chapter that a «عدد 5» means later
    let mut d = det();
    live(&mut d, 1000.0, 1.0, &["في يوحنا 14:27 بيقول"]);
    assert!(d.context.is_none());
    assert_eq!(finals(&mut d, "في يوحنا 14:27 بيقول لهم", 2000.0), ["John 14:27"]);
}

#[test]
fn with_its_own_words_at_once() {
    assert_eq!(live(&mut det(), 1000.0, 1.0, &["رومية 8:31 إن كان الله معنا فمن علينا"]), ["Romans 8:31"]);
    // two digits as one number, a chapter that the book has not: a card, and certain with the verse's words
    assert_eq!(finals(&mut det(), "نقرا في رومية 51 يا اخوه", 1000.0), ["Romans 5:1?"]);
    assert_eq!(finals(&mut det(), "رومية 51 اذ قد تبررنا", 1000.0), ["Romans 5:1"]);
    assert_eq!(live(&mut det(), 1000.0, 1.0, &["رومية 51 اذ قد تبررنا"]), ["Romans 5:1"]);
    // (a guess in the previews, certain when its words come: it goes up then, its card came before)
    let mut d = det();
    assert_eq!(live(&mut d, 1000.0, 1.0, &["نقرا رومية 51", "نقرا رومية 51", "نقرا رومية 51 اذ قد تبررنا بالايمان"]), ["", "Romans 5:1?", "Romans 5:1+"]);
    let mut d = det();
    live(&mut d, 1000.0, 1.0, &["نقرا رومية 51", "نقرا رومية 51"]);
    assert_eq!(finals(&mut d, "نقرا رومية 51 اذ قد تبررنا", 3000.0), ["Romans 5:1"]);
    // (its words in the sentence before)
    let mut d = det();
    finals(&mut d, "احنا قد تبررنا بالايمان", 1000.0);
    assert_eq!(finals(&mut d, "رومية 51", 4000.0), ["Romans 5:1"]);
    // (a pair that everybody says is no verse's own: still a guess)
    assert_eq!(finals(&mut det(), "مرقس 18 يا رب املانا بالروح القدس", 1000.0), ["Mark 1:8?"]);
    assert_eq!(finals(&mut det(), "نقرا رومية 51 باسم ربنا يسوع المسيح", 1000.0), ["Romans 5:1?"]);
    // (chapter 51 of a book that has one)
    assert_eq!(finals(&mut det(), "اشعياء 51 كله", 1000.0), ["Isaiah 51"]);
}

#[test]
fn in_two_pieces() {
    // the chapter named, said again with the verse: certain (the book's name was misheard)
    let mut d = det();
    assert_eq!(finals(&mut d, "معنا متى 28 اخر اسم", 1000.0), ["Matthew 28"]);
    assert_eq!(finals(&mut d, "انجيل مادة 28 عدد 20", 4000.0), ["Matthew 28:20"]);
    // (another chapter after a word that is no book's name is still a guess)
    let mut d = det();
    finals(&mut d, "يوحنا 7 كله", 1000.0);
    assert_eq!(finals(&mut d, "برانين 13 عدد 8", 4000.0).iter().filter(|x| !x.ends_with('?')).count(), 0);
    // chapter, then verse, while the second is being said
    let mut d = det();
    finals(&mut d, "نفتح انجيل متى اصحاح 1", 1000.0);
    assert_eq!(live(&mut d, 3000.0, 2.0, &["وهنقرا عدد", "وهنقرا عدد 23", "وهنقرا عدد 23"]), ["", "Matthew 1:23?", "Matthew 1:23+"]);
    // … or both in one sentence
    let p = ["متى اصحاح 1 يا اخوه", "متى اصحاح 1 يا اخوه عدد 23 يقول", "متى اصحاح 1 يا اخوه عدد 23 يقول كده"];
    assert_eq!(live(&mut det(), 1000.0, 1.0, &p), ["", "Matthew 1:23?", "Matthew 1:23+"]);
    // no chapter was named: it waits for the finished sentence
    let mut d = det();
    d.set_context(42, 2, 1000.0, Some(14), false);
    assert_eq!(live(&mut d, 60000.0, 3.0, &["عدد 21 جه الملاك", "عدد 21 جه الملاك يقول له"]), ["", ""]);
    // «أعمال» without its first letter, chapter and verse in one number: a card
    let mut d = det();
    assert_eq!(live(&mut d, 1000.0, 1.0, &["عمال 412", "عمال 412", "عمال 412"]), ["", "Acts 4:12?", ""]);
    assert_eq!(finals(&mut det(), "عمال 412", 1000.0), ["Acts 4:12?"]);
}

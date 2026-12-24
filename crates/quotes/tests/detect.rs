//! test/detect.test.js of the old app, the checks of the Detector, the quote indexes and the set prayers (the hymn
//! titles, VideoMatcher, are the songs crate's): what the speech engines actually write, misheard book names, chapter
//! words and numbers, forgiving quote matching, following the reading. The real Van Dyke Bible from data/.

mod common;
use aca_quotes::*;
use aca_text::{Bible, detect_nav, parse_number, tokenize};
use common::*;
use serde_json::json;
use std::sync::{Arc, LazyLock};

static AR: LazyLock<Arc<Bible>> = LazyLock::new(|| arc_bible("ar_vandyke.json"));
static QI: LazyLock<Arc<QuoteIndex>> = LazyLock::new(|| {
    let mut qi = QuoteIndex::new(Tokenizer::Arabic);
    qi.build(&[&AR]);
    Arc::new(qi)
});
static FI: LazyLock<Arc<FuzzyQuoteIndex>> = LazyLock::new(|| {
    let mut fi = FuzzyQuoteIndex::new(Tokenizer::Arabic);
    fi.build(&AR);
    Arc::new(fi)
});

fn det(quotes: bool) -> Detector {
    Detector::new(AR.clone(), DetectorOpts { quotes, ..Default::default() })
}
fn with_index(mut d: Detector) -> Detector {
    d.set_quote_index(QI.clone());
    d.set_fuzzy_quote_index(FI.clone());
    d
}
fn refs(text: &str) -> Vec<String> {
    det(false).process_final(text, 1000.0).into_iter().map(|c| c.label_en).collect()
}
fn refs_q(texts: &[&str]) -> Vec<String> {
    let mut d = det(false);
    let mut t = 1000.0;
    let mut out = Vec::new();
    for x in texts {
        for c in d.process_final(x, t) {
            out.push(format!("{}{}", c.label_en, if c.probable { "?" } else { "" }));
        }
        t += 3000.0;
    }
    out
}

#[test]
fn references() {
    let mut t = Checks::default();
    // ---- numbers as Egyptian speakers say them and speech engines write them (aca-text's, kept here with their file)
    let num = |s: &str| parse_number(&tokenize(s), 0).map(|r| r.value);
    t.eq("استاشر = 16", num("استاشر"), 16);
    t.eq("تناشر = 12", num("تناشر"), 12);
    t.eq("تلاتاشر = 13", num("تلاتاشر"), 13);
    t.eq("a sound added at the end: الخامسي", num("الخامسي"), 5);
    t.eq("Arabic-Indic digits", refs("إنجيل يوحنا الإصحاح التالت والعدد ١٦"), ["John 3:16"]);
    // ---- book names and chapter words a little misheard
    t.eq("يوحن (dropped alef)", refs("من إنجيل يوحن الإصحاح الثالث والعدد استاشر"), ["John 3:16"]);
    t.eq("يومية for رومية, after رسالة", refs("افتحوا معي رسالة يومية الإصحاح الثامن من عدد 28 لعدد 30"), ["Romans 8:28-30"]);
    t.eq("كوريثوس for كورنثوس", refs("في رسالة كوريثوس الأولى الاصحاح 13 عدد 4"), ["1 Corinthians 13:4"]);
    t.eq("كورينثوس", refs("في رسالة كورينثوس الأولى الإصحاحة تلتاشر عدد أربعة"), ["1 Corinthians 13:4"]);
    t.eq("الإرمياء", refs("وفي سفر الإرمياء إصحاح 29 عدد 11"), ["Jeremiah 29:11"]);
    t.eq("ارميه", refs("وفي سفر ارميه الاصحاح 29 عدد 11"), ["Jeremiah 29:11"]);
    t.eq("رسالة يوحن الأولى", refs("رسالة يوحن الأولى الإصحاح الأول عدد تسعة"), ["1 John 1:9"]);
    t.eq("chapter word misheard: الاسحاق", refs("سفر الأعمال الاسحاق التاني عدد 38"), ["Acts 2:38"]);
    t.eq("chapter word misheard: اصحاحا", refs("إنجيل لوقا اصحاحا خمسة عشر"), ["Luke 15"]);
    t.eq("verse word misheard: وعدده", refs("سفر الأعمال الاصحاح التاني وعدده 38"), ["Acts 2:38"]);
    // (4 Dec evening service through Google: «التسعة» heard in two pieces)
    t.eq("a number in two pieces after «عدد»: «عدد الت سعه»", refs("اعمال الرسل الاصح سبعه عدد الت سعه شوف"), ["Acts 7:9"]);
    // … but not when the words around it don't say it's a book
    t.eq("«إنجيل مثل» is not Proverbs (a Gospel was said)", refs("إنجيل مثل الإصحاح الخامس من عدد ثلاثة"), Vec::<String>::new());
    t.eq("everyday «يومية» is not Romans", refs("عايز اقولكم حاجة يومية بسيطة 3 مرات"), Vec::<String>::new());
    t.eq("«يسوع قال الاصحاح» is not a reference", refs("يسوع قال الاصحاح ده"), Vec::<String>::new());
    t.eq("Isaac is not «الأصحاح» in a sentence", refs("قصة اسحاق 3 مرات في الكتاب"), Vec::<String>::new());
    // ---- book names with nothing around them to say so: believed only as far as what follows allows
    let none = Vec::<String>::new();
    t.eq("«شوية صفحة» is not Revelation", refs_q(&["سفري شوية صفحة ١٢"]), &none);
    t.eq("«شوية الاصحاح التاني», then «العدد الخامس»: no Revelation 2:5", refs_q(&["عايز اتكلم شوية الاصحاح التاني", "العدد الخامس بيقول كده"]), &none);
    t.eq("but «رؤيا 3 20» is", refs_q(&["رؤيا 3 20"]), ["Revelation 3:20"]);
    t.eq("«لحبقوك 3 17»: a joined-on ل, one letter out, chapter and verse at once", refs_q(&["ارجع معايا لحبقوك 3 17"]), ["Habakkuk 3:17"]);
    t.eq("«حبقوق 317»: chapter and verse written as one number", refs_q(&["حبقوق 317"]), ["Habakkuk 3:17"]);
    t.eq("«يوحنا 316»", refs_q(&["يوحنا 316"]), ["John 3:16"]);
    t.eq("«مزمور 1191» = 119:1", refs_q(&["مزمور 1191"]), ["Psalms 119:1"]);
    t.eq("«مزمور 911» can be read two ways: a guess", refs_q(&["مزمور 911"]), ["Psalms 9:11?"]);
    t.eq("«نحوم واحد واحد»: Nahum, not Nehemiah", refs_q(&["نحوم واحد واحد"]), ["Nahum 1:1"]);
    t.eq("«يومية 8 28» with chapter and verse at once", refs_q(&["يومية 8 28"]), ["Romans 8:28"]);
    t.eq("«مضمون 46» (مزمور, as the model on this PC writes it): a guess", refs_q(&["يقول كده مضمون 46 الله أنا ملجأ"]), ["Psalms 46?"]);
    t.eq("everyday «مضمون واحد» is nothing", refs_q(&["مضمون واحد على روايح"]), &none);
    t.eq("«الصومين الأول إصحاح ٣ وعدد ١»: a numbered book, guessed", refs_q(&["في الصومين الأول إصحاح ثلاثة وعدد واحد"]), ["1 Samuel 3:1?"]);
    t.eq("… and a verse number after a guess is a guess too", refs_q(&["في الصومين الأول إصحاح ثلاثة وعدد واحد", "وهناخد بعد كدة عدد تلاتة"]),
        ["1 Samuel 3:1?", "1 Samuel 3:3?"]);
    t.eq("«يوحان أسحاح أربعة»: John (same consonants), not Jonah", refs_q(&["من إنجليم يوحان أسحاح أربعة"]), ["John 4?"]);
    t.eq("a guess does not take over the chapter being preached", refs_q(&["انجيل يوحنا الاصحاح 3", "لما خرج الاصحاح 3 بيقول", "عدد 5 بيقول"]),
        ["John 3", "Exodus 3?", "John 3:5"]);
    for x in ["الساعه 6:00", "نمره 2", "يلا اول واحده", "ذكر 3 4 حاجات", "تكون 3 45", "غلط 3 4", "الجزء الاول الاصحاح 3", "عايز اقولكم حاجة يومية بسيطة 3 مرات"] {
        t.eq(&format!("not a reference: {x}"), refs_q(&[x]), &none);
    }
    // ---- ranges
    t.eq("range end heard as a unit: لعدد ٣ after ٢٨ = ٣٠", refs("رومية الإصحاح ٨ من عدد ٢٨ لعدد ٣"), ["Romans 8:28-30"]);
    t.eq("a range end never becomes a reference of its own", refs("رومية ٨ من عدد ٢٨ لعدد ٢"), ["Romans 8:28"]);
    // ---- spoken navigation as speech engines write it (aca-text's)
    t.eq("«العدد لي بعده»", detect_nav("العدد لي بعده بيقول المحبة تتأنى").map(|d| format!("{d:?}").to_lowercase()), "next");
    // ---- a book named for reading, other words, then chapter and verse in the next sentences (church PC, 1 Dec 2026)
    let seq = |ctx: (u8, i64), finals: &[&str]| -> Vec<String> {
        let mut d = det(false);
        d.set_context(ctx.0, ctx.1, 1000.0, None, false);
        let mut out = Vec::new();
        for (i, f) in finals.iter().enumerate() {
            for c in d.process_final(f, 3000.0 + i as f64 * 2000.0) {
                out.push(format!("{}{}", c.label_en, if c.probable { "?" } else { "" }));
            }
        }
        out
    };
    t.eq("«صموئيل الأول، هشوف. من أصحاح 1، عدد 15 لغاية 20» with Genesis 27 up", seq((1, 27), &["يعني مثلاً هنقرأ صموئيل الأول، هشوف.", "من أصحاح 1، عدد 15 لغاية 20."]),
        ["1 Samuel 1:15-20"]);
    t.eq("«هنقرأ تكوين. من. عدد. 2 لغاية 3» with John 1 up: Genesis, chapter 1 to check", seq((43, 1), &["هنقرأ إحنا تكوين.", "من.", "عدد.", "2 لغاية 3."]),
        ["Genesis 1:2-3?"]);
    t.eq("the book on the screen named again: its chapter", seq((1, 27), &["نقرأ تكوين، عدد 5."]), ["Genesis 27:5"]);
    t.eq("a one-chapter book", seq((43, 1), &["هنقرأ يهوذا.", "عدد 3."]), ["Jude 1:3"]);
    t.eq("a person, not a book: «يعقوب قال لأبوه، عدد 19»", seq((1, 27), &["فيعقوب قال لأبوه، عدد 19."]), ["Genesis 27:19"]);
    t.eq("a book named long before: the screen's chapter", seq((43, 1), &["هنقرأ تكوين.", "كلام كتير كلام كتير كلام كتير كلام كتير", "عدد 5."]), ["John 1:5"]);
    t.eq("chapter and verse with no book keep their range", seq((1, 27), &["من أصحاح 1، عدد 15 لغاية 20."]), ["Genesis 1:15-20"]);
    // «هنقرأ لغاية عدد 18» with John 3:16 on the screen: the reading goes to 18 (it is not 3:18 alone)
    let up_to = |verse: i64, text: &str| -> Vec<String> {
        let mut d = det(false);
        d.set_context(43, 3, 1000.0, Some(verse), false);
        d.process_final(text, 3000.0).into_iter().map(|c| c.label_en).collect()
    };
    t.eq("«لغاية عدد 18» with John 3:16 up: John 3:16-18", up_to(16, "حلو، أكيد. هنقرأ لغاية عدد 18"), ["John 3:16-18"]);
    t.eq("… with John 3:20 up it is verse 18", up_to(20, "هنقرأ لغاية عدد 18"), ["John 3:18"]);
    t.eq("«عدد 18» alone is verse 18", up_to(16, "عدد 18"), ["John 3:18"]);
    // a book name written as two words by the model on an Intel laptop («غلط يا» for «غلاطية»)
    t.eq("«غلط يا خمسة واحد» is Galatians 5:1", refs("طيب ماشي غلط يا خمسة واحد"), ["Galatians 5:1"]);
    t.eq("«ده غلط يا جماعة» is not a reference", refs("ده غلط يا جماعة"), &none);
    t.eq("… nor «غلط يا 7 40» (Galatians has 6 chapters)", refs("غلط يا 7 40"), &none);
    t.done("detect.test.js references");
}

#[test]
fn quotes() {
    let mut t = Checks::default();
    let none = Vec::<String>::new();
    let quote = |text: &str| -> Vec<String> { with_index(det(true)).process_final(text, 1000.0).into_iter().map(|c| c.label_en).collect() };
    let quote_card = |text: &str| with_index(det(true)).process_final(text, 1000.0).into_iter().next();
    t.eq("quote with misheard words (John 3:16)", quote("زي ما بيقول الكتاب في أنه هكذا أحبب له العالم حسب بدء ابنه الوحيد"), ["John 3:16"]);
    t.eq("colloquial quote (Matthew 11:28)", quote("تعالوا الي يا جميع المتعبين والتقيلين الاحمال وانا اريحكو"), ["Matthew 11:28"]);
    t.eq("quote of Romans 8:28 said loosely", quote("ونحن نعلم ان كل الاشيا تعمل مع للخير للي بيحبوا الله"), ["Romans 8:28"]);
    t.eq("parallel passages: the best one, with the others offered",
        quote_card("ثقي يا ابنتي ايمانك قد شفاك").is_some_and(|c| c.source == Source::Quote && c.also_in.is_some_and(|a| !a.is_empty())), true);
    t.eq("... but the words that only one of them has decide it", quote_card("ثقي يا ابنتي ايمانك قد شفاك اذهبي بسلام").map(|c| c.label_en), "Luke 8:48");
    // ---- a quote said in short pieces: Sameh's AI Speech Model ends a sentence at each half-second pause, so the short
    // sentences said just before count too, for that model only (Detector.tuning); a card, never on the screen by itself
    let pieces_by = |old_rules: bool, model: &str, list: &[(f64, &str)]| -> Vec<String> {
        let mut o = DetectorOpts { old_rules, ..DetectorOpts::default() };
        o.tune(Detector::tuning(model));
        let mut d = with_index(Detector::new(AR.clone(), o));
        let mut out = Vec::new();
        for &(t, x) in list {
            for c in d.process_final(x, t * 1000.0) {
                out.push(format!("{}{}", c.label_en, if c.joined { " [card]" } else { "" }));
            }
        }
        out
    };
    let pieces = |model: &str, list: &[(f64, &str)]| pieces_by(false, model, list);
    let ps105 = [(5.95, "اذوا بالقيد اتاذى ما كانش كلام فاضي"), (7.48, "ازاء نفسي"), (9.15, "في الحديد"), (12.91, "دخلت نفسه يعني العيال كتير كان بيبات باكي")];
    // (that rule by itself; since 23 Dec 2026 «في الحديد» «دخلت» is enough, for every model: they begin the verse's second
    //  sentence)
    t.eq("Psalm 105:18 in short pieces (4 Dec 2026) through Sameh's AI Speech Model: a card", pieces_by(true, "Sameh's AI Speech Model", &ps105), ["Psalms 105:18 [card]"]);
    t.eq("... not joined up for Soniox", pieces_by(true, "Soniox (live)", &ps105), &none);
    let later: Vec<(f64, &str)> = ps105.iter().enumerate().map(|(k, &(t, x))| (if k == 3 { t + 3.0 } else { t }, x)).collect();
    t.eq("... nor after a longer pause than 6 s", pieces_by(true, "Sameh's AI Speech Model", &later), &none);
    t.eq("... the verse itself, by how its second sentence begins", pieces("Soniox (live)", &later), ["Psalms 105:18"]);
    t.eq("a single word finishes a quote half heard (Proverbs 31:25, 5 Dec 2026)",
        pieces("Soniox (live)", &[(7.74, "عارف يقول في كتاب في سفر الارسال وتضحك على الزمان"), (8.94, "الاتي")]), ["Proverbs 31:25"]);
    t.eq("... but not by itself", pieces("Soniox (live)", &[(8.94, "الاتي")]), &none);
    t.eq("the model names",
        [Detector::tuning("Sameh's AI Speech Model").short_run_ms, Detector::tuning("Soniox (live)").short_run_ms, Detector::tuning("Google (Chrome)").short_run_ms],
        [6000, 0, 0]);
    // ---- set prayers and formulas (Settings -> Set prayers): said every week, not quotations
    let said = |texts: &[&str]| -> Vec<String> {
        let mut d = with_index(det(true));
        d.set_context(43, 4, 0.0, None, false); // (0: the clock's time, as the JS's Date.now())
        let mut t = 1000.0;
        let mut out = Vec::new();
        for x in texts {
            for c in d.process_final(x, t) {
                let tag = if c.source == Source::Phrase { if c.card_only { " [card]" } else { " [show]" } } else { "" };
                out.push(format!("{}{tag}", c.label_en));
            }
            t += 3000.0;
        }
        out
    };
    t.eq("the Trinitarian formula is not Matthew 28:19", said(&["باسم الآب والابن والروح القدس الإله الواحد آمين"]), &none);
    t.eq("… misheard («اروح القدس»), after a reference", said(&["اربعه وعدد ثلاثه باسم الاب والابن اروح القدس الاله الواحد"]), ["John 4:3"]);
    t.eq("… «الروح القدوس»", said(&["باسم الآب والإبن والروح القدوس الإله الواحد آمين"]), &none);
    t.eq("… split over two sentences", said(&["انجيل يوحنا اصحاح اربعه وعدد ثلاثه باسم الاب والابن", "والروح القدس الاله الواحد امين"]), ["John 4:3"]);
    t.eq("the doxology is not Jude 1:25", said(&["المجد للآب والابن والروح القدس الآن وكل أوان وإلى دهر الداهرين آمين"]), &none);
    t.eq("a real quote of the Great Commission is still found", said(&["يسوع قال لتلاميذه فاذهبوا وتلمذوا جميع الامم وعمدوهم باسم الاب والابن والروح القدس"]),
        ["Matthew 28:19"]);
    t.eq("the Lord's Prayer is its passage, not Luke 11:2, and a card only", said(&["أبانا الذي في السماوات ليتقدس اسمك ليأت ملكوتك"]), ["Matthew 6:9-13 [card]"]);
    t.eq("… all of it, as it is prayed: no quote of Matthew 6 in it",
        said(&["أبانا الذي في السماوات ليتقدس اسمك ليأت ملكوتك لتكن مشيئتك كما في السماء كذلك على الأرض خبزنا كفافنا أعطنا اليوم واغفر لنا ذنوبنا كما نغفر نحن أيضا للمذنبين إلينا ولا تدخلنا في تجربة لكن نجنا من الشرير"]),
        ["Matthew 6:9-13 [card]"]);
    t.eq("the benediction: a card for its verse", said(&["نعمة ربنا يسوع المسيح ومحبة الله وشركة الروح القدس مع جميعكم آمين"]), ["2 Corinthians 13:14 [card]"]);
    t.eq("«قدوس قدوس قدوس رب الجنود»: a card for its verse", said(&["قدوس قدوس قدوس رب الجنود مجده ملء كل الارض"]), ["Isaiah 6:3 [card]"]);
    t.eq("the formula in English", said(&["in the name of the Father and of the Son and of the Holy Spirit amen"]), &none);
    t.eq("\"in the name of the Lord\" is not the formula", said(&["in the name of the Lord we pray today for all of the people"]), &none);
    let mut own = with_index(Detector::new(
        AR.clone(),
        DetectorOpts { phrases: Some(json!([{ "text": "الرب راعي فلا يعوزني شيء", "action": "ignore" }])), ..Default::default() },
    ));
    t.eq("a phrase of the church's own, set to Ignore", own.process_final("الرب راعي فلا يعوزني شيء", 1000.0).into_iter().map(|c| c.label_en).collect::<Vec<_>>(), &none);
    own.set_phrases(&json!([{ "text": "الرب راعي فلا يعوزني شيء", "action": "ignore", "off": true }]));
    t.eq("… and turned off again", own.process_final("الرب راعي فلا يعوزني شيء", 200000.0).into_iter().map(|c| c.label_en).collect::<Vec<_>>(), ["Psalms 23:1"]);
    for x in [
        "النهارده هنتكلم عن موضوع مهم جدا في حياتنا كلنا وهو موضوع الايمان والثقه في ربنا",
        "احنا محتاجين نصلي اكتر ونقرا الكتاب المقدس كل يوم في البيت مع ولادنا",
        "خلونا نقف ونصلي مع بعض ونشكر ربنا على كل اللي عمله معانا الاسبوع ده",
        "كل سنه وانتم طيبين وعيد سعيد على الكنيسه كلها",
    ] {
        t.eq(&format!("no quote in ordinary talk: {}", x.chars().take(30).collect::<String>()), quote(x), &none);
    }
    // the reader goes on from Romans 8:28 into 8:29
    let idf = |x: &str| FI.idf(x).min(6.0);
    let spoken = aca_text::qtokens("لان الذين سبق فعرفهم سبق فعينهم ليكونوا مشابهين صورة ابنه");
    let next = verse_similarity(&spoken, AR.verse(45, 8, 29).unwrap_or(""), Some(&idf));
    let cur = verse_similarity(&spoken, AR.verse(45, 8, 28).unwrap_or(""), Some(&idf));
    t.eq("reading the next verse is recognized", next.n >= 4 && next.starts_at <= 2 && next.score > cur.score * 1.15, true);
    let talk = aca_text::qtokens("يعني ربنا بيخلي كل حاجة تعمل للخير حتى الحاجات الصعبة");
    let t2 = verse_similarity(&talk, AR.verse(45, 8, 29).unwrap_or(""), Some(&idf));
    t.eq("talking about the verse is not reading the next one", t2.n >= 4 && t2.starts_at <= 2, false);
    t.done("detect.test.js quotes");
}

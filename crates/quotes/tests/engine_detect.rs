//! The Detector checks of the old app's test/engine.test.js (its detect() checks, the context, interim and dedup checks,
//! the planted and real quotes, English quotes, the forgiving search); the rest of that file is aca-text's and the songs'.
//! Uses the same tiny fake Bible (correct chapter/verse counts for the books tested) and, for quotes, the real ones.

mod common;
use aca_quotes::*;
use aca_text::Bible;
use common::*;
use std::sync::{Arc, LazyLock};

/// fakeBible(): 66 books of 150 chapters of 176 verses («b1 c1 v1»), one-chapter books of 25 verses, John 21 chapters,
/// Romans 16 (8 has 39 verses), Haggai 2 chapters (15 and 23 verses)
fn fake_bible() -> Bible {
    let mut raw: Vec<Vec<Vec<String>>> = Vec::new();
    for b in 1..=66 {
        let mut chs = Vec::new();
        let n = match b {
            31 | 57 | 63 | 64 | 65 => 1,
            43 => 21,
            45 => 16,
            37 => 2,
            _ => 150,
        };
        for c in 1..=n {
            let vs = match (b, c) {
                (31 | 57 | 63 | 64 | 65, _) => 25,
                (45, 8) => 39,
                (37, 1) => 15,
                (37, 2) => 23,
                _ => 176,
            };
            chs.push((1..=vs).map(|v| format!("b{b} c{c} v{v}")).collect());
        }
        raw.push(chs);
    }
    Bible::from_books(&raw).expect("fake Bible")
}
static FAKE: LazyLock<Arc<Bible>> = LazyLock::new(|| Arc::new(fake_bible()));

fn det() -> Detector {
    Detector::new(FAKE.clone(), DetectorOpts { quotes: false, ..Default::default() })
}
fn detect(text: &str) -> Vec<String> {
    det().process_final(text, 1000.0).into_iter().map(|c| format!("{}|{}", c.label_en, serde_json::to_value(c.source).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default())).collect()
}
fn labels(cards: Vec<Card>) -> Vec<String> {
    cards.into_iter().map(|c| c.label_en).collect()
}

#[test]
fn detect_checks() {
    let mut t = Checks::default();
    let none = Vec::<String>::new();
    t.eq("digits", detect("افتحوا معايا يوحنا ٣: ١٦"), ["John 3:16|reference"]);
    t.eq("msa words", detect("في إنجيل يوحنا الأصحاح الثالث والعدد السادس عشر"), ["John 3:16|reference"]);
    t.eq("egyptian", detect("يوحنا تلاتة عدد ستاشر"), ["John 3:16|reference"]);
    t.eq("romans words", detect("رومية ثمانية ثمانية وعشرين"), ["Romans 8:28|reference"]);
    t.eq("range", detect("رومية ٨ من عدد ٢٨ لعدد ٣٠"), ["Romans 8:28-30|reference"]);
    t.eq("range dash", detect("رومية 8: 28-30"), ["Romans 8:28-30|reference"]);
    t.eq("verse before book", detect("العدد ١٦ من الأصحاح الثالث من إنجيل يوحنا"), ["John 3:16|reference"]);
    t.eq("1 cor after", detect("كورنثوس الأولى الأصحاح ١٣ عدد ٤"), ["1 Corinthians 13:4|reference"]);
    t.eq("1 cor long", detect("رسالة بولس الرسول الأولى إلى أهل كورنثوس الأصحاح الثالث عشر"), ["1 Corinthians 13|reference"]);
    t.eq("2 cor digit", detect("٢ كورنثوس ٥ ١٧"), ["2 Corinthians 5:17|reference"]);
    t.eq("1 john", detect("رسالة يوحنا الأولى الأصحاح الأول عدد تسعة"), ["1 John 1:9|reference"]);
    t.eq("psalm", detect("مزمور ٢٣"), ["Psalms 23|reference"]);
    t.eq("psalm 119", detect("المزمور المية وتسعتاشر عدد مية وخمسة"), ["Psalms 119:105|reference"]);
    t.eq("jude single", detect("رسالة يهوذا عدد ٢٤"), ["Jude 1:24|reference"]);
    t.eq("jude number", detect("يهوذا ٢٤"), ["Jude 1:24|reference"]);
    t.eq("1 samuel", detect("صموئيل الأول الأصحاح السابع عشر"), ["1 Samuel 17|reference"]);
    t.eq("2 kings before", detect("تاني ملوك خمسة"), ["2 Kings 5|reference"]);
    t.eq("matthew", detect("متى خمسة عدد تلاتة"), ["Matthew 5:3|reference"]);
    t.eq("when not matthew", detect("متى جاء يسوع إلى الهيكل"), &none);
    t.eq("numbers needs sefer", detect("العدد كبير جدا"), &none);
    t.eq("book name w/o number", detect("يوحنا المعمدان كان في البرية"), &none);
    t.eq("revelation john", detect("رؤيا يوحنا ٣ ٢٠"), ["Revelation 3:20|reference"]);
    t.eq("acts", detect("أعمال الرسل الأصحاح الثاني"), ["Acts 2|reference"]);
    t.eq("waw prefix", detect("وفي رومية ١٢ وعدد ١"), ["Romans 12:1|reference"]);
    t.eq("invalid verse drops to chapter", detect("رومية ٨ عدد ٩٠"), ["Romans 8|reference"]);
    t.eq("two refs", detect("يوحنا ٣ ١٦ و رومية ٥ ٨"), ["John 3:16|reference", "Romans 5:8|reference"]);
    t.eq("chapter from..to", detect("النهارده هنقرا يوحنا واحد من واحد لغايه 24"), ["John 1:1-24|reference"]);
    t.eq("chapter from..to digits", detect("هنقرا يوحنا 3 من 16 الى 18"), ["John 3:16-18|reference"]);
    t.eq("chapter from..to lahad", detect("رومية تمانية من واحد لحد عشرة"), ["Romans 8:1-10|reference"]);
    t.eq("chapter from awal", detect("يوحنا واحد من الأول لغاية الخامس"), ["John 1:1-5|reference"]);
    t.eq("chapter then from verse", detect("متى خمسة من عدد ٣ لعدد ١٢"), ["Matthew 5:3-12|reference"]);
    t.eq("chapter word first + على", detect("يلا نقرا مع بعض اصحاح يوحنا على الثلاثه"), ["John 3|reference"]);
    t.eq("book على chapter", detect("افتحوا معايا رومية على تمانية"), ["Romans 8|reference"]);
    t.eq("على chapter + verse", detect("اصحاح يوحنا على التلاتة عدد ستاشر"), ["John 3:16|reference"]);
    t.eq("على digits", detect("مزمور على ٢٣"), ["Psalms 23|reference"]);
    t.eq("على no number", detect("يوحنا على الصليب كان واقف"), &none);
    t.eq("psalm al-", detect("المزمور الـ ٢٣"), ["Psalms 23|reference"]);
    t.eq("to end of chapter", detect("رومية ٨ من عدد ٢٨ لحد آخر الأصحاح"), ["Romans 8:28-39|reference"]);
    t.eq("to end lil-akher", detect("رومية ٨ من ٣١ للآخر"), ["Romans 8:31-39|reference"]);
    t.eq("consecutive و", detect("يوحنا ٣ عدد ١٦ و ١٧"), ["John 3:16-17|reference"]);
    t.eq("non-consecutive و ignored", detect("يوحنا ٣ عدد ١٦ و ٢٠"), ["John 3:16|reference"]);
    t.eq("feminine ordinal verse", detect("رومية ٨ الآية الحادية عشرة"), ["Romans 8:11|reference"]);
    t.eq("chronicles no al", detect("أخبار أيام التاني ٧ ١٤"), ["2 Chronicles 7:14|reference"]);
    t.eq("3 john digit", detect("٣ يوحنا ٤"), ["3 John 1:4|reference"]);
    t.eq("arabic decimal sep", detect("يوحنا ٣٫١٦"), ["John 3:16|reference"]);
    t.eq("revelation ta marbuta", detect("سفر الرؤية ٢١ ٤"), ["Revelation 21:4|reference"]);
    // context: book named first, verse later
    {
        let mut d = det();
        let a = labels(d.process_final("خلونا نفتح رومية الأصحاح الثامن", 1000.0));
        let b: Vec<String> = d.process_final("شوفوا عدد ثمانية وعشرين بيقول", 5000.0).into_iter().map(|c| format!("{}|{:?}", c.label_en, c.source).to_lowercase()).collect();
        t.eq("context chapter", a, ["Romans 8"]);
        t.eq("context verse", b, ["romans 8:28|context"]);
        let c = d.process_final("شوفوا عدد ثمانية وعشرين بيقول", 9000.0);
        t.eq("dedup", c.len(), 0);
    }
    // operator showed a verse manually: later "عدد ٥" means that chapter
    {
        let mut d = det();
        d.set_context(45, 12, 1000.0, None, false);
        t.eq("setContext", labels(d.process_final("شوفوا معايا عدد اتنين", 2000.0)), ["Romans 12:2"]);
    }
    // split across two final segments
    {
        let mut d = det();
        let a = labels(d.process_final("افتحوا معايا إنجيل يوحنا", 1000.0));
        let b = labels(d.process_final("الأصحاح التالت عدد ستاشر", 2000.0));
        t.eq("split segments", (a, b), (none.clone(), ["John 3:16"]));
    }
    // interim: not accepted while the number may still be growing
    {
        let mut d = det();
        t.eq("interim at end", d.process_interim("يوحنا ٣ ١", 1000.0).len(), 0);
        t.eq("interim complete, seen once: not yet", d.process_interim("يوحنا ٣ ١٦ لأنه", 1100.0).len(), 0);
        t.eq("interim complete, still there in the next preview", labels(d.process_interim("يوحنا ٣ ١٦ لأنه هكذا", 1150.0)), ["John 3:16"]);
        t.eq("final after interim no dup", d.process_final("يوحنا ٣ ١٦ لأنه هكذا", 1200.0).len(), 0);
    }
    // a preview's last word is often a guess at a word cut in half: what it seemed to say for one preview is not shown
    {
        let mut d = det();
        let mut got = Vec::new();
        for (t, x) in [(1000.0, "يوحنا ثلاثة"), (1700.0, "يوحنا ثلاثة ستة عام"), (2400.0, "يوحنا 316")] {
            got.extend(labels(d.process_interim(x, t)));
        }
        got.extend(labels(d.process_final("يوحنا ثلاثة ستة عشر", 3000.0)));
        t.eq("«ستة عام» on the way to «ستة عشر» is not John 3:6", got, ["John 3:16"]);
    }
    // Philippians as the speech model writes it
    t.eq("«فليب» is Philippians", detect("في فليب أربعة عدد واحد"), ["Philippians 4:1|reference"]);
    t.eq("«في ليبيا 4 عدد واحد» is Philippians 4:1", detect("في ليبيا 4 عدد واحد خلينا نقرا مع بعض"), ["Philippians 4:1|reference"]);
    t.eq("… Libya with a number and no verse is Libya", detect("كان في ليبيا 4 سنين وبعدين رجع"), &none);
    // Philemon as Soniox wrote it (18 Nov: «في لمون 1:5»). «حاجة» and «حجة» are words, not Haggai
    t.eq("«في لمون 1:5» is Philemon 1:5", detect("هنقرأ مع بعض في لمون 1:5."), ["Philemon 1:5|reference"]);
    t.eq("«حاجة 1:1» and «حجة 1:1» are not Haggai", [detect("طب خلينا نقرأ حاجة 1:1."), detect("وخلينا كمان نقرأ حجة 1:1.")], [none.clone(), none.clone()]);
    {
        let mut d = det();
        let a = labels(d.process_final("مفيش فليب خمسة فليب أربعة", 1000.0));
        t.eq("«مفيش فليب خمسة، فليب أربعة»: chapter four it is", a.last().cloned().into_iter().collect::<Vec<_>>(), ["Philippians 4"]);
        t.eq("… and «عدد واحد» in the next sentence is its verse", labels(d.process_final("عدد واحد بيقول الكتاب", 4000.0)), ["Philippians 4:1"]);
        d.process_final("رسالة الرسول", 20000.0);
        d.process_final("بولس الي اهلي فيليبي", 23000.0);
        t.eq("«الأصح رابع وعدد أربع» is chapter four, verse four", labels(d.process_final("الأصح رابع وعدد أربع", 27000.0)), ["Philippians 4:4"]);
    }
    // «إيه» / «ايه» is "what", not «آية»
    {
        let mut d = det();
        d.process_final("متى 28 عدد 19", 1000.0);
        d.process_final("النص اللي عايز يبقى شكله ايه", 30000.0);
        t.eq("\"what\" and then counting is not a verse", d.process_final("واحد اثنين ثلاثة", 34000.0).len(), 0);
        t.eq("«إيه 7» neither", d.process_final("إيه 7 دول", 40000.0).len(), 0);
        t.eq("«الآية 5» is", labels(d.process_final("شوف الآية 5", 50000.0)), ["Matthew 28:5"]);
        t.eq("«آية 7» is", labels(d.process_final("وفي آية 7", 60000.0)), ["Matthew 28:7"]);
    }
    // «103 عدد 3», the word «مزمور» missed: only the Psalms have a chapter 103. A guess, unless the Psalms are being read
    {
        let mut d = det();
        let lp = |c: Vec<Card>| c.into_iter().map(|x| (x.label_en, x.probable)).collect::<Vec<_>>();
        d.process_final("يوحنا 3 16", 1000.0);
        let c = d.process_final("102 - 103 - عدد 3 بيت", 30000.0);
        t.eq("a chapter number only the Psalms have, John in mind: a card to check, not John 3:3", lp(c), [("Psalms 103:3", true)]);
        d.process_final("مزمور 102 عدد 3", 40000.0);
        t.eq("… with the Psalms being read, for certain", lp(d.process_final("103 عدد 5", 50000.0)), [("Psalms 103:5", false)]);
        t.eq("… a number a book could have is left alone", labels(d.process_final("4 عدد 6", 60000.0)), ["Psalms 103:6"]);
    }
    // «برانين 13 عدد 8» for «عبرانيين 13 عدد 8» (12 Dec 2026, through Sameh's AI Speech Model)
    {
        let mut d = det();
        let lp = |c: Vec<Card>| c.into_iter().map(|x| (x.label_en, x.probable)).collect::<Vec<_>>();
        d.process_final("وتقول في اصحاح سبعه من انجيل يوحنا", 1000.0);
        t.eq("a book misheard by two letters, in the shape of a reference: that verse, as a card to check",
            lp(d.process_final("موجوده في برانين 13 عدد 8", 30000.0)), [("Hebrews 13:8", true)]);
        t.eq("… a name no book is near: that chapter of the book being read, as a card to check (not verse 28 of John 7)",
            lp(d.process_final("موجوده في رومانين 8 عدد 28", 60000.0)), [("John 8:28", true)]);
        t.eq("… the verse before in a reading is no chapter (and a guess does not change the chapter being read)",
            labels(d.process_final("عدد 15 عدد 16", 90000.0)), ["John 7:15", "John 7:16"]);
    }
    // «جون» is John said the English way: believed with chapter and verse together; "from verse 3" is a reading from there
    t.eq("جون with chapter and verse", detect("جون 3:14-17"), ["John 3:14-17|reference"]);
    t.eq("\"Jean 3:15 to 20\", as Soniox wrote \"John\"", detect("We're going to start off by reading Jean 3:15 to 20."), ["John 3:15-20|reference"]);
    {
        let mut d = det();
        t.eq("جون with a chapter alone is not believed", d.process_final("جون 3", 1000.0).len(), 0);
        let from = d.process_final("انجيل يوحنا اصحاح تلاتة وهنقرا من عدد خمسة", 200000.0).into_iter().find(|c| c.verse.is_some());
        t.eq("\"from verse 5\" is a reading that starts there", (from.as_ref().map(|c| c.label_en.clone()), from.as_ref().is_some_and(|c| c.from)), ("John 3:5", true));
        let one = d.process_final("انجيل لوقا اصحاح اتنين عدد عشرة", 400000.0).into_iter().next();
        t.eq("a verse on its own is not", one.map(|c| (c.label_en, c.from)), ("Luke 2:10", false));
        let range = d.process_final("رومية 8 من 28 الى 30", 600000.0).into_iter().next();
        t.eq("a range has its own end", range.map(|c| (c.label_en, c.from)), ("Romans 8:28-30", false));
    }
    // ---- English references
    t.eq("en john words", detect("turn with me to John chapter three verse sixteen"), ["John 3:16|reference"]);
    t.eq("en romans words", detect("Romans eight twenty eight says"), ["Romans 8:28|reference"]);
    t.eq("en first corinthians range", detect("First Corinthians thirteen four through seven"), ["1 Corinthians 13:4-7|reference"]);
    t.eq("en psalm 119", detect("Psalm one hundred nineteen verse one hundred five"), ["Psalms 119:105|reference"]);
    t.eq("en psalm hyphen", detect("Psalm twenty-three"), ["Psalms 23|reference"]);
    t.eq("en digits colon", detect("2 Corinthians 5:21 tells us"), ["2 Corinthians 5:21|reference"]);
    t.eq("en 1st john", detect("1st John 1 9"), ["1 John 1:9|reference"]);
    t.eq("en job as a word", detect("I started my job 2 years ago"), &none);
    t.eq("en mark as a word", detect("mark 3 things down"), &none);
    t.eq("en acts with verse", detect("Acts chapter 2 verse 38"), ["Acts 2:38|reference"]);
    t.eq("en lang flag", det().process_final("John 3 16 is amazing", 1.0).into_iter().next().and_then(|c| c.lang), "en");
    t.eq("ar lang flag", det().process_final("يوحنا ٣ ١٦", 1.0).into_iter().next().and_then(|c| c.lang), "ar");
    t.eq("en tokens", en_tokens("He that believeth hath everlasting life; whoever believes has"),
        ["he", "that", "believ", "has", "everlast", "lif", "whoever", "believ", "has"]);
    t.eq("is english", [is_english("he became sin for us"), is_english("يوحنا ٣ ١٦"), is_english("ok")], [true, false, false]);
    t.done("engine.test.js detect");
}

#[test]
fn planted_quotes() {
    // ---- quote matching with a couple of real Van Dyke verses planted in the fake Bible
    let mut t = Checks::default();
    let mut fb = fake_bible();
    fb.set_verse(43, 3, 16, "لأنه هكذا أحب الله العالم حتى بذل ابنه الوحيد، لكي لا يهلك كل من يؤمن به، بل تكون له الحياة الأبدية.");
    fb.set_verse(19, 23, 1, "الرب راعي فلا يعوزني شيء.");
    let mut qi = QuoteIndex::new(Tokenizer::Arabic);
    qi.add(43, 3, 16, fb.verse(43, 3, 16).unwrap_or(""));
    qi.add(19, 23, 1, fb.verse(19, 23, 1).unwrap_or(""));
    qi.add(1, 1, 1, "في البدء خلق الله السموات والارض.");
    qi.set_ready(true);
    let mut d = Detector::new(Arc::new(fb), DetectorOpts::default());
    d.set_quote_index(Arc::new(qi));
    let src = |c: Vec<Card>| c.into_iter().map(|c| format!("{}|{:?}", c.label_en, c.source).replace("Quote", "quote")).collect::<Vec<_>>();
    t.eq("planted quote John", src(d.process_final("زي ما الكتاب بيقول لأنه هكذا أحب الله العالم حتى بذل", 1000.0)), ["John 3:16|quote"]);
    t.eq("planted quote Psalm", labels(d.process_final("الرب راعي فلا يعوزني", 2000.0)), ["Psalms 23:1"]);
    t.eq("planted no false", d.process_final("الله بيحب العالم كله والناس كلها", 3000.0).len(), 0);
    t.done("engine.test.js planted quotes");
}

#[test]
fn english_quotes() {
    // ---- English quotes (real KJV + a few World English Bible verses planted in a copy)
    let mut t = Checks::default();
    let kjv = bible("en_kjv.json");
    let mut web = bible("en_kjv.json");
    web.set_verse(47, 5, 21, "For him who knew no sin he made to be sin on our behalf; so that in him we might become the righteousness of God.");
    web.set_verse(43, 3, 16, "For God so loved the world, that he gave his one and only Son, that whoever believes in him should not perish, but have eternal life.");
    web.set_verse(24, 29, 11, "For I know the thoughts that I think toward you,” says Yahweh, “thoughts of peace, and not of evil, to give you hope and a future.");
    let ar_b = arc_bible("ar_svd.json");
    let mut q_en = QuoteIndex::new(Tokenizer::English);
    q_en.build(&[&kjv, &web]);
    let q_en = Arc::new(q_en);
    let say = |lines: &[&str]| -> Vec<String> {
        let mut d = Detector::new(ar_b.clone(), DetectorOpts { quotes: true, ..Default::default() });
        d.set_english_quote_index(q_en.clone());
        let mut t = 1000.0;
        let mut out = Vec::new();
        for l in lines {
            t += 3000.0;
            for c in d.process_final(l, t) {
                let v = serde_json::to_value(&c).unwrap_or_default();
                out.push(format!("{}|{}|{}", c.label_en, v["source"].as_str().unwrap_or(""), v["lang"].as_str().unwrap_or("")));
            }
        }
        out
    };
    t.eq("EN quote: user example (modern wording)", say(&["he became sin for us so that we might become the righteousness of God"]), ["2 Corinthians 5:21|quote|en"]);
    t.eq("EN quote: KJV wording", say(&["for God so loved the world that he gave his only begotten son"]), ["John 3:16|quote|en"]);
    t.eq("EN quote: NIV-style wording", say(&["God so loved the world that he gave his one and only son"]), ["John 3:16|quote|en"]);
    t.eq("EN quote: Philippians 4:13", say(&["I can do all things through Christ who strengthens me"]), ["Philippians 4:13|quote|en"]);
    t.eq("EN quote: Romans 8:28", say(&["and we know that all things work together for good to them that love God"]), ["Romans 8:28|quote|en"]);
    t.eq("EN quote: Yahweh = the Lord", say(&["for I know the thoughts that I think toward you says the Lord thoughts of peace"]), ["Jeremiah 29:11|quote|en"]);
    t.eq("EN quote across two sentences", say(&["the Lord is my shepherd", "I shall not want"]), ["Psalms 23:1|quote|en"]);
    t.eq("EN ordinary sermon talk", say(&["good morning church it is so good to see everyone today", "let's open our Bibles and pray together",
        "God loves you and he has a plan for your life", "the love of God is amazing", "we are going to talk about faith today",
        "in the name of the Father and of the Son and of the Holy Spirit amen"]), Vec::<String>::new());
    t.eq("EN reference spoken in English is flagged English", say(&["turn to Romans 8 28"]), ["Romans 8:28|reference|en"]);
    // ---- quote matching against the real Bible
    let rb = arc_bible("ar_svd.json");
    t.eq("real John 3:16 exists", rb.verse(43, 3, 16).is_some(), true);
    let mut qi = QuoteIndex::new(Tokenizer::Arabic);
    qi.build(&[&rb]);
    let mut d = Detector::new(rb.clone(), DetectorOpts::default());
    d.set_quote_index(Arc::new(qi));
    let r = d.process_final("زي ما الكتاب بيقول لأنه هكذا أحب الله العالم حتى بذل ابنه الوحيد", 1000.0);
    t.eq("quote John 3:16", r.into_iter().map(|c| format!("{}|{}", c.label_en, if c.source == Source::Quote { "quote" } else { "?" })).collect::<Vec<_>>(), ["John 3:16|quote"]);
    t.eq("quote Psalm 23:1", labels(d.process_final("الرب راعي فلا يعوزني شيء", 2000.0)), ["Psalms 23:1"]);
    t.eq("no false quote", d.process_final("النهارده الجو حلو والناس كلها جت الكنيسة بدري", 3000.0).len(), 0);
    t.done("engine.test.js quotes");
}

#[test]
fn forgiving_search() {
    let mut t = Checks::default();
    let slides = [
        "اضاءت علينا انوار حبك لينا يا ابانا شكرا ليك حبتنا فى ابنك يسوع",
        "يا ابانا شكرا ليك حبتنا فى ابنك يسوع يا ابانا حمدا ليك اقبل حبنا فى يسوع",
        "أنا حضني فاتحة يا إبنى ليك وفى قلبى حب وشوق إليك",
        "مديون للحب أنا مديون لك",
        "ما أحلى الإخوة متجمعين بيهللوا تعال الأمين",
        "الرب راعي فلا يعوزني شيء في مراع خضر يربضني",
    ];
    let mut fi = FuzzyQuoteIndex::new(Tokenizer::Arabic);
    fi.build_from(slides.iter().enumerate().map(|(i, s)| (i as i64, 0, 0, *s)));
    let top = |q: &str| fi.search(q, &SearchOpts { limit: Some(3), ..Default::default() }).first().map_or(-1, |r| r.id[0]);
    t.eq("search: «يا ابانا حمدن ليك حبتا في» (the user, 8 Dec) finds the slide with «يا ابانا حمدا ليك اقبل حبنا»", top("يا ابانا حمدن ليك حبتا في"), 1);
    t.eq("search: «ذ» for «ز»", top("الرب راعي فلا يعوذني"), 5);
    t.eq("search: «ص» for «س», «ك» for «ق»", top("مسيون للحب انا مديون لق"), 3);
    t.eq("search: words in another order", top("شيء يعوزني فلا الرب"), 5);
    t.eq("search: «محلى» for «ما أحلى»", top("محلى الاخوه متجمعين"), 4);
    t.eq("search: nothing like it", fi.search("كمبيوتر طابعة شاشة", &SearchOpts::default()).len(), 0);
    t.done("engine.test.js search");
}

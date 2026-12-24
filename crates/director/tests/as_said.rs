//! Verses as they are really said: the user's notes after the 19 Dec 2026 service ("Showed John 14:9 very late. Skip filler
//! words in verse matching", "Allow it to find both a song card and the verse card and to show the verse if it was close
//! enough", "Add an exact match slider"), each with the few words that failed. The numbers over whole services: NOTES.md.

mod common;
use aca_director::{Settings, ShowRef};
use aca_text::{Passage, qtokens, ref_label};
use common::{Checks, Desk};
use serde_json::{Value, json};

const JOHN: u8 = 43;

fn desk() -> Desk {
    Desk::new(json!({}))
}
/// what went up for these sentences, each 3 s after the one before
fn up(over: Value, texts: &[&str]) -> Vec<String> {
    let mut k = Desk::new(over);
    texts.iter().for_each(|t| {
        k.say(t, 3.0);
    });
    k.labels()
}

#[test]
fn what_is_said_between_the_words() {
    let mut c = Checks::default();
    // the same verse with «إيه؟», «ها», «هللويا», «آآ», «يعني», «يا إخوة», and words said again, as without them
    for (plain, said, verse) in [
        ("مجرب في كل شيء مثلنا بلا خطية", "مجرب في كل إيه؟ في كل شيء. هللويا. مثلنا بلا إيه؟ بلا خطية", "Hebrews 4:15"),
        ("فقبلوا كلامه بفرح واعتمدوا", "فقبلوا إيه؟ كلامه ها بفرح يعني واعتمدوا", "Acts 2:41"),
        ("لأن أجرة الخطية هي موت", "لأن أجرة الخطية هي إيه يا إخوة؟ هي موت", "Romans 6:23"),
        ("وجميع الذين لمسوه نالوا الشفاء", "وجميع الذين لمسوه إيه؟ آآ نالوا الشفاء", "Matthew 14:36"),
    ] {
        c.eq(&format!("{verse}: with what is said between its words as without"), (up(json!({}), &[plain]), up(json!({}), &[said])), ([verse], [verse]));
    }
    // John 14:8, 9: the chapter word was misheard («فصحى»), three words of 14:9 are enough in a chapter just named, and it is
    // up before the sentence ends (it came when the sentence did, two seconds later; 14:8 not at all)
    let mut k = desk();
    k.say("يقول له أرنا الآب وإيه؟", 3.0);
    k.say("فصحى 14 من إنجيل يوحنا.", 3.0);
    k.say("قال له كده أرنا الآب وإيه؟", 3.0);
    k.read("كفايانا إحنا مش عايزين حاجة غير نشوفه", 0.3);
    k.say("كفايانا إحنا مش عايزين حاجة غير نشوفه عارفين رد عليهم وقال لهم إيه؟", 0.5);
    let t = k.t();
    k.read("من رآني فقد رأى إيه فقد رأى الآب", 0.3);
    c.eq("John 14:8, then 14:9 while it is being said", k.labels(), ["John 14:8", "John 14:9"]);
    c.eq("… by its fifth word", k.shows.last().is_some_and(|s| s.t <= t + 1.6), true);
    // a quote is known by its first three words when no other verse has them, and by the first three of what somebody says in
    // it; not «يا سيد تعال», which is a prayer too
    let mut k = desk();
    k.read("يقول يوسف غصن شجرة", 0.3);
    k.hear("يقول يوسف غصن شجرة مث", 0.3);
    c.eq("Genesis 49:22 by its third word", k.labels(), ["Genesis 49:22"]);
    c.eq("… and what is said in a verse", up(json!({}), &["والرب قال لهم اشربوا منها كلكم"]), ["Matthew 26:27"]);
    c.eq("… not a prayer", up(json!({}), &["يا سيد تعال وسطنا"]), [] as [&str; 0]);
    // a quote in short pieces is the verse all of them are, not the one the first was taken for
    c.eq("«ونادى بصوت عظيم.» «لعازر.» «هلم خارجا.»", up(json!({}), &["ونادى بصوت عظيم.", "لعازر.", "هلم خارجا."]), ["John 11:43"]);
    // two verses in one breath, not a third with as many of the words here and there (Mark 16:6)
    c.eq("Luke 24:5, 6 together", up(json!({}), &["والملايكة قالوا لها أنت جاية تطلبي إيه الحي بين الأموات ليس هو هاهنا لكنه إيه قام"]), ["Luke 24:5-6"]);
    // a verse begun right after one that is up
    let mut k = desk();
    k.say("كل شيء به كان وبغيره لم يكن شيء مما كان", 3.0);
    k.say("كل شيء به كان وبغيره لم. الخالق حامل كل الأشياء بإيه؟", 3.0);
    k.say("بكلمة قدرته. هللويا.", 3.0);
    c.eq("John 1:3 up, then Hebrews 1:3", k.labels(), ["John 1:3", "Hebrews 1:3"]);
    // «وتدعين اسمه …» is said of many: the name says of whom, and Genesis 16:11, Ishmael, is not up before it
    let mut k = desk();
    k.read("قال لها ستلدين ابنا وتدعين اسمه إيه يسوع وجاي", 0.3);
    c.eq("«… وتدعين اسمه إيه؟ يسوع»", k.labels(), ["Matthew 1:21"]);
    // «والآية اللي قبليها»: before the verse just quoted, not before the one on the screen
    let mut k = desk();
    k.show(ShowRef::verse(44, 3, 6), "card");
    k.d.settings = Settings::new(json!({ "autoShow": true, "autoShowQuotes": false, "catchQuotes": true, "navFollow": true }));
    k.say("الابن الوحيد الذي هو في حضن إيه الآب طب والآية اللي قبليها", 6.0);
    c.eq("the verse before the one just quoted", k.last_label(), "John 1:17");
    c.done("what is said between the words");
}

#[test]
fn a_saying_that_stands_in_several_places() {
    let mut c = Checks::default();
    // half of it said, word for word: one of the places goes up
    for (t, v) in [
        ("للثعالب أوجرة ولطيور السماء أوكار وأما ابن الإنسان فليس له أين يسند رأسه", "Matthew 8:20"), // (Luke 9:58)
        ("الفقراء معكم في إيه؟ في كل حين وأما أنا فلست معكم في كل حين", "Matthew 26:11"),              // (Mark 14:7, John 12:8)
        ("ها العذراء تحبل وتلد ابنا وتدعو اسمه عمانوئيل", "Isaiah 7:14"),                             // (Matthew 1:23)
        ("السماء والأرض تزولان ولكن كلامي لا يزول", "Matthew 24:35"),                                // (Mark 13:31, Luke 21:33)
        ("قال الرب لربي اجلس عن يميني حتى أضع أعداءك موطئا لقدميك", "Psalms 110:1"),                 // (Matthew 22:44, Mark 12:36, Hebrews 1:13)
        ("قال الجاهل في قلبه ليس إله", "Psalms 14:1"),                                               // (Psalm 53:1)
        ("السلام يا ملك اليهود", "Matthew 27:29"),                                                   // (Mark 15:18, John 19:3)
        ("لا تطفئ الروح", "1 Thessalonians 5:19"),                                                  // (written «لا تطفئوا»)
    ] {
        c.eq(t, up(json!({}), &[t]), [v]);
    }
    // … the one in the chapter on the screen
    let mut k = desk();
    k.show(ShowRef::verse(40, 1, 16), "card");
    k.say("هوذا العذراء تحبل وتلد ابنا ويدعون اسمه عمانوئيل", 6.0);
    c.eq("Matthew 1 is open", k.last_label(), "Matthew 1:23");
    // … and while it is being said, the word that tells two of them apart is waited for (Matthew 5:27 begins as 5:21 does)
    let mut k = desk();
    k.read("قد سمعتم أنه قيل للقدماء لا تقتل ومن قتل", 0.3);
    c.eq("Matthew 5:21 alone", k.labels(), ["Matthew 5:21"]);
    // (a verse that begins as the next one does is not both of them)
    let mut k = desk();
    k.read("باركوا الرب يا جميع جنوده خدامه العاملين مرضاته", 0.3);
    c.eq("Psalm 103:21, not 22 too", k.labels(), ["Psalms 103:21"]);
    c.eq("a psalm, not 1 Chronicles 16:34", up(json!({}), &["احمدوا الرب لأنه صالح لأن إلى الأبد رحمته"]), ["Psalms 136:1"]);
    // … not a phrase that several verses share, nor words that begin a verse in fifty places
    for t in ["ويقول التلميذ الذي كان يسوع إيه؟ يحبه", "وكلم الرب موسى قائلا", "وكان إلي كلام الرب قائلا"] {
        c.eq(t, up(json!({}), &[t]), [] as [&str; 0]);
    }
    c.done("a saying that stands in several places");
}

/// Verses everybody knows, said word by word: as they are written, and with something said after every second word. Each is up,
/// the right one, by its eighth word. (Of the 1,500 quoted most in 736 hours of sermons, so said, 1,494 were; with something
/// said between, 1,492 against 1,438 by the old rules.)
#[test]
fn verses_everybody_knows() {
    const VERSES: &[(i64, i64, i64)] = &[
        (1, 1, 1), (6, 1, 9), (19, 23, 1), (19, 23, 4), (19, 27, 1), (19, 34, 8), (19, 46, 1), (19, 51, 10), (19, 91, 1), (19, 121, 1), (19, 133, 1), (20, 3, 5), (23, 7, 14),
        (23, 9, 2), (23, 9, 6), (23, 40, 31), (23, 53, 5), (24, 29, 11), (40, 1, 21), (40, 2, 2), (40, 5, 3), (40, 6, 33), (40, 11, 28), (42, 1, 35), (42, 1, 37), (42, 2, 10), (42, 2, 14),
        (43, 1, 1), (43, 1, 14), (43, 3, 16), (43, 8, 32), (43, 10, 10), (43, 11, 25), (43, 14, 6), (43, 14, 27), (43, 16, 33), (44, 1, 8), (44, 16, 31), (45, 3, 23), (45, 5, 8),
        (45, 6, 23), (45, 8, 1), (45, 8, 28), (45, 12, 1), (46, 13, 4), (46, 15, 55), (47, 5, 17), (47, 12, 9), (48, 2, 20), (48, 4, 4), (48, 5, 22), (49, 2, 8), (49, 6, 10), (50, 2, 6),
        (50, 4, 4), (50, 4, 6), (50, 4, 13), (50, 4, 19), (54, 3, 16), (55, 1, 7), (58, 4, 12), (58, 11, 1), (58, 12, 1), (58, 13, 8), (59, 1, 17), (60, 5, 7), (62, 1, 9), (66, 3, 20), (66, 21, 4),
    ];
    let mut c = Checks::default();
    for &(b, ch, v) in VERSES {
        let words = qtokens(common::WORLD.ar.verse(b, ch, v).unwrap_or(""));
        let label = ref_label(&Passage { book: b as u8, chapter: Some(ch), verse: Some(v), verse_end: None }, true, false);
        for between in [&[] as &[&str], &["إيه", "ها", "يعني", "هللويا"]] {
            let mut k = desk();
            let mut said = String::new();
            for (i, w) in words.iter().take(8).enumerate() {
                said = format!("{said} {w}");
                k.hear(said.trim(), 0.3);
                if i % 2 == 1 && !between.is_empty() {
                    said = format!("{said} {}", between[i / 2 % between.len()]);
                    k.hear(said.trim(), 0.3);
                }
            }
            if k.shows.is_empty() {
                k.say(said.trim(), 0.5); // (all of a short one)
            }
            c.eq(&format!("{label}{}", if between.is_empty() { "" } else { ", with words between" }), k.labels().first().cloned(), Some(label.clone()));
        }
    }
    c.done("verses everybody knows");
}

#[test]
fn talk_puts_nothing_up() {
    let mut c = Checks::default();
    for t in [
        "وده وسط الشعب يقول له مش أخطأ ولكن أخطأنا قول للرب",               // was Mark 10:29
        "إذا كان أبويا السماوي هو اللي بيهتم بالعصافير فكان بالحري يهتم بأولاده إزاي", // Ezekiel 15:5
        "هنقول عنه كان في بطن أمه تسع شهور قبل أن يأتي ويولد صح",          // Deuteronomy 21:13
        "أنت اتبعت عبد وهتروح تشتغل عبد في بيت رئيس الشرطة",               // Genesis 41:10
        "فيه قاضي جالس على على الكرسي",                                  // 1 Kings 1:46
        "لكن نجينا من الشرير في المسيح يسوع ربنا",                         // Romans 8:39, after the Lord's Prayer
        "هنقرا من رسالة بولس الرسول إلى أهل أفسس الأصحاح السادس", // Ephesians 6:24, which ends with «-كتبت إلى أهل أفسس من رومية …-»
        "تعالوا نفتح رسالة بولس إلى أهل فيلبي أصحاح أربعة",         // Philippians 4:23, the same
        "يا رب اسمعنا وارحمنا واغفر لنا خطايانا",                   // Luke 11:4
        "مبارك أنت أيها المسيح إلهنا",                              // 1 Chronicles 29:10
    ] {
        c.eq(t, up(json!({}), &[t]), [] as [&str; 0]);
    }
    // … and what sounds like a short verse is not it: «لا تزن», Exodus 20:14
    c.eq("«لا تظن»", (up(json!({}), &["بس لا تظن إن الموضوع سهل"]), up(json!({}), &["الوصية بتقول لا تزني"])), ([] as [&str; 0], ["Exodus 20:14"]));
    // a verse whose words are being sung (the brain says so) has its card, and does not go up over the singing
    let mut k = desk();
    k.d.sung = true;
    k.say("الرب راعي فلا يعوزني شيء", 3.0);
    c.eq("sung: a card only", (k.labels(), k.card_labels(), k.held.clone()), ([] as [&str; 0], ["Psalms 23:1"], ["it is being sung"]));
    c.done("talk puts nothing up");
}

#[test]
fn how_exact_a_quote_must_be() {
    let mut c = Checks::default();
    // at each place of the slider, 1 (loose) to 5 (exact): is it up?
    let at = |t: &str| -> Vec<bool> { (1..=5).map(|n| !up(json!({ "quoteMatch": n }), &[t]).is_empty()).collect() };
    let (y, n) = (true, false);
    c.eq("four words of 1 Peter 4:3, as they are written", at("زمان الحياة الذي مضى"), [y, y, n, n, n]);
    c.eq("three words that begin a verse, and no other", at("يوسف غصن شجرة"), [y, y, y, n, n]);
    c.eq("four words of Isaiah 53:5, a third of it", at("وهو مجروح لأجل معاصينا"), [y, y, y, n, n]);
    c.eq("half of it", at("وهو مجروح لأجل معاصينا مسحوق لأجل آثامنا"), [y, y, y, y, n]);
    c.eq("all of it", at("وهو مجروح لأجل معاصينا مسحوق لأجل آثامنا تأديب سلامنا عليه وبحبره شفينا"), [y, y, y, y, y]);
    c.eq("a short verse, whole", at("بكى يسوع"), [y, y, y, y, y]);
    c.eq("a verse named by its reference", at("إنجيل يوحنا الإصحاح الثالث والعدد استاشر"), [y, y, y, y, y]);
    c.eq("the setting not there, or not a number: as in the middle", (up(json!({}), &["زمان الحياة الذي مضى"]), up(json!({ "quoteMatch": "x" }), &["زمان الحياة الذي مضى"])), ([] as [&str; 0], [] as [&str; 0]));
    // moved while listening: from the next sentence on; a verse that only had its card goes up when it is said again
    let mut k = Desk::new(json!({ "quoteMatch": 5 }));
    k.say("وهو مجروح لأجل معاصينا", 3.0);
    c.eq("exact: its card", (k.labels(), k.card_labels()), ([] as [&str; 0], ["Isaiah 53:5"]));
    k.d.settings = Settings::new(json!({ "autoShow": true, "autoShowQuotes": true, "catchQuotes": true, "navFollow": true, "readAlong": true, "readEnd": true, "quoteMatch": 3 }));
    k.say("وهو مجروح لأجل معاصينا", 20.0);
    c.eq("moved to the middle: up, with no second card", (k.labels(), k.cards.len()), (["Isaiah 53:5"], 1));
    // reading on is not a quote: at the exact end too the next verse goes up as it is read
    let mut k = Desk::new(json!({ "quoteMatch": 5 }));
    k.say("افتحوا معايا انجيل يوحنا الاصحاح الرابع عدد 3", 6.0);
    k.say("ترك اليهودية ومضى أيضا إلى الجليل.", 6.0);
    k.say("وكان لا بد له أن يجتاز السامرة.", 6.0);
    c.eq("a reading is followed at every place of the slider", k.covered(JOHN, 4).contains(&4), true);
    c.done("how exact a quote must be");
}

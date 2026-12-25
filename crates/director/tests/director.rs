//! test/director.test.js (the old app), ported check for check: the rules for what goes on the screen by itself
//! (auto-show, following a reading, set prayers, guessed book names, Hold and Back), on the real Bible in data/ with a
//! clock of its own, and replays of what the speech engines wrote for sermon clips (tests/data/fixtures: each sentence,
//! and the words as they arrived, with their time in the recording).

mod common;
use aca_director::{FinalOpts, ShowRef};
use aca_quotes::is_english;
use aca_text::{lang_runs, strip_tashkeel};
use common::{Checks, Desk, WORLD, found_labels, test_data};
use serde_json::{Value, json};

const JOHN: u8 = 43;
const ROMANS: u8 = 45;
const PSALMS: u8 = 19;

fn verse(b: u8, c: i64, v: i64) -> String {
    strip_tashkeel(WORLD.ar.verse(b as i64, c, v).unwrap_or(""))
}
/// the last English translation (asv)
fn english(b: u8, c: i64, v: i64) -> String {
    WORLD.en.last().and_then(|e| e.verse(b as i64, c, v)).unwrap_or("").to_string()
}
fn words(s: &str, from: usize, to: usize) -> String {
    let w: Vec<&str> = s.split(' ').collect();
    w[from.min(w.len())..to.min(w.len())].join(" ")
}
fn range(a: i64, b: i64) -> Vec<i64> {
    (a..=b).collect()
}
fn desk() -> Desk {
    Desk::new(json!({}))
}
fn at(k: &Desk, label: &str) -> Option<f64> {
    k.shows.iter().find(|x| x.label == label || x.label.starts_with(&format!("{label}-"))).map(|s| (s.t - 1000.0).round())
}

#[test]
fn passages_and_readings() {
    let mut c = Checks::default();
    // ---- a passage read verse by verse: every verse goes up, in order
    {
        let mut k = desk();
        k.say("افتحوا معايا انجيل يوحنا الاصحاح الرابع عدد 3", 6.0);
        c.eq("the announced verse goes up", k.last(), ("John 4:3", "auto-reference"));
        for v in 4..=12 {
            k.say(&verse(JOHN, 4, v), 6.0);
        }
        c.eq("reading on, a sentence a verse: none is skipped", k.covered(JOHN, 4), range(3, 12));
        c.eq("… and nothing else goes up", k.shows.iter().all(|s| s.r.book == JOHN && s.r.chapter == 4), true);
    }
    // ---- a hymn named by a verse's words («ترنيمة باركي يا نفسي الرب», 26 Nov: "it brought the psalm — but I said hymn"):
    //      the console found the hymn, so the verse does not go up, nor while the words are being said. (Its card comes
    //      beside the hymn's since 23 Dec 2026: "Allow it to find both a song card and the verse card".)
    {
        let w = verse(PSALMS, 103, 2).replace(['،', '.'], "");
        let mut alone = desk();
        alone.say(&w, 6.0);
        let mut named = desk();
        named.go(named.t() + 6.0);
        named.d.final_(&format!("ترنيمة {w}"), false, None, Some(FinalOpts { hymn: true }));
        named.pump();
        let mut live = desk();
        live.read(&format!("ترنيمة {w}"), 0.4);
        c.eq(
            "a hymn named by a verse's words: a card for the verse (Psalm 103:2), and nothing on the screen",
            (alone.cards.iter().any(|x| x.label == "Psalms 103:2"), named.cards.iter().map(|x| (x.label.clone(), x.auto)).collect::<Vec<_>>(), named.shows.len(), live.shows.len()),
            (true, [("Psalms 103:2", false)], 0, 0),
        );
    }
    // ---- one sentence that runs from a verse into the next: both are up
    {
        let mut k = desk();
        k.show(ShowRef::verse(JOHN, 4, 5), "card");
        k.say(&format!("{} {}", verse(JOHN, 4, 6), words(&verse(JOHN, 4, 7), 0, 7)), 6.0);
        c.eq("a sentence over two verses shows both", k.last_label(), "John 4:6-7");
        k.say(&format!("{} {}", words(&verse(JOHN, 4, 7), 7, 999), verse(JOHN, 4, 8)), 6.0);
        c.eq("… and the reading carries on from there", k.covered(JOHN, 4).contains(&8), true);
    }
    // ---- the reader is two verses on (the one between was not caught): it goes up with the one that was skipped
    {
        let mut k = desk();
        k.show(ShowRef::verse(JOHN, 4, 3), "card");
        k.say(&verse(JOHN, 4, 5), 6.0);
        c.eq("a quote two verses on shows the skipped verse too", k.last(), ("John 4:4-5", "auto-quote+"));
        let mut far = desk();
        far.show(ShowRef::verse(JOHN, 4, 3), "card");
        far.say(&verse(JOHN, 4, 5), 300.0);
        c.eq("… but not when the verse on screen has been up for minutes", far.last_label(), "John 4:5");
    }
    // ---- in a reading the screen moves on as each verse ends, and goes back if the reader stops there
    {
        let mut k = desk();
        k.show(ShowRef::verse(JOHN, 4, 7), "card");
        k.say(&verse(JOHN, 4, 8), 6.0); // 7 -> 8: two in a row, a reading
        k.read(&verse(JOHN, 4, 9), 0.4);
        let at9 = k.shows.iter().find(|s| s.label == "John 4:9").map(|s| s.why.clone());
        let at10 = k.shows.iter().find(|s| s.label == "John 4:10").map(|s| s.why.clone());
        c.eq("the next verse is followed from the words as they arrive", at9, "read-along");
        c.eq("at the last words of the verse on screen, the next one goes up", at10, "end-of-verse");
        k.read(&verse(JOHN, 4, 10), 0.4); // he reads it: it stays, and 11 goes up at its end
        c.eq(
            "he reads on: it stays, and the one after goes up at its end",
            (k.shows.iter().any(|s| s.why == "reading-stopped"), k.last()),
            (false, ("John 4:11", "end-of-verse")),
        );
        k.say(&verse(JOHN, 4, 10), 1.0); // (the finished sentence of verse 10 arrives)
        k.say("وهنا بقى يا جماعه عايز اقول لكم حاجه مهمه جدا عن الموضوع ده النهارده", 10.0);
        c.eq("he stops reading there: back to the verse he ended on", k.last(), ("John 4:10", "reading-stopped"));
        let mut off = Desk::new(json!({ "readEnd": false }));
        off.show(ShowRef::verse(JOHN, 4, 7), "card");
        off.say(&verse(JOHN, 4, 8), 6.0);
        off.read(&verse(JOHN, 4, 9), 0.4);
        c.eq("with \"move on as each verse ends\" off, it waits for the next verse to begin", off.shows.iter().any(|s| s.why == "end-of-verse"), false);
    }
    // ---- an announced passage ends where it was said to end
    {
        let mut k = desk();
        k.say("انجيل يوحنا الاصحاح 4 من عدد 3 الى عدد 6", 6.0);
        c.eq("a long passage goes up a verse at a time", k.last_label(), "John 4:3");
        for v in [4, 5, 6] {
            k.read(&verse(JOHN, 4, v), 0.4);
        }
        c.eq(
            "… and the screen does not run on past its last verse",
            (k.covered(JOHN, 4), k.shows.iter().any(|s| s.label == "John 4:7")),
            (vec![3, 4, 5, 6], false),
        );
    }
    // ---- a chapter announced without a verse, then its opening words
    {
        let mut k = desk();
        k.say("وعلشان كده بيقول في مزمور 46", 6.0);
        c.eq("a chapter alone is a card, not a screen", (k.shows.len(), k.card_labels()), (0, ["Psalms 46"]));
        k.say("الله لنا ملجا وقوه عونا في الضيقات وجد شديدا", 6.0);
        c.eq("its opening words put the verse up", k.last(), ("Psalms 46:1", "chapter-opening"));
        let mut late = desk();
        late.say("وعلشان كده بيقول في مزمور 46", 6.0);
        late.say("ونعمة ربنا تكون معاكم كلكم النهارده يا احبائي في المسيح", 90.0);
        c.eq("… only for a minute, and only for its own words", late.shows.len(), 0);
    }
    // ---- guesses: a card to check, never the screen
    {
        let mut k = desk();
        k.say("في الصومين الاول اصحاح ثلاثه وعدد واحد", 6.0);
        c.eq("a book name that was only guessed never goes up by itself", (k.shows.len(), k.card_labels()), (0, ["1 Samuel 3:1?"]));
        k.say(&verse(9, 3, 1), 6.0);
        c.eq("… but the verse itself, quoted, does", k.last_label(), "1 Samuel 3:1");
    }
    c.done("passages and readings");
}

#[test]
fn prayers_hold_back() {
    let mut c = Checks::default();
    // ---- set prayers
    {
        let mut k = desk();
        k.show(ShowRef::verse(JOHN, 4, 3), "card");
        k.say("وعدد ثلاثه باسم الاب والابن اروح القدس الاله الواحد امين", 6.0);
        c.eq("the Trinitarian formula (misheard) changes nothing", (k.last_label(), k.cards.len()), ("John 4:3", 0));
        k.say("نصلي مع بعض ابانا الذي في السموات ليتقدس اسمك ليات ملكوتك", 6.0);
        let cs: Vec<String> = k.cards.iter().map(|x| format!("{}:{}", x.label, x.source)).collect();
        c.eq("the Lord's Prayer: a card for its passage, the screen stays as it is", (k.last_label(), cs), ("John 4:3", ["Matthew 6:9-13:phrase"]));
        let mut b = desk();
        b.say("نعمة ربنا يسوع المسيح ومحبة الله وشركة الروح القدس مع جميعكم امين", 6.0);
        let cs: Vec<String> = b.cards.iter().map(|x| format!("{}:{}", x.label, x.source)).collect();
        c.eq("the benediction is a card only", (b.shows.len(), cs), (0, ["2 Corinthians 13:14:phrase"]));
        let mut only = Desk::new(json!({ "cardOnly": ["43:3:16"] }));
        only.say(&verse(JOHN, 3, 16), 6.0);
        c.eq("\"Card only\" on a verse: quoted words never show it", (only.shows.len(), only.card_labels()), (0, ["John 3:16"]));
        only.say("انجيل يوحنا الاصحاح الثالث عدد 16", 100.0);
        c.eq("… a spoken reference still does", only.last_label(), "John 3:16");
    }
    // ---- Hold, late sentences, Back
    {
        let mut k = desk();
        k.d.hold = true;
        k.say("رساله روميه الاصحاح 8 عدد 28", 6.0);
        k.say(&verse(JOHN, 3, 16), 6.0);
        c.eq("Hold: verses are still listed, nothing goes up", (k.shows.len(), k.card_labels()), (0, ["Romans 8:28", "John 3:16"]));
        k.d.hold = false;
        k.say("رساله روميه الاصحاح 8 عدد 31", 100.0);
        c.eq("Hold off: it goes up again", k.last_label(), "Romans 8:31");

        let mut l = desk();
        l.d.final_("رساله روميه الاصحاح 8 عدد 28", true, None, None);
        l.pump();
        c.eq("a sentence that arrives late (the model was loading) is listed, not shown", (l.shows.len(), l.cards.len()), (0, 1));

        let mut u = desk();
        u.show(ShowRef::verse(JOHN, 4, 5), "card");
        u.say(&verse(JOHN, 4, 6), 6.0);
        c.eq("(the reading moves the screen on)", u.last_label(), "John 4:6");
        u.on_screen("show", Some(ShowRef::verse(JOHN, 4, 5)), true); // the operator pressed Back
        c.eq(
            "Back: the rules carry on from the screen that came back",
            (u.d.current.map(|x| x.verse), u.d.detector.context.map(|x| x.chapter)),
            (5, 4),
        );
        let n = u.shows.len();
        u.say(&verse(JOHN, 4, 6), 20.0);
        c.eq("… and do not put the verse that was taken off straight back", u.shows.len(), n);
        u.say(&verse(JOHN, 4, 6), 120.0);
        c.eq("… until a minute has passed", u.last_label(), "John 4:6");
        let before = u.shows.len();
        u.on_screen("show", Some(ShowRef::verse(JOHN, 4, 6)), false); // our own show, coming back from the server
        c.eq("the echo of its own screen is not news", u.d.shows.len(), before + 1);
        u.on_screen("show", Some(ShowRef::verse(ROMANS, 8, 28)), false); // another console or the phone
        c.eq("a screen from elsewhere is taken in", (u.d.current.map(|x| x.book), u.d.detector.context.map(|x| x.book)), (ROMANS, ROMANS));
    }
    c.done("prayers, Hold, Back");
}

#[test]
fn sermon_clips() {
    let mut c = Checks::default();
    {
        let k = Desk::replay("john4-elevenlabs.jsonl", json!({}), |_| {}); // John 4:3-17 read aloud; ElevenLabs Live
        c.eq(
            "John 4 reading (ElevenLabs): every verse from 3 to 17 goes up",
            k.covered(JOHN, 4).into_iter().filter(|&v| v <= 17).collect::<Vec<_>>(),
            range(3, 17),
        );
        c.eq("… most of them as the verse before ends", k.shows.iter().filter(|s| s.why == "end-of-verse").count() >= 10, true);
        c.eq("… and nothing but John 4", k.shows.iter().all(|s| s.r.book == JOHN && s.r.chapter == 4), true);
        let s = Desk::replay("john4-local-sentences.jsonl", json!({}), |_| {});
        c.eq(
            "John 4 reading (model on this PC, sentences only): every verse from 3 to 17",
            s.covered(JOHN, 4).into_iter().filter(|&v| v <= 17).collect::<Vec<_>>(),
            range(3, 17),
        );
        let off = Desk::replay("john4-elevenlabs.jsonl", json!({ "autoShow": false, "autoShowQuotes": false, "readAlong": false }), |_| {});
        c.eq("(a replay under Hold shows nothing)", off.shows.len(), 0);
    }
    for (file, name) in [("habakkuk-psalm46-local.jsonl", "model on this PC"), ("habakkuk-psalm46-elevenlabs.jsonl", "ElevenLabs")] {
        let k = Desk::replay(file, json!({}), |_| {}); // «ارجع معايا لحبقوك 3 17» … «مزمور 46 الله لنا ملجأ»
        let (hab, ps) = (at(&k, "Habakkuk 3:17"), at(&k, "Psalms 46:1"));
        c.eq(&format!("Habakkuk 3:17 as soon as it is announced ({name})"), hab.is_some_and(|h| h < 30.0), true);
        c.eq(&format!("Psalm 46:1 from its opening words ({name})"), ps.is_some_and(|p| p < 125.0), true);
        c.eq(&format!("… and no other book on the screen ({name})"), k.shows.iter().all(|s| [35, PSALMS].contains(&s.r.book)), true);
    }
    c.done("sermon clips");
}

// =====================================================================================
// Following a reading (version 3.3). What went wrong on 17 November: the first verse of an announced passage stayed up
// while the second was read; the end of John 3:16 put John 3:15 up; a verse was left early on words two verses share.
// =====================================================================================
#[test]
fn following_a_reading() {
    let mut c = Checks::default();
    // ---- a passage announced with its end is followed from its first verse
    {
        let mut k = desk();
        k.say("انجيل يوحنا الاصحاح 3 من عدد 14 الى عدد 20", 6.0);
        c.eq("a passage is announced: its first verse goes up", k.last_label(), "John 3:14");
        k.read(&verse(JOHN, 3, 14), 0.4);
        c.eq("the first verse is read to its end: the second goes up", k.last(), ("John 3:15", "end-of-verse"));
        k.say(&verse(JOHN, 3, 14), 1.0);
        k.wait(6.0); // (a long breath)
        c.eq("a pause inside an announced passage changes nothing", k.last_label(), "John 3:15");
        k.read(&verse(JOHN, 3, 15), 0.4);
        c.eq("… and so on, verse by verse", k.last(), ("John 3:16", "end-of-verse"));
        k.say(&verse(JOHN, 3, 15), 1.0);
        k.read(&words(&verse(JOHN, 3, 16), 0, 13), 0.4);
        c.eq("verse 16 ends with the words of verse 15: they do not end it before it is read", k.last_label(), "John 3:16");
        k.read(&verse(JOHN, 3, 16), 0.4);
        c.eq("… its own ending does", k.last(), ("John 3:17", "end-of-verse"));
        k.say(&verse(JOHN, 3, 16), 1.0);
        for v in [17, 18, 19] {
            k.read(&verse(JOHN, 3, v), 0.4);
            k.say(&verse(JOHN, 3, v), 1.0);
        }
        k.read(&verse(JOHN, 3, 20), 0.4);
        c.eq("the passage stops where it was said to", (k.covered(JOHN, 3), k.last_label()), (range(14, 20), "John 3:20"));
        c.eq("… and never went back or ahead on the way", k.shows.iter().map(|x| x.r.verse).collect::<Vec<_>>(), range(14, 20));
    }
    // ---- how much before the end of a verse the next one goes up (Settings: "readLead", seconds)
    {
        let w14 = verse(JOHN, 3, 14);
        let n = w14.split(' ').count();
        let at = |lead: f64| {
            let mut k = Desk::new(json!({ "readLead": lead }));
            k.say("انجيل يوحنا الاصحاح 3 من عدد 14 الى عدد 20", 6.0);
            k.read(&words(&w14, 0, n - 2), 0.4);
            let early = k.last_label();
            k.read(&w14, 0.4);
            k.say(&w14, 1.0);
            k.read(&words(&verse(JOHN, 3, 15), 0, 6), 0.4);
            (early, k.last_label(), k.shows.iter().any(|x| x.why == "reading-stopped"))
        };
        c.eq("lead 0: two words before the end the verse is still up; it goes at its last word", at(0.0), ("John 3:14", "John 3:15", false));
        c.eq(
            "lead 1 s: the next verse is up two words before the end, and stays while the last words are read",
            at(1.0),
            ("John 3:15", "John 3:15", false),
        );
        let mut k = Desk::new(json!({ "readLead": 3 }));
        k.say("انجيل يوحنا الاصحاح 3 من عدد 14 الى عدد 20", 6.0);
        k.read(&words(&w14, 0, 4), 0.4);
        c.eq("a long lead does not move on at the start of a verse", k.last_label(), "John 3:14");
    }
    // ---- a reference said again brings the verse back (17 Nov: "can you bring that back up? Matthew 28, 19" did nothing)
    {
        let mut k = desk();
        k.say("What is that? Matthew 28 19.", 6.0);
        k.say("Matthew 28 19 says go and make disciples", 20.0);
        c.eq("said again while it is on the screen: nothing new", (k.labels(), k.cards.len()), (["Matthew 28:19"], 1));
        k.say("The next verse.", 10.0);
        c.eq("(\"the next verse\" moves on)", k.last_label(), "Matthew 28:20");
        k.say("Can you bring that back up? Matthew 28, 19.", 30.0);
        c.eq("said again when another verse is up: it comes back", k.last_label(), "Matthew 28:19");
    }
    // ---- 2 Dec, the demonstration at church: «هأنذا» said as «أنا ذا» / «ها أنا ذا», and Soniox's "Forgot so love the world"
    {
        let mut k = desk();
        k.say("لأني أنا ذا صانع أمر جديدًا.", 6.0);
        k.say("الآن يمضي.", 2.0);
        c.eq("a quote in two breaths, neither enough alone: «لأني أنا ذا صانع أمر جديدًا.» … «الآن يمضي.» is Isaiah 43:19 (a card)", k.card_labels(), ["Isaiah 43:19"]);
        k.on_screen("clear", None, false);
        k.say("ها أنا ذا واقف على الباب وأقرع", 20.0);
        c.eq("«ها أنا ذا واقف على الباب وأقرع» is Revelation 3:20 («هنذا واقف …»)", k.last(), ("Revelation 3:20", "auto-quote"));
        k.on_screen("clear", None, false);
        k.say("Forgot so love the world.", 20.0);
        c.eq("\"Forgot so love the world\" (Soniox) is John 3:16", k.last(), ("John 3:16", "auto-quote"));
    }
    // ---- short quotes: five words of a verse, word for word, go up when hardly another verse has them
    //      (17 Nov: «الرب راعي فلا يعوزني شيء», «ارحمني يا الله حسب رحمتك» and "He leads me in green pastures" only made cards)
    {
        let mut k = desk();
        k.say("الرب راعي فلا يعوزني شيء", 6.0);
        c.eq("five words that are a whole verse", k.last(), ("Psalms 23:1", "auto-quote"));
        k.on_screen("clear", None, false);
        k.say("ارحمني يا الله حسب رحمتك", 20.0);
        c.eq("five words that open a verse", k.last_label(), "Psalms 51:1");
        k.on_screen("clear", None, false);
        k.say("He leads me in green pastures. He quiets my soul.", 15.0);
        c.eq("… in English", k.last_label(), "Psalms 23:2");
        let n = k.shows.len();
        k.say("ويعبد ويشكر ربنا يسوع المسيح", 20.0);
        k.say("النهارده الجو حلو والناس كلها جت الكنيسة بدري", 8.0);
        c.eq("everyday words still put nothing up", k.shows.len(), n);
    }
    // ---- a verse quoted again after it left the screen comes back (17 Nov: cleared, said again four times, nothing)
    {
        let mut k = desk();
        k.say("في البدء خلق الله السموات والأرض", 6.0);
        c.eq("(quoted: it goes up)", k.labels(), ["Genesis 1:1"]);
        k.say("خلق الله السموات والأرض في البدء خلق الله السموات والأرض", 8.0);
        c.eq("said again while it is up: nothing new, and no second card", (k.shows.len(), k.cards.len()), (1, 1));
        k.on_screen("clear", None, false);
        k.say("في البدء خلق الله السموات والأرض", 5.0);
        c.eq("its words arriving just after it was taken off do not bring it back", k.shows.len(), 1);
        k.say("في البدء خلق الله السماء والأرض", 20.0);
        c.eq("said again later, a word different: it comes back", (k.shows.len(), k.last_label()), (2, "Genesis 1:1"));
        k.on_screen("clear", None, false);
        k.say("In the beginning God created the heavens and the earth.", 20.0);
        c.eq("… and in English", (k.shows.len(), k.last_label()), (3, "Genesis 1:1"));
        // in a reading the verse before is not pulled back by its own last words
        let mut r = desk();
        r.say("انجيل يوحنا الاصحاح الثالث عدد 16", 6.0);
        r.say(&verse(JOHN, 3, 16), 6.0);
        r.say(&verse(JOHN, 3, 17), 6.0);
        r.say(&verse(JOHN, 3, 18), 6.0);
        let up = r.labels().join(" ");
        r.say(&words(&verse(JOHN, 3, 16), 0, 8), 4.0);
        c.eq("a verse of the chapter being read, quoted again, does not pull the screen back", r.labels().join(" "), up);
    }
    // ---- a verse said in two pieces, a pause between them (18 Nov, heard from across the room: «لأنها هكذا أحب الله العالم.»
    //      and «حتى بذل ابنه الوحيد.» came as two sentences, and the verse stayed a card)
    {
        let mut k = desk();
        k.say("لأنها هكذا أحب الله العالم.", 6.0);
        c.eq("the first words, one of them wrong: a card to check", (k.shows.len(), k.card_labels()), (0, ["John 3:16"]));
        k.say("حتى بذل ابنه الوحيد.", 3.0);
        c.eq(
            "… the rest, a moment later: the verse goes up, with no second card",
            (k.labels(), k.last().1, k.cards.len()),
            (["John 3:16"], "auto-quote", 1),
        );
        k.say("لكي لا يهلك كل من يؤمن به", 3.0);
        c.eq("… and its last words add nothing", (k.labels(), k.cards.len()), (["John 3:16"], 1));
        let mut z = desk();
        z.say("لأنها هكذا أحب الله العالم.", 6.0);
        z.say("حتى بذل ابنه الوحيد.", 40.0);
        c.eq("the two halves most of a minute apart are not one verse", z.shows.len(), 0);
        let mut y = desk();
        y.say("لأنها هكذا أحب الله العالم.", 6.0);
        y.say("يعني الآية دي حلوة قوي يا جماعة وكلنا عارفينها", 3.0);
        y.say("في البدء خلق الله السماوات والأرض", 3.0);
        c.eq("talk after the first half, then another verse: only that one goes up", y.labels(), ["Genesis 1:1"]);
        let mut w = desk();
        w.say("في البدء خلق الله السماوات والأرض", 6.0);
        w.say("الرب راعي فلا يعوزني شيء", 3.0);
        c.eq("two verses one after the other are still two", w.labels(), ["Genesis 1:1", "Psalms 23:1"]);
        let mut h = desk();
        h.d.hold = true;
        h.say("لأنها هكذا أحب الله العالم.", 6.0);
        h.say("حتى بذل ابنه الوحيد.", 3.0);
        c.eq("Hold on: the two pieces stay one card", (h.shows.len(), h.cards.len()), (0, 1));
    }
    c.done("following a reading");
}

#[test]
fn quotes_while_said() {
    let mut c = Checks::default();
    // ---- a quote goes up while it is still being said (18 Nov, with words arriving as they are spoken: John 3:16 went up
    //      only when the sentence ended, eight seconds after it began: "by then the user is basically done talking")
    let j = "لأنه هكذا أحب الله العالم حتى بذل ابنه الوحيد لكي لا يهلك كل من يؤمن به بل تكون له الحياة الأبدية";
    let n = j.split(' ').count();
    let up_to = |k: &mut Desk, a: usize, b: usize| {
        for i in a..=b {
            k.hear(&words(j, 0, i), 0.4);
        }
    };
    {
        let mut k = desk();
        let mut at = None;
        for i in 1..=n {
            up_to(&mut k, i, i);
            if at.is_none() && !k.shows.is_empty() {
                at = Some(i);
            }
        }
        c.eq("it goes up part of the way through the verse", (k.labels(), k.last().1, at.is_some_and(|a| a <= 9)), (["John 3:16"], "auto-quote", true));
        k.say(j, 0.4);
        c.eq("… and the finished sentence adds nothing: one show, one card", (k.shows.len(), k.cards.len()), (1, 1));
        k.say(&verse(JOHN, 3, 17), 3.0);
        c.eq("… and the reading is followed from there", k.last_label(), "John 3:17");
        // the switch in Settings: off, a quote waits for the end of the sentence
        let mut o = Desk::new(json!({ "quoteLive": false }));
        up_to(&mut o, 1, n);
        c.eq("the switch off: nothing while it is being said", o.shows.len(), 0);
        o.say(j, 0.4);
        c.eq("… it goes up when the sentence is finished", o.labels(), ["John 3:16"]);
        // a quote that does not go up by itself has its card as early (24 Dec 2026, the user: "Find the verse while the voice
        // model is still not finished with the full sentence": at church the cards came up to 15 s after the words)
        let mut q = Desk::new(json!({ "autoShowQuotes": false }));
        up_to(&mut q, 1, 9);
        c.eq("quotes not put up by themselves: the card comes while it is being said", (q.shows.len(), q.card_labels()), (0, ["John 3:16"]));
        up_to(&mut q, 10, n);
        q.say(j, 0.4);
        c.eq("… and the finished sentence adds no second one", (q.shows.len(), q.card_labels()), (0, ["John 3:16"]));
        // the operator takes it off while it is still being said: it stays off
        let mut x = desk();
        up_to(&mut x, 1, 12);
        c.eq("(up while being said)", x.labels(), ["John 3:16"]);
        x.on_screen("clear", None, false);
        up_to(&mut x, 13, n);
        x.say(j, 0.4);
        c.eq("taken off while it was being said: it is not put back", x.shows.len(), 1);
        // words still being said can change: one preview is not enough
        let mut y = desk();
        y.hear(&words(j, 0, 9), 0.4);
        c.eq("found in one preview only: not yet", y.shows.len(), 0);
        y.hear("والناس كلها جت الكنيسة بدري النهارده علشان الاجتماع", 0.4);
        c.eq("… and the next preview says something else: nothing", y.shows.len(), 0);
        // Hold
        let mut h = desk();
        h.d.hold = true;
        up_to(&mut h, 1, n);
        c.eq("Hold on: only its card from words still being said", (h.shows.len(), h.card_labels()), (0, ["John 3:16"]));
        // a set prayer is still a set prayer while it is being said
        let mut p = desk();
        p.read("أبانا الذي في السماوات ليتقدس اسمك ليأت ملكوتك لتكن مشيئتك كما في السماء كذلك على الأرض", 0.4);
        c.eq("the Lord's Prayer, word by word: no verse goes up from the words still being said", p.shows.len(), 0);
        p.say("أبانا الذي في السماوات ليتقدس اسمك ليأت ملكوتك لتكن مشيئتك كما في السماء كذلك على الأرض", 0.4);
        let cs: Vec<String> = p.cards.iter().map(|x| format!("{}:{}", x.label, x.source)).collect();
        c.eq("… nor when it is finished: a card for its passage", (p.shows.len(), cs), (0, ["Matthew 6:9-13:phrase"]));
        let mut e = desk();
        e.read("For God so loved the world that he gave his one and only Son that whoever believes in him shall not perish", 0.4);
        c.eq("in English too", e.labels(), ["John 3:16"]);
    }
    // ---- following ends at the last verse of a chapter (18 Nov: James 2:26 went on to 3:1 and Psalm 1:6 to 2:1 as the last
    //      verse ended: "I want it to end at the last verse of the chapter instead of going to the next chapter")
    {
        let mut k = desk();
        k.say("مزمور 1 عدد 3", 6.0);
        for v in 4..=6 {
            k.say(&verse(PSALMS, 1, v), 6.0);
        }
        c.eq("(a psalm read through: the screen is on its last verse)", k.last_label(), "Psalms 1:6");
        k.say(&verse(PSALMS, 1, 6), 4.0);
        k.wait(12.0);
        c.eq("its last verse read to the end: the screen stays there", k.last_label(), "Psalms 1:6");
        k.say("آمين يا رب بارك كلمتك لينا النهارده", 4.0);
        c.eq("… and talk after it changes nothing", k.last_label(), "Psalms 1:6");
        // the reader goes on into the next psalm: found by its words, like any quote
        k.say(&verse(PSALMS, 2, 1), 6.0);
        c.eq("the next psalm, really read: it goes up", k.last_label(), "Psalms 2:1");
        // inside a chapter nothing has changed
        let mut m = desk();
        m.say("مزمور 1 عدد 1", 6.0);
        for v in 2..=4 {
            m.say(&verse(PSALMS, 1, v), 6.0);
        }
        m.read(&verse(PSALMS, 1, 5), 0.4);
        c.eq("(inside the chapter the next verse still goes up as one ends)", m.last(), ("Psalms 1:6", "end-of-verse"));
    }
    c.done("quotes while said");
}

#[test]
fn soniox_evenings() {
    let mut c = Checks::default();
    // ---- 18 Nov, the first evening with words arriving as they are spoken (Soniox): three stretches of that evening's
    //      tests, read from an English translation this PC does not have (the words as they arrived are in the fixtures)
    let lead = json!({ "readLead": 1 }); // (the setting that evening: the next verse goes up a second before the end)
    let j = Desk::replay("james2-soniox-live.jsonl", lead.clone(), |_| {});
    let q = j.shows.first().map(|s| (s.label.clone(), s.why.clone(), s.t < 1000.0 + 26.5));
    c.eq("a quote goes up while it is still being said (its sentence ended at 27.1 s)", q, ("James 2:16", "auto-quote", true));
    c.eq("the chapter is followed to its last verse", j.covered(59, 2), range(16, 26));
    let ch3: Vec<(String, String)> = j.shows.iter().filter(|s| s.r.chapter == 3).map(|s| (s.label.clone(), s.why.clone())).collect();
    c.eq(
        "the last verse ended: the screen did not go on into the next chapter",
        j.shows.iter().filter(|s| s.t < 1000.0 + 112.0).last().map(|s| s.label.clone()),
        "James 2:26",
    );
    c.eq("… the next chapter went up only when its first verse was really read", ch3, [("James 3:1", "auto-quote")]);
    // John 3:16 said in two breaths, "Next verse", then read on (Arabic, then English) to verse 24
    let n = Desk::replay("john3-soniox-live.jsonl", lead.clone(), |_| {});
    c.eq(
        "said in two breaths: up in the second one, before the sentence ended (11.2 s)",
        n.shows.first().map(|s| (s.label.clone(), s.t < 1000.0 + 10.0)),
        ("John 3:16", true),
    );
    c.eq("\"Next verse\" and the reading are followed", n.covered(JOHN, 3), range(16, 24));
    c.eq(
        // (since 23 Dec 2026 it makes no card either: the words said for it are as much the verse's on the screen, John 3:24)
        "a verse of the reading in other words (\"This was before John was put in prison\") does not pull the screen to Mark 1:14",
        (n.labels().contains(&"Mark 1:14".to_string()), n.last_label(), n.cards.iter().filter(|x| x.label == "Mark 1:14").count()),
        (false, "John 3:24", 0),
    );
    // 1 John 4:13 put up by hand, then read on to verse 20
    let o = Desk::replay("1john4-soniox-live.jsonl", lead, |k| k.show(ShowRef::verse(62, 4, 13), "operator"));
    c.eq(
        "a verse read to its end in another translation is not taken for \"he has stopped\" (the screen went back to 4:19)",
        (
            o.shows.iter().any(|s| s.why == "reading-stopped"),
            o.covered(62, 4).into_iter().filter(|&v| (13..=20).contains(&v)).collect::<Vec<_>>(),
            o.shows.last().is_some_and(|s| s.r.verse >= 20),
        ),
        (false, range(13, 20), true),
    );
    c.done("Soniox evenings");
}

#[test]
fn next_verse_and_ranges() {
    let mut c = Checks::default();
    // ---- "Next verse." after an Arabic verse, written «التالي» by the speech model
    {
        let mut k = desk();
        k.say("وأما أنتم فلكم مسحة من القدوس", 6.0);
        c.eq("(1 John 2:20 by its words)", k.last_label(), "1 John 2:20");
        k.say("التالي", 9.0);
        c.eq("«التالي» alone moves on", k.last(), ("1 John 2:21", "spoken-next"));
        k.say("verse.", 1.0);
        c.eq("… and \"verse.\" after it does nothing", k.last_label(), "1 John 2:21");
    }
    // ---- Philippians heard as «فليب» / «في ليبيا»: the verse asked for goes up, not that verse of the chapter before
    {
        let mut k = desk();
        k.say("في تكوين 3.15", 6.0);
        k.say("وكمان في فليب 5", 20.0);
        k.say("مفيش فليب خمسة فليب أربعة", 6.0);
        k.say("عدد واحد بيقول الكتاب", 3.0);
        c.eq("«فليب أربعة … عدد واحد»", k.last_label(), "Philippians 4:1");
        k.say("الأصح رابع وعدد أربع", 16.0);
        c.eq("«الأصح رابع وعدد أربع»", k.last_label(), "Philippians 4:4");
        c.eq("… and Genesis 3:1 was never shown", k.labels().contains(&"Genesis 3:1".to_string()), false);
    }
    // ---- "John 3:16 to 20": followed to verse 20, and it stays there when 20 has been read
    {
        let mut k = Desk::new(json!({ "readLead": 1 }));
        k.say("Let us read John 3:16 to 20", 6.0);
        c.eq("a range said in English: its first verse goes up", k.last_label(), "John 3:16");
        for v in 16..=20 {
            k.read(&english(JOHN, 3, v), 0.4);
            k.say(&english(JOHN, 3, v), 1.0);
        }
        k.wait(15.0);
        c.eq(
            "… every verse to 20, and no further when 20 has been read",
            (k.covered(JOHN, 3), k.last_label(), k.shows.iter().any(|x| x.r.verse > 20)),
            (range(16, 20), "John 3:20", false),
        );
    }
    // ---- words that arrive faster than anyone can read are not believed
    {
        let mut k = desk();
        k.say("انجيل يوحنا الاصحاح 3 من عدد 14 الى عدد 20", 6.0);
        k.read(&verse(JOHN, 3, 14), 0.4);
        k.say(&verse(JOHN, 3, 14), 1.0);
        k.hear(&verse(JOHN, 3, 15), 0.6); // the whole verse 0.6 s after it went up
        c.eq("a whole verse at once, a moment after it went up: the screen stays", k.last_label(), "John 3:15");
        k.hear(&verse(JOHN, 3, 15), 3.0);
        c.eq("… once there has been time to read it, it counts", k.last_label(), "John 3:16");
    }
    // ---- a short range is shown whole and ends where it says
    {
        let mut k = desk();
        k.say("انجيل يوحنا الاصحاح 3 من عدد 14 الى عدد 17", 6.0); // (announced first, as on 17 November)
        k.say("انجيل يوحنا الاصحاح 3 من عدد 14 الى عدد 16", 6.0);
        c.eq("three verses go up together", k.last_label(), "John 3:14-16");
        for v in [14, 15] {
            k.read(&verse(JOHN, 3, v), 0.4);
            k.say(&verse(JOHN, 3, v), 1.0);
        }
        c.eq("reading the first two changes nothing (the end of 15 is not the end of 16)", k.last_label(), "John 3:14-16");
        k.read(&verse(JOHN, 3, 16), 0.4);
        c.eq("… nor does the end of the last one: the range ends there", k.last_label(), "John 3:14-16");
    }
    // ---- the end of the verse on screen is, word for word, the verse before it
    {
        let mut k = desk();
        k.say("انجيل يوحنا الاصحاح 3 عدد 16", 6.0);
        let w = verse(JOHN, 3, 16);
        k.say(&words(&w, 0, 12), 6.0);
        let r = k.say(&words(&w, 12, 999), 6.0);
        c.eq(
            "the last words of John 3:16 are not a quote of John 3:15",
            (k.labels(), k.card_labels(), r.found.len()),
            (["John 3:16"], ["John 3:16"], 0),
        );
    }
    // ---- one verse announced, and the reader goes on
    {
        let mut k = desk();
        k.say("رساله روميه الاصحاح 8 عدد 28", 6.0);
        k.read(&verse(ROMANS, 8, 28), 0.4);
        c.eq("one verse announced and read: the screen stays on it", k.last_label(), "Romans 8:28");
        k.say(&verse(ROMANS, 8, 28), 1.0);
        let t0 = k.t();
        k.read(&verse(ROMANS, 8, 29), 0.4);
        let s29 = k.shows.iter().find(|x| x.label == "Romans 8:29").map(|s| (s.why.clone(), s.t - t0 <= 2.5));
        c.eq("he goes on into the next verse: it goes up at its first words", s29, ("read-along", true));
        k.say(&verse(ROMANS, 8, 29), 1.0);
        k.read(&verse(ROMANS, 8, 30), 0.4);
        c.eq(
            "two verses in a row are not yet a reading: the third is waited for too",
            k.shows.iter().find(|x| x.label == "Romans 8:30").map(|s| s.why.clone()),
            "read-along",
        );
        c.eq("… three are: the fourth goes up as the third ends", k.last(), ("Romans 8:31", "end-of-verse"));
        k.say(&verse(ROMANS, 8, 30), 1.0);
        k.wait(9.0);
        c.eq("he stops there and says nothing: back to the verse he ended on", k.last(), ("Romans 8:30", "reading-stopped"));
    }
    // ---- "we read from verse 3"
    {
        let mut k = desk();
        k.say("انجيل يوحنا الاصحاح 4", 6.0);
        k.say("هنقرا من عدد 3", 6.0);
        c.eq("\"from verse 3\" puts it up", k.last_label(), "John 4:3");
        k.read(&verse(JOHN, 4, 3), 0.4);
        c.eq("… and is a reading from there: the next verse goes up as it ends", k.last(), ("John 4:4", "end-of-verse"));
        k.say(&verse(JOHN, 4, 3), 1.0);
        k.say("وهنا عايز اقول لكم حاجه مهمه جدا قبل ما نكمل القرايه", 4.0);
        c.eq("he stops to talk: back to the verse he read", k.last(), ("John 4:3", "reading-stopped"));
    }
    // ---- a preview's reference counts once it has been there twice
    {
        let mut k = desk();
        k.hear("يوحنا ثلاثة", 0.4);
        k.hear("يوحنا ثلاثة ستة عام", 0.4);
        k.hear("يوحنا 316", 0.4);
        c.eq("a number still being said shows nothing", k.shows.len(), 0);
        k.say("يوحنا ثلاثة ستة عشر", 0.7);
        c.eq("the finished sentence does", k.labels(), ["John 3:16"]);
    }
    c.done("next verse and ranges");
}

#[test]
fn two_languages() {
    let mut c = Checks::default();
    // ---- English, and a reading in two languages
    {
        let mut k = desk();
        k.show(ShowRef::range(PSALMS, 1, 1, 6), "plan");
        c.eq("a planned passage goes up a verse at a time", k.last_label(), "Psalms 1:1");
        k.read(&english(PSALMS, 1, 1), 0.4);
        c.eq("read in English, it is followed the same way", k.last(), ("Psalms 1:2", "end-of-verse"));
        k.say(&english(PSALMS, 1, 1), 1.0);
        k.read(&english(PSALMS, 1, 2), 0.4);
        c.eq("… verse after verse", k.last_label(), "Psalms 1:3");

        let mut b = desk();
        b.show(ShowRef::range(PSALMS, 1, 1, 6), "plan");
        b.read(&verse(PSALMS, 1, 1), 0.4);
        b.say(&verse(PSALMS, 1, 1), 1.0);
        c.eq("(Arabic first: the next verse goes up)", b.last_label(), "Psalms 1:2");
        b.read(&words(&english(PSALMS, 1, 1), 0, 9), 0.4);
        c.eq("the same verse again in English: back to it", b.last(), ("Psalms 1:1", "reading-stopped"));
        b.read(&english(PSALMS, 1, 1), 0.4);
        b.say(&english(PSALMS, 1, 1), 1.0);
        c.eq("… and on when it has been read in both", b.last_label(), "Psalms 1:2");
        b.read(&verse(PSALMS, 1, 2), 0.4);
        b.say(&verse(PSALMS, 1, 2), 1.0);
        c.eq("from then on a verse is over when both languages have read it: Arabic alone is not the end", b.last_label(), "Psalms 1:2");
        b.read(&english(PSALMS, 1, 2), 0.4);
        c.eq("… the English after it is", b.last_label(), "Psalms 1:3");
    }
    // =====================================================================================
    // An interpreted sermon: an English pastor, and an interpreter who gives each sentence in Arabic after him
    // =====================================================================================
    {
        c.eq("a few English words in an Arabic sentence are not a sentence of their own", lang_runs("الـ grace بتاعة ربنا كبيرة قوي في John 3:16").len(), 1);
        c.eq(
            "an English sentence and then its Arabic are two",
            lang_runs("For God so loved the world, that he gave his Son. لأنه هكذا أحب الله العالم حتى بذل ابنه").iter().map(|x| is_english(x)).collect::<Vec<_>>(),
            [true, false],
        );
        let mut k = desk();
        k.say("Please open your Bibles to John chapter 3, verse 16. من فضلكم افتحوا الكتاب المقدس على إنجيل يوحنا الإصحاح الثالث العدد السادس عشر", 6.0);
        c.eq("the pastor and the interpreter in one sentence: the reference is found once", (k.labels(), k.cards.len()), (["John 3:16"], 1));
        k.say("God did not send his love in words only. He sent his Son.", 6.0);
        c.eq("talk that begins like the next verse does not move the screen", k.last_label(), "John 3:16");
    }
    {
        let mut k = desk();
        let en = |b: u8, ch: i64, v: i64| WORLD.en[1 % WORLD.en.len()].verse(b as i64, ch, v).unwrap_or("").to_string();
        // (the sentences keep changing language: an interpreter is at work)
        k.say("Good morning everyone, it is a joy to be with you today.", 6.0);
        k.say("صباح الخير يا جماعة، فرحان جدا إني معاكم النهارده", 3.0);
        k.say("I want to talk to you about the love of God.", 3.0);
        k.say("عايز أكلمكم عن محبة ربنا", 3.0);
        k.say("دلوقتي هنقرا من رسالة رومية الاصحاح 8 من عدد 28 الى عدد 31", 3.0);
        c.eq("(a passage is announced)", k.last_label(), "Romans 8:28");
        k.read(&en(ROMANS, 8, 28), 0.4);
        k.say(&en(ROMANS, 8, 28), 1.0);
        c.eq("the pastor reads the verse in English: the screen waits for the interpreter", k.last_label(), "Romans 8:28");
        k.read(&verse(ROMANS, 8, 28), 0.4);
        c.eq("the interpreter reads it in Arabic: now the next verse goes up", k.last(), ("Romans 8:29", "end-of-verse"));
        k.say(&verse(ROMANS, 8, 28), 1.0);
        k.read(&en(ROMANS, 8, 29), 0.4);
        k.say(&en(ROMANS, 8, 29), 1.0);
        // his own words, not the Bible's
        k.say("علشان اللي ربنا عرفهم من الأول، هو كمان اختارهم يبقوا شبه صورة ابنه، علشان يبقى هو البكر وسط إخوات كتير", 9.0);
        c.eq("the interpreter gives the verse in his own words: the screen stays while he speaks", k.last_label(), "Romans 8:29");
        k.read(&words(&en(ROMANS, 8, 30), 0, 9), 0.4);
        c.eq("… and moves on when the pastor begins the next verse", k.last(), ("Romans 8:30", "read-along"));
    }
    // ---- a reader who talks between the verses; words that are in two verses of the chapter; «عدد ٩» after a quote card
    {
        const EZEKIEL: u8 = 26;
        let mut k = desk();
        k.say("سفر حزقيال الاصحاح 37 من عدد 1 الى عدد 14", 6.0);
        k.read(&verse(EZEKIEL, 37, 1), 0.4);
        k.say(&verse(EZEKIEL, 37, 1), 1.0);
        c.eq("(a passage: the second verse goes up as the first ends)", k.last_label(), "Ezekiel 37:2");
        k.say("وهنا عايز اقول لكم حاجه مهمه جدا عن الوادي ده قبل ما نكمل", 4.0);
        c.eq("he talks about the verse instead: back to it", k.last(), ("Ezekiel 37:1", "reading-stopped"));
        k.read(&verse(EZEKIEL, 37, 2), 0.4);
        c.eq("he reads on: the next verse at its first words", k.last_label(), "Ezekiel 37:2");
        k.say(&verse(EZEKIEL, 37, 2), 1.0);
        c.eq("… and from then on the screen waits for him at the end of each verse", k.last_label(), "Ezekiel 37:2");
        k.show(ShowRef::verse(EZEKIEL, 37, 9), "card");
        k.say(&words(&verse(EZEKIEL, 37, 10), 0, 3), 8.0); // «فتنبأت كما أمرني»: verse 7 begins the same way
        c.eq("words that begin the next verse and are also in an earlier one: the next verse", k.last(), ("Ezekiel 37:10", "read-along"));
        let mut cc = Desk::new(json!({ "cardOnly": ["19:23:1"] }));
        cc.show(ShowRef::verse(EZEKIEL, 37, 4), "card");
        cc.say(&verse(PSALMS, 23, 1), 30.0); // quoted in passing: a card (this verse is 'card only'), not the screen
        cc.say("في عدد 9", 20.0);
        c.eq("«عدد ٩» is verse 9 of the chapter on the screen", cc.last_label(), "Ezekiel 37:9");
    }
    c.done("two languages");
}

/// how much of the time was the verse being read the one on the screen? (truth: when each verse is read in the recording)
fn in_step(file: &str, over: Value) -> (f64, f64, Desk) {
    let k = Desk::replay(&format!("{file}.jsonl"), over, |_| {});
    let text = std::fs::read_to_string(test_data(&format!("fixtures/{file}.truth.json"))).unwrap_or_else(|e| panic!("{file}: {e}"));
    let truth: Vec<Value> = serde_json::from_str(&text).unwrap_or_default();
    let (mut n, mut on, mut ahead) = (0u64, 0u64, 0u64);
    for u in truth.iter().filter(|u| u.get("ref").and_then(Value::as_str).is_some()) {
        let r: Vec<i64> = u["ref"].as_str().unwrap_or("").split(':').map(|x| x.parse().unwrap_or(0)).collect();
        let (b, ch, v) = (r[0], r[1], r[2]);
        let (start, end) = (u["start"].as_f64().unwrap_or(0.0), u["end"].as_f64().unwrap_or(0.0));
        let mut t = start;
        while t <= end {
            let mut s = None;
            for x in &k.shows {
                if x.t - 1000.0 <= t {
                    s = Some(x);
                } else {
                    break;
                }
            }
            n += 1;
            if let Some(s) = s
                && s.r.book as i64 == b
                && s.r.chapter == ch
            {
                if v >= s.r.verse && v <= s.r.end() {
                    on += 1;
                } else if s.r.verse > v {
                    ahead += 1;
                }
            }
            t += 0.1;
        }
    }
    ((100.0 * on as f64 / n as f64).round(), (100.0 * ahead as f64 / n as f64).round(), k)
}

#[test]
fn readings_in_step() {
    let mut c = Checks::default();
    {
        // Psalm 1 (a range), John 3:16, John 3:14-20 (a range), Romans 8:28-31 (unannounced), Psalm 23:1 then talk, Psalm 1 in English
        let (on, ahead, k) = in_step("readings-local-live", json!({}));
        c.eq(&format!("six readings, spoken: the right verse is up 93% of the time or more ({on}%), ahead under 5% ({ahead}%)"), on >= 93.0 && ahead < 5.0, true);
        c.eq(
            "… John 3:6 and 3:4 (numbers still being said) never go up, and John 3:15 only in its own passage",
            k.labels().iter().filter(|l| ["John 3:6", "John 3:4", "John 3:15"].contains(&l.as_str())).count(),
            1,
        );
        // with the usual one-second lead the verses go up earlier, and the screen is still on the verse being read most of the time
        let mean = |k: &Desk| {
            let t: Vec<f64> = k.shows.iter().filter(|x| x.why == "end-of-verse").map(|x| x.t).collect();
            t.iter().fold(0.0, |a, b| a + b) / t.len() as f64
        };
        let (eon, _, ek) = in_step("readings-local-live", json!({ "readLead": 1 }));
        let gain = mean(&k) - mean(&ek);
        c.eq(
            &format!("a one-second lead: verses go up 0.4 to 2 s earlier ({gain:.1} s), the right verse still up 85% of the time or more ({eon}%)"),
            (0.4..=2.0).contains(&gain) && eon >= 85.0,
            true,
        );
        let (jon, jahead, _) = in_step("john4-local-live", json!({})); // the sermon clip: «هنقرأ من عدد ثلاثة», then John 4:3-17 read aloud
        c.eq(&format!("John 4 read in a sermon: the right verse is up 88% of the time or more ({jon}%), ahead under 5% ({jahead}%)"), jon >= 88.0 && jahead < 5.0, true);
    }
    {
        // A real interpreted sermon from the sound desk (an English pastor, an Arabic interpreter talking over the end of each
        // sentence), heard by the model on this PC with both languages kept: «the chapter of 37 Ezekiel», then Ezekiel
        // 37:1-14 read a verse at a time with talk in between.
        let (on, _, k) = in_step("ezekiel37-interpreted-live", json!({}));
        let order: Vec<i64> = k.shows.iter().filter(|x| x.r.book == 26 && x.why != "reading-stopped").map(|x| x.r.verse).collect();
        c.eq(
            "an interpreted reading: every verse from 1 to 14 goes up, in order",
            (k.covered(26, 37), order.iter().enumerate().all(|(i, &v)| i == 0 || v >= order[i - 1])),
            (range(1, 14), true),
        );
        c.eq(
            "… the first from the pastor's English, as soon as he begins the chapter",
            k.shows.first().map(|s| (s.label.clone(), s.why.clone(), s.t - 1000.0 < 50.0)),
            ("Ezekiel 37:1", "chapter-opening", true),
        );
        c.eq(
            "… the screen goes on ahead of him once at most, and nothing else is shown",
            (k.shows.iter().filter(|x| x.why == "reading-stopped").count() <= 1, k.shows.iter().all(|x| x.r.book == 26 && x.r.chapter == 37)),
            (true, true),
        );
        c.eq(&format!("… and while the interpreter reads a verse it is the one on the screen 80% of the time or more ({on}%)"), on >= 80.0, true);
    }
    c.done("readings in step");
}

#[test]
fn quotes_heard_and_prayers() {
    let mut c = Checks::default();
    // ---- quotes heard with a few words wrong but said in one stretch go up (29 Nov, the church laptop: they only made
    //      cards); words that only happen to be in a verse, as in that sermon (28 Nov), do not
    {
        let shown = |texts: &[&str]| {
            let mut k = desk();
            for (i, t) in texts.iter().enumerate() {
                k.say(t, if i > 0 { 2.5 } else { 6.0 });
            }
            k.labels().join(" ")
        };
        c.eq(
            "John 3:16 and John 1:1 as Google heard them, and 1 Thessalonians 5:18 said in two sentences, go up",
            [shown(&["لانها كذا حب الله العالم حتى ابنه الوحيد"]), shown(&["البادي كانت كلمه كلمه كانت عند الله"]), shown(&["نشكره في كل شئ.", "أن هذه هي مشيئة الله."])],
            ["John 3:16", "John 1:1", "1 Thessalonians 5:18"],
        );
        c.eq(
            "… a sermon's words that are scattered over a verse do not",
            [
                shown(&["الضيقه وقتيه الضيقه وقتيه لكن انا هنتظر مجد عظيم جدا من الرب يسوع"]),
                shown(&["بس احنا تعلمنا حاجات حلوه احنا حتى لو انا كنت يعني"]),
                shown(&["ودا سر أقوله لكم قلت للبعض منكم لكن أقول لكم الوقت هيكون عندنا الأخ ماهر فايز في شهر يوليو"]),
            ],
            ["", "", ""],
        );
    }
    // ---- the Lord's Prayer said together, heard as it is said (28 Nov, Google: 6:10 and 6:11-12 went up from its words,
    //      then 6:9): nothing goes up, its card is there ("don't show it on the screen because this can be distracting")
    {
        let mut k = desk();
        let prayer = "يا ابانا الذي في السماوات يتقدس اسمك ليات ملكوتك تكن مشيئتك كما في السماء كذلك على الارض خبزنا كفافنا اعطينا اليوم واغفر لنا ذنوبنا كما نغفر نحن ايضا للمذنبين الينا ولا تدخلنا في تجربه لكن نجينا من الشرير في المسيح";
        k.read(prayer, 0.4);
        k.say(prayer, 0.2);
        let cs = |k: &Desk| k.cards.iter().map(|x| format!("{}:{}", x.label, x.source)).collect::<Vec<_>>();
        c.eq("the Lord's Prayer said together: nothing on the screen, a card for its passage", (k.shows.len(), cs(&k)), (0, ["Matthew 6:9-13:phrase"]));
        // Soniox and the model on this PC end a sentence at each pause: a line at a time, as it is prayed
        let mut s = desk();
        for line in [
            "أبانا الذي في السماوات ليتقدس اسمك",
            "ليأت ملكوتك لتكن مشيئتك كما في السماء كذلك على الأرض",
            "خبزنا كفافنا أعطنا اليوم",
            "واغفر لنا ذنوبنا كما نغفر نحن أيضا للمذنبين إلينا",
            "ولا تدخلنا في تجربة لكن نجنا من الشرير",
            "لأن لك الملك والقوة والمجد إلى الأبد آمين",
        ] {
            s.read(line, 0.4);
            s.say(line, 0.6);
        }
        c.eq("… and prayed a line at a time: still nothing on the screen", (s.shows.len(), cs(&s)), (0, ["Matthew 6:9-13:phrase"]));
        let mut after = desk();
        after.say("أبانا الذي في السماوات ليتقدس اسمك ليأت ملكوتك", 6.0);
        after.say(&verse(JOHN, 3, 16), 60.0);
        c.eq("… a minute later a quote goes up as usual", after.labels(), ["John 3:16"]);
        // a quote that the words have already run on from: the verse after it goes up with it (a reading, not a set prayer)
        let mut r = desk();
        r.show(ShowRef::verse(JOHN, 4, 3), "card");
        r.read(&format!("{} {}", verse(JOHN, 4, 5), words(&verse(JOHN, 4, 6), 0, 5)), 0.4);
        c.eq("… a quoted verse whose next verse has begun already goes up with it", r.covered(JOHN, 4).contains(&6), true);
    }
    // ---- a song's words on the screen (29 Nov: on another PC clear quotes only made cards). While the song is being sung
    // nothing goes up over it; a song left up after the singing holds nothing back; a card says why it stayed a card.
    {
        let mut k = desk();
        k.on_screen("lyrics", None, false);
        k.say(&verse(JOHN, 3, 16), 5.0);
        c.eq(
            "a song being sung: a clear quote stays a card, and says why",
            (k.shows.len(), k.cards.iter().map(|x| x.auto).collect::<Vec<_>>(), k.held.clone()),
            (0, [false], ["a song's words are on the screen"]),
        );
        let mut left = desk();
        left.on_screen("lyrics", None, false);
        left.wait(120.0); // its words stayed up two minutes, nothing of the song sung
        left.say(&verse(ROMANS, 8, 28), 5.0);
        c.eq("a song left up after the singing: a clear quote goes up", (left.last_label(), left.held.clone()), ("Romans 8:28", Vec::<String>::new()));
        let mut sung = desk();
        sung.on_screen("lyrics", None, false);
        sung.wait(80.0);
        sung.d.song_heard();
        sung.wait(60.0); // its words heard a minute ago
        sung.say(&verse(ROMANS, 8, 28), 5.0);
        c.eq("… its words heard a minute ago: still being sung, a card", (sung.shows.len(), sung.held.clone()), (0, ["a song's words are on the screen"]));
        let mut h = desk();
        h.d.hold = true;
        h.say(&verse(JOHN, 3, 16), 6.0);
        c.eq("Hold: the card says why it stayed a card", h.held.clone(), ["Hold is on"]);
        let mut off = Desk::new(json!({ "autoShowQuotes": false }));
        off.say(&verse(JOHN, 3, 16), 6.0);
        c.eq("clear quotes turned off: a card, which says the switch is off", (off.cards.len(), off.held.clone()), (1, ["Clear quotes is off (the Automatic menu)"]));
        // (29 Nov, the church laptop with Google: John 1:1 written «البدء بين الكلمه وكلمه كانت عند الله وكلمه كانت الله», with
        //  «وكلمه» for «والكلمة», had only two words in a row and stayed a card)
        let mut lap = desk();
        lap.say("البدء بين الكلمه وكلمه كانت عند الله وكلمه كانت الله", 6.0);
        c.eq("John 1:1 as Google wrote it on the laptop goes up", lap.labels(), ["John 1:1"]);
    }
    // ---- short verses said whole (29 Nov: "it does not work for the short ones"): two to four words, here or across a pause
    {
        let mut w = desk();
        w.say("بكى يسوع", 6.0);
        c.eq("«بكى يسوع» goes up: John 11:35", w.labels(), ["John 11:35"]);
        let mut p = desk();
        p.say("وبولس بيقول صلوا", 6.0);
        p.say("بلا انقطاع", 2.0);
        c.eq("«صلوا» … «بلا انقطاع», a pause between: 1 Thessalonians 5:17 goes up", p.labels(), ["1 Thessalonians 5:17"]);
        let mut b = desk();
        b.say("طوبى للحزانى لأنهم يتعزون", 6.0);
        c.eq("a beatitude of four words goes up: Matthew 5:4", b.labels(), ["Matthew 5:4"]);
        let mut k = desk();
        k.say("لا تقتل", 6.0);
        c.eq(
            "«لا تقتل» (Exodus and Deuteronomy): a card, not up",
            (k.card_labels(), k.shows.len(), k.held.clone()),
            (["Exodus 20:13"], 0, ["other verses have the same words"]),
        );
        let mut t = desk();
        t.say("انا كنت عايز اقول لكم حاجة مهمة النهارده", 6.0);
        c.eq("talk: no card", t.cards.len(), 0);
    }
    c.done("quotes heard, prayers, songs up");
}

#[test]
fn services_replayed() {
    let mut c = Checks::default();
    // Psalm 23 read aloud while its verses are on the screen (1 Dec 2026): the sentence is scripture (no song card from it),
    // even when its words were taken while they were being said and the reading made no new card
    {
        let mut k = desk();
        k.show(ShowRef::verse(19, 23, 4), "operator");
        k.hear("أيضًا إذا سرت في وادي ظل الموت", 0.4);
        k.hear("أيضًا إذا سرت في وادي ظل الموت، لا يخاف شرك", 0.4);
        let r = k.say("أيضًا إذا سرت في وادي ظل الموت، لا يخاف شرك، لأنك أنت معي.", 1.0);
        c.eq("Psalm 23:4 read while it is up: scripture (no song card)", r.quoted, true);
        c.eq("… talk while it is up is not", k.say("طب يلا نكمل كده مع بعض", 3.0).quoted, false);
    }
    // ---- 4 Dec evening service through Google, replayed (6 Dec): talk with six words of a verse scattered in it, the ones
    //      in a row little words (يا، انا، انك، انت), put the verse up while it was being said. A card at most, not the screen.
    {
        let mut k = desk();
        k.read("وصلى معايا وصليت مع بابا قلت يا رب يسوع انا مصدق انك انت تبعت الاحتياج ده في نفس اليوم", 0.3);
        let mut j = desk();
        j.read("كنا بنرن في ترمه يعني تعلن ايمانك في حلم ويمكن الحلم ضاع", 0.3);
        c.eq(
            "talk with a verse's little words scattered in it (John 11:27, Revelation 2:13 through Google): nothing goes up",
            (k.shows.len(), j.shows.len()),
            (0, 0),
        );
    }
    // ---- the same service: Genesis 49 read, the prayer «اجعل أقوال فمي…» put Psalm 19:14 up, then «في تكوين 49 عدد واحد»
    //      heard by Google as «عدد واحد»: the chapter being preached, not the psalm quoted
    {
        let opened = || {
            let mut k = desk();
            k.say("افتحوا معايا سفر التكوين الاصحاح التاسع والاربعين عدد اتنين وعشرين", 6.0);
            k.say(&verse(1, 49, 22), 6.0);
            k.show(ShowRef::verse(PSALMS, 19, 14), "auto-quote");
            k
        };
        let mut k = opened();
        k.say("عدد واحد يا ريت الاباء والامهات", 15.0);
        c.eq("«عدد واحد» after a quote: verse 1 of the chapter being preached (Genesis 49:1, not Psalms 19:1)", k.last_label(), "Genesis 49:1");
        let mut j = opened();
        j.say("وعدد تلاتاشر", 10.0);
        c.eq("… a verse near the quote («عدد ١٣» after Psalm 19:14): the psalm", j.last_label(), "Psalms 19:13");
    }
    // ---- 5 Dec evening at church, replayed (6 Dec): real quotes that stayed cards ("not enough of its words were heard
    //      clearly"), and the closing prayer and blessing that went up. Words said the other way round count in a quote
    //      brought in as one, not in talk or a prayer.
    {
        let mut k = desk();
        k.say("يا ترى الناس اللي وجعوك وخلوك تبكي. وخلوك انجزت تعبير عارفين داود يقول تعبير من الألم.", 6.0);
        k.say("صارت دموعي لي خبزا.", 2.0);
        c.eq("a quote brought in («داود يقول … صارت دموعي لي خبزا», two words swapped): it goes up", k.last_label(), "Psalms 42:3");
        let said = |k: &mut Desk, t: &str, after: f64| {
            k.wait(after);
            k.read(t, 0.4);
            k.say(t, 0.3);
        };
        let mut p = desk();
        p.say("هللويا.", 6.0);
        said(&mut p, "ليس لنا يا رب ليس لنا لكن لاسمك اعطي مجدا من أجل رحمتك ومن أجل أمان.", 8.0);
        p.say("من أجل رحمتك وأمانك ليس لنا يا رب.", 5.7);
        said(&mut p, "يا رب نباركك لأنك أنت السيد يا رب أنت الملك أنت المتسلط أنت اللي تستاهل كل حمد وكل.", 1.0);
        c.eq(
            "… a prayer with a verse's words swapped («لأنك أنت السيد يا رب», Psalm 71:5 on 4 Dec): only the psalm quoted before goes up",
            p.labels(),
            ["Psalms 115:1"],
        );
        let mut g = desk();
        g.say("لا الرب يحررنا من الكراهية والبغض دي. يوسف أحب إخواته وثبتنا. إيه اللي أحب؟ لما أبوه قال له اذهب افتقد سلامة إخواتك راح.", 6.0);
        c.eq("four words in a row brought in by «قال له» (Genesis 37:14): they go up", g.last_label(), "Genesis 37:14");
        let hezekiah = |model: Option<&str>| {
            let mut h = Desk::new(match model {
                Some(m) => json!({ "model": m }),
                None => json!({}),
            });
            h.say("شايفها. لما حزقيا بكى حد شافه؟", 6.0);
            h.say("الرب يروحه الأشعياء. ارجع. قل لحزقيا.", 5.0);
            h.say("قد سمعت صلاهاتك.", 3.6);
            h.say("قد رأيت دموعك.", 2.4);
            h.wait(0.8);
            h.read("ها أنا ذا أشفيك.", 0.4);
            h.say("ها أنا ذا أشفيك.", 0.3);
            h
        };
        c.eq(
            "a long stretch of a verse over a few sentences («قد سمعت صلاتك … قد رأيت دموعك … ها أنا ذا أشفيك»): it goes up",
            hezekiah(None).labels().contains(&"2 Kings 20:5".to_string()),
            true,
        );
        let h = hezekiah(Some("Sameh's AI Speech Model"));
        c.eq(
            "… the same through Sameh's AI Speech Model, short sentences joined up: Isaiah 38:5 (the same words before «ها أنا ذا أشفيك») is a card, 2 Kings 20:5 goes up",
            (
                h.cards.iter().any(|x| x.label == "Isaiah 38:5"),
                h.labels().contains(&"Isaiah 38:5".to_string()),
                h.labels().contains(&"2 Kings 20:5".to_string()),
            ),
            (true, false, true),
        );
        let mut n = desk();
        n.say("بلاي ده كل ده بلاي اللي هو.", 6.0);
        n.say("أوكي.", 12.0);
        n.say("أنا عملناها يعني إحنا.", 12.0);
        n.say("ما هي كانت بتجيب لنا اللي هي كلمة ولحم.", 6.0);
        n.say("بس غير.", 4.6);
        said(&mut n, "طالبا بالصلاة والتضرعات.", 2.2);
        said(&mut n, "بالصوم والنسوع بالرماد.", 1.5);
        c.eq("a quote in two breaths after talk («بالصلاة والتضرعات» not taken for «والتضرعات بالصوم»): Daniel 9:3", n.card_labels(), ["Daniel 9:3"]);
    }
    {
        let mut k = desk();
        k.show(ShowRef::verse(JOHN, 4, 3), "card");
        k.say("خبزنا كفافنا. أعطينا اليوم واغفر لنا ذنوبنا كما نغفر نحن أيضًا للمذنبين إلينا. ولا تدخلنا في تجربة. لكن نجينا من الشرير في المسيح يسوع ربنا. لأن لك الملك والقوة والمجد من الآن وإلى الأبد. نعمة ربنا يسوع المسيح. محبة الله الآب. شركة وعطية وموهبة الروح القدس تكون.", 6.0);
        k.say("معكم وتدوم فيكم من الآن وإلى أباد الدهور وكل شعب الرب قال. آمين. تحبوا ناخد الصورة الأول قبل ما ننصرف. ماشي؟ آمين.", 3.0);
        c.eq("the Lord's Prayer from «خبزنا كفافنا», then the blessing: the screen stays as it was", k.labels(), ["John 4:3"]);
        let mut cs: Vec<String> = k.cards.iter().map(|x| format!("{}:{}", x.label, x.source)).collect();
        cs.sort();
        c.eq("… cards for the prayer and the blessing only", cs, ["2 Corinthians 13:14:phrase", "Matthew 6:9-13:phrase"]);
    }
    let _ = found_labels;
    c.done("services replayed");
}

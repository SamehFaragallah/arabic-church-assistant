//! The old tests' checks of the song rules (test/engine.test.js and test/detect.test.js), one for one.
mod common;
use aca_songs::{SongIndex, Video, VideoMatcher, split_title};

fn vids(list: &[(&str, &str)]) -> Vec<Video> {
    list.iter().map(|(id, t)| Video::new(*id, *t)).collect()
}
fn hit_at(m: &mut VideoMatcher, text: &str, now: f64) -> Vec<String> {
    m.process(text, now).iter().map(|x| format!("{}{}", x.video.id, if x.sure { "!" } else { "" })).collect()
}
fn ids(r: &Option<aca_songs::HymnHit>) -> Option<Vec<String>> {
    r.as_ref().map(|r| r.matches.iter().map(|m| m.video.id.clone()).collect())
}
fn first(r: &Option<aca_songs::HymnHit>) -> Option<String> {
    r.as_ref().and_then(|r| r.matches.first()).map(|m| m.video.id.clone())
}

// ---- YouTube playlist titles
#[test]
fn youtube_playlist_titles() {
    let b = " | توزيع بولس باسيلى";
    let titles = ["موسيقى ترنيمة أنا عايز أشكرك", "موسيقى ترنيمة يا رب ارحم", "موسيقى ترنيمة إنت الراعي الصالح", "موسيقى ترنيمة ربنا موجود",
        "موسيقى ترنيمة عيد النيروز", "موسيقى ترنيمة قلبي الخفاق", "موسيقى ترنيمة سبحوه", "موسيقى ترنيمة في وسط الضيقات (Official Audio)",
        "Hallelujah - موسيقى ترنيمة هللويا", "موسيقى ترنيمة بحبك يا يسوع ❤️"];
    let videos: Vec<Video> = titles.iter().enumerate().map(|(i, t)| Video::new(format!("v{}", i + 1), format!("{t}{b}"))).collect();
    let vm = || VideoMatcher::new(videos.clone(), None);
    let hit = |text: &str| hit_at(&mut vm(), text, 0.0);
    assert_eq!(vm().phrases_for("v1"), ["انا عايز اشكرك"], "video phrases drop boilerplate");
    assert_eq!(vm().phrases_for("v9"), ["hallelujah", "هللويا"], "video phrases english + arabic");
    for (name, text, want) in [
        ("video announced", "دلوقتي هنرنم مع بعض ترنيمة أنا عايز أشكرك", vec!["v1!"]),
        ("video long title no cue", "وأنا عايزة أشكرك يا رب على كل حاجة", vec!["v1"]),
        ("video short title needs cue (none)", "ربنا موجود في كل ظروفنا", vec![]),
        ("video short title with cue", "يلا نرنم ربنا موجود", vec!["v4!"]),
        ("kyrie is not a video", "يا رب ارحم يا رب ارحم", vec![]),
        ("kyrie with cue", "هنرنم ترنيمة يا رب ارحم", vec!["v2!"]),
        ("single word with cue", "نرنم سبحوه", vec!["v7!"]),
        ("single word without cue", "سبحوه يا كل الأمم", vec![]),
        ("verse is not the hymn", "أنا هو الراعي الصالح والراعي الصالح يبذل نفسه", vec![]),
        ("feast greeting is not a video", "كل سنة وانتم طيبين بمناسبة عيد النيروز", vec![]),
        ("emoji title", "نرنم بحبك يا يسوع", vec!["v10!"]),
        ("cue with words between", "هنرنم مع بعض ربنا موجود", vec!["v4!"]),
    ] {
        assert_eq!(hit(text), want, "{name}");
    }
    let mut m = vm();
    m.process("خلونا نرنم ترنيمة", 1.0);
    assert_eq!(hit_at(&mut m, "قلبي الخفاق", 0.0), ["v6!"], "title split across sentences");
    let mut m = vm();
    let a = m.process("هنرنم أنا عايز أشكرك", 1000.0);
    let b2 = m.process("هنرنم أنا عايز أشكرك", 5000.0);
    assert_eq!((a[0].repeat, b2.len(), b2[0].repeat), (Some(false), 1, Some(true)), "said again within minutes: marked as a repeat");
    let mut m = vm();
    m.process("هنرنم أنا عايز أشكرك", 1000.0);
    assert_eq!(m.process("هنرنم أنا عايز أشكرك", 1000.0 + 6.0 * 60000.0)[0].repeat, Some(false), "said again later: new");
    let mut m = vm();
    m.process("هنرنم ترنيمة أنا عايز أشكرك", 1.0);
    assert!(hit_at(&mut m, "ربنا موجود في كل ظروفنا", 0.0).is_empty(), "cue from the previous sentence does not count");
}

// ---- real playlist titles, and what the speech engines actually wrote when they were announced
#[test]
fn real_playlist_titles() {
    let t = vids(&[
        ("a1", "تفك الاسر - فيليب ويصا"), ("a2", "ترنیمة ربي حلو - الحیاة الأفضل رایز | Rabbi Helw - Better Life Rise"),
        ("a3", "ترنیمة حقك ده في أراضینا - الحیاة الأفضل | Ha'ak Da Fe Aradeena - Better Life"), ("a4", "ترنیمة بتحبني - الحیاة الأفضل رایز | Bethebeny - Better Life Rise"),
        ("a5", "ترنيمة \"سوف أدخل أبوابك \" .. فريق التسبيح"), ("a6", "أقـوياء    aqwiya2"), ("a7", "ترنمية مفيش غيرك يشبع"),
        ("a8", "ترنیمة یسوع أنت الملك - الحیاة الأفضل | Yasou Anta El Malek - Better Life"), ("a9", "Way Maker - English & Arabic Cover by B Sharp Band (Live from Beirut after the explosion)"),
        ("a10", "ترنيمة انت قائدنا يسوع البار - الحياة الأفضل | Enta Qaedna Yasou El Bar - Better Life"),
        ("b1", "ترنيمة باقدم نفسي ذبيحة / موسيقى هادئة / Relaxing music"), ("b2", "ترنيمة لا يكون ظلام / موسيقى هادئه / Relaxing music"),
        ("b3", "ترنيمة يامفتاح قلبي الصغير / موسيقي هادئه / Meditation music / Relaxing music"), ("b4", "ترنيمة لك ياسيدي / موسيقى هادئة / Relaxing music"),
        ("b5", "ترنيمة انا في سلام / موسيقى هادئة / Meditation music / Relaxing music"), ("b6", "ترنيمة بفضل نعمتك / موسيقي هادئه / Meditation music / Relaxing music"),
    ]);
    let hit = |text: &str| hit_at(&mut VideoMatcher::new(t.clone(), None), text, 1000.0);
    assert_eq!(aca_text::normalize("ترنیمة ربي حلو - الحیاة"), "ترنيمه ربي حلو الحياه", "Persian letters in titles are read");
    for (name, text, want) in [
        ("misheard: «التفوق الأسر» after «ترنيمي»", "يلا مع بعضنا من النم ترنيمي التفوق الأسر.", vec!["a1!"]),
        ("misheard: «تفوك الأسر»", "يلا نرنم ترنيمة تفوك الأسر.", vec!["a1!"]),
        ("misheard: «بقدم نفس زبيحة»", "يولي مرنم ترنيمة بقدم نفس زبيحة.", vec!["b1!"]),
        ("MSA «أقدم» for «باقدم»", "نرنم ترنيمة أقدم نفسي ذبيحة", vec!["b1!"]),
        ("joined words: «لايكون ظلام»", "نرنم ترنيمة لايكون ظلام", vec!["b2!"]),
        ("«ترنيمه لا يكون ظلام»", "هنرنم ترنيمه لا يكون ظلام", vec!["b2!"]),
        ("«يامفتاح» in the title, «يا مفتاح» spoken", "نرنم ترنيمة يا مفتاح قلبي الصغير", vec!["b3!"]),
        ("«ترنيمة …» on its own names the hymn: a card", "ترنيمة يا مفتاح قلبي الصغير", vec!["b3"]),
        ("a hymn quoted in a sermon: a card", "الأخ عنده ترنيمة جميلة بتقول باقدم نفسي ذبيحة", vec!["b1"]),
        ("its first line said in a prayer: a card", "يا رب باقدم نفسي ذبيحة ليك النهارده", vec!["b1"]),
        ("praise addressed to God is not an announcement", "عايزين نسبح اسمك يا رب باقدم نفسي ذبيحة", vec!["b1"]),
        ("«خلونا نرنم مع بعض ترنيمة …»", "خلونا نرنم مع بعض ترنيمة باقدم نفسي ذبيحة", vec!["b1!"]),
        ("«ونرنم مع بعض الترنيمة اللي بتقول …»", "وخلينا نيجي كلنا كده بانكسار قدام الرب ونرنم مع بعض الترنيمة اللي بتقول باقدم نفسي ذبيحة", vec!["b1!"]),
        ("«تعالوا نرنم كده ونقول …»", "تعالوا نرنم كده ونقول باقدم نفسي ذبيحة", vec!["b1!"]),
        ("«تعالوا نكمل تسبيح ونقول …»", "تعالوا نكمل تسبيح و نقول باقدم نفسي ذبيحة", vec!["b1!"]),
        ("«نختم تسبيحتنا واحنا بنقول …»", "تعالوا نختم تسبيحتنا واحنا بنقول باقدم نفسي ذبيحة", vec!["b1!"]),
        ("«قبل ما نسمع ترنيمة …»", "خلينا كلنا نصلي قبل ما نسمع ترنيمة اللي بتقول باقدم نفسي ذبيحة", vec!["b1!"]),
        ("«شغلوا …» to the operator", "شغلوا لنا باقدم نفسي ذبيحة", vec!["b1!"]),
        ("the title first, then «تعالوا نقف ونرنم الترنيمة دي»", "باقدم نفسي ذبيحة آمين تعالوا نقف ونرنم الترنيمة دي", vec!["b1!"]),
        ("let's sing …", "let's sing together way maker", vec!["a9!"]),
        ("a short title said in passing is nothing", "way maker is a great song by the way", vec![]),
        ("«ياسيدي» in the title", "نرنم ترنيمة لك يا سيدي", vec!["b4!"]),
        ("song name inside quotes", "هنرنم ترنيمة سوف أدخل أبوابك", vec!["a5!"]),
        ("Arabic + English run together", "نرنم ترنيمة أقوياء", vec!["a6!"]),
        ("English cue", "let's sing way maker", vec!["a9!"]),
        ("team name shared by many titles is not a title", "ترنيمة من الحياة الأفضل", vec![]),
        ("everyday: «انا في سلام» without a cue", "انا في سلام لأن ربنا معايا", vec![]),
        ("everyday: «مفيش غيرك يا رب يشبع»", "مفيش غيرك يا رب يشبع قلوبنا", vec![]),
        ("everyday: «بفضل النعمة احنا خلصنا»", "النهارده هنتكلم عن النعمة وبفضل النعمة احنا خلصنا", vec![]),
    ] {
        assert_eq!(hit(text), want, "{name}");
    }
    assert_eq!(VideoMatcher::new(t.clone(), None).process("نرنم ترنيمة لك يا سيدي", 1.0)[0].phrase, "لك ياسيدي", "heard note keeps the title spelling");
    // 17 Nov: «يلا نرنم ترنيمة رب يسوع الغالي» was heard for the title «ربي يسوع الغالي» and nothing came up
    let one = vids(&[("gh", "ترنيمة ربي يسوع الغالي- ترانيم كلمة ولحن"), ("x1", "أيها الفخاري الأعظم-ترانيم كلمة ولحن"), ("x2", "موسيقى يسوع بيدور")]);
    let said = |text: &str| hit_at(&mut VideoMatcher::new(one.clone(), None), text, 1000.0);
    assert_eq!(said("يلا نرنم ترنيمة رب يسوع الغالي"), ["gh!"], "«رب» for «ربي» in an announced title");
    assert!(said("يا رب ارحمنا كلنا").is_empty() && said("ربنا يسوع المسيح معانا النهارده").is_empty(), "… but not in everyday words");
    let mut m = VideoMatcher::new(t.clone(), None);
    m.process("انت قائدنا يا رب", 1.0);
    assert!(m.process("ربي يسوع حلو قوي", 2.0).is_empty(), "everyday: gap words do not make a title");
}

// ---- the video database (thousands of titles: asked only when a hymn is announced, and by the search box)
#[test]
fn the_video_database() {
    let k = "- ترانيم كلمة ولحن";
    let p = " | توزيع بولس باسيلى";
    let mut titles: Vec<String> = vec![
        format!("مالي سواك يا سيدي{k}"), format!("موسيقى ترنيمة مالى سواك (مع إعادات اضافية){p}"), format!("مالي غيرك ألجأ ليه{k}"),
        format!("أيها الفخاري الأعظم{k}"), format!("علمني أنتظرك يا رب{k}"), format!("ياراويني يايسوع بحنانك{k}"),
        format!("مستحق السجود (ياللي دفعت ثمن خطايانا){k}"), format!("قلبه حنين{k}"), format!("يا رب يا واحة{k}"),
        format!("موسيقى ترنيمة أنا إتكالى عليك | طبقة1{p}"), format!("موسيقى ترنيمة أنا إتكالى عليك | طبقة2{p}"), format!("سألوذ بحضنك من جهلي{k}"),
        format!("يا رب ارحم{k}"), format!("نشيد حمد في فمي{k}"), format!("مستحق كل المجد{k}"), format!("قدوس قدوس قدوس{k}"),
        format!("قدوس قدوس قدوس هاصوت الملائكة {k}"), format!("صوت الملايكة بيقول ايه{k}"),
    ];
    for i in 0..40 {
        titles.push(format!("عنوان تاني رقم {i}{k}")); // (so that what the lists share stands out, as in the real ones)
    }
    let make = |list: &[String]| SongIndex::new(list.iter().enumerate().map(|(i, t)| Video::new(format!("s{}", i + 1), t.clone())).collect());
    let db = || make(&titles);
    let s = |v: &[&str]| Some(v.iter().map(|x| x.to_string()).collect::<Vec<String>>());
    assert_eq!(ids(&db().process("خلونا نرنم مع بعض ترنيمة مالي سواك يا سيدي", 1.0)), s(&["s1", "s2"]), "announced: every song that begins like that, the full title first");
    assert_eq!(ids(&db().process("نرنم ترنيمة مالي سواك", 1.0)), s(&["s2", "s1"]), "… said in part: the title that is just that first");
    let kind = |t: &str| db().process(t, 1.0).map(|r| r.kind);
    assert_eq!((kind("خلونا نرنم مع بعض ترنيمة مالي سواك يا سيدي"), kind("فيه ترنيمة جميلة بتقول مالي سواك يا سيدي")), (Some("invite"), Some("cue")), "… it says whether we were invited to sing it");
    assert_eq!(ids(&db().process("ونرنم مع بعض الترنيمة اللي بتقول أيها الفخار الأعظم أنا كالخزف بين يديك", 1.0)), s(&["s4"]), "«الترنيمة اللي بتقول …», a word misheard");
    assert_eq!(ids(&db().process("تعالوا نرنم كده ونقول أنا اتكالي عليك", 1.0)), s(&["s10", "s11"]), "the same hymn in two keys: both");
    assert_eq!(ids(&db().process("فيه ترنيمة جميلة بتقول قلبه حنين حبه يبين", 1.0)), s(&["s8"]), "a word or two before the title");
    let r = db().process("خلونا نرنم ترنيمة عظيم هو الرب إلهنا", 1.0).expect("a hymn");
    assert_eq!((r.matches.len(), r.heard.as_str(), r.named), (0, "عظيم هو الرب الهنا", true), "nothing by that name: said so, with the words heard");
    let r = db().process("خلونا نرنم مع بعض ترنيمة سألوذ بحضنك من جهدي", 1.0);
    assert_eq!((ids(&r), r.map(|x| x.close)), (s(&["s12"]), Some(false)), "a word spelled a little differently still begins the title");
    let r = db().process("طب خلونا نرنم مع بعض ترنيمة مستحق كل المادة يا يسوع", 1.0);
    assert_eq!((ids(&r), r.as_ref().map(|x| x.close), r.map(|x| x.heard)), (s(&["s15"]), Some(true), Some("مستحق كل الماده يا يسوع".to_string())), "a word of the title heard as another word: the nearest, marked as that");
    let r = db().process("فيه ترنيمة بتقول مستحق كل المادة يا يسوع", 1.0).expect("a hymn");
    assert_eq!((r.kind, r.close), ("cue", true), "… it says when the hymn was only mentioned");
    assert_eq!(ids(&db().process("خلونا نرنم ترنيمة عظيم كل المادة يا يسوع", 1.0)), s(&[]), "… and the first word must be right");
    let r = db().process("يلا نرنم ترنيمه قدوس قدوس هات صوت الملائ", 1.0);
    assert_eq!((ids(&r), r.map(|x| x.close)), (s(&["s17", "s16"]), Some(true)), "a word said twice where the title has it three times (18 Nov)");
    assert_eq!(ids(&db().process("آه، نرنم ترنيمة قدوس، ها صوت الملائكة.", 1.0)).and_then(|v| v.first().cloned()).as_deref(), Some("s17"), "… «قدوس» said once (18 Nov)");
    assert!(db().process("مالي سواك يا سيدي يسوع", 1.0).is_none() && db().process("يا راويني يا يسوع بحنانك حياتي", 1.0).is_none(), "no announcement: the database is not asked");
    assert!(db().process("هنبدأ نكرم الرب بتقديم عطايانا وهنرنم ترنيمة مع حبيبي أسامة", 1.0).is_none(), "«ترنيمة مع حبيبي أسامة»: who leads it, not its name (28 Nov)");
    assert_eq!(ids(&db().process("خلونا نرنم مع بعض ترنيمة مالي سواك يا سيدي", 1.0)), s(&["s1", "s2"]), "«نرنم مع بعض …» still is");
    assert_eq!(ids(&db().process("نرنم ونقول يا رب احنا محتاجينك", 1.0)), s(&[]), "«يا رب» alone begins a hundred titles: not enough");
    let mut d = db();
    let a = d.process("تعالوا نقف ونرنم الترنيمة دي", 1.0);
    assert_eq!((a.is_none(), ids(&d.process("علمني أنتظرك يا رب", 2.0))), (true, s(&["s5"])), "the title in the next sentence");
    let mut d = db();
    d.process("خلونا نرنم ترنيمة مالي سواك يا سيدي", 1.0);
    assert!(d.process("انت يا رب فرحة قلبي", 2.0).is_none(), "one announcement, one answer");
    let mut d = db();
    d.process("نرنم ترنيمة مالي سواك يا سيدي", 1000.0);
    assert_eq!(d.process("يلا نرنم ترنيمة مالي سواك يا سيدي", 9000.0).map(|r| r.repeat), Some(true), "announced again within minutes: marked as a repeat");
    let search = |q: &str| db().search(q, None).iter().map(|v| v.id.clone()).collect::<Vec<String>>();
    assert_eq!(search("مالى سواك"), ["s1", "s2"], "search box: words anywhere in the title, spelling evened out");
    assert_eq!(search("الفخار الاعظم"), ["s4"], "search box: a word that sounds the same");
    assert!(search("كلام مش موجود").is_empty(), "search box: nothing");
    // 26 Nov, a family trying the hymns: «ترنيمة» heard as other words, and names heard a word or two off
    let mut more = titles.clone();
    for t in ["باركي يا نفسي الرب", "ما تعولش الهم وما تخافش", "على ضرب الأوتار بالهُتاف والتهليل", "مالناش غيرك انت"] {
        more.push(format!("{t}{k}"));
    }
    let db2 = || make(&more);
    let id = |t: &str| Some(format!("s{}", more.iter().position(|x| *x == format!("{t}{k}")).map_or(0, |i| i + 1)));
    assert_eq!(first(&db2().process("تقريباً ما لناش غيرك أنت يا لهنا.", 1.0)), id("مالناش غيرك انت"), "Soniox wrote «تقريباً» for «ترنيمة»");
    assert!(db2().process("هو تقريباً ما بقاش فيه حد خالص", 1.0).is_none() && db2().process("تقريباً ما تقعدش ليه", 1.0).is_none(), "… «تقريباً» in everyday words is nothing");
    assert_eq!(first(&db2().process("ترنيمت على درب الأوطان", 1.0)), id("على ضرب الأوتار بالهُتاف والتهليل"), "«ترنيمت على …» (the ة said as ت)");
    assert_eq!(first(&db2().process("ماشي هنحاول ترميمت على درب الأوتار", 1.0)), id("على ضرب الأوتار بالهُتاف والتهليل"), "«ترميمت» as the local model heard it");
    let r = db2().process("ترنيمة باركي يا نفس الراب", 1.0);
    assert_eq!((first(&r), r.as_ref().map(|x| x.close), r.map(|x| x.titled)), (id("باركي يا نفسي الرب"), Some(true), Some(true)), "«ترنيمة» right before a name heard a little off");
    assert_eq!(db2().process("فيه ترنيمة بتقول مستحق كل المادة يا يسوع", 1.0).map(|r| r.titled), Some(false), "… but not a hymn quoted in passing");
    assert_eq!(first(&db2().process("ترنيمة ما تقعدش لهم وما تخافش", 1.0)), id("ما تعولش الهم وما تخافش"), "«لهم» for «الهم»");
    // «طبقة …» is the key, not a name (29 Nov)
    let l = "موسيقى ترنيمة إسألونى عن يسوع l طبقة 1 l توزيع بولس باسيلى";
    assert_eq!(split_title(l), ["موسيقى ترنيمة إسألونى عن يسوع", "طبقة 1", "توزيع بولس باسيلى"], "a Latin l between Arabic words is a bar in a title");
    let mut keys = SongIndex::new(
        [l, "موسيقى ترنيمة ياصاحب الحنان | طبقة 1 | توزيع بولس باسيلى", "موسيقى ترنيمة ياصاحب الحنان | طبقة2 | توزيع بولس باسيلى"]
            .iter()
            .enumerate()
            .map(|(i, t)| Video::new(format!("k{i}"), *t))
            .collect(),
    );
    keys.process("ترنيمة.", 1000.0);
    assert!(keys.process("طبقة واحدة، طبقة اتنين ولا إيه دي؟", 3000.0).is_none(), "«طبقة واحدة، طبقة اتنين ولا إيه دي؟» after «ترنيمة.»: no hymn");
    let mut r = ids(&keys.process("آآ ترنيمة يا صاحب الحنان.", 9000.0)).unwrap_or_default();
    r.sort();
    assert_eq!(r, ["k1", "k2"], "… and a hymn named after it still lists every key");
}

// ---- hymn titles from the church's playlist (real titles; detect.test.js)
#[test]
fn church_playlist_titles() {
    let v = vids(&[
        ("c_jSr232q1U", "سلامك فاق العقول- موسيقى وكلمات"), ("7UypfTv1IpQ", "مالي سواك يا سيدي- ترانيم كلمة ولحن"),
        ("NMAKAAkUIqs", "ترنيمة يسوع بيدور عليا _ CTV"), ("eVLmy6joMR8", "موسيقى يسوع بيدور"), ("l9SNaHEz6BI", "موسيقي كل يوم تحت صليبك.wmv"),
        ("Mj8Z_h0-UGs", "ما يحسن في عينيك (يا شاريني بالدم الغالي)- ترانيم كلمة ولحن"), ("SA7BwrFk-WA", "ترنيمة ربي يسوع الغالي- ترانيم كلمة ولحن"),
        ("MKSb9snLVyg", "سألوذ بحضنك- ترانيم كلمة ولحن"), ("xJqHgQzzYws", "ترنيمة  يا صاحب الحنان (موسيقي)"), ("-uDe9MUqMGM", "دقي دقي يا اجراس (ليلة عيد)- ترانيم كلمة ولحن"),
    ]);
    let hit = |text: &str| VideoMatcher::new(v.clone(), None).process(text, 1000.0).iter().map(|m| m.video.id.clone()).collect::<Vec<String>>();
    for (name, text, want) in [
        ("title with \"- موسيقى وكلمات\" glued on", "يلا نرنم مع بعض ترنيمة سلامك فاق العقول", vec!["c_jSr232q1U"]),
        ("title with \"- ترانيم كلمة ولحن\"", "هنرنم دلوقتي ترنيمة مالي سواك يا سيدي", vec!["7UypfTv1IpQ"]),
        ("cue misheard: ترنيمت", "حين نمو دلوقتي ترنيمت مالي سواك يا سيدي", vec!["7UypfTv1IpQ"]),
        ("the full title wins over a shorter one inside it", "هنشوف فيديو ترنيمة يسوع بيدور عليا", vec!["NMAKAAkUIqs"]),
        ("file name used as a title (.wmv)", "تعالوا نسمع ترنيمة كل يوم تحت صليبك", vec!["l9SNaHEz6BI"]),
        ("the other name in brackets", "نرنم ترنيمة يا شاريني بالدم الغالي", vec!["Mj8Z_h0-UGs"]),
        ("short title still needs a cue word", "سألوذ بحضنك يا رب", vec![]),
        ("short title with a cue word", "نرنم سألوذ بحضنك", vec!["MKSb9snLVyg"]),
    ] {
        assert_eq!(hit(text), want, "{name}");
    }
    assert_eq!(VideoMatcher::new(v.clone(), None).phrases_for("xJqHgQzzYws"), ["يا صاحب الحنان"], "\"(موسيقي)\" in brackets is not a title");
}

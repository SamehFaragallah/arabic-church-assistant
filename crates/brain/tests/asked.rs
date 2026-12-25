//! A hymn asked for as people do it (24 Dec 2026, the Christmas Eve service; the user: "there were a few times we tried
//! getting a song and it did not understand it today"). The sentences are that evening's, as this PC's model heard them and
//! as Soniox did.
mod common;
use aca_console::{Act, Brain};
use aca_songs::{SongIndex, Video};
use common::*;
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

static DB: LazyLock<Arc<SongIndex>> = LazyLock::new(|| {
    let mut seen = std::collections::HashSet::new();
    let mut vids = Vec::new();
    for f in ["songs.json", "songs-given.json"] {
        let j: Value = serde_json::from_str(&std::fs::read_to_string(data(f)).unwrap_or_default()).unwrap_or(Value::Null);
        for src in j["sources"].as_array().into_iter().flatten() {
            for v in src["videos"].as_array().into_iter().flatten() {
                let (Some(id), Some(t)) = (v[0].as_str(), v[1].as_str()) else { continue };
                if seen.insert(id.to_string()) {
                    vids.push(Video::new(id, t));
                }
            }
        }
    }
    Arc::new(SongIndex::new(vids))
});
fn page() -> Page {
    let mut k = Page::new(json!({}));
    k.b.video_db(DB.clone());
    k.b.lyrics(SONGS.lyrics.clone(), SONGS.slides.clone(), &SONGS.passes);
    k.b.settle();
    k
}
/// the new hymn cards: (its song, how it was heard, its videos' titles)
fn cards(k: &Page) -> Vec<(String, String, Vec<String>)> {
    let mut out: Vec<(String, String, String, Vec<String>)> = Vec::new();
    for a in &k.acts {
        let Act::SongsCard(v) = a else { continue };
        let key = v["key"].as_str().unwrap_or("").to_string();
        let song = v["song"]["title"].as_str().unwrap_or("").to_string();
        match v["op"].as_str() {
            Some("new") => out.push((key, song, v["how"].as_str().unwrap_or("").to_string(),
                v["matches"].as_array().into_iter().flatten().map(|m| m["video"]["title"].as_str().unwrap_or("").to_string()).collect())),
            Some("song") => {
                if let Some(c) = out.iter_mut().rfind(|c| c.0 == key) {
                    c.1 = song;
                }
            }
            _ => {}
        }
    }
    out.into_iter().map(|c| (c.1, c.2, c.3)).collect()
}
/// one sentence said after `before`: the one card it makes
fn one(before: &[&str], text: &str) -> Option<(String, String, Vec<String>)> {
    let mut k = page();
    for b in before {
        k.say(b, 3.0);
    }
    let n = cards(&k).len();
    k.say(text, 3.0);
    let mut c = cards(&k);
    assert!(c.len() <= n + 1, "one card at most for «{text}»: {c:?}");
    (c.len() > n).then(|| c.remove(n))
}
fn first(c: &Option<(String, String, Vec<String>)>) -> &str {
    c.as_ref().and_then(|c| c.2.first()).map_or("", String::as_str)
}

#[test]
fn two_words_for_a_hymn_in_one_sentence() {
    for text in [
        "نفتكر الملاك يسوع في الترنيمة بتقول في الليل الساكت والضلمة كان هو النور مش دي دي مش في الترنيمة بس هو كان النور يعني في الضلمة.",
        "وآآ، نفتكر ده كل، كل يوم. فتعالوا نسبح ونكمل، آآ، نفتكر ميلاد يسوع. آآ، في الترنيمة بتقول: «في الليل الساكت والضلمة كان هو النور». مش دي، دي مش في الترنيمة، بس هو",
    ] {
        let c = one(&[], text);
        assert_eq!(c.as_ref().map(|c| c.0.as_str()), Some("في الليل الساكت"), "{text}");
        assert!(first(&c).starts_with("في الليل الساكت والضلمة"), "{c:?}");
    }
    // the last word for a hymn has nothing after it
    let c = one(&[], "خلينا نرنم مع بعض آآ شعبك يعلن بك إيمانه. يعمل إيه؟ يتمسك بوعودك. خلينا نتمسك بوعود الرب النهاردة. خلينا نرنم مع بعض.");
    assert_eq!(c.map(|c| (c.0, c.1)), Some(("شعبك يعلن بيك إيمانه".into(), "announced".into())));
    let c = one(&[], "واحده نقول مش قصه وخلاص ترنيمه مش قصه وخلاص");
    assert_eq!(c.map(|c| c.0).as_deref(), Some("مش قصة وخلاص"));
}

#[test]
fn a_name_with_no_word_for_a_hymn() {
    for text in ["كل سنة وانتم طيبين تعالوا واحنا بنختم تعالوا نقول نعيد لك نحتفل بك", "كل سنة وأنتم طيبين. تعالوا وإحنا بنختم تعالوا نقول آآ نعيد لك نحتفل بك"] {
        let c = one(&[], text);
        assert_eq!(c.as_ref().map(|c| c.1.as_str()), Some("announced"), "{text}");
        assert!(first(&c).starts_with("نعيّدُ لكَ نحتفلُ بكَ"), "{c:?}");
    }
    // talk and prayer after «نقول» are no hymn
    for text in [
        "تعالوا نصلي ونقول يا رب انا محتاج لمسه غير عاديه تيجي علي وعلى بيتي",
        "خلينا نقول يا رب احنا ما لناش غيرك",
        "نقول له انا بحبك يا رب من كل قلبي",
        "ممكن نقول ان الكنيسه كلها بتصلي النهارده",
        "هنقول ايه للناس اللي بره",
        "نقول مجد الرب علينا يرى بقوه",
        "تعالوا نقول كل سنة وانتم طيبين",
        "بنقول حاجات كتير قوي في وقت قليل",
    ] {
        assert_eq!(one(&[], text), None, "{text}");
    }
}

#[test]
fn the_name_said_alone() {
    let talk = "نفتكر ميلاد يسوع في الترنيمه الجايه";
    for (before, text, video) in [
        (talk, "في الليل الساكت والضلمة", "في الليل الساكت والضلمة"),
        ("خلاص احنا هترنم وترنيمه ختاميه ولا", "نعيد لك نحتفل بك", "نعيّدُ لكَ نحتفلُ بكَ"),
    ] {
        let c = one(&[before], text);
        assert!(first(&c).starts_with(video), "«{text}»: {c:?}");
        // not when nobody spoke of hymns (the words of a sermon are the names of songs too)
        assert_eq!(one(&["كلمنا في هذه الايام الاخيره في ابنه"], text), None, "«{text}» in a sermon");
    }
    // the card of a moment ago comes back, and there is no second one
    let mut k = page();
    k.say("في الترنيمة بتقول في الليل الساكت والضلمة كان هو النور مش دي دي مش في الترنيمة بس هو كان النور يعني", 1.0);
    k.say("في الليل الساكت والضلمة", 9.0);
    assert_eq!(cards(&k).len(), 1);
    assert!(k.songs_cards().iter().any(|c| c["op"] == "again"), "back at the top");
}

#[test]
fn found_while_it_is_said() {
    // (tonight's previews, one a second)
    let previews = [
        "نفتكر ميلاد يسوع ا", "نفتكر ميلاد يسوع في الترنيمه", "نفتكر ميلاد يسوع في الترنيمه بتقول في الليل", "نفتكر ميلاد يسوع في الترنيمه بتقول في الليل الساكت والضلمه",
        "نفتكر ميلاد يسوع في الترنيمه بتقول في الليل الساكت والضلمه كان هو النور", "نفتكر الملاك يسوع في الترنيمه بتقول في الليل الساكت والضلمه كان هو النور مش دي",
        "نفتكر الملاك يسوع في الترنيمة بتقول في الليل الساكت والضلمة كان هو النور مش دي دي مش في الترنيمة بس هو كان النور يعني في الضلمة",
    ];
    let mut k = page();
    let mut at = None;
    for (i, p) in previews.iter().enumerate() {
        k.go(k.t + 1.0);
        k.interim_now(p, Some(17.0));
        if at.is_none() && !cards(&k).is_empty() {
            at = Some(i);
        }
    }
    assert_eq!(at, Some(4), "the second preview that has three words of its name (the last word of a preview does not count)");
    k.go(k.t + 1.0);
    k.final_now("نفتكر الملاك يسوع في الترنيمة بتقول في الليل الساكت والضلمة كان هو النور مش دي دي مش في الترنيمة بس هو كان النور يعني في الضلمة.", Some(17.0));
    assert_eq!(cards(&k).len(), 1, "no second card with the finished sentence: {:?}", cards(&k));
    assert_eq!(cards(&k)[0].0, "في الليل الساكت");
    assert_eq!(k.posts("/api/hymn").len(), 1, "one line in the log");
    // announced by «نقول»
    let mut k = page();
    for p in ["كل سنة وانتم طيبين تعالوا واحنا بنختم تعالوا نقول نعيد لك نحتفل", "كل سنة وانتم طيبين تعالوا واحنا بنختم تعالوا نقول نعيد لك نحتفل بك", "كل سنة وانتم طيبين تعالوا واحنا بنختم تعالوا نقول نعيد لك نحتفل بك أنت"] {
        k.go(k.t + 1.0);
        k.interim_now(p, Some(903.0));
    }
    k.final_now("كل سنة وانتم طيبين تعالوا واحنا بنختم تعالوا نقول نعيد لك نحتفل بك أنت مليكنا", Some(903.0));
    assert_eq!(cards(&k).len(), 1);
}

#[test]
fn the_music_first_among_a_songs_videos() {
    let c = one(&[], "فخلينا كده نرنم مع بعض فوق الرئاسات فوق السلاطين مين هو").expect("a card");
    let short: Vec<&str> = c.2.iter().map(|t| t.split('(').next().unwrap_or("").trim_end_matches([' ', '|'])).collect();
    assert_eq!(short, ["موسيقى ترنيمة فوق الرياسات | طبقة1 | توزيع بولس باسيلى", "موسيقى ترنيمة فوق الرياسات | طبقة2 | توزيع بولس باسيلى", "فوق الرياسات فوق السلاطين- ترانيم كلمة ولحن"]);
    // the children's hymn, not one that begins with a word like it («موسيقى ترنيمة حبكِ يا مريم …» was first)
    let c = one(&[], "ترنيمات وآيات الترنيمة الأولى حبك بيحير.");
    assert!(first(&c).starts_with("حبك بيحير جيت طفل صغير"), "{c:?}");
    let c = one(&[], "خلينا نرنم مع بعض شعبك يعلن بيك إيمانه").expect("a card");
    let keys: Vec<Option<char>> = c.2.iter().map(|t| t.split("طبقة").nth(1).and_then(|r| r.trim_start().chars().next())).collect();
    assert_eq!(&keys[..4], [Some('1'), Some('2'), Some('3'), None], "{:?}", c.2);
    assert!(c.2[3].contains("موسيقى"), "the music with no key said after those with one: {:?}", c.2);
}

#[test]
fn talk_after_a_word_for_a_hymn() {
    for text in [
        "ما فيش يعني حته كده بنفضى فيها ان احنا نسمع صوت الله من خلال الكلمه في الكتاب المقدس او من خلال الوعظه او من خلال الترنيمه لكن خلي الرب",
        "تحبوا نقوم على بعضينا كده انا حاسه اني اه يعني شاركوا في الترنيم كده يعني مش بس ان احنا نحو الرب يعني خلينا كلنا نعلي اصواتنا بالترنيم يعني مش مش المرنم بس اللي هو بيقود الكنيسه او يرنم لكن",
        "كل شعب الرب كده يشارك بذبيحه بنقدم بيها يعني تسبيحنا بنرفع ذبيحه للرب فخلينا كلنا نشارك فيه",
        "انا بشكر الرب لاجل الترنيم الرائع والمرنمات الرائعات ولاجل كل حد موجود في الكنيسه",
        "خلينا كده نصلي انا حاسه ان في كده يعني حرب كده حتى على الترنيم يعني انا مش متعود ان انا اقف ارنم وزوري يعمل شارع كده",
        "خلاص احنا هترنم وترنيمه ختاميه ولا",
        "خلاص إحنا هترنموا ترنيمة ختامية ولا؟",
        "اصلي من اجل وقت العباده والتسبيح بنصلي من اجل وقت الكلمه ووقت الشركه بارك يومنا",
    ] {
        assert_eq!(one(&[], text), None, "{text}");
    }
    // a song that is not here, really asked for: its card, and YouTube is asked
    for (text, heard) in [
        ("يلا نرنم مع بعض ترنيمة سماء جديده فوق الجبل الاخضر", "سماء جديده فوق الجبل الاخضر"),
        ("ترنيمة بستان الزيتون والقمر الحزين.", "بستان الزيتون والقمر الحزين"),
    ] {
        let mut k = page();
        k.say(text, 1.0);
        let c = k.songs_cards();
        assert_eq!(c.iter().filter(|c| c["op"] == "new").map(|c| c["heard"].as_str().unwrap_or("")).collect::<Vec<_>>(), [heard], "{text}");
    }
}

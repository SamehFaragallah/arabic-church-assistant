//! Every pair of the old i18n.js is here with the same text, every rule is here, and t() gives what the old t() gave
//! for the sample strings (tests/i18n_js.json, made by tests/js/dump_i18n.js from the old file).
use aca_ui::i18n::{self, Lang};

#[test]
fn same_as_the_old_file() {
    let j: serde_json::Value = serde_json::from_str(include_str!("i18n_js.json")).expect("dump");
    let pairs = j["pairs"].as_array().expect("pairs");
    let mut missing = Vec::new();
    for p in pairs {
        let (k, v) = (p[0].as_str().unwrap_or(""), p[1].as_str().unwrap_or(""));
        if i18n::pair(k) != Some(v) {
            missing.push(k.to_string());
        }
    }
    assert!(missing.is_empty(), "{} pairs differ: {:?}", missing.len(), &missing[..missing.len().min(5)]);
    // (and the ones added in the rewrite, none of them an old one's English)
    let added: Vec<(&str, &str)> = i18n::ADDED_TSV.lines().filter_map(|l| l.split_once('\t')).collect();
    for (k, v) in &added {
        assert!(!pairs.iter().any(|p| p[0].as_str() == Some(k)), "{k} was in the old file");
        assert_eq!(i18n::pair(k), Some(v.trim()), "{k}");
    }
    let added_rx: Vec<(String, String)> = serde_json::from_str(i18n::ADDED_RULES_JSON).expect("added rules");
    let (np, nr) = i18n::counts();
    assert_eq!(np, pairs.len() + added.len());
    assert_eq!(nr, j["rx"].as_array().map_or(0, |a| a.len()) + added_rx.len(), "every rule compiles");
    let mut bad = Vec::new();
    for c in j["cases"].as_array().expect("cases") {
        let (inp, want) = (c[0].as_str().unwrap_or(""), c[1].as_str().unwrap_or(""));
        // (on a Mac "this PC" is "this Mac", in English and where there is no Arabic)
        let here = |s: &str| if cfg!(target_os = "macos") { i18n::on_a_mac(s) } else { s.to_string() };
        let got = i18n::t_in(Lang::Ar, inp);
        if got != want && got != here(want) {
            bad.push(format!("{inp:?}\n  js:   {want:?}\n  rust: {got:?}"));
        }
        assert_eq!(i18n::t_in(Lang::En, inp), here(inp));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert_eq!(i18n::arabic_digits("3:16"), "٣:١٦");
}

/// The lines added in the rewrite: the console's, with their numbers, and the new lines of Settings.
#[test]
fn the_added_lines() {
    let ar = |s: &str| i18n::t_in(Lang::Ar, s);
    assert_eq!(ar("2,458 songs"), "2,458 ترنيمة");
    assert_eq!(ar("1 song"), "ترنيمة واحدة");
    assert_eq!(ar("2 songs"), "ترنيمتان");
    assert_eq!(ar("5 songs"), "5 ترانيم");
    assert_eq!(ar("4 verses and a chorus"), "4 أعداد وقرار");
    assert_eq!(ar("1 verse"), "عدد واحد");
    assert_eq!(ar("12 verses"), "12 عددًا");
    assert_eq!(ar("3 of our videos"), "3 فيديوهات من فيديوهاتنا");
    // (a « · » list part by part, as the search's counts)
    assert_eq!(ar("2 songs · a verse · YouTube"), "ترنيمتان · آية · يوتيوب");
    assert_eq!(ar("our playlists and 9,832 saved titles"), "قوائمنا و9,832 عنوانًا محفوظًا");
    assert_eq!(ar("All the results for «الرب راعي», in the Videos view"), "كل نتائج «الرب راعي»، في صفحة الفيديوهات");
    assert_eq!(ar("YouTube search didn't work: timed out"), "تعذّر البحث في يوتيوب: timed out");
    assert_eq!(ar("Results for "), "نتائج ");
    // (why a card stays a card: every reason the director gives has its Arabic)
    let why = include_str!("../../director/src/director.rs");
    let held: Vec<&str> = i18n::ADDED_TSV.lines().filter_map(|l| l.strip_prefix("Not on screen: ")?.split_once('\t')).map(|x| x.0).collect();
    assert!(held.len() == 18 && held.iter().all(|h| why.contains(&format!("\"{h}\""))), "{held:?}");
    assert_eq!(ar("Not on screen: Hold is on"), "ليست على الشاشة: الانتظار مفعّل");
    assert_eq!(ar("● processor · 0.4 s"), "● المعالج · 0.4 s");
    assert_eq!(ar("muted"), "صامت");
    assert_eq!(ar("our playlists and 3 saved titles"), "قوائمنا و3 عناوين محفوظة");
    assert_eq!(ar("5 with the words and music for “ترنيمة اشتياق”"), "نتائج «ترنيمة اشتياق»: 5 منها بالكلمات والموسيقى");
    assert_eq!(ar("3 of the 12 in our playlists match “اشتياق”"), "يطابق «اشتياق» 3 من 12 في قوائمنا");
    assert_eq!(ar("120+ in the video database for “x”"), "في قاعدة بيانات الفيديوهات لـ«x»: 120+");
    assert_eq!(ar("Soniox understands Arabic and English at once"), "يفهم Soniox العربية والإنجليزية معًا");
    assert!(ar(", needs the internet, and costs about 12 cents an hour.").starts_with("\u{200b}، ويحتاج"));
    // (rule 40 of the old file with the new words of Settings → Speech recognition → Automatic)
    assert_eq!(ar("This PC: Sameh's AI Speech Model can run here → the model on this computer"), "هذا الكمبيوتر: يمكن أن يعمل عليه نموذج سامح للكلام بالذكاء الاصطناعي ← النموذج على هذا الكمبيوتر");
    // no line the app shows now speaks of Google listening, Chrome or a download, in either language
    for (en, a) in i18n::ADDED_TSV.lines().filter_map(|l| l.split_once('\t')) {
        for w in ["Google", "Chrome", "download", "0.3 GB", "تنزيل", "يُنزَّل", "٠٫٣"] {
            assert!(!en.contains(w) && !a.contains(w), "{en}");
        }
    }
}

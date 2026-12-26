//! The English under a verse (23 Dec 2026, the user: «make the English text have less margin to the screen so it can have
//! its font larger»): larger than it was, the Arabic as large as it was, and nothing past the edges, for real verses from
//! the shortest to the longest. What it was before: english-before.tsv; both, in a table: english-table.md.
use aca_display::layout::{Plan, plan};
use aca_display::state::DisplayState;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;

/// (its reference in English and Arabic, book, chapter, from, to)
const VERSES: [(&str, &str, usize, usize, usize, usize); 15] = [
    ("John 11:35", "يوحنا ١١: ٣٥", 43, 11, 35, 35),
    ("1 Thessalonians 5:17", "تسالونيكي الأولى ٥: ١٧", 52, 5, 17, 17),
    ("Psalm 23:1", "مزمور ٢٣: ١", 19, 23, 1, 1),
    ("John 3:16", "يوحنا ٣: ١٦", 43, 3, 16, 16),
    ("Romans 8:28", "رومية ٨: ٢٨", 45, 8, 28, 28),
    ("Philippians 4:6", "فيلبي ٤: ٦", 50, 4, 6, 6),
    ("Isaiah 9:6", "إشعياء ٩: ٦", 23, 9, 6, 6),
    ("Isaiah 40:31", "إشعياء ٤٠: ٣١", 23, 40, 31, 31),
    ("Ephesians 6:12", "أفسس ٦: ١٢", 49, 6, 12, 12),
    ("Psalm 23:1-3", "مزمور ٢٣: ١-٣", 19, 23, 1, 3),
    ("Romans 8:38-39", "رومية ٨: ٣٨-٣٩", 45, 8, 38, 39),
    ("John 1:1-5", "يوحنا ١: ١-٥", 43, 1, 1, 5),
    ("1 Corinthians 13:4-7", "كورنثوس الأولى ١٣: ٤-٧", 46, 13, 4, 7),
    ("Revelation 20:4", "رؤيا يوحنا ٢٠: ٤", 66, 20, 4, 4),
    ("Esther 8:9", "أستير ٨: ٩", 17, 8, 9, 9),
];
const WINDOWS: [(f32, f32); 3] = [(1920.0, 1080.0), (1920.0, 1200.0), (1024.0, 768.0)];

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
fn bible(name: &str) -> Value {
    let t = std::fs::read_to_string(dir().join("../../data").join(name)).unwrap();
    serde_json::from_str(t.trim_start_matches('\u{feff}')).unwrap()
}
fn state(ar: &Value, en: &Value, v: usize, settings: Value) -> DisplayState {
    let (name, label, book, chapter, from, to) = VERSES[v];
    let of = |b: &Value| (from..=to).map(|k| json!({ "n": k, "text": b[book - 1]["chapters"][chapter - 1][k - 1] })).collect::<Vec<_>>();
    let mut st = DisplayState::default();
    st.apply_settings(&json!({ "showEnglish": true, "transition": "none" }));
    st.apply_settings(&settings);
    st.apply_screen(&json!({ "type": "show", "label": label, "labelEn": name, "verses": of(ar), "en": of(en), "enVersion": "KJV" }));
    st
}
/// Nothing cut or past its box, 3 in 100 of the screen free around it at the least (over it 4.5: `FREE_OVER`) -> the verse's
/// size and the English's (px)
fn sizes(st: &DisplayState, w: f32, h: f32, what: &str) -> (f32, f32) {
    let Plan::Slide { blocks, fit, lower, .. } = plan(st, w, h) else { panic!("{what}: a verse") };
    assert_eq!(blocks.len(), 2, "{what}");
    for b in &blocks {
        assert!(b.width <= w * if lower { 0.8601 } else { 0.9401 }, "{what}: {} wide", b.width);
        for (t, x0, x1) in b.para.lines(Some(b.width)) {
            assert!(x0 >= -0.5 && x1 <= b.width + 0.5, "{what}: a line from {x0} to {x1} in {}: {t}", b.width);
        }
    }
    assert!(fit.height <= fit.limit + 0.5 && fit.limit <= h * if lower { 0.3801 } else { 0.9251 }, "{what}: {fit:?}");
    let verse = fit.fs_vh * h / 100.0 * st.settings.text_size();
    assert!(fit.en_px >= 0.4999 * verse && fit.en_px <= 0.7001 * verse, "{what}: English {} under {verse}", fit.en_px);
    (fit.font_px, fit.en_px)
}

#[test]
fn the_english_grows_and_the_arabic_stays() {
    aca_ui::fonts::load().unwrap();
    let (ar, en) = (bible("ar_vandyke.json"), bible("en_kjv.json"));
    // (verse, layout, text size, window: the Arabic's size, the English's)
    let before: HashMap<String, (f32, f32)> = include_str!("english-before.tsv").lines().map(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        (f[..4].join("\t"), (f[4].parse().unwrap(), f[5].parse().unwrap()))
    }).collect();
    let mut table = String::from("| verse | layout | text size | window | Arabic px | English px before | now | |\n|---|---|---|---|---|---|---|---|\n");
    let mut more = Vec::new();
    for (layout, size, tashkeel) in [("full", "1", true), ("full", "1.5", false), ("lower", "1", true), ("lower", "1.5", false)] {
        for (w, h) in WINDOWS {
            for (v, verse) in VERSES.iter().enumerate() {
                let st = state(&ar, &en, v, json!({ "layout": layout, "textSize": size.parse::<f32>().unwrap(), "tashkeel": tashkeel }));
                let what = format!("{}\t{layout}\t{size}\t{w}x{h}", verse.0);
                let (a, e) = sizes(&st, w, h, &what);
                let (a0, e0) = before[&what];
                // (26 Dec 2026: the word after a verse's number is not joined to it any more, its first letter is a little wider:
                //  one part in a hundred at the most, where five verses are up)
                assert!((a - a0).abs() < 0.01 * a0, "{what}: the Arabic is {a} px, it was {a0}");
                assert!(e > e0 - 0.06, "{what}: the English is {e} px, it was {e0}");
                writeln!(table, "| {} | {layout} | {size} | {w}x{h} | {a:.0} | {e0:.0} | {e:.0} | x{:.2} |", verse.0, e / e0).unwrap();
                if layout == "full" {
                    more.push(e / e0);
                }
            }
        }
    }
    std::fs::write(dir().join("tests/english-table.md"), table).unwrap();
    more.sort_by(f32::total_cmp);
    // (the least: the longest verse on a 16:10 screen, which had the least room to win)
    assert!(more[0] > 1.05 && more[more.len() / 2] > 1.27, "full screen: least x{}, in the middle x{}", more[0], more[more.len() / 2]);
}

#[test]
fn every_font_and_setting_fits() {
    aca_ui::fonts::load().unwrap();
    let (ar, en) = (bible("ar_vandyke.json"), bible("en_kjv.json"));
    for font in ["naskh", "scheherazade", "cairo", "kufi", "readex", "tajawal"] {
        for (layout, size, spacing, tashkeel, reference) in [("full", 1.0, 1.0, true, true), ("full", 2.0, 0.7, false, true), ("full", 0.6, 1.3, true, false), ("lower", 1.0, 1.0, false, true)] {
            for (w, h) in WINDOWS {
                for v in [0, 1, 3, 10, 14] {
                    let st = state(&ar, &en, v, json!({ "font": font, "layout": layout, "textSize": size, "lineSpacing": spacing, "tashkeel": tashkeel, "showReference": reference }));
                    sizes(&st, w, h, &format!("{} {font} {layout} {size} {spacing} {w}x{h}", VERSES[v].0));
                }
            }
        }
    }
}

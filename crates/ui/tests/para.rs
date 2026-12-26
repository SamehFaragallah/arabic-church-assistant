//! Para without a window: the fonts load under the names the tables use, a reference never splits across lines, and
//! no line reaches past its box, in each of the six Arabic fonts, with the mixed sizes of a verse and its reference.
use aca_ui::fonts::{self, ARABIC_FONTS, DISPLAY_FONT_KEYS};
use aca_ui::{Align, Dir, Para, Span};
use iced::Color;

const VERSE: &str = "لِأَنَّهُ هَكَذَا أَحَبَّ ٱللهُ ٱلْعَالَمَ حَتَّى بَذَلَ ٱبْنَهُ ٱلْوَحِيدَ، لِكَيْ لَا يَهْلِكَ كُلُّ مَنْ يُؤْمِنُ بِهِ، بَلْ تَكُونُ لَهُ ٱلْحَيَاةُ ٱلْأَبَدِيَّةُ.";
const EN: &str = "For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life.";

fn setup() {
    let n = fonts::load().expect("fonts load");
    assert!(n >= 20, "{n} font files");
}

#[test]
fn families_and_weights() {
    setup();
    for f in ARABIC_FONTS {
        let w = fonts::weights_of(f.family);
        assert!(w.contains(&400), "{} has 400: {w:?}", f.family);
        assert_eq!(w.iter().any(|&x| x >= 600), f.bold, "{} has a bold: {w:?}", f.family);
    }
    for fam in [fonts::GARAMOND, fonts::PLEX, fonts::PLEX_ARABIC] {
        assert!(fonts::weights_of(fam).contains(&400), "{fam}");
    }
    assert_eq!(fonts::arabic_font("amiri").family, fonts::NASKH);
    assert_eq!(fonts::arabic_font("nothing").key, "naskh");
    let nl = fonts::normal_line_height(fonts::font(fonts::NASKH, 400));
    assert!(nl > 1.0 && nl < 3.0, "normal line height {nl}");
}

fn verse_para(family: &'static str, size: f32, label: &str) -> Para {
    let gold = Color::from_rgb8(0xD9, 0xB2, 0x6A);
    Para::rich(vec![
        Span::new(VERSE),
        Span::new(format!("\u{a0}\u{a0}{label}")).nowrap().color(gold).font(fonts::font(family, 700)).scale(0.52),
    ])
    .font(fonts::font(family, 400))
    .size(size)
    .line_height(1.55)
    .align(Align::Center)
    .dir(Dir::Rtl)
}

#[test]
fn reference_never_splits() {
    setup();
    let label = "يوحنا ٣: ١٦";
    for key in DISPLAY_FONT_KEYS {
        let f = fonts::arabic_font(key);
        for w in [300.0f32, 420.0, 555.0, 700.0, 900.0, 1250.0] {
            let p = verse_para(f.family, 54.0, label);
            let lines = p.lines(Some(w));
            let joined = aca_ui::para::nowrap(label);
            let with_ref: Vec<_> = lines.iter().filter(|l| l.0.contains('٣') || l.0.contains('١')).collect();
            assert!(lines.iter().any(|l| l.0.contains(&joined)), "{key} at {w}: the reference split: {lines:?} {with_ref:?}");
        }
        // English: "John 3:16" after the English
        let p = Para::rich(vec![Span::new(EN), Span::new("\u{a0}\u{a0}John 3:16").nowrap().scale(0.78)])
            .font(fonts::font(fonts::GARAMOND, 400))
            .size(30.0)
            .line_height(1.5)
            .align(Align::Center)
            .dir(Dir::Ltr);
        for w in [200.0f32, 333.0, 480.0, 640.0] {
            let lines = p.lines(Some(w));
            assert!(lines.iter().any(|l| l.0.contains("John\u{a0}3:16")), "en at {w}: {lines:?}");
        }
    }
}

#[test]
fn no_line_past_its_box() {
    setup();
    for key in DISPLAY_FONT_KEYS {
        let f = fonts::arabic_font(key);
        for size in [30.0f32, 54.0, 80.0] {
            for w in [480.0f32, 777.0, 960.0, 1728.0] {
                let p = verse_para(f.family, size * f.scale, "يوحنا ٣: ١٦");
                for (t, x0, x1) in p.lines(Some(w)) {
                    assert!(x0 >= -0.5 && x1 <= w + 0.5, "{key} size {size} width {w}: a line from {x0} to {x1}: {t}");
                }
                let m = p.measure(Some(w));
                assert!(m.lines >= 1 && m.height >= p.get_size() * 1.55 - 0.01, "{key}: {m:?}");
            }
        }
    }
}

#[test]
fn raised_parts_leave_room() {
    setup();
    // a passage: verse numbers raised before each verse; the paragraph is as tall as without them
    let n = |s: &str| Span::new(format!("\u{202f}{s}\u{202f}")).scale(0.45).raise(0.405);
    let p = Para::rich(vec![n("١٦"), Span::new(format!("{VERSE} ")), n("١٧"), Span::new(VERSE)])
        .font(fonts::font(fonts::NASKH, 400))
        .size(40.0)
        .line_height(1.55)
        .align(Align::Center)
        .dir(Dir::Rtl);
    let m = p.measure(Some(900.0));
    let plain = Para::rich(vec![Span::new(format!("{VERSE} ")), Span::new(VERSE)])
        .font(fonts::font(fonts::NASKH, 400))
        .size(40.0)
        .line_height(1.55)
        .align(Align::Center)
        .measure(Some(900.0));
    assert_eq!(m.height / m.lines as f32, plain.height / plain.lines as f32);
}

/// A line cosmic-text makes too wide twice running (Arabic with English and Arabic-Indic digits in it) gives its last
/// words to the next line together, not a line each (21 Dec 2026: «٨٠» and «ساعة.» had each come out alone).
#[test]
fn words_put_down_by_hand_stay_together() {
    setup();
    let s = "تُفتح لوحة Soniox على صفحة Dashboard. اشحن الرصيد ببطاقة. يكلّف الاستماع نحو ١٢ سنتًا في الساعة، أي إن ١٠ دولارات تكفي نحو ٨٠ ساعة.";
    for dir in [Dir::Rtl, Dir::Auto] {
        let p = aca_ui::para(s).font(fonts::font(fonts::PLEX_ARABIC, 400)).size(14.0).line_height(1.6).dir(dir);
        for w in [694.0f32, 600.0, 500.0, 420.0] {
            let lines = p.lines(Some(w));
            for (t, x0, x1) in &lines {
                assert!(x1 - x0 <= w + 0.5, "{dir:?} {w}: a line past its box: {t}");
            }
            // no line of one word while the line before it had room for it
            let words: Vec<usize> = lines.iter().map(|(t, _, _)| t.split_whitespace().count()).collect();
            assert!(!words[1..].contains(&1) || words.len() == 1, "{dir:?} {w}: {words:?}");
            let joined: String = lines.iter().map(|(t, _, _)| t.trim_start_matches(['\u{200f}', '\u{200e}'])).collect::<Vec<_>>().join(" ");
            assert_eq!(joined.split_whitespace().collect::<Vec<_>>(), s.split_whitespace().collect::<Vec<_>>(), "{dir:?} {w}: every word once, in order");
        }
    }
}

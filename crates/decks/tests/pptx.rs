//! Presentations opened and drawn: what the slides say, what comes from the layout and the master, words from the right,
//! files that are not what they say they are.
mod common;
use aca_decks::Deck;
use common::*;
use image::RgbaImage;

/// The colour at a place given in points of a slide of 960 by 540.
fn at(p: &RgbaImage, x: f32, y: f32) -> [u8; 3] {
    let k = p.width() as f32 / 960.0;
    let c = p.get_pixel((x * k) as u32, (y * k) as u32).0;
    [c[0], c[1], c[2]]
}
/// The box round everything that is not of this colour (points).
fn ink(p: &RgbaImage, back: [u8; 3]) -> Option<(f32, f32, f32, f32)> {
    let k = p.width() as f32 / 960.0;
    let mut b: Option<(u32, u32, u32, u32)> = None;
    for (x, y, c) in p.enumerate_pixels() {
        if (0..3).any(|i| c.0[i].abs_diff(back[i]) > 60) {
            let (l, t, r, d) = b.unwrap_or((x, y, x, y));
            b = Some((l.min(x), t.min(y), r.max(x), d.max(y)));
        }
    }
    b.map(|(l, t, r, d)| (l as f32 / k, t as f32 / k, (r + 1) as f32 / k, (d + 1) as f32 / k))
}

#[test]
fn slides_and_their_words() {
    let title = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>Psalm </a:t></a:r><a:r><a:t>23 &amp; 24</a:t></a:r></a:p></p:txBody></p:sp>"#;
    let foot = r#"<p:sp><p:nvSpPr><p:cNvPr id="4" name="N"/><p:cNvSpPr/><p:nvPr><p:ph type="sldNum"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:fld type="slidenum"><a:t>7</a:t></a:fld></a:p></p:txBody></p:sp>"#;
    let m = Made {
        slides: vec![
            format!("{title}{}{foot}", words(10.0, 10.0, 300.0, 100.0, "<a:bodyPr/>", "<a:p><a:r><a:t>الرب راعي</a:t></a:r><a:br/><a:r><a:t>فلا يعوزني شيء</a:t></a:r></a:p><a:p/><a:p><a:r><a:t>The Lord is my shepherd</a:t></a:r></a:p>")),
            format!("[show=\"0\"]{}", words(10.0, 10.0, 300.0, 100.0, "<a:bodyPr/>", "<a:p><a:r><a:t>Hidden</a:t></a:r></a:p>")),
        ],
        ..Made::default()
    };
    let f = m.file("words.pptx");
    let d = Deck::open(&f.0).unwrap();
    assert_eq!(d.size(), (960.0, 540.0));
    assert_eq!(d.slides().len(), 2);
    let s = &d.slides()[0];
    assert_eq!(s.title, "Psalm 23 & 24");
    assert_eq!(s.text, "Psalm 23 & 24\nالرب راعي\nفلا يعوزني شيء\nThe Lord is my shepherd");
    assert!(!s.hidden && d.slides()[1].hidden);
    assert!(d.draw(2, 100).is_none() && d.trouble().is_none());
    assert_eq!(d.draw(0, 480).unwrap().dimensions(), (480, 270));
}

#[test]
fn a_slide_takes_from_its_layout_and_its_master_what_it_does_not_say() {
    // the master: a dark blue behind, a red band; the layout: where the title stands; the slide: only its words
    let ph = |own: &str, body: &str| format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr>{own}</p:spPr><p:txBody>{body}</p:txBody></p:sp>"#);
    let m = Made {
        master: format!(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="000080"/></a:solidFill></p:bgPr></p:bg>{}{}"#,
            shape(0.0, 500.0, 960.0, 40.0, "rect", r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#),
            ph(r#"<a:xfrm><a:off x="0" y="0"/><a:ext cx="12192000" cy="1270000"/></a:xfrm>"#, r#"<a:bodyPr anchor="ctr"/><a:lstStyle><a:lvl1pPr algn="l"><a:defRPr sz="6000"><a:solidFill><a:srgbClr val="FFFF00"/></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle><a:p><a:r><a:t>Click here</a:t></a:r></a:p>"#)
        ),
        // (across the middle, at the right)
        layout: ph(r#"<a:xfrm><a:off x="6096000" y="2540000"/><a:ext cx="6096000" cy="1270000"/></a:xfrm>"#, r#"<a:bodyPr/><a:lstStyle><a:lvl1pPr algn="r"/></a:lstStyle><a:p/>"#),
        slides: vec![ph("", "<a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>HHH</a:t></a:r></a:p>"), "[showMasterSp=\"0\"]".into()],
        ..Made::default()
    };
    let f = m.file("inherit.pptx");
    let d = Deck::open(&f.0).unwrap();
    let p = d.draw(0, 960).unwrap();
    assert_eq!(at(&p, 5.0, 5.0), [0, 0, 128], "the master's colour behind");
    assert_eq!(at(&p, 480.0, 520.0), [255, 0, 0], "the master's band");
    let words = ink(&image::imageops::crop_imm(&p, 0, 0, 960, 495).to_image(), [0, 0, 128]).unwrap();
    // 60 points large, at the right edge of the layout's box (its inner edge 7.2 in), in the middle of its height
    assert!((words.2 - 952.8).abs() < 6.0, "at the right: {words:?}");
    let mid = (words.1 + words.3) / 2.0;
    assert!((mid - 250.0).abs() < 6.0, "in the middle: {words:?}");
    assert!((words.3 - words.1 - 43.0).abs() < 2.0, "a capital of 60 points is 43 high: {words:?}");
    let c = p.pixels().filter(|c| c.0[0] > 250 && c.0[1] > 250 && c.0[2] < 5).count();
    assert!(c > 500, "in the master's yellow");
    let q = d.draw(1, 960).unwrap();
    assert_eq!(at(&q, 480.0, 520.0), [0, 0, 128], "this slide hides what the master shows");
}

#[test]
fn arabic_from_the_right_with_a_number_and_english_in_it() {
    let run = |t: &str| format!(r#"<a:r><a:rPr lang="ar-EG" sz="4000"/><a:t>{t}</a:t></a:r>"#);
    let slide = |t: &str, p: &str| words(0.0, 0.0, 960.0, 100.0, r#"<a:bodyPr lIns="0" rIns="0"/>"#, &format!("<a:p><a:pPr {p}/>{}</a:p>", run(t)));
    let m = Made { slides: vec![slide("مزمور", r#"algn="r" rtl="1""#), slide("مزمور 23", r#"algn="r" rtl="1""#), slide("مزمور", r#"algn="ctr" rtl="1""#), slide("23 مزمور", "")], ..Made::default() };
    let f = m.file("arabic.pptx");
    let d = Deck::open(&f.0).unwrap();
    let b: Vec<_> = (0..4).map(|i| ink(&d.draw(i, 960).unwrap(), [255; 3]).unwrap()).collect();
    assert!((b[0].2 - 960.0).abs() < 6.0 && b[0].0 > 700.0, "at the right edge: {:?}", b[0]);
    // the number is read after the word, so it stands at its left
    assert!(b[1].0 < b[0].0 - 30.0 && (b[1].2 - b[0].2).abs() < 1.0, "{:?} {:?}", b[0], b[1]);
    let one = b[0].2 - b[0].0;
    // (as wide, but for the column of points a half step to the side can add)
    assert!(((b[2].0 + b[2].2) / 2.0 - 480.0).abs() < 6.0 && (b[2].2 - b[2].0 - one).abs() <= 1.0, "in the middle: {:?}, at the right {:?}", b[2], b[0]);
    // its letters are joined: nothing empty between them (م س ل م)
    let m = Made { slides: vec![slide("مسلم", ""), slide("م س ل م", "")], ..Made::default() };
    let f = m.file("joined.pptx");
    let d = Deck::open(&f.0).unwrap();
    let pieces = |i: usize| {
        let p = d.draw(i, 960).unwrap();
        let full: Vec<bool> = (0..p.width()).map(|x| (0..p.height()).any(|y| p.get_pixel(x, y).0[0] < 128)).collect();
        full.windows(2).filter(|w| w[1] && !w[0]).count()
    };
    assert_eq!((pieces(0), pieces(1)), (1, 4));
    assert!(b[3].0 < 6.0, "from the left when the paragraph is: {:?}", b[3]);
}

/// What PowerPoint does with lines and words, measured from its own pictures of slides made up for that.
#[test]
fn lines_and_letters_as_powerpoint_puts_them() {
    let run = |t: &str, how: &str, more: &str| format!(r#"<a:r><a:rPr {how}>{more}<a:latin typeface="Arial"/><a:cs typeface="Arial"/></a:rPr><a:t>{t}</a:t></a:r>"#);
    let new = |size: u32| format!(r#"<a:br><a:rPr sz="{size}00"/></a:br>"#);
    let body = r#"<a:bodyPr lIns="0" tIns="0" rIns="0" bIns="0"/>"#;
    let slide = |body: &str, p: &str, x: &str| words(0.0, 0.0, 900.0, 300.0, body, &format!("<a:p>{p}{x}</a:p>"));
    let list = |from: u32, back: i32| format!(r#"<a:pPr marL="{}" indent="{}"><a:buFont typeface="Arial"/><a:buChar char="•"/></a:pPr>"#, from * 12700, back * 12700);
    let h = run("HH", r#"sz="2400""#, "");
    let red = r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
    let two = |a: &str, b: &str| run("مح", r#"lang="ar-EG" sz="6000""#, "") + &run("مد", &format!(r#"lang="ar-EG" {a}"#), b);
    let said = |space: &str| run("سلام", r#"lang="ar-EG" sz="4000""#, red) + &run(" ", &format!(r#"lang="{space}" sz="4000""#), "") + &run("على", r#"lang="ar-EG" sz="4000""#, "");
    let deep = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="B"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="6096000" cy="1270000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:pPr lvl="2"/><a:r><a:t>HH</a:t></a:r></a:p></p:txBody></p:sp>"#;
    let m = Made {
        styles: r#"<p:titleStyle/><p:bodyStyle><a:lvl1pPr><a:defRPr sz="2800"/></a:lvl1pPr><a:lvl3pPr><a:defRPr/></a:lvl3pPr></p:bodyStyle><p:otherStyle/>"#.into(),
        slides: vec![
            slide(body, &list(36, -36), &h),
            slide(body, &list(0, 0), &h),
            slide(body, "", &two(r#"sz="6000""#, red)),
            slide(body, "", &two(r#"sz="6000" b="1""#, "")),
            slide(body, "", &(run("H", r#"sz="2000""#, "") + &new(20) + &new(60) + &run("H", r#"sz="2000""#, ""))),
            deep.into(),
            slide(body, "", &said("en-US")),
            slide(body, "", &said("ar-EG")),
            slide(&body.replace("/>", r#"><a:normAutofit fontScale="92500"/></a:bodyPr>"#), "", &run("HHHHHHHHHHHHHHHHHHHH", r#"sz="3200""#, "")),
        ],
        ..Made::default()
    };
    let f = m.file("rules.pptx");
    let d = Deck::open(&f.0).unwrap();
    let p: Vec<RgbaImage> = (0..9).map(|i| d.draw(i, 1920).unwrap()).collect();
    let right_of = |i: usize, x: u32| ink(&image::imageops::crop_imm(&p[i], x * 2, 0, 1920 - x * 2, 1080).to_image(), [255; 3]).map(|b| b.0 * p[i].width() as f32 / 1920.0 * (1920 - x * 2) as f32 / 1920.0 + x as f32).unwrap();
    // a list's words begin after the room for the mark, or after the mark when it has no room (it is 8.4 wide, a capital's
    // own edge is 1.9)
    assert!((right_of(0, 12) - 37.9).abs() < 1.0 && (right_of(1, 9) - 10.3).abs() < 1.0, "{} {}", right_of(0, 12), right_of(1, 9));
    // letters join over a change of colour, not over one of weight
    let pieces = |i: usize| {
        let full: Vec<bool> = (0..p[i].width()).map(|x| (0..p[i].height()).any(|y| p[i].get_pixel(x, y).0[1] < 200)).collect();
        full.windows(2).filter(|w| w[1] && !w[0]).count()
    };
    assert_eq!(pieces(2), 1);
    assert!(pieces(3) > 1);
    // an empty line is as high as the new line that ends it: 1.2 times 60 points
    let rows: Vec<bool> = (0..p[4].height()).map(|y| (0..60).any(|x| p[4].get_pixel(x, y).0[0] < 128)).collect();
    let feet: Vec<usize> = (1..rows.len()).filter(|&y| rows[y - 1] && !rows[y]).collect();
    assert_eq!(feet.len(), 2);
    assert!((feet[1] - feet[0]).abs_diff(2 * (72 + 24)) <= 2, "{feet:?}");
    // a size the master's list leaves out is 18 points, whatever the presentation's own says (36)
    let b = ink(&p[5], [255; 3]).unwrap();
    assert!((b.3 - b.1 - 12.9).abs() < 1.0, "{b:?}");
    // an English space between two Arabic words in a paragraph from the left: the first word stands at the left
    let first = |i: usize| {
        let mid = |red: bool| {
            let x: Vec<u32> = p[i].enumerate_pixels().filter(|(_, _, c)| c.0[1] < 90 && (c.0[0] > 160) == red).map(|c| c.0).collect();
            x.iter().map(|x| *x as u64).sum::<u64>() / x.len() as u64
        };
        mid(true) < mid(false)
    };
    assert_eq!((first(6), first(7)), (true, false));
    // shrunk letters have whole sizes: 32 by 0.925 is 30, and twenty capitals of 21.6 with their edges
    let b = ink(&p[8], [255; 3]).unwrap();
    assert!((b.2 - b.0 - 427.7).abs() < 1.2, "{b:?}");
}

/// Lines stretched to both edges ("justify low"): longer letters, where PowerPoint makes them longer.
#[test]
fn arabic_lines_stretched_by_their_letters() {
    let run = |t: &str| format!(r#"<a:r><a:rPr lang="ar-EG" sz="4000"><a:latin typeface="Arial"/><a:cs typeface="Arial"/></a:rPr><a:t>{t}</a:t></a:r>"#);
    // (a line that ends with a new line is stretched, the paragraph's last one is not)
    let slide = |wide: f32, how: &str, t: &str| words(0.0, 0.0, wide, 200.0, r#"<a:bodyPr lIns="0" tIns="0" rIns="0" bIns="0"/>"#, &format!(r#"<a:p><a:pPr algn="{how}" rtl="1"/>{}<a:br><a:rPr sz="4000"/></a:br>{}</a:p>"#, run(t), run("عم")));
    let m = Made {
        slides: vec![
            slide(500.0, "justLow", "عم"),
            slide(500.0, "justLow", "عم عم"),
            slide(500.0, "just", "عم عم"),
            slide(500.0, "justLow", "عاعو"),
            slide(500.0, "justLow", "عوعا"),
            slide(500.0, "justLow", "ساعا"),
            slide(88.0, "justLow", "عم عم"),
        ],
        ..Made::default()
    };
    let f = m.file("kashida.pptx");
    let d = Deck::open(&f.0).unwrap();
    // each connected piece of the first line: where it begins and ends (points)
    let pieces = |i: usize| {
        let p = d.draw(i, 1920).unwrap();
        let full: Vec<bool> = (0..1100).map(|x| (0..100).any(|y| p.get_pixel(x, y).0[0] < 128)).collect();
        let edges: Vec<f32> = full.windows(2).enumerate().filter(|(_, w)| w[0] != w[1]).map(|(x, _)| (x + 1) as f32 / 2.0).collect();
        let edges = if full[0] { [vec![0.0], edges].concat() } else { edges };
        edges.chunks(2).map(|e| (e[0], e[1])).collect::<Vec<_>>()
    };
    let near = |a: f32, b: f32| (a - b).abs() < 3.0;
    // one word: joined all the way from edge to edge, with nothing empty in it
    let one = pieces(0);
    assert!(one.len() == 1 && near(one[0].0, 0.0) && near(one[0].1, 500.0), "{one:?}");
    // two words share it, and the space between them stays as it is; without "low" only the space grows
    let (two, plain) = (pieces(1), pieces(2));
    assert!(two.len() == 2 && near(two[0].1 - two[0].0, two[1].1 - two[1].0) && two[1].0 - two[0].1 < 16.0, "{two:?}");
    assert!(plain.len() == 2 && plain[1].0 - plain[0].1 > 300.0 && near(plain[1].1, 500.0), "{plain:?}");
    // in a word one place: before an alef rather than before a waw, whichever comes first; after a seen before all others
    let wide = |i: usize| pieces(i).iter().map(|p| p.1 - p.0 > 300.0).collect::<Vec<_>>();
    assert_eq!((wide(3), wide(4), wide(5)), (vec![false, true], vec![true, false], vec![false, true]));
    // hardly any room (7 points): only the last word is made longer, by the least the font has: an eighth of its size
    let (few, own) = (pieces(6), pieces(2));
    assert!(near(few[0].1 - few[0].0, own[0].1 - own[0].0 + 5.0) && (few[1].1 - few[1].0 - (own[1].1 - own[1].0)).abs() < 1.0, "{few:?} {own:?}");
}

#[test]
fn files_that_cannot_be_opened_say_why() {
    let said = |b: &[u8], n: &str| Deck::open(&file(n, b).0).err().unwrap();
    assert_eq!(Deck::open(std::path::Path::new("no such file.pptx")).err().unwrap(), "This file is no longer there.");
    let whole = Made { slides: vec![String::new()], ..Made::default() }.bytes();
    assert_eq!(said(&whole[..whole.len() / 2], "half.pptx"), "This presentation is damaged: its file ends too soon.");
    assert_eq!(said(b"", "empty.pptx"), "This file is not a presentation that can be read.");
    assert_eq!(said(b"PK only two letters", "short.pptx"), "This presentation is damaged: its file ends too soon.");
    assert_eq!(said(&zip(&[("word/document.xml", b"<x/>")]), "word.pptx"), "This file is not a presentation that can be read.");
    // damaged in the middle: whatever is left of it, never a crash
    for i in (60..whole.len()).step_by(whole.len() / 37) {
        let mut b = whole.clone();
        for v in &mut b[i..(i + 24).min(whole.len())] {
            *v ^= 0x5A;
        }
        let f = file(&format!("broken{i}.pptx"), &b);
        if let Ok(d) = Deck::open(&f.0) {
            for n in 0..d.slides().len() {
                let _ = d.draw(n, 120);
            }
        }
    }
}

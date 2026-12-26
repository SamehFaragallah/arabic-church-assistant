//! PowerPoint 97's files: made up record by record, opened and drawn; and what is behind a password.
mod common;
use aca_decks::Deck;
use common::*;

fn at(p: &image::RgbaImage, x: f32, y: f32) -> [u8; 3] {
    let k = p.width() as f32 / 720.0;
    let c = p.get_pixel((x * k) as u32, (y * k) as u32).0;
    [c[0], c[1], c[2]]
}
/// The box round every point of about this colour (points).
fn of(p: &image::RgbaImage, c: [u8; 3]) -> Option<(f32, f32, f32, f32)> {
    let k = p.width() as f32 / 720.0;
    let mut b: Option<(u32, u32, u32, u32)> = None;
    for (x, y, q) in p.enumerate_pixels() {
        if (0..3).all(|i| q.0[i].abs_diff(c[i]) < 40) {
            let (l, t, r, d) = b.unwrap_or((x, y, x, y));
            b = Some((l.min(x), t.min(y), r.max(x), d.max(y)));
        }
    }
    b.map(|(l, t, r, d)| (l as f32 / k, t as f32 / k, (r + 1) as f32 / k, (d + 1) as f32 / k))
}
const NONE: &[(u16, u32)] = &[(0x1BF, 0x0010_0000), (0x1FF, 0x0008_0000)];

fn made() -> Old {
    // a title in the list, a text box of its own with Arabic at the right, on a blue slide; a slide as the master is
    let title = "HHH";
    let box_words = "نعم\rلا";
    // (paragraph: at the right (2), from the right (1); letters: bold, 40 points, green)
    let style = old_style(box_words, (0x0020_0800, &[2, 1]), (0x0006_0001, &[1, 40, 0xB000, 0xFE00]));
    let place = rec(0xF011, 0, true, &rec(0x0BC3, 0, false, &[0, 0, 0, 0, 13, 0, 0, 0]));
    let from_list = rec(0xF00D, 0, true, &rec(0x0F9E, 0, false, &u32s(&[0])));
    let shapes = [
        old_shape(1, [60, 20, 660, 120], &[(0x87, 1), NONE[0], NONE[1]], &[place, from_list].concat()),
        old_shape(202, [100, 200, 620, 400], NONE, &rec(0xF00D, 0, true, &old_words(4, box_words, &style))),
        old_shape(3, [40, 440, 140, 520], &[(0x181, 0x0000_00FF), (0x1BF, 0x0010_0010), (0x1FF, 0x0008_0000)], &[]),
    ]
    .concat();
    let blue = props(&[(0x181, 0x00FF_0000), (0x1BF, 0x0010_0010)]);
    Old {
        slides: vec![(shapes, blue, old_words(0, title, &[])), (Vec::new(), Vec::new(), Vec::new())],
        master: old_shape(1, [0, 500, 720, 540], &[(0x181, 0x0800_0006), (0x1BF, 0x0010_0010), (0x1FF, 0x0008_0000)], &[]),
        key: 0xE391_C05F,
    }
}

#[test]
fn an_old_presentation() {
    let f = file("old.ppt", &made().bytes());
    let d = Deck::open(&f.0).unwrap();
    assert_eq!((d.size(), d.slides().len()), ((720.0, 540.0), 2));
    assert_eq!(d.slides()[0].title, "HHH");
    assert_eq!(d.slides()[0].text, "HHH\nنعم\nلا");
    let p = d.draw(0, 720).unwrap();
    assert_eq!(p.dimensions(), (720, 540));
    assert_eq!(at(&p, 5.0, 5.0), [0, 0, 255], "its own colour behind it");
    assert_eq!(at(&p, 300.0, 520.0), [0, 0x99, 0x99], "the master's band, in the slide's seventh colour");
    assert_eq!(at(&p, 90.0, 480.0), [255, 0, 0], "a red ellipse");
    assert_eq!(at(&p, 44.0, 444.0), [0, 0, 255], "... and not a box");
    // the title: the master's way of writing them, in the middle of its box, the fourth colour
    let t = of(&image::imageops::crop_imm(&p, 0, 0, 720, 180).to_image(), [0, 0, 128]).unwrap();
    assert!(((t.0 + t.2) / 2.0 - 360.0).abs() < 3.0 && ((t.1 + t.3) / 2.0 - 70.0).abs() < 5.0, "{t:?}");
    assert!((t.3 - t.1 - 31.5).abs() < 2.0, "44 points: {t:?}");
    // the box's own words: green, at its right edge, two lines from its top
    let w = of(&p, [0, 0xB0, 0]).unwrap();
    assert!(w.2 > 600.0 && w.2 < 616.0 && w.0 > 500.0 && w.1 > 200.0 && w.3 < 300.0, "{w:?}");
    let q = d.draw(1, 720).unwrap();
    assert_eq!((at(&q, 5.0, 5.0), at(&q, 300.0, 520.0)), ([255; 3], [0, 0x99, 0x99]), "all from the master");
}

#[test]
fn a_password_and_broken_files() {
    let said = |b: &[u8], n: &str| Deck::open(&file(n, b).0).err();
    let locked = Some("This presentation is protected with a password.".to_string());
    assert_eq!(said(&Old { key: 0xF3D1_C4DF, ..made() }.bytes(), "locked.ppt"), locked);
    // a new presentation behind a password is kept in the old kind of file
    assert_eq!(said(&ole(&[("EncryptionInfo", &[4, 0, 4, 0]), ("EncryptedPackage", &[0; 64])]), "locked.pptx"), locked);
    assert_eq!(said(&ole(&[("WordDocument", &[0; 64])]), "letter.ppt"), Some("This presentation is damaged and cannot be read.".to_string()));
    // cut short or damaged anywhere: never a crash, and what is left is shown when there is something
    let whole = made().bytes();
    for i in (100..whole.len()).step_by(whole.len() / 61) {
        let _ = said(&whole[..i], &format!("cut{i}.ppt"));
        let mut b = whole.clone();
        for v in &mut b[i..(i + 20).min(whole.len())] {
            *v ^= 0xA5;
        }
        let f = file(&format!("bad{i}.ppt"), &b);
        if let Ok(d) = Deck::open(&f.0) {
            (0..d.slides().len().min(20)).for_each(|n| drop(d.draw(n, 90)));
        }
    }
}

//! Keynote files, made up here: the pieces, the messages and the packing as Keynote writes them.
mod common;
use std::io::Cursor;

use aca_decks::Deck;
use common::{file, zip};

fn varint(mut v: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while v > 127 {
        out.push(v as u8 | 128);
        v >>= 7;
    }
    out.push(v as u8);
    out
}
/// A field that is a number, one that is a size, one that is a message or words.
fn num(n: u64, v: u64) -> Vec<u8> {
    [varint(n << 3), varint(v)].concat()
}
fn real(n: u64, v: f32) -> Vec<u8> {
    [varint(n << 3 | 5), v.to_le_bytes().to_vec()].concat()
}
fn msg(n: u64, b: &[u8]) -> Vec<u8> {
    [varint(n << 3 | 2), varint(b.len() as u64), b.to_vec()].concat()
}
/// A field that points at another message, or at a picture.
fn to(n: u64, id: u64) -> Vec<u8> {
    msg(n, &num(1, id))
}
/// A message with its number and its kind.
fn thing(id: u64, kind: u64, body: &[Vec<u8>]) -> Vec<u8> {
    let b = body.concat();
    let head = [num(1, id), msg(2, &[num(1, kind), msg(2, &[1, 0, 5]), num(3, b.len() as u64)].concat())].concat();
    [varint(head.len() as u64), head, b].concat()
}
/// Packed as snappy does it: what was there before is not written again.
fn pack(b: &[u8]) -> Vec<u8> {
    let mut out = varint(b.len() as u64);
    let (mut i, mut from) = (0, 0);
    let plain = |out: &mut Vec<u8>, b: &[u8]| {
        for b in b.chunks(300) {
            match b.len() {
                n @ 1..=60 => out.push((n as u8 - 1) << 2),
                n @ 61..=256 => out.extend([60 << 2, (n - 1) as u8]),
                n => out.extend([61 << 2, (n - 1) as u8, ((n - 1) >> 8) as u8]),
            }
            out.extend(b);
        }
    };
    while i < b.len() {
        let same = |at: usize| (0..64.min(b.len() - i)).take_while(|k| b[at + k] == b[i + k]).count();
        let best = (i.saturating_sub(3000)..i).map(|at| (same(at), at)).max().filter(|m| m.0 >= 4);
        let Some((n, at)) = best else {
            i += 1;
            continue;
        };
        plain(&mut out, &b[from..i]);
        let back = i - at;
        if n < 12 && back < 2048 {
            out.extend([1 | (n as u8 - 4) << 2 | ((back >> 8) as u8) << 5, back as u8]);
        } else if n % 2 == 0 {
            out.extend([2 | (n as u8 - 1) << 2, back as u8, (back >> 8) as u8]);
        } else {
            out.extend([3 | (n as u8 - 1) << 2, back as u8, (back >> 8) as u8, 0, 0]);
        }
        i += n;
        from = i;
    }
    plain(&mut out, &b[from..]);
    out
}
fn piece(things: &[Vec<u8>]) -> Vec<u8> {
    // (more than one block, cut wherever it falls)
    things.concat().chunks(700).flat_map(|b| {
        let p = pack(b);
        [vec![0], (p.len() as u32).to_le_bytes()[..3].to_vec(), p].concat()
    }).collect()
}
fn jpeg(w: u32, h: u32, c: [u8; 3]) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(w, h, image::Rgb(c)).write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
    out.into_inner()
}
fn near(p: &image::RgbaImage, x: u32, y: u32, c: [u8; 3]) -> bool {
    p.get_pixel(x, y).0.iter().zip(c).all(|(a, b)| a.abs_diff(b) < 8)
}

/// Four slides: one with a title and a list, one that is skipped, one without its picture, one with words in a group.
fn slides() -> Vec<(String, Vec<u8>)> {
    let words = |id: u64, t: &str| thing(id, 2001, &[num(1, 0), msg(3, t.as_bytes())]);
    let place = |id: u64, words: u64, kind: u64| thing(id, 7, &[msg(1, &[msg(1, &[]), to(4, words)].concat()), num(2, kind)]);
    let shape = |id: u64, words: u64| thing(id, 2011, &[msg(1, &[]), to(2, words)]);
    let s = |id: u64, more: &[Vec<u8>]| thing(id, 5, &[vec![to(1, 9999)], more.to_vec()].concat());
    let long = "and the same words again, and the same words again, ".repeat(40);
    vec![
        ("Index/Slide-21.iwa".into(), piece(&[s(21, &[to(5, 31), to(6, 32), to(7, 31), to(7, 32)]), place(31, 41, 2), words(41, "A title"), place(32, 42, 3), words(42, "first\nsecond\u{2028}third\n")])),
        ("Index/Slide-22.iwa".into(), piece(&[s(22, &[to(7, 33)]), shape(33, 43), words(43, &format!("skipped {long}"))])),
        ("Index/Slide-23.iwa".into(), piece(&[s(23, &[to(7, 34)]), shape(34, 44), words(44, "نشيد جديد\nHHH")])),
        ("Index/Slide-24.iwa".into(), piece(&[s(24, &[to(7, 35)]), thing(35, 3008, &[msg(1, &[]), to(2, 36), to(2, 35)]), shape(36, 45), words(45, "in a group")])),
    ]
}
fn node(id: u64, slide: u64, skipped: bool, pictures: &[(f32, u64)]) -> Vec<u8> {
    let mut f = vec![to(2, slide), num(4, skipped as u64), num(5, 0), num(6, 0), num(7, 0)];
    f.extend(pictures.iter().map(|p| msg(10, &[real(1, p.0), real(2, p.0 * 0.5625)].concat())));
    f.extend(pictures.iter().map(|p| to(16, p.1)));
    thing(id, 4, &f)
}
/// The show's list of slides: 13 is third in the file and second on the screen.
fn document(tree: Vec<u8>, nodes: Vec<Vec<u8>>) -> Vec<u8> {
    let show = thing(2, 2, &[to(2, 9998), msg(3, &tree), msg(4, &[real(1, 1920.0), real(2, 1080.0)].concat()), to(5, 9997)]);
    piece(&[vec![thing(1, 1, &[to(2, 2)]), show], nodes].concat())
}
fn made(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    zip(&parts.iter().map(|p| (p.0.as_str(), p.1.as_slice())).collect::<Vec<_>>())
}

#[test]
fn a_keynote_file() {
    let data = |id: u64, name: &str| msg(4, &[num(1, id), msg(2, b"digest"), msg(3, b"st.jpg"), msg(4, name.as_bytes())].concat());
    let nodes = vec![node(11, 21, false, &[(480.0, 101)]), node(12, 22, true, &[(120.0, 102), (640.0, 103)]), node(13, 23, false, &[]), node(14, 24, false, &[(480.0, 104)])];
    let mut parts = slides();
    parts.push(("Index/Document.iwa".into(), document([to(2, 11), to(2, 13), to(2, 12), to(2, 14)].concat(), nodes)));
    parts.push(("Index/Metadata.iwa".into(), piece(&[thing(3, 11006, &[num(1, 9999), data(101, "st-a-101.jpg"), data(102, "st-b-102.jpg"), data(103, "st-c-103.jpg")])])));
    parts.push(("Index/Tables/DataList.iwa".into(), b"nothing that is read".to_vec()));
    parts.push(("Data/st-a-101.jpg".into(), jpeg(480, 270, [200, 0, 0])));
    parts.push(("Data/st-b-102.jpg".into(), jpeg(120, 68, [0, 0, 0])));
    parts.push(("Data/st-c-103.jpg".into(), jpeg(640, 360, [0, 160, 0])));
    // (not in the file's list: found by the number in its name)
    parts.push(("Data/st-d-104.jpg".into(), jpeg(480, 270, [0, 0, 200])));
    let f = file("song.key", &made(&parts));
    let d = Deck::open(&f.0).unwrap();
    assert_eq!(d.size(), (1920.0, 1080.0));
    let s = d.slides();
    assert_eq!(s.iter().map(|s| (s.title.as_str(), s.hidden)).collect::<Vec<_>>(), [("A title", false), ("", false), ("", true), ("", false)]);
    assert_eq!(s[0].text, "A title\nfirst\nsecond\nthird");
    assert_eq!(s[1].text, "نشيد جديد\nHHH");
    assert!(s[2].text.starts_with("skipped and the same words") && s[2].text.len() > 2000);
    assert_eq!(s[3].text, "in a group");
    // each slide's own picture, the larger of two
    for (i, c) in [(0, [200, 0, 0]), (2, [0, 160, 0]), (3, [0, 0, 200])] {
        let p = d.draw(i, 960).unwrap();
        assert_eq!(p.dimensions(), (960, 540));
        assert!(near(&p, 5, 5, c) && near(&p, 950, 530, c), "{i}: {:?}", p.get_pixel(5, 5));
    }
    // the one without: its words, white on black
    let p = d.draw(1, 960).unwrap();
    assert!(near(&p, 5, 5, [0; 3]));
    assert!(p.pixels().filter(|c| c.0[0] > 250).count() > 1500);
    assert!(d.draw(4, 960).is_none());

    // the whole file's picture is the first slide's, and larger here
    parts.push(("preview.jpg".into(), jpeg(1024, 576, [90, 90, 90])));
    let f = file("song2.key", &made(&parts));
    let d = Deck::open(&f.0).unwrap();
    assert!(near(&d.draw(0, 960).unwrap(), 480, 270, [90; 3]) && near(&d.draw(3, 960).unwrap(), 480, 270, [0, 0, 200]));
    // (not when it is of another shape)
    parts.pop();
    parts.push(("preview.jpg".into(), jpeg(1024, 1024, [90, 90, 90])));
    let f = file("song3.key", &made(&parts));
    assert!(near(&Deck::open(&f.0).unwrap().draw(0, 960).unwrap(), 480, 270, [200, 0, 0]));
}

#[test]
fn the_first_kind_of_keynote_file() {
    // slides below a first one, the pieces in a zip of their own
    let nodes = vec![thing(10, 4, &[to(1, 11), to(1, 13), num(4, 0)]), node(11, 21, false, &[(480.0, 101)]), node(12, 22, false, &[(480.0, 102)]), [node(13, 23, false, &[(480.0, 102)])].concat()];
    let mut inner = slides();
    inner.push(("Index/Document.iwa".into(), document(to(1, 10), nodes)));
    let parts = vec![("Index.zip".to_string(), made(&inner)), ("Data/st-101.jpg".into(), jpeg(480, 270, [200, 0, 0])), ("Data/st-102.jpg".into(), jpeg(480, 270, [0, 160, 0]))];
    let f = file("first.key", &made(&parts));
    let d = Deck::open(&f.0).unwrap();
    assert_eq!(d.slides().iter().map(|s| s.text.lines().next().unwrap()).collect::<Vec<_>>(), ["A title", "نشيد جديد"]);
    assert!(near(&d.draw(1, 480).unwrap(), 9, 9, [0, 160, 0]));
}

#[test]
fn keynote_files_that_cannot_be_shown_say_why() {
    let said = |name: &str, parts: &[(String, Vec<u8>)]| Deck::open(&file(name, &made(parts)).0).err().unwrap();
    let mut parts = slides();
    parts.push(("Index/Document.iwa".into(), document([to(2, 11), to(2, 12)].concat(), vec![node(11, 21, false, &[(480.0, 101)]), node(12, 22, false, &[])])));
    assert_eq!(said("bare.key", &parts), "This Keynote file has no pictures of its slides in it. In Keynote, export it as PowerPoint (File, Export To).");
    let locked = [parts.clone(), vec![(".iwpv2".to_string(), vec![2, 0, 1, 0])]].concat();
    assert_eq!(said("locked.key", &locked), "This presentation is protected with a password.");
    assert_eq!(said("old.key", &[("index.apxl".to_string(), b"<key:presentation/>".to_vec())]), "This Keynote file is from an old Keynote. In Keynote, export it as PowerPoint (File, Export To).");
    // (a file of Pages: no slides)
    assert_eq!(said("letter.key", &[("Index/Document.iwa".to_string(), piece(&[thing(1, 10000, &[num(1, 1)])]))]), "This presentation is damaged and cannot be read.");
    // damaged anywhere: whatever is left of it, never a crash
    parts.push(("Data/st-a-101.jpg".into(), jpeg(480, 270, [200, 0, 0])));
    let whole = made(&parts);
    assert!(Deck::open(&file("whole.key", &whole).0).is_ok());
    for i in (0..whole.len()).step_by(whole.len() / 211) {
        let mut b = whole.clone();
        for (k, v) in b[i..(i + 9).min(whole.len())].iter_mut().enumerate() {
            *v = v.wrapping_mul(7).wrapping_add(k as u8 + 1);
        }
        if let Ok(d) = Deck::open(&file("hurt.key", &b).0) {
            (0..d.slides().len()).for_each(|i| drop(d.draw(i, 64)));
        }
        drop(Deck::open(&file("cut.key", &whole[..i]).0));
    }
    // the pieces themselves damaged, with the zip around them whole
    let doc = parts.iter().position(|p| p.0 == "Index/Document.iwa").unwrap();
    for i in 0..parts[doc].1.len() {
        for v in [0, 1, 0x7F, 0xFF] {
            let mut p = parts.clone();
            p[doc].1[i] = v;
            if let Ok(d) = Deck::open(&file("hurt2.key", &made(&p)).0) {
                assert!(d.slides().len() < 100);
            }
        }
    }
}

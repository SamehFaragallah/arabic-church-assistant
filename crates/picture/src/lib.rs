//! A picture file as a person sees it. A phone keeps a photograph as its sensor took it and notes beside it how the phone
//! was held (EXIF): read without that note, a photograph taken upright lies on its side (24 Dec 2026: every one from a
//! phone did, on the projector too). Then the quarter turns given to it in the Images tab (`turn`: 0 to 3, clockwise).
use image::imageops::{self, FilterType};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::io::{BufRead, BufReader, Cursor, Seek};
use std::path::Path;

/// The file's own pixels, and how they are to be put upright.
struct Taken {
    px: DynamicImage,
    /// quarter turns clockwise, then mirrored left to right
    held: (u8, bool),
}

fn read(r: impl BufRead + Seek) -> Option<Taken> {
    // (by what is in the file, not by its name)
    let mut d = ImageReader::new(r).with_guessed_format().ok()?.into_decoder().ok()?;
    // (memory for the size it says is asked for at once: a broken file can say any. A phone's largest photograph, 200 million
    // points, is 600 MB)
    if d.total_bytes() > 1 << 30 {
        return None;
    }
    let held = match d.orientation().unwrap_or(Orientation::NoTransforms) {
        Orientation::NoTransforms => (0, false),
        Orientation::Rotate90 => (1, false),
        Orientation::Rotate180 => (2, false),
        Orientation::Rotate270 => (3, false),
        Orientation::FlipHorizontal => (0, true),
        Orientation::FlipVertical => (2, true),
        Orientation::Rotate90FlipH => (1, true),
        Orientation::Rotate270FlipH => (3, true),
    };
    Some(Taken { px: DynamicImage::from_decoder(d).ok()?, held })
}

impl Taken {
    /// Upright and turned, at most `side` pixels wide and high (none: as large as it is).
    fn upright(self, turn: u8, side: Option<(u32, u32)>) -> RgbaImage {
        let ((held, mirrored), px) = (self.held, self.px);
        // (made smaller first: there is less to turn then)
        let px = match side.map(|(w, h)| if (held + turn) % 2 == 1 { (h, w) } else { (w, h) }) {
            Some((w, h)) if px.width() > w || px.height() > h => px.resize(w, h, FilterType::Triangle),
            _ => px,
        };
        let px = px.into_rgba8();
        if !mirrored {
            return turned(px, held + turn);
        }
        let mut px = turned(px, held);
        imageops::flip_horizontal_in_place(&mut px);
        turned(px, turn)
    }
}

/// A picture file, upright and turned; `side`: at most that many pixels wide and high.
pub fn open(file: &Path, turn: u8, side: Option<(u32, u32)>) -> Option<RgbaImage> {
    let f = BufReader::new(std::fs::File::open(file).ok()?);
    calmly(|| Some(read(f)?.upright(turn, side)))
}
/// The same from the file's bytes.
pub fn from_bytes(b: &[u8], turn: u8, side: Option<(u32, u32)>) -> Option<RgbaImage> {
    calmly(|| Some(read(Cursor::new(b))?.upright(turn, side)))
}
/// Whether these are a picture's bytes, whatever its name says (an iPhone's HEIC can be called .jpg): its start is read, no more.
pub fn is_picture(b: &[u8]) -> bool {
    calmly(|| ImageReader::new(Cursor::new(b)).with_guessed_format().ok()?.into_dimensions().ok()).is_some()
}
/// A photograph's file without what the phone wrote in it (where it was taken, when, with which phone), to give to others:
/// how it was held stays, and its colours. Any other kind of file comes back as it is.
pub fn without_notes(b: &[u8]) -> Vec<u8> {
    if !b.starts_with(&[0xFF, 0xD8]) {
        return b.to_vec();
    }
    let held = calmly(|| ImageReader::new(Cursor::new(b)).with_guessed_format().ok()?.into_decoder().ok()?.orientation().ok());
    let mut out = Vec::with_capacity(b.len());
    out.extend([0xFF, 0xD8]);
    if let Some(h) = held.map(Orientation::to_exif).filter(|&h| h > 1) {
        // (the shortest note there is, with that one thing in it)
        out.extend(b"\xFF\xE1\x00\x22Exif\0\0MM\x00\x2A\x00\x00\x00\x08\x00\x01\x01\x12\x00\x03\x00\x00\x00\x01\x00");
        out.extend([h, 0, 0, 0, 0, 0, 0]);
    }
    let mut i = 2;
    while i + 4 <= b.len() && b[i] == 0xFF && b[i + 1] != 0xDA {
        let end = i + 2 + u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        let Some(part) = b.get(i..end) else { break };
        // (Exif and XMP, Photoshop's, a remark; and the list of the other pictures in the file, which are left out too)
        if !matches!(part[1], 0xE1 | 0xED | 0xFE) && !part[4..].starts_with(b"MPF\0") {
            out.extend(part);
        }
        i = end;
    }
    let rest = &b[i.min(b.len())..];
    let end = rest.windows(2).position(|w| w == [0xFF, 0xD9]).map_or(rest.len(), |e| e + 2);
    out.extend(&rest[..end]);
    out
}
/// (a file no reader was ready for is one that cannot be opened: whoever waits for the picture is told so)
fn calmly<R>(f: impl FnOnce() -> Option<R>) -> Option<R> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok().flatten()
}

/// Turned by quarter turns, clockwise.
pub fn turned(px: RgbaImage, turn: u8) -> RgbaImage {
    let (w, h) = (px.width() as usize, px.height() as usize);
    let n = turn % 4;
    if n == 0 {
        return px;
    }
    let (nw, nh) = if n == 2 { (w, h) } else { (h, w) };
    let (from, mut out) = (px.as_raw(), vec![0u8; w * h * 4]);
    // (a square of 64 at a time: across the rows of a large picture memory is many times slower)
    const S: usize = 64;
    for top in (0..h).step_by(S) {
        for left in (0..w).step_by(S) {
            for y in top..(top + S).min(h) {
                for x in left..(left + S).min(w) {
                    let (nx, ny) = match n {
                        1 => (h - 1 - y, x),
                        2 => (w - 1 - x, h - 1 - y),
                        _ => (y, w - 1 - x),
                    };
                    let (i, j) = ((y * w + x) * 4, (ny * nw + nx) * 4);
                    out[j..j + 4].copy_from_slice(&from[i..i + 4]);
                }
            }
        }
    }
    RgbaImage::from_raw(nw as u32, nh as u32, out).unwrap_or(px)
}

/// Where a part of the turned picture lies in the picture before the turn: (x, y, width, height), the picture `w` x `h`
/// before it.
pub fn before_turn(part: (u32, u32, u32, u32), turn: u8, w: u32, h: u32) -> (u32, u32, u32, u32) {
    let (x, y, pw, ph) = part;
    match turn % 4 {
        0 => (x, y, pw, ph),
        1 => (y, h.saturating_sub(x + pw), ph, pw),
        2 => (w.saturating_sub(x + pw), h.saturating_sub(y + ph), pw, ph),
        _ => (w.saturating_sub(y + ph), x, ph, pw),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba};

    /// red, green / blue, white, a square of 16 each
    fn four() -> RgbImage {
        RgbImage::from_fn(32, 48, |x, y| match (x < 16, y < 24) {
            (true, true) => Rgb([250, 10, 10]),
            (false, true) => Rgb([10, 250, 10]),
            (true, false) => Rgb([10, 10, 250]),
            (false, false) => Rgb([250, 250, 250]),
        })
    }
    fn corners(p: &RgbaImage) -> String {
        let (w, h) = p.dimensions();
        [(3, 3), (w - 4, 3), (3, h - 4), (w - 4, h - 4)]
            .map(|(x, y)| match p.get_pixel(x, y).0 {
                [r, g, b, _] if r > 180 && g > 180 && b > 180 => 'w',
                [r, _, _, _] if r > 180 => 'r',
                [_, g, _, _] if g > 180 => 'g',
                _ => 'b',
            })
            .iter()
            .collect()
    }
    /// a JPEG with a phone's note of how it was held
    fn jpeg(orientation: u8) -> Vec<u8> {
        let mut b = Cursor::new(Vec::new());
        four().write_to(&mut b, image::ImageFormat::Jpeg).unwrap();
        let b = b.into_inner();
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
        exif.extend([0, orientation, 0, 0, 0, 0, 0, 0]);
        let mut out = b[..2].to_vec();
        out.extend([0xff, 0xe1]);
        out.extend((exif.len() as u16 + 2).to_be_bytes());
        out.extend(exif);
        out.extend(&b[2..]);
        out
    }

    #[test]
    fn a_phones_note_is_followed() {
        // (what a browser shows for each, clockwise from the top left as rows)
        for (o, seen, size) in [(1, "rgbw", (32, 48)), (2, "grwb", (32, 48)), (3, "wbgr", (32, 48)), (4, "bwrg", (32, 48)), (5, "rbgw", (48, 32)), (6, "brwg", (48, 32)),
            (7, "wgbr", (48, 32)), (8, "gwrb", (48, 32))]
        {
            let p = from_bytes(&jpeg(o), 0, None).unwrap();
            assert_eq!((corners(&p).as_str(), p.dimensions()), (seen, size), "orientation {o}");
        }
        // turned by hand after that, and made smaller
        let p = from_bytes(&jpeg(6), 1, None).unwrap();
        assert_eq!((corners(&p).as_str(), p.dimensions()), ("wbgr", (32, 48)));
        let p = from_bytes(&jpeg(6), 0, Some((24, 100))).unwrap();
        assert_eq!((corners(&p).as_str(), p.dimensions()), ("brwg", (24, 16)));
        let p = from_bytes(&jpeg(7), 3, Some((16, 16))).unwrap();
        assert_eq!(p.dimensions(), (11, 16));
    }

    /// A file that says it is a picture of any size: not opened (memory for it would be asked for at once).
    #[test]
    fn a_picture_that_says_it_is_enormous() {
        let mut b = Cursor::new(Vec::new());
        RgbImage::new(8, 8).write_to(&mut b, image::ImageFormat::Png).unwrap();
        let mut b = b.into_inner();
        assert!(from_bytes(&b, 0, None).is_some());
        // (its width and height, and the check sum over them)
        b[16..24].copy_from_slice(&[0, 16, 0, 0, 0, 16, 0, 0]);
        let sum = b[12..29].iter().fold(!0u32, |c, x| (0..8).fold(c ^ *x as u32, |c, _| if c & 1 == 1 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 }));
        b[29..33].copy_from_slice(&(!sum).to_be_bytes());
        assert_eq!(ImageReader::new(Cursor::new(&b)).with_guessed_format().unwrap().into_dimensions().unwrap(), (1 << 20, 1 << 20));
        assert!(from_bytes(&b, 0, None).is_none());
    }

    #[test]
    fn known_by_what_is_in_it() {
        let jpg = jpeg(6);
        assert!(is_picture(&jpg) && is_picture(&jpg[..700]), "also one cut short");
        let mut heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec();
        heic.resize(5000, 9);
        let junk: Vec<u8> = [0xff, 0xd8, 0xff, 0xe0].into_iter().chain((0..5000u32).map(|i| (i * 7919 >> 3) as u8)).collect();
        for b in [&heic, &junk, &b"x".to_vec(), &Vec::new()] {
            assert!(!is_picture(b) && from_bytes(b, 0, None).is_none());
        }
    }

    #[test]
    fn turns_and_back() {
        let p = image::DynamicImage::ImageRgb8(four()).into_rgba8();
        for (n, seen) in [(0, "rgbw"), (1, "brwg"), (2, "wbgr"), (3, "gwrb"), (4, "rgbw")] {
            assert_eq!(corners(&turned(p.clone(), n)), seen, "{n}");
        }
        // every pixel, also of one that is not made of whole squares
        let p = RgbaImage::from_fn(131, 70, |x, y| Rgba([x as u8, y as u8, (x * y) as u8, 255]));
        assert_eq!(turned(turned(p.clone(), 1), 3), p);
        assert_eq!(turned(turned(p.clone(), 2), 2), p);
        assert_eq!(turned(p.clone(), 1), imageops::rotate90(&p));
        assert_eq!(turned(p.clone(), 3), imageops::rotate270(&p));
        // a part of the turned one is the same part of the one before
        for n in 0..4 {
            let t = turned(p.clone(), n);
            let part = (13, 21, 40, 30);
            let (x, y, w, h) = before_turn(part, n, 131, 70);
            let same = turned(imageops::crop_imm(&p, x, y, w, h).to_image(), n);
            assert_eq!(same, imageops::crop_imm(&t, part.0, part.1, part.2, part.3).to_image(), "{n}");
        }
    }
}

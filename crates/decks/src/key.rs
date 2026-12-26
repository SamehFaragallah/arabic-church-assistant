//! Keynote's files (.key, since Keynote 6 of 2013). Only Keynote draws its slides as Keynote does, but it keeps a picture of
//! every slide in the file, for the list at its left: those are shown, as large as they are. With them the slides' words,
//! their order, and which ones are skipped.
//!
//! The file is a zip of pieces (Index/*.iwa), each packed in Google's snappy way and holding a row of numbered messages in
//! Google's protobuf way: a field has a number, no name. The numbers used here are written beside what they mean.
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

use crate::scene::*;
use crate::zip::{Source, Zip};
use crate::Slide;

pub enum Not {
    Locked,
    /// Keynote '09 and before: another kind of file
    Old,
    /// no slide has its picture in it
    Bare,
    Broken,
}

pub struct Key {
    pub zip: Zip,
    pub size: (f32, f32),
    /// each slide's picture: which of the zip's parts
    pictures: Vec<Option<usize>>,
}

/// The kinds of message that are looked at.
const SHOW: u64 = 2;
const NODE: u64 = 4;
const SLIDE: u64 = 5;
const PLACEHOLDER: u64 = 7;
const WORDS: u64 = 2001;
const SHAPE: u64 = 2011;
const GROUP: u64 = 3008;
const PACKAGE: u64 = 11006;

impl Key {
    /// It is a file of Keynote's, old or new (or of Pages or Numbers, which are built alike).
    pub fn is(zip: &Zip) -> bool {
        ["Index/Document.iwa", "Index.zip", "index.apxl", "index.apxl.gz"].iter().any(|n| zip.find(n).is_some())
    }

    pub fn open(zip: Zip) -> Result<(Key, Vec<Slide>), Not> {
        if zip.find(".iwpv2").is_some() {
            return Err(Not::Locked);
        }
        // (the first ones had the pieces in a zip of their own; the pictures are beside it then)
        let own = zip.find("Index.zip").and_then(|i| zip.read(i)).and_then(|b| Zip::open(Source::Whole(Arc::new(b))));
        let all = Things::read(own.as_ref().unwrap_or(&zip));
        let Some(show) = all.kind(SHOW).find(|s| s.one(3).is_some()) else {
            return Err(if zip.find("index.apxl").or(zip.find("index.apxl.gz")).is_some() { Not::Old } else { Not::Broken });
        };
        let size = show.one(4).and_then(|s| Some((s.real(1)?, s.real(2)?))).filter(|s| s.0 >= 1.0 && s.1 >= 1.0 && s.0 < 1e5 && s.1 < 1e5).unwrap_or((1024.0, 768.0));
        let files = all.files(&zip);
        let (mut pictures, mut slides) = (Vec::new(), Vec::new());
        for n in all.order(show) {
            // (a picture may be there in more than one size)
            let sizes: Vec<f32> = n.every(10).map(|s| s.real(1).unwrap_or(0.0)).collect();
            let mut own: Vec<(f32, usize)> = n.every(16).enumerate().filter_map(|(i, d)| Some((sizes.get(i).copied().unwrap_or(0.0), *files.get(&d.number(1)?)?))).collect();
            own.sort_by(|a, b| b.0.total_cmp(&a.0));
            pictures.push(own.first().map(|p| p.1));
            let mut s = n.id(2).and_then(|i| all.get(i)).filter(|s| s.0 == SLIDE).map_or_else(Slide::default, |s| all.words(s.1));
            s.hidden = n.number(4) == Some(1);
            slides.push(s);
        }
        // the picture of the whole file is its first slide's, often a larger one
        if let (Some(p), Some(i)) = (pictures.first_mut(), zip.find("preview.jpg")) {
            let wide = |i: usize| zip.read(i).and_then(|b| image::ImageReader::new(Cursor::new(b)).with_guessed_format().ok()?.into_dimensions().ok());
            let right = |s: (u32, u32)| (s.0 as f32 / s.1.max(1) as f32 / (size.0 / size.1) - 1.0).abs() < 0.03;
            if let Some(new) = wide(i).filter(|s| right(*s)) {
                if p.and_then(wide).is_none_or(|old| old.0 < new.0) {
                    *p = Some(i);
                }
            }
        }
        if !pictures.iter().any(Option::is_some) {
            return Err(Not::Bare);
        }
        Ok((Key { zip, size, pictures }, slides))
    }

    /// A slide: its picture; or, when Keynote left that one out, its words in white on black.
    pub fn scene(&self, n: usize, words: &Slide) -> Option<Scene> {
        let (w, h) = self.size;
        if let Some(id) = *self.pictures.get(n)? {
            let p = Picture { id, crop: [0.0; 4], fit: Fit::Stretch([0.0; 4]), alpha: 1.0, change: Vec::new() };
            return Some(Scene { w, h, back: Paint::Pict(Arc::new(p)), items: Vec::new() });
        }
        let (wide, high) = (w * 0.9, h * 0.9);
        let written = |size: f32| {
            let s = Arc::new(Style { size, bold: true, fill: Paint::Color(Rgba::WHITE), ..Style::default() });
            let one = |x: &str| Para {
                runs: vec![Run { text: x.into(), style: s.clone() }],
                rtl: x.chars().any(|c| matches!(c as u32, 0x0590..=0x08FF)),
                align: Align::Center,
                start: 0.0,
                end: 0.0,
                indent: 0.0,
                line: Space::Part(1.0),
                before: Space::Points(0.0),
                after: Space::Points(0.0),
                bullet: None,
                tabs: Vec::new(),
                tab: 72.0,
                mark: s.clone(),
            };
            Text { paras: words.text.lines().map(one).collect(), area: [0.0, 0.0, wide, high], inset: [0.0; 4], anchor: Anchor::Middle, centered: false, wrap: true, quarter: 0, turn: 0.0, columns: 1, gap: 0.0, scale: 1.0, tighter: 0.0, warp: false }
        };
        // (as large as they fit)
        let text = [9.0, 11.0, 14.0, 18.0, 24.0, 34.0].iter().map(|k| written((h / k).round())).find(|t| crate::text::lay(t, wide, high).height <= high).unwrap_or_else(|| written(h / 48.0));
        let at = Place { x: (w - wide) / 2.0, y: (h - high) / 2.0, w: wide, h: high, ..Place::default() };
        let item = Item { at, shape: Vec::new(), fill: Paint::None, line: None, fx: Effects::default(), text: Some(text) };
        Some(Scene { w, h, back: Paint::Color(Rgba::BLACK), items: vec![item] })
    }
}

/// All the messages of the pieces, by their numbers.
struct Things {
    pieces: Vec<Vec<u8>>,
    /// which kind, in which piece, from where to where
    by: HashMap<u64, (u64, usize, usize, usize)>,
}
impl Things {
    fn read(zip: &Zip) -> Things {
        let mut all = Things { pieces: Vec::new(), by: HashMap::new() };
        for i in 0..zip.len() {
            let n = zip.name(i).to_ascii_lowercase();
            // (tables, layouts, styles and formulas are nothing to us)
            let wanted = n.strip_prefix("index/").unwrap_or(&n).strip_suffix(".iwa").is_some_and(|n| !["tables/", "masterslide", "templateslide", "documentstylesheet", "calculationengine", "viewstate"].iter().any(|x| n.starts_with(x)));
            if !wanted || zip.size(i) > 256 << 20 {
                continue;
            }
            // (one piece that is broken is one slide without words)
            if let Some(b) = zip.read(i).and_then(|b| unpack(&b)) {
                all.add(b);
            }
        }
        all
    }
    fn add(&mut self, b: Vec<u8>) {
        let piece = self.pieces.len();
        let mut at = 0;
        while at < b.len() {
            let mut rest = &b[at..];
            let Some(head) = varint(&mut rest).and_then(|n| rest.get(..n as usize)).map(Msg) else { break };
            at = b.len() - rest.len() + head.0.len();
            let mut first = true;
            for m in head.every(2) {
                let end = m.number(3).and_then(|n| at.checked_add(n as usize)).filter(|e| *e <= b.len());
                let (Some(id), Some(kind), Some(end)) = (head.number(1), m.number(1), end) else {
                    at = b.len();
                    break;
                };
                // (what follows the first is changes for an older Keynote)
                if first {
                    self.by.entry(id).or_insert((kind, piece, at, end));
                }
                (first, at) = (false, end);
            }
        }
        self.pieces.push(b);
    }
    fn get(&self, id: u64) -> Option<(u64, Msg<'_>)> {
        self.by.get(&id).map(|t| (t.0, Msg(&self.pieces[t.1][t.2..t.3])))
    }
    fn kind(&self, k: u64) -> impl Iterator<Item = Msg<'_>> {
        let mut l: Vec<u64> = self.by.iter().filter(|t| t.1 .0 == k).map(|t| *t.0).collect();
        l.sort_unstable();
        l.into_iter().filter_map(|i| self.get(i)).map(|t| t.1)
    }

    /// The slides one after another, as they stand in the show's list (3: 2), or in the older kind below one another (3: 1, 1).
    fn order(&self, show: Msg) -> Vec<Msg<'_>> {
        let Some(tree) = show.one(3) else { return Vec::new() };
        let mut todo: Vec<u64> = tree.ids(2).collect();
        if todo.is_empty() {
            todo.extend(tree.ids(1));
        }
        todo.reverse();
        let (mut out, mut seen) = (Vec::new(), HashSet::new());
        while let Some(id) = todo.pop() {
            let Some((NODE, n)) = self.get(id).filter(|_| seen.insert(id)) else { continue };
            if n.id(2).is_some() {
                out.push(n);
            }
            let below: Vec<u64> = n.ids(1).collect();
            todo.extend(below.into_iter().rev());
        }
        out
    }

    /// Which part of the zip each picture is, by its number in the file's list of them (4: 1 number, 3 its name before, 4 in
    /// here); one that is not in the list has its number at the end of its name.
    fn files(&self, zip: &Zip) -> HashMap<u64, usize> {
        let mut out = HashMap::new();
        for i in 0..zip.len() {
            let n = zip.name(i).to_ascii_lowercase();
            if let Some(id) = n.strip_prefix("data/").and_then(|n| n.rsplit_once('.')).and_then(|n| n.0.rsplit_once('-')).and_then(|n| n.1.parse().ok()) {
                out.insert(id, i);
            }
        }
        for d in self.kind(PACKAGE).flat_map(|p| p.every(4).collect::<Vec<_>>()) {
            let part = [4, 3].iter().filter_map(|&f| d.text(f)).find_map(|n| zip.find(&format!("Data/{n}")));
            if let (Some(id), Some(i)) = (d.number(1), part) {
                out.insert(id, i);
            }
        }
        out
    }

    /// A slide's words: its title (5), what stands in its other places (6, 30) and boxes (7).
    fn words(&self, slide: Msg) -> Slide {
        let mut seen = HashSet::new();
        let mut of = |ids: Vec<u64>| {
            let mut out = Vec::new();
            ids.into_iter().for_each(|i| self.said(i, &mut seen, &mut out, 0));
            out
        };
        let title = of(slide.ids(5).collect());
        let rest = of(slide.ids(6).chain(slide.ids(30)).chain(slide.ids(7)).collect());
        let text: Vec<&str> = title.iter().chain(&rest).map(String::as_str).collect();
        Slide { text: text.join("\n"), title: title.join(" "), hidden: false }
    }
    fn said(&self, id: u64, seen: &mut HashSet<u64>, out: &mut Vec<String>, deep: u8) {
        let Some((kind, m)) = self.get(id).filter(|_| deep < 12 && seen.insert(id)) else { return };
        let below: Vec<u64> = match kind {
            // (paragraphs end with a new line, a page's end or a section's; things among the words have a sign of their own)
            WORDS => {
                let t = m.every(3).filter_map(|t| std::str::from_utf8(t.0).ok()).collect::<String>().replace('\u{fffc}', "");
                out.extend(t.split(['\n', '\r', '\u{b}', '\u{c}', '\u{4}', '\u{5}', '\u{2028}', '\u{2029}']).map(str::trim).filter(|l| !l.is_empty()).map(String::from));
                return;
            }
            SHAPE => m.ids(2).chain(m.ids(4)).collect(),
            PLACEHOLDER => m.one(1).map(|s| s.ids(2).chain(s.ids(4)).collect()).unwrap_or_default(),
            GROUP => m.ids(2).collect(),
            _ => return,
        };
        below.into_iter().for_each(|i| self.said(i, seen, out, deep + 1));
    }
}

/// A message: its fields one after another, each a number or bytes (another message, words, or many numbers).
#[derive(Clone, Copy)]
struct Msg<'a>(&'a [u8]);
enum Value<'a> {
    Number(u64),
    Real(f32),
    Bytes(&'a [u8]),
    Other,
}
impl<'a> Msg<'a> {
    fn fields(self) -> impl Iterator<Item = (u64, Value<'a>)> {
        let mut b = self.0;
        std::iter::from_fn(move || {
            let key = varint(&mut b)?;
            let mut take = |n: usize| {
                let (a, r) = b.split_at_checked(n)?;
                b = r;
                Some(a)
            };
            let v = match key & 7 {
                0 => Value::Number(varint(&mut b)?),
                1 => take(8).map(|_| Value::Other)?,
                5 => Value::Real(f32::from_le_bytes(take(4)?.try_into().ok()?)),
                2 => {
                    let n = varint(&mut b)?;
                    let (a, r) = b.split_at_checked(usize::try_from(n).ok()?)?;
                    b = r;
                    Value::Bytes(a)
                }
                _ => return None,
            };
            Some((key >> 3, v))
        })
    }
    fn every(self, n: u64) -> impl Iterator<Item = Msg<'a>> {
        self.fields().filter_map(move |(k, v)| match v {
            Value::Bytes(b) if k == n => Some(Msg(b)),
            _ => None,
        })
    }
    fn one(self, n: u64) -> Option<Msg<'a>> {
        self.every(n).next()
    }
    fn number(self, n: u64) -> Option<u64> {
        self.fields().find_map(|(k, v)| match v {
            Value::Number(x) if k == n => Some(x),
            _ => None,
        })
    }
    fn real(self, n: u64) -> Option<f32> {
        self.fields().find_map(|(k, v)| match v {
            Value::Real(x) if k == n => Some(x),
            _ => None,
        })
    }
    fn text(self, n: u64) -> Option<&'a str> {
        self.one(n).and_then(|m| std::str::from_utf8(m.0).ok()).filter(|t| !t.is_empty())
    }
    /// The numbers of the messages a field points at (each a message with the number in its field 1).
    fn ids(self, n: u64) -> impl Iterator<Item = u64> + 'a {
        self.every(n).filter_map(|m| m.number(1))
    }
    fn id(self, n: u64) -> Option<u64> {
        self.ids(n).next()
    }
}
fn varint(b: &mut &[u8]) -> Option<u64> {
    let mut v = 0u64;
    for i in 0..10 {
        let (&x, r) = b.split_first()?;
        *b = r;
        v |= ((x & 127) as u64) << (7 * i);
        if x < 128 {
            return Some(v);
        }
    }
    None
}

/// A piece unpacked: blocks of up to 64 KB, each with a 0 and its length in three bytes before it.
fn unpack(b: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(b.len() * 2);
    let mut at = 0;
    while at < b.len() {
        let h = b.get(at..at + 4)?;
        let n = u32::from_le_bytes([h[1], h[2], h[3], 0]) as usize;
        let body = b.get(at + 4..at + 4 + n).filter(|_| h[0] == 0)?;
        snappy(body, &mut out)?;
        at += 4 + n;
    }
    Some(out)
}
/// One block: bytes as they are, and pieces of what came before again.
fn snappy(mut b: &[u8], out: &mut Vec<u8>) -> Option<()> {
    let from = out.len();
    let n = varint(&mut b)? as usize;
    while let Some((&t, r)) = b.split_first() {
        b = r;
        let mut le = |k: usize| {
            let (a, r) = b.split_at_checked(k)?;
            b = r;
            Some(a.iter().rev().fold(0usize, |v, &x| v << 8 | x as usize))
        };
        let (len, back) = match t & 3 {
            0 => {
                let len = match (t >> 2) as usize {
                    l @ 0..60 => l + 1,
                    l => le(l - 59)?.checked_add(1)?,
                };
                let (a, r) = b.split_at_checked(len)?;
                out.extend_from_slice(a);
                b = r;
                continue;
            }
            1 => ((t >> 2 & 7) as usize + 4, (t as usize >> 5) << 8 | le(1)?),
            2 => ((t >> 2) as usize + 1, le(2)?),
            _ => ((t >> 2) as usize + 1, le(4)?),
        };
        let mut at = out.len().checked_sub(back).filter(|a| *a >= from && back > 0)?;
        // (a broken one could ask for any amount)
        if out.len() - from + len > n {
            return None;
        }
        for _ in 0..len {
            out.push(out[at]);
            at += 1;
        }
    }
    (out.len() - from == n).then_some(())
}

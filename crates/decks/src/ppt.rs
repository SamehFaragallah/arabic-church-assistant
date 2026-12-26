//! PowerPoint's files of 1997 to 2003 (.ppt, .pps, .pot): one long stream of records, each with its kind and length, some
//! with others inside them. A slide's shapes are in Office's drawing records, its words in records of their own (often not
//! with the slide but in a list for all of them), how they look in lists of "so many letters like this". Most of a church's
//! songs are kept this way: 16,000 of the 16,557 presentations on the computer this was written for.
use std::collections::HashMap;
use std::sync::Arc;

use crate::Slide;
use crate::ole::{Ole, Stream};
use crate::scene::*;
use crate::shapes;
use crate::zip::Source;

/// What cannot be opened, in words for a person.
pub enum Not {
    Locked,
    Broken,
}

// the records that are used, by their numbers
const DOCUMENT_ATOM: u16 = 0x03E9;
const SLIDE: u16 = 0x03EE;
const SLIDE_ATOM: u16 = 0x03EF;
const ENVIRONMENT: u16 = 0x03F2;
const SLIDE_PERSIST: u16 = 0x03F3;
const MASTER: u16 = 0x03F8;
const SHOW_INFO: u16 = 0x03F9;
const DRAWING_GROUP: u16 = 0x040B;
const DRAWING: u16 = 0x040C;
const FONTS: u16 = 0x07D5;
const COLORS: u16 = 0x07F0;
const PLACEHOLDER: u16 = 0x0BC3;
const OUTLINE_REF: u16 = 0x0F9E;
const TEXT_HEADER: u16 = 0x0F9F;
const TEXT_CHARS: u16 = 0x0FA0;
const TEXT_STYLE: u16 = 0x0FA1;
const MASTER_STYLE: u16 = 0x0FA3;
const TEXT_CF: u16 = 0x0FA4;
const TEXT_PF: u16 = 0x0FA5;
const TEXT_RULER: u16 = 0x0FA6;
const TEXT_BYTES: u16 = 0x0FA8;
const TEXT_SI: u16 = 0x0FA9;
const TEXT_LANG: u16 = 0x0FAA;
const FONT: u16 = 0x0FB7;
const STRING: u16 = 0x0FBA;
const NUMBER_CHAR: u16 = 0x0FD8;
const FOOTERS: u16 = 0x0FD9;
const FOOTERS_ATOM: u16 = 0x0FDA;
const SLIDE_LIST: u16 = 0x0FF0;
const USER_EDIT: u16 = 0x0FF5;
const PERSIST: u16 = 0x1772;
const PICTURES: u16 = 0xF001;
const PICTURE: u16 = 0xF007;
const DRAWN: u16 = 0xF002;
const GROUP: u16 = 0xF003;
const SHAPE: u16 = 0xF004;
const GROUP_BOX: u16 = 0xF009;
const SHAPE_ATOM: u16 = 0xF00A;
const PROPS: u16 = 0xF00B;
const WORDS: u16 = 0xF00D;
const CHILD_ANCHOR: u16 = 0xF00F;
const ANCHOR: u16 = 0xF010;
const CLIENT: u16 = 0xF011;

/// A record: its kind, a small number of its own, and what is in it.
#[derive(Clone, Copy)]
struct Rec<'a> {
    kind: u16,
    /// which one of its kind, or how many
    own: u16,
    /// other records are in it
    holds: bool,
    body: &'a [u8],
}
/// The records in a piece of the stream, one behind the other. (One that says it is longer than there is room ends there.)
fn records(b: &[u8]) -> impl Iterator<Item = Rec<'_>> {
    let mut i = 0;
    std::iter::from_fn(move || {
        let h = b.get(i..i + 8)?;
        let (v, kind, len) = (u16::from_le_bytes([h[0], h[1]]), u16::from_le_bytes([h[2], h[3]]), u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize);
        let end = (i + 8).saturating_add(len).min(b.len());
        let r = Rec { kind, own: v >> 4, holds: v & 15 == 15, body: &b[i + 8..end] };
        i = end;
        Some(r)
    })
}
impl<'a> Rec<'a> {
    fn all(self) -> impl Iterator<Item = Rec<'a>> {
        records(if self.holds { self.body } else { &[] })
    }
    fn child(self, kind: u16) -> Option<Rec<'a>> {
        self.all().find(|r| r.kind == kind)
    }
    fn way(self, kinds: &[u16]) -> Option<Rec<'a>> {
        kinds.iter().try_fold(self, |r, k| r.child(*k))
    }
}
fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn i16_at(b: &[u8], i: usize) -> Option<i16> {
    u16_at(b, i).map(|v| v as i16)
}
fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
fn i32_at(b: &[u8], i: usize) -> Option<i32> {
    u32_at(b, i).map(|v| v as i32)
}
fn wide(b: &[u8]) -> String {
    let v: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&v)
}
/// The file's own lengths: 576 to the inch, 8 to a point.
fn pt(v: i32) -> f32 {
    v as f32 / 8.0
}
/// Office's: 12,700 to a point.
fn emu(v: u32) -> f32 {
    v as i32 as f32 / 12_700.0
}
/// 16 bits before the point and 16 after it
fn fixed(v: u32) -> f32 {
    v as i32 as f32 / 65_536.0
}

struct SlideAt {
    /// where its record is in the stream
    at: usize,
    /// where the words of its placeholders are in the list (from, to)
    words: (usize, usize),
    number: i64,
}
/// Where the pictures are: another stream, kept only when the file is small.
enum Store {
    Here(Vec<u8>),
    There(Ole, Stream),
}
pub struct Ppt {
    doc: Vec<u8>,
    pub size: (f32, f32),
    /// by their numbers; one this computer does not have is what stands for it
    fonts: Vec<Arc<str>>,
    slides: Vec<SlideAt>,
    /// by the number slides call them by
    masters: HashMap<u32, usize>,
    /// where the document's own record is
    top: usize,
    /// its language is written from the right
    right: bool,
    pictures: Store,
    /// where each picture is in that stream
    blips: Vec<Option<u32>>,
}

impl Ppt {
    pub fn open(src: Source) -> Result<(Ppt, Vec<Slide>), Not> {
        let whole = matches!(src, Source::Whole(_));
        let o = Ole::open(src).ok_or(Not::Broken)?;
        // (a new presentation behind a password is kept in such a file; some old ones hold the version for PowerPoint 97
        // beside that for 95)
        if o.stream(None, "EncryptedPackage").is_some() {
            return Err(Not::Locked);
        }
        let folder = o.stream(Some("PP97_DUALSTORAGE"), "PowerPoint Document").map(|_| "PP97_DUALSTORAGE");
        let read = |n: &str| o.stream(folder, n).map(|s| o.all(&s));
        let doc = read("PowerPoint Document").ok_or(Not::Broken)?;
        let user = read("Current User").unwrap_or_default();
        if u32_at(&user, 12) == Some(0xF3D1_C4DF) || o.stream(folder, "EncryptedSummary").is_some() {
            return Err(Not::Locked);
        }
        let (persist, top) = places(&doc, u32_at(&user, 16)).ok_or(Not::Broken)?;
        let at = |id: u32| persist.get(&id).copied().filter(|&a| a + 8 <= doc.len());
        let top = at(top).ok_or(Not::Broken)?;
        let d = records(&doc[top..]).next().ok_or(Not::Broken)?;
        let a = d.child(DOCUMENT_ATOM).ok_or(Not::Broken)?.body;
        let size = (pt(i32_at(a, 0).unwrap_or(5760)), pt(i32_at(a, 4).unwrap_or(4320)));
        let size = if size.0 >= 1.0 && size.1 >= 1.0 && size.0 < 20_000.0 && size.1 < 20_000.0 { size } else { (720.0, 540.0) };
        let first = u16_at(a, 32).unwrap_or(1) as i64;
        let mut fonts: Vec<Arc<str>> = Vec::new();
        for f in d.way(&[ENVIRONMENT, FONTS]).into_iter().flat_map(|f| f.all()).filter(|f| f.kind == FONT) {
            let i = f.own as usize;
            while fonts.len() <= i.min(4000) {
                fonts.push("".into());
            }
            if let Some(x) = fonts.get_mut(i) {
                // (for a font that is not here PowerPoint forgets in these files that it was an Arabic one: Calibri takes its place)
                *x = crate::fonts::named(wide(f.body.get(..64).unwrap_or(f.body)).trim(), None);
            }
        }
        // (a place in the stream, from a piece of it)
        let place = |b: &[u8]| b.as_ptr() as usize - doc.as_ptr() as usize;
        let mut masters = HashMap::new();
        let mut slides = Vec::new();
        for l in d.all().filter(|l| l.kind == SLIDE_LIST) {
            let mut all = l.all().peekable();
            while let Some(p) = all.next() {
                if p.kind != SLIDE_PERSIST {
                    continue;
                }
                let from = place(p.body) + p.body.len();
                while all.peek().is_some_and(|r| r.kind != SLIDE_PERSIST) {
                    all.next();
                }
                let to = all.peek().map_or(place(l.body) + l.body.len(), |r| place(r.body) - 8);
                let (Some(id), Some(name)) = (u32_at(p.body, 0), u32_at(p.body, 12)) else { continue };
                let Some(at) = at(id) else { continue };
                match l.own {
                    1 => {
                        masters.insert(name, at);
                    }
                    0 if u16_at(&doc, at + 2) == Some(SLIDE) => slides.push(SlideAt { at, words: (from, to), number: first + slides.len() as i64 }),
                    _ => {}
                }
            }
        }
        let group = d.child(DRAWING_GROUP).and_then(|g| g.all().next());
        let blips = group.and_then(|g| g.child(PICTURES)).into_iter().flat_map(|b| b.all()).map(|b| if b.kind == PICTURE { u32_at(b.body, 28).filter(|&a| a != u32::MAX && u32_at(b.body, 20) != Some(0)) } else { None }).collect();
        let right = d.way(&[ENVIRONMENT, TEXT_SI]).and_then(|r| lang(r.body, &mut 0)).flatten().unwrap_or(false);
        let pictures = match o.stream(folder, "Pictures") {
            Some(s) if !whole => Store::There(o, s),
            Some(s) => Store::Here(o.all(&s)),
            None => Store::Here(Vec::new()),
        };
        let p = Ppt { doc, size, fonts, slides, masters, top, right, pictures, blips };
        let words = (0..p.slides.len()).map(|n| p.words(n)).collect();
        Ok((p, words))
    }

    /// The record at a place in the stream.
    fn at(&self, at: usize) -> Option<Rec<'_>> {
        records(self.doc.get(at..)?).next()
    }

    /// A picture's file, as it was put in.
    pub fn picture(&self, id: usize) -> Option<Vec<u8>> {
        let at = (*self.blips.get(id)?)? as usize;
        let read = |from: usize, n: usize| -> Option<Vec<u8>> {
            match &self.pictures {
                Store::Here(b) => Some(b.get(from..from.checked_add(n)?.min(b.len()))?.to_vec()),
                Store::There(o, s) => Some(o.read(s, from as u64, n)).filter(|b| !b.is_empty()),
            }
        };
        let head = read(at, 8)?;
        let (own, kind, len) = (u16_at(&head, 0)? >> 4, u16_at(&head, 2)?, u32_at(&head, 4)? as usize);
        blip(kind, own, &read(at + 8, len.min(1 << 29))?)
    }

    /// The words of a slide: those in the list, those in its own boxes.
    fn words(&self, n: usize) -> Slide {
        let mut out = Slide::default();
        let Some(s) = self.at(self.slides[n].at) else { return out };
        out.hidden = s.child(SHOW_INFO).and_then(|i| u16_at(i.body, 10)).is_some_and(|f| f & 4 != 0);
        let listed = self.listed(n);
        let mut put = |w: &Written, title: bool| {
            for line in w.text.split('\r') {
                let line = line.replace('\u{b}', "\n");
                if line.trim().is_empty() {
                    continue;
                }
                if !out.text.is_empty() {
                    out.text.push('\n');
                }
                out.text.push_str(line.trim());
            }
            if title && out.title.is_empty() {
                out.title = w.text.split_whitespace().collect::<Vec<_>>().join(" ");
            }
        };
        fn boxes<'a>(r: Rec<'a>, f: &mut dyn FnMut(Rec<'a>), deep: u32) {
            for c in r.all() {
                match c.kind {
                    SHAPE => f(c),
                    GROUP | DRAWN if deep < 30 => boxes(c, f, deep + 1),
                    _ => {}
                }
            }
        }
        if let Some(d) = s.child(DRAWING) {
            boxes(
                d,
                &mut |c| {
                    let kind = c.way(&[CLIENT, PLACEHOLDER]).and_then(|p| p.body.get(4).copied()).unwrap_or(0);
                    if let Some(w) = c.child(WORDS).and_then(|w| written(w, &listed)).filter(|_| !(7..=10).contains(&kind)) {
                        put(&w, matches!(w.kind, 0 | 6));
                    }
                },
                0,
            );
        }
        out
    }
    /// The words of a slide's placeholders in the list, in their order.
    fn listed(&self, n: usize) -> Vec<Written<'_>> {
        let (a, b) = self.slides[n].words;
        let all: Vec<Rec> = records(self.doc.get(a..b).unwrap_or(&[])).collect();
        let mut out = Vec::new();
        for (i, r) in all.iter().enumerate() {
            if r.kind == TEXT_HEADER {
                let end = all[i + 1..].iter().position(|r| r.kind == TEXT_HEADER).map_or(all.len(), |e| i + 1 + e);
                out.push(Written::of(&all[i..end]));
            }
        }
        out
    }

    pub fn scene(&self, n: usize) -> Option<Scene> {
        let at = self.slides.get(n)?;
        let slide = self.at(at.at)?;
        let atom = slide.child(SLIDE_ATOM)?.body;
        let flags = |a: &[u8]| u16_at(a, 20).unwrap_or(7);
        // the slide, the title master when it has one, the master
        let mut chain = vec![slide];
        let mut next = u32_at(atom, 12);
        while let Some(m) = next.and_then(|n| self.masters.get(&n)).and_then(|a| self.at(*a)) {
            chain.push(m);
            next = if m.kind == SLIDE && chain.len() < 4 { m.child(SLIDE_ATOM).and_then(|a| u32_at(a.body, 12)) } else { None };
        }
        // each takes its colours, what is behind it and the shapes around it from the next, if it says so
        let follow = |bit: u16| {
            let mut i = 0;
            while i + 1 < chain.len() && chain[i].kind == SLIDE && chain[i].child(SLIDE_ATOM).is_some_and(|a| flags(a.body) & bit != 0) {
                i += 1;
            }
            i
        };
        let scheme = |r: Rec| r.all().find(|c| c.kind == COLORS && c.own == 1).map(|c| colors(c.body));
        let own = follow(2);
        let scheme = scheme(chain[own]).or_else(|| chain.iter().find_map(|r| scheme(*r))).unwrap_or([Rgba::WHITE, Rgba::BLACK, Rgba::BLACK, Rgba::BLACK, Rgba::WHITE, Rgba::BLACK, Rgba::BLACK, Rgba::BLACK]);
        let sheets = self.sheets(chain.iter().find(|r| r.kind == MASTER).copied());
        let listed = self.listed(n);
        let footers = self.footers(slide);
        let mut b = Build { file: self, scheme, sheets: &sheets, chain: &chain, listed: &listed, number: at.number, footers: &footers, back: Paint::None, items: Vec::new() };
        let behind = follow(4);
        b.back = chain[behind..].iter().find_map(|r| b.behind(*r)).unwrap_or(Paint::Color(scheme[0]));
        // what the masters show themselves, the furthest first
        let around = follow(1);
        for i in (1..=around).rev() {
            b.drawing(i);
        }
        b.drawing(0);
        let (back, items) = (b.back, b.items);
        Some(Scene { w: self.size.0, h: self.size.1, back, items })
    }

    /// How letters and paragraphs of each kind of text look, level by level.
    fn sheets(&self, master: Option<Rec>) -> Vec<Vec<(Pf, Cf)>> {
        let env = self.at(self.top).and_then(|d| d.child(ENVIRONMENT));
        let mut out: Vec<Vec<(Pf, Cf)>> = vec![Vec::new(); 9];
        let mut base = (Pf::default(), Cf::default());
        if let Some(e) = env {
            if let Some(r) = e.child(TEXT_PF) {
                // (its two empty bytes first)
                base.0 = Pf::read(r.body, &mut 2).unwrap_or_default();
            }
            if let Some(r) = e.child(TEXT_CF) {
                base.1 = Cf::read(r.body, &mut 0).unwrap_or_default();
            }
        }
        let styles = env.into_iter().flat_map(|e| e.all()).chain(master.into_iter().flat_map(|m| m.all())).filter(|r| r.kind == MASTER_STYLE);
        for r in styles {
            let kind = r.own as usize;
            if kind > 8 {
                continue;
            }
            let (mut i, n) = (2, u16_at(r.body, 0).unwrap_or(0).min(9));
            let mut levels: Vec<(Pf, Cf)> = Vec::new();
            for _ in 0..n {
                if kind >= 5 {
                    i += 2;
                }
                let (Some(p), Some(c)) = (Pf::read(r.body, &mut i), Cf::read(r.body, &mut i)) else { break };
                // (each level is like the one before it but for what it says)
                let (p, c) = match levels.last() {
                    Some((lp, lc)) => (p.over(lp), c.over(lc)),
                    None => (p, c),
                };
                levels.push((p, c));
            }
            out[kind] = levels;
        }
        // a subtitle is a kind of body, a large title a kind of title; what none of them says is as anywhere in the file
        for (kind, like) in [(5, 1), (6, 0), (7, 1), (8, 1)] {
            for l in 0..5 {
                let under = out[like].get(l).or(out[like].last()).cloned().unwrap_or_default();
                match out[kind].get_mut(l) {
                    Some(x) => *x = (x.0.clone().over(&under.0), x.1.clone().over(&under.1)),
                    None => out[kind].push(under),
                }
            }
        }
        for k in &mut out {
            while k.len() < 5 {
                k.push(k.last().cloned().unwrap_or_default());
            }
            for x in k.iter_mut() {
                *x = (x.0.clone().over(&base.0), x.1.clone().over(&base.1));
            }
        }
        out
    }

    /// What stands in the date, the footer and beside the page's number, and which of them are shown.
    fn footers(&self, slide: Rec) -> Footers {
        let own = slide.child(FOOTERS).or_else(|| self.at(self.top)?.all().find(|r| r.kind == FOOTERS && r.own == 3));
        let Some(r) = own else { return Footers::default() };
        let f = r.child(FOOTERS_ATOM).and_then(|a| u16_at(a.body, 2)).unwrap_or(0);
        let said = |n: u16| r.all().find(|c| c.kind == STRING && c.own == n).map(|c| wide(c.body)).unwrap_or_default();
        Footers { date: f & 1 != 0, number: f & 8 != 0, footer: f & 32 != 0, date_text: if f & 4 != 0 { said(0) } else { String::new() }, text: said(2) }
    }
}
#[derive(Default)]
struct Footers {
    date: bool,
    number: bool,
    footer: bool,
    date_text: String,
    text: String,
}

/// Where the document's parts are in the stream: each save writes a new list of what it changed, the newest is asked first.
fn places(doc: &[u8], newest: Option<u32>) -> Option<(HashMap<u32, usize>, u32)> {
    let mut out: HashMap<u32, usize> = HashMap::new();
    let mut top = None;
    let edit = |at: usize| records(doc.get(at..)?).next().filter(|r| r.kind == USER_EDIT);
    // (a file whose last lines are missing: the last such record that is there)
    let mut at = match newest.map(|a| a as usize).filter(|&a| edit(a).is_some()) {
        Some(a) => Some(a),
        None => (0..doc.len().saturating_sub(8)).rev().find(|&i| doc[i + 2..].starts_with(&USER_EDIT.to_le_bytes()) && doc[i..i + 2] == [0, 0] && matches!(u32_at(doc, i + 4), Some(28 | 32))),
    };
    let mut seen = 0;
    while let Some(e) = at.and_then(edit).filter(|_| seen < 2000) {
        seen += 1;
        top = top.or(u32_at(e.body, 16));
        if let Some(p) = records(doc.get(u32_at(e.body, 12)? as usize..)?).next().filter(|r| r.kind == PERSIST) {
            let mut i = 0;
            while let Some(h) = u32_at(p.body, i) {
                i += 4;
                for k in 0..h >> 20 {
                    let Some(a) = u32_at(p.body, i) else { break };
                    out.entry((h & 0xF_FFFF) + k).or_insert(a as usize);
                    i += 4;
                }
            }
        }
        at = u32_at(e.body, 8).filter(|&a| a != 0).map(|a| a as usize);
    }
    Some((out, top?))
}

/// A picture as a file of its own.
fn blip(kind: u16, own: u16, b: &[u8]) -> Option<Vec<u8>> {
    // (an odd number says that two names are before it, 16 bytes each)
    let names = if own & 1 == 1 { 32 } else { 16 };
    match kind {
        0xF01A..=0xF01C => {
            // a drawing: how large it is (34 bytes), then its records, packed
            let h = b.get(names..names + 34)?;
            let data = b.get(names + 34..)?;
            let mut out = Vec::new();
            let bounds: Vec<i32> = (0..4).filter_map(|i| i32_at(h, 4 + 4 * i)).collect();
            let size = (i32_at(h, 20)?, i32_at(h, 24)?);
            if kind == 0xF01B {
                // (with the small header in front that says how large it is: its units to the inch)
                let mm = |v: i32| (v as f32 / 914_400.0).max(0.01);
                let (w, _) = ((bounds[2] - bounds[0]).unsigned_abs().max(1), 0);
                let inch = (w as f32 / mm(size.0)).clamp(1.0, 30_000.0) as u16;
                let s = |v: i32| (v.clamp(-32_768, 32_767) as i16).to_le_bytes();
                let mut head = vec![0xD7, 0xCD, 0xC6, 0x9A, 0, 0];
                bounds.iter().for_each(|v| head.extend(s(*v)));
                head.extend(inch.to_le_bytes());
                head.extend([0u8; 4]);
                let sum = head.chunks_exact(2).fold(0u16, |a, c| a ^ u16::from_le_bytes([c[0], c[1]]));
                head.extend(sum.to_le_bytes());
                out = head;
            }
            if h[32] == 0 {
                std::io::Read::read_to_end(&mut std::io::Read::take(flate2::read::ZlibDecoder::new(data), 1 << 28), &mut out).ok();
            } else {
                out.extend(data);
            }
            (kind != 0xF01C).then_some(out)
        }
        0xF01F => {
            // a bitmap without the first part of its file
            let d = b.get(names + 1..)?;
            let (head, bits) = (u32_at(d, 0)?, if u32_at(d, 0)? == 12 { u16_at(d, 10)? } else { u16_at(d, 14)? });
            let used = if head >= 40 { u32_at(d, 32)? } else { 0 };
            let masks = if head == 40 && u32_at(d, 16) == Some(3) { 12 } else { 0 };
            let count = if used > 0 || bits > 8 { used.min(256) } else { 1 << bits };
            let table = count * if head == 12 { 3 } else { 4 };
            let mut out = b"BM".to_vec();
            out.extend((14 + d.len() as u32).to_le_bytes());
            out.extend([0u8; 4]);
            out.extend((14 + head + masks + table).to_le_bytes());
            out.extend(d);
            Some(out)
        }
        0xF01D | 0xF01E | 0xF020..=0xF117 => Some(b.get(names + 1..)?.to_vec()),
        _ => None,
    }
}

fn colors(b: &[u8]) -> [Rgba; 8] {
    std::array::from_fn(|i| b.get(i * 4..i * 4 + 3).map_or(Rgba::BLACK, |c| Rgba::new(c[0], c[1], c[2])))
}

// ----------------------------------------------------------------------------------------------- how words look

/// A paragraph's look, as far as something is said of it.
#[derive(Clone, Default)]
struct Pf {
    /// the bits of `bullet` that are said
    said: u16,
    /// 1: there is one, 2: in a font of its own, 4: a colour, 8: a size
    bullet: u16,
    mark: Option<u16>,
    font: Option<u16>,
    size: Option<i16>,
    color: Option<u32>,
    align: Option<u16>,
    line: Option<i16>,
    before: Option<i16>,
    after: Option<i16>,
    left: Option<i16>,
    first: Option<i16>,
    tab: Option<i16>,
    tabs: Option<Vec<(i16, u16)>>,
    rtl: Option<bool>,
}
/// Letters'.
#[derive(Clone, Default)]
struct Cf {
    /// 1: bold, 2: slanted, 4: underlined, 16: a shadow, 512: raised
    said: u16,
    style: u16,
    font: Option<u16>,
    /// for Arabic and the like
    complex: Option<u16>,
    size: Option<i16>,
    color: Option<u32>,
    raise: Option<i16>,
}
impl Pf {
    fn read(b: &[u8], i: &mut usize) -> Option<Pf> {
        let m = u32_at(b, *i)?;
        *i += 4;
        let mut next = |on: bool| -> Option<Option<u16>> {
            if !on {
                return Some(None);
            }
            *i += 2;
            Some(Some(u16_at(b, *i - 2)?))
        };
        let bit = |n: u32| m >> n & 1 == 1;
        let signed = |v: Option<u16>| v.map(|v| v as i16);
        let bullet = next(m & 15 != 0)?.unwrap_or(0);
        let (mark, font, size) = (next(bit(7))?, next(bit(4))?, signed(next(bit(6))?));
        let color = match (next(bit(5))?, next(bit(5))?) {
            (Some(a), Some(b)) => Some(a as u32 | (b as u32) << 16),
            _ => None,
        };
        let align = next(bit(11))?;
        let (line, before, after) = (signed(next(bit(12))?), signed(next(bit(13))?), signed(next(bit(14))?));
        let (left, first, tab) = (signed(next(bit(8))?), signed(next(bit(10))?), signed(next(bit(15))?));
        let tabs = match next(bit(20))? {
            Some(n) => Some((0..n).map(|_| Some((next(true)?? as i16, next(true)??))).collect::<Option<Vec<_>>>()?),
            None => None,
        };
        next(bit(16))?;
        next(m & 0xE_0000 != 0)?;
        let rtl = next(bit(21))?.map(|v| v == 1);
        Some(Pf { said: m as u16 & 15, bullet, mark, font, size, color, align, line, before, after, left, first, tab, tabs, rtl })
    }
    /// What this one does not say, the other does.
    fn over(self, o: &Pf) -> Pf {
        Pf {
            said: self.said | o.said,
            bullet: (self.bullet & self.said) | (o.bullet & !self.said),
            mark: self.mark.or(o.mark),
            font: self.font.or(o.font),
            size: self.size.or(o.size),
            color: self.color.or(o.color),
            align: self.align.or(o.align),
            line: self.line.or(o.line),
            before: self.before.or(o.before),
            after: self.after.or(o.after),
            left: self.left.or(o.left),
            first: self.first.or(o.first),
            tab: self.tab.or(o.tab),
            tabs: self.tabs.or_else(|| o.tabs.clone()),
            rtl: self.rtl.or(o.rtl),
        }
    }
}
impl Cf {
    fn read(b: &[u8], i: &mut usize) -> Option<Cf> {
        let m = u32_at(b, *i)?;
        *i += 4;
        let mut next = |on: bool| -> Option<Option<u16>> {
            if !on {
                return Some(None);
            }
            *i += 2;
            Some(Some(u16_at(b, *i - 2)?))
        };
        let bit = |n: u32| m >> n & 1 == 1;
        // (65535: none)
        let font = |v: Option<u16>| v.filter(|&v| v != u16::MAX);
        let style = next(m & 0xFFFF != 0)?.unwrap_or(0);
        let latin = font(next(bit(16))?);
        let complex = font(next(bit(21))?);
        next(bit(22))?;
        next(bit(23))?;
        let size = next(bit(17))?.map(|v| v as i16);
        let color = match (next(bit(18))?, next(bit(18))?) {
            (Some(a), Some(b)) => Some(a as u32 | (b as u32) << 16),
            _ => None,
        };
        let raise = next(bit(19))?.map(|v| v as i16);
        Some(Cf { said: m as u16, style, font: latin, complex, size, color, raise })
    }
    fn over(self, o: &Cf) -> Cf {
        Cf {
            said: self.said | o.said,
            style: (self.style & self.said) | (o.style & !self.said),
            font: self.font.or(o.font),
            complex: self.complex.or(o.complex),
            size: self.size.or(o.size),
            color: self.color.or(o.color),
            raise: self.raise.or(o.raise),
        }
    }
}

/// Some words as they are written down: `\r` ends a paragraph, `\u{b}` only a line.
struct Written<'a> {
    /// 0: a title, 1: a body, 4: anything, 5: a subtitle, 6: a large title, 7 and 8: a body half and a quarter as large
    kind: u8,
    text: String,
    style: Option<&'a [u8]>,
    ruler: Option<&'a [u8]>,
    lang: Option<&'a [u8]>,
    /// where the page's number and the like stand in it (letters)
    marks: Vec<(usize, u16)>,
}
impl<'a> Written<'a> {
    fn of(all: &[Rec<'a>]) -> Written<'a> {
        let mut w = Written { kind: 4, text: String::new(), style: None, ruler: None, lang: None, marks: Vec::new() };
        for r in all {
            match r.kind {
                TEXT_HEADER => w.kind = r.body.first().copied().unwrap_or(4).min(8),
                TEXT_CHARS => w.text = char::decode_utf16(r.body.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]))).map(|c| c.unwrap_or('\u{fffd}')).collect(),
                TEXT_BYTES => w.text = r.body.iter().map(|&b| b as char).collect(),
                TEXT_STYLE => w.style = Some(r.body),
                TEXT_RULER => w.ruler = Some(r.body),
                TEXT_LANG => w.lang = Some(r.body),
                NUMBER_CHAR | 0x0FF7..=0x0FFA | 0x1015 => w.marks.extend(u32_at(r.body, 0).map(|a| (a as usize, r.kind))),
                _ => {}
            }
        }
        w
    }
}
/// The words of a box: its own, or those of the list it names by a number.
fn written<'a>(w: Rec<'a>, listed: &[Written<'a>]) -> Option<Written<'a>> {
    let all: Vec<Rec> = w.all().collect();
    if let Some(r) = all.iter().find(|r| r.kind == OUTLINE_REF) {
        let l = listed.get(u32_at(r.body, 0)? as usize)?;
        return Some(Written { kind: l.kind, text: l.text.clone(), style: l.style, ruler: all.iter().find(|r| r.kind == TEXT_RULER).map(|r| r.body).or(l.ruler), lang: l.lang, marks: l.marks.clone() });
    }
    Some(Written::of(&all))
}

/// "So many letters like this", as many times as it takes for all of them. Letters are counted as the file counts them: an
/// unusual one is two.
fn runs(w: &Written) -> (Vec<(usize, u16, Pf)>, Vec<(usize, Cf)>) {
    let n = w.text.encode_utf16().count() + 1;
    let (mut ps, mut cs) = (Vec::new(), Vec::new());
    let Some(b) = w.style else { return (ps, cs) };
    let (mut i, mut sum) = (0, 0);
    while sum < n {
        let (Some(k), Some(level)) = (u32_at(b, i), u16_at(b, i + 4)) else { break };
        i += 6;
        let Some(p) = Pf::read(b, &mut i) else { break };
        sum += k.max(1) as usize;
        ps.push((sum, level.min(4), p));
    }
    let mut sum = 0;
    while sum < n {
        let Some(k) = u32_at(b, i) else { break };
        i += 4;
        let Some(c) = Cf::read(b, &mut i) else { break };
        sum += k.max(1) as usize;
        cs.push((sum, c));
    }
    (ps, cs)
}

/// What is written in a language from the right: up to which letter, and whether. (It is said for so many letters at a time;
/// where nothing is, the file's own language holds.)
fn langs(b: &[u8], usual: bool) -> Vec<(usize, bool)> {
    let (mut out, mut i, mut sum) = (Vec::new(), 0, 0);
    while let Some(n) = u32_at(b, i) {
        i += 4;
        let Some(l) = lang(b, &mut i) else { break };
        sum += n.max(1) as usize;
        out.push((sum, l.unwrap_or(usual)));
    }
    out
}
/// One such look: the language, when it is said.
fn lang(b: &[u8], i: &mut usize) -> Option<Option<bool>> {
    let m = u32_at(b, *i)?;
    *i += 4;
    let mut out = None;
    if m & 1 != 0 {
        *i += 2;
    }
    if m & 2 != 0 {
        let l = u16_at(b, *i)?;
        // (none said: 0)
        out = (l != 0).then_some(matches!(l & 0x3FF, 0x01 | 0x0D | 0x20 | 0x29 | 0x59 | 0x5A | 0x63 | 0x65 | 0x80));
        *i += 2;
    }
    *i += if m & 4 != 0 { 2 } else { 0 } + if m & 0x40 != 0 { 2 } else { 0 } + if m & 0x20 != 0 { 4 } else { 0 };
    if m & 0x200 != 0 {
        let n = u32_at(b, *i)?.min(1000) as usize;
        *i += 4 + n * 4;
    }
    Some(out)
}

// ------------------------------------------------------------------------------------------------------ the drawing

/// What is said of a shape: number and value, some with more behind it.
type Props<'a> = Vec<(u16, u32, &'a [u8])>;
fn props(b: &[u8], n: usize) -> Props<'_> {
    let mut out = Vec::with_capacity(n);
    let mut more = n * 6;
    for i in 0..n {
        let (Some(id), Some(v)) = (u16_at(b, i * 6), u32_at(b, i * 6 + 2)) else { break };
        let mut data: &[u8] = &[];
        if id & 0x8000 != 0 {
            data = b.get(more..more.saturating_add(v as usize).min(b.len())).unwrap_or(&[]);
            more = more.saturating_add(v as usize);
        }
        out.push((id & 0x3FFF, v, data));
    }
    out
}
/// A shape's look: its own, then that of the shape on the master it stands for. (The file also says what a new shape begins
/// as; those that are there say all of that themselves, and PowerPoint does not ask it: a red shadow from there lay under
/// every shape of a master of the Bible files.)
struct Look<'a> {
    all: Vec<Props<'a>>,
}
impl<'a> Look<'a> {
    fn get(&self, id: u16) -> Option<u32> {
        self.all.iter().find_map(|p| p.iter().find(|x| x.0 == id)).map(|x| x.1)
    }
    fn data(&self, id: u16) -> Option<&'a [u8]> {
        self.all.iter().find_map(|p| p.iter().find(|x| x.0 == id)).map(|x| x.2).filter(|d| !d.is_empty())
    }
    /// One of the yes-or-no answers that share a number: the upper half says which are given.
    fn yes(&self, id: u16, bit: u32) -> Option<bool> {
        self.all.iter().find_map(|p| p.iter().find(|x| x.0 == id && x.1 >> (16 + bit) & 1 == 1)).map(|x| x.1 >> bit & 1 == 1)
    }
}

struct Build<'a> {
    file: &'a Ppt,
    scheme: [Rgba; 8],
    sheets: &'a [Vec<(Pf, Cf)>],
    /// the slide, then its masters
    chain: &'a [Rec<'a>],
    listed: &'a [Written<'a>],
    number: i64,
    footers: &'a Footers,
    back: Paint,
    items: Vec<Item>,
}

impl<'a> Build<'a> {
    /// The properties of a shape: in up to three records.
    fn own(&self, s: Rec<'a>) -> Props<'a> {
        let mut p: Props = Vec::new();
        for r in s.all().filter(|r| matches!(r.kind, PROPS | 0xF121 | 0xF122)) {
            p.extend(props(r.body, r.own as usize));
        }
        p
    }
    fn look(&self, own: Props<'a>, master: Option<Props<'a>>) -> Look<'a> {
        Look { all: [Some(own), master].into_iter().flatten().collect() }
    }
    /// What fills the slide behind everything, as it is said on one of the chain.
    fn behind(&self, r: Rec<'a>) -> Option<Paint> {
        let s = r.way(&[DRAWING, DRAWN])?.all().find(|c| c.kind == SHAPE)?;
        let l = self.look(self.own(s), None);
        self.fill(&l, true).filter(|p| !p.is_none())
    }

    /// The shapes of the slide (0) or of one of its masters.
    fn drawing(&mut self, i: usize) {
        if let Some(g) = self.chain[i].way(&[DRAWING, DRAWN, GROUP]) {
            // (the first shape in it is the group itself: the slide)
            self.group(g, i, &[], 0);
        }
    }
    fn group(&mut self, g: Rec<'a>, on: usize, groups: &[Group], deep: u32) {
        if deep > 30 {
            return;
        }
        for (k, c) in g.all().enumerate() {
            match c.kind {
                SHAPE if k > 0 => self.shape(c, on, groups),
                GROUP => {
                    let Some(own) = c.child(SHAPE) else { continue };
                    let l = self.look(self.own(own), None);
                    if l.yes(0x3BF, 1) == Some(true) {
                        continue;
                    }
                    let (Some(at), Some(b)) = (self.place(own, &l), own.child(GROUP_BOX)) else { continue };
                    let v = |i: usize| i32_at(b.body, i * 4).map(pt).unwrap_or(0.0);
                    let (w, h) = (v(2) - v(0), v(3) - v(1));
                    let by = |a: f32, b: f32| if b.abs() < 1e-3 { 1.0 } else { a / b };
                    let mut all = vec![Group { at, from: (v(0), v(1)), by: (by(at.w, w), by(at.h, h)) }];
                    all.extend_from_slice(groups);
                    self.group(c, on, &all, deep + 1);
                }
                _ => {}
            }
        }
    }
    /// Where a shape is, before it is turned.
    fn place(&self, s: Rec, l: &Look) -> Option<Place> {
        let (x, y, r, b) = if let Some(a) = s.child(CHILD_ANCHOR) {
            let v = |i: usize| i32_at(a.body, i * 4).map(pt);
            (v(0)?, v(1)?, v(2)?, v(3)?)
        } else {
            let a = s.child(ANCHOR)?.body;
            // (top, left, right, bottom; long numbers when a shape is far away)
            let v = |i: usize| if a.len() >= 16 { i32_at(a, i * 4).map(pt) } else { i16_at(a, i * 2).map(|v| pt(v as i32)) };
            (v(1)?, v(0)?, v(2)?, v(3)?)
        };
        let flags = s.child(SHAPE_ATOM).and_then(|a| u32_at(a.body, 4)).unwrap_or(0);
        let turn = l.get(4).map_or(0.0, fixed);
        let (mut w, mut h) = ((r - x).abs(), (b - y).abs());
        let (cx, cy) = ((x + r) / 2.0, (y + b) / 2.0);
        // (one that is turned about a quarter is kept as it lies then)
        if (45.0..135.0).contains(&turn.rem_euclid(180.0)) {
            std::mem::swap(&mut w, &mut h);
        }
        Some(Place { x: cx - w / 2.0, y: cy - h / 2.0, w, h, turn, flip_h: flags & 0x40 != 0, flip_v: flags & 0x80 != 0 })
    }

    fn shape(&mut self, s: Rec<'a>, on: usize, groups: &[Group]) {
        let Some(atom) = s.child(SHAPE_ATOM) else { return };
        let (kind, flags) = (atom.own, u32_at(atom.body, 4).unwrap_or(0));
        // (deleted; or the slide's own background)
        if flags & 0x408 != 0 {
            return;
        }
        let holder = s.way(&[CLIENT, PLACEHOLDER]).and_then(|p| p.body.get(4).copied()).unwrap_or(0);
        // what stands on a master to be filled in is not on the slide, but for the date, the footer and the number
        let mut instead = None;
        if on > 0 && holder != 0 {
            let f = self.footers;
            instead = match holder {
                7 if f.date => Some(f.date_text.clone()),
                8 if f.number => Some(self.number.to_string()),
                9 if f.footer => Some(f.text.clone()),
                _ => return,
            };
        }
        let own = self.own(s);
        // the shape on the master it stands for
        let like = own.iter().find(|p| p.0 == 0x301).map(|p| p.1).and_then(|id| self.chain[on + 1..].iter().find_map(|r| find(*r, id)));
        let l = self.look(own, like.map(|m| self.own(m)));
        if l.yes(0x3BF, 1) == Some(true) {
            return;
        }
        let Some(mut at) = self.place(s, &l).or_else(|| self.place(like?, &l)) else { return };
        for g in groups {
            at = g.out(at);
        }
        let written = s.child(WORDS).and_then(|w| written(w, self.listed));
        let empty = written.as_ref().is_none_or(|w| w.text.trim_matches(['\r', '\u{b}']).is_empty());
        let picture = l.all[0].iter().find(|p| p.0 == 0x104).map(|p| p.1).filter(|&p| p > 0);
        if holder != 0 && empty && instead.is_none() && picture.is_none() && on == 0 {
            return;
        }
        // its outline
        let art = l.data(0xC0).filter(|_| (136..=175).contains(&kind) || l.yes(0xFF, 14) == Some(true));
        let shape = if kind == 0 && l.data(0x145).is_some() { freeform(&l, at.w, at.h) } else { shapes::preset(name(kind), at.w, at.h, &drags(kind, &l, at.w, at.h)) };
        // (a box for words, a picture: no filling and no line unless they are asked for)
        let plain = matches!(kind, 75 | 202) || picture.is_some();
        let filled = l.yes(0x1BF, 4).unwrap_or(!plain) && !matches!(kind, 20 | 32..=40);
        let mut fill = if filled { self.fill(&l, false).unwrap_or_default() } else { Paint::None };
        if let Some(p) = picture {
            fill = self.picture(&l, p as usize - 1).unwrap_or(fill);
        }
        let line = if l.yes(0x1FF, 3).unwrap_or(!plain) { self.line(&l) } else { None };
        let mut fx = Effects::default();
        if l.yes(0x23F, 1) == Some(true) {
            let off = |id: u16| l.get(id).map_or(2.0, emu);
            let color = l.get(0x201).and_then(|c| self.color(c, &l, 0)).unwrap_or(Rgba::new(128, 128, 128));
            fx.shadow = Some(Shadow { color: color.alpha(l.get(0x204).map_or(1.0, fixed).clamp(0.0, 1.0)), blur: l.get(0x21C).map_or(0.0, emu), dx: off(0x205), dy: off(0x206), scale: (1.0, 1.0), from: (0.5, 0.5) });
        }
        if let Some(t) = art {
            let text = self.wordart(&wide(t), &l, at, &fill, &line, &fx);
            self.items.push(Item { at, shape: Vec::new(), fill: Paint::None, line: None, fx: Effects::default(), text: Some(text) });
            return;
        }
        let text = written.filter(|w| !w.text.is_empty()).map(|w| self.text(&w, &l, shape.words, instead));
        self.items.push(Item { at, shape: shape.outlines, fill, line, fx, text });
    }

    // ---------------------------------------------------------------------------------------------------- colours

    /// A colour: a value, one of the slide's eight, or one of the shape's own made darker or lighter.
    fn color(&self, v: u32, l: &Look, deep: u32) -> Option<Rgba> {
        let [r, g, b, f] = v.to_le_bytes();
        if f & 8 != 0 {
            return self.scheme.get(r as usize).copied();
        }
        if f & 0x10 == 0 {
            return Some(Rgba::new(r, g, b));
        }
        let of = |id: u16| l.get(id).filter(|_| deep < 4).and_then(|c| self.color(c, l, deep + 1));
        let c = match r {
            0xF0 => of(0x181),
            0xF1 | 0xF2 | 0xF7 => of(0x1C0),
            0xF3 => of(0x201),
            0xF5 => of(0x183),
            0xF6 => of(0x1C2),
            _ => Some(match r {
                5 | 8 | 9 | 20 | 24 => Rgba::WHITE,
                4 | 15 | 22 => Rgba::new(240, 240, 240),
                16 | 17 => Rgba::new(128, 128, 128),
                _ => Rgba::BLACK,
            }),
        }?;
        let k = b as f32 / 255.0;
        let each = |f: &dyn Fn(f32) -> f32| Rgba { r: f(c.r).clamp(0.0, 1.0), g: f(c.g).clamp(0.0, 1.0), b: f(c.b).clamp(0.0, 1.0), a: c.a };
        let c = match g & 15 {
            1 => each(&|x| x * k),
            2 => each(&|x| 1.0 - (1.0 - x) * k),
            3 => each(&|x| x + k),
            4 => each(&|x| x - k),
            5 => each(&|x| k - x),
            _ => c,
        };
        Some(if g & 0x20 != 0 { Rgba { r: 1.0 - c.r, g: 1.0 - c.g, b: 1.0 - c.b, a: c.a } } else { c })
    }

    fn fill(&self, l: &Look, behind: bool) -> Option<Paint> {
        let color = |id: u16, usual: Rgba| l.get(id).and_then(|c| self.color(c, l, 0)).unwrap_or(usual);
        let part = |id: u16| l.get(id).map_or(1.0, fixed).clamp(0.0, 1.0);
        let (fore, back) = (color(0x181, Rgba::WHITE).alpha(part(0x182)), color(0x183, Rgba::WHITE).alpha(part(0x184)));
        let turns = l.yes(0x1BF, 6) != Some(false);
        Some(match l.get(0x180).unwrap_or(0) {
            1 => {
                // two colours over a small square of dots, kept as a picture
                let id = l.get(0x186).filter(|&b| b > 0)? as usize - 1;
                Paint::Pict(Arc::new(Picture { id, crop: [0.0; 4], fit: Fit::Tile { by: (0.0, 0.0), scale: (1.0, 1.0), mirror: (false, false), from: "tl".into() }, alpha: 1.0, change: vec![Change::Duotone(back, fore)] }))
            }
            t @ (2 | 3) => {
                let Some(id) = l.get(0x186).filter(|&b| b > 0) else { return Some(Paint::Color(fore)) };
                let fit = if t == 2 { Fit::Tile { by: (0.0, 0.0), scale: (1.0, 1.0), mirror: (false, false), from: "tl".into() } } else { Fit::Stretch([0.0; 4]) };
                // (one that takes the colours of the slide: from this one, where it is dark, to white)
                let tinted = l.get(0x11A).filter(|&c| c != u32::MAX).and_then(|c| self.color(c, l, 0));
                Paint::Pict(Arc::new(Picture { id: id as usize - 1, crop: [0.0; 4], fit, alpha: fore.a, change: tinted.map(|c| Change::Duotone(c, Rgba::WHITE)).into_iter().collect() }))
            }
            t @ 4..=8 => {
                let angle = l.get(0x18B).map_or(0.0, fixed);
                // (where the second colour is, in hundredths: 100 at the end, 50 in the middle, below 0 the other way round)
                let focus = (l.get(0x18C).map_or(0, |v| v as i32) as f32 / 100.0).clamp(-1.0, 1.0);
                let mut stops: Vec<(f32, Rgba)> = Vec::new();
                if let Some(a) = l.data(0x197) {
                    let (n, size) = (u16_at(a, 0)? as usize, u16_at(a, 4)? as usize);
                    for i in 0..n.min(64) {
                        if let (8, Some(c), Some(p)) = (size, u32_at(a, 6 + i * 8), u32_at(a, 10 + i * 8)) {
                            stops.push((fixed(p).clamp(0.0, 1.0), self.color(c, l, 0)?.alpha(fore.a)));
                        }
                    }
                }
                if stops.len() < 2 {
                    stops = vec![(0.0, fore), (1.0, back)];
                }
                let straight = matches!(t, 4 | 7 | 8);
                // (an angle below 0 is the same gradient seen from its other end)
                if straight && angle < 0.0 {
                    stops = stops.iter().rev().map(|s| (1.0 - s.0, s.1)).collect();
                }
                let stops = focused(&stops, focus);
                let way = if straight {
                    Way::Line { angle: 90.0 - angle, scaled: true }
                } else {
                    let v = |id: u16| l.get(id).map_or(0.0, fixed).clamp(0.0, 1.0);
                    Way::Out { round: false, from: if t == 5 || l.get(0x18D).is_some() { [v(0x18D), v(0x18E), 1.0 - v(0x18F), 1.0 - v(0x190)] } else { [0.5; 4] } }
                };
                Paint::Grad(Arc::new(Gradient { stops, way, turns }))
            }
            9 if !behind => self.back.clone(),
            _ => Paint::Color(fore),
        })
    }
    fn picture(&self, l: &Look, id: usize) -> Option<Paint> {
        self.file.blips.get(id)?.as_ref()?;
        let cut = |id: u16| l.get(id).map_or(0.0, fixed);
        let mut change = Vec::new();
        if let Some(c) = l.get(0x107).filter(|&c| c != u32::MAX).and_then(|c| self.color(c, l, 0)) {
            change.push(Change::Color(c, c.alpha(0.0)));
        }
        if l.yes(0x13F, 2) == Some(true) {
            change.push(Change::Gray);
        }
        if l.yes(0x13F, 1) == Some(true) {
            change.push(Change::TwoTone(0.5));
        }
        // (contrast: 1 is as it is; brightness: from -1/2 to 1/2)
        let (k, b) = (l.get(0x108).map_or(1.0, fixed), l.get(0x109).map_or(0.0, fixed));
        if (k - 1.0).abs() > 0.01 || b.abs() > 0.004 {
            change.push(Change::Light((b * 2.0).clamp(-1.0, 1.0), if k >= 1.0 { 1.0 - 1.0 / k.max(1.0) } else { k - 1.0 }));
        }
        Some(Paint::Pict(Arc::new(Picture { id, crop: [cut(0x102), cut(0x100), cut(0x103), cut(0x101)], fit: Fit::Stretch([0.0; 4]), alpha: 1.0, change })))
    }
    fn line(&self, l: &Look) -> Option<Line> {
        let color = l.get(0x1C0).and_then(|c| self.color(c, l, 0)).unwrap_or(Rgba::BLACK).alpha(l.get(0x1C1).map_or(1.0, fixed).clamp(0.0, 1.0));
        let end = |shape: u16, wide: u16, long: u16| {
            let shape = match l.get(shape)? {
                1 => "triangle",
                2 => "stealth",
                3 => "diamond",
                4 => "oval",
                5 => "arrow",
                _ => return None,
            };
            let size = |id: u16| [2.0, 3.0, 5.0][l.get(id).unwrap_or(1).min(2) as usize];
            Some(End { shape: shape.into(), wide: size(wide), long: size(long) })
        };
        Some(Line {
            width: l.get(0x1CB).map_or(0.75, emu).clamp(0.0, 500.0),
            paint: Paint::Color(color),
            dash: match l.get(0x1CE).unwrap_or(0) {
                1 => shapes::dash("sysDash"),
                2 => shapes::dash("sysDot"),
                3 => shapes::dash("sysDashDot"),
                4 => shapes::dash("sysDashDotDot"),
                5 => shapes::dash("dot"),
                6 => shapes::dash("dash"),
                7 => shapes::dash("lgDash"),
                8 => shapes::dash("dashDot"),
                9 => shapes::dash("lgDashDot"),
                10 => shapes::dash("lgDashDotDot"),
                _ => Vec::new(),
            },
            cap: Cap::Flat,
            join: match l.get(0x1D6) {
                Some(0) => Join::Bevel,
                Some(1) => Join::Miter(8.0),
                _ => Join::Round,
            },
            head: end(0x1D0, 0x1D2, 0x1D3),
            tail: end(0x1D1, 0x1D4, 0x1D5),
        })
    }

    // ------------------------------------------------------------------------------------------------------ words

    /// The words of a box. `instead`: what stands there in place of the master's own (a date, a page's number).
    fn text(&self, w: &Written, l: &Look, area: [f32; 4], instead: Option<String>) -> Text {
        let (ps, cs) = runs(w);
        let sheet = self.sheets.get(w.kind as usize).or(self.sheets.get(4));
        let level = |n: u16| sheet.and_then(|s| s.get(n as usize).or(s.last())).cloned().unwrap_or_default();
        let ruler = w.ruler.map(Ruler::read).unwrap_or_default();
        let langs = w.lang.map(|b| langs(b, self.file.right)).unwrap_or_default();
        let mut styles: Vec<((usize, u16, bool), Arc<Style>)> = Vec::new();
        let mut paras: Vec<Para> = Vec::new();
        let mut at = 0usize;
        let mut text: Vec<&str> = w.text.split('\r').collect();
        // (the last paragraph has no mark of its own; one empty line at the end is still there)
        if text.len() > 1 && text.last() == Some(&"") && w.style.is_none() {
            text.pop();
        }
        for t in text {
            let i = ps.iter().position(|p| p.0 > at).unwrap_or(ps.len().saturating_sub(1));
            let (n, own) = ps.get(i).map_or((0, Pf::default()), |p| (p.1, p.2.clone()));
            let base = level(n);
            let mut p = own.over(&base.0);
            if let Some((left, first)) = ruler.levels.get(n as usize) {
                p.left = left.or(p.left);
                p.first = first.or(p.first);
            }
            if ruler.tabs.is_some() {
                p.tabs = ruler.tabs.clone();
            }
            p.tab = ruler.tab.or(p.tab);
            let mut style = |at: usize| -> Arc<Style> {
                let i = cs.iter().position(|c| c.0 > at).unwrap_or(cs.len().saturating_sub(1));
                let right = langs.iter().find(|l| l.0 > at).map_or(self.file.right, |l| l.1);
                if let Some(s) = styles.iter().find(|s| s.0 == (i, n, right)) {
                    return s.1.clone();
                }
                let c = cs.get(i).map_or_else(Cf::default, |c| c.1.clone()).over(&base.1);
                let s = Arc::new(Style { right, ..self.style(&c, l) });
                styles.push(((i, n, right), s.clone()));
                s
            };
            let mut runs: Vec<Run> = Vec::new();
            let mut here = at;
            for c in t.chars() {
                let s = style(here);
                let put = |runs: &mut Vec<Run>, x: &str| match runs.last_mut() {
                    Some(r) if Arc::ptr_eq(&r.style, &s) => r.text.push_str(x),
                    _ => runs.push(Run { text: x.into(), style: s.clone() }),
                };
                let mark = w.marks.iter().find(|m| m.0 == here).map(|m| m.1);
                match (mark, c) {
                    (Some(_), _) if instead.is_some() => put(&mut runs, instead.as_deref().unwrap_or("")),
                    (Some(NUMBER_CHAR), _) => put(&mut runs, &self.number.to_string()),
                    (Some(_), _) => put(&mut runs, &self.footers.date_text),
                    (_, '\u{b}') => put(&mut runs, "\n"),
                    (_, c) => put(&mut runs, c.encode_utf8(&mut [0; 4])),
                }
                here += c.len_utf16();
            }
            let mark = style(here);
            at = here + 1;
            let space = |v: Option<i16>, usual: f32| match v {
                Some(v) if v >= 0 => Space::Part(v as f32 / 100.0),
                Some(v) => Space::Points(-pt(v as i32)),
                None => Space::Part(usual),
            };
            let first = runs.first().map_or(&mark, |r| &r.style).clone();
            let bullet = (p.bullet & 1 == 1).then(|| self.bullet(&p, &first, l)).flatten();
            let (left, start) = (pt(p.left.unwrap_or(0) as i32), pt(p.first.unwrap_or(0) as i32));
            paras.push(Para {
                runs,
                rtl: p.rtl == Some(true),
                align: match p.align.unwrap_or(0) {
                    1 => Align::Center,
                    2 => Align::Right,
                    3 => Align::Both,
                    4 | 5 => Align::Spread,
                    6 => Align::Stretched,
                    _ => Align::Left,
                },
                start: left,
                end: 0.0,
                indent: start - left,
                line: space(p.line, 1.0),
                before: space(p.before, 0.0),
                after: space(p.after, 0.0),
                bullet,
                tabs: p.tabs.iter().flatten().map(|t| (pt(t.0 as i32), [Align::Left, Align::Center, Align::Right, Align::Right][t.1.min(3) as usize])).collect(),
                tab: pt(p.tab.unwrap_or(576) as i32),
                mark,
            });
        }
        // (nobody asked for its height to be kept in the middle: titles are, on the master)
        let anchor = l.get(0x87).unwrap_or(0);
        let inset = |id: u16, usual: f32| l.get(id).map_or(usual, emu);
        Text {
            paras,
            area,
            inset: [inset(0x81, 7.2), inset(0x82, 3.6), inset(0x83, 7.2), inset(0x84, 3.6)],
            anchor: match anchor {
                1 | 4 => Anchor::Middle,
                2 | 5 | 7 | 9 => Anchor::Bottom,
                _ => Anchor::Top,
            },
            centered: matches!(anchor, 3 | 4 | 5 | 8 | 9),
            wrap: l.get(0x85) != Some(2),
            quarter: match l.get(0x88) {
                Some(1 | 3 | 5) => 1,
                Some(2) => 3,
                _ => 0,
            },
            turn: 0.0,
            columns: 1,
            gap: 0.0,
            scale: 1.0,
            tighter: 0.0,
            warp: false,
        }
    }

    fn font(&self, n: Option<u16>) -> Option<Arc<str>> {
        n.and_then(|n| self.file.fonts.get(n as usize)).cloned().filter(|n| !n.is_empty())
    }
    /// A colour of letters: one of the slide's eight by its number, or a value.
    fn ink(&self, c: u32) -> Option<Rgba> {
        let [r, g, b, n] = c.to_le_bytes();
        match n {
            0..=7 => Some(self.scheme[n as usize]),
            0xFE => Some(Rgba::new(r, g, b)),
            _ => None,
        }
    }
    fn style(&self, c: &Cf, _l: &Look) -> Style {
        let on = |b: u16| c.style & b != 0;
        let latin = self.font(c.font).unwrap_or_else(|| "Arial".into());
        // (letters with a shadow: two points down and to the right, blurred a little, as PowerPoint shows them now; grey on
        // something light, black on something dark, the slide's own colour for shadows on black)
        let shadow = on(16).then(|| Shadow { color: self.under(), blur: 3.0, dx: 2.12, dy: 2.12, scale: (1.0, 1.0), from: (0.0, 0.0) });
        Style {
            size: c.size.unwrap_or(18).clamp(1, 4000) as f32,
            bold: on(1),
            italic: on(2),
            underline: if on(4) { Underline::Single } else { Underline::None },
            fill: Paint::Color(c.color.and_then(|c| self.ink(c)).unwrap_or(self.scheme[1])),
            fx: Arc::new(Effects { shadow, ..Effects::default() }),
            complex: self.font(c.complex).unwrap_or_else(|| latin.clone()),
            east: "".into(),
            latin,
            raise: c.raise.unwrap_or(0) as f32 / 100.0,
            // (what PowerPoint gives all text of these files that has 12 points or more)
            kern: c.size.unwrap_or(18) >= 12,
            ..Style::default()
        }
    }
    /// The colour of letters' shadows.
    fn under(&self) -> Rgba {
        let back = match &self.back {
            Paint::Pict(p) => p.change.iter().find_map(|c| if let Change::Duotone(c, _) = c { Some(*c) } else { None }).unwrap_or(self.scheme[0]),
            p => p.color().unwrap_or(self.scheme[0]),
        };
        match 0.299 * back.r + 0.587 * back.g + 0.114 * back.b {
            l if l > 0.5 => Rgba::new(0xC0, 0xC0, 0xC0),
            l if l < 0.01 => self.scheme[2],
            _ => Rgba::BLACK,
        }
    }
    fn bullet(&self, p: &Pf, first: &Arc<Style>, _l: &Look) -> Option<Bullet> {
        let c = char::from_u32(p.mark.unwrap_or(0x2022) as u32)?;
        let mut s = (**first).clone();
        s.underline = Underline::None;
        if p.bullet & 2 != 0 {
            if let Some(f) = self.font(p.font) {
                (s.latin, s.complex, s.east) = (f.clone(), f.clone(), f);
            }
        }
        if p.bullet & 4 != 0 {
            if let Some(c) = p.color.and_then(|c| self.ink(c)) {
                s.fill = Paint::Color(c);
            }
        }
        if p.bullet & 8 != 0 {
            match p.size.unwrap_or(100) {
                v @ 25..=400 => s.size *= v as f32 / 100.0,
                v if v < 0 => s.size = -v as f32,
                _ => {}
            }
        }
        Some(Bullet { text: c.to_string(), style: Arc::new(s), picture: None })
    }

    /// WordArt: words made as large as their box.
    fn wordart(&self, t: &str, l: &Look, at: Place, fill: &Paint, line: &Option<Line>, fx: &Effects) -> Text {
        let on = |b: u32| l.yes(0xFF, b) == Some(true);
        let font: Arc<str> = l.data(0xC5).map(wide).filter(|f| !f.is_empty()).unwrap_or_else(|| "Arial".into()).into();
        let s = Arc::new(Style { size: l.get(0xC3).map_or(36.0, fixed).clamp(1.0, 4000.0), bold: on(5), italic: on(4), fill: fill.clone(), line: line.clone(), fx: Arc::new(fx.clone()), latin: font.clone(), complex: font, ..Style::default() });
        let align = match l.get(0xC2) {
            Some(2) => Align::Left,
            Some(3) => Align::Right,
            _ => Align::Center,
        };
        let paras = t.trim_end_matches(['\r', '\n']).split(['\r', '\n']).map(|x| Para {
            runs: vec![Run { text: x.into(), style: s.clone() }],
            rtl: x.chars().any(|c| matches!(c as u32, 0x0590..=0x08FF)),
            align,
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
        });
        Text { paras: paras.collect(), area: [0.0, 0.0, at.w, at.h], inset: [0.0; 4], anchor: Anchor::Top, centered: false, wrap: false, quarter: 0, turn: 0.0, columns: 1, gap: 0.0, scale: 1.0, tighter: 0.0, warp: true }
    }
}

/// A gradient that runs to its second colour by `at` of the way and back again; below 0 it begins with the second.
fn focused(s: &[(f32, Rgba)], at: f32) -> Vec<(f32, Rgba)> {
    let (to, back) = if at < 0.0 { (1.0 + at, true) } else { (at, false) };
    // (at 0 the whole of it runs the other way; -1: as it is)
    let there = |x: f32| if back { 1.0 - x } else { x };
    let mut out: Vec<(f32, Rgba)> = Vec::new();
    if to > 0.0 {
        out.extend(s.iter().map(|(p, c)| (there(*p) * to, *c)));
    }
    if to < 1.0 {
        out.extend(s.iter().map(|(p, c)| (1.0 - there(*p) * (1.0 - to), *c)));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// A shape on a slide or a master by its number.
fn find<'a>(r: Rec<'a>, id: u32) -> Option<Rec<'a>> {
    fn down<'a>(r: Rec<'a>, id: u32, deep: u32) -> Option<Rec<'a>> {
        r.all().find_map(|c| match c.kind {
            SHAPE if c.child(SHAPE_ATOM).and_then(|a| u32_at(a.body, 0)) == Some(id) => Some(c),
            GROUP if deep < 30 => down(c, id, deep + 1),
            _ => None,
        })
    }
    down(r.way(&[DRAWING, DRAWN])?, id, 0)
}

/// How far in each level's lines begin, when a box has that for itself.
#[derive(Default)]
struct Ruler {
    tab: Option<i16>,
    tabs: Option<Vec<(i16, u16)>>,
    /// (the lines, the first line)
    levels: [(Option<i16>, Option<i16>); 5],
}
impl Ruler {
    fn read(b: &[u8]) -> Ruler {
        let mut r = Ruler::default();
        let Some(m) = u32_at(b, 0) else { return r };
        let mut i = 4;
        let mut next = |on: bool| {
            if !on {
                return None;
            }
            i += 2;
            i16_at(b, i - 2)
        };
        next(m & 2 != 0);
        r.tab = next(m & 1 != 0);
        if m & 4 != 0 {
            let n = next(true).unwrap_or(0).max(0);
            r.tabs = Some((0..n).map_while(|_| Some((next(true)?, next(true)? as u16))).collect());
        }
        for l in 0..5 {
            r.levels[l] = (next(m >> (3 + l) & 1 == 1), next(m >> (8 + l) & 1 == 1));
        }
        r
    }
}

/// A shape a person drew: its points, and how to go from one to the next.
fn freeform(l: &Look, w: f32, h: f32) -> shapes::Shape {
    let whole = |outlines| shapes::Shape { outlines, words: [0.0, 0.0, w, h] };
    let Some(v) = l.data(0x145) else { return whole(Vec::new()) };
    let (n, size) = (u16_at(v, 0).unwrap_or(0) as usize, u16_at(v, 4).unwrap_or(0));
    let (x0, y0) = (l.get(0x140).map_or(0, |v| v as i32) as f32, l.get(0x141).map_or(0, |v| v as i32) as f32);
    let (x1, y1) = (l.get(0x142).map_or(21_600, |v| v as i32) as f32, l.get(0x143).map_or(21_600, |v| v as i32) as f32);
    let (kx, ky) = (w / (x1 - x0).abs().max(1.0), h / (y1 - y0).abs().max(1.0));
    let points: Vec<(f32, f32)> = (0..n)
        .map_while(|i| {
            let (x, y) = if size == 8 { (i32_at(v, 6 + i * 8)?, i32_at(v, 10 + i * 8)?) } else { (i16_at(v, 6 + i * 4)? as i32, i16_at(v, 8 + i * 4)? as i32) };
            Some(((x as f32 - x0) * kx, (y as f32 - y0) * ky))
        })
        .collect();
    let mut b = tiny_skia::PathBuilder::new();
    let mut p = points.iter().copied();
    match l.data(0x146) {
        None => {
            for (i, q) in p.enumerate() {
                if i == 0 { b.move_to(q.0, q.1) } else { b.line_to(q.0, q.1) }
            }
        }
        Some(s) => {
            for i in 0..u16_at(s, 0).unwrap_or(0) as usize {
                let Some(c) = u16_at(s, 6 + i * 2) else { break };
                let many = (c & 0x1FFF) as usize;
                match c >> 13 {
                    0 => {
                        for q in p.by_ref().take(many.max(1)) {
                            b.line_to(q.0, q.1);
                        }
                    }
                    1 => {
                        for _ in 0..many.max(1) {
                            if let (Some(a), Some(c), Some(q)) = (p.next(), p.next(), p.next()) {
                                b.cubic_to(a.0, a.1, c.0, c.1, q.0, q.1);
                            }
                        }
                    }
                    2 => {
                        if let Some(q) = p.next() {
                            b.move_to(q.0, q.1);
                        }
                    }
                    3 => b.close(),
                    _ => {}
                }
            }
        }
    }
    whole(b.finish().map(|path| Outline { path, fill: Shade::As, stroke: true }).into_iter().collect())
}

/// The numbers a person dragged on a shape, as the newer files count them (hundred-thousandths, not parts of 21,600).
fn drags(kind: u16, l: &Look, w: f32, h: f32) -> Vec<(String, f64)> {
    let get = |i: u16| l.all[0].iter().find(|p| p.0 == 0x147 + i).map(|p| p.1 as i32 as f64);
    if (0..8).all(|i| get(i).is_none()) {
        return Vec::new();
    }
    let small = w.min(h).max(0.01) as f64;
    let part = |v: f64| v / 21_600.0 * 100_000.0;
    let one = |v: f64| vec![("adj".to_string(), v)];
    let two = |a: f64, b: f64| vec![("adj1".to_string(), a), ("adj2".to_string(), b)];
    match kind {
        // a corner cut or rounded: of the shorter side
        2 | 10 | 11 | 21 | 23 | 176 => one(part(get(0).unwrap_or(5400.0))),
        5 => one(part(get(0).unwrap_or(10_800.0))),
        7..=9 => one(part(get(0).unwrap_or(5400.0)) * w as f64 / small),
        15 | 55 => one(part(21_600.0 - get(0).unwrap_or(16_200.0)) * w as f64 / small),
        13 => two(part(21_600.0 - 2.0 * get(1).unwrap_or(5400.0)), part(21_600.0 - get(0).unwrap_or(16_200.0)) * w as f64 / small),
        66 => two(part(21_600.0 - 2.0 * get(1).unwrap_or(5400.0)), part(get(0).unwrap_or(5400.0)) * w as f64 / small),
        67 => two(part(21_600.0 - 2.0 * get(1).unwrap_or(5400.0)), part(21_600.0 - get(0).unwrap_or(16_200.0)) * h as f64 / small),
        68 => two(part(21_600.0 - 2.0 * get(1).unwrap_or(5400.0)), part(get(0).unwrap_or(5400.0)) * h as f64 / small),
        61..=63 => two(part(get(0).unwrap_or(1350.0) - 10_800.0), part(get(1).unwrap_or(25_920.0) - 10_800.0)),
        _ => Vec::new(),
    }
}

/// The newer files' name for each of the older ones' numbers.
fn name(n: u16) -> &'static str {
    const FIRST: [&str; 136] = [
        "rect", "rect", "roundRect", "ellipse", "diamond", "triangle", "rtTriangle", "parallelogram", "trapezoid", "hexagon", "octagon", "plus", "star5", "rightArrow", "rightArrow", "homePlate", "cube", "wedgeRoundRectCallout", "star16",
        "arc", "line", "plaque", "can", "donut", "rect", "rect", "rect", "rect", "rect", "rect", "rect", "rect", "straightConnector1", "bentConnector2", "bentConnector3", "bentConnector4", "bentConnector5", "curvedConnector2",
        "curvedConnector3", "curvedConnector4", "curvedConnector5", "borderCallout1", "borderCallout2", "borderCallout3", "borderCallout1", "borderCallout2", "borderCallout3", "borderCallout1", "borderCallout2", "borderCallout3",
        "accentBorderCallout1", "accentBorderCallout2", "accentBorderCallout3", "ribbon", "ribbon2", "chevron", "pentagon", "noSmoking", "star8", "star16", "star32", "wedgeRectCallout", "wedgeRoundRectCallout", "wedgeEllipseCallout",
        "wave", "foldedCorner", "leftArrow", "downArrow", "upArrow", "leftRightArrow", "upDownArrow", "irregularSeal1", "irregularSeal2", "lightningBolt", "heart", "rect", "quadArrow", "leftArrowCallout", "rightArrowCallout",
        "upArrowCallout", "downArrowCallout", "leftRightArrowCallout", "upDownArrowCallout", "quadArrowCallout", "bevel", "leftBracket", "rightBracket", "leftBrace", "rightBrace", "leftUpArrow", "bentUpArrow", "bentArrow", "star24",
        "stripedRightArrow", "notchedRightArrow", "blockArc", "smileyFace", "verticalScroll", "horizontalScroll", "circularArrow", "circularArrow", "uturnArrow", "curvedRightArrow", "curvedLeftArrow", "curvedUpArrow", "curvedDownArrow",
        "cloudCallout", "ellipseRibbon", "ellipseRibbon2", "flowChartProcess", "flowChartDecision", "flowChartInputOutput", "flowChartPredefinedProcess", "flowChartInternalStorage", "flowChartDocument", "flowChartMultidocument",
        "flowChartTerminator", "flowChartPreparation", "flowChartManualInput", "flowChartManualOperation", "flowChartConnector", "flowChartPunchedCard", "flowChartPunchedTape", "flowChartSummingJunction", "flowChartOr",
        "flowChartCollate", "flowChartSort", "flowChartExtract", "flowChartMerge", "flowChartOfflineStorage", "flowChartOnlineStorage", "flowChartMagneticTape", "flowChartMagneticDisk", "flowChartMagneticDrum", "flowChartDisplay",
        "flowChartDelay",
    ];
    match n {
        0..=135 => FIRST[n as usize],
        176 => "flowChartAlternateProcess",
        177 => "flowChartOffpageConnector",
        182 => "leftRightUpArrow",
        183 => "sun",
        184 => "moon",
        185 => "bracketPair",
        186 => "bracePair",
        187 => "star4",
        188 => "doubleWave",
        189..=200 => "bevel",
        _ => "rect",
    }
}

//! Presentations made up for the tests: a zip file written by hand and the few parts PowerPoint itself would not do without.
#![allow(dead_code)]
use std::io::Write;
use std::path::PathBuf;

/// A zip file of these parts (packed).
pub fn zip(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, data) in parts {
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(data).unwrap();
        let packed = e.finish().unwrap();
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let at = out.len() as u32;
        let mut same = Vec::new();
        same.extend(20u16.to_le_bytes());
        same.extend(0x0800u16.to_le_bytes());
        same.extend(8u16.to_le_bytes());
        same.extend([0u8; 4]);
        same.extend(crc.sum().to_le_bytes());
        same.extend((packed.len() as u32).to_le_bytes());
        same.extend((data.len() as u32).to_le_bytes());
        same.extend((name.len() as u16).to_le_bytes());
        same.extend(0u16.to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&same);
        out.extend(name.as_bytes());
        out.extend(&packed);
        list.extend(b"PK\x01\x02\x14\x00");
        list.extend(&same);
        list.extend([0u8; 10]);
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend((parts.len() as u16).to_le_bytes());
    out.extend((parts.len() as u16).to_le_bytes());
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

pub const SPACES: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A presentation of 960 by 540 points: `master` and `layout` are what stands in their p:cSld, `slides` in theirs.
#[derive(Default)]
pub struct Made {
    pub master: String,
    pub layout: String,
    pub slides: Vec<String>,
    /// after the slide's p:cSld, and the attributes of p:sld
    pub own: String,
    /// other parts, and the links to them from every slide ("rId9", kind, path in ppt/)
    pub parts: Vec<(String, Vec<u8>)>,
    pub links: Vec<(String, String, String)>,
    pub styles: String,
}
impl Made {
    pub fn bytes(&self) -> Vec<u8> {
        let part = |s: &str| format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>{s}"#).into_bytes();
        let rels = |l: &[(String, String, String)]| part(&format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#, l.iter().map(|(i, k, t)| format!(r#"<Relationship Id="{i}" Type="{REL}/{k}" Target="{t}"/>"#)).collect::<String>()));
        let s = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        let tree = |x: &str| if x.contains("<p:spTree") { x.to_string() } else { format!("<p:spTree><p:nvGrpSpPr/><p:grpSpPr/>{x}</p:spTree>") };
        let mut all: Vec<(String, Vec<u8>)> = Vec::new();
        all.push(("_rels/.rels".into(), rels(&[s("rId1", "officeDocument", "ppt/presentation.xml")])));
        let ids: String = (0..self.slides.len()).map(|i| format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 256 + i, 10 + i)).collect();
        all.push(("ppt/presentation.xml".into(), part(&format!(r#"<p:presentation {SPACES}><p:sldMasterIdLst><p:sldMasterId r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/><p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="1800"/></a:lvl1pPr><a:lvl3pPr><a:defRPr sz="3600"/></a:lvl3pPr></p:defaultTextStyle></p:presentation>"#))));
        let mut show = vec![s("rId1", "slideMaster", "slideMasters/slideMaster1.xml"), s("rId2", "theme", "theme/theme1.xml")];
        show.extend((0..self.slides.len()).map(|i| s(&format!("rId{}", 10 + i), "slide", &format!("slides/slide{}.xml", i + 1))));
        all.push(("ppt/_rels/presentation.xml.rels".into(), rels(&show)));
        all.push(("ppt/theme/theme1.xml".into(), part(THEME)));
        let back = |x: &str| if x.contains("<p:bg>") { String::new() } else { r#"<p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill></p:bgPr></p:bg>"#.to_string() };
        let styles = if self.styles.is_empty() { r#"<p:titleStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="4400"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mj-lt"/><a:cs typeface="+mj-cs"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:defRPr sz="2800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/><a:cs typeface="+mn-cs"/></a:defRPr></a:lvl1pPr></p:bodyStyle><p:otherStyle/>"# } else { &self.styles };
        all.push(("ppt/slideMasters/slideMaster1.xml".into(), part(&format!(r#"<p:sldMaster {SPACES}><p:cSld>{}{}</p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:txStyles>{styles}</p:txStyles></p:sldMaster>"#, back(&self.master), self.split(&self.master, &tree)))));
        all.push(("ppt/slideMasters/_rels/slideMaster1.xml.rels".into(), rels(&[s("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"), s("rId2", "theme", "../theme/theme1.xml")])));
        all.push(("ppt/slideLayouts/slideLayout1.xml".into(), part(&format!(r#"<p:sldLayout {SPACES}><p:cSld>{}</p:cSld></p:sldLayout>"#, self.split(&self.layout, &tree)))));
        all.push(("ppt/slideLayouts/_rels/slideLayout1.xml.rels".into(), rels(&[s("rId1", "slideMaster", "../slideMasters/slideMaster1.xml")])));
        for (i, x) in self.slides.iter().enumerate() {
            let (attrs, x) = x.strip_prefix('[').and_then(|x| x.split_once(']')).unwrap_or(("", x));
            all.push((format!("ppt/slides/slide{}.xml", i + 1), part(&format!(r#"<p:sld {SPACES} {attrs}><p:cSld>{}</p:cSld>{}</p:sld>"#, self.split(x, &tree), self.own))));
            let mut l = vec![s("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml")];
            l.extend(self.links.iter().map(|(a, b, c)| s(a, b, &format!("../{c}"))));
            all.push((format!("ppt/slides/_rels/slide{}.xml.rels", i + 1), rels(&l)));
        }
        all.extend(self.parts.iter().map(|(n, d)| (format!("ppt/{n}"), d.clone())));
        let refs: Vec<(&str, &[u8])> = all.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
        zip(&refs)
    }
    /// (what is behind stands before the shapes)
    fn split(&self, x: &str, tree: &dyn Fn(&str) -> String) -> String {
        match x.find("</p:bg>") {
            Some(i) => format!("{}{}", &x[..i + 7], tree(&x[i + 7..])),
            None => tree(x),
        }
    }
    pub fn file(&self, name: &str) -> File {
        file(name, &self.bytes())
    }
}

/// A file that is gone after the test.
pub struct File(pub PathBuf);
impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
pub fn file(name: &str, b: &[u8]) -> File {
    let p = std::env::temp_dir().join(format!("aca-decks-{}-{name}", std::process::id()));
    std::fs::write(&p, b).unwrap();
    File(p)
}

/// A box with words: where (points), what is in its a:bodyPr element, its paragraphs.
pub fn words(x: f32, y: f32, w: f32, h: f32, body: &str, paras: &str) -> String {
    let e = |v: f32| (v * 12700.0) as i64;
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody>{body}<a:lstStyle/>{paras}</p:txBody></p:sp>"#,
        e(x), e(y), e(w), e(h)
    )
}
/// A shape: where, its kind, what is in its p:spPr after the shape.
pub fn shape(x: f32, y: f32, w: f32, h: f32, kind: &str, how: &str) -> String {
    let e = |v: f32| (v * 12700.0) as i64;
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="S"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="{kind}"><a:avLst/></a:prstGeom>{how}</p:spPr></p:sp>"#,
        e(x), e(y), e(w), e(h)
    )
}

const THEME: &str = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="T"><a:themeElements><a:clrScheme name="C"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="203040"/></a:dk2><a:lt2><a:srgbClr val="E0E0E0"/></a:lt2><a:accent1><a:srgbClr val="4472C4"/></a:accent1><a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3><a:accent4><a:srgbClr val="FFC000"/></a:accent4><a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme><a:fontScheme name="F"><a:majorFont><a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Arab" typeface="Times New Roman"/></a:majorFont><a:minorFont><a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Arab" typeface="Arial"/></a:minorFont></a:fontScheme><a:fmtScheme name="S"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;

// ------------------------------------------------------------------------------------- PowerPoint 97's kind of file

/// A compound file with these streams at its top.
pub fn ole(streams: &[(&str, &[u8])]) -> Vec<u8> {
    const FREE: u32 = 0xFFFF_FFFF;
    const END: u32 = 0xFFFF_FFFE;
    // every stream is made longer than 4096 bytes, so that none is a small one; its own length is kept
    let mut pieces: Vec<Vec<u8>> = Vec::new();
    let mut table: Vec<u32> = Vec::new();
    let mut put = |b: &[u8]| {
        let first = pieces.len() as u32;
        let n = b.len().div_ceil(512).max(1);
        for i in 0..n {
            let mut p = b.get(i * 512..((i + 1) * 512).min(b.len())).unwrap_or(&[]).to_vec();
            p.resize(512, 0);
            pieces.push(p);
            table.push(if i + 1 == n { END } else { first + i as u32 + 1 });
        }
        first
    };
    let mut list: Vec<u8> = Vec::new();
    let mut entry = |name: &str, kind: u8, right: u32, child: u32, first: u32, size: u32| {
        let mut e = vec![0u8; 128];
        for (i, c) in name.encode_utf16().enumerate() {
            e[i * 2..i * 2 + 2].copy_from_slice(&c.to_le_bytes());
        }
        e[64..66].copy_from_slice(&((name.encode_utf16().count() as u16 + 1) * 2).to_le_bytes());
        (e[66], e[67]) = (kind, 1);
        for (at, v) in [(68, FREE), (72, right), (76, child), (116, first), (120, size)] {
            e[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        list.extend(e);
    };
    entry("Root Entry", 5, FREE, 1, END, 0);
    for (i, (name, b)) in streams.iter().enumerate() {
        let mut b = b.to_vec();
        b.resize(b.len().max(4096), 0);
        let first = put(&b);
        entry(name, 2, if i + 1 < streams.len() { i as u32 + 2 } else { FREE }, FREE, first, b.len() as u32);
    }
    let first = put(&list);
    let n = (pieces.len() + 1).div_ceil(128).max(1);
    let n = (pieces.len() + n).div_ceil(128);
    let at = pieces.len() as u32;
    table.extend(std::iter::repeat_n(0xFFFF_FFFD, n));
    table.resize(n * 128, FREE);
    let mut out = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    out.resize(24, 0);
    for v in [0x3Eu16, 3, 0xFFFE, 9, 6] {
        out.extend(v.to_le_bytes());
    }
    out.resize(44, 0);
    for v in [n as u32, first, 0, 4096, END, 0, END, 0] {
        out.extend(v.to_le_bytes());
    }
    for i in 0..109 {
        out.extend(if i < n { at + i as u32 } else { FREE }.to_le_bytes());
    }
    pieces.iter().for_each(|p| out.extend(p));
    table.iter().for_each(|t| out.extend(t.to_le_bytes()));
    out
}

/// A record of PowerPoint's: its kind, its own small number, what is in it. (`holds`: other records.)
pub fn rec(kind: u16, own: u16, holds: bool, body: &[u8]) -> Vec<u8> {
    let mut o = (own << 4 | if holds { 15 } else { 0 }).to_le_bytes().to_vec();
    o.extend(kind.to_le_bytes());
    o.extend((body.len() as u32).to_le_bytes());
    o.extend(body);
    o
}
pub fn u16s(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_le_bytes()).collect()
}
pub fn u32s(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_le_bytes()).collect()
}
/// A shape's properties: number and value.
pub fn props(p: &[(u16, u32)]) -> Vec<u8> {
    let b: Vec<u8> = p.iter().flat_map(|(i, v)| [i.to_le_bytes().to_vec(), v.to_le_bytes().to_vec()].concat()).collect();
    rec(0xF00B, p.len() as u16, false, &b)
}
/// A shape: its kind, where (points: left, top, right, bottom), its properties, its words.
pub fn old_shape(kind: u16, at: [i16; 4], p: &[(u16, u32)], more: &[u8]) -> Vec<u8> {
    let e = |v: i16| (v * 8) as u16;
    let all = [rec(0xF00A, kind, false, &u32s(&[1025, 0xA00])), props(p), rec(0xF010, 0, false, &u16s(&[e(at[1]), e(at[0]), e(at[2]), e(at[3])])), more.to_vec()].concat();
    rec(0xF004, 0, true, &all)
}
/// Words: their kind (0: a title, 1: a body, 4: any), the letters, how they look.
pub fn old_words(kind: u32, text: &str, style: &[u8]) -> Vec<u8> {
    let mut o = rec(0x0F9F, 0, false, &u32s(&[kind]));
    o.extend(rec(0x0FA0, 0, false, &u16s(&text.encode_utf16().collect::<Vec<_>>())));
    if !style.is_empty() {
        o.extend(rec(0x0FA1, 0, false, style));
    }
    o
}
/// One look for all of a text: the paragraph's mask and values, the letters' mask and values.
pub fn old_style(text: &str, para: (u32, &[u16]), letters: (u32, &[u16])) -> Vec<u8> {
    let n = text.encode_utf16().count() as u32 + 1;
    [u32s(&[n]), u16s(&[0]), u32s(&[para.0]), u16s(para.1), u32s(&[n, letters.0]), u16s(letters.1)].concat()
}

/// An old presentation of 720 by 540 points. Each slide: its shapes, what is behind it, the words of its placeholders.
pub struct Old {
    pub slides: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)>,
    /// the master's own shapes
    pub master: Vec<u8>,
    pub key: u32,
}
impl Old {
    pub fn bytes(&self) -> Vec<u8> {
        let colors = rec(0x07F0, 1, false, &[0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0x80, 0x80, 0x80, 0, 0, 0, 0x80, 0, 0xBB, 0xE0, 0xE3, 0, 0x33, 0x33, 0x99, 0, 0, 0x99, 0x99, 0, 0x99, 0xCC, 0, 0]);
        let page = |kind: u16, atom: Vec<u8>, shapes: &[u8], back: &[u8], styles: &[u8]| {
            let first = rec(0xF004, 0, true, &[rec(0xF009, 0, false, &[0; 16]), rec(0xF00A, 0, false, &u32s(&[1024, 5]))].concat());
            let back = rec(0xF004, 0, true, &[rec(0xF00A, 1, false, &u32s(&[1026, 0xC00])), back.to_vec()].concat());
            let group = rec(0xF003, 0, true, &[first, shapes.to_vec()].concat());
            let drawn = rec(0x040C, 0, true, &rec(0xF002, 0, true, &[rec(0xF008, 1, false, &u32s(&[3, 1026])), group, back].concat()));
            rec(kind, 0, true, &[rec(0x03EF, 0, false, &atom), styles.to_vec(), drawn, colors.clone()].concat())
        };
        // titles: 44 points, in the middle, the fourth colour; other words 18 points
        let style = |kind: u16, align: u16, size: u16, color: u8| rec(0x0FA3, kind, false, &[u16s(&[1]), u32s(&[0x800]), u16s(&[align]), u32s(&[0x0067_0000]), u16s(&[0, 0, 0, size]), vec![0, 0, 0, color]].concat());
        let styles = [style(0, 1, 44, 3), style(1, 0, 32, 1)].concat();
        let atom = |master: u32| [u32s(&[0, 0, 0, master, 0]), u16s(&[7, 0])].concat();
        let mut doc: Vec<u8> = Vec::new();
        let mut places: Vec<u32> = vec![0];
        let mut put = |doc: &mut Vec<u8>, b: Vec<u8>| {
            places.push(doc.len() as u32);
            doc.extend(b);
        };
        put(&mut doc, page(0x03F8, [u32s(&[0, 0, 0, 0, 0]), u16s(&[0, 0])].concat(), &self.master, &props(&[(0x181, 0x0800_0000), (0x1BF, 0x0010_0010)]), &styles));
        for (shapes, back, _) in &self.slides {
            // (without a background of its own it has the master's)
            let a = [u32s(&[0, 0, 0, 0x8000_0001, 0]), u16s(&[if back.is_empty() { 7 } else { 3 }, 0])].concat();
            put(&mut doc, page(0x03EE, a, shapes, back, &[]));
        }
        let _ = atom;
        let persist = |id: u32, name: u32| rec(0x03F3, 0, false, &u32s(&[id, 0, 0, name, 0]));
        let list: Vec<u8> = self.slides.iter().enumerate().flat_map(|(i, s)| [persist(2 + i as u32, 256 + i as u32), s.2.clone()].concat()).collect();
        let mut face = u16s(&"Arial".encode_utf16().collect::<Vec<_>>());
        face.resize(68, 0);
        let env = rec(0x03F2, 0, true, &[rec(0x07D5, 0, true, &rec(0x0FB7, 0, false, &face)), style(4, 0, 18, 1)].concat());
        let top = rec(0x03E8, 0, true, &[rec(0x03E9, 0, false, &[u32s(&[5760, 4320, 4320, 5760, 5, 10, 0, 0]), u16s(&[1, 0]), vec![0; 4]].concat()), env, rec(0x0FF0, 1, true, &persist(1, 0x8000_0001)), rec(0x0FF0, 0, true, &list)].concat());
        let top_id = 2 + self.slides.len() as u32;
        put(&mut doc, top);
        let at = doc.len() as u32;
        let n = places.len() as u32 - 1;
        doc.extend(rec(0x1772, 0, false, &[u32s(&[n << 20 | 1]), u32s(&places[1..])].concat()));
        let edit = doc.len() as u32;
        doc.extend(rec(0x0FF5, 0, false, &u32s(&[256, 0, 0, at, top_id, top_id + 1, 0])));
        let user = rec(0x0FF6, 0, false, &u32s(&[20, self.key, edit, 0, 0]));
        ole(&[("Current User", &user), ("PowerPoint Document", &doc)])
    }
}

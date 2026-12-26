//! PowerPoint's own files (.pptx and its kin): a zip of XML parts. A slide says little by itself: where a title stands, how
//! large its letters are and what is behind it come from its layout, that one's master and the theme. The slides are read
//! again for each picture (it takes less than a thousandth of a second); the masters, layouts and themes, which are shared,
//! are kept.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::Slide;
use crate::color::{Colors, MAPPED, THEME, USUAL, angle, part};
use crate::scene::*;
use crate::shapes;
use crate::xml::{El, Xml};
use crate::zip::Zip;

pub struct Pptx {
    pub zip: Zip,
    pub size: (f32, f32),
    /// the slides' parts, and their number as a person counts them
    slides: Vec<usize>,
    first: i64,
    /// what the slides share, once read
    shared: Mutex<HashMap<String, Option<Arc<Part>>>>,
    show: Arc<Part>,
}

/// One part of the file: its XML, and the other parts it names.
pub struct Part {
    xml: Xml,
    links: Vec<Link>,
}
struct Link {
    id: String,
    /// "slideLayout", "image", ...: the end of the kind's long name
    kind: String,
    to: String,
}
impl Part {
    fn link(&self, id: &str) -> Option<&str> {
        self.links.iter().find(|l| l.id == id).map(|l| l.to.as_str())
    }
    fn kind(&self, kind: &str) -> Option<&str> {
        self.links.iter().find(|l| l.kind == kind).map(|l| l.to.as_str())
    }
    fn root(&self) -> El<'_> {
        self.xml.root()
    }
}

/// "../media/image1.png" as it is seen from "ppt/slides/slide1.xml"
fn from(path: &str, to: &str) -> String {
    if let Some(t) = to.strip_prefix('/') {
        return t.into();
    }
    let mut at: Vec<&str> = path.split('/').collect();
    at.pop();
    for p in to.split('/') {
        match p {
            ".." => {
                at.pop();
            }
            "." | "" => {}
            p => at.push(p),
        }
    }
    at.join("/")
}
fn read(zip: &Zip, path: &str) -> Option<Part> {
    let xml = Xml::read(zip.text(zip.find(path)?)?)?;
    let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
    let of = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
    let mut links = Vec::new();
    if let Some(x) = zip.find(&of).and_then(|i| zip.text(i)).and_then(Xml::read) {
        for r in x.root().every("Relationship") {
            let (Some(id), Some(kind), Some(to)) = (r.attr("Id"), r.attr("Type"), r.attr("Target")) else { continue };
            let to = if r.attr("TargetMode") == Some("External") { to.to_string() } else { from(path, to) };
            links.push(Link { id: id.into(), kind: kind.rsplit('/').next().unwrap_or("").into(), to });
        }
    }
    Some(Part { xml, links })
}

/// The file's own lengths: 12,700 to a point.
fn emu(e: El, name: &str) -> Option<f32> {
    let v = e.attr(name)?.trim();
    // (some programs write "12pt")
    let (n, k) = match v.get(v.len().saturating_sub(2)..) {
        Some("pt") => (&v[..v.len() - 2], 1.0),
        Some("in") => (&v[..v.len() - 2], 72.0),
        Some("cm") => (&v[..v.len() - 2], 72.0 / 2.54),
        Some("mm") => (&v[..v.len() - 2], 72.0 / 25.4),
        _ => (v, 1.0 / 12_700.0),
    };
    n.parse::<f64>().ok().map(|n| (n * k as f64) as f32).filter(|v| v.is_finite() && v.abs() < 1e6)
}

impl Pptx {
    pub fn open(zip: Zip) -> Option<(Pptx, Vec<Slide>)> {
        let path = {
            let root = zip.find("_rels/.rels").and_then(|i| zip.text(i)).and_then(Xml::read);
            let named = root.and_then(|x| x.root().every("Relationship").find(|r| r.attr("Type").is_some_and(|t| t.ends_with("/officeDocument"))).and_then(|r| r.attr("Target").map(|t| from("", t))));
            named.filter(|p| zip.find(p).is_some()).or_else(|| Some("ppt/presentation.xml".to_string()).filter(|p| zip.find(p).is_some()))?
        };
        let show = read(&zip, &path)?;
        let r = show.root();
        if !r.is("presentation") {
            return None;
        }
        let size = r.child("sldSz").and_then(|s| Some((emu(s, "cx")?, emu(s, "cy")?))).filter(|s| s.0 >= 1.0 && s.1 >= 1.0).unwrap_or((720.0, 540.0));
        let first = r.attr("firstSlideNum").and_then(|v| v.parse().ok()).unwrap_or(1);
        let slides: Vec<usize> = r.child("sldIdLst").into_iter().flat_map(|l| l.every("sldId")).filter_map(|s| zip.find(show.link(s.rel("id")?)?)).collect();
        let deck = Pptx { zip, size, slides, first, shared: Mutex::default(), show: Arc::new(show) };
        let words = deck.words();
        Some((deck, words))
    }

    /// The words of all slides, a few at a time beside each other when there are many.
    fn words(&self) -> Vec<Slide> {
        let n = self.slides.len();
        let threads = (n / 24 + 1).min(std::thread::available_parallelism().map_or(1, |n| n.get())).min(6);
        let one = |i: usize| self.zip.text(self.slides[i]).and_then(Xml::read).map_or_else(Slide::default, |x| words(x.root()));
        if threads < 2 {
            return (0..n).map(one).collect();
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let mut out: Vec<Slide> = (0..n).map(|_| Slide::default()).collect();
        let done: Vec<(usize, Slide)> = std::thread::scope(|s| {
            let all: Vec<_> = (0..threads)
                .map(|_| {
                    s.spawn(|| {
                        let mut v = Vec::new();
                        loop {
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if i >= n {
                                return v;
                            }
                            v.push((i, one(i)));
                        }
                    })
                })
                .collect();
            all.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
        });
        done.into_iter().for_each(|(i, s)| out[i] = s);
        out
    }

    /// A part the slides share, read once.
    fn shared(&self, path: &str) -> Option<Arc<Part>> {
        let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = s.get(path) {
            return p.clone();
        }
        let p = read(&self.zip, path).map(Arc::new);
        s.insert(path.into(), p.clone());
        p
    }

    pub fn scene(&self, n: usize) -> Option<Scene> {
        let slide = read(&self.zip, self.zip.name(*self.slides.get(n)?))?;
        let layout = slide.kind("slideLayout").and_then(|p| self.shared(p));
        let master = layout.as_ref().and_then(|l| l.kind("slideMaster")).or_else(|| slide.kind("slideMaster")).and_then(|p| self.shared(p));
        let theme = master.as_ref().and_then(|m| m.kind("theme")).or_else(|| self.show.kind("theme")).and_then(|p| self.shared(p));
        let theme = Theme::new(theme);
        let mut colors = Colors { theme: theme.colors, map: USUAL, own: None };
        if let Some(m) = master.as_ref().and_then(|m| m.root().child("clrMap")) {
            mapped(&mut colors, m);
        }
        for p in [layout.as_deref(), Some(&slide)].into_iter().flatten() {
            if let Some(m) = p.root().at(&["clrMapOvr", "overrideClrMapping"]) {
                mapped(&mut colors, m);
            }
        }
        let arts: Vec<(String, Arc<Part>)> = [Some(&slide), layout.as_deref(), master.as_deref()]
            .into_iter()
            .flatten()
            .flat_map(|p| &p.links)
            .filter(|l| matches!(l.kind.as_str(), "diagramData" | "diagramDrawing"))
            .filter_map(|l| Some((l.to.clone(), self.shared(&l.to)?)))
            .collect();
        let mut b = Build { arts: &arts, deck: self, layout: layout.as_deref(), master: master.as_deref(), theme: &theme, colors, number: self.first + n as i64, items: Vec::new() };
        let chain: Vec<&Part> = [Some(&slide), layout.as_deref(), master.as_deref()].into_iter().flatten().collect();
        let back = chain.iter().find_map(|p| Some(b.back(p.root().at(&["cSld", "bg"])?, p))).unwrap_or(Paint::Color(Rgba::WHITE));
        // what the master and the layout show themselves, unless the slide hides it
        let shows = |p: &Part| p.root().yes("showMasterSp") != Some(false);
        if shows(&slide) {
            if let Some(m) = b.master.filter(|_| b.layout.is_none_or(shows)) {
                b.tree(m, false);
            }
            if let Some(l) = b.layout {
                b.tree(l, false);
            }
        }
        b.tree(&slide, true);
        let items = b.items;
        Some(Scene { w: self.size.0, h: self.size.1, back, items })
    }
}

fn mapped(c: &mut Colors, m: El) {
    for (i, n) in MAPPED.iter().enumerate() {
        if let Some(t) = m.attr(n).and_then(|v| THEME.iter().position(|t| *t == v)) {
            c.map[i] = t as u8;
        }
    }
}

/// A slide's title and its words, for the list and for finding it.
fn words(r: El) -> Slide {
    fn body(t: El, out: &mut String) {
        for p in t.every("p") {
            let mut line = String::new();
            for r in p.all() {
                match r.name() {
                    "r" | "fld" => line.extend(r.child("t").map(|t| t.text().into_owned())),
                    "br" => line.push('\n'),
                    _ => {}
                }
            }
            if !line.trim().is_empty() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(line.trim());
            }
        }
    }
    fn tree(e: El, s: &mut Slide, deep: u32) {
        for c in e.all() {
            match c.name() {
                "sp" => {
                    let ph = c.at(&["nvSpPr", "nvPr", "ph"]).map(|p| p.attr("type").unwrap_or("body"));
                    let Some(t) = c.child("txBody") else { continue };
                    match ph {
                        Some("dt" | "ftr" | "sldNum" | "hdr") => {}
                        Some("title" | "ctrTitle") if s.title.is_empty() => {
                            body(t, &mut s.title);
                            s.title = s.title.replace('\n', " ");
                            body(t, &mut s.text);
                        }
                        _ => body(t, &mut s.text),
                    }
                }
                "txBody" => body(c, &mut s.text),
                "Fallback" if e.child("Choice").is_some() => {}
                _ if deep < 40 => tree(c, s, deep + 1),
                _ => {}
            }
        }
    }
    let mut s = Slide { hidden: r.yes("show") == Some(false), ..Slide::default() };
    if let Some(t) = r.at(&["cSld", "spTree"]) {
        tree(t, &mut s, 0);
    }
    s
}

/// The theme: its colours, its two sets of fonts, and the fills and lines shapes name by a number.
struct Theme {
    part: Option<Arc<Part>>,
    colors: [Rgba; 12],
    /// for titles and for the rest: Latin, East Asian, Arabic
    major: [Arc<str>; 3],
    minor: [Arc<str>; 3],
}
impl Theme {
    fn new(part: Option<Arc<Part>>) -> Theme {
        let usual = Colors::default();
        let mut t = Theme { part: part.clone(), colors: usual.theme, major: ["Calibri Light".into(), "".into(), "Times New Roman".into()], minor: ["Calibri".into(), "".into(), "Arial".into()] };
        let Some(e) = part.as_ref().and_then(|p| p.root().child("themeElements")) else { return t };
        if let Some(c) = e.child("clrScheme") {
            for (i, n) in THEME.iter().enumerate() {
                if let Some(v) = c.child(n).and_then(|c| usual.first(c)) {
                    t.colors[i] = v;
                }
            }
        }
        for (set, name) in [(&mut t.major, "majorFont"), (&mut t.minor, "minorFont")] {
            let Some(f) = e.at(&["fontScheme", name]) else { continue };
            let face = |n: &str| f.child(n).and_then(|x| Some(crate::fonts::named(x.attr("typeface")?, letters_of(x)))).unwrap_or_else(|| "".into());
            // (no Arabic letters named: those the theme has for the script)
            let arabic = Some(face("cs")).filter(|c| !c.is_empty()).or_else(|| f.every("font").find(|x| x.attr("script") == Some("Arab")).and_then(|x| x.attr("typeface")).map(|t| crate::fonts::named(t, Some(178))));
            if !face("latin").is_empty() {
                set[0] = face("latin");
            }
            set[1] = face("ea");
            set[2] = arabic.unwrap_or_else(|| set[2].clone());
        }
        t
    }
    fn style(&self, list: &str, n: usize) -> Option<El<'_>> {
        self.part.as_ref()?.root().at(&["themeElements", "fmtScheme", list])?.all().nth(n)
    }
}

/// a:xfrm
fn place(x: El) -> Option<Place> {
    let (o, e) = (x.child("off")?, x.child("ext")?);
    Some(Place { x: emu(o, "x")?, y: emu(o, "y")?, w: emu(e, "cx")?.max(0.0), h: emu(e, "cy")?.max(0.0), turn: angle(x.attr("rot")), flip_h: x.yes("flipH") == Some(true), flip_v: x.yes("flipV") == Some(true) })
}

/// The same box on the slide, its layout and its master: what one does not say, the next does.
type Chain<'a> = Vec<(El<'a>, &'a Part)>;

struct Build<'a> {
    deck: &'a Pptx,
    layout: Option<&'a Part>,
    master: Option<&'a Part>,
    theme: &'a Theme,
    colors: Colors,
    number: i64,
    /// the parts of its SmartArt, by their paths
    arts: &'a [(String, Arc<Part>)],
    items: Vec<Item>,
}

/// Languages that are written from the right: "ar-EG".
fn from_the_right(lang: &str) -> bool {
    matches!(lang.split('-').next().unwrap_or("").to_ascii_lowercase().as_str(), "ar" | "arc" | "he" | "iw" | "fa" | "ur" | "ps" | "prs" | "sd" | "syr" | "ug" | "yi" | "dv" | "ku" | "ckb")
}
/// Which letters a font says it is for: 178 is Arabic (written -78).
fn letters_of(e: El) -> Option<u8> {
    e.attr("charset")?.trim().parse::<i32>().ok().map(|v| v.rem_euclid(256) as u8)
}

impl<'a> Build<'a> {
    fn back(&self, bg: El, p: &Part) -> Paint {
        if let Some(f) = bg.child("bgPr") {
            return self.paint(f, p, &self.colors, None).unwrap_or_default();
        }
        let Some(r) = bg.child("bgRef") else { return Paint::Color(Rgba::WHITE) };
        self.named(r).unwrap_or_else(|| self.colors.first(r).map_or(Paint::Color(Rgba::WHITE), Paint::Color))
    }
    /// A fill of the theme's by its number (fillRef, bgRef), in the colour given with it.
    fn named(&self, r: El) -> Option<Paint> {
        let n = r.attr("idx")?.parse::<usize>().ok()?;
        let own = self.colors.with(self.colors.first(r));
        let e = match n {
            0 | 1000 => return Some(Paint::None),
            1..1000 => self.theme.style("fillStyleLst", n - 1),
            _ => self.theme.style("bgFillStyleLst", n - 1001),
        }?;
        self.fill(e, self.theme.part.as_deref()?, &own, None)
    }

    fn tree(&mut self, p: &'a Part, slide: bool) {
        if let Some(t) = p.root().at(&["cSld", "spTree"]) {
            self.inside(t, p, slide, &[], None, 0);
        }
    }
    fn inside(&mut self, t: El<'a>, p: &'a Part, slide: bool, groups: &[Group], fill: Option<&Paint>, deep: u32) {
        if deep > 30 {
            return;
        }
        for c in t.all() {
            match c.name() {
                "sp" | "cxnSp" => self.shape(c, p, slide, groups, fill),
                "pic" => self.shape(c, p, slide, groups, fill),
                "grpSp" => {
                    let pr = c.child("grpSpPr");
                    let Some(x) = pr.and_then(|p| p.child("xfrm")) else {
                        self.inside(c, p, slide, groups, fill, deep + 1);
                        continue;
                    };
                    if c.at(&["nvGrpSpPr", "cNvPr"]).and_then(|n| n.yes("hidden")) == Some(true) {
                        continue;
                    }
                    let Some(at) = place(x) else { continue };
                    let (o, e) = (x.child("chOff"), x.child("chExt"));
                    let from = o.and_then(|o| Some((emu(o, "x")?, emu(o, "y")?))).unwrap_or((at.x, at.y));
                    let size = e.and_then(|e| Some((emu(e, "cx")?, emu(e, "cy")?))).unwrap_or((at.w, at.h));
                    let by = |a: f32, b: f32| if b.abs() < 1e-4 { 1.0 } else { a / b };
                    let mut g = vec![Group { at, from, by: (by(at.w, size.0), by(at.h, size.1)) }];
                    g.extend_from_slice(groups);
                    let own = pr.and_then(|e| self.paint(e, p, &self.colors, fill));
                    self.inside(c, p, slide, &g, own.as_ref().or(fill), deep + 1);
                }
                "graphicFrame" => self.frame(c, p, slide, groups, deep),
                "AlternateContent" => {
                    // (made for programs that do not know the newest things: a picture of them)
                    let drawn = |e: &El| e.all().next().is_some();
                    if let Some(f) = c.child("Fallback").filter(drawn).or_else(|| c.child("Choice")) {
                        self.inside(f, p, slide, groups, fill, deep + 1);
                    }
                }
                _ => {}
            }
        }
    }

    /// The box of the same kind on the layout and on the master.
    fn chain(&self, c: El<'a>, p: &'a Part) -> (Chain<'a>, Option<&'a str>) {
        let mut out: Chain<'a> = vec![(c, p)];
        let ph = |e: El<'a>| e.all().find(|n| n.name().starts_with("nv") && n.name() != "nvPr").and_then(|n| n.at(&["nvPr", "ph"]));
        let Some(h) = ph(c) else { return (out, None) };
        let kind = h.attr("type").unwrap_or("obj");
        let idx = h.attr("idx");
        let all = |p: &'a Part| p.root().at(&["cSld", "spTree"]).into_iter().flat_map(|t| t.all()).filter_map(move |e| ph(e).map(|h| (e, h)));
        // (a title is a title whatever it is called, and what is not said is the body)
        let group = |k: &str| match k {
            "title" | "ctrTitle" => 1,
            "dt" => 2,
            "ftr" => 3,
            "sldNum" => 4,
            "hdr" => 5,
            _ => 0,
        };
        let mut seen = kind;
        if let Some(l) = self.layout.filter(|l| !std::ptr::eq(*l, p)).filter(|_| self.master.is_none_or(|m| !std::ptr::eq(m, p))) {
            let same = |x: &(El<'a>, El<'a>)| x.1.attr("idx") == idx && idx.is_some() && group(x.1.attr("type").unwrap_or("obj")) == group(kind);
            let found = all(l).find(same).or_else(|| all(l).find(|x| x.1.attr("type").unwrap_or("obj") == kind && idx.is_none())).or_else(|| all(l).find(|x| group(kind) != 0 && group(x.1.attr("type").unwrap_or("obj")) == group(kind)));
            if let Some((e, h)) = found {
                out.push((e, l));
                seen = h.attr("type").unwrap_or(seen);
            }
        }
        if let Some(m) = self.master.filter(|m| !std::ptr::eq(*m, p)) {
            if let Some((e, _)) = all(m).find(|x| {
                let k = x.1.attr("type").unwrap_or("obj");
                group(k) == group(seen) && (group(seen) != 0 || k == "body" || k == "obj")
            }) {
                out.push((e, m));
            }
        }
        (out, Some(seen))
    }

    fn shape(&mut self, c: El<'a>, p: &'a Part, slide: bool, groups: &[Group], fill: Option<&Paint>) {
        let nv = c.all().find(|n| n.name().starts_with("nv"));
        if nv.and_then(|n| n.child("cNvPr")).and_then(|n| n.yes("hidden")) == Some(true) {
            return;
        }
        let (chain, ph) = self.chain(c, p);
        // (what stands in a layout to be filled in is not on the slide)
        if ph.is_some() && !slide {
            return;
        }
        let pic = c.is("pic");
        let full = c.child("txBody").is_some_and(|t| t.every("p").any(|p| p.all().any(|r| matches!(r.name(), "r" | "fld" | "br" | "m"))));
        if ph.is_some() && !full && !pic {
            return;
        }
        let pr = |x: &(El<'a>, &'a Part)| x.0.child("spPr").map(|s| (s, x.1));
        let Some(mut at) = chain.iter().filter_map(pr).find_map(|(s, _)| s.child("xfrm").and_then(place)) else { return };
        for g in groups {
            at = g.out(at);
        }
        let style = c.child("style");
        let own = |n: &str| style.and_then(|s| s.child(n));
        // its outline
        let geom = chain.iter().filter_map(pr).find_map(|(s, _)| s.child("custGeom").or_else(|| s.child("prstGeom")));
        let s = match geom {
            Some(g) if g.is("custGeom") => shapes::drawn(g, at.w, at.h),
            Some(g) => {
                let drag: Vec<(String, f64)> = g.child("avLst").into_iter().flat_map(|l| l.every("gd")).filter_map(|d| Some((d.attr("name")?.to_string(), d.attr("fmla")?.trim().strip_prefix("val")?.trim().parse().ok()?))).collect();
                shapes::preset(g.attr("prst").unwrap_or("rect"), at.w, at.h, &drag)
            }
            None => shapes::preset("rect", at.w, at.h, &[]),
        };
        // what fills it
        let paint = if pic {
            c.child("blipFill").and_then(|b| self.fill(b, p, &self.colors, None)).unwrap_or_default()
        } else {
            chain
                .iter()
                .filter_map(pr)
                .find_map(|(s, p)| self.paint(s, p, &self.colors, fill))
                .or_else(|| own("fillRef").and_then(|r| self.named(r)))
                .unwrap_or_default()
        };
        let mut lines: Vec<(El, &Part)> = chain.iter().filter_map(pr).filter_map(|(s, p)| Some((s.child("ln")?, p))).collect();
        let mut line_colors = self.colors.clone();
        if let Some(r) = own("lnRef") {
            line_colors.own = self.colors.first(r);
            let n = r.attr("idx").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
            if let (Some(e), Some(t)) = (n.checked_sub(1).and_then(|n| self.theme.style("lnStyleLst", n)), self.theme.part.as_deref()) {
                lines.push((e, t));
            }
        }
        let line = self.line(&lines, &line_colors);
        let fx = chain
            .iter()
            .filter_map(pr)
            .find_map(|(s, _)| s.child("effectLst"))
            .map(|e| self.effects(e, &self.colors))
            .or_else(|| {
                let r = own("effectRef")?;
                let n = r.attr("idx")?.parse::<usize>().ok()?.checked_sub(1)?;
                Some(self.effects(self.theme.style("effectStyleLst", n)?.child("effectLst")?, &self.colors.with(self.colors.first(r))))
            })
            .unwrap_or_default();
        let text = if full { c.child("txBody").and_then(|t| self.text(t, p, &chain, ph, own("fontRef"), s.words, None)) } else { None };
        self.items.push(Item { at, shape: s.outlines, fill: paint, line, fx, text });
    }

    // ------------------------------------------------------------------------------------------- what fills and what lines

    /// The fill said in an element that has one among other things (p:spPr, a:rPr, a:tcPr).
    fn paint(&self, e: El, p: &Part, colors: &Colors, group: Option<&Paint>) -> Option<Paint> {
        let f = e.all().find(|c| matches!(c.name(), "noFill" | "solidFill" | "gradFill" | "blipFill" | "pattFill" | "grpFill"))?;
        self.fill(f, p, colors, group)
    }
    fn fill(&self, f: El, p: &Part, colors: &Colors, group: Option<&Paint>) -> Option<Paint> {
        Some(match f.name() {
            "solidFill" => Paint::Color(colors.first(f)?),
            "gradFill" => {
                let stops: Vec<(f32, Rgba)> = f.child("gsLst")?.every("gs").filter_map(|g| Some((part(g.attr("pos"))?.clamp(0.0, 1.0), colors.first(g)?))).collect();
                if stops.is_empty() {
                    return None;
                }
                let way = if let Some(h) = f.child("path") {
                    let r = h.child("fillToRect");
                    let v = |n| r.and_then(|r| part(r.attr(n))).unwrap_or(0.0);
                    Way::Out { round: h.attr("path") == Some("circle"), from: ["l", "t", "r", "b"].map(v) }
                } else {
                    let l = f.child("lin");
                    Way::Line { angle: l.map_or(0.0, |l| angle(l.attr("ang"))), scaled: l.and_then(|l| l.yes("scaled")) == Some(true) }
                };
                Paint::Grad(Arc::new(Gradient { stops, way, turns: f.yes("rotWithShape") != Some(false) }))
            }
            "pattFill" => {
                let c = |n: &str, d| f.child(n).and_then(|c| colors.first(c)).unwrap_or(d);
                Paint::Patt(c("fgClr", Rgba::BLACK), c("bgClr", Rgba::WHITE), f.attr("prst").unwrap_or("pct50").into())
            }
            "blipFill" => {
                let b = f.child("blip")?;
                let id = self.deck.zip.find(p.link(b.rel("embed").or_else(|| b.rel("link"))?)?)?;
                let four = |e: Option<El>| ["l", "t", "r", "b"].map(|n| e.and_then(|e| part(e.attr(n))).unwrap_or(0.0));
                let fit = match f.child("tile") {
                    Some(t) => Fit::Tile {
                        by: (emu(t, "tx").unwrap_or(0.0), emu(t, "ty").unwrap_or(0.0)),
                        scale: (part(t.attr("sx")).unwrap_or(1.0), part(t.attr("sy")).unwrap_or(1.0)),
                        mirror: (matches!(t.attr("flip"), Some("x" | "xy")), matches!(t.attr("flip"), Some("y" | "xy"))),
                        from: t.attr("algn").unwrap_or("tl").into(),
                    },
                    None => Fit::Stretch(four(f.at(&["stretch", "fillRect"]))),
                };
                let (mut alpha, mut change) = (1.0, Vec::new());
                for e in b.all() {
                    match e.name() {
                        "alphaModFix" => alpha *= part(e.attr("amt")).unwrap_or(1.0).clamp(0.0, 1.0),
                        "grayscl" => change.push(Change::Gray),
                        "biLevel" => change.push(Change::TwoTone(part(e.attr("thresh")).unwrap_or(0.5))),
                        "lum" => change.push(Change::Light(part(e.attr("bright")).unwrap_or(0.0), part(e.attr("contrast")).unwrap_or(0.0))),
                        "duotone" => {
                            let mut c = e.all().filter_map(|c| colors.one(c));
                            if let (Some(a), Some(b)) = (c.next(), c.next()) {
                                change.push(Change::Duotone(a, b));
                            }
                        }
                        "clrChange" => {
                            if let (Some(a), Some(b)) = (e.child("clrFrom").and_then(|c| colors.first(c)), e.child("clrTo").and_then(|c| colors.first(c))) {
                                change.push(Change::Color(a, b));
                            }
                        }
                        _ => {}
                    }
                }
                Paint::Pict(Arc::new(Picture { id, crop: four(f.child("srcRect")), fit, alpha, change }))
            }
            "grpFill" => group.cloned().unwrap_or_default(),
            _ => Paint::None,
        })
    }

    /// A line by all that is said of it, the nearest first.
    fn line(&self, all: &[(El, &Part)], colors: &Colors) -> Option<Line> {
        let paint = all.iter().find_map(|(l, p)| self.paint(*l, p, colors, None))?;
        if paint.is_none() {
            return None;
        }
        let first = |n: &str| all.iter().find_map(|(l, _)| l.child(n));
        let join = all.iter().find_map(|(l, _)| l.all().find(|c| matches!(c.name(), "round" | "bevel" | "miter")));
        let end = |n: &str| {
            let e = first(n)?;
            let size = |v: Option<&str>| match v {
                Some("sm") => 2.0,
                Some("lg") => 5.0,
                _ => 3.0,
            };
            Some(End { shape: e.attr("type").filter(|t| *t != "none")?.into(), wide: size(e.attr("w")), long: size(e.attr("len")) })
        };
        let dash = match all.iter().find_map(|(l, _)| l.all().find(|c| matches!(c.name(), "prstDash" | "custDash"))) {
            Some(d) if d.is("prstDash") => shapes::dash(d.attr("val").unwrap_or("solid")),
            Some(d) => d.every("ds").flat_map(|d| [part(d.attr("d")).unwrap_or(1.0), part(d.attr("sp")).unwrap_or(1.0)]).collect(),
            None => Vec::new(),
        };
        Some(Line {
            width: all.iter().find_map(|(l, _)| emu(*l, "w")).unwrap_or(0.75),
            paint,
            dash,
            cap: match all.iter().find_map(|(l, _)| l.attr("cap")) {
                Some("rnd") => Cap::Round,
                Some("sq") => Cap::Square,
                _ => Cap::Flat,
            },
            join: match join {
                Some(j) if j.is("bevel") => Join::Bevel,
                Some(j) if j.is("miter") => Join::Miter(part(j.attr("lim")).unwrap_or(8.0)),
                _ => Join::Round,
            },
            head: end("headEnd"),
            tail: end("tailEnd"),
        })
    }

    fn effects(&self, e: El, colors: &Colors) -> Effects {
        let shadow = e.all().find(|s| matches!(s.name(), "outerShdw" | "prstShdw")).and_then(|s| {
            let (a, d) = (angle(s.attr("dir")).to_radians(), emu(s, "dist").unwrap_or(0.0));
            let from = match s.attr("algn").unwrap_or("b") {
                "tl" => (0.0, 0.0),
                "t" => (0.5, 0.0),
                "tr" => (1.0, 0.0),
                "l" => (0.0, 0.5),
                "ctr" => (0.5, 0.5),
                "r" => (1.0, 0.5),
                "bl" => (0.0, 1.0),
                "br" => (1.0, 1.0),
                _ => (0.5, 1.0),
            };
            Some(Shadow { color: colors.first(s)?, blur: emu(s, "blurRad").unwrap_or(0.0), dx: d * a.cos(), dy: d * a.sin(), scale: (part(s.attr("sx")).unwrap_or(1.0), part(s.attr("sy")).unwrap_or(1.0)), from })
        });
        let glow = e.child("glow").and_then(|g| Some(Glow { color: colors.first(g)?, size: emu(g, "rad")? }));
        Effects { shadow, glow, soft: e.child("softEdge").and_then(|s| emu(s, "rad")).unwrap_or(0.0) }
    }

    // ------------------------------------------------------------------------------------------------------------ words

    /// The words of a box. `font`: the font and colour a shape gives them; `cell`: those of a table's cell.
    #[allow(clippy::too_many_arguments)]
    fn text(&self, t: El<'a>, p: &'a Part, chain: &Chain<'a>, ph: Option<&str>, font: Option<El<'a>>, area: [f32; 4], cell: Option<&Cell>) -> Option<Text> {
        let bodies: Vec<El> = chain.iter().filter_map(|(e, _)| if e.is("tc") { None } else { e.child("txBody") }).chain(cell.map(|_| t)).collect();
        let props: Vec<El> = bodies.iter().filter_map(|b| b.child("bodyPr")).collect();
        let first = |n: &str| props.iter().find_map(|b| b.attr(n));
        let size = |n: &str, d: f32| props.iter().find_map(|b| emu(*b, n)).unwrap_or(d);
        // what a paragraph of each level looks like: its own box's, then the layout's, the master's, and the usual
        let mut own: Vec<El> = Vec::new();
        let mut rest: Vec<El> = Vec::new();
        for (i, b) in bodies.iter().enumerate() {
            if let Some(l) = b.child("lstStyle") {
                if i == 0 { own.push(l) } else { rest.push(l) }
            }
        }
        // (a text box: the presentation's own way of writing. A placeholder: the master's, and nothing after it: a size that is
        // not given there is 18 points, whatever the presentation says)
        let usual = || self.deck.show.root().child("defaultTextStyle");
        let master = |n: &str| self.master.and_then(|m| m.root().child("txStyles")?.child(n));
        rest.extend(match ph {
            None => usual().or_else(|| master("otherStyle")),
            Some("title" | "ctrTitle") => master("titleStyle").or_else(usual),
            Some("dt" | "ftr" | "sldNum" | "hdr") => master("otherStyle").or_else(usual),
            Some(_) => master("bodyStyle").or_else(usual),
        });

        let fit = props.iter().find_map(|b| b.all().find(|c| matches!(c.name(), "normAutofit" | "spAutoFit" | "noAutofit")));
        let shrunk = fit.filter(|f| f.is("normAutofit"));
        let mut paras: Vec<Para> = Vec::new();
        let mut counts: Vec<(usize, String, i32)> = Vec::new();
        for e in t.every("p") {
            let para = self.para(e, p, &own, &rest, font, cell, &mut counts);
            paras.push(para);
        }
        let quarter = match first("vert") {
            Some("vert" | "eaVert" | "mongolianVert" | "wordArtVert" | "wordArtVertRtl") => 1,
            Some("vert270") => 3,
            _ => 0,
        };
        Some(Text {
            paras,
            area,
            inset: match cell {
                Some(c) => c.inset,
                None => [size("lIns", 7.2), size("tIns", 3.6), size("rIns", 7.2), size("bIns", 3.6)],
            },
            anchor: match cell.map_or_else(|| first("anchor"), |c| c.anchor.as_deref()) {
                Some("ctr") => Anchor::Middle,
                Some("b") => Anchor::Bottom,
                _ => Anchor::Top,
            },
            centered: matches!(first("anchorCtr"), Some("1" | "true")),
            wrap: cell.is_some() || first("wrap") != Some("none"),
            quarter,
            turn: angle(first("rot")),
            columns: first("numCol").and_then(|v| v.parse().ok()).unwrap_or(1).clamp(1, 16),
            gap: size("spcCol", 0.0),
            scale: shrunk.and_then(|f| part(f.attr("fontScale"))).unwrap_or(1.0).clamp(0.05, 1.0),
            tighter: shrunk.and_then(|f| part(f.attr("lnSpcReduction"))).unwrap_or(0.0).clamp(0.0, 0.9),
            warp: props.first().and_then(|b| b.child("prstTxWarp")).and_then(|w| w.attr("prst")).is_some_and(|w| w != "textNoShape"),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn para(&self, e: El<'a>, p: &'a Part, own: &[El<'a>], rest: &[El<'a>], font: Option<El<'a>>, cell: Option<&Cell>, counts: &mut Vec<(usize, String, i32)>) -> Para {
        let pr = e.child("pPr");
        let level = pr.and_then(|p| p.attr("lvl")).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(8);
        const LEVELS: [&str; 9] = ["lvl1pPr", "lvl2pPr", "lvl3pPr", "lvl4pPr", "lvl5pPr", "lvl6pPr", "lvl7pPr", "lvl8pPr", "lvl9pPr"];
        let of = |l: &[El<'a>]| -> Vec<El<'a>> { l.iter().flat_map(|l| [l.child(LEVELS[level]), l.child("defPPr")]).flatten().collect() };
        let (own, rest) = (of(own), of(rest));
        let all: Vec<El> = pr.into_iter().chain(own.iter().copied()).chain(rest.iter().copied()).collect();
        let attr = |n: &str| all.iter().find_map(|e| e.attr(n));
        let size = |n: &str| all.iter().find_map(|e| emu(*e, n));
        let space = |n: &str| {
            let s = all.iter().find_map(|e| e.child(n))?;
            s.child("spcPct").and_then(|s| part(s.attr("val"))).map(Space::Part).or_else(|| s.child("spcPts").and_then(|s| s.num("val")).map(|v| Space::Points(v / 100.0)))
        };
        let rtl = matches!(attr("rtl"), Some("1" | "true"));
        let align = match attr("algn") {
            Some("ctr") => Align::Center,
            Some("r") => Align::Right,
            Some("just") => Align::Both,
            Some("justLow") => Align::Stretched,
            Some("dist" | "thaiDist") => Align::Spread,
            _ => Align::Left,
        };
        let style = |r: Option<El<'a>>| Arc::new(self.style(r, p, &own, &rest, font, cell));
        // (the same again and again: made once)
        let mut last: Option<(Option<u32>, Arc<Style>)> = None;
        let mut runs: Vec<Run> = Vec::new();
        for r in e.all() {
            let text = match r.name() {
                "r" => r.child("t").map(|t| t.text().into_owned()).unwrap_or_default(),
                "br" => "\n".into(),
                "fld" if r.attr("type") == Some("slidenum") => self.number.to_string(),
                "fld" => r.child("t").map(|t| t.text().into_owned()).unwrap_or_default(),
                // (a formula: its letters)
                "m" => {
                    let mut s = String::new();
                    letters(r, &mut s);
                    s
                }
                _ => continue,
            };
            let pr = r.child("rPr");
            let key = pr.map(|p| p.id());
            let st = match &last {
                Some((k, s)) if *k == key => s.clone(),
                _ => style(pr),
            };
            last = Some((key, st.clone()));
            runs.push(Run { text: text.replace(['\u{b}', '\r'], "\n"), style: st });
        }
        let mark = match e.child("endParaRPr") {
            Some(m) => style(Some(m)),
            None => style(None),
        };
        let bullet = self.bullet(&all, level, p, runs.first().map_or(&mark, |r| &r.style), counts);
        let tabs = all.iter().find_map(|e| e.child("tabLst")).into_iter().flat_map(|l| l.every("tab")).filter_map(|t| {
            Some((
                emu(t, "pos")?,
                match t.attr("algn") {
                    Some("ctr") => Align::Center,
                    Some("r" | "dec") => Align::Right,
                    _ => Align::Left,
                },
            ))
        });
        Para {
            runs,
            rtl,
            align,
            start: size("marL").unwrap_or(0.0),
            end: size("marR").unwrap_or(0.0),
            indent: size("indent").unwrap_or(0.0),
            line: space("lnSpc").unwrap_or(Space::Part(1.0)),
            before: space("spcBef").unwrap_or(Space::Points(0.0)),
            after: space("spcAft").unwrap_or(Space::Points(0.0)),
            bullet,
            tabs: tabs.collect(),
            tab: size("defTabSz").unwrap_or(72.0),
            mark,
        }
    }

    /// How a run's letters look: what is said of them, then what is said of their level, then the shape's own font and colour.
    fn style(&self, r: Option<El<'a>>, p: &'a Part, own: &[El<'a>], rest: &[El<'a>], font: Option<El<'a>>, cell: Option<&Cell>) -> Style {
        let near: Vec<El> = r.into_iter().chain(own.iter().filter_map(|l| l.child("defRPr"))).collect();
        let far: Vec<El> = rest.iter().filter_map(|l| l.child("defRPr")).collect();
        let all = || near.iter().chain(far.iter());
        let attr = |n: &str| all().find_map(|e| e.attr(n));
        let yes = |v: Option<&str>| matches!(v, Some("1" | "true"));
        let face = |i: usize, n: &str| -> Arc<str> {
            let said = near.iter().find_map(|e| e.child(n));
            let given = || font.and_then(|f| match f.attr("idx") {
                Some("major") => Some(self.theme.major[i].clone()),
                Some("minor") => Some(self.theme.minor[i].clone()),
                _ => None,
            });
            let named = |e: El| -> Option<Arc<str>> {
                let t = e.attr("typeface")?;
                Some(match t.get(..4) {
                    Some("+mj-") => self.theme.major[i].clone(),
                    Some("+mn-") => self.theme.minor[i].clone(),
                    _ => crate::fonts::named(t, letters_of(e)),
                })
            };
            said.and_then(named).or_else(given).or_else(|| far.iter().find_map(|e| e.child(n)).and_then(named)).unwrap_or_else(|| self.theme.minor[i].clone())
        };
        let link = r.and_then(|r| r.child("hlinkClick")).filter(|h| h.rel("id").is_some_and(|i| !i.is_empty()) || h.attr("action").is_some());
        let paint = |l: &[El]| l.iter().find_map(|e| self.paint(*e, p, &self.colors, None));
        let mut fill = paint(&near)
            .or_else(|| cell.and_then(|c| c.color).map(Paint::Color))
            .or_else(|| font.and_then(|f| self.colors.first(f)).map(Paint::Color))
            .or_else(|| paint(&far))
            .unwrap_or(Paint::Color(self.colors.named("tx1").unwrap_or(Rgba::BLACK)));
        let mut underline = match attr("u") {
            None | Some("none") => Underline::None,
            Some("dbl") => Underline::Double,
            Some("heavy") => Underline::Heavy,
            Some("dotted" | "dottedHeavy") => Underline::Dotted,
            Some(u) if u.contains("ash") => Underline::Dashed,
            Some(u) if u.starts_with("wavy") => Underline::Wavy,
            Some(_) => Underline::Single,
        };
        if let Some(l) = link {
            // (unless the link says that it looks like the words around it)
            if !l.deep("hlinkClr").is_some_and(|c| c.attr("val") == Some("tx")) {
                fill = Paint::Color(self.colors.named("hlink").unwrap_or(Rgba::BLACK));
            }
            underline = Underline::Single;
        }
        let lines: Vec<(El, &Part)> = all().filter_map(|e| Some((e.child("ln")?, p))).collect();
        let size = attr("sz").and_then(|v| v.parse::<f32>().ok()).unwrap_or(1800.0) / 100.0;
        Style {
            size,
            bold: attr("b").map_or(cell.is_some_and(|c| c.bold), |v| yes(Some(v))),
            italic: attr("i").map_or(cell.is_some_and(|c| c.italic), |v| yes(Some(v))),
            underline,
            strike: match attr("strike") {
                Some("sngStrike") => 1,
                Some("dblStrike") => 2,
                _ => 0,
            },
            fill,
            line: self.line(&lines, &self.colors),
            fx: Arc::new(all().find_map(|e| e.child("effectLst")).map(|e| self.effects(e, &self.colors)).unwrap_or_default()),
            behind: r.and_then(|r| r.child("highlight")).and_then(|h| self.colors.first(h)),
            latin: face(0, "latin"),
            east: face(1, "ea"),
            complex: face(2, "cs"),
            raise: part(attr("baseline")).unwrap_or(0.0),
            spread: attr("spc").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 100.0,
            caps: match attr("cap") {
                Some("all") => Caps::All,
                Some("small") => Caps::Small,
                _ => Caps::No,
            },
            // (letters this large and larger are set closer where they fit into each other)
            kern: attr("kern").and_then(|v| v.parse::<f32>().ok()).is_some_and(|k| k > 0.0 && size * 100.0 >= k),
            right: attr("lang").is_some_and(from_the_right),
        }
    }

    fn bullet(&self, all: &[El], level: usize, p: &Part, first: &Arc<Style>, counts: &mut Vec<(usize, String, i32)>) -> Option<Bullet> {
        let b = all.iter().find_map(|e| e.all().find(|c| matches!(c.name(), "buNone" | "buChar" | "buAutoNum" | "buBlip")));
        // (a paragraph further out ends the counting further in)
        counts.retain(|c| c.0 <= level);
        let b = b.filter(|b| !b.is("buNone"));
        let Some(b) = b else {
            counts.retain(|c| c.0 < level);
            return None;
        };
        let mut s = (**first).clone();
        s.underline = Underline::None;
        s.strike = 0;
        if let Some(c) = all.iter().find_map(|e| e.all().find(|c| matches!(c.name(), "buClr" | "buClrTx"))).filter(|c| c.is("buClr")).and_then(|c| self.colors.first(c)) {
            s.fill = Paint::Color(c);
        }
        match all.iter().find_map(|e| e.all().find(|c| matches!(c.name(), "buSzTx" | "buSzPct" | "buSzPts"))) {
            Some(z) if z.is("buSzPct") => s.size *= part(z.attr("val")).unwrap_or(1.0).clamp(0.25, 4.0),
            Some(z) if z.is("buSzPts") => s.size = z.num("val").map_or(s.size, |v| v / 100.0),
            _ => {}
        }
        if let Some(f) = all.iter().find_map(|e| e.all().find(|c| matches!(c.name(), "buFont" | "buFontTx"))).filter(|c| c.is("buFont")).and_then(|c| c.attr("typeface")) {
            let f: Arc<str> = match f {
                "+mj-lt" => self.theme.major[0].clone(),
                "+mn-lt" => self.theme.minor[0].clone(),
                f => crate::fonts::named(f, None),
            };
            (s.latin, s.complex, s.east) = (f.clone(), f.clone(), f);
        }
        let mut picture = None;
        let text = match b.name() {
            "buChar" => b.attr("char").unwrap_or("•").to_string(),
            "buBlip" => {
                picture = b.child("blip").and_then(|x| self.deck.zip.find(p.link(x.rel("embed")?)?));
                "•".into()
            }
            _ => {
                let kind = b.attr("type").unwrap_or("arabicPeriod").to_string();
                let start = b.attr("startAt").and_then(|v| v.parse().ok()).unwrap_or(1);
                let n = match counts.iter_mut().find(|c| c.0 == level && c.1 == kind) {
                    Some(c) => {
                        c.2 += 1;
                        c.2
                    }
                    None => {
                        counts.retain(|c| c.0 != level);
                        counts.push((level, kind.clone(), start));
                        start
                    }
                };
                numbered(&kind, n)
            }
        };
        if !b.is("buAutoNum") {
            counts.retain(|c| c.0 < level);
        }
        Some(Bullet { text, style: Arc::new(s), picture })
    }

    // ------------------------------------------------------------------------------------ tables, and what is put into frames

    fn frame(&mut self, c: El<'a>, p: &'a Part, slide: bool, groups: &[Group], deep: u32) {
        let Some(mut at) = c.child("xfrm").and_then(place).or_else(|| self.chain(c, p).0.iter().find_map(|(e, _)| e.child("spPr")?.child("xfrm").and_then(place))) else { return };
        let Some(d) = c.at(&["graphic", "graphicData"]) else { return };
        if let Some(t) = d.child("tbl") {
            for g in groups {
                at = g.out(at);
            }
            self.table(t, p, at);
            return;
        }
        // something of another program's: the picture of it that is kept beside it
        if let Some(pic) = d.deep("pic") {
            self.shape(pic, p, slide, groups, None);
            return;
        }
        // SmartArt: the shapes PowerPoint drew of it last
        if let Some(r) = d.child("relIds") {
            let own = |path: Option<&str>| self.arts.iter().find(|a| Some(a.0.as_str()) == path).map(|a| &*a.1);
            let of = own(r.rel("dm").and_then(|i| p.link(i))).and_then(|d| d.root().deep("dataModelExt")).and_then(|x| x.attr("relId"));
            let Some(drawn) = own(of.and_then(|i| p.link(i)).or_else(|| p.kind("diagramDrawing"))) else { return };
            let Some(t) = drawn.root().child("spTree") else { return };
            let mut g = vec![Group { at, from: (0.0, 0.0), by: (1.0, 1.0) }];
            g.extend_from_slice(groups);
            self.inside(t, drawn, true, &g, None, deep + 1);
        }
    }
}

/// The room and the look a table gives to the words of one of its cells.
struct Cell {
    inset: [f32; 4],
    anchor: Option<String>,
    color: Option<Rgba>,
    bold: bool,
    italic: bool,
}

/// The letters of a formula, one after the other.
fn letters(e: El, out: &mut String) {
    for c in e.all() {
        if c.is("t") { out.push_str(&c.text()) } else { letters(c, out) }
    }
}

/// A number as a list writes it.
pub fn numbered(kind: &str, n: i32) -> String {
    let n = n.max(1);
    let letter = |a: char, count: i32| {
        // (after z: aa, bb)
        let c = char::from_u32(a as u32 + ((n - 1) % count) as u32).unwrap_or(a);
        std::iter::repeat_n(c, ((n - 1) / count + 1).min(8) as usize).collect::<String>()
    };
    let roman = || {
        let mut v = n;
        let mut s = String::new();
        for (k, r) in [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
            while v >= k {
                s.push_str(r);
                v -= k;
            }
        }
        s
    };
    const ALIF: [&str; 28] = ["أ", "ب", "ت", "ث", "ج", "ح", "خ", "د", "ذ", "ر", "ز", "س", "ش", "ص", "ض", "ط", "ظ", "ع", "غ", "ف", "ق", "ك", "ل", "م", "ن", "ه", "و", "ي"];
    const ABJAD: [&str; 28] = ["أ", "ب", "ج", "د", "ه", "و", "ز", "ح", "ط", "ي", "ك", "ل", "م", "ن", "س", "ع", "ف", "ص", "ق", "ر", "ش", "ت", "ث", "خ", "ذ", "ض", "ظ", "غ"];
    let body = if kind.starts_with("alphaLc") {
        letter('a', 26)
    } else if kind.starts_with("alphaUc") {
        letter('A', 26)
    } else if kind.starts_with("romanLc") {
        roman().to_lowercase()
    } else if kind.starts_with("romanUc") {
        roman()
    } else if kind == "arabic1Minus" {
        ALIF[(n - 1) as usize % 28].into()
    } else if kind == "arabic2Minus" {
        ABJAD[(n - 1) as usize % 28].into()
    } else if kind.starts_with("circleNum") && n <= 20 {
        return char::from_u32(0x245F + n as u32).unwrap_or('•').to_string();
    } else {
        n.to_string()
    };
    if kind.ends_with("ParenBoth") {
        format!("({body})")
    } else if kind.ends_with("ParenR") {
        format!("{body})")
    } else if kind.ends_with("Plain") {
        body
    } else if kind.ends_with("Minus") {
        format!("{body}-")
    } else {
        format!("{body}.")
    }
}

impl<'a> Build<'a> {
    fn table(&mut self, t: El<'a>, p: &'a Part, at: Place) {
        let pr = t.child("tblPr");
        let flag = |n: &str| pr.and_then(|p| p.yes(n)) == Some(true);
        // the table's look: whole, its first and last rows and columns, every second band
        let styles = self.deck.show.kind("tableStyles").and_then(|p| self.deck.shared(p));
        let look = pr.and_then(|p| p.child("tableStyleId")).map(|i| i.text().trim().to_string());
        let look = styles.as_ref().and_then(|s| s.root().every("tblStyle").find(|x| x.attr("styleId").is_some() && x.attr("styleId") == look.as_deref()));
        let cols: Vec<f32> = t.child("tblGrid").into_iter().flat_map(|g| g.every("gridCol")).map(|c| emu(c, "w").unwrap_or(0.0)).collect();
        let rows: Vec<El> = t.every("tr").collect();
        let (nr, nc) = (rows.len(), cols.len());
        if nr == 0 || nc == 0 || nr * nc > 20_000 {
            return;
        }
        let rtl = flag("rtl");
        let mut high: Vec<f32> = rows.iter().map(|r| emu(*r, "h").unwrap_or(0.0)).collect();
        let cells: Vec<Vec<El>> = rows.iter().map(|r| r.every("tc").collect()).collect();
        let span = |c: El, n: &str| c.attr(n).and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).max(1);
        // the parts of the look that hold for a cell, the strongest first
        let parts = |r: usize, c: usize| -> Vec<El> {
            let Some(l) = look else { return Vec::new() };
            let mut names: Vec<&str> = Vec::new();
            let (first_row, last_row, first_col, last_col) = (flag("firstRow") && r == 0, flag("lastRow") && r + 1 == nr, flag("firstCol") && c == 0, flag("lastCol") && c + 1 == nc);
            if first_row && first_col {
                names.push("nwCell");
            }
            if first_row && last_col {
                names.push("neCell");
            }
            if last_row && first_col {
                names.push("swCell");
            }
            if last_row && last_col {
                names.push("seCell");
            }
            for (on, n) in [(first_row, "firstRow"), (last_row, "lastRow"), (first_col, "firstCol"), (last_col, "lastCol")] {
                if on {
                    names.push(n);
                }
            }
            if flag("bandRow") && !first_row && !last_row {
                names.push(if (r - flag("firstRow") as usize) % 2 == 0 { "band1H" } else { "band2H" });
            }
            if flag("bandCol") && !first_col && !last_col {
                names.push(if (c - flag("firstCol") as usize) % 2 == 0 { "band1V" } else { "band2V" });
            }
            names.push("wholeTbl");
            names.iter().filter_map(|n| l.child(n)).collect()
        };
        let mut texts: Vec<(usize, usize, usize, usize, Text)> = Vec::new();
        for (r, row) in cells.iter().enumerate() {
            for (c, cell) in row.iter().enumerate().take(nc) {
                if cell.yes("hMerge") == Some(true) || cell.yes("vMerge") == Some(true) {
                    continue;
                }
                let (cs, rs) = (span(*cell, "gridSpan").min(nc - c), span(*cell, "rowSpan").min(nr - r));
                let Some(b) = cell.child("txBody") else { continue };
                let tp = cell.child("tcPr");
                let ins = |n: &str, d: f32| tp.and_then(|t| emu(t, n)).unwrap_or(d);
                let styles: Vec<El> = parts(r, c).iter().filter_map(|x| x.child("tcTxStyle")).collect();
                let look = Cell {
                    inset: [ins("marL", 7.2), ins("marT", 3.6), ins("marR", 7.2), ins("marB", 3.6)],
                    anchor: tp.and_then(|t| t.attr("anchor")).map(str::to_string),
                    color: styles.iter().find_map(|s| self.colors.first(*s)),
                    bold: styles.iter().find_map(|s| s.attr("b")) == Some("on"),
                    italic: styles.iter().find_map(|s| s.attr("i")) == Some("on"),
                };
                let w: f32 = cols[c..c + cs].iter().sum();
                let Some(mut x) = self.text(b, p, &vec![(*cell, p)], None, None, [0.0, 0.0, w, 1.0], Some(&look)) else { continue };
                if let Some(v) = tp.and_then(|t| t.attr("vert")) {
                    x.quarter = if v == "vert270" { 3 } else if v == "horz" { 0 } else { 1 };
                }
                // (a row is as high as its words need)
                if rs == 1 && x.quarter == 0 {
                    let need = crate::text::lay(&x, w, 1.0).height + x.inset[1] + x.inset[3];
                    high[r] = high[r].max(need);
                }
                texts.push((r, c, rs, cs, x));
            }
        }
        let mut xs = vec![0.0f32];
        cols.iter().for_each(|w| xs.push(xs[xs.len() - 1] + w));
        let mut ys = vec![0.0f32];
        high.iter().for_each(|h| ys.push(ys[ys.len() - 1] + h));
        let whole = xs[nc];
        // (one that is written from the right has its first column there)
        let across = |c: usize, n: usize| if rtl { (at.x + whole - xs[c + n], xs[c + n] - xs[c]) } else { (at.x + xs[c], xs[c + n] - xs[c]) };
        let theme = self.theme.part.as_deref();
        let mut lines: Vec<Item> = Vec::new();
        for (r, row) in cells.iter().enumerate() {
            for (c, cell) in row.iter().enumerate().take(nc) {
                if cell.yes("hMerge") == Some(true) || cell.yes("vMerge") == Some(true) {
                    continue;
                }
                let (cs, rs) = (span(*cell, "gridSpan").min(nc - c), span(*cell, "rowSpan").min(nr - r));
                let (x, w) = across(c, cs);
                let (y, h) = (at.y + ys[r], ys[r + rs] - ys[r]);
                let looks = parts(r, c);
                let tp = cell.child("tcPr");
                let fill = tp.and_then(|t| self.paint(t, p, &self.colors, None)).or_else(|| {
                    looks.iter().filter_map(|l| l.child("tcStyle")).find_map(|s| s.child("fill").and_then(|f| self.paint(f, p, &self.colors, None)).or_else(|| s.child("fillRef").and_then(|r| self.named(r))))
                });
                if let Some(f) = fill.filter(|f| !f.is_none()) {
                    self.items.push(Item { at: Place { x, y, w, h, ..Place::default() }, shape: Vec::new(), fill: f, line: None, fx: Effects::default(), text: None });
                }
                // its four sides: said by the cell, else by the table's look (an inner side or an outer one)
                let sides = [("lnL", "left", "insideV", c == 0), ("lnR", "right", "insideV", c + cs == nc), ("lnT", "top", "insideH", r == 0), ("lnB", "bottom", "insideH", r + rs == nr)];
                for (n, outer, inner, edge) in sides {
                    let mut all: Vec<(El, &Part)> = tp.and_then(|t| t.child(n)).map(|l| (l, p)).into_iter().collect();
                    let mut colors = self.colors.clone();
                    for s in looks.iter().filter_map(|l| l.at(&["tcStyle", "tcBdr"])) {
                        let Some(b) = s.child(if edge { outer } else { inner }).or_else(|| if edge { None } else { s.child(outer) }) else { continue };
                        if let Some(l) = b.child("ln") {
                            all.push((l, p));
                        } else if let Some(r) = b.child("lnRef") {
                            let n = r.attr("idx").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                            if let (Some(l), Some(t)) = (n.checked_sub(1).and_then(|n| self.theme.style("lnStyleLst", n)), theme) {
                                colors.own = self.colors.first(r);
                                all.push((l, t));
                            }
                        }
                        if !all.is_empty() {
                            break;
                        }
                    }
                    let Some(l) = self.line(&all, &colors) else { continue };
                    let left = (n == "lnL") != rtl;
                    let (a, b) = match n {
                        "lnL" | "lnR" => {
                            let x = if left { x } else { x + w };
                            ((x, y), (x, y + h))
                        }
                        "lnT" => ((x, y), (x + w, y)),
                        _ => ((x, y + h), (x + w, y + h)),
                    };
                    let mut path = tiny_skia::PathBuilder::new();
                    path.move_to(0.0, 0.0);
                    path.line_to(b.0 - a.0, b.1 - a.1);
                    let Some(path) = path.finish() else { continue };
                    lines.push(Item { at: Place { x: a.0, y: a.1, w: b.0 - a.0, h: b.1 - a.1, ..Place::default() }, shape: vec![Outline { path, fill: Shade::No, stroke: true }], fill: Paint::None, line: Some(l), fx: Effects::default(), text: None });
                }
            }
        }
        self.items.append(&mut lines);
        for (r, c, rs, cs, mut x) in texts {
            let (bx, w) = across(c, cs);
            let h = ys[r + rs] - ys[r];
            x.area = [0.0, 0.0, w, h];
            self.items.push(Item { at: Place { x: bx, y: at.y + ys[r], w, h, ..Place::default() }, shape: Vec::new(), fill: Paint::None, line: None, fx: Effects::default(), text: Some(x) });
        }
    }
}

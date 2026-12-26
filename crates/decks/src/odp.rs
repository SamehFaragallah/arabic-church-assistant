//! LibreOffice's presentations (.odp, OpenDocument), which PowerPoint can save too. One part of the zip has the slides,
//! another what they share. How a thing looks is said by the name of a style, which can go on from another style, and that
//! one from the next.
use std::collections::HashMap;
use std::sync::Arc;

use crate::odp_path as path;
use crate::scene::*;
use crate::xml::{El, Piece, Xml};
use crate::zip::Zip;
use crate::Slide;

pub enum Not {
    Locked,
    Broken,
}

pub struct Odp {
    pub zip: Zip,
    pub size: (f32, f32),
    /// the slides' part and the shared one
    parts: [Xml; 2],
    /// "graphic/gr1": the slides' own styles, the shared part's own, and those with names a person sees
    styles: [HashMap<String, u32>; 3],
    pages: Vec<u32>,
    /// PowerPoint wrote it: a list's indents are said twice then
    office: bool,
}

/// Which part's own styles are meant by a name.
const SLIDES: usize = 0;
const SHARED: usize = 1;

/// "0.5in", "1.2cm", "18pt"
fn length(v: &str) -> Option<f32> {
    let v = v.trim();
    let cut = v.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(v.len());
    let k = match &v[cut..] {
        "in" | "inch" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "pc" => 12.0,
        "px" => 0.75,
        "pt" | "" => 1.0,
        _ => return None,
    };
    v[..cut].trim().parse::<f32>().ok().map(|n| n * k).filter(|v| v.is_finite() && v.abs() < 1e6)
}
fn percent(v: &str) -> Option<f32> {
    v.trim().strip_suffix('%')?.trim().parse::<f32>().ok().map(|v| v / 100.0).filter(|v| v.is_finite())
}
fn color(v: Option<&str>) -> Option<Rgba> {
    v.filter(|v| v.starts_with('#')).and_then(Rgba::hex)
}
fn arabic(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
}
/// Its number in the text, once for each thing that repeats.
fn times(e: El, attr: &str) -> usize {
    e.attr(attr).and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).clamp(1, 2000)
}

impl Odp {
    pub fn is(zip: &Zip) -> bool {
        zip.find("content.xml").is_some() || zip.find("encrypted-package").is_some()
    }

    pub fn open(zip: Zip) -> Result<(Odp, Vec<Slide>), Not> {
        let text = |n: &str| zip.find(n).and_then(|i| zip.text(i));
        if zip.find("encrypted-package").is_some() || text("META-INF/manifest.xml").is_some_and(|m| m.contains("encryption-data")) {
            return Err(Not::Locked);
        }
        let content = text("content.xml").and_then(Xml::read).ok_or(Not::Broken)?;
        let shared = text("styles.xml").and_then(Xml::read).or_else(|| Xml::read("<x/>".into())).ok_or(Not::Broken)?;
        let mut styles = [HashMap::new(), HashMap::new(), HashMap::new()];
        for (k, x, within) in [(0, &content, "automatic-styles"), (1, &shared, "automatic-styles"), (2, &shared, "styles")] {
            for s in x.root().child(within).into_iter().flat_map(|a| a.all()) {
                let (family, name) = match s.name() {
                    "style" => (s.attr("style:family").unwrap_or(""), s.attr("style:name")),
                    "default-style" => ("usual", s.attr("style:family")),
                    n => (n, s.rel("name")),
                };
                if let Some(n) = name {
                    styles[k].insert(format!("{family}/{n}"), s.id());
                }
            }
        }
        for (k, x) in [(0, &content), (1, &shared)] {
            for f in x.root().child("font-face-decls").into_iter().flat_map(|a| a.every("font-face")) {
                if let Some(n) = f.attr("style:name") {
                    styles[k].insert(format!("font/{n}"), f.id());
                }
            }
        }
        for m in shared.root().child("master-styles").into_iter().flat_map(|a| a.every("master-page")) {
            if let Some(n) = m.attr("style:name") {
                styles[1].insert(format!("master/{n}"), m.id());
            }
        }
        let show = content.root().child("body").and_then(|b| b.child("presentation")).ok_or(Not::Broken)?;
        let pages: Vec<u32> = show.every("page").map(|p| p.id()).collect();
        let office = text("meta.xml").is_some_and(|m| m.contains("MicrosoftOffice"));
        let mut o = Odp { zip, size: (720.0, 540.0), parts: [content, shared], styles, pages, office };
        if let Some(b) = o.pages.first().map(|_| Build::new(&o, 0)) {
            let paper = b.master.and_then(|m| m.attr("style:page-layout-name")).and_then(|n| b.style(SHARED, "page-layout", n)).and_then(|l| l.child("page-layout-properties"));
            let size = paper.and_then(|p| Some((p.attr("fo:page-width").and_then(length)?, p.attr("fo:page-height").and_then(length)?)));
            if let Some(s) = size.filter(|s| s.0 >= 1.0 && s.1 >= 1.0) {
                o.size = s;
            }
        }
        let slides = (0..o.pages.len()).map(|n| Build::new(&o, n).words()).collect();
        Ok((o, slides))
    }

    pub fn scene(&self, n: usize) -> Option<Scene> {
        self.pages.get(n)?;
        let mut b = Build::new(self, n);
        let back = b.back();
        // (what the master shows, unless this slide hides it: never the places for a title and words)
        if let Some(m) = b.master.filter(|_| b.shown("presentation:background-objects-visible").unwrap_or(true)) {
            for e in m.all() {
                let on = match e.attr("presentation:class") {
                    None => e.attr("presentation:placeholder") != Some("true"),
                    Some("header") => b.shown("presentation:display-header") == Some(true),
                    Some("footer") => b.shown("presentation:display-footer") == Some(true),
                    Some("page-number") => b.shown("presentation:display-page-number") == Some(true),
                    Some("date-time") => b.shown("presentation:display-date-time") == Some(true),
                    Some(_) => false,
                };
                if on {
                    b.thing(SHARED, e, 0);
                }
            }
        }
        for e in b.page.all() {
            b.thing(SLIDES, e, 0);
        }
        Some(Scene { w: self.size.0, h: self.size.1, back, items: b.items })
    }
}

/// A slide being put together.
struct Build<'a> {
    o: &'a Odp,
    n: usize,
    page: El<'a>,
    master: Option<El<'a>>,
    /// how the page itself looks
    look: Vec<El<'a>>,
    items: Vec<Item>,
}
/// The styles that hold for the words of a box, the nearest first.
struct Look<'a> {
    part: usize,
    shape: Vec<El<'a>>,
    words: Vec<El<'a>>,
    /// a list of points: each deeper one has a style of its own
    outline: bool,
}

/// The first of these styles that says something.
fn said<'a>(all: &[El<'a>], kind: &str, attr: &str) -> Option<&'a str> {
    all.iter().find_map(|s| s.child(kind)?.attr(attr))
}
fn drawn<'a>(all: &[El<'a>], attr: &str) -> Option<&'a str> {
    said(all, "graphic-properties", attr)
}

impl<'a> Build<'a> {
    fn new(o: &'a Odp, n: usize) -> Build<'a> {
        let page = o.parts[0].at(o.pages[n]);
        let mut b = Build { o, n, page, master: None, look: Vec::new(), items: Vec::new() };
        b.master = page.attr("draw:master-page-name").and_then(|m| b.style(SHARED, "master", m));
        b.look = b.chain(SLIDES, "drawing-page", page.attr("draw:style-name"));
        b
    }
    fn style(&self, part: usize, family: &str, name: &str) -> Option<El<'a>> {
        let key = format!("{family}/{name}");
        let near = if part == SLIDES { [0, 2, 1] } else { [1, 2, 0] };
        near.iter().find_map(|&k| self.o.styles[k].get(&key).map(|id| self.o.parts[(k > 0) as usize].at(*id)))
    }
    /// A style and those it goes on from.
    fn chain(&self, part: usize, family: &str, name: Option<&'a str>) -> Vec<El<'a>> {
        let mut out: Vec<El> = Vec::new();
        let mut name = name;
        while let Some(s) = name.and_then(|n| self.style(part, family, n)).filter(|_| out.len() < 20) {
            out.push(s);
            name = s.attr("style:parent-style-name");
        }
        out
    }
    /// Something the page says of itself: "true", "false".
    fn shown(&self, attr: &str) -> Option<bool> {
        said(&self.look, "drawing-page-properties", attr).map(|v| v == "true")
    }

    // ------------------------------------------------------------------------------------------------------------ words only

    fn words(&self) -> Slide {
        let (mut title, mut text) = (Vec::new(), Vec::new());
        self.lines(self.page, false, &mut title, &mut text);
        Slide { title: title.join(" "), text: text.join("\n"), hidden: said(&self.look, "drawing-page-properties", "presentation:visibility") == Some("hidden") }
    }
    /// The paragraphs of everything in an element, and those of its title once more by themselves.
    fn lines(&self, e: El<'a>, titled: bool, title: &mut Vec<String>, text: &mut Vec<String>) {
        for x in e.all() {
            match x.name() {
                "p" | "h" => {
                    let mut runs = Vec::new();
                    self.runs(x, SLIDES, &mut Vec::new(), &mut Vec::new(), &mut None, &mut runs);
                    let line = runs.concat();
                    for l in line.split('\n').map(str::trim).filter(|l| !l.is_empty()) {
                        if titled {
                            title.push(l.into());
                        }
                        text.push(l.into());
                    }
                }
                "notes" | "par" | "seq" | "forms" | "title" | "desc" | "annotation" => {}
                _ => self.lines(x, titled || x.attr("presentation:class") == Some("title"), title, text),
            }
        }
    }

    // ------------------------------------------------------------------------------------------------------------ colours

    /// What is behind everything: the slide's own, else its master's.
    fn back(&self) -> Paint {
        if self.shown("presentation:background-visible") == Some(false) && drawn_page(&self.look).is_none() {
            return Paint::Color(Rgba::WHITE);
        }
        let master = self.master.map(|m| self.chain(SHARED, "drawing-page", m.attr("draw:style-name"))).unwrap_or_default();
        // (LibreOffice keeps a master's background as a style beside those of its texts)
        let named = self.master.and_then(|m| m.attr("style:name")).map(|n| format!("{n}-background")).and_then(|n| self.style(SHARED, "presentation", &n));
        [(SLIDES, &self.look), (SHARED, &master)]
            .iter()
            .find_map(|(part, l)| drawn_page(l).map(|_| self.paint(*part, &|n| said(l, "drawing-page-properties", n))))
            .or_else(|| named.map(|s| self.paint(SHARED, &|n| s.child("graphic-properties")?.attr(n))))
            .filter(|p| !p.is_none())
            .unwrap_or(Paint::Color(Rgba::WHITE))
    }

    fn paint(&self, part: usize, said: &dyn Fn(&str) -> Option<&'a str>) -> Paint {
        let a = said("draw:opacity").and_then(percent).unwrap_or(1.0);
        match said("draw:fill") {
            Some("solid") => color(said("draw:fill-color")).map_or(Paint::None, |c| Paint::Color(c.alpha(a))),
            Some("gradient") => said("draw:fill-gradient-name").and_then(|n| self.style(part, "gradient", n)).and_then(|g| self.gradient(g, a)).unwrap_or(Paint::None),
            Some("hatch") => {
                let h = said("draw:fill-hatch-name").and_then(|n| self.style(part, "hatch", n));
                let c = h.and_then(|h| color(h.attr("draw:color"))).unwrap_or(Rgba::BLACK);
                let solid = said("draw:fill-hatch-solid") == Some("true");
                let back = color(said("draw:fill-color")).filter(|_| solid).unwrap_or(Rgba::WHITE.alpha(0.0));
                Paint::Patt(c.alpha(a), back, "ltUpDiag".into())
            }
            Some("bitmap") => {
                let Some(id) = said("draw:fill-image-name").and_then(|n| self.style(part, "fill-image", n)).and_then(|i| self.file(i)) else { return Paint::None };
                let fit = match said("style:repeat") {
                    Some("stretch") => Fit::Stretch([0.0; 4]),
                    _ => Fit::Tile { by: (0.0, 0.0), scale: (1.0, 1.0), mirror: (false, false), from: if self.o.office { "tl" } else { "ctr" }.into() },
                };
                Paint::Pict(Arc::new(Picture { id, crop: [0.0; 4], fit, alpha: a, change: Vec::new() }))
            }
            _ => Paint::None,
        }
    }
    /// The zip's part something points at ("Pictures/1.png", "./ObjectReplacements/Object 1").
    fn file(&self, e: El) -> Option<usize> {
        let h = e.attr("xlink:href")?.trim_start_matches("./");
        self.o.zip.find(h).or_else(|| self.o.zip.find(&h.replace("%20", " ")))
    }
    fn gradient(&self, g: El, a: f32) -> Option<Paint> {
        // (a colour's strength: down to white where PowerPoint wrote it, down to black where LibreOffice did)
        let shade = |c: Rgba, n: &str| {
            let k = g.attr(n).and_then(percent).unwrap_or(1.0).clamp(0.0, 1.0);
            let one = |v: f32| v * k + if self.o.office { 1.0 - k } else { 0.0 };
            Rgba { r: one(c.r), g: one(c.g), b: one(c.b), a }
        };
        let kind = g.attr("draw:style").unwrap_or("linear");
        let (from, to) = (shade(color(g.attr("draw:start-color"))?, "draw:start-intensity"), shade(color(g.attr("draw:end-color"))?, "draw:end-intensity"));
        // (newer ones have as many colours as wanted, one after another)
        let mut stops: Vec<(f32, Rgba)> = g.every("gradient-stop").filter_map(|s| Some((s.rel("offset")?.parse::<f32>().ok()?, color(s.rel("color-value"))?.alpha(a)))).collect();
        if stops.len() < 2 {
            stops = vec![(0.0, from), (1.0, to)];
        }
        let edge = g.attr("draw:border").and_then(percent).unwrap_or(0.0).clamp(0.0, 0.99);
        stops.iter_mut().for_each(|s| s.0 = edge + s.0 * (1.0 - edge));
        let turned = g.attr("draw:angle").map_or(0.0, |v| match v.strip_suffix("deg") {
            Some(d) => d.parse().unwrap_or(0.0),
            None if v.ends_with("rad") => v.trim_end_matches("rad").parse::<f32>().unwrap_or(0.0).to_degrees(),
            None => v.parse::<f32>().unwrap_or(0.0) / 10.0,
        });
        // (it runs downwards, turned the other way than the clock)
        let line = Way::Line { angle: 90.0 - turned, scaled: false };
        let way = match kind {
            "linear" => line,
            "axial" => {
                // (from the middle to both edges)
                let half: Vec<(f32, Rgba)> = stops.iter().map(|s| (0.5 + s.0 / 2.0, s.1)).collect();
                stops = half.iter().rev().map(|s| (1.0 - s.0, s.1)).chain(half.iter().copied()).collect();
                line
            }
            _ => {
                let at = |n: &str| g.attr(n).and_then(percent).unwrap_or(0.5).clamp(0.0, 1.0);
                let (x, y) = (at("draw:cx"), at("draw:cy"));
                // (from the edges to the middle, ours from the middle on)
                stops = stops.iter().rev().map(|s| (1.0 - s.0, s.1)).collect();
                Way::Out { round: matches!(kind, "radial" | "ellipsoid"), from: [x, y, 1.0 - x, 1.0 - y] }
            }
        };
        Some(Paint::Grad(Arc::new(Gradient { stops, way, turns: true })))
    }

    fn line(&self, part: usize, all: &[El<'a>]) -> Option<Line> {
        let kind = drawn(all, "draw:stroke").filter(|s| *s != "none")?;
        let width = drawn(all, "svg:stroke-width").and_then(length).unwrap_or(0.0).max(0.25);
        let c = color(drawn(all, "svg:stroke-color")).unwrap_or(Rgba::BLACK).alpha(drawn(all, "svg:stroke-opacity").and_then(percent).unwrap_or(1.0));
        let mut dash = Vec::new();
        if let Some(d) = (kind == "dash").then(|| drawn(all, "draw:stroke-dash")).flatten().and_then(|n| self.style(part, "stroke-dash", n)) {
            let own = |n: &str| d.attr(n).and_then(|v| percent(v).or_else(|| length(v).map(|v| v / width)));
            let gap = own("draw:distance").unwrap_or(1.0);
            for (n, l) in [("draw:dots1", "draw:dots1-length"), ("draw:dots2", "draw:dots2-length")] {
                let count = d.attr(n).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(20);
                (0..count).for_each(|_| dash.extend([own(l).unwrap_or(1.0).max(0.05), gap.max(0.05)]));
            }
        }
        let end = |n: &str| {
            let shape = drawn(all, &format!("draw:marker-{n}")).filter(|m| !m.is_empty())?.to_lowercase();
            let wide = drawn(all, &format!("draw:marker-{n}-width")).and_then(length).map_or(3.0, |w| (w / width).clamp(1.5, 12.0));
            let shape = if shape.contains("circle") || shape.contains("oval") { "oval" } else if shape.contains("square") || shape.contains("diamond") { "diamond" } else { "triangle" };
            Some(End { shape: shape.into(), wide, long: wide })
        };
        Some(Line {
            width,
            paint: Paint::Color(c),
            dash,
            cap: match drawn(all, "svg:stroke-linecap") {
                Some("round") => Cap::Round,
                Some("square") => Cap::Square,
                _ => Cap::Flat,
            },
            join: match drawn(all, "draw:stroke-linejoin") {
                Some("miter" | "middle") => Join::Miter(8.0),
                Some("bevel") => Join::Bevel,
                _ => Join::Round,
            },
            head: end("start"),
            tail: end("end"),
        })
    }

    fn effects(&self, all: &[El<'a>]) -> Effects {
        let on = drawn(all, "draw:shadow") == Some("visible");
        let by = |n: &str| drawn(all, n).and_then(length);
        let shadow = on.then(|| Shadow {
            color: color(drawn(all, "draw:shadow-color")).unwrap_or(Rgba::new(128, 128, 128)).alpha(drawn(all, "draw:shadow-opacity").and_then(percent).unwrap_or(1.0)),
            blur: by("loext:shadow-blur").or(by("draw:shadow-blur")).unwrap_or(0.0),
            dx: by("draw:shadow-offset-x").unwrap_or(0.0),
            dy: by("draw:shadow-offset-y").unwrap_or(0.0),
            scale: (1.0, 1.0),
            from: (0.0, 0.0),
        });
        Effects { shadow, ..Effects::default() }
    }

    // ------------------------------------------------------------------------------------------------------------ things

    fn place(&self, e: El) -> Option<Place> {
        let get = |n: &str| e.attr(n).and_then(length);
        let within = |n: &str| e.child("text-box").and_then(|t| t.attr(n)).and_then(length);
        let (w, h) = (get("svg:width").or(within("fo:min-width")).unwrap_or(0.0).abs(), get("svg:height").or(within("fo:min-height")).unwrap_or(0.0).abs());
        let mut at = Place { x: get("svg:x").unwrap_or(0.0), y: get("svg:y").unwrap_or(0.0), w, h, ..Place::default() };
        // "rotate (0.52) translate (3cm 2cm)", one after another about the slide's corner
        if let Some(t) = e.attr("draw:transform") {
            let (mut m, mut turn) = ((at.x + w / 2.0, at.y + h / 2.0), 0.0f32);
            for f in t.split(')') {
                let Some((n, v)) = f.split_once('(') else { continue };
                let v: Vec<&str> = v.split([' ', ',']).filter(|v| !v.is_empty()).collect();
                match n.trim() {
                    "rotate" => {
                        let a = v.first().and_then(|v| v.trim_end_matches("rad").parse::<f32>().ok()).unwrap_or(0.0);
                        let (s, c) = a.sin_cos();
                        // (against the clock)
                        m = (m.0 * c + m.1 * s, m.1 * c - m.0 * s);
                        turn -= a.to_degrees();
                    }
                    "translate" => {
                        let by = |i: usize| v.get(i).and_then(|v| length(v)).unwrap_or(0.0);
                        m = (m.0 + by(0), m.1 + by(1));
                    }
                    _ => {}
                }
            }
            (at.x, at.y, at.turn) = (m.0 - w / 2.0, m.1 - h / 2.0, turn);
        }
        [at.x, at.y, at.w, at.h].iter().all(|v| v.is_finite()).then_some(at)
    }

    fn thing(&mut self, part: usize, e: El<'a>, deep: u8) {
        if deep > 40 || self.items.len() > 20_000 {
            return;
        }
        match e.name() {
            "g" | "a" => return e.all().for_each(|x| self.thing(part, x, deep + 1)),
            "frame" | "custom-shape" | "rect" | "ellipse" | "circle" | "line" | "connector" | "polyline" | "polygon" | "path" | "caption" | "measure" | "regular-polygon" => {}
            _ => return,
        }
        let mut shape = match e.attr("presentation:style-name") {
            Some(n) => self.chain(part, "presentation", Some(n)),
            None => self.chain(part, "graphic", e.attr("draw:style-name")),
        };
        shape.extend(self.style(part, "usual", "graphic"));
        let look = Look { part, shape, words: self.chain(part, "paragraph", e.attr("draw:text-style-name")), outline: e.attr("presentation:class") == Some("outline") };
        let Some(mut at) = self.place(e) else { return };
        let fill = self.paint(part, &|n| drawn(&look.shape, n));
        let line = self.line(part, &look.shape);
        let fx = self.effects(&look.shape);
        let get = |n: &str| e.attr(n).and_then(length).unwrap_or(0.0);
        let one = |path: Option<tiny_skia::Path>, fill: Shade| path.map(|path| vec![Outline { path, fill, stroke: true }]);
        let mut area = [0.0, 0.0, at.w, at.h];
        let mut turn = 0.0;
        let outlines = match e.name() {
            "frame" => {
                // (what is in it: words, a table, a picture; an object of another program has a picture of itself beside it)
                if let Some(t) = e.child("table") {
                    return self.table(part, t, at);
                }
                if let Some(t) = e.child("text-box") {
                    let text = self.text(&look, t, area, true, at.h);
                    self.items.push(Item { at, shape: Vec::new(), fill, line, fx, text });
                    return;
                }
                let pictures = || e.every("image").filter_map(|i| self.file(i));
                let Some(id) = pictures().find(|i| !self.o.zip.name(*i).to_lowercase().ends_with(".svg")) else { return };
                let mut change = Vec::new();
                match drawn(&look.shape, "draw:color-mode") {
                    Some("greyscale") => change.push(Change::Gray),
                    Some("mono") => change.push(Change::TwoTone(0.5)),
                    Some("watermark") => change.push(Change::Light(0.5, -0.7)),
                    _ => {}
                }
                let (l, c) = (drawn(&look.shape, "draw:luminance").and_then(percent).unwrap_or(0.0), drawn(&look.shape, "draw:contrast").and_then(percent).unwrap_or(0.0));
                if l != 0.0 || c != 0.0 {
                    change.push(Change::Light(l, c));
                }
                let crop = drawn(&look.shape, "fo:clip").and_then(|c| self.cut(c, id)).unwrap_or([0.0; 4]);
                let alpha = drawn(&look.shape, "draw:image-opacity").and_then(percent).unwrap_or(1.0);
                match drawn(&look.shape, "style:mirror") {
                    Some(m) if m.contains("horizontal") => at.flip_h = true,
                    Some(m) if m.contains("vertical") => at.flip_v = true,
                    _ => {}
                }
                let fill = Paint::Pict(Arc::new(Picture { id, crop, fit: Fit::Stretch([0.0; 4]), alpha, change }));
                self.items.push(Item { at, shape: Vec::new(), fill, line, fx, text: None });
                return;
            }
            "custom-shape" => {
                let g = e.child("enhanced-geometry");
                if let Some(g) = g {
                    at.flip_h = g.attr("draw:mirror-horizontal") == Some("true");
                    at.flip_v = g.attr("draw:mirror-vertical") == Some("true");
                    turn = g.attr("draw:text-rotate-angle").and_then(|v| v.parse().ok()).unwrap_or(0.0);
                }
                match g.and_then(|g| path::enhanced(g, at.w, at.h, line.is_some(), !fill.is_none())) {
                    Some((o, a)) => {
                        area = a;
                        Some(o)
                    }
                    None => {
                        // (one that is only named)
                        let n = g.and_then(|g| g.attr("draw:type")).unwrap_or("rectangle");
                        let n = n.strip_prefix("ooxml-").unwrap_or(match n {
                            "round-rectangle" => "roundRect",
                            "ellipse" | "circle" => "ellipse",
                            _ => "rect",
                        });
                        let s = crate::shapes::preset(n, at.w, at.h, &[]);
                        area = s.words;
                        Some(s.outlines)
                    }
                }
            }
            "ellipse" | "circle" => {
                // (its middle and how far it reaches, or its box)
                if e.attr("svg:width").is_none() {
                    let r = |n: &str| if e.attr(n).is_some() { get(n) } else { get("svg:r") };
                    let (rx, ry) = (r("svg:rx"), r("svg:ry"));
                    at = Place { x: get("svg:cx") - rx, y: get("svg:cy") - ry, w: rx * 2.0, h: ry * 2.0, ..at };
                }
                let s = crate::shapes::preset("ellipse", at.w, at.h, &[]);
                area = s.words;
                let angle = |n: &str| e.attr(n).and_then(|v| v.trim_end_matches("deg").parse::<f32>().ok());
                match (e.attr("draw:kind").unwrap_or("full"), angle("draw:start-angle"), angle("draw:end-angle")) {
                    ("full", ..) | (_, None, _) | (_, _, None) => Some(s.outlines),
                    (kind, Some(a), Some(b)) => {
                        // (against the clock from the right, in degrees)
                        let mut p = tiny_skia::PathBuilder::new();
                        let turn = (b - a).rem_euclid(360.0);
                        let on = |d: f32| (at.w / 2.0 * (1.0 + d.to_radians().cos()), at.h / 2.0 * (1.0 - d.to_radians().sin()));
                        (0..=48).for_each(|i| {
                            let q = on(a + turn * i as f32 / 48.0);
                            if i == 0 { p.move_to(q.0, q.1) } else { p.line_to(q.0, q.1) }
                        });
                        if kind == "section" {
                            p.line_to(at.w / 2.0, at.h / 2.0);
                        }
                        if kind != "arc" {
                            p.close();
                        }
                        one(p.finish(), if kind == "arc" { Shade::No } else { Shade::As })
                    }
                }
            }
            "line" | "connector" | "measure" => {
                let (a, b) = ((get("svg:x1"), get("svg:y1")), (get("svg:x2"), get("svg:y2")));
                at = Place { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs(), ..at };
                area = [0.0, 0.0, at.w, at.h];
                let (p, q) = ((a.0 - at.x, a.1 - at.y), (b.0 - at.x, b.1 - at.y));
                let mut path = tiny_skia::PathBuilder::new();
                path.move_to(p.0, p.1);
                let mid = (p.0 + q.0) / 2.0;
                match e.attr("draw:type") {
                    _ if !e.is("connector") => {}
                    Some("line" | "lines") => {}
                    Some("curve") => path.cubic_to(mid, p.1, mid, q.1, q.0, q.1),
                    // (from side to side, by a corner on the way)
                    _ => {
                        path.line_to(mid, p.1);
                        path.line_to(mid, q.1);
                    }
                }
                path.line_to(q.0, q.1);
                one(path.finish(), Shade::No)
            }
            "polyline" | "polygon" => one(e.attr("draw:points").and_then(|p| path::points(p, path::view(e, at.w, at.h), at.w, at.h, e.is("polygon"))), if e.is("polygon") { Shade::As } else { Shade::No }),
            "path" => {
                let d = e.attr("svg:d").unwrap_or("");
                one(path::svg(d, path::view(e, at.w, at.h), at.w, at.h), if d.trim_end().ends_with(['z', 'Z']) { Shade::As } else { Shade::No })
            }
            "rect" => {
                let r = get("draw:corner-radius").min(at.w.min(at.h) / 2.0);
                (r > 0.0).then(|| crate::shapes::preset("roundRect", at.w, at.h, &[("adj".into(), (r / at.w.min(at.h).max(0.01) * 100_000.0) as f64)]).outlines)
            }
            _ => None,
        };
        let mut text = self.text(&look, e, area, false, at.h);
        if let Some(t) = &mut text {
            t.turn = turn;
        }
        self.items.push(Item { at, shape: outlines.unwrap_or_default(), fill, line, fx, text });
    }

    /// "rect(0.1in, 0in, 0.2in, 0in)": what is cut off at the top, right, bottom and left, of the picture as large as it says
    /// it is; as parts of its size, from the left on.
    fn cut(&self, c: &str, id: usize) -> Option<[f32; 4]> {
        let v: Vec<f32> = c.trim().strip_prefix("rect(")?.trim_end_matches(')').split([',', ' ']).filter(|v| !v.is_empty()).map(|v| length(v).unwrap_or(0.0)).collect();
        let [t, r, b, l] = v[..] else { return None };
        if v.iter().all(|v| v.abs() < 0.01) {
            return None;
        }
        let (w, h) = natural(&self.o.zip.read(id)?)?;
        Some([l / w, t / h, r / w, b / h].map(|v| v.clamp(-5.0, 0.99)))
    }

    // ------------------------------------------------------------------------------------------------------------ words

    /// The words of a box, or none. `tall`: how high it is, for LibreOffice's shrinking to fit.
    fn text(&self, look: &Look<'a>, e: El<'a>, area: [f32; 4], frame: bool, tall: f32) -> Option<Text> {
        let mut paras = Vec::new();
        self.paras(look, e, &mut Vec::new(), 0, &mut Vec::new(), &mut paras);
        if paras.iter().all(|p| p.runs.is_empty()) {
            return None;
        }
        let g = |n: &str| drawn(&look.shape, n);
        let pad = |side: &str, usual: f32| g(&format!("fo:padding-{side}")).or(g("fo:padding")).and_then(length).unwrap_or(usual);
        // (LibreOffice's own when nothing is said: a quarter of a centimetre at the sides, half of that above and below)
        let inset = [pad("left", 7.09), pad("top", 3.54), pad("right", 7.09), pad("bottom", 3.54)];
        let columns = look.shape.iter().find_map(|s| s.child("graphic-properties")?.child("columns"));
        let mut t = Text {
            paras,
            area,
            inset,
            anchor: match g("draw:textarea-vertical-align") {
                Some("middle") => Anchor::Middle,
                Some("bottom") => Anchor::Bottom,
                _ => Anchor::Top,
            },
            centered: false,
            wrap: match g("fo:wrap-option") {
                Some(w) => w != "no-wrap" || frame && !self.o.office,
                None => frame || self.o.office,
            } && !(frame && !self.o.office && g("draw:auto-grow-width") == Some("true")),
            quarter: 0,
            turn: 0.0,
            columns: columns.map_or(1, |c| times(c, "fo:column-count") as u32).min(16),
            gap: columns.and_then(|c| c.attr("fo:column-gap")).and_then(length).unwrap_or(0.0),
            scale: 1.0,
            tighter: 0.0,
            warp: false,
        };
        if !t.wrap {
            t.centered = g("draw:textarea-horizontal-align") == Some("center");
        }
        // (it does not say how far it was shrunk: until it fits)
        if g("draw:fit-to-size") == Some("shrink-to-fit") {
            let (w, room) = (area[2] - area[0], tall - inset[1] - inset[3]);
            while t.scale > 0.25 && crate::text::lay(&t, w, tall).height > room + 0.5 {
                t.scale -= 0.05;
                t.tighter = 0.2f32.min(1.0 - t.scale);
            }
        }
        Some(t)
    }

    /// The paragraphs in an element, in lists and out of them. `counts`: how far each depth's numbers are.
    fn paras(&self, look: &Look<'a>, e: El<'a>, list: &mut Vec<Option<&'a str>>, item: usize, counts: &mut Vec<i32>, out: &mut Vec<Para>) {
        let mut item = item;
        for x in e.all() {
            match x.name() {
                "p" | "h" => {
                    // (only the first paragraph of an item has its mark)
                    out.push(self.para(look, x, list, if item == 1 { counts.last().copied() } else { None }));
                    item = 0;
                }
                "list" => {
                    let name = x.attr("text:style-name").or(list.last().copied().flatten());
                    list.push(name);
                    let level = name.and_then(|n| self.level(look.part, n, list.len()));
                    let from = level.and_then(|l| l.attr("text:start-value")).and_then(|v| v.parse::<i32>().ok()).unwrap_or(1);
                    counts.push(from - 1);
                    for i in x.all() {
                        match i.name() {
                            "list-item" => {
                                let Some(n) = counts.last_mut() else { break };
                                // (an item that holds nothing but a deeper list is no item of its own)
                                let own = i.all().next().is_some_and(|f| !f.is("list"));
                                match i.attr("text:start-value").and_then(|v| v.parse().ok()) {
                                    Some(v) => *n = v,
                                    None => *n += own as i32,
                                }
                                if list.len() < 12 {
                                    self.paras(look, i, list, own as usize, counts, out);
                                }
                            }
                            "list-header" if list.len() < 12 => self.paras(look, i, list, 0, counts, out),
                            _ => {}
                        }
                    }
                    counts.pop();
                    list.pop();
                }
                "section" | "numbered-paragraph" => self.paras(look, x, list, item, counts, out),
                _ => {}
            }
        }
    }
    /// How a list's paragraphs at a depth are marked.
    fn level(&self, part: usize, name: &str, deep: usize) -> Option<El<'a>> {
        let n = deep.to_string();
        self.style(part, "list-style", name)?.all().find(|l| l.attr("text:level") == Some(&n))
    }

    fn para(&self, look: &Look<'a>, e: El<'a>, list: &[Option<&'a str>], number: Option<i32>) -> Para {
        let part = look.part;
        // what holds for it, the nearest first
        let mut all = self.chain(part, "paragraph", e.attr("text:style-name"));
        all.extend(&look.words);
        let deep = list.len();
        let points = look.shape.iter().position(|s| s.attr("style:name").is_some_and(|n| n.ends_with("-outline1"))).filter(|_| look.outline && deep > 1);
        match points {
            // (LibreOffice: "Default-outline2" for the second depth)
            Some(i) => {
                all.extend(&look.shape[..i]);
                let n = look.shape[i].attr("style:name").unwrap_or("").trim_end_matches('1');
                let more = format!("{n}{deep}");
                match self.style(part, "presentation", &more) {
                    Some(s) => {
                        all.push(s);
                        all.extend(self.chain(part, "presentation", s.attr("style:parent-style-name")));
                        all.extend(self.style(part, "usual", "graphic"));
                    }
                    None => all.extend(&look.shape[i..]),
                }
            }
            None => all.extend(&look.shape),
        }
        all.extend(self.style(part, "usual", "paragraph"));
        let p = |n: &str| said(&all, "paragraph-properties", n);
        let by = |n: &str| p(n).and_then(length);
        let rtl = matches!(p("style:writing-mode"), Some("rl-tb" | "rl"));
        let mut runs: Vec<Run> = Vec::new();
        let mut near: Vec<El> = Vec::new();
        self.runs(e, part, &mut near, &mut all.clone(), &mut Some((&mut runs, rtl)), &mut Vec::new());
        // (what its last span looks like is its end: an empty line there is as high as that)
        let last = e.every("span").last().map(|s| self.chain(part, "text", s.attr("text:style-name"))).unwrap_or_default();
        let mark = Arc::new(self.letters(part, &last.iter().chain(&all).copied().collect::<Vec<_>>(), false, rtl));

        let level = list.last().copied().flatten().and_then(|n| self.level(part, n, deep));
        let how = level.and_then(|l| l.child("list-level-properties"));
        let own = |n: &str| how.and_then(|h| h.attr(n)).and_then(length);
        // (PowerPoint says the same in the list and in the paragraph; LibreOffice adds the two)
        let (mut start, mut indent) = (by("fo:margin-left"), by("fo:text-indent").unwrap_or(0.0));
        if !self.o.office || start.is_none() {
            let (a, b) = match how.and_then(|h| h.child("list-level-label-alignment")) {
                Some(l) => {
                    let get = |n: &str| l.attr(n).and_then(length).unwrap_or(0.0);
                    (get("fo:margin-left"), get("fo:text-indent"))
                }
                None => {
                    let (room, wide) = (own("text:space-before").unwrap_or(0.0), own("text:min-label-width").unwrap_or(0.0));
                    (room + wide, -wide)
                }
            };
            start = Some(start.unwrap_or(0.0) + a);
            indent += b;
        }
        let numbered = p("text:enable-numbering") != Some("false") && !runs.is_empty();
        let bullet = number.filter(|_| numbered).and_then(|n| self.bullet(part, level?, runs.first().map_or(&mark, |r| &r.style), n));
        let margin = |n: &str| match p(n) {
            Some(v) => percent(v).map(Space::Part).or_else(|| length(v).map(Space::Points)),
            None => None,
        };
        let tabs = all.iter().find_map(|s| s.child("paragraph-properties")?.child("tab-stops")).into_iter().flat_map(|t| t.every("tab-stop")).filter_map(|t| {
            Some((
                t.attr("style:position").and_then(length)? + start.unwrap_or(0.0) * (!self.o.office) as u8 as f32,
                match t.attr("style:type") {
                    Some("center") => Align::Center,
                    Some("right" | "char") => Align::Right,
                    _ => Align::Left,
                },
            ))
        });
        Para {
            runs,
            rtl,
            align: match p("fo:text-align") {
                Some("center") => Align::Center,
                Some("justify") => Align::Both,
                Some("left") => Align::Left,
                Some("right") => Align::Right,
                // (from where it is written)
                Some("end") => if rtl { Align::Left } else { Align::Right },
                _ => if rtl { Align::Right } else { Align::Left },
            },
            start: start.unwrap_or(0.0),
            end: by("fo:margin-right").unwrap_or(0.0),
            indent,
            line: margin("fo:line-height").or_else(|| by("style:line-height-at-least").map(Space::Points)).unwrap_or(Space::Part(1.0)),
            before: margin("fo:margin-top").unwrap_or(Space::Points(0.0)),
            after: margin("fo:margin-bottom").unwrap_or(Space::Points(0.0)),
            bullet,
            tabs: tabs.collect(),
            tab: by("style:tab-stop-distance").filter(|t| *t > 1.0).unwrap_or(if self.o.office { 72.0 } else { 35.43 }),
            mark,
        }
    }

    fn bullet(&self, part: usize, l: El<'a>, letters: &Arc<Style>, n: i32) -> Option<Bullet> {
        let mut s = Style { underline: Underline::None, strike: 0, ..(**letters).clone() };
        let own = l.child("text-properties");
        if let Some(t) = own {
            if let Some(k) = t.attr("fo:font-size").and_then(percent) {
                s.size *= k;
            }
            if let Some(c) = color(t.attr("fo:color")) {
                s.fill = Paint::Color(c);
            }
            if let Some(f) = self.font(part, t, "fo:font-family", "style:font-name") {
                (s.latin, s.complex) = (f.clone(), f);
            }
        }
        if let Some(k) = l.attr("text:bullet-relative-size").and_then(percent) {
            s.size *= k;
        }
        let around = |b: String| format!("{}{b}{}", l.attr("style:num-prefix").unwrap_or(""), l.attr("style:num-suffix").unwrap_or(""));
        let (text, picture) = match l.name() {
            "list-level-style-bullet" => (around(l.attr("text:bullet-char").filter(|c| !c.trim().is_empty())?.into()), None),
            "list-level-style-image" => ("•".into(), Some(self.file(l)?)),
            _ => {
                let kind = match l.attr("style:num-format").filter(|f| !f.is_empty())? {
                    "a" => "alphaLcPlain",
                    "A" => "alphaUcPlain",
                    "i" => "romanLcPlain",
                    "I" => "romanUcPlain",
                    _ => "arabicPlain",
                };
                (around(crate::pptx::numbered(kind, n)), None)
            }
        };
        Some(Bullet { text, style: Arc::new(s), picture })
    }

    /// The words of a paragraph with their looks (`near`: the styles of the spans they are in, `far`: those of the paragraph);
    /// or, without a place for them, only as they are read.
    fn runs(&self, e: El<'a>, part: usize, near: &mut Vec<El<'a>>, far: &mut Vec<El<'a>>, out: &mut Option<(&mut Vec<Run>, bool)>, plain: &mut Vec<String>) {
        e.pieces(|p| {
            let x = match p {
                Piece::Text(t) => {
                    // (any number of spaces and new lines in the file is one space, and none at the beginning)
                    let empty = match out {
                        Some((r, _)) => r.last().is_none_or(|r| r.text.ends_with([' ', '\n'])),
                        None => plain.last().is_none_or(|t| t.ends_with([' ', '\n'])),
                    };
                    let mut s = String::with_capacity(t.len());
                    let mut was = empty;
                    for c in t.chars() {
                        let blank = matches!(c, ' ' | '\t' | '\r' | '\n');
                        if !(blank && was) {
                            s.push(if blank { ' ' } else { c });
                        }
                        was = blank;
                    }
                    return self.put(&s, part, near, far, out, plain);
                }
                Piece::El(x) => x,
            };
            let mut put = |s: &str| self.put(s, part, near, far, out, plain);
            match x.name() {
                "span" | "a" => {
                    let own = self.chain(part, "text", x.attr("text:style-name"));
                    let n = own.len();
                    near.splice(0..0, own);
                    self.runs(x, part, near, far, out, plain);
                    near.drain(..n);
                }
                "s" => put(&" ".repeat(times(x, "text:c"))),
                "tab" => put("\t"),
                "line-break" => put("\n"),
                "page-number" => put(&(self.n + 1).to_string()),
                "page-count" => put(&self.o.pages.len().to_string()),
                "header" | "footer" | "date-time" => {
                    // (what the slide says stands there)
                    let (user, decl) = (format!("presentation:use-{}-name", x.name()), format!("{}-decl", x.name()));
                    let name = self.page.attr(&user);
                    let show = self.o.parts[0].root().child("body").and_then(|b| b.child("presentation"));
                    if let Some(d) = show.and_then(|s| s.all().find(|d| d.is(&decl) && d.attr("presentation:name") == name)) {
                        put(&d.text());
                    }
                }
                "note" | "annotation" | "annotation-end" | "ruby-text" => {}
                _ => self.runs(x, part, near, far, out, plain),
            }
        });
    }
    fn put(&self, t: &str, part: usize, near: &[El<'a>], far: &[El<'a>], out: &mut Option<(&mut Vec<Run>, bool)>, plain: &mut Vec<String>) {
        let Some((runs, rtl)) = out else { return plain.push(t.into()) };
        if t.is_empty() {
            return;
        }
        let all: Vec<El> = near.iter().chain(far).copied().collect();
        let has = t.chars().any(arabic);
        let other = t.chars().any(|c| c.is_alphabetic() && !arabic(c));
        if self.o.office {
            // (it says one language, as in its own files)
            let right = all.iter().filter_map(|s| s.child("text-properties")).find_map(|p| match p.attr("style:language-complex") {
                Some(l) => Some(matches!(l, "ar" | "he" | "fa" | "ur" | "yi")),
                None => p.attr("fo:language").map(|_| false),
            });
            return runs.push(Run { text: t.into(), style: Arc::new(self.letters(part, &all, has, right.unwrap_or(has))) });
        }
        // (LibreOffice has another size and weight for Arabic letters: the text is cut where they begin and end)
        let mut from = 0;
        let mut is = has && !(other && t.chars().find(|c| c.is_alphabetic()).is_some_and(|c| !arabic(c)));
        for (i, c) in t.char_indices().chain([(t.len(), ' ')]) {
            let now = if i == t.len() { !is } else if arabic(c) { true } else if c.is_alphabetic() { false } else { is };
            if now != is {
                if i > from {
                    runs.push(Run { text: t[from..i].into(), style: Arc::new(self.letters(part, &all, is, is || *rtl && !other)) });
                }
                (from, is) = (i, now);
            }
        }
    }

    fn font(&self, part: usize, t: El<'a>, family: &str, name: &str) -> Option<Arc<str>> {
        let f = t.attr(family).or_else(|| t.attr(name).and_then(|n| self.style(part, "font", n).and_then(|f| f.attr("svg:font-family")).or(Some(n))))?;
        let f = f.split(',').next()?.trim().trim_matches(['\'', '"']);
        (!f.is_empty()).then(|| crate::fonts::named(f, None))
    }
    /// How letters look by all that holds for them, the nearest first. Arabic letters can have their own font, size and weight.
    fn letters(&self, part: usize, all: &[El<'a>], arabic: bool, right: bool) -> Style {
        let t = |n: &str| said(all, "text-properties", n);
        let own = |n: &str| if arabic { t(&format!("{}-complex", n.replace("fo:", "style:"))).or_else(|| t(n)) } else { t(n) };
        let size = |n: &str| {
            let mut k = 1.0;
            for v in all.iter().filter_map(|s| s.child("text-properties")?.attr(n)) {
                match percent(v) {
                    Some(p) => k *= p,
                    None => return length(v).map(|v| v * k),
                }
            }
            None
        };
        let size = if arabic { size("style:font-size-complex").or_else(|| size("fo:font-size")) } else { size("fo:font-size") }.unwrap_or(18.0);
        let face = |a: &str, b: &str| all.iter().filter_map(|s| s.child("text-properties")).find_map(|p| self.font(part, p, a, b));
        let latin = face("fo:font-family", "style:font-name").unwrap_or_else(|| "Arial".into());
        let kind = |line: &str| t(&format!("style:text-{line}-style")).filter(|s| *s != "none");
        let double = |line: &str| t(&format!("style:text-{line}-type")) == Some("double");
        // "0.03in 0.03in 0pc #000000"; LibreOffice's are always grey, and larger for larger letters
        let shadow = t("fo:text-shadow").filter(|s| *s != "none").map(|s| {
            let by: Vec<f32> = s.split_whitespace().filter_map(length).collect();
            let own = 0.75 + size / 24.0;
            let (dx, dy, blur) = if self.o.office { (by.first().copied().unwrap_or(own), by.get(1).copied().unwrap_or(own), by.get(2).copied().unwrap_or(0.0)) } else { (own, own, 0.0) };
            Shadow { color: color(s.split_whitespace().last()).unwrap_or(Rgba::new(128, 128, 128)), blur, dx, dy, scale: (1.0, 1.0), from: (0.0, 0.0) }
        });
        let fill = color(t("fo:color")).unwrap_or(Rgba::BLACK);
        let hollow = t("style:text-outline") == Some("true");
        Style {
            size,
            bold: own("fo:font-weight").is_some_and(|w| w == "bold" || w.parse::<u32>().is_ok_and(|w| w > 550)),
            italic: matches!(own("fo:font-style"), Some("italic" | "oblique")),
            underline: match kind("underline") {
                None => Underline::None,
                Some(_) if double("underline") => Underline::Double,
                Some("dotted") => Underline::Dotted,
                Some(s) if s.contains("dash") => Underline::Dashed,
                Some("wave") => Underline::Wavy,
                Some(_) => if t("style:text-underline-width") == Some("bold") { Underline::Heavy } else { Underline::Single },
            },
            strike: if kind("line-through").is_none() { 0 } else if double("line-through") { 2 } else { 1 },
            fill: if hollow { Paint::None } else { Paint::Color(fill) },
            line: hollow.then(|| Line { width: 0.75, paint: Paint::Color(fill), dash: Vec::new(), cap: Cap::Flat, join: Join::Round, head: None, tail: None }),
            fx: Arc::new(Effects { shadow, ..Effects::default() }),
            behind: color(t("fo:background-color")),
            complex: face("style:font-family-complex", "style:font-name-complex").unwrap_or_else(|| latin.clone()),
            east: face("style:font-family-asian", "style:font-name-asian").unwrap_or_default(),
            latin,
            raise: t("style:text-position").map_or(0.0, |p| match p.split_whitespace().next() {
                Some("super") => 0.33,
                Some("sub") => -0.33,
                Some(v) => percent(v).unwrap_or(0.0),
                None => 0.0,
            }),
            spread: t("fo:letter-spacing").and_then(length).unwrap_or(0.0),
            caps: match (t("fo:text-transform"), t("fo:font-variant")) {
                (Some("uppercase"), _) => Caps::All,
                (_, Some("small-caps")) => Caps::Small,
                _ => Caps::No,
            },
            kern: t("style:letter-kerning") == Some("true"),
            right,
        }
    }

    // ------------------------------------------------------------------------------------------------------------ tables

    fn table(&mut self, part: usize, t: El<'a>, at: Place) {
        // (rows and columns may be in groups; one can stand for many)
        fn flat<'a>(e: El<'a>, name: &'static str, out: &mut Vec<El<'a>>) {
            for x in e.all() {
                if x.is(name) {
                    let n = times(x, "table:number-columns-repeated").max(times(x, "table:number-rows-repeated"));
                    out.extend(std::iter::repeat_n(x, n));
                } else if x.name().starts_with("table-") && !x.is("table-cell") && out.len() < 4000 {
                    flat(x, name, out);
                }
            }
        }
        let (mut cols, mut rows) = (Vec::new(), Vec::new());
        flat(t, "table-column", &mut cols);
        flat(t, "table-row", &mut rows);
        let (nc, nr) = (cols.len(), rows.len());
        if nc == 0 || nr == 0 || nc * nr > 20_000 {
            return;
        }
        let sized = |e: &El<'a>, family: &str, kind: &str, a: &str| said(&self.chain(part, family, e.attr("table:style-name")), kind, a).and_then(length);
        let wide: Vec<f32> = cols.iter().map(|c| sized(c, "table-column", "table-column-properties", "style:column-width").unwrap_or(at.w / nc as f32)).collect();
        let mut high: Vec<f32> = rows.iter().map(|r| sized(r, "table-row", "table-row-properties", "style:row-height").or_else(|| sized(r, "table-row", "table-row-properties", "style:min-row-height")).unwrap_or(0.0)).collect();
        // the look all of it has, by its first and last rows and columns and every second one
        let whole = t.attr("table:template-name").and_then(|n| self.style(part, "table-template", n));
        let on = |n: &str| t.attr(n) == Some("true");
        struct Cell<'a> {
            r: usize,
            c: usize,
            rs: usize,
            cs: usize,
            all: Vec<El<'a>>,
            text: Option<Text>,
        }
        let mut cells: Vec<Cell> = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            let mut c = 0;
            for x in row.all() {
                let n = times(x, "table:number-columns-repeated");
                if x.is("table-cell") {
                    for _ in 0..n.min(nc.saturating_sub(c)) {
                        let mut all = self.chain(part, "table-cell", x.attr("table:style-name").or(row.attr("table:default-cell-style-name")).or(cols[c].attr("table:default-cell-style-name")));
                        if let Some(w) = whole {
                            let names = [
                                (on("table:use-first-row-styles") && r == 0, "first-row"),
                                (on("table:use-last-row-styles") && r + 1 == nr, "last-row"),
                                (on("table:use-first-column-styles") && c == 0, "first-column"),
                                (on("table:use-last-column-styles") && c + 1 == nc, "last-column"),
                                (on("table:use-banding-rows-styles"), if (r - on("table:use-first-row-styles") as usize * (r > 0) as usize) % 2 == 0 { "odd-rows" } else { "even-rows" }),
                                (true, "body"),
                            ];
                            for l in names.iter().filter(|n| n.0).filter_map(|n| w.child(n.1)) {
                                all.extend(self.chain(part, "table-cell", l.attr("table:style-name").or(l.attr("text:style-name"))));
                            }
                        }
                        all.extend(self.style(part, "usual", "graphic"));
                        let (rs, cs) = (times(x, "table:number-rows-spanned").min(nr - r), times(x, "table:number-columns-spanned").min(nc - c));
                        let w: f32 = wide[c..c + cs].iter().sum();
                        let look = Look { part, shape: all.clone(), words: Vec::new(), outline: false };
                        let text = self.text(&look, x, [0.0, 0.0, w, 1.0], true, 1.0);
                        if let Some(t) = text.as_ref().filter(|_| rs == 1) {
                            high[r] = high[r].max(crate::text::lay(t, w, 1.0).height + t.inset[1] + t.inset[3]);
                        }
                        cells.push(Cell { r, c, rs, cs, all, text });
                        c += 1;
                    }
                } else if x.is("covered-table-cell") {
                    c += n;
                }
            }
        }
        let sums = |v: &[f32]| v.iter().scan(0.0, |s, x| { let was = *s; *s += x; Some(was) }).chain([v.iter().sum()]).collect::<Vec<f32>>();
        let (xs, ys) = (sums(&wide), sums(&high));
        let rtl = said(&self.chain(part, "table", t.attr("table:style-name")), "table-properties", "style:writing-mode") == Some("rl-tb");
        let mut lines = Vec::new();
        for c in cells {
            let (w, h) = (xs[c.c + c.cs] - xs[c.c], ys[c.r + c.rs] - ys[c.r]);
            let x = at.x + if rtl { xs[nc] - xs[c.c + c.cs] } else { xs[c.c] };
            let y = at.y + ys[c.r];
            let mut fill = self.paint(part, &|n| drawn(&c.all, n));
            if let (true, Some(b)) = (fill.is_none(), color(said(&c.all, "table-cell-properties", "fo:background-color"))) {
                fill = Paint::Color(b);
            }
            let mut text = c.text;
            if let Some(t) = &mut text {
                t.area = [0.0, 0.0, w, h];
            }
            self.items.push(Item { at: Place { x, y, w, h, ..Place::default() }, shape: Vec::new(), fill, line: None, fx: Effects::default(), text });
            // "0.03cm solid #ffffff"
            for (side, a, b) in [("left", (0.0, 0.0), (0.0, h)), ("right", (w, 0.0), (w, h)), ("top", (0.0, 0.0), (w, 0.0)), ("bottom", (0.0, h), (w, h))] {
                let one = |n: &str| ["paragraph-properties", "table-cell-properties", "graphic-properties"].iter().find_map(|k| said(&c.all, k, n));
                let Some(v) = one(&format!("fo:border-{side}")).or_else(|| one("fo:border")) else { continue };
                let mut v = v.split_whitespace();
                let (Some(width), Some(kind), Some(c)) = (v.next().and_then(length), v.next(), color(v.next())) else { continue };
                if kind == "none" || width <= 0.0 {
                    continue;
                }
                let mut p = tiny_skia::PathBuilder::new();
                p.move_to(a.0, a.1);
                p.line_to(b.0, b.1);
                let Some(path) = p.finish() else { continue };
                let line = Line { width, paint: Paint::Color(c), dash: Vec::new(), cap: Cap::Flat, join: Join::Miter(8.0), head: None, tail: None };
                lines.push(Item { at: Place { x, y, w, h, ..Place::default() }, shape: vec![Outline { path, fill: Shade::No, stroke: true }], fill: Paint::None, line: Some(line), fx: Effects::default(), text: None });
            }
        }
        self.items.append(&mut lines);
    }
}

/// The page's own background, when it has one.
fn drawn_page<'a>(l: &[El<'a>]) -> Option<&'a str> {
    said(l, "drawing-page-properties", "draw:fill").filter(|f| *f != "none")
}

/// How large a picture says it is, in points.
fn natural(b: &[u8]) -> Option<(f32, f32)> {
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().ok()?.into_dimensions().ok()?;
    let be = |i: usize| Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as f32);
    // points on paper for each of its own (96 to an inch when it does not say)
    let mut k = (0.75, 0.75);
    if b.starts_with(&[0xFF, 0xD8, 0xFF, 0xE0]) && b.get(6..11) == Some(b"JFIF\0") && b.len() > 18 {
        let (x, y) = (u16::from_be_bytes([b[14], b[15]]) as f32, u16::from_be_bytes([b[16], b[17]]) as f32);
        let one = match b[13] {
            1 => 72.0,
            2 => 72.0 / 2.54,
            _ => 0.0,
        };
        if one > 0.0 && x > 1.0 && y > 1.0 {
            k = (one / x, one / y);
        }
    } else if let Some(i) = b.windows(4).take(4096).position(|w| w == b"pHYs") {
        if let (Some(x), Some(y), Some(1)) = (be(i + 4), be(i + 8), b.get(i + 12)) {
            if x > 1.0 && y > 1.0 {
                k = (72.0 / 0.0254 / x, 72.0 / 0.0254 / y);
            }
        }
    }
    (w > 0 && h > 0).then_some((w as f32 * k.0, h as f32 * k.1))
}

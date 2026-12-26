//! The outlines of shapes: DrawingML's own ("roundRect", "wedgeRectCallout", ...) as it reckons them, from a table
//! (src/presets.txt: name, the numbers a person can drag, the numbers made of them, the room for words, the paths), and
//! those a person drew; the arrows at the ends of lines; the small squares patterns are made of.
use std::collections::HashMap;

use tiny_skia::{Path, PathBuilder, PathSegment};

use crate::scene::{Line, Outline, Shade};
use crate::xml::El;

/// A shape in its box: its outlines, and the part of it that is for words (left, top, right, bottom).
pub struct Shape {
    pub outlines: Vec<Outline>,
    pub words: [f32; 4],
}

/// The numbers a shape is reckoned with, by name.
struct Guides<'a> {
    own: Vec<(&'a str, f64)>,
    w: f64,
    h: f64,
}
impl Guides<'_> {
    /// A number: one of its own, one every shape has ("hc": half across), or the number itself.
    fn get(&self, n: &str) -> f64 {
        if let Some(v) = self.own.iter().rev().find(|g| g.0 == n) {
            return v.1;
        }
        let (w, h) = (self.w, self.h);
        let s = w.min(h);
        let part = |p: &str, of: f64| p.parse::<f64>().ok().filter(|d| *d > 0.0).map(|d| of / d);
        match n {
            "l" | "t" => 0.0,
            "r" | "w" => w,
            "b" | "h" => h,
            "hc" => w / 2.0,
            "vc" => h / 2.0,
            "ss" => s,
            "ls" => w.max(h),
            "cd2" => 10_800_000.0,
            "cd4" => 5_400_000.0,
            "cd8" => 2_700_000.0,
            "3cd4" => 16_200_000.0,
            "3cd8" => 8_100_000.0,
            "5cd8" => 13_500_000.0,
            "7cd8" => 18_900_000.0,
            _ => n
                .strip_prefix("ssd")
                .and_then(|p| part(p, s))
                .or_else(|| n.strip_prefix("wd").and_then(|p| part(p, w)))
                .or_else(|| n.strip_prefix("hd").and_then(|p| part(p, h)))
                .or_else(|| n.parse().ok())
                .unwrap_or(0.0),
        }
    }
    /// "*/ w adj 100000"
    fn reckon(&self, f: &str) -> f64 {
        let mut p = f.split_whitespace();
        let op = p.next().unwrap_or("");
        let mut v = || p.next().map_or(0.0, |n| self.get(n));
        let (x, y, z) = (v(), v(), v());
        let rad = |a: f64| (a / 60_000.0).to_radians();
        let deg = |a: f64| a.to_degrees() * 60_000.0;
        let r = match op {
            "val" => x,
            "*/" => if z == 0.0 { 0.0 } else { x * y / z },
            "+-" => x + y - z,
            "+/" => if z == 0.0 { 0.0 } else { (x + y) / z },
            "?:" => if x > 0.0 { y } else { z },
            "abs" => x.abs(),
            "at2" => deg(y.atan2(x)),
            "cat2" => x * z.atan2(y).cos(),
            "sat2" => x * z.atan2(y).sin(),
            "cos" => x * rad(y).cos(),
            "sin" => x * rad(y).sin(),
            "tan" => x * rad(y).tan(),
            "max" => x.max(y),
            "min" => x.min(y),
            "mod" => (x * x + y * y + z * z).sqrt(),
            "pin" => if y < x { x } else if y > z { z } else { y },
            "sqrt" => x.max(0.0).sqrt(),
            _ => 0.0,
        };
        if r.is_finite() { r } else { 0.0 }
    }
}

/// A path as it is drawn: the pen's place is needed by the arcs, which go on from it.
struct Drawn {
    b: PathBuilder,
    at: (f64, f64),
    sx: f64,
    sy: f64,
}
impl Drawn {
    fn new(sx: f64, sy: f64) -> Drawn {
        Drawn { b: PathBuilder::new(), at: (0.0, 0.0), sx, sy }
    }
    fn to(&self, x: f64, y: f64) -> (f32, f32) {
        ((x * self.sx) as f32, (y * self.sy) as f32)
    }
    fn go(&mut self, x: f64, y: f64) {
        let p = self.to(x, y);
        self.b.move_to(p.0, p.1);
        self.at = (x, y);
    }
    fn line(&mut self, x: f64, y: f64) {
        let p = self.to(x, y);
        self.b.line_to(p.0, p.1);
        self.at = (x, y);
    }
    fn quad(&mut self, a: (f64, f64), x: (f64, f64)) {
        let (a, p) = (self.to(a.0, a.1), self.to(x.0, x.1));
        self.b.quad_to(a.0, a.1, p.0, p.1);
        self.at = x;
    }
    fn cubic(&mut self, a: (f64, f64), b: (f64, f64), x: (f64, f64)) {
        let (a, b, p) = (self.to(a.0, a.1), self.to(b.0, b.1), self.to(x.0, x.1));
        self.b.cubic_to(a.0, a.1, b.0, b.1, p.0, p.1);
        self.at = x;
    }
    /// A part of an ellipse from where the pen is; the angles are those a person sees, not the ellipse's own.
    fn arc(&mut self, wr: f64, hr: f64, from: f64, by: f64) {
        if wr == 0.0 && hr == 0.0 {
            return;
        }
        let own = |a: f64| {
            let r = (a / 60_000.0).to_radians();
            // (on an axis both are the same: reckoned, a hair below 0 would be a whole turn more)
            if (a / 5_400_000.0).fract().abs() < 1e-9 {
                return r;
            }
            let turns = (r / std::f64::consts::TAU).floor() * std::f64::consts::TAU;
            let v = (wr * r.sin()).atan2(hr * r.cos());
            (if v < 0.0 { v + std::f64::consts::TAU } else { v }) + turns
        };
        let by = by.clamp(-21_600_000.0, 21_600_000.0);
        let (a, mut e) = (own(from), own(from + by));
        if by.abs() >= 21_600_000.0 {
            e = a + by.signum() * std::f64::consts::TAU;
        } else if by > 0.0 && e < a {
            e += std::f64::consts::TAU;
        } else if by < 0.0 && e > a {
            e -= std::f64::consts::TAU;
        }
        let (cx, cy) = (self.at.0 - wr * a.cos(), self.at.1 - hr * a.sin());
        let n = ((e - a).abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0) as usize;
        let step = (e - a) / n as f64;
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        for i in 0..n {
            let (s, t) = (a + step * i as f64, a + step * (i + 1) as f64);
            let p = |u: f64, d: f64| (cx + wr * (u.cos() - d * u.sin()), cy + hr * (u.sin() + d * u.cos()));
            self.cubic(p(s, k), p(t, -k), p(t, 0.0));
        }
    }
    fn close(&mut self) {
        self.b.close();
    }
}

fn shade(v: Option<&str>) -> Shade {
    match v {
        Some("none") => Shade::No,
        Some("lighten") => Shade::By(0.4),
        Some("lightenLess") => Shade::By(0.2),
        Some("darken") => Shade::By(-0.4),
        Some("darkenLess") => Shade::By(-0.2),
        _ => Shade::As,
    }
}

/// The table, by name (looked through once).
fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: std::sync::OnceLock<HashMap<&str, &str>> = std::sync::OnceLock::new();
    T.get_or_init(|| include_str!("presets.txt").lines().filter_map(|l| l.split_once('|')).collect())
}

/// One of DrawingML's shapes `w` by `h` points large. `drag`: the numbers a person dragged, by name. One that is not in the
/// table is its box.
pub fn preset(name: &str, w: f32, h: f32, drag: &[(String, f64)]) -> Shape {
    let line = table().get(name).or_else(|| table().get(same(name))).copied().unwrap_or("|||l t r b|M l t L r t L r b L l b Z");
    let mut p = line.splitn(4, '|');
    let (adj, gd, words, paths) = (p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""));
    // (reckoned in the file's own units: the numbers in it are for those)
    const EMU: f64 = 12_700.0;
    let mut g = Guides { own: Vec::with_capacity(48), w: w as f64 * EMU, h: h as f64 * EMU };
    for (i, a) in adj.split_whitespace().filter_map(|a| a.split_once('=')).enumerate() {
        // (a shape with one number to drag calls it "adj", some files "adj1")
        let own = drag.iter().find(|d| d.0 == a.0).or_else(|| drag.get(i).filter(|d| drag.len() == 1 && d.0.starts_with("adj") && a.0.starts_with("adj")));
        g.own.push((a.0, own.map_or_else(|| a.1.parse().unwrap_or(0.0), |d| d.1)));
    }
    for (n, f) in gd.split(';').filter_map(|x| x.split_once('=')) {
        let v = g.reckon(f);
        g.own.push((n, v));
    }
    let r: Vec<f32> = words.split_whitespace().map(|n| (g.get(n) / EMU) as f32).collect();
    let words = match r[..] {
        [l, t, r, b] if r > l && b > t => [l, t, r, b],
        _ => [0.0, 0.0, w, h],
    };
    let mut outlines = Vec::new();
    // (each path has what is special about it before it in braces)
    let mut rest = paths;
    while !rest.is_empty() {
        let (own, body) = match rest.strip_prefix('{').and_then(|r| r.split_once('}')) {
            Some((o, b)) => (o, b),
            None => ("", rest),
        };
        let end = body.find('{').unwrap_or(body.len());
        let (body, next) = body.split_at(end);
        rest = next;
        let special = |k: &str| own.split(',').filter_map(|x| x.split_once('=')).find(|x| x.0 == k).map(|x| x.1);
        let size = |k: &str| special(k).and_then(|v| v.parse::<f64>().ok());
        let (sx, sy) = (size("w").map_or(1.0 / EMU, |v| w as f64 / v), size("h").map_or(1.0 / EMU, |v| h as f64 / v));
        let mut d = Drawn::new(sx, sy);
        let mut t = body.split_whitespace();
        while let Some(op) = t.next() {
            let mut v = || t.next().map_or(0.0, |n| g.get(n));
            match op {
                "M" => {
                    let (x, y) = (v(), v());
                    d.go(x, y);
                }
                "L" => {
                    let (x, y) = (v(), v());
                    d.line(x, y);
                }
                "A" => {
                    let (a, b, s, e) = (v(), v(), v(), v());
                    d.arc(a, b, s, e);
                }
                "Q" => {
                    let (a, b, x, y) = (v(), v(), v(), v());
                    d.quad((a, b), (x, y));
                }
                "C" => {
                    let (a, b, c, e, x, y) = (v(), v(), v(), v(), v(), v());
                    d.cubic((a, b), (c, e), (x, y));
                }
                "Z" => d.close(),
                _ => {}
            }
        }
        if let Some(path) = d.b.finish() {
            outlines.push(Outline { path, fill: shade(special("fill")), stroke: special("stroke") != Some("0") });
        }
    }
    Shape { outlines, words }
}
/// Shapes that look (nearly) like one in the table.
fn same(n: &str) -> &'static str {
    match n {
        "star7" => "star8",
        "star10" | "star12" | "star16" | "star24" | "star32" | "irregularSeal1" | "irregularSeal2" => "star8",
        "borderCallout1" | "borderCallout2" | "borderCallout3" | "accentBorderCallout1" | "accentBorderCallout2" | "accentBorderCallout3" => "rect",
        "cloudCallout" => "cloud",
        "ellipseRibbon" => "ribbon",
        "ellipseRibbon2" => "ribbon2",
        "flowChartMagneticDrum" | "flowChartMagneticTape" => "ellipse",
        "rightArrowCallout" | "leftArrowCallout" | "upArrowCallout" | "downArrowCallout" | "leftRightArrowCallout" | "upDownArrowCallout" | "quadArrowCallout" => "rect",
        "bentConnector" => "bentConnector3",
        "curvedConnector" => "curvedConnector3",
        _ => "",
    }
}

/// A shape a person drew (a:custGeom).
pub fn drawn(c: El, w: f32, h: f32) -> Shape {
    const EMU: f64 = 12_700.0;
    let mut g = Guides { own: Vec::new(), w: w as f64 * EMU, h: h as f64 * EMU };
    for l in ["avLst", "gdLst"] {
        for d in c.child(l).into_iter().flat_map(|l| l.every("gd")) {
            if let (Some(n), Some(f)) = (d.attr("name"), d.attr("fmla")) {
                let v = g.reckon(f);
                g.own.push((n, v));
            }
        }
    }
    let mut words = [0.0, 0.0, w, h];
    if let Some(r) = c.child("rect") {
        let v = |n| r.attr(n).map(|x| (g.get(x) / EMU) as f32);
        if let (Some(l), Some(t), Some(r), Some(b)) = (v("l"), v("t"), v("r"), v("b")) {
            if r > l && b > t {
                words = [l, t, r, b];
            }
        }
    }
    let mut outlines = Vec::new();
    for p in c.child("pathLst").into_iter().flat_map(|l| l.every("path")) {
        let size = |n: &str, whole: f64| p.num(n).filter(|v| *v > 0.0).map_or(1.0 / EMU, |v| whole / v as f64);
        let mut d = Drawn::new(size("w", w as f64), size("h", h as f64));
        for s in p.all() {
            let v = |n: &str| s.attr(n).map_or(0.0, |x| g.get(x));
            let pts: Vec<(f64, f64)> = s.every("pt").map(|q| (q.attr("x").map_or(0.0, |x| g.get(x)), q.attr("y").map_or(0.0, |x| g.get(x)))).collect();
            match (s.name(), &pts[..]) {
                ("moveTo", [a, ..]) => d.go(a.0, a.1),
                ("lnTo", [a, ..]) => d.line(a.0, a.1),
                ("quadBezTo", [a, b, ..]) => d.quad(*a, *b),
                ("cubicBezTo", [a, b, e, ..]) => d.cubic(*a, *b, *e),
                ("arcTo", _) => d.arc(v("wR"), v("hR"), v("stAng"), v("swAng")),
                ("close", _) => d.close(),
                _ => {}
            }
        }
        if let Some(path) = d.b.finish() {
            outlines.push(Outline { path, fill: shade(p.attr("fill")), stroke: p.yes("stroke") != Some(false) });
        }
    }
    Shape { outlines, words }
}

/// The arrows at a line's ends, as paths to fill (true) or to draw (false).
pub fn ends(path: &Path, l: &Line, width: f32) -> Vec<(Path, bool)> {
    let mut out = Vec::new();
    if l.head.is_none() && l.tail.is_none() {
        return out;
    }
    // the first and last points, and where the line comes from there
    let mut pts: Vec<(f32, f32)> = Vec::new();
    for s in path.segments() {
        match s {
            PathSegment::MoveTo(p) | PathSegment::LineTo(p) => pts.push((p.x, p.y)),
            PathSegment::QuadTo(a, p) => pts.extend([(a.x, a.y), (p.x, p.y)]),
            PathSegment::CubicTo(a, b, p) => pts.extend([(a.x, a.y), (b.x, b.y), (p.x, p.y)]),
            PathSegment::Close => return out,
        }
    }
    let mut one = |e: &crate::scene::End, tip: (f32, f32), from: Option<(f32, f32)>| {
        let Some(from) = from else { return };
        let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
        let n = (dx * dx + dy * dy).sqrt();
        if n < 1e-3 {
            return;
        }
        let (dx, dy) = (dx / n, dy / n);
        // (a thin line's arrows are as large as a line of two points has them)
        let w = width.max(2.0);
        let (long, half) = (e.long * w, e.wide * w / 2.0);
        // back along the line by `a`, aside by `s`
        let p = |a: f32, s: f32| (tip.0 - dx * a - dy * s, tip.1 - dy * a + dx * s);
        let mut b = PathBuilder::new();
        let mut poly = |pts: &[(f32, f32)], close: bool| {
            for (i, q) in pts.iter().enumerate() {
                if i == 0 { b.move_to(q.0, q.1) } else { b.line_to(q.0, q.1) }
            }
            if close {
                b.close();
            }
        };
        let fill = match e.shape.as_ref() {
            "triangle" => {
                poly(&[p(0.0, 0.0), p(long, half), p(long, -half)], true);
                true
            }
            "stealth" => {
                poly(&[p(0.0, 0.0), p(long, half), p(long * 0.6, 0.0), p(long, -half)], true);
                true
            }
            "diamond" => {
                poly(&[p(-long / 2.0, 0.0), p(0.0, half), p(long / 2.0, 0.0), p(0.0, -half)], true);
                true
            }
            "oval" => {
                let r = PathBuilder::from_oval(match tiny_skia::Rect::from_xywh(tip.0 - half, tip.1 - half, half * 2.0, half * 2.0) {
                    Some(r) => r,
                    None => return,
                });
                out.extend(r.map(|r| (r, true)));
                return;
            }
            "arrow" => {
                poly(&[p(long, half), p(0.0, 0.0), p(long, -half)], false);
                false
            }
            _ => return,
        };
        out.extend(b.finish().map(|b| (b, fill)));
    };
    let far = |a: &(f32, f32), b: &(f32, f32)| (a.0 - b.0).abs() + (a.1 - b.1).abs() > 0.01;
    if let (Some(e), Some(first)) = (&l.head, pts.first().copied()) {
        one(e, first, pts.iter().find(|p| far(p, &first)).copied());
    }
    if let (Some(e), Some(last)) = (&l.tail, pts.last().copied()) {
        one(e, last, pts.iter().rev().find(|p| far(p, &last)).copied());
    }
    out
}

/// Lengths of dashes and gaps, in line widths, by DrawingML's names.
pub fn dash(n: &str) -> Vec<f32> {
    match n {
        "dot" | "sysDot" => vec![1.0, if n == "dot" { 3.0 } else { 1.0 }],
        "dash" => vec![4.0, 3.0],
        "lgDash" => vec![8.0, 3.0],
        "dashDot" => vec![4.0, 3.0, 1.0, 3.0],
        "lgDashDot" => vec![8.0, 3.0, 1.0, 3.0],
        "lgDashDotDot" => vec![8.0, 3.0, 1.0, 3.0, 1.0, 3.0],
        "sysDash" => vec![3.0, 1.0],
        "sysDashDot" => vec![3.0, 1.0, 1.0, 1.0],
        "sysDashDotDot" => vec![3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        _ => Vec::new(),
    }
}

/// A pattern's eight rows of eight points (1: the front colour).
pub fn pattern(n: &str) -> [u8; 8] {
    let every = |a: u8, b: u8, c: u8, d: u8| [a, b, c, d, a, b, c, d];
    match n {
        "pct5" => [0x80, 0, 0, 0, 0x08, 0, 0, 0],
        "pct10" => [0x80, 0, 0x08, 0, 0x80, 0, 0x08, 0],
        "pct20" => every(0x88, 0, 0x22, 0),
        "pct25" => every(0x88, 0x22, 0x88, 0x22),
        "pct30" => every(0xAA, 0x44, 0xAA, 0x11),
        "pct40" => [0xAA, 0x55, 0xAA, 0x51, 0xAA, 0x55, 0xAA, 0x15],
        "pct50" => every(0xAA, 0x55, 0xAA, 0x55),
        "pct60" => every(0xEE, 0x55, 0xBB, 0x55),
        "pct70" => every(0xEE, 0xBB, 0xEE, 0xBB),
        "pct75" => every(0xEE, 0xFF, 0xBB, 0xFF),
        "pct80" => [0xEF, 0xFF, 0xFE, 0xFF, 0xEF, 0xFF, 0xFE, 0xFF],
        "pct90" => [0xFF, 0xFF, 0xFF, 0xFE, 0xFF, 0xFF, 0xFF, 0xEF],
        "ltHorz" => every(0xFF, 0, 0, 0),
        "horz" | "narHorz" => if n == "horz" { [0xFF, 0, 0, 0, 0, 0, 0, 0] } else { every(0xFF, 0, 0xFF, 0) },
        "dkHorz" => every(0xFF, 0xFF, 0, 0),
        "ltVert" => [0x88; 8],
        "vert" => [0x80; 8],
        "narVert" => [0xAA; 8],
        "dkVert" => [0xCC; 8],
        "ltDnDiag" => every(0x88, 0x44, 0x22, 0x11),
        "dnDiag" => [0x80, 0x40, 0x20, 0x10, 0x08, 0x04, 0x02, 0x01],
        "dkDnDiag" => every(0xCC, 0x66, 0x33, 0x99),
        "wdDnDiag" => [0xC1, 0xE0, 0x70, 0x38, 0x1C, 0x0E, 0x07, 0x83],
        "ltUpDiag" => every(0x11, 0x22, 0x44, 0x88),
        "upDiag" => [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80],
        "dkUpDiag" => every(0x33, 0x66, 0xCC, 0x99),
        "wdUpDiag" => [0x83, 0x07, 0x0E, 0x1C, 0x38, 0x70, 0xE0, 0xC1],
        "dashDnDiag" => [0, 0, 0x88, 0x44, 0x22, 0x11, 0, 0],
        "dashUpDiag" => [0, 0, 0x11, 0x22, 0x44, 0x88, 0, 0],
        "dashHorz" => [0xF0, 0, 0, 0, 0x0F, 0, 0, 0],
        "dashVert" => [0x80, 0x80, 0x80, 0x80, 0x08, 0x08, 0x08, 0x08],
        "smCheck" => every(0x99, 0x66, 0x66, 0x99),
        "lgCheck" => [0xF0, 0xF0, 0xF0, 0xF0, 0x0F, 0x0F, 0x0F, 0x0F],
        "smGrid" => every(0xFF, 0x88, 0x88, 0x88),
        "lgGrid" | "cross" => [0xFF, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80],
        "dotGrid" => [0xAA, 0, 0x80, 0, 0x80, 0, 0x80, 0],
        "diagCross" | "openDmnd" => [0x82, 0x44, 0x28, 0x10, 0x28, 0x44, 0x82, 0x01],
        "dotDmnd" => [0x80, 0, 0x22, 0, 0x08, 0, 0x22, 0],
        "solidDmnd" => [0x10, 0x38, 0x7C, 0xFE, 0x7C, 0x38, 0x10, 0],
        "smConfetti" => [0x80, 0x08, 0x40, 0x02, 0x10, 0x01, 0x20, 0x04],
        "lgConfetti" => [0x8D, 0x0C, 0xC0, 0xD8, 0x1B, 0x03, 0x30, 0xB1],
        "horzBrick" => [0xFF, 0x80, 0x80, 0x80, 0xFF, 0x08, 0x08, 0x08],
        "diagBrick" => [0x01, 0x02, 0x04, 0x08, 0x18, 0x24, 0x42, 0x81],
        "weave" => [0x88, 0x54, 0x22, 0x45, 0x88, 0x14, 0x22, 0x51],
        "plaid" => [0xAA, 0x55, 0xAA, 0x55, 0xF0, 0xF0, 0xF0, 0xF0],
        "divot" => [0, 0x10, 0x08, 0x10, 0, 0x80, 0x01, 0x80],
        "shingle" => [0x03, 0x84, 0x48, 0x30, 0x0C, 0x02, 0x01, 0x01],
        "trellis" => every(0xFF, 0x66, 0xFF, 0x99),
        "sphere" => [0x77, 0x89, 0x8F, 0x8F, 0x77, 0x98, 0xF8, 0xF8],
        "zigZag" => every(0x81, 0x42, 0x24, 0x18),
        "wave" => every(0, 0x18, 0x25, 0xC0),
        _ => every(0xAA, 0x55, 0xAA, 0x55),
    }
}

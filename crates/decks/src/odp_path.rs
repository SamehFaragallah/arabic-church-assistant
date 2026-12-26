//! The outlines of shapes in an .odp: those of OpenDocument's own kind (letters and numbers, where a number can be reckoned
//! from others and from what a person dragged), and those written as in SVG.
use std::cell::RefCell;
use std::collections::HashMap;

use tiny_skia::{Path, PathBuilder};

use crate::scene::{Outline, Shade};
use crate::xml::El;

/// A pen that writes in the shape's own numbers and draws in points.
struct Pen {
    b: PathBuilder,
    at: (f64, f64),
    /// where the outline it is at began
    first: (f64, f64),
    from: (f64, f64),
    by: (f64, f64),
}
impl Pen {
    fn new(from: (f64, f64), by: (f64, f64)) -> Pen {
        Pen { b: PathBuilder::new(), at: (0.0, 0.0), first: (0.0, 0.0), from, by }
    }
    fn p(&self, x: f64, y: f64) -> (f32, f32) {
        (((x - self.from.0) * self.by.0) as f32, ((y - self.from.1) * self.by.1) as f32)
    }
    fn go(&mut self, x: f64, y: f64) {
        let p = self.p(x, y);
        self.b.move_to(p.0, p.1);
        (self.at, self.first) = ((x, y), (x, y));
    }
    fn line(&mut self, x: f64, y: f64) {
        let p = self.p(x, y);
        self.b.line_to(p.0, p.1);
        self.at = (x, y);
    }
    fn curve(&mut self, a: (f64, f64), b: (f64, f64), c: (f64, f64)) {
        let (p, q, r) = (self.p(a.0, a.1), self.p(b.0, b.1), self.p(c.0, c.1));
        self.b.cubic_to(p.0, p.1, q.0, q.1, r.0, r.1);
        self.at = c;
    }
    fn bend(&mut self, a: (f64, f64), c: (f64, f64)) {
        let (p, r) = (self.p(a.0, a.1), self.p(c.0, c.1));
        self.b.quad_to(p.0, p.1, r.0, r.1);
        self.at = c;
    }
    fn close(&mut self) {
        self.b.close();
        self.at = self.first;
    }
    /// A part of an ellipse about a middle, from an angle on (radians, clockwise), its beginning reached with the pen up or down.
    fn arc(&mut self, m: (f64, f64), r: (f64, f64), from: f64, turn: f64, up: bool) {
        let on = |a: f64| (m.0 + r.0 * a.cos(), m.1 + r.1 * a.sin());
        let s = on(from);
        if up {
            self.go(s.0, s.1);
        } else {
            self.line(s.0, s.1);
        }
        let n = (turn.abs() / std::f64::consts::FRAC_PI_2).ceil().clamp(1.0, 8.0);
        let step = turn / n;
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        for i in 0..n as usize {
            let (a, b) = (from + step * i as f64, from + step * (i + 1) as f64);
            let (p, q) = (on(a), on(b));
            self.curve((p.0 - k * r.0 * a.sin(), p.1 + k * r.1 * a.cos()), (q.0 + k * r.0 * b.sin(), q.1 - k * r.1 * b.cos()), q);
        }
    }
    fn done(self) -> Option<Path> {
        self.b.finish()
    }
}

/// The numbers of a shape: those a person dragged ($0), those reckoned (?f0) and those every shape has (width).
struct Sums<'a> {
    dragged: Vec<f64>,
    given: HashMap<&'a str, &'a str>,
    known: RefCell<HashMap<&'a str, f64>>,
    view: [f64; 4],
    size: (f64, f64),
    lines: bool,
    filled: bool,
}
impl<'a> Sums<'a> {
    fn named(&self, n: &str, deep: u8) -> f64 {
        if let Some(v) = self.known.borrow().get(n) {
            return *v;
        }
        let Some((&n, &f)) = self.given.get_key_value(n) else { return 0.0 };
        if deep > 60 {
            return 0.0;
        }
        let v = self.sum(f, deep + 1);
        self.known.borrow_mut().insert(n, v);
        v
    }
    fn sum(&self, f: &str, deep: u8) -> f64 {
        let mut s = Sum { s: self, b: f.as_bytes(), i: 0, deep };
        let v = s.plus();
        if v.is_finite() { v } else { 0.0 }
    }
    fn word(&self, w: &str) -> f64 {
        let [x, y, w0, h0] = self.view;
        match w {
            "left" => x,
            "top" => y,
            "right" => x + w0,
            "bottom" => y + h0,
            "width" => w0,
            "height" => h0,
            "logwidth" => self.size.0,
            "logheight" => self.size.1,
            "pi" => std::f64::consts::PI,
            "hasstroke" => self.lines as u8 as f64,
            "hasfill" => self.filled as u8 as f64,
            _ => 0.0,
        }
    }
}
/// One sum being read from its left to its right.
struct Sum<'s, 'a> {
    s: &'s Sums<'a>,
    b: &'s [u8],
    i: usize,
    deep: u8,
}
impl Sum<'_, '_> {
    fn next(&mut self) -> u8 {
        while self.b.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
        self.b.get(self.i).copied().unwrap_or(0)
    }
    fn is(&mut self, c: u8) -> bool {
        let y = self.next() == c;
        self.i += y as usize;
        y
    }
    fn plus(&mut self) -> f64 {
        let mut v = self.times();
        loop {
            match self.next() {
                b'+' => {
                    self.i += 1;
                    v += self.times();
                }
                b'-' => {
                    self.i += 1;
                    v -= self.times();
                }
                _ => return v,
            }
        }
    }
    fn times(&mut self) -> f64 {
        let mut v = self.one();
        loop {
            match self.next() {
                b'*' => {
                    self.i += 1;
                    v *= self.one();
                }
                b'/' => {
                    self.i += 1;
                    let d = self.one();
                    v = if d == 0.0 { 0.0 } else { v / d };
                }
                _ => return v,
            }
        }
    }
    fn one(&mut self) -> f64 {
        self.deep += 1;
        if self.deep > 120 {
            self.i = self.b.len();
            return 0.0;
        }
        let v = self.inner();
        self.deep -= 1;
        v
    }
    fn inner(&mut self) -> f64 {
        let c = self.next();
        let from = self.i;
        let take = |s: &mut Self, f: &dyn Fn(u8) -> bool| {
            let a = s.i;
            while s.b.get(s.i).is_some_and(|c| f(*c)) {
                s.i += 1;
            }
            String::from_utf8_lossy(&s.b[a..s.i]).into_owned()
        };
        match c {
            b'-' => {
                self.i += 1;
                -self.one()
            }
            b'+' => {
                self.i += 1;
                self.one()
            }
            b'(' => {
                self.i += 1;
                let v = self.plus();
                self.is(b')');
                v
            }
            b'$' => {
                self.i += 1;
                let n = take(self, &|c| c.is_ascii_digit());
                n.parse::<usize>().ok().and_then(|n| self.s.dragged.get(n).copied()).unwrap_or(0.0)
            }
            b'?' => {
                self.i += 1;
                let n = take(self, &|c| c.is_ascii_alphanumeric() || c == b'_');
                self.s.named(&n, self.deep)
            }
            b'0'..=b'9' | b'.' => {
                let mut n = take(self, &|c| c.is_ascii_digit() || c == b'.');
                if matches!(self.b.get(self.i), Some(b'e' | b'E')) && self.b.get(self.i + 1).is_some_and(|c| c.is_ascii_digit() || *c == b'-' || *c == b'+') {
                    self.i += 1;
                    n = format!("{n}e{}{}", take(self, &|c| c == b'-' || c == b'+'), take(self, &|c| c.is_ascii_digit()));
                }
                n.parse().unwrap_or(0.0)
            }
            c if c.is_ascii_alphabetic() => {
                let w = take(self, &|c| c.is_ascii_alphanumeric());
                if !self.is(b'(') {
                    return self.s.word(&w);
                }
                let mut a = vec![self.plus()];
                while self.is(b',') && a.len() < 8 {
                    a.push(self.plus());
                }
                self.is(b')');
                let at = |i: usize| a.get(i).copied().unwrap_or(0.0);
                match w.as_str() {
                    "abs" => at(0).abs(),
                    "sqrt" => at(0).max(0.0).sqrt(),
                    "sin" => at(0).sin(),
                    "cos" => at(0).cos(),
                    "tan" => at(0).tan(),
                    "atan" => at(0).atan(),
                    "atan2" => at(0).atan2(at(1)),
                    "min" => at(0).min(at(1)),
                    "max" => at(0).max(at(1)),
                    "if" => if at(0) > 0.0 { at(1) } else { at(2) },
                    _ => 0.0,
                }
            }
            _ => {
                // (something it does not know: past it)
                self.i = from + 1;
                0.0
            }
        }
    }
}

fn numbers(s: &str) -> Vec<f64> {
    s.split([' ', ',', '\t', '\n', '\r']).filter(|n| !n.is_empty()).map(|n| n.parse().unwrap_or(0.0)).collect()
}
/// "0 0 21600 21600"
pub fn view(e: El, w: f32, h: f32) -> [f64; 4] {
    let v = e.attr("svg:viewBox").map(numbers).unwrap_or_default();
    match v[..] {
        [x, y, w, h] if w > 0.0 && h > 0.0 => [x, y, w, h],
        // (a straight line has no width or no height)
        [x, y, w, h] => [x, y, w.max(1.0), h.max(1.0)],
        _ => [0.0, 0.0, w as f64, h as f64],
    }
}

/// draw:enhanced-geometry, `w` by `h` points large: its outlines, and the part of it that is for words.
pub fn enhanced(g: El, w: f32, h: f32, lines: bool, filled: bool) -> Option<(Vec<Outline>, [f32; 4])> {
    let path = g.attr("draw:enhanced-path")?;
    let mut view = if g.attr("svg:viewBox").is_some() { view(g, w, h) } else { [0.0, 0.0, 21600.0, 21600.0] };
    // (a shape can say from where on it only gets longer, so that its corners stay round: it has more numbers across or down
    // then, and those beyond that place move out)
    let long = w as f64 * view[3] / (h as f64 * view[2]).max(1e-9);
    let at = |n: &str| g.attr(n).and_then(|v| v.parse::<f64>().ok());
    let mut beyond = [(f64::MAX, 0.0); 2];
    if let Some(x) = at("draw:path-stretchpoint-x").filter(|_| long > 1.0 && long < 1e4) {
        beyond[0] = (x, view[2] * (long - 1.0));
        view[2] *= long;
    } else if let Some(y) = at("draw:path-stretchpoint-y").filter(|_| long < 1.0 && long > 1e-4) {
        beyond[1] = (y, view[3] * (1.0 / long - 1.0));
        view[3] /= long;
    }
    // (their own sizes are in hundredths of a millimetre)
    let own = |v: f32| v as f64 / 72.0 * 2540.0;
    let s = Sums {
        dragged: g.attr("draw:modifiers").map(numbers).unwrap_or_default(),
        given: g.every("equation").filter_map(|e| Some((e.attr("draw:name")?, e.attr("draw:formula")?))).collect(),
        known: RefCell::default(),
        view,
        size: (own(w), own(h)),
        lines,
        filled,
    };
    let by = (w as f64 / view[2], h as f64 / view[3]);
    let new = || Pen::new((view[0], view[1]), by);
    let mut out: Vec<Outline> = Vec::new();
    let mut pen = new();
    let (mut fill, mut stroke) = (true, true);
    let mut end = |pen: Pen, fill: bool, stroke: bool| {
        if let Some(path) = pen.done() {
            out.push(Outline { path, fill: if fill { Shade::As } else { Shade::No }, stroke });
        }
    };
    // the letters, each with the numbers after it
    let mut todo = path.split_whitespace().flat_map(|w| {
        // (a letter may stand right before its number)
        let cut = w.char_indices().find(|(i, c)| *i > 0 && c.is_ascii_alphabetic() && !w.starts_with('?') || (*i == 1 && w.starts_with(|c: char| c.is_ascii_uppercase()))).map(|c| c.0);
        match cut {
            Some(i) => vec![&w[..i], &w[i..]],
            None => vec![w],
        }
    }).peekable();
    let mut left = 20_000;
    while let Some(c) = todo.next() {
        let c = c.as_bytes()[0];
        let mut v: Vec<f64> = Vec::new();
        while let Some(n) = todo.next_if(|n| !n.starts_with(|c: char| c.is_ascii_uppercase())) {
            let mut x = s.sum(n, 0);
            // (a number that is written out; the reckoned ones know already how large the shape is)
            if n.starts_with(|c: char| c.is_ascii_digit()) && matches!(c, b'M' | b'L' | b'C' | b'Q' | b'A' | b'B' | b'W' | b'V' | b'X' | b'Y') {
                let b = beyond[v.len() % 2];
                x += if x > b.0 { b.1 } else { 0.0 };
            }
            v.push(x);
            left -= 1;
            if left == 0 {
                return None;
            }
        }
        match c {
            b'M' => v.chunks_exact(2).enumerate().for_each(|(i, p)| if i == 0 { pen.go(p[0], p[1]) } else { pen.line(p[0], p[1]) }),
            b'L' => v.chunks_exact(2).for_each(|p| pen.line(p[0], p[1])),
            b'C' => v.chunks_exact(6).for_each(|p| pen.curve((p[0], p[1]), (p[2], p[3]), (p[4], p[5]))),
            b'Q' => v.chunks_exact(4).for_each(|p| pen.bend((p[0], p[1]), (p[2], p[3]))),
            b'Z' => pen.close(),
            b'F' => fill = false,
            b'S' => stroke = false,
            b'N' => {
                end(std::mem::replace(&mut pen, new()), fill, stroke);
                (fill, stroke) = (true, true);
            }
            b'T' | b'U' => v.chunks_exact(6).for_each(|p| {
                let (a, b) = (p[4], p[5]);
                let turn = if (b - a).abs() >= 360.0 { 360.0 } else { (b - a).rem_euclid(360.0) };
                pen.arc((p[0], p[1]), (p[2], p[3]), a.to_radians(), turn.to_radians(), c == b'U');
            }),
            b'A' | b'B' | b'W' | b'V' => v.chunks_exact(8).for_each(|p| {
                let (m, r) = (((p[0] + p[2]) / 2.0, (p[1] + p[3]) / 2.0), ((p[2] - p[0]).abs() / 2.0, (p[3] - p[1]).abs() / 2.0));
                // (PowerPoint writes each arc both ways round, and the one that is not meant with nothing in it)
                if r.0 == 0.0 && r.1 == 0.0 {
                    return;
                }
                if r.0 == 0.0 || r.1 == 0.0 {
                    return pen.line(p[6], p[7]);
                }
                let on = |x: f64, y: f64| ((y - m.1) / r.1).atan2((x - m.0) / r.0);
                let (a, b) = (on(p[4], p[5]), on(p[6], p[7]));
                let full = std::f64::consts::TAU;
                let turn = (b - a).rem_euclid(full);
                let turn = if turn < 1e-6 { full } else { turn };
                pen.arc(m, r, a, if c == b'W' || c == b'V' { turn } else { turn - full }, c == b'B' || c == b'V');
            }),
            b'X' | b'Y' => v.chunks_exact(2).enumerate().for_each(|(i, p)| {
                let k = 0.5523;
                let (a, z) = (pen.at, (p[0], p[1]));
                if (c == b'X') == (i % 2 == 0) {
                    pen.curve((a.0 + k * (z.0 - a.0), a.1), (z.0, z.1 - k * (z.1 - a.1)), z);
                } else {
                    pen.curve((a.0, a.1 + k * (z.1 - a.1)), (z.0 - k * (z.0 - a.0), z.1), z);
                }
            }),
            b'G' => v.chunks_exact(4).for_each(|p| {
                let (a, t) = (p[2].to_radians(), p[3].to_radians());
                let m = (pen.at.0 - p[0] * a.cos(), pen.at.1 - p[1] * a.sin());
                pen.arc(m, (p[0], p[1]), a, t, false);
            }),
            _ => {}
        }
    }
    end(pen, fill, stroke);
    // the first place for words
    let place = |(i, n): (usize, &str)| {
        let x = s.sum(n, 0);
        let b = beyond[i % 2];
        if n.starts_with(|c: char| c.is_ascii_digit()) && x > b.0 { x + b.1 } else { x }
    };
    let area = g.attr("draw:text-areas").map(|t| t.split_whitespace().take(4).enumerate().map(place).collect::<Vec<_>>()).filter(|a| a.len() == 4 && a[2] > a[0] && a[3] > a[1]);
    let area = area.map_or([0.0, 0.0, w, h], |a| [(a[0] - view[0]) * by.0, (a[1] - view[1]) * by.1, (a[2] - view[0]) * by.0, (a[3] - view[1]) * by.1].map(|v| v as f32));
    (!out.is_empty()).then_some((out, area))
}

/// draw:points: "0,0 100,0 100,50"
pub fn points(p: &str, view: [f64; 4], w: f32, h: f32, closed: bool) -> Option<Path> {
    let mut pen = Pen::new((view[0], view[1]), (w as f64 / view[2], h as f64 / view[3]));
    numbers(p).chunks_exact(2).enumerate().for_each(|(i, p)| if i == 0 { pen.go(p[0], p[1]) } else { pen.line(p[0], p[1]) });
    if closed {
        pen.close();
    }
    pen.done()
}

/// A path as in SVG.
pub fn svg(d: &str, view: [f64; 4], w: f32, h: f32) -> Option<Path> {
    let mut pen = Pen::new((view[0], view[1]), (w as f64 / view[2], h as f64 / view[3]));
    let b = d.as_bytes();
    let mut i = 0;
    let mut now = 0u8;
    // the last curve's second point, for one that goes on smoothly
    let mut last: Option<((f64, f64), bool)> = None;
    let number = |i: &mut usize, flag: bool| -> Option<f64> {
        while b.get(*i).is_some_and(|c| c.is_ascii_whitespace() || *c == b',') {
            *i += 1;
        }
        let from = *i;
        if flag {
            *i += 1;
            return match b.get(from)? {
                b'0' => Some(0.0),
                b'1' => Some(1.0),
                _ => None,
            };
        }
        if matches!(b.get(*i), Some(b'-' | b'+')) {
            *i += 1;
        }
        let (mut dot, mut any) = (false, false);
        while let Some(c) = b.get(*i) {
            match c {
                b'0'..=b'9' => any = true,
                b'.' if !dot => dot = true,
                b'e' | b'E' if any && b.get(*i + 1).is_some_and(|c| c.is_ascii_digit() || *c == b'-' || *c == b'+') => *i += 1,
                _ => break,
            }
            *i += 1;
        }
        if any { d.get(from..*i)?.parse().ok() } else { None }
    };
    while i < b.len() {
        if b[i].is_ascii_whitespace() || b[i] == b',' {
            i += 1;
            continue;
        }
        if b[i].is_ascii_alphabetic() {
            now = b[i];
            i += 1;
            if now | 32 == b'z' {
                pen.close();
                last = None;
                continue;
            }
        }
        let n = match now | 32 {
            b'm' | b'l' | b't' => 2,
            b'h' | b'v' => 1,
            b'c' => 6,
            b's' | b'q' => 4,
            b'a' => 7,
            _ => break,
        };
        let mut v = [0.0; 7];
        let mut whole = true;
        for (k, v) in v.iter_mut().enumerate().take(n) {
            match number(&mut i, n == 7 && (k == 3 || k == 4)) {
                Some(x) => *v = x,
                None => whole = false,
            }
        }
        if !whole {
            break;
        }
        let (x0, y0) = pen.at;
        let o = if now.is_ascii_lowercase() { (x0, y0) } else { (0.0, 0.0) };
        let p = |k: usize| (v[k] + o.0, v[k + 1] + o.1);
        let mirrored = |cubic: bool| last.filter(|l| l.1 == cubic).map_or((x0, y0), |l| (2.0 * x0 - l.0 .0, 2.0 * y0 - l.0 .1));
        let mut next = None;
        match now | 32 {
            b'm' => {
                pen.go(p(0).0, p(0).1);
                // (more pairs after it are lines)
                now = if now == b'm' { b'l' } else { b'L' };
            }
            b'l' => pen.line(p(0).0, p(0).1),
            b'h' => pen.line(v[0] + o.0, y0),
            b'v' => pen.line(x0, v[0] + o.1),
            b'c' => {
                pen.curve(p(0), p(2), p(4));
                next = Some((p(2), true));
            }
            b's' => {
                pen.curve(mirrored(true), p(0), p(2));
                next = Some((p(0), true));
            }
            b'q' => {
                pen.bend(p(0), p(2));
                next = Some((p(0), false));
            }
            b't' => {
                let a = mirrored(false);
                pen.bend(a, p(0));
                next = Some((a, false));
            }
            _ => around(&mut pen, (v[0].abs(), v[1].abs()), v[2].to_radians(), v[3] != 0.0, v[4] != 0.0, p(5)),
        }
        last = next;
    }
    pen.done()
}
/// SVG's arc: a part of a turned ellipse between where the pen is and `z`.
fn around(pen: &mut Pen, (mut rx, mut ry): (f64, f64), turned: f64, large: bool, right: bool, z: (f64, f64)) {
    let a = pen.at;
    if rx == 0.0 || ry == 0.0 || a == z {
        return pen.line(z.0, z.1);
    }
    let (s, c) = turned.sin_cos();
    let d = ((a.0 - z.0) / 2.0, (a.1 - z.1) / 2.0);
    let q = (c * d.0 + s * d.1, -s * d.0 + c * d.1);
    let over = (q.0 / rx).powi(2) + (q.1 / ry).powi(2);
    if over > 1.0 {
        (rx, ry) = (rx * over.sqrt(), ry * over.sqrt());
    }
    let u = (rx * q.1).powi(2) + (ry * q.0).powi(2);
    let k = ((rx * ry).powi(2) - u).max(0.0) / u.max(1e-12);
    let k = if large == right { -k.sqrt() } else { k.sqrt() };
    let m = (k * rx * q.1 / ry, -k * ry * q.0 / rx);
    let mid = (c * m.0 - s * m.1 + (a.0 + z.0) / 2.0, s * m.0 + c * m.1 + (a.1 + z.1) / 2.0);
    let from = ((q.1 - m.1) / ry).atan2((q.0 - m.0) / rx);
    let to = ((-q.1 - m.1) / ry).atan2((-q.0 - m.0) / rx);
    let full = std::f64::consts::TAU;
    let turn = if right { (to - from).rem_euclid(full) } else { (to - from).rem_euclid(full) - full };
    let n = (turn.abs() / std::f64::consts::FRAC_PI_2).ceil().clamp(1.0, 5.0);
    let step = turn / n;
    let t = 4.0 / 3.0 * (step / 4.0).tan();
    let on = |x: f64, y: f64| (mid.0 + c * rx * x - s * ry * y, mid.1 + s * rx * x + c * ry * y);
    for i in 0..n as usize {
        let (p, q) = (from + step * i as f64, from + step * (i + 1) as f64);
        pen.curve(on(p.cos() - t * p.sin(), p.sin() + t * p.cos()), on(q.cos() + t * q.sin(), q.sin() - t * q.cos()), on(q.cos(), q.sin()));
    }
}

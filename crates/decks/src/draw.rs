//! A slide drawn: what is behind it, then its boxes one over the other, each with its shadow, its filling, its outline and
//! its words.
use tiny_skia::{FillRule, FilterQuality, LineCap, LineJoin, Mask, Path, PathBuilder, Pattern, Pixmap, PixmapPaint, PixmapRef, SpreadMode, Stroke, StrokeDash, Transform};

use crate::pictures::{Pictures, Pix, resample};
use crate::scene::{Cap, Change, Effects, Fit, Gradient, Item, Join, Line, Outline, Paint, Picture, Place, Rgba, Scene, Shade, Shadow, Text, Underline, Way};
use crate::text::{self, Laid};

/// Where a picture's bytes come from.
pub type Bytes<'a> = &'a (dyn Fn(usize) -> Option<Vec<u8>> + Sync);

struct Canvas<'a> {
    pix: Pixmap,
    pictures: &'a Pictures,
    bytes: Bytes<'a>,
}

/// The slide `width` points wide.
pub fn draw(s: &Scene, width: u32, pictures: &Pictures, bytes: Bytes) -> Option<image::RgbaImage> {
    let width = width.clamp(16, 7680);
    let height = ((width as f32 * s.h / s.w).round() as u32).clamp(1, 7680);
    let mut c = Canvas { pix: Pixmap::new(width, height)?, pictures, bytes };
    c.pix.fill(tiny_skia::Color::WHITE);
    let k = width as f32 / s.w;
    let all = Place { x: 0.0, y: 0.0, w: s.w, h: height as f32 / k, ..Place::default() };
    c.fill(&rect(0.0, 0.0, all.w, all.h)?, &s.back, &all, Transform::from_scale(k, k), 1.0, None);
    for i in &s.items {
        c.item(i, k);
    }
    image::RgbaImage::from_raw(width, height, c.pix.take())
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Option<Path> {
    Some(PathBuilder::from_rect(tiny_skia::Rect::from_xywh(x, y, w.max(0.0), h.max(0.0))?))
}

/// From a box's own points to the picture's.
fn way(p: &Place, k: f32) -> Transform {
    let (cx, cy) = (p.w / 2.0, p.h / 2.0);
    Transform::from_translate(-cx, -cy)
        .post_scale(if p.flip_h { -1.0 } else { 1.0 }, if p.flip_v { -1.0 } else { 1.0 })
        .post_concat(Transform::from_rotate(p.turn))
        .post_translate(p.x + cx, p.y + cy)
        .post_scale(k, k)
}

fn premultiplied(c: Rgba) -> [f32; 4] {
    [c.r * c.a, c.g * c.a, c.b * c.a, c.a].map(|v| v.clamp(0.0, 1.0) * 255.0)
}
fn solid(c: Rgba) -> tiny_skia::Color {
    let v = |x: f32| x.clamp(0.0, 1.0);
    tiny_skia::Color::from_rgba(v(c.r), v(c.g), v(c.b), v(c.a)).unwrap_or(tiny_skia::Color::TRANSPARENT)
}
/// Lighter or darker, as the sides of a cube are.
fn shaded(p: &Paint, by: f32) -> Paint {
    let one = |c: Rgba| if by >= 0.0 { Rgba { r: c.r + (1.0 - c.r) * by, g: c.g + (1.0 - c.g) * by, b: c.b + (1.0 - c.b) * by, a: c.a } } else { Rgba { r: c.r * (1.0 + by), g: c.g * (1.0 + by), b: c.b * (1.0 + by), a: c.a } };
    match p {
        Paint::Color(c) => Paint::Color(one(*c)),
        Paint::Grad(g) => Paint::Grad(Gradient { stops: g.stops.iter().map(|s| (s.0, one(s.1))).collect(), way: g.way.clone(), turns: g.turns }.into()),
        p => p.clone(),
    }
}

impl Canvas<'_> {
    fn item(&mut self, i: &Item, k: f32) {
        let t = way(&i.at, k);
        let whole;
        let shape: &[Outline] = if i.shape.is_empty() {
            let Some(p) = rect(0.0, 0.0, i.at.w, i.at.h) else { return };
            whole = [Outline { path: p, fill: Shade::As, stroke: true }];
            &whole
        } else {
            &i.shape
        };
        let filled = !i.fill.is_none() && shape.iter().any(|o| o.fill != Shade::No);
        let bare = !filled && i.line.is_none();
        if !bare {
            // (a line's ends can be five times as wide as it is)
            let wide = i.line.as_ref().map_or(0.0, |l| l.width * if l.head.is_some() || l.tail.is_some() { 12.0 } else { 6.0 }) + 1.0;
            let all = shape.iter().map(|o| o.path.bounds()).fold((f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY), |a, b| (a.0.min(b.left()), a.1.min(b.top()), a.2.max(b.right()), a.3.max(b.bottom())));
            self.under(&i.fx, t, k, &i.at, (all.0 - wide, all.1 - wide, all.2 + wide, all.3 + wide), |c, t| {
                // (its silhouette)
                for o in shape {
                    if filled && o.fill != Shade::No {
                        match &i.fill {
                            Paint::Pict(_) => c.fill(&o.path, &i.fill, &i.at, t, 1.0, None),
                            f => c.fill(&o.path, &Paint::Color(Rgba::BLACK.alpha(f.color().map_or(1.0, |c| c.a))), &i.at, t, 1.0, None),
                        }
                    }
                    if let Some(l) = i.line.as_ref().filter(|_| o.stroke) {
                        c.stroke(&o.path, l, Some(Rgba::BLACK), &i.at, t, k);
                    }
                }
            });
        }
        if i.fx.soft > 0.0 {
            // (its edges fade: drawn by itself, then thinned where its silhouette, blurred, is thin)
            self.faded(i, shape, t, k);
        } else {
            for o in shape {
                match o.fill {
                    Shade::No => {}
                    Shade::As => self.fill(&o.path, &i.fill, &i.at, t, 1.0, None),
                    Shade::By(v) => self.fill(&o.path, &shaded(&i.fill, v), &i.at, t, 1.0, None),
                }
                if let Some(l) = i.line.as_ref().filter(|_| o.stroke) {
                    self.stroke(&o.path, l, None, &i.at, t, k);
                }
            }
        }
        if let Some(x) = &i.text {
            self.words(x, i, k, if bare { Some(&i.fx) } else { None });
        }
    }

    /// The part of the picture these boxes lie in once they are put where they go, and `more` round it: x, y, width, height.
    fn around(&self, boxes: impl Iterator<Item = (f32, f32, f32, f32)>, t: Transform, more: f32) -> Option<(usize, usize, usize, usize)> {
        let (mut l, mut u, mut r, mut d) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for (a, b, c, e) in boxes {
            for (x, y) in [(a, b), (c, b), (a, e), (c, e)] {
                let (x, y) = (t.sx * x + t.kx * y + t.tx, t.ky * x + t.sy * y + t.ty);
                (l, u, r, d) = (l.min(x), u.min(y), r.max(x), d.max(y));
            }
        }
        let clip = |a: f32, b: f32, most: u32| ((a - more).floor().clamp(0.0, most as f32) as usize, (b + more).ceil().clamp(0.0, most as f32) as usize);
        let ((l, r), (u, d)) = (clip(l, r, self.pix.width()), clip(u, d, self.pix.height()));
        (r > l && d > u).then_some((l, u, r - l, d - u))
    }

    /// The shadow and the light of something, `what` draws it.
    /// `reach`: the box of its outlines with their lines (left, top, right, bottom).
    fn under(&mut self, fx: &Effects, t: Transform, k: f32, at: &Place, reach: (f32, f32, f32, f32), what: impl Fn(&mut Canvas, Transform)) {
        let mut one = |color: Rgba, blur: f32, moved: Transform, grow: f32| {
            let t = t.post_concat(moved);
            let Some((x, y, w, h)) = self.around(std::iter::once(reach), t, grow + blur * 3.0 + 2.0) else { return };
            let Some(p) = Pixmap::new(w as u32, h as u32) else { return };
            let mut c = Canvas { pix: p, pictures: self.pictures, bytes: self.bytes };
            what(&mut c, t.post_translate(-(x as f32), -(y as f32)));
            let mut m: Vec<u8> = c.pix.data().iter().skip(3).step_by(4).copied().collect();
            soft(&mut m, w, h, grow, blur);
            tint(&mut self.pix, &m, (x, y, w), color);
        };
        if let Some(g) = &fx.glow {
            one(g.color, g.size * k * 0.5, Transform::identity(), g.size * k * 0.5);
        }
        if let Some(s) = &fx.shadow {
            one(s.color, s.blur * k / 2.0, thrown(s, at, k), 0.0);
        }
    }

    fn faded(&mut self, i: &Item, shape: &[Outline], t: Transform, k: f32) {
        let Some(p) = Pixmap::new(self.pix.width(), self.pix.height()) else { return };
        let mut c = Canvas { pix: p, pictures: self.pictures, bytes: self.bytes };
        for o in shape.iter().filter(|o| o.fill != Shade::No) {
            c.fill(&o.path, &i.fill, &i.at, t, 1.0, None);
        }
        let (w, h) = (c.pix.width() as usize, c.pix.height() as usize);
        let mut m: Vec<u8> = c.pix.data().iter().skip(3).step_by(4).copied().collect();
        // (made smaller by the width of the fading, then blurred by it)
        m.iter_mut().for_each(|v| *v = 255 - *v);
        spread(&mut m, w, h, i.fx.soft * k * 0.5);
        m.iter_mut().for_each(|v| *v = 255 - *v);
        blurred(&mut m, w, h, i.fx.soft * k * 0.5);
        for (p, &a) in c.pix.data_mut().chunks_exact_mut(4).zip(&m) {
            for v in p {
                *v = ((*v as u32 * a as u32 + 127) / 255) as u8;
            }
        }
        self.pix.draw_pixmap(0, 0, c.pix.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }

    /// A shape filled. `at`: the box it is in (a gradient and a picture are laid over that).
    fn fill(&mut self, path: &Path, paint: &Paint, at: &Place, t: Transform, alpha: f32, clip: Option<&Mask>) {
        let mut p = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        match paint {
            Paint::None => {}
            Paint::Color(c) => {
                p.set_color(solid(c.alpha(c.a * alpha)));
                self.pix.fill_path(path, &p, FillRule::EvenOdd, t, clip);
            }
            Paint::Grad(g) if clip.is_none() => {
                // (only where the shape is: the box round a long thin one is mostly empty)
                let (Some((x, y, w, h)), Some(shades)) = (self.covered(path, t), Shades::new(g, at, t)) else { return };
                let Some(mut m) = Mask::new(w, h) else { return };
                m.fill_path(path, FillRule::EvenOdd, true, t.post_translate(-x as f32, -y as f32));
                let all = self.pix.width() as usize * 4;
                let mut colors = vec![tiny_skia::PremultipliedColorU8::TRANSPARENT; w as usize];
                let part = (alpha * 256.0) as u32;
                for (j, (row, out)) in m.data().chunks_exact(w as usize).zip(self.pix.data_mut().chunks_exact_mut(all).skip(y as usize)).enumerate() {
                    let Some(a) = row.iter().position(|&v| v > 0) else { continue };
                    let b = row.iter().rposition(|&v| v > 0).unwrap_or(a) + 1;
                    shades.row(x as f32 + a as f32 + 0.5, (y + j as i32) as f32 + 0.5, &mut colors[a..b]);
                    for ((o, &v), c) in out[(x as usize + a) * 4..].chunks_exact_mut(4).zip(&row[a..b]).zip(&colors[a..b]) {
                        let c = [c.red(), c.green(), c.blue(), c.alpha()];
                        match v {
                            0 => {}
                            255 if c[3] == 255 && part == 256 => o.copy_from_slice(&c),
                            v => over(o, c, (v as u32 + (v as u32 >> 7)) * part >> 8),
                        }
                    }
                }
            }
            Paint::Grad(g) => {
                let Some((x, y, layer)) = self.gradient(path, g, at, t) else { return };
                p.shader = Pattern::new(layer.as_ref(), SpreadMode::Pad, FilterQuality::Nearest, alpha, Transform::from_translate(x as f32, y as f32));
                // (the pattern lies on the picture, not on the shape)
                self.shaded(path, &p, t, clip);
            }
            Paint::Patt(a, b, name) => {
                let Some(layer) = pattern(*a, *b, name) else { return };
                p.shader = Pattern::new(layer.as_ref(), SpreadMode::Repeat, FilterQuality::Nearest, alpha, Transform::identity());
                self.shaded(path, &p, t, clip);
            }
            Paint::Pict(x) => self.picture(path, x, at, t, alpha, clip),
        }
    }
    /// A path filled with something that lies on the picture itself.
    fn shaded(&mut self, path: &Path, p: &tiny_skia::Paint, t: Transform, clip: Option<&Mask>) {
        if let Some(path) = path.clone().transform(t) {
            self.pix.fill_path(&path, p, FillRule::EvenOdd, Transform::identity(), clip);
        }
    }

    /// The part of the picture a path covers.
    fn covered(&self, path: &Path, t: Transform) -> Option<(i32, i32, u32, u32)> {
        let b = path.clone().transform(t)?.bounds();
        let (w, h) = (self.pix.width() as f32, self.pix.height() as f32);
        let (l, u, r, d) = (b.left().floor().clamp(0.0, w), b.top().floor().clamp(0.0, h), b.right().ceil().clamp(0.0, w), b.bottom().ceil().clamp(0.0, h));
        (r > l && d > u).then_some((l as i32, u as i32, (r - l) as u32, (d - u) as u32))
    }

    fn gradient(&self, path: &Path, g: &Gradient, at: &Place, t: Transform) -> Option<(i32, i32, Pixmap)> {
        let (x, y, w, h) = self.covered(path, t)?;
        let mut layer = Pixmap::new(w, h)?;
        let shades = Shades::new(g, at, t)?;
        for (j, row) in layer.pixels_mut().chunks_exact_mut(w as usize).enumerate() {
            shades.row(x as f32 + 0.5, (y + j as i32) as f32 + 0.5, row);
        }
        Some((x, y, layer))
    }

    fn picture(&mut self, path: &Path, x: &Picture, at: &Place, t: Transform, alpha: f32, clip: Option<&Mask>) {
        let k = (t.sx * t.sx + t.ky * t.ky).sqrt();
        let alpha = alpha * x.alpha;
        let keep = (1.0 - x.crop[0] - x.crop[2], 1.0 - x.crop[1] - x.crop[3]);
        if keep.0 <= 0.001 || keep.1 <= 0.001 {
            return;
        }
        let changed = |p: std::sync::Arc<Pix>| if x.change.is_empty() { p } else { std::sync::Arc::new(change(&p, &x.change)) };
        match &x.fit {
            Fit::Stretch(f) => {
                // where the part that is kept goes, in the box
                let (l, u) = (f[0] * at.w, f[1] * at.h);
                let (w, h) = (at.w - l - f[2] * at.w, at.h - u - f[3] * at.h);
                if w <= 0.0 || h <= 0.0 {
                    return;
                }
                let want = ((w * k / keep.0).round().max(1.0) as u32, (h * k / keep.1).round().max(1.0) as u32);
                let Some(p) = self.pictures.get(x.id, want, self.bytes).map(changed) else { return };
                // straight on the picture and with straight edges: every point is reckoned once, which is quickest and sharpest
                if t.kx == 0.0 && t.ky == 0.0 && t.sx > 0.0 && t.sy > 0.0 && clip.is_none() && is_box(path, at) {
                    let r = [l * t.sx + t.tx, u * t.sy + t.ty, (l + w) * t.sx + t.tx, (u + h) * t.sy + t.ty];
                    self.put(&p, x.crop, r, alpha);
                    return;
                }
                let (pw, ph) = (p.w as f32, p.h as f32);
                let Some(r) = PixmapRef::from_bytes(&p.px, p.w, p.h) else { return };
                // from the picture's own points to the box's
                let m = Transform::from_translate(-x.crop[0] * pw, -x.crop[1] * ph).post_scale(w / (pw * keep.0), h / (ph * keep.1)).post_translate(l, u);
                let shader = Pattern::new(r, SpreadMode::Pad, FilterQuality::Bilinear, alpha, m);
                let paint = tiny_skia::Paint { shader, anti_alias: true, ..Default::default() };
                self.pix.fill_path(path, &paint, FillRule::EvenOdd, t, clip);
            }
            Fit::Tile { by, scale, mirror, from } => {
                // (as large as its file says it is: 96 points to the inch, 72 of ours)
                let Some(p) = self.pictures.get(x.id, (u32::MAX, u32::MAX), self.bytes).map(changed) else { return };
                let (w, h) = (p.w as f32 * 0.75 * scale.0.abs().max(0.001), p.h as f32 * 0.75 * scale.1.abs().max(0.001));
                let p = if mirror.0 || mirror.1 { std::sync::Arc::new(mirrored(&p, *mirror)) } else { p };
                let (nx, ny) = (if mirror.0 { 2.0 } else { 1.0 }, if mirror.1 { 2.0 } else { 1.0 });
                let ox = match from.as_ref() {
                    "t" | "ctr" | "b" => (at.w - w) / 2.0,
                    "tr" | "r" | "br" => at.w - w,
                    _ => 0.0,
                };
                let oy = match from.as_ref() {
                    "l" | "ctr" | "r" => (at.h - h) / 2.0,
                    "bl" | "b" | "br" => at.h - h,
                    _ => 0.0,
                };
                // (made as large as it is drawn first, so that it is smooth)
                let to = ((w * nx * k).round().clamp(1.0, 8000.0) as u32, (h * ny * k).round().clamp(1.0, 8000.0) as u32);
                let small = resample::<4>(&p.px, (p.w, p.h), [0.0, 0.0, p.w as f32, p.h as f32], to);
                let Some(r) = PixmapRef::from_bytes(&small, to.0, to.1) else { return };
                let m = Transform::from_scale(w * nx / to.0 as f32, h * ny / to.1 as f32).post_translate(ox + by.0, oy + by.1);
                let shader = Pattern::new(r, SpreadMode::Repeat, FilterQuality::Bilinear, alpha, m);
                let paint = tiny_skia::Paint { shader, anti_alias: true, ..Default::default() };
                self.pix.fill_path(path, &paint, FillRule::EvenOdd, t, clip);
            }
        }
    }

    /// The part of a picture that is kept (`crop` cut off) put in a rectangle of ours.
    fn put(&mut self, p: &Pix, crop: [f32; 4], r: [f32; 4], alpha: f32) {
        let (cw, ch) = (self.pix.width() as f32, self.pix.height() as f32);
        // the points of ours it touches
        let (l, u, rr, d) = (r[0].max(0.0).floor(), r[1].max(0.0).floor(), r[2].min(cw).ceil(), r[3].min(ch).ceil());
        if rr <= l || d <= u {
            return;
        }
        let (pw, ph) = (p.w as f32, p.h as f32);
        let (sx, sy) = (pw * (1.0 - crop[0] - crop[2]) / (r[2] - r[0]), ph * (1.0 - crop[1] - crop[3]) / (r[3] - r[1]));
        let area = [crop[0] * pw + (l - r[0]) * sx, crop[1] * ph + (u - r[1]) * sy, crop[0] * pw + (rr - r[0]) * sx, crop[1] * ph + (d - r[1]) * sy];
        let to = ((rr - l) as u32, (d - u) as u32);
        // (exactly as large as it is drawn already: only copied)
        let near = |a: f32, b: f32| (a - b).abs() < 0.02;
        let same = to == (p.w, p.h) && near(area[0], 0.0) && near(area[1], 0.0) && near(area[2], pw) && near(area[3], ph);
        let made;
        let src: &[u8] = if same {
            &p.px
        } else {
            made = resample::<4>(&p.px, (p.w, p.h), area, to);
            &made
        };
        let w = self.pix.width() as usize;
        let edge = |a: f32, b: f32, i: f32| ((i + 1.0).min(b) - i.max(a)).clamp(0.0, 1.0);
        // (beyond the picture's own edge there is nothing: a crop below 0)
        let inside = crop.iter().all(|c| *c >= 0.0);
        for (j, row) in src.chunks_exact(to.0 as usize * 4).enumerate() {
            let y = u + j as f32;
            let vy = edge(r[1], r[3], y) * alpha;
            let at = (y as usize * w + l as usize) * 4;
            let out = &mut self.pix.data_mut()[at..at + row.len()];
            if p.solid && vy >= 0.999 && inside && r[0] <= l + 0.001 && r[2] >= rr - 0.001 {
                out.copy_from_slice(row);
                continue;
            }
            for (i, (o, s)) in out.chunks_exact_mut(4).zip(row.chunks_exact(4)).enumerate() {
                let mut v = vy * edge(r[0], r[2], l + i as f32);
                if !inside {
                    let (sx, sy) = (area[0] + (i as f32 + 0.5) * sx, area[1] + (j as f32 + 0.5) * sy);
                    if sx < 0.0 || sy < 0.0 || sx > pw || sy > ph {
                        v = 0.0;
                    }
                }
                over(o, [s[0], s[1], s[2], s[3]], (v * 256.0) as u32);
            }
        }
    }

    fn stroke(&mut self, path: &Path, l: &Line, only: Option<Rgba>, at: &Place, t: Transform, k: f32) {
        if l.paint.is_none() {
            return;
        }
        // (never thinner than a screen can show: a hair in PowerPoint is one point of the screen)
        let width = l.width.max(0.75 / k);
        let dash = if l.dash.len() >= 2 { StrokeDash::new(l.dash.iter().map(|d| d * width).collect(), 0.0) } else { None };
        let s = Stroke {
            width,
            miter_limit: if let Join::Miter(m) = l.join { m.max(1.0) } else { 4.0 },
            line_cap: match l.cap {
                Cap::Flat => LineCap::Butt,
                Cap::Round => LineCap::Round,
                Cap::Square => LineCap::Square,
            },
            line_join: match l.join {
                Join::Round => LineJoin::Round,
                Join::Bevel => LineJoin::Bevel,
                Join::Miter(_) => LineJoin::Miter,
            },
            dash,
        };
        let mut p = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        let mut held = None;
        match (&l.paint, only) {
            (_, Some(c)) => p.set_color(solid(c)),
            (Paint::Grad(g), _) => {
                held = path.stroke(&s, k).and_then(|o| self.gradient(&o, g, at, t));
                if held.is_none() {
                    p.set_color(solid(l.paint.color().unwrap_or(Rgba::BLACK)));
                }
            }
            (f, _) => p.set_color(solid(f.color().unwrap_or(Rgba::BLACK))),
        }
        if let Some((x, y, layer)) = &held {
            p.shader = Pattern::new(layer.as_ref(), SpreadMode::Pad, FilterQuality::Nearest, 1.0, Transform::from_translate(*x as f32, *y as f32));
            if let Some(o) = path.stroke(&s, k).and_then(|o| o.transform(t)) {
                self.pix.fill_path(&o, &p, FillRule::Winding, Transform::identity(), None);
            }
        } else {
            self.pix.stroke_path(path, &p, &s, t, None);
        }
        for e in crate::shapes::ends(path, l, width) {
            match e.1 {
                true => self.pix.fill_path(&e.0, &p, FillRule::Winding, t, None),
                false => self.pix.stroke_path(&e.0, &p, &Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() }, t, None),
            }
        }
    }

    // ------------------------------------------------------------------------------------------------------- the words

    /// `fx`: the box's own shadow, when there is nothing of the box to throw it: its words do.
    fn words(&mut self, x: &Text, i: &Item, k: f32, fx: Option<&Effects>) {
        let area = Place { x: 0.0, y: 0.0, w: x.area[2] - x.area[0], h: x.area[3] - x.area[1], ..Place::default() };
        let laid = text::lay(x, area.w, area.h);
        if laid.glyphs.is_empty() && laid.pictures.is_empty() && laid.bars.is_empty() {
            return;
        }
        // the words turn with their box, but are not mirrored; upside down when it is
        let p = &i.at;
        let (cx, cy) = (p.w / 2.0, p.h / 2.0);
        let (mut ax, mut ay) = (x.area[0], x.area[1]);
        if p.flip_h {
            ax = p.w - x.area[2];
        }
        if p.flip_v {
            ay = p.h - x.area[3];
        }
        let box_to = Transform::from_translate(ax - cx, ay - cy).post_concat(Transform::from_rotate(p.turn + if p.flip_v { 180.0 } else { 0.0 })).post_translate(p.x + cx, p.y + cy).post_scale(k, k);
        let (w, h) = (area.w, area.h);
        let mut t = match x.quarter % 4 {
            0 => Transform::identity(),
            1 => Transform::from_row(0.0, 1.0, -1.0, 0.0, w, 0.0),
            2 => Transform::from_row(-1.0, 0.0, 0.0, -1.0, w, h),
            _ => Transform::from_row(0.0, -1.0, 1.0, 0.0, 0.0, h),
        };
        if x.turn != 0.0 {
            t = t.post_concat(Transform::from_rotate_at(x.turn, w / 2.0, h / 2.0));
        }
        if x.warp && laid.width > 0.0 && laid.height > 0.0 {
            // (WordArt: as large as its box)
            let (l, r) = laid.glyphs.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), g| (l.min(g.x), r.max(g.x + g.font.width(g.id) * g.size)));
            let (u, d) = laid.glyphs.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(u, d), g| (u.min(g.y - g.size * 0.9), d.max(g.y + g.size * 0.25)));
            if r > l && d > u {
                t = Transform::from_translate(-l, -u).post_scale(w / (r - l), h / (d - u)).post_concat(t);
            }
        }
        let t = t.post_concat(box_to);
        for (id, bx, by, side) in &laid.pictures {
            let pic = Picture { id: *id, crop: [0.0; 4], fit: Fit::Stretch([0.0; 4]), alpha: 1.0, change: Vec::new() };
            let at = Place { x: 0.0, y: 0.0, w: *side, h: *side, ..Place::default() };
            if let Some(r) = rect(0.0, 0.0, *side, *side) {
                self.picture(&r, &pic, &at, t.pre_translate(*bx, *by), 1.0, None);
            }
        }
        for b in laid.bars.iter().filter(|b| b.behind) {
            if let Some(r) = rect(b.x, b.y, b.w, b.h) {
                self.fill(&r, &b.paint, &area, t, 1.0, None);
            }
        }
        // what is thrown under them first: by the box, when nothing else of it is seen, then by letters that have a shadow of
        // their own
        let mut under = |fx: &Effects, only: Option<u32>| {
            let mut one = |color: Rgba, blur: f32, moved: Transform, grow: f32| {
                let t = t.post_concat(moved);
                // (each letter's box with its size beside it: no letter reaches further)
                let boxes = laid.glyphs.iter().filter(|g| only.is_none_or(|o| g.style == o)).map(|g| {
                    let wide = g.font.width(g.id) * g.size * g.wide.max(1.0);
                    (g.x - g.size, g.y - g.size * 1.5, g.x + wide + g.size, g.y + g.size)
                });
                let Some((x0, y0, w, h)) = self.around(boxes, t, grow + blur * 3.0 + 2.0) else { return };
                let mut m = vec![0u8; w * h];
                letters(&laid, only, t.post_translate(-(x0 as f32), -(y0 as f32)), (w, h), &mut |x, y, row, _| {
                    for (o, &v) in m[y * w + x..].iter_mut().zip(row) {
                        *o = (*o).max(v);
                    }
                });
                soft(&mut m, w, h, grow, blur);
                tint(&mut self.pix, &m, (x0, y0, w), color);
            };
            if let Some(g) = &fx.glow {
                one(g.color, g.size * k * 0.5, Transform::identity(), g.size * k * 0.5);
            }
            if let Some(s) = &fx.shadow {
                one(s.color, s.blur * k / 2.0, thrown(s, &area, k), 0.0);
            }
        };
        if let Some(fx) = fx {
            under(fx, None);
        }
        for (n, s) in laid.styles.iter().enumerate() {
            under(&s.fx, Some(n as u32));
        }
        // the letters
        let (cw, ch) = (self.pix.width() as usize, self.pix.height() as usize);
        let paints: Vec<Option<Ink>> = laid.styles.iter().map(|s| self.ink(&s.fill, &area, t)).collect();
        let pix = self.pix.data_mut();
        letters(&laid, None, t, (cw, ch), &mut |x, y, row, style| {
            let Some(Some(ink)) = paints.get(style as usize) else { return };
            let out = &mut pix[(y * cw + x) * 4..];
            match ink {
                Ink::One(c) => {
                    for (o, &v) in out.chunks_exact_mut(4).zip(row) {
                        if v > 0 {
                            over(o, *c, v as u32 + (v as u32 >> 7));
                        }
                    }
                }
                Ink::Layer(x0, y0, l) => {
                    let (lw, lh) = (l.width() as i32, l.height() as i32);
                    for (i, (o, &v)) in out.chunks_exact_mut(4).zip(row).enumerate() {
                        let (lx, ly) = ((x + i) as i32 - x0, y as i32 - y0);
                        if v > 0 && lx >= 0 && ly >= 0 && lx < lw && ly < lh {
                            let j = ((ly * lw + lx) * 4) as usize;
                            let d = &l.data()[j..j + 4];
                            over(o, [d[0], d[1], d[2], d[3]], v as u32 + (v as u32 >> 7));
                        }
                    }
                }
            }
        });
        for (n, s) in laid.styles.iter().enumerate() {
            if let Some(l) = s.line.as_ref().filter(|l| !l.paint.is_none()) {
                self.outlined(&laid, n as u32, l, t);
            }
        }
        for b in laid.bars.iter().filter(|b| !b.behind) {
            self.bar(b, &area, t);
        }
    }

    /// What letters are painted with: one colour, or a layer over the whole box.
    fn ink(&self, p: &Paint, area: &Place, t: Transform) -> Option<Ink> {
        match p {
            Paint::None => None,
            Paint::Grad(g) => {
                let (x, y, l) = self.gradient(&rect(-area.w, -area.h, area.w * 3.0, area.h * 3.0)?, g, area, t)?;
                Some(Ink::Layer(x, y, l))
            }
            Paint::Pict(_) => {
                let mut c = Canvas { pix: Pixmap::new(self.pix.width(), self.pix.height())?, pictures: self.pictures, bytes: self.bytes };
                c.fill(&rect(0.0, 0.0, area.w, area.h)?, p, area, t, 1.0, None);
                Some(Ink::Layer(0, 0, c.pix))
            }
            p => p.color().map(|c| Ink::One(premultiplied(c).map(|v| v.round() as u8))),
        }
    }

    fn outlined(&mut self, laid: &Laid, style: u32, l: &Line, t: Transform) {
        let mut p = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        p.set_color(solid(l.paint.color().unwrap_or(Rgba::BLACK)));
        for g in laid.glyphs.iter().filter(|g| g.style == style) {
            let mut b = PathBuilder::new();
            for c in g.font.shape(g.id).iter() {
                use zeno::Command::*;
                match c {
                    MoveTo(p) => b.move_to(p.x, p.y),
                    LineTo(p) => b.line_to(p.x, p.y),
                    QuadTo(c, p) => b.quad_to(c.x, c.y, p.x, p.y),
                    CurveTo(c, d, p) => b.cubic_to(c.x, c.y, d.x, d.y, p.x, p.y),
                    Close => b.close(),
                }
            }
            let Some(path) = b.finish() else { continue };
            let s = g.size / g.font.upm;
            let Some(path) = path.transform(Transform::from_row(s * if g.wide > 0.0 { g.wide } else { 1.0 }, 0.0, if g.font.slant { SLANT * s } else { 0.0 }, -s, g.x, g.y)) else { continue };
            self.pix.stroke_path(&path, &p, &Stroke { width: l.width.max(0.1), line_join: LineJoin::Round, ..Stroke::default() }, t, None);
        }
    }

    fn bar(&mut self, b: &text::Bar, area: &Place, t: Transform) {
        let dash = match b.kind {
            Underline::Dotted => Some(vec![b.h, b.h]),
            Underline::Dashed => Some(vec![b.h * 4.0, b.h * 2.0]),
            _ => None,
        };
        if b.kind == Underline::Wavy || dash.is_some() {
            let mut p = PathBuilder::new();
            let y = b.y + b.h / 2.0;
            p.move_to(b.x, y);
            if b.kind == Underline::Wavy {
                let (mut x, s) = (b.x, b.h * 2.0);
                let mut up = true;
                while x < b.x + b.w {
                    p.quad_to(x + s / 2.0, if up { y - s } else { y + s }, x + s, y);
                    x += s;
                    up = !up;
                }
            } else {
                p.line_to(b.x + b.w, y);
            }
            let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
            paint.set_color(solid(b.paint.color().unwrap_or(Rgba::BLACK)));
            if let Some(p) = p.finish() {
                self.pix.stroke_path(&p, &paint, &Stroke { width: b.h, dash: dash.and_then(|d| StrokeDash::new(d, 0.0)), ..Stroke::default() }, t, None);
            }
            return;
        }
        if let Some(r) = rect(b.x, b.y, b.w, b.h) {
            self.fill(&r, &b.paint, area, t, 1.0, None);
        }
    }
}

enum Ink {
    One([u8; 4]),
    Layer(i32, i32, Pixmap),
}

/// What colour a gradient has at each point of the picture.
struct Shades {
    look: Vec<tiny_skia::PremultipliedColorU8>,
    /// from the picture's points back to the box's, and how large that is
    back: Transform,
    size: (f32, f32),
    way: Way,
}
impl Shades {
    fn new(g: &Gradient, at: &Place, t: Transform) -> Option<Shades> {
        Some(Shades { look: table(&g.stops), back: t.invert()?, size: (at.w.max(0.01), at.h.max(0.01)), way: g.way.clone() })
    }
    /// The colours from a point on to the right.
    fn row(&self, px: f32, py: f32, out: &mut [tiny_skia::PremultipliedColorU8]) {
        let (back, (bw, bh), n) = (&self.back, self.size, (self.look.len() - 1) as f32);
        let place = |t: f32| self.look[(t.clamp(0.0, 1.0) * n + 0.5) as usize];
        match self.way {
            Way::Line { angle, scaled } => {
                let (s, c) = angle.to_radians().sin_cos();
                let (dx, dy) = if scaled { (c / bw, s / bh) } else { (c, s) };
                let half = (bw * dx).abs() / 2.0 + (bh * dy).abs() / 2.0;
                let k = 1.0 / (2.0 * half.max(1e-6));
                let at = |px: f32, py: f32| {
                    let (u, v) = (back.sx * px + back.kx * py + back.tx, back.ky * px + back.sy * py + back.ty);
                    ((u - bw / 2.0) * dx + (v - bh / 2.0) * dy) * k + 0.5
                };
                let (first, step) = (at(px, py), at(1.0, 0.0) - at(0.0, 0.0));
                if step.abs() < 1e-7 {
                    out.fill(place(first));
                } else {
                    out.iter_mut().enumerate().for_each(|(i, p)| *p = place(first + step * i as f32));
                }
            }
            Way::Out { round, from } => {
                let (l, u, r, d) = (from[0] * bw, from[1] * bh, bw - from[2] * bw, bh - from[3] * bh);
                let (r, d) = (r.max(l), d.max(u));
                for (i, p) in out.iter_mut().enumerate() {
                    let px = px + i as f32;
                    let (u0, v0) = (back.sx * px + back.kx * py + back.tx, back.ky * px + back.sy * py + back.ty);
                    *p = place(if round {
                        let (rx, ry) = (l.max(bw - r).max(0.01), u.max(bh - d).max(0.01));
                        let (a, b) = (((l - u0).max(u0 - r).max(0.0)) / rx, ((u - v0).max(v0 - d).max(0.0)) / ry);
                        ((a * a + b * b) / 2.0).sqrt()
                    } else {
                        let side = |v: f32, room: f32| if v <= 0.0 { 0.0 } else { v / room.max(0.01) };
                        side(l - u0, l).max(side(u0 - r, bw - r)).max(side(u - v0, u)).max(side(v0 - d, bh - d))
                    });
                }
            }
        }
    }
}

/// How far a letter made slanted leans.
const SLANT: f32 = 0.333;

/// Every letter's own small picture (how much of each point it covers), row by row: x, y, the row, the style.
fn letters(laid: &Laid, only: Option<u32>, t: Transform, (w, h): (usize, usize), row: &mut dyn FnMut(usize, usize, &[u8], u32)) {
    let mut space = zeno::Scratch::new();
    let (mut m, mut m2): (Vec<u8>, Vec<u8>) = (Vec::new(), Vec::new());
    for g in laid.glyphs.iter().filter(|g| only.is_none_or(|o| g.style == o)) {
        let s = g.size / g.font.upm;
        let wide = if g.wide > 0.0 { g.wide } else { 1.0 };
        let one = t.pre_translate(g.x, g.y).pre_concat(Transform::from_row(s * wide, 0.0, if g.font.slant { SLANT * s } else { 0.0 }, -s, 0.0, 0.0));
        // (far outside the picture)
        let reach = g.size * (t.sx.abs() + t.kx.abs() + t.ky.abs() + t.sy.abs()) * 3.0;
        if one.tx < -reach || one.ty < -reach || one.tx > w as f32 + reach || one.ty > h as f32 + reach {
            continue;
        }
        let shape = g.font.shape(g.id);
        if shape.is_empty() {
            continue;
        }
        let z = zeno::Transform { xx: one.sx, xy: one.ky, yx: one.kx, yy: one.sy, x: one.tx, y: one.ty };
        let mut draw = |out: &mut Vec<u8>, style: zeno::Style| {
            let mut k = zeno::Mask::with_scratch(&shape[..], &mut space);
            k.transform(Some(z)).style(style);
            k.inspect(|_, w, h| {
                out.clear();
                out.resize(w as usize * h as usize, 0);
            });
            k.render_into(out, None)
        };
        let mut p = draw(&mut m, zeno::Fill::NonZero.into());
        if g.font.thick {
            // (a letter without a bold form of its own: with a line around it, as Windows makes it)
            let q = draw(&mut m2, zeno::Stroke::new(g.font.upm / 64.0).into());
            let (iw, ih) = (q.width as usize, q.height as usize);
            for y in 0..p.height as usize {
                let ty = y as i32 + p.top - q.top;
                if ty < 0 || ty as usize >= ih {
                    continue;
                }
                for x in 0..p.width as usize {
                    let tx = x as i32 + p.left - q.left;
                    if tx >= 0 && (tx as usize) < iw {
                        let o = &mut m2[ty as usize * iw + tx as usize];
                        *o = (*o as u32 + m[y * p.width as usize + x] as u32).min(255) as u8;
                    }
                }
            }
            std::mem::swap(&mut m, &mut m2);
            p = q;
        }
        let (pw, ph) = (p.width as i32, p.height as i32);
        let (l, r) = (p.left.max(0), (p.left + pw).min(w as i32));
        if r <= l {
            continue;
        }
        for y in p.top.max(0)..(p.top + ph).min(h as i32) {
            let at = ((y - p.top) * pw) as usize;
            row(l as usize, y as usize, &m[at + (l - p.left) as usize..at + (r - p.left) as usize], g.style);
        }
    }
}

/// Something over what is there already: `c` as it is with its opacity in it, `v` of 256 of it.
#[inline]
fn over(o: &mut [u8], c: [u8; 4], v: u32) {
    if v == 0 {
        return;
    }
    let left = 65280 - c[3] as u32 * v;
    for i in 0..4 {
        o[i] = ((c[i] as u32 * v * 255 + o[i] as u32 * left + 32640) / 65280) as u8;
    }
}

/// Where a shadow falls.
fn thrown(s: &Shadow, at: &Place, k: f32) -> Transform {
    let mut t = Transform::from_translate(s.dx * k, s.dy * k);
    if s.scale != (1.0, 1.0) {
        let (cx, cy) = ((at.x + at.w * s.from.0) * k, (at.y + at.h * s.from.1) * k);
        t = Transform::from_translate(-cx, -cy).post_scale(s.scale.0, s.scale.1).post_translate(cx, cy).post_concat(t);
    }
    t
}

/// A colour laid over the picture where the mask says; the mask begins at a place in it, and is so wide.
fn tint(p: &mut Pixmap, m: &[u8], (x, y, w): (usize, usize, usize), c: Rgba) {
    let c = premultiplied(c).map(|v| v.round() as u8);
    let all = p.width() as usize * 4;
    for (out, row) in p.data_mut().chunks_exact_mut(all).skip(y).zip(m.chunks_exact(w)) {
        for (o, &v) in out[x * 4..].chunks_exact_mut(4).zip(row) {
            if v > 0 {
                over(o, c, v as u32 + (v as u32 >> 7));
            }
        }
    }
}

/// A silhouette grown, then blurred: a shadow, or light around something. Nothing fine is left of what is blurred, so it is
/// reckoned at a smaller size (by a third of what it is blurred) and made large again: the light around the words of a slide
/// took half a second.
fn soft(m: &mut [u8], w: usize, h: usize, grow: f32, sigma: f32) {
    let f = (sigma / 3.0).floor().clamp(1.0, 8.0) as usize;
    if f < 2 {
        if grow > 0.0 {
            spread(m, w, h, grow);
        }
        return blurred(m, w, h, sigma);
    }
    let (sw, sh) = (w.div_ceil(f), h.div_ceil(f));
    // each square of points made one: as full as all of it, or as its fullest when it grows (that is most of a square already)
    let mut s = if grow > 0.0 {
        let mut s = vec![0u8; sw * sh];
        for (y, row) in m.chunks_exact(w).enumerate().filter(|(_, r)| r.iter().any(|&v| v > 0)) {
            for (o, c) in s[y / f * sw..].iter_mut().zip(row.chunks(f)) {
                *o = c.iter().fold(*o, |a, &v| a.max(v));
            }
        }
        // (by whole steps, and what lies between two of them by its part)
        let by = (grow / f as f32 - 0.85).max(0.0);
        let mut more = s.clone();
        spread(&mut s, sw, sh, by.floor());
        spread(&mut more, sw, sh, by.floor() + 1.0);
        let part = (by.fract() * 256.0) as u32;
        s.iter_mut().zip(&more).for_each(|(a, &b)| *a = ((*a as u32 * (256 - part) + b as u32 * part) >> 8) as u8);
        s
    } else {
        crate::pictures::squares::<1>(m, w, h, f)
    };
    blurred(&mut s, sw, sh, sigma / f as f32);
    // (each point between the four nearest)
    let between = |n: usize, most: usize| -> Vec<(usize, u32)> {
        let one = |i: usize| {
            let v = ((i as f32 + 0.5) / f as f32 - 0.5).clamp(0.0, (most - 1) as f32);
            let a = (v as usize).min(most.saturating_sub(2));
            (a, ((v - a as f32) * 256.0) as u32)
        };
        (0..n).map(one).collect()
    };
    let (across, down) = (between(w, sw), between(h, sh));
    let mut line = vec![0u32; sw + 1];
    for (row, &(a, part)) in m.chunks_exact_mut(w).zip(&down) {
        let (u, d) = (&s[a * sw..(a + 1) * sw], &s[(a + 1).min(sh - 1) * sw..][..sw]);
        for (l, (&u, &d)) in line.iter_mut().zip(u.iter().zip(d)) {
            *l = u as u32 * (256 - part) + d as u32 * part;
        }
        if line.iter().all(|&v| v == 0) {
            row.fill(0);
            continue;
        }
        for (o, &(x, part)) in row.iter_mut().zip(&across) {
            *o = ((line[x] * (256 - part) + line[x + 1] * part + 32768) >> 16) as u8;
        }
    }
}

/// Three times a plain average over a small square: as good as a bell curve, whatever its width costs the same.
fn blurred(m: &mut [u8], w: usize, h: usize, sigma: f32) {
    if sigma < 0.3 {
        return;
    }
    // (only where there is something: a line of words is a small part of a slide)
    let reach = (sigma * 3.0).ceil() as usize + 2;
    let Some(top) = m.chunks_exact(w).position(|r| r.iter().any(|&v| v > 0)) else { return };
    let last = m.chunks_exact(w).rposition(|r| r.iter().any(|&v| v > 0)).unwrap_or(top);
    let (from, to) = (top.saturating_sub(reach), (last + reach + 1).min(h));
    let side = ((sigma * sigma * 4.0 + 1.0).sqrt() / 2.0).max(0.5);
    let r = side.floor().max(0.0) as usize;
    // (the part of a point at each end, so that a small blur is not a step)
    let part = ((side - r as f32) * 256.0) as u32;
    let all = (2 * r as u32 + 1) * 256 + 2 * part;
    let mut buf = vec![0u8; w.max(h)];
    let mut line = |get: &dyn Fn(&[u8], usize) -> u8, m: &mut [u8], set: &dyn Fn(&mut [u8], usize, u8), n: usize| {
        for i in 0..n {
            buf[i] = get(m, i);
        }
        let mut sum: u32 = (0..=r.min(n - 1)).map(|i| buf[i] as u32).sum();
        for i in 0..n {
            let (a, b) = (if i > r { buf[i - r - 1] } else { 0 } as u32, if i + r + 1 < n { buf[i + r + 1] } else { 0 } as u32);
            set(m, i, ((sum * 256 + (a + b) * part + all / 2) / all) as u8);
            sum += b;
            if i >= r {
                sum -= buf[i - r] as u32;
            }
        }
    };
    for _ in 0..3 {
        for y in from..to {
            let row = &mut m[y * w..(y + 1) * w];
            if row.iter().any(|&v| v > 0) {
                line(&|m, i| m[i], row, &|m, i, v| m[i] = v, w);
            }
        }
    }
    // (down the columns, eight side by side: a picture is not quick to go down)
    let rows = to - from;
    let mut sums = vec![0u32; w];
    let mut old = vec![0u8; rows * w];
    for _ in 0..3 {
        old.copy_from_slice(&m[from * w..to * w]);
        sums.fill(0);
        for y in 0..=r.min(rows - 1) {
            for (s, &v) in sums.iter_mut().zip(&old[y * w..(y + 1) * w]) {
                *s += v as u32;
            }
        }
        let none = vec![0u8; w];
        for y in 0..rows {
            let a = if y > r { &old[(y - r - 1) * w..(y - r) * w] } else { &none[..] };
            let b = if y + r + 1 < rows { &old[(y + r + 1) * w..(y + r + 2) * w] } else { &none[..] };
            let c = if y >= r { &old[(y - r) * w..(y - r + 1) * w] } else { &none[..] };
            let out = &mut m[(from + y) * w..(from + y + 1) * w];
            for x in 0..w {
                out[x] = ((sums[x] * 256 + (a[x] as u32 + b[x] as u32) * part + all / 2) / all) as u8;
                sums[x] = sums[x] + b[x] as u32 - c[x] as u32;
            }
        }
    }
}

/// Everything grown by `by` points on each side.
fn spread(m: &mut [u8], w: usize, h: usize, by: f32) {
    let r = by.round() as usize;
    if r == 0 {
        return;
    }
    // (a round brush, as rows of its height)
    let old = m.to_vec();
    let half: Vec<usize> = (0..=r).map(|dy| (((r * r - dy * dy) as f32).sqrt()).round() as usize).collect();
    let mut wide = vec![0u8; w];
    for y in 0..h {
        if !old[y * w..(y + 1) * w].iter().any(|&v| v > 0) {
            continue;
        }
        for (dy, &hw) in half.iter().enumerate() {
            let src = &old[y * w..(y + 1) * w];
            for x in 0..w {
                wide[x] = *src[x.saturating_sub(hw)..(x + hw + 1).min(w)].iter().max().unwrap_or(&0);
            }
            for ty in [y.checked_sub(dy), Some(y + dy).filter(|&t| t < h && dy > 0)].into_iter().flatten() {
                for (o, &v) in m[ty * w..(ty + 1) * w].iter_mut().zip(&wide) {
                    *o = (*o).max(v);
                }
            }
        }
    }
}

/// A gradient's colours at 1024 places.
fn table(stops: &[(f32, Rgba)]) -> Vec<tiny_skia::PremultipliedColorU8> {
    let n = 1024;
    let mut s = stops.to_vec();
    s.sort_by(|a, b| a.0.total_cmp(&b.0));
    let none = tiny_skia::PremultipliedColorU8::TRANSPARENT;
    let (Some(first), Some(last)) = (s.first().copied(), s.last().copied()) else { return vec![none; 2] };
    (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            let c = if t <= first.0 {
                first.1
            } else if t >= last.0 {
                last.1
            } else {
                let j = s.iter().rposition(|x| x.0 <= t).unwrap_or(0);
                let (a, b) = (s[j], s[(j + 1).min(s.len() - 1)]);
                let v = if b.0 > a.0 { (t - a.0) / (b.0 - a.0) } else { 1.0 };
                let m = |a: f32, b: f32| a + (b - a) * v;
                Rgba { r: m(a.1.r, b.1.r), g: m(a.1.g, b.1.g), b: m(a.1.b, b.1.b), a: m(a.1.a, b.1.a) }
            };
            let [r, g, b, a] = premultiplied(c).map(|v| v.round() as u8);
            tiny_skia::PremultipliedColorU8::from_rgba(r.min(a), g.min(a), b.min(a), a).unwrap_or(none)
        })
        .collect()
}

/// Whether a path is just its box (four corners, all of them the box's).
fn is_box(p: &Path, at: &Place) -> bool {
    use tiny_skia::PathSegment::*;
    let mut corners = 0;
    let edge = |v: f32, w: f32| v.abs() < 0.01 || (v - w).abs() < 0.01;
    for s in p.segments() {
        match s {
            MoveTo(q) | LineTo(q) if edge(q.x, at.w) && edge(q.y, at.h) => corners |= 1 << ((q.x > at.w / 2.0) as u32 + 2 * (q.y > at.h / 2.0) as u32),
            Close => {}
            _ => return false,
        }
    }
    corners == 15 && p.len() <= 6
}

fn mirrored(p: &Pix, (across, down): (bool, bool)) -> Pix {
    let (w, h) = (p.w as usize, p.h as usize);
    let (nw, nh) = (if across { w * 2 } else { w }, if down { h * 2 } else { h });
    let mut px = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = (if x < w { x } else { nw - 1 - x }, if y < h { y } else { nh - 1 - y });
            let (i, j) = ((y * nw + x) * 4, (sy * w + sx) * 4);
            px[i..i + 4].copy_from_slice(&p.px[j..j + 4]);
        }
    }
    Pix { w: nw as u32, h: nh as u32, px, solid: p.solid, full: p.full }
}

/// A picture made grey, brighter, two colours...
fn change(p: &Pix, how: &[Change]) -> Pix {
    let mut px = p.px.clone();
    let mut solid = p.solid;
    for q in px.chunks_exact_mut(4) {
        let a = q[3] as f32 / 255.0;
        if a == 0.0 {
            continue;
        }
        let mut c = Rgba { r: q[0] as f32 / 255.0 / a, g: q[1] as f32 / 255.0 / a, b: q[2] as f32 / 255.0 / a, a };
        for h in how {
            let light = 0.299 * c.r + 0.587 * c.g + 0.114 * c.b;
            c = match h {
                Change::Gray => Rgba { r: light, g: light, b: light, a: c.a },
                Change::TwoTone(t) => if light >= *t { Rgba::WHITE.alpha(c.a) } else { Rgba::BLACK.alpha(c.a) },
                Change::Duotone(x, y) => Rgba { r: x.r + (y.r - x.r) * light, g: x.g + (y.g - x.g) * light, b: x.b + (y.b - x.b) * light, a: c.a },
                Change::Light(b, k) => {
                    let f = |v: f32| {
                        let v = if *b >= 0.0 { v * (1.0 - b) + b } else { v * (1.0 + b) };
                        let s = if *k >= 0.0 { 1.0 / (1.0 - k).max(0.004) } else { 1.0 + k };
                        ((v - 0.5) * s + 0.5).clamp(0.0, 1.0)
                    };
                    Rgba { r: f(c.r), g: f(c.g), b: f(c.b), a: c.a }
                }
                Change::Color(from, to) => {
                    let near = |a: f32, b: f32| (a - b).abs() < 0.02;
                    if near(c.r, from.r) && near(c.g, from.g) && near(c.b, from.b) { to.alpha(to.a * c.a) } else { c }
                }
            };
        }
        solid &= c.a >= 0.999;
        q.copy_from_slice(&premultiplied(c).map(|v| v.round() as u8));
    }
    Pix { w: p.w, h: p.h, px, solid, full: p.full }
}

/// The small squares of eight points PowerPoint's patterns are made of.
fn pattern(fore: Rgba, back: Rgba, name: &str) -> Option<Pixmap> {
    let rows = crate::shapes::pattern(name);
    let (f, b) = (premultiplied(fore).map(|v| v.round() as u8), premultiplied(back).map(|v| v.round() as u8));
    let mut p = Pixmap::new(8, 8)?;
    for (i, q) in p.data_mut().chunks_exact_mut(4).enumerate() {
        q.copy_from_slice(if rows[i / 8] >> (7 - i % 8) & 1 == 1 { &f } else { &b });
    }
    Some(p)
}

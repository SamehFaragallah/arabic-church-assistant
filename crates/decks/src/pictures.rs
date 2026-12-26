//! The pictures inside a presentation: opened when a slide needs one, made as small as it is drawn, and kept while there is
//! room (64 MB): a deck of songs has the same picture behind every slide, and a photograph from a phone is 48 MB at its
//! full size but 8 MB as large as a projector shows it.
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex, MutexGuard};

use image::{DynamicImage, ImageDecoder, ImageReader};

/// How much of them is kept.
const KEEP: usize = 64 << 20;

/// A picture's points, each multiplied by its opacity, as they are drawn.
pub struct Pix {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
    /// nothing shows through it
    pub solid: bool,
    /// how large it is in its file
    pub full: (u32, u32),
}
impl Pix {
    fn bytes(&self) -> usize {
        self.px.len()
    }
}

#[derive(Default)]
struct Slot {
    pix: Mutex<Option<Arc<Pix>>>,
}
#[derive(Default)]
struct Kept {
    slots: HashMap<usize, (Arc<Slot>, u64)>,
    clock: u64,
}
#[derive(Default)]
pub struct Pictures {
    kept: Mutex<Kept>,
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Pictures {
    /// A picture at least this large (or as large as it is), from its file's bytes the first time. Two that ask for one at
    /// once wait for the same work.
    pub fn get(&self, id: usize, want: (u32, u32), bytes: &dyn Fn(usize) -> Option<Vec<u8>>) -> Option<Arc<Pix>> {
        let slot = {
            let mut k = lock(&self.kept);
            k.clock += 1;
            let now = k.clock;
            let e = k.slots.entry(id).or_default();
            e.1 = now;
            e.0.clone()
        };
        let mut p = lock(&slot.pix);
        if let Some(p) = p.as_ref().filter(|p| (p.w >= want.0 && p.h >= want.1) || (p.w, p.h) == p.full) {
            return Some(p.clone());
        }
        // (one a little larger was asked for before: the next is made as large as either)
        let want = p.as_ref().map_or(want, |p| (want.0.max(p.w), want.1.max(p.h)));
        let new = bytes(id).and_then(|b| std::panic::catch_unwind(|| open(&b, want)).ok().flatten()).map(Arc::new);
        *p = new.clone();
        drop(p);
        self.forget(id);
        new
    }
    /// The ones not used for longest are let go when there are too many.
    fn forget(&self, but: usize) {
        let mut k = lock(&self.kept);
        let mut all: Vec<(u64, usize, usize)> = k.slots.iter().map(|(id, (s, t))| (*t, *id, s.pix.try_lock().ok().and_then(|p| p.as_ref().map(|p| p.bytes())).unwrap_or(0))).collect();
        let mut sum: usize = all.iter().map(|a| a.2).sum();
        all.sort_unstable();
        for (_, id, n) in all {
            if sum <= KEEP {
                break;
            }
            if id != but && n > 0 {
                k.slots.remove(&id);
                sum -= n;
            }
        }
    }
}

/// A picture file, made smaller if it is larger than needed.
fn open(b: &[u8], want: (u32, u32)) -> Option<Pix> {
    #[cfg(windows)]
    if let Some(p) = crate::metafile::open(b, want) {
        return Some(p);
    }
    let d = ImageReader::new(Cursor::new(b)).with_guessed_format().ok()?.into_decoder().ok()?;
    // (memory for the size it says is asked for at once: a broken file can say any)
    if d.total_bytes() > 1 << 30 {
        return None;
    }
    let i = DynamicImage::from_decoder(d).ok()?;
    let full = (i.width(), i.height());
    if full.0 == 0 || full.1 == 0 {
        return None;
    }
    let to = (want.0.clamp(1, full.0), want.1.clamp(1, full.1));
    Some(match i {
        DynamicImage::ImageRgb8(i) => finish::<3>(i.as_raw(), full, to),
        i if !i.color().has_alpha() => finish::<3>(i.into_rgb8().as_raw(), full, to),
        i => {
            let mut i = i.into_rgba8();
            for p in i.pixels_mut() {
                let a = p.0[3] as u32;
                if a < 255 {
                    for v in &mut p.0[..3] {
                        *v = ((*v as u32 * a + 127) / 255) as u8;
                    }
                }
            }
            finish::<4>(i.as_raw(), full, to)
        }
    })
}
fn finish<const N: usize>(px: &[u8], full: (u32, u32), to: (u32, u32)) -> Pix {
    let px = resample::<N>(px, full, [0.0, 0.0, full.0 as f32, full.1 as f32], to);
    let solid = N == 3 || px.iter().skip(3).step_by(4).all(|&a| a == 255);
    Pix { w: to.0, h: to.1, px, solid, full }
}

/// For each point of the new row: where it begins in the old one and how much of each point it takes.
fn weights(from: f32, to: f32, n: u32, old: u32) -> Vec<(usize, Vec<i32>)> {
    let step = (to - from) / n as f32;
    // (made smaller: every old point counts; made larger: between the two nearest)
    let reach = step.abs().max(1.0);
    (0..n)
        .map(|i| {
            let c = from + (i as f32 + 0.5) * step;
            let (a, b) = ((c - reach).floor().max(0.0) as usize, ((c + reach).ceil().max(1.0) as usize).min(old as usize));
            let a = a.min(old as usize - 1);
            let mut w: Vec<f32> = (a..b.max(a + 1)).map(|x| (1.0 - (x as f32 + 0.5 - c).abs() / reach).max(0.0)).collect();
            let sum: f32 = w.iter().sum();
            if sum <= 0.0 {
                w.iter_mut().for_each(|v| *v = 0.0);
                let near = if c < 0.5 { 0 } else { w.len() - 1 };
                w[near] = 1.0;
            } else {
                w.iter_mut().for_each(|v| *v /= sum);
            }
            let mut w: Vec<i32> = w.iter().map(|v| (v * 16384.0).round() as i32).collect();
            // (whole again after rounding, or a white wall would turn grey)
            let off = 16384 - w.iter().sum::<i32>();
            if let Some(m) = w.iter_mut().max() {
                *m += off;
            }
            let (z, end) = (w.iter().take_while(|v| **v == 0).count(), w.iter().rev().take_while(|v| **v == 0).count());
            let len = w.len();
            (a + z, w[z..len - end].to_vec())
        })
        .collect()
}

/// A part of a picture (`area`: left, top, right, bottom) made as large as `to`, with four values for each point.
pub fn resample<const N: usize>(px: &[u8], size: (u32, u32), area: [f32; 4], to: (u32, u32)) -> Vec<u8> {
    let (w, h, nw, nh) = (size.0 as usize, size.1 as usize, to.0 as usize, to.1 as usize);
    let mut out = vec![255u8; nw * nh * 4];
    if size == to && area == [0.0, 0.0, size.0 as f32, size.1 as f32] {
        if N == 4 {
            out.copy_from_slice(px);
        } else {
            for (o, p) in out.chunks_exact_mut(4).zip(px.chunks_exact(N)) {
                o[..3].copy_from_slice(&p[..3]);
            }
        }
        return out;
    }
    // (much smaller: first whole squares of points into one, which is quick, down to about twice the size)
    let down = (((area[2] - area[0]).abs() / to.0 as f32).min((area[3] - area[1]).abs() / to.1 as f32) / 2.0).floor() as usize;
    if down >= 2 {
        let (bw, bh) = (w.div_ceil(down), h.div_ceil(down));
        let small = squares::<N>(px, w, h, down);
        let k = 1.0 / down as f32;
        return resample::<N>(&small, (bw as u32, bh as u32), area.map(|v| v * k), to);
    }
    let across = weights(area[0], area[2], to.0, size.0);
    let downwards = weights(area[1], area[3], to.1, size.1);
    // only the columns that are looked at
    let (x0, x1) = across.iter().fold((w, 0), |(a, b), (s, v)| (a.min(*s), b.max(s + v.len())));
    let mut row = vec![0i32; (x1 - x0) * N];
    let mut line = vec![0u8; (x1 - x0) * N];
    for (y, (s, v)) in downwards.iter().enumerate() {
        row.fill(8192);
        for (i, &k) in v.iter().enumerate() {
            let from = ((s + i).min(h - 1) * w + x0) * N;
            for (r, &p) in row.iter_mut().zip(&px[from..from + (x1 - x0) * N]) {
                *r += p as i32 * k;
            }
        }
        for (l, &r) in line.iter_mut().zip(&row) {
            *l = (r >> 14).clamp(0, 255) as u8;
        }
        let o = &mut out[y * nw * 4..(y + 1) * nw * 4];
        for (o, (s, v)) in o.chunks_exact_mut(4).zip(&across) {
            let mut sum = [8192i32; N];
            let from = (s - x0) * N;
            for (p, &k) in line[from..from + v.len() * N].chunks_exact(N).zip(v) {
                for c in 0..N {
                    sum[c] += p[c] as i32 * k;
                }
            }
            for c in 0..N {
                o[c] = (sum[c] >> 14).clamp(0, 255) as u8;
            }
        }
    }
    out
}

/// Every square of `n` by `n` points made one.
pub fn squares<const N: usize>(px: &[u8], w: usize, h: usize, n: usize) -> Vec<u8> {
    let (bw, bh) = (w.div_ceil(n), h.div_ceil(n));
    let mut out = Vec::with_capacity(bw * bh * N);
    let mut row = vec![0u32; w * N];
    for by in 0..bh {
        let rows = by * n..((by + 1) * n).min(h);
        let high = rows.len() as u32;
        row.fill(0);
        for y in rows {
            for (r, &p) in row.iter_mut().zip(&px[y * w * N..(y + 1) * w * N]) {
                *r += p as u32;
            }
        }
        for c in row.chunks(n * N) {
            let all = (c.len() / N) as u32 * high;
            let mut sum = [0u32; N];
            for p in c.chunks_exact(N) {
                for k in 0..N {
                    sum[k] += p[k];
                }
            }
            out.extend(sum.map(|s| ((s + all / 2) / all) as u8));
        }
    }
    out
}

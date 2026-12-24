//! Processor kernels: the matrix products (any GGUF weight type), norms, activations, convolutions, attention.
//! Activations are f32, row-major: `rows x cols`, one row per frame or token. Parallel steps run on the model's
//! own pool (pool.rs).

pub mod pool;
pub mod simd;

use std::cell::RefCell;

use crate::quant::{DType, QAct};
use crate::tensor::Weight;
pub use pool::{par_for, Out};
use simd::Unpacked;

thread_local! {
    static UNPACK: RefCell<Unpacked> = RefCell::new(Unpacked::default());
    static ROWF: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
    static QBUF: RefCell<QAct> = RefCell::new(QAct::default());
    static ATBUF: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
    static PANEL: RefCell<simd::Panel> = RefCell::new(simd::Panel::default());
    static XSUM: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
    static OBUF: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
}

/// Weight rows per task: enough tasks for the threads to share, each worth handing out.
fn rows_per_task(n: usize, m: usize) -> usize {
    let t = pool::threads();
    if t <= 1 {
        return n.max(1);
    }
    let per = n.div_ceil(t * 3).max(1);
    let min = if m >= 8 { 2 } else { 16 };
    per.max(min).min(n.max(1))
}

fn tile_min() -> usize {
    static V: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var("SAMEHASR_TILE_MIN").ok().and_then(|v| v.parse().ok()).unwrap_or(16))
}

/// y[m x rows(w)] = x[m x cols(w)] * w^T (+ bias).
pub fn matmul(x: &[f32], m: usize, w: &Weight, bias: Option<&[f32]>, y: &mut [f32]) {
    let (n, k) = (w.rows, w.cols);
    assert!(x.len() >= m * k && y.len() >= m * n, "{}: in {} for {}x{}, out {} for {}x{}", w.name, x.len(), m, k, y.len(), m, n);
    if m == 0 {
        return;
    }
    let t = w.dtype;
    let yo = Out::new(&mut y[..m * n]);
    if m >= int8_min(t) && simd::igemm_ok(t) {
        gemm_int8(x, m, w, yo);
    } else if m >= tile_min() && simd::tiles() {
        gemm_tiles(x, m, w, yo);
    } else if simd::direct(t) && (t != DType::F16 || m <= 8) {
        if t == DType::F16 {
            rows_f16(x, m, w, yo);
        } else {
            QBUF.with(|qb| {
                let mut qa = qb.borrow_mut();
                QAct::quantize(x, m, k, &mut qa);
                rows_direct(&qa, m, w, yo);
            });
        }
    } else if t.is_quantized() {
        QBUF.with(|qb| {
            let mut qa = qb.borrow_mut();
            QAct::quantize(x, m, k, &mut qa);
            rows_unpacked(&qa, m, w, yo);
        });
    } else {
        rows_float(x, m, w, yo);
    }
    if let Some(b) = bias {
        for r in 0..m {
            for (v, bv) in y[r * n..(r + 1) * n].iter_mut().zip(b) {
                *v += bv;
            }
        }
    }
}

/// tasks over weight rows; each writes y[.., its rows]
fn by_rows(n: usize, m: usize, f: impl Fn(usize, usize) + Sync) {
    let per = rows_per_task(n, m);
    let tasks = n.div_ceil(per);
    par_for(tasks, |ti| {
        let r0 = ti * per;
        let r1 = (r0 + per).min(n);
        f(r0, r1);
    });
}

fn rows_direct(qa: &QAct, m: usize, w: &Weight, y: Out<f32>) {
    let (n, k, t) = (w.rows, w.cols, w.dtype);
    by_rows(n, m, |r0, r1| {
        let mut o = [0f32; 4];
        for r in r0..r1 {
            let rb = w.row(r);
            let mut mi = 0;
            while mi < m {
                let g = (m - mi).min(4);
                let mut xs: [&[i8]; 4] = [&[]; 4];
                let mut xd: [&[f32]; 4] = [&[]; 4];
                let mut sd: [&[f32]; 4] = [&[]; 4];
                for j in 0..g {
                    let (q, d, s) = qa.row(mi + j);
                    xs[j] = q;
                    xd[j] = d;
                    sd[j] = s;
                }
                simd::dot_direct(t, rb, k, &xs[..g], &xd[..g], &sd[..g], &mut o[..g]);
                for j in 0..g {
                    unsafe { y.part((mi + j) * n + r, 1)[0] = o[j] };
                }
                mi += g;
            }
        }
    });
}

fn rows_f16(x: &[f32], m: usize, w: &Weight, y: Out<f32>) {
    let (n, k) = (w.rows, w.cols);
    by_rows(n, m, |r0, r1| {
        let mut o = [0f32; 4];
        for r in r0..r1 {
            let rb = w.row(r);
            let mut mi = 0;
            while mi < m {
                let g = (m - mi).min(4);
                let mut xs: [&[f32]; 4] = [&[]; 4];
                for j in 0..g {
                    xs[j] = &x[(mi + j) * k..(mi + j + 1) * k];
                }
                simd::dot_f16_rows(rb, k, &xs[..g], &mut o[..g]);
                for j in 0..g {
                    unsafe { y.part((mi + j) * n + r, 1)[0] = o[j] };
                }
                mi += g;
            }
        }
    });
}

fn rows_unpacked(qa: &QAct, m: usize, w: &Weight, y: Out<f32>) {
    let (n, k, t) = (w.rows, w.cols, w.dtype);
    by_rows(n, m, |r0, r1| {
        UNPACK.with(|u| {
            let mut u = u.borrow_mut();
            let mut o = [0f32; 4];
            for r in r0..r1 {
                simd::unpack(t, w.row(r), k, &mut u);
                let mut mi = 0;
                while mi < m {
                    let g = (m - mi).min(4);
                    let mut xs: [&[i8]; 4] = [&[]; 4];
                    let mut xd: [&[f32]; 4] = [&[]; 4];
                    for j in 0..g {
                        let (q, d, _) = qa.row(mi + j);
                        xs[j] = q;
                        xd[j] = d;
                    }
                    simd::dot_unpacked(&u, &xs[..g], &xd[..g], &mut o[..g]);
                    for j in 0..g {
                        let mut v = o[j];
                        if u.has_mn {
                            v -= simd::dot_f32(&u.mn, qa.row(mi + j).2);
                        }
                        unsafe { y.part((mi + j) * n + r, 1)[0] = v };
                    }
                    mi += g;
                }
            }
        })
    });
}

fn rows_float(x: &[f32], m: usize, w: &Weight, y: Out<f32>) {
    let (n, k) = (w.rows, w.cols);
    by_rows(n, m, |r0, r1| {
        ROWF.with(|buf| {
            let mut buf = buf.borrow_mut();
            buf.resize(k, 0.0);
            for r in r0..r1 {
                let rb = w.row(r);
                let row: &[f32] = if w.dtype == DType::F32 && (rb.as_ptr() as usize) % 4 == 0 {
                    unsafe { std::slice::from_raw_parts(rb.as_ptr() as *const f32, k) }
                } else {
                    simd::dequant_row(w.dtype, rb, &mut buf[..k]);
                    &buf[..k]
                };
                for mi in 0..m {
                    let v = simd::dot_f32(row, &x[mi * k..mi * k + k]);
                    unsafe { y.part(mi * n + r, 1)[0] = v };
                }
            }
        })
    });
}

/// Float tiles: activations packed in 16-row panels (k-major), weights decoded 6 rows at a time, a 6 x 16 register
/// tile. More exact than the 8-bit path (the activations stay f32) and faster once there are 16 rows or more.
fn gemm_tiles(x: &[f32], m: usize, w: &Weight, y: Out<f32>) {
    let (n, k) = (w.rows, w.cols);
    let panels = m.div_ceil(16);
    if m > 2 * n && n * k <= 1 << 18 {
        return gemm_tiles_tall(x, m, w, y);
    }
    ATBUF.with(|ab| {
        let mut at = ab.borrow_mut();
        at.resize(panels * k * 16, 0.0);
        let ao = Out::new(&mut at[..]);
        par_for(panels, |p| {
            let pan = unsafe { ao.part(p * k * 16, k * 16) };
            for i in 0..16 {
                let r = p * 16 + i;
                if r >= m {
                    for kk in 0..k {
                        pan[kk * 16 + i] = 0.0;
                    }
                    continue;
                }
                let row = &x[r * k..(r + 1) * k];
                for kk in 0..k {
                    pan[kk * 16 + i] = row[kk];
                }
            }
        });
        let at = &at[..];
        let tiles = n.div_ceil(6);
        let per = tiles.div_ceil(pool::threads() * 3).max(1);
        let tasks = tiles.div_ceil(per);
        par_for(tasks, |ti| {
            ROWF.with(|wb| {
                let mut wb = wb.borrow_mut();
                wb.resize(6 * k, 0.0);
                let mut c = [0f32; 96];
                for tile in ti * per..((ti + 1) * per).min(tiles) {
                    let r0 = tile * 6;
                    let nr = (n - r0).min(6);
                    for j in 0..6 {
                        if j < nr {
                            simd::dequant_row(w.dtype, w.row(r0 + j), &mut wb[j * k..(j + 1) * k]);
                        } else {
                            wb[j * k..(j + 1) * k].fill(0.0);
                        }
                    }
                    for p in 0..panels {
                        simd::micro_6x16(&at[p * k * 16..(p + 1) * k * 16], &wb, k, k, &mut c);
                        for i in 0..16 {
                            let r = p * 16 + i;
                            if r >= m {
                                break;
                            }
                            let o = unsafe { y.part(r * n + r0, nr) };
                            for j in 0..nr {
                                o[j] = c[j * 16 + i];
                            }
                        }
                    }
                }
            })
        });
    });
}

/// Float tiles for many activation rows and a small weight (at most 1 MB as f32, e.g. the front end's 256 x 256
/// pointwise convolutions over thousands of rows): the weight decoded once, each task taking whole 16-row panels,
/// so the activations are read once instead of once per 6 weight rows.
fn gemm_tiles_tall(x: &[f32], m: usize, w: &Weight, y: Out<f32>) {
    let (n, k) = (w.rows, w.cols);
    let tiles = n.div_ceil(6);
    let mut wall = vec![0f32; tiles * 6 * k];
    for r in 0..n {
        simd::dequant_row(w.dtype, w.row(r), &mut wall[r * k..(r + 1) * k]);
    }
    let wall = &wall[..];
    let panels = m.div_ceil(16);
    let per = panels.div_ceil(pool::threads() * 3).max(1);
    par_for(panels.div_ceil(per), |ti| {
        ATBUF.with(|ab| {
            let mut pan = ab.borrow_mut();
            pan.resize(k * 16, 0.0);
            let mut c = [0f32; 96];
            for p in ti * per..((ti + 1) * per).min(panels) {
                for i in 0..16 {
                    let r = p * 16 + i;
                    if r >= m {
                        for kk in 0..k {
                            pan[kk * 16 + i] = 0.0;
                        }
                        continue;
                    }
                    let row = &x[r * k..(r + 1) * k];
                    for kk in 0..k {
                        pan[kk * 16 + i] = row[kk];
                    }
                }
                let rows = (m - p * 16).min(16);
                for tile in 0..tiles {
                    let r0 = tile * 6;
                    let nr = (n - r0).min(6);
                    simd::micro_6x16(&pan, &wall[r0 * k..(r0 + 6) * k], k, k, &mut c);
                    for i in 0..rows {
                        let o = unsafe { y.part((p * 16 + i) * n + r0, nr) };
                        for j in 0..nr {
                            o[j] = c[j * 16 + i];
                        }
                    }
                }
            }
        })
    });
}

/// Rows from which the 8-bit tiles beat the direct kernels (measured: from 1 row for Q8_0; for Q4_K from 4, as one
/// row, a decoder's step, is faster straight from the GGUF bytes than through a panel).
fn int8_min(t: DType) -> usize {
    static V: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    let v = *V.get_or_init(|| std::env::var("SAMEHASR_INT8_MIN").ok().and_then(|v| v.parse().ok()));
    v.unwrap_or(if t == DType::Q4_K { 4 } else { 1 })
}

/// Values a tile's sweep covers at a time: the panel's part (8 rows) stays in the first-level cache while every
/// activation row passes.
const INT8_KB: usize = 1024;

/// 8-bit tiles (Q4_K and Q8_0): the activations quantized once (a scale per 32 values, as the direct kernels do),
/// weights unpacked 8 rows at a time into a panel the integer instructions read whole, R activation rows x 8 weight
/// rows per call. Twice the float tiles' work per instruction or more, and no float copy of the weights.
fn gemm_int8(x: &[f32], m: usize, w: &Weight, y: Out<f32>) {
    let (n, k, t) = (w.rows, w.cols, w.dtype);
    let nb = k / 32;
    QBUF.with(|qb| {
        let mut qa = qb.borrow_mut();
        QAct::quantize(x, m, k, &mut qa);
        XSUM.with(|xb| {
            let mut xsum = xb.borrow_mut();
            if t == DType::Q4_K {
                xsum.resize(m * nb, 0.0);
                for (i, v) in xsum[..m * nb].iter_mut().enumerate() {
                    *v = qa.sd16[2 * i] + qa.sd16[2 * i + 1];
                }
            }
            let (qa, xsum) = (&*qa, &xsum[..]);
            let tiles = n.div_ceil(8);
            let per = tiles.div_ceil(pool::threads() * 3).max(1);
            let tasks = tiles.div_ceil(per);
            // the sweep's share of the row: whole if short, else blocks of INT8_KB (the last one takes the rest)
            let kb = if k <= INT8_KB * 3 / 2 { k } else { INT8_KB };
            par_for(tasks, |ti| {
                PANEL.with(|pc| {
                    OBUF.with(|ob| {
                        let mut p = pc.borrow_mut();
                        let mut o = ob.borrow_mut();
                        o.resize(m.div_ceil(4) * 32, 0.0);
                        for tile in ti * per..((ti + 1) * per).min(tiles) {
                            let r0 = tile * 8;
                            let nr = (n - r0).min(8);
                            let mut rows: [&[u8]; 8] = [&[]; 8];
                            for (j, row) in rows.iter_mut().enumerate().take(nr) {
                                *row = w.row(r0 + j);
                            }
                            simd::pack8(t, &rows[..nr], k, &mut p);
                            o.fill(0.0);
                            let mut k0 = 0;
                            while k0 < k {
                                let kl = if k - k0 < kb + kb / 2 { k - k0 } else { kb };
                                let mut mi = 0;
                                while mi < m {
                                    let g = (m - mi).min(4);
                                    let mut xq: [&[i8]; 4] = [&[]; 4];
                                    let mut xd: [&[f32]; 4] = [&[]; 4];
                                    let mut xs: [&[f32]; 4] = [&[]; 4];
                                    for j in 0..g {
                                        let (q, d, _) = qa.row(mi + j);
                                        xq[j] = q;
                                        xd[j] = d;
                                        if t == DType::Q4_K {
                                            xs[j] = &xsum[(mi + j) * nb..(mi + j + 1) * nb];
                                        }
                                    }
                                    simd::igemm(t, &p, &xq[..g], &xd[..g], &xs[..g], k0, kl, &mut o[mi * 8..mi * 8 + 32]);
                                    mi += g;
                                }
                                k0 += kl;
                            }
                            for r in 0..m {
                                let dst = unsafe { y.part(r * n + r0, nr) };
                                dst.copy_from_slice(&o[r * 8..r * 8 + nr]);
                            }
                        }
                    })
                })
            });
        })
    });
}

/// Only some rows of w (e.g. the vocabulary pieces a language uses): y[m x rows.len()].
pub fn matmul_rows(x: &[f32], m: usize, w: &Weight, rows: &[u32], bias: Option<&[f32]>, y: &mut [f32]) {
    let k = w.cols;
    let n = rows.len();
    let yo = Out::new(&mut y[..m * n]);
    let quant = w.dtype.is_quantized();
    let mut qa = QAct::default();
    if quant {
        QAct::quantize(x, m, k, &mut qa);
    }
    let qa = &qa;
    by_rows(n, m, |a, b| {
        let mut u = Unpacked::default();
        let mut buf = vec![0f32; k];
        for ri in a..b {
            let r = rows[ri] as usize;
            let rb = w.row(r);
            for mi in 0..m {
                let v = if quant {
                    simd::unpack(w.dtype, rb, k, &mut u);
                    let (q, d, sd) = qa.row(mi);
                    let mut o = [0f32];
                    simd::dot_unpacked(&u, &[q], &[d], &mut o);
                    o[0] - if u.has_mn { simd::dot_f32(&u.mn, sd) } else { 0.0 }
                } else if w.dtype == DType::F16 && simd::direct(DType::F16) {
                    let mut o = [0f32];
                    simd::dot_f16_rows(rb, k, &[&x[mi * k..mi * k + k]], &mut o);
                    o[0]
                } else {
                    simd::dequant_row(w.dtype, rb, &mut buf);
                    simd::dot_f32(&buf, &x[mi * k..mi * k + k])
                };
                unsafe { yo.part(mi * n + ri, 1)[0] = v + bias.map(|bb| bb[r]).unwrap_or(0.0) };
            }
        }
    });
}

/// One row of a weight (e.g. an embedding) as f32.
pub fn embed_row(w: &Weight, r: usize, out: &mut [f32]) {
    w.row_f32(r, out);
}

// ---------------------------------------------------------------------------------------------------------------
// Element-wise and per-row operations (parallel when big)

const PAR: usize = 1 << 15;

fn rows_par(x: &mut [f32], cols: usize, f: impl Fn(&mut [f32]) + Sync) {
    let rows = x.len() / cols;
    if x.len() >= PAR && pool::threads() > 1 {
        let per = rows.div_ceil(pool::threads() * 2).max(1);
        let o = Out::new(x);
        par_for(rows.div_ceil(per), |t| {
            let r0 = t * per;
            let r1 = (r0 + per).min(rows);
            let part = unsafe { o.part(r0 * cols, (r1 - r0) * cols) };
            for r in part.chunks_mut(cols) {
                f(r);
            }
        });
    } else {
        for r in x.chunks_mut(cols) {
            f(r);
        }
    }
}

pub fn layer_norm(x: &mut [f32], cols: usize, w: &[f32], b: Option<&[f32]>, eps: f32) {
    rows_par(x, cols, |r| {
        let mean = r.iter().sum::<f32>() / cols as f32;
        let var = r.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / cols as f32;
        let inv = 1.0 / (var + eps).sqrt();
        match b {
            Some(b) => {
                for i in 0..cols {
                    r[i] = (r[i] - mean) * inv * w[i] + b[i];
                }
            }
            None => {
                for i in 0..cols {
                    r[i] = (r[i] - mean) * inv * w[i];
                }
            }
        }
    });
}

/// out = layer_norm(x), leaving x as it is.
pub fn layer_norm_to(x: &[f32], out: &mut [f32], cols: usize, w: &[f32], b: Option<&[f32]>, eps: f32) {
    out[..x.len()].copy_from_slice(x);
    layer_norm(&mut out[..x.len()], cols, w, b, eps);
}

pub fn rms_norm(x: &mut [f32], cols: usize, w: Option<&[f32]>, eps: f32) {
    rows_par(x, cols, |r| {
        // (in f64: the v2 blend's residual stream is stored 64 times larger than usual, with an eps of 2^-32)
        let ms = r.iter().map(|&v| (v as f64) * (v as f64)).sum::<f64>() / cols as f64;
        let inv = (1.0 / (ms + eps as f64).sqrt()) as f32;
        match w {
            Some(w) => {
                for i in 0..cols {
                    r[i] = r[i] * inv * w[i];
                }
            }
            None => {
                for v in r.iter_mut() {
                    *v *= inv;
                }
            }
        }
    });
}

pub fn rms_norm_to(x: &[f32], out: &mut [f32], cols: usize, w: Option<&[f32]>, eps: f32) {
    out[..x.len()].copy_from_slice(x);
    rms_norm(&mut out[..x.len()], cols, w, eps);
}

/// y += a * x
pub fn add_scaled(y: &mut [f32], x: &[f32], a: f32) {
    simd::axpy(a, x, y);
}

pub fn add(y: &mut [f32], x: &[f32]) {
    simd::axpy(1.0, x, y);
}

#[inline]
pub fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

/// silu on one slice, on this thread (for use inside a parallel step).
pub fn silu_here(x: &mut [f32]) {
    simd::silu(x);
}

/// relu on one slice, on this thread.
pub fn relu_here(x: &mut [f32]) {
    relu(x);
}

pub fn silu(x: &mut [f32]) {
    let c = 4096.min(x.len().max(1));
    if x.len() % c == 0 {
        rows_par(x, c, |r| simd::silu(r));
    } else {
        simd::silu(x);
    }
}

pub fn relu(x: &mut [f32]) {
    for v in x.iter_mut() {
        if *v < 0.0 {
            *v = 0.0;
        }
    }
}

pub fn gelu(x: &mut [f32]) {
    for v in x.iter_mut() {
        let t = *v;
        *v = 0.5 * t * (1.0 + erf(t / std::f32::consts::SQRT_2));
    }
}

fn erf(x: f32) -> f32 {
    // Numerical Recipes' erfc (fractional error < 1.2e-7)
    let x = x as f64;
    let t = 1.0 / (1.0 + 0.5 * x.abs());
    let y = 1.0
        - t * (-x * x - 1.26551223
            + t * (1.00002368
                + t * (0.37409196
                    + t * (0.09678418 + t * (-0.18628806 + t * (0.27886807 + t * (-1.13520398 + t * (1.48851587 + t * (-0.82215223 + t * 0.17087277)))))))))
            .exp();
    (if x >= 0.0 { y } else { -y }) as f32
}

/// GLU over the columns: [rows x 2c] -> [rows x c]: first half * sigmoid(second half).
pub fn glu(x: &[f32], rows: usize, c: usize, out: &mut [f32]) {
    let o = Out::new(&mut out[..rows * c]);
    let f = |r: usize| simd::glu(&x[r * 2 * c..r * 2 * c + c], &x[r * 2 * c + c..r * 2 * c + 2 * c], unsafe { o.part(r * c, c) });
    if rows * c >= PAR {
        par_for(rows, f);
    } else {
        (0..rows).for_each(f);
    }
}

/// silu(gate) * up, in place in gate.
pub fn swiglu(gate: &mut [f32], up: &[f32]) {
    let n = gate.len();
    if n >= PAR && pool::threads() > 1 {
        let per = n.div_ceil(pool::threads() * 2).div_ceil(8) * 8;
        let g = Out::new(gate);
        par_for(n.div_ceil(per), |t| {
            let a = t * per;
            let b = (a + per).min(n);
            simd::swiglu(unsafe { g.part(a, b - a) }, &up[a..b]);
        });
    } else {
        simd::swiglu(gate, up);
    }
}

pub fn softmax(x: &mut [f32]) {
    let mx = x.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    if mx == f32::NEG_INFINITY {
        x.fill(0.0);
        return;
    }
    for v in x.iter_mut() {
        *v -= mx;
    }
    simd::exp_inplace(x);
    let s: f32 = x.iter().sum();
    let inv = 1.0 / s;
    for v in x.iter_mut() {
        *v *= inv;
    }
}

pub fn argmax(x: &[f32]) -> (usize, f32) {
    let mut bi = 0;
    let mut bv = f32::NEG_INFINITY;
    for (i, &v) in x.iter().enumerate() {
        if v > bv {
            bv = v;
            bi = i;
        }
    }
    (bi, bv)
}

pub fn log_softmax_at(x: &[f32], i: usize) -> f32 {
    let mx = x.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let s: f32 = x.iter().map(|v| (v - mx).exp()).sum();
    x[i] - mx - s.ln()
}

// ---------------------------------------------------------------------------------------------------------------
// Convolutions

/// Depthwise convolution over time on [t x c]; `left` holds the frames before (k-1 of them for a causal layer; for
/// a centred layer pass zeros(k/2) and set right = k/2). `w` is [c x k], `b` [c].
pub fn depthwise_conv1d(x: &[f32], t: usize, c: usize, w: &[f32], k: usize, b: Option<&[f32]>, left: &[f32], right: usize,
                        out: &mut [f32]) {
    let lp = left.len() / c;
    // weights transposed to [k x c] so the inner loop runs over channels
    let mut wt = vec![0f32; k * c];
    for ch in 0..c {
        for j in 0..k {
            wt[j * c + ch] = w[ch * k + j];
        }
    }
    let start = lp as isize - (k as isize - 1 - right as isize);
    let o = Out::new(&mut out[..t * c]);
    let f = |i: usize| {
        let oi = unsafe { o.part(i * c, c) };
        match b {
            Some(b) => oi.copy_from_slice(&b[..c]),
            None => oi.fill(0.0),
        }
        for j in 0..k {
            let p = i as isize + start + j as isize;
            if p < 0 {
                continue;
            }
            let p = p as usize;
            let src = if p < lp {
                &left[p * c..p * c + c]
            } else if p < lp + t {
                &x[(p - lp) * c..(p - lp) * c + c]
            } else {
                continue;
            };
            simd::fma_mul(&wt[j * c..(j + 1) * c], src, oi);
        }
    };
    if t * c * k >= PAR * 4 {
        par_for(t, f);
    } else {
        (0..t).for_each(f);
    }
}

/// A k x k convolution with stride over [t x f x cin] (channels last) -> [to x fo x cout].
/// `w` is [cout x cin/groups x k x k] (PyTorch layout), `groups` is 1 or cin (depthwise).
/// pt0/pt1: padding before/after on time; pf0/pf1 on frequency (zeros). `act`, if given, runs on each output time
/// row as soon as it is made (while it is in cache, instead of another pass over the whole output).
#[allow(clippy::too_many_arguments)]
pub fn conv2d(x: &[f32], t: usize, f: usize, cin: usize, w: &[f32], b: &[f32], cout: usize, k: usize, stride: usize, groups: usize,
              pt0: usize, pt1: usize, pf0: usize, pf1: usize, act: Option<fn(&mut [f32])>) -> (Vec<f32>, usize, usize) {
    let to = (t + pt0 + pt1 - k) / stride + 1;
    let fo = (f + pf0 + pf1 - k) / stride + 1;
    let mut out = vec![0f32; to * fo * cout];
    let depthwise = groups == cin && groups > 1;
    // weights as [k*k x cout] (channel innermost) for the depthwise and single-input cases
    let mut wt = vec![0f32; k * k * cout];
    if depthwise || cin == 1 {
        for c in 0..cout {
            for j in 0..k * k {
                wt[j * cout + c] = w[c * k * k + j];
            }
        }
    }
    let o = Out::new(&mut out);
    par_for(to, |ot| {
        let orow = unsafe { o.part(ot * fo * cout, fo * cout) };
        for of in 0..fo {
            let oo = &mut orow[of * cout..of * cout + cout];
            oo.copy_from_slice(&b[..cout]);
            for kt in 0..k {
                let it = (ot * stride + kt) as isize - pt0 as isize;
                if it < 0 || it >= t as isize {
                    continue;
                }
                for kf in 0..k {
                    let iff = (of * stride + kf) as isize - pf0 as isize;
                    if iff < 0 || iff >= f as isize {
                        continue;
                    }
                    let src = &x[(it as usize * f + iff as usize) * cin..][..cin];
                    let wj = &wt[(kt * k + kf) * cout..(kt * k + kf + 1) * cout];
                    if depthwise {
                        simd::fma_mul(wj, src, oo);
                    } else if cin == 1 {
                        simd::axpy(src[0], wj, oo);
                    } else {
                        for c in 0..cout {
                            let mut acc = 0f32;
                            for ci in 0..cin {
                                acc += w[((c * cin + ci) * k + kt) * k + kf] * src[ci];
                            }
                            oo[c] += acc;
                        }
                    }
                }
            }
        }
        if let Some(a) = act {
            a(orow);
        }
    });
    (out, to, fo)
}

// ---------------------------------------------------------------------------------------------------------------
// Attention

/// Rotary position embedding, rotate-half style, on [rows x heads*d] in place; row r has position pos0 + r.
pub fn rope(x: &mut [f32], rows: usize, heads: usize, d: usize, pos0: usize, theta: f32) {
    let half = d / 2;
    let inv: Vec<f32> = (0..half).map(|i| 1.0 / theta.powf(2.0 * i as f32 / d as f32)).collect();
    let mut cs = vec![(0f32, 0f32); half];
    for r in 0..rows {
        let p = (pos0 + r) as f32;
        for i in 0..half {
            let a = p * inv[i];
            cs[i] = (a.cos(), a.sin());
        }
        for h in 0..heads {
            let v = &mut x[(r * heads + h) * d..(r * heads + h) * d + d];
            for i in 0..half {
                let (c, s) = cs[i];
                let (x1, x2) = (v[i], v[i + half]);
                v[i] = x1 * c - x2 * s;
                v[i + half] = x2 * c + x1 * s;
            }
        }
    }
}

/// Multi-head attention: q [tq x hq*d], k/v [tk x hk*d] (hq a multiple of hk), out [tq x hq*d].
/// causal_offset: Some(o) lets query i see keys 0..=o+i; None sees all.
#[allow(clippy::too_many_arguments)]
pub fn attention(q: &[f32], tq: usize, k: &[f32], v: &[f32], tk: usize, hq: usize, hk: usize, d: usize, scale: f32,
                 causal_offset: Option<usize>, out: &mut [f32]) {
    let grp = hq / hk;
    let o = Out::new(&mut out[..tq * hq * d]);
    let per = (tq * hq).div_ceil(pool::threads() * 2).max(1);
    par_for((tq * hq).div_ceil(per), |ti| {
        let mut s = vec![0f32; tk];
        for idx in ti * per..((ti + 1) * per).min(tq * hq) {
            let (i, h) = (idx / hq, idx % hq);
            let kh = h / grp;
            let qv = &q[(i * hq + h) * d..(i * hq + h) * d + d];
            let n = match causal_offset {
                Some(off) => (off + i + 1).min(tk),
                None => tk,
            };
            for j in 0..n {
                s[j] = simd::dot_f32(qv, &k[(j * hk + kh) * d..(j * hk + kh) * d + d]) * scale;
            }
            softmax(&mut s[..n]);
            let oo = unsafe { o.part(idx * d, d) };
            oo.fill(0.0);
            for j in 0..n {
                simd::axpy(s[j], &v[(j * hk + kh) * d..(j * hk + kh) * d + d], oo);
            }
        }
    });
}

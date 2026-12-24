//! The number formats of GGUF weights (ggml's block formats), turned back into f32, and the 8-bit form the
//! activations take for integer dot products.

use half::{bf16, f16};

#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DType {
    F32,
    F16,
    BF16,
    Q4_0,
    Q4_1,
    Q5_0,
    Q5_1,
    Q8_0,
    Q2_K,
    Q3_K,
    Q4_K,
    Q5_K,
    Q6_K,
}

impl DType {
    pub fn from_ggml(t: u32) -> Option<DType> {
        Some(match t {
            0 => DType::F32,
            1 => DType::F16,
            2 => DType::Q4_0,
            3 => DType::Q4_1,
            6 => DType::Q5_0,
            7 => DType::Q5_1,
            8 => DType::Q8_0,
            10 => DType::Q2_K,
            11 => DType::Q3_K,
            12 => DType::Q4_K,
            13 => DType::Q5_K,
            14 => DType::Q6_K,
            30 => DType::BF16,
            _ => return None,
        })
    }
    pub fn ggml_id(self) -> u32 {
        match self {
            DType::F32 => 0,
            DType::F16 => 1,
            DType::Q4_0 => 2,
            DType::Q4_1 => 3,
            DType::Q5_0 => 6,
            DType::Q5_1 => 7,
            DType::Q8_0 => 8,
            DType::Q2_K => 10,
            DType::Q3_K => 11,
            DType::Q4_K => 12,
            DType::Q5_K => 13,
            DType::Q6_K => 14,
            DType::BF16 => 30,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            DType::F32 => "f32",
            DType::F16 => "f16",
            DType::BF16 => "bf16",
            DType::Q4_0 => "q4_0",
            DType::Q4_1 => "q4_1",
            DType::Q5_0 => "q5_0",
            DType::Q5_1 => "q5_1",
            DType::Q8_0 => "q8_0",
            DType::Q2_K => "q2_k",
            DType::Q3_K => "q3_k",
            DType::Q4_K => "q4_k",
            DType::Q5_K => "q5_k",
            DType::Q6_K => "q6_k",
        }
    }
    pub fn parse(s: &str) -> Option<DType> {
        Some(match s.to_ascii_lowercase().as_str() {
            "f32" => DType::F32,
            "f16" => DType::F16,
            "bf16" => DType::BF16,
            "q4_0" => DType::Q4_0,
            "q4_1" => DType::Q4_1,
            "q5_0" => DType::Q5_0,
            "q5_1" => DType::Q5_1,
            "q8_0" => DType::Q8_0,
            "q2_k" => DType::Q2_K,
            "q3_k" => DType::Q3_K,
            "q4_k" => DType::Q4_K,
            "q5_k" => DType::Q5_K,
            "q6_k" => DType::Q6_K,
            _ => return None,
        })
    }
    /// (elements per block, bytes per block)
    pub fn block(self) -> (usize, usize) {
        match self {
            DType::F32 => (1, 4),
            DType::F16 | DType::BF16 => (1, 2),
            DType::Q4_0 => (32, 18),
            DType::Q4_1 => (32, 20),
            DType::Q5_0 => (32, 22),
            DType::Q5_1 => (32, 24),
            DType::Q8_0 => (32, 34),
            DType::Q2_K => (256, 84),
            DType::Q3_K => (256, 110),
            DType::Q4_K => (256, 144),
            DType::Q5_K => (256, 176),
            DType::Q6_K => (256, 210),
        }
    }
    pub fn row_bytes(self, n: usize) -> usize {
        let (be, bb) = self.block();
        n.div_ceil(be) * bb
    }
    pub fn is_quantized(self) -> bool {
        !matches!(self, DType::F32 | DType::F16 | DType::BF16)
    }
}

#[inline]
pub fn h2f(b: &[u8], i: usize) -> f32 {
    f16::from_bits(u16::from_le_bytes([b[i], b[i + 1]])).to_f32()
}
#[inline]
pub fn f2h(x: f32) -> [u8; 2] {
    f16::from_f32(x).to_bits().to_le_bytes()
}

#[inline]
pub fn scale_min_k4(j: usize, q: &[u8]) -> (u8, u8) {
    if j < 4 {
        (q[j] & 63, q[j + 4] & 63)
    } else {
        ((q[j + 4] & 0xF) | ((q[j - 4] >> 6) << 4), (q[j + 4] >> 4) | ((q[j] >> 6) << 4))
    }
}

/// Decode `out.len()` values of type `t` from `b`.
pub fn dequantize(t: DType, b: &[u8], out: &mut [f32]) {
    let n = out.len();
    match t {
        DType::F32 => {
            for (i, o) in out.iter_mut().enumerate() {
                *o = f32::from_le_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]);
            }
        }
        DType::F16 => {
            for (i, o) in out.iter_mut().enumerate() {
                *o = h2f(b, 2 * i);
            }
        }
        DType::BF16 => {
            for (i, o) in out.iter_mut().enumerate() {
                *o = bf16::from_bits(u16::from_le_bytes([b[2 * i], b[2 * i + 1]])).to_f32();
            }
        }
        DType::Q8_0 => {
            for (bi, y) in out.chunks_mut(32).enumerate() {
                let x = &b[bi * 34..];
                let d = h2f(x, 0);
                for (l, o) in y.iter_mut().enumerate() {
                    *o = d * (x[2 + l] as i8) as f32;
                }
            }
        }
        DType::Q4_0 => {
            for (bi, y) in out.chunks_mut(32).enumerate() {
                let x = &b[bi * 18..];
                let d = h2f(x, 0);
                for j in 0..16 {
                    y[j] = d * ((x[2 + j] & 0xF) as i32 - 8) as f32;
                    y[j + 16] = d * ((x[2 + j] >> 4) as i32 - 8) as f32;
                }
            }
        }
        DType::Q4_1 => {
            for (bi, y) in out.chunks_mut(32).enumerate() {
                let x = &b[bi * 20..];
                let (d, m) = (h2f(x, 0), h2f(x, 2));
                for j in 0..16 {
                    y[j] = d * (x[4 + j] & 0xF) as f32 + m;
                    y[j + 16] = d * (x[4 + j] >> 4) as f32 + m;
                }
            }
        }
        DType::Q5_0 => {
            for (bi, y) in out.chunks_mut(32).enumerate() {
                let x = &b[bi * 22..];
                let d = h2f(x, 0);
                let qh = u32::from_le_bytes([x[2], x[3], x[4], x[5]]);
                for j in 0..16 {
                    let h0 = ((qh >> j) << 4) & 0x10;
                    let h1 = (qh >> (j + 12)) & 0x10;
                    y[j] = d * (((x[6 + j] as u32 & 0xF) | h0) as i32 - 16) as f32;
                    y[j + 16] = d * (((x[6 + j] as u32 >> 4) | h1) as i32 - 16) as f32;
                }
            }
        }
        DType::Q5_1 => {
            for (bi, y) in out.chunks_mut(32).enumerate() {
                let x = &b[bi * 24..];
                let (d, m) = (h2f(x, 0), h2f(x, 2));
                let qh = u32::from_le_bytes([x[4], x[5], x[6], x[7]]);
                for j in 0..16 {
                    let h0 = ((qh >> j) << 4) & 0x10;
                    let h1 = (qh >> (j + 12)) & 0x10;
                    y[j] = d * ((x[8 + j] as u32 & 0xF) | h0) as f32 + m;
                    y[j + 16] = d * ((x[8 + j] as u32 >> 4) | h1) as f32 + m;
                }
            }
        }
        DType::Q4_K => {
            for (bi, y) in out.chunks_mut(256).enumerate() {
                let x = &b[bi * 144..];
                let (d, dmin) = (h2f(x, 0), h2f(x, 2));
                let sc = &x[4..16];
                let q = &x[16..144];
                for j in 0..4 {
                    let (s1, m1) = scale_min_k4(2 * j, sc);
                    let (s2, m2) = scale_min_k4(2 * j + 1, sc);
                    let (d1, mm1, d2, mm2) = (d * s1 as f32, dmin * m1 as f32, d * s2 as f32, dmin * m2 as f32);
                    for l in 0..32 {
                        y[64 * j + l] = d1 * (q[32 * j + l] & 0xF) as f32 - mm1;
                        y[64 * j + 32 + l] = d2 * (q[32 * j + l] >> 4) as f32 - mm2;
                    }
                }
            }
        }
        DType::Q5_K => {
            for (bi, y) in out.chunks_mut(256).enumerate() {
                let x = &b[bi * 176..];
                let (d, dmin) = (h2f(x, 0), h2f(x, 2));
                let sc = &x[4..16];
                let qh = &x[16..48];
                let ql = &x[48..176];
                let (mut u1, mut u2) = (1u8, 2u8);
                for j in 0..4 {
                    let (s1, m1) = scale_min_k4(2 * j, sc);
                    let (s2, m2) = scale_min_k4(2 * j + 1, sc);
                    let (d1, mm1, d2, mm2) = (d * s1 as f32, dmin * m1 as f32, d * s2 as f32, dmin * m2 as f32);
                    for l in 0..32 {
                        let a = (ql[32 * j + l] & 0xF) + if qh[l] & u1 != 0 { 16 } else { 0 };
                        let c = (ql[32 * j + l] >> 4) + if qh[l] & u2 != 0 { 16 } else { 0 };
                        y[64 * j + l] = d1 * a as f32 - mm1;
                        y[64 * j + 32 + l] = d2 * c as f32 - mm2;
                    }
                    u1 <<= 2;
                    u2 <<= 2;
                }
            }
        }
        DType::Q6_K => {
            for (bi, y) in out.chunks_mut(256).enumerate() {
                let x = &b[bi * 210..];
                let d = h2f(x, 208);
                for half in 0..2 {
                    let ql = &x[64 * half..];
                    let qh = &x[128 + 32 * half..];
                    let sc = &x[192 + 8 * half..];
                    let yy = &mut y[128 * half..];
                    for l in 0..32 {
                        let is = l / 16;
                        let q1 = ((ql[l] & 0xF) | ((qh[l] & 3) << 4)) as i32 - 32;
                        let q2 = ((ql[l + 32] & 0xF) | (((qh[l] >> 2) & 3) << 4)) as i32 - 32;
                        let q3 = ((ql[l] >> 4) | (((qh[l] >> 4) & 3) << 4)) as i32 - 32;
                        let q4 = ((ql[l + 32] >> 4) | (((qh[l] >> 6) & 3) << 4)) as i32 - 32;
                        yy[l] = d * (sc[is] as i8) as f32 * q1 as f32;
                        yy[l + 32] = d * (sc[is + 2] as i8) as f32 * q2 as f32;
                        yy[l + 64] = d * (sc[is + 4] as i8) as f32 * q3 as f32;
                        yy[l + 96] = d * (sc[is + 6] as i8) as f32 * q4 as f32;
                    }
                }
            }
        }
        DType::Q2_K => {
            for (bi, y) in out.chunks_mut(256).enumerate() {
                let x = &b[bi * 84..];
                let scales = &x[0..16];
                let qs = &x[16..80];
                let (d, dmin) = (h2f(x, 80), h2f(x, 82));
                let mut is = 0;
                let mut yi = 0;
                for half in 0..2 {
                    let q = &qs[32 * half..];
                    let mut shift = 0;
                    for _ in 0..4 {
                        for part in 0..2 {
                            let sc = scales[is];
                            is += 1;
                            let (dl, ml) = (d * (sc & 0xF) as f32, dmin * (sc >> 4) as f32);
                            for l in 0..16 {
                                y[yi] = dl * ((q[16 * part + l] >> shift) & 3) as f32 - ml;
                                yi += 1;
                            }
                        }
                        shift += 2;
                    }
                }
            }
        }
        DType::Q3_K => {
            for (bi, y) in out.chunks_mut(256).enumerate() {
                let x = &b[bi * 110..];
                let hm = &x[0..32];
                let qs = &x[32..96];
                let sraw = &x[96..108];
                let d_all = h2f(x, 108);
                let mut aux = [0u32; 4];
                for i in 0..3 {
                    aux[i] = u32::from_le_bytes([sraw[4 * i], sraw[4 * i + 1], sraw[4 * i + 2], sraw[4 * i + 3]]);
                }
                let (k1, k2) = (0x03030303u32, 0x0f0f0f0fu32);
                let tmp = aux[2];
                aux[2] = ((aux[0] >> 4) & k2) | (((tmp >> 4) & k1) << 4);
                aux[3] = ((aux[1] >> 4) & k2) | (((tmp >> 6) & k1) << 4);
                aux[0] = (aux[0] & k2) | ((tmp & k1) << 4);
                aux[1] = (aux[1] & k2) | (((tmp >> 2) & k1) << 4);
                let mut scales = [0i8; 16];
                for i in 0..4 {
                    for j in 0..4 {
                        scales[4 * i + j] = (aux[i] >> (8 * j)) as u8 as i8;
                    }
                }
                let mut is = 0;
                let mut m = 1u8;
                let mut yi = 0;
                for half in 0..2 {
                    let q = &qs[32 * half..];
                    let mut shift = 0;
                    for _ in 0..4 {
                        for part in 0..2 {
                            let dl = d_all * (scales[is] as i32 - 32) as f32;
                            is += 1;
                            for l in 0..16 {
                                let k = 16 * part + l;
                                let v = ((q[k] >> shift) & 3) as i32 - if hm[k] & m != 0 { 0 } else { 4 };
                                y[yi] = dl * v as f32;
                                yi += 1;
                            }
                        }
                        shift += 2;
                        m <<= 1;
                    }
                }
            }
        }
    }
    let _ = n;
}

/// Activations in 8-bit, 32 values per scale: what the integer dot products read. `sd16[g]` is the sum of the 16
/// values of group g times their scale (for the weight types with minimums).
#[derive(Default, Clone)]
pub struct QAct {
    pub m: usize,
    pub k: usize,
    pub qs: Vec<i8>,
    pub d: Vec<f32>,
    pub sd16: Vec<f32>,
}

impl QAct {
    pub fn quantize(x: &[f32], m: usize, k: usize, out: &mut QAct) {
        assert!(k % 32 == 0, "row length {k} is not a multiple of 32");
        let nb = k / 32;
        out.m = m;
        out.k = k;
        out.qs.resize(m * k, 0);
        out.d.resize(m * nb, 0.0);
        out.sd16.resize(m * k / 16, 0.0);
        let (qo, dout, so) = (crate::cpu::Out::new(&mut out.qs[..m * k]), crate::cpu::Out::new(&mut out.d[..m * nb]),
                              crate::cpu::Out::new(&mut out.sd16[..m * k / 16]));
        let row = |r: usize| {
            let (q, d, s) = unsafe { (qo.part(r * k, k), dout.part(r * nb, nb), so.part(r * k / 16, k / 16)) };
            for b in 0..nb {
                let (dd, sa, sb) = crate::cpu::simd::quantize_block32(&x[r * k + b * 32..r * k + b * 32 + 32], &mut q[b * 32..b * 32 + 32]);
                d[b] = dd;
                s[2 * b] = sa as f32 * dd;
                s[2 * b + 1] = sb as f32 * dd;
            }
        };
        if m * k >= 1 << 15 {
            crate::cpu::par_for(m, row);
        } else {
            (0..m).for_each(row);
        }
    }
    #[inline]
    pub fn row(&self, r: usize) -> (&[i8], &[f32], &[f32]) {
        let k = self.k;
        (&self.qs[r * k..(r + 1) * k], &self.d[r * k / 32..(r + 1) * k / 32], &self.sd16[r * k / 16..(r + 1) * k / 16])
    }
}

#[inline]
pub fn quantize_block32_scalar(src: &[f32], q: &mut [i8]) -> (f32, i32, i32) {
    let mut amax = 0f32;
    for &v in src {
        amax = amax.max(v.abs());
    }
    let d = amax / 127.0;
    let id = if amax > 0.0 { 127.0 / amax } else { 0.0 };
    let (mut sa, mut sb) = (0i32, 0i32);
    for i in 0..32 {
        let v = (src[i] * id).round().clamp(-127.0, 127.0) as i32;
        q[i] = v as i8;
        if i < 16 { sa += v } else { sb += v }
    }
    (d, sa, sb)
}

// ---------------------------------------------------------------------------------------------------------------
// Making quantized weights (for the converter): Q8_0, Q4_K, Q6_K, as ggml's reference quantizers do.

#[inline]
fn nearest_int(x: f32) -> i32 {
    x.round_ties_even() as i32
}

pub fn quantize_q8_0(x: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(x.len() / 32 * 34);
    for b in x.chunks(32) {
        let amax = b.iter().fold(0f32, |a, v| a.max(v.abs()));
        let d = amax / 127.0;
        let id = if d != 0.0 { 1.0 / d } else { 0.0 };
        out.extend_from_slice(&f2h(d));
        for &v in b {
            out.push((v * id).round() as i8 as u8);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn make_qkx2_quants(n: usize, nmax: i32, x: &[f32], w: &[f32], l: &mut [u8], laux: &mut [u8], rmin: f32, rdelta: f32,
                    nstep: i32) -> (f32, f32) {
    let mut min = x[0];
    let mut max = x[0];
    let mut sum_w = w[0];
    let mut sum_x = sum_w * x[0];
    for i in 1..n {
        min = min.min(x[i]);
        max = max.max(x[i]);
        sum_w += w[i];
        sum_x += w[i] * x[i];
    }
    if min > 0.0 {
        min = 0.0;
    }
    if max == min {
        l[..n].fill(0);
        return (0.0, -min);
    }
    let mut iscale = nmax as f32 / (max - min);
    let mut scale = 1.0 / iscale;
    let mut best = 0f32;
    for i in 0..n {
        let li = nearest_int(iscale * (x[i] - min)).clamp(0, nmax);
        l[i] = li as u8;
        let diff = scale * li as f32 + min - x[i];
        best += w[i] * diff * diff;
    }
    for is in 0..=nstep {
        iscale = (rmin + rdelta * is as f32 + nmax as f32) / (max - min);
        let (mut sl, mut sl2, mut sxl) = (0f32, 0f32, 0f32);
        for i in 0..n {
            let li = nearest_int(iscale * (x[i] - min)).clamp(0, nmax);
            laux[i] = li as u8;
            let lf = li as f32;
            sl += w[i] * lf;
            sl2 += w[i] * lf * lf;
            sxl += w[i] * lf * x[i];
        }
        let dd = sum_w * sl2 - sl * sl;
        if dd > 0.0 {
            let mut this_scale = (sum_w * sxl - sum_x * sl) / dd;
            let mut this_min = (sl2 * sum_x - sl * sxl) / dd;
            if this_min > 0.0 {
                this_min = 0.0;
                this_scale = sxl / sl2;
            }
            let mut cur = 0f32;
            for i in 0..n {
                let diff = this_scale * laux[i] as f32 + this_min - x[i];
                cur += w[i] * diff * diff;
            }
            if cur < best {
                l[..n].copy_from_slice(&laux[..n]);
                best = cur;
                scale = this_scale;
                min = this_min;
            }
        }
    }
    (scale, -min)
}

pub fn quantize_q4_k(x: &[f32]) -> Vec<u8> {
    assert!(x.len() % 256 == 0);
    let mut out = Vec::with_capacity(x.len() / 256 * 144);
    let mut l = [0u8; 256];
    let mut laux = [0u8; 32];
    let mut w = [0f32; 32];
    for xb in x.chunks(256) {
        let mut scales = [0f32; 8];
        let mut mins = [0f32; 8];
        let (mut max_scale, mut max_min) = (0f32, 0f32);
        for j in 0..8 {
            let xs = &xb[32 * j..32 * j + 32];
            let sum_x2: f32 = xs.iter().map(|v| v * v).sum();
            let av = (sum_x2 / 32.0).sqrt();
            for i in 0..32 {
                w[i] = av + xs[i].abs();
            }
            let (s, m) = make_qkx2_quants(32, 15, xs, &w, &mut l[32 * j..32 * j + 32], &mut laux, -1.0, 0.1, 20);
            scales[j] = s;
            mins[j] = m;
            max_scale = max_scale.max(s);
            max_min = max_min.max(m);
        }
        let inv_s = if max_scale > 0.0 { 63.0 / max_scale } else { 0.0 };
        let inv_m = if max_min > 0.0 { 63.0 / max_min } else { 0.0 };
        let mut sc = [0u8; 12];
        for j in 0..8 {
            let ls = (nearest_int(inv_s * scales[j]).min(63)) as u8;
            let lm = (nearest_int(inv_m * mins[j]).min(63)) as u8;
            if j < 4 {
                sc[j] = ls;
                sc[j + 4] = lm;
            } else {
                sc[j + 4] = (ls & 0xF) | ((lm & 0xF) << 4);
                sc[j - 4] |= (ls >> 4) << 6;
                sc[j] |= (lm >> 4) << 6;
            }
        }
        let dh = f2h(max_scale / 63.0);
        let mh = f2h(max_min / 63.0);
        let d = f16::from_le_bytes(dh).to_f32();
        let dmin = f16::from_le_bytes(mh).to_f32();
        for j in 0..8 {
            let (s, m) = scale_min_k4(j, &sc);
            let dd = d * s as f32;
            if dd == 0.0 {
                continue;
            }
            let dm = dmin * m as f32;
            for i in 0..32 {
                l[32 * j + i] = nearest_int((xb[32 * j + i] + dm) / dd).clamp(0, 15) as u8;
            }
        }
        out.extend_from_slice(&dh);
        out.extend_from_slice(&mh);
        out.extend_from_slice(&sc);
        for j in (0..256).step_by(64) {
            for i in 0..32 {
                out.push(l[j + i] | (l[j + i + 32] << 4));
            }
        }
    }
    out
}

fn make_qx_quants(n: usize, nmax: i32, x: &[f32], l: &mut [i8]) -> f32 {
    // ggml's rmse_type 1: each value weighted by its square
    let mut max = 0f32;
    let mut amax = 0f32;
    for &v in &x[..n] {
        if v.abs() > amax {
            amax = v.abs();
            max = v;
        }
    }
    if amax < 1e-30 {
        l[..n].fill(0);
        return 0.0;
    }
    let mut iscale = -(nmax as f32) / max;
    let (mut sumlx, mut suml2) = (0f32, 0f32);
    for i in 0..n {
        let li = nearest_int(iscale * x[i]).clamp(-nmax, nmax - 1);
        l[i] = (li + nmax) as i8;
        let w = x[i] * x[i];
        sumlx += w * x[i] * li as f32;
        suml2 += w * (li * li) as f32;
    }
    let mut scale = if suml2 > 0.0 { sumlx / suml2 } else { 0.0 };
    let mut best = scale * sumlx;
    for is in -9..=9 {
        if is == 0 {
            continue;
        }
        iscale = -(nmax as f32 + 0.1 * is as f32) / max;
        let (mut sl, mut s2) = (0f32, 0f32);
        for i in 0..n {
            let li = nearest_int(iscale * x[i]).clamp(-nmax, nmax - 1);
            let w = x[i] * x[i];
            sl += w * x[i] * li as f32;
            s2 += w * (li * li) as f32;
        }
        if s2 > 0.0 && sl * sl > best * s2 {
            for i in 0..n {
                let li = nearest_int(iscale * x[i]).clamp(-nmax, nmax - 1);
                l[i] = (nmax + li) as i8;
            }
            scale = sl / s2;
            best = scale * sl;
        }
    }
    scale
}

pub fn quantize_q6_k(x: &[f32]) -> Vec<u8> {
    assert!(x.len() % 256 == 0);
    let mut out = Vec::with_capacity(x.len() / 256 * 210);
    let mut l = [0i8; 256];
    for xb in x.chunks(256) {
        let mut scales = [0f32; 16];
        let (mut max_scale, mut max_abs) = (0f32, 0f32);
        for ib in 0..16 {
            let s = make_qx_quants(16, 32, &xb[16 * ib..], &mut l[16 * ib..16 * ib + 16]);
            scales[ib] = s;
            if s.abs() > max_abs {
                max_abs = s.abs();
                max_scale = s;
            }
        }
        let mut ql = [0u8; 128];
        let mut qh = [0u8; 64];
        let mut sc = [0i8; 16];
        if max_abs == 0.0 {
            out.extend_from_slice(&ql);
            out.extend_from_slice(&qh);
            out.extend(sc.iter().map(|&v| v as u8));
            out.extend_from_slice(&f2h(0.0));
            continue;
        }
        let iscale = -128.0 / max_scale;
        let dh = f2h(1.0 / iscale);
        let d = f16::from_le_bytes(dh).to_f32();
        for ib in 0..16 {
            sc[ib] = nearest_int(iscale * scales[ib]).min(127) as i8;
        }
        for j in 0..16 {
            let dd = d * sc[j] as f32;
            if dd == 0.0 {
                continue;
            }
            for i in 0..16 {
                let li = nearest_int(xb[16 * j + i] / dd).clamp(-32, 31);
                l[16 * j + i] = (li + 32) as i8;
            }
        }
        for half in 0..2 {
            let lb = &l[128 * half..];
            for i in 0..32 {
                let q1 = lb[i] as u8 & 0xF;
                let q2 = lb[i + 32] as u8 & 0xF;
                let q3 = lb[i + 64] as u8 & 0xF;
                let q4 = lb[i + 96] as u8 & 0xF;
                ql[64 * half + i] = q1 | (q3 << 4);
                ql[64 * half + i + 32] = q2 | (q4 << 4);
                qh[32 * half + i] = ((lb[i] as u8) >> 4) | (((lb[i + 32] as u8) >> 4) << 2) | (((lb[i + 64] as u8) >> 4) << 4)
                    | (((lb[i + 96] as u8) >> 4) << 6);
            }
        }
        out.extend_from_slice(&ql);
        out.extend_from_slice(&qh);
        out.extend(sc.iter().map(|&v| v as u8));
        out.extend_from_slice(&dh);
    }
    out
}

pub fn quantize(t: DType, x: &[f32]) -> Vec<u8> {
    match t {
        DType::F32 => x.iter().flat_map(|v| v.to_le_bytes()).collect(),
        DType::F16 => x.iter().flat_map(|&v| f2h(v)).collect(),
        DType::BF16 => x.iter().flat_map(|&v| bf16::from_f32(v).to_bits().to_le_bytes()).collect(),
        DType::Q8_0 => quantize_q8_0(x),
        DType::Q4_K => quantize_q4_k(x),
        DType::Q6_K => quantize_q6_k(x),
        _ => panic!("making {} weights is not supported", t.name()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let x: Vec<f32> = (0..1024).map(|i| ((i * 7919) % 1000) as f32 / 500.0 - 1.0).collect();
        for t in [DType::Q8_0, DType::Q4_K, DType::Q6_K, DType::F16] {
            let b = quantize(t, &x);
            assert_eq!(b.len(), t.row_bytes(x.len()));
            let mut y = vec![0f32; x.len()];
            dequantize(t, &b, &mut y);
            let err: f32 = x.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            let tol = match t {
                DType::Q4_K => 0.1,
                DType::Q6_K => 0.03,
                _ => 0.01,
            };
            assert!(err < tol, "{} max error {err}", t.name());
        }
    }
}

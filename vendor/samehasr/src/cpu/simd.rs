//! The processor's inner loops. Every quantized weight row is first unpacked to signed 8-bit values with one scale
//! (and, for some types, one minimum) per 16 values; one integer dot-product kernel then serves all of ggml's
//! formats. AVX2 on Intel and AMD, NEON on Apple chips and other ARM processors, plain Rust elsewhere.

use crate::quant::{h2f, scale_min_k4, DType};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct Features {
    pub avx2: bool,
    pub f16c: bool,
    pub avx512: bool,
    /// 8-bit dot products in one instruction (VPDPBUSD) on 256-bit registers: AVX512-VNNI with VL (AMD Zen 4 and
    /// newer, Intel Ice Lake and newer servers / laptops) or AVX-VNNI (Intel 12th generation and newer).
    pub vnni512: bool,
    pub avxvnni: bool,
    pub neon_dot: bool,
}

pub fn features() -> Features {
    static F: OnceLock<Features> = OnceLock::new();
    *F.get_or_init(|| {
        #[cfg(target_arch = "x86_64")]
        {
            let off = std::env::var("SAMEHASR_NO_SIMD").is_ok();
            Features {
                avx2: !off && is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma"),
                f16c: !off && is_x86_feature_detected!("f16c"),
                avx512: !off && is_x86_feature_detected!("avx512f") && is_x86_feature_detected!("avx512bw"),
                // SAMEHASR_VNNI=off (plain AVX2) or =avx (AVX-VNNI only), to test those paths on a newer processor
                vnni512: !off && std::env::var("SAMEHASR_VNNI").is_err() && is_x86_feature_detected!("avx512vnni")
                    && is_x86_feature_detected!("avx512vl") && is_x86_feature_detected!("avx512f"),
                avxvnni: !off && std::env::var("SAMEHASR_VNNI").map(|v| v != "off").unwrap_or(true)
                    && is_x86_feature_detected!("avxvnni"),
                neon_dot: false,
            }
        }
        #[cfg(target_arch = "aarch64")]
        {
            let off = std::env::var("SAMEHASR_NO_SIMD").is_ok();
            Features { avx2: false, f16c: false, avx512: false, vnni512: false, avxvnni: false,
                       neon_dot: !off && std::arch::is_aarch64_feature_detected!("dotprod") }
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            Features { avx2: false, f16c: false, avx512: false, vnni512: false, avxvnni: false, neon_dot: false }
        }
    })
}

pub fn describe() -> String {
    let f = features();
    let vnni = if f.vnni512 {
        ", VNNI-512"
    } else if f.avxvnni {
        ", AVX-VNNI"
    } else {
        ""
    };
    if f.avx512 {
        format!("AVX-512{vnni}")
    } else if f.avx2 {
        format!("AVX2{vnni}")
    } else if f.neon_dot {
        "NEON dot".into()
    } else if cfg!(target_arch = "aarch64") {
        "NEON".into()
    } else {
        "plain".into()
    }
}

/// One weight row in the form the integer kernel reads: value = sc * q - mn, per group of 16.
#[derive(Default, Clone)]
pub struct Unpacked {
    pub q: Vec<i8>,
    /// 8 floats per block of 32: the first group's scale 4 times, then the second group's 4 times (the AVX2 kernel's
    /// lanes hold 4 sums of the first 16 values and 4 of the last 16).
    pub sc8: Vec<f32>,
    /// One minimum per group of 16, when the type has minimums.
    pub mn: Vec<f32>,
    pub has_mn: bool,
}

/// 8 weight rows in the form the 8-bit tile kernel reads: for every 4 values, the 8 rows' 4 bytes side by side
/// (one register), so one multiply serves 8 output columns. Made per tile from the GGUF bytes (never kept).
#[derive(Default)]
pub struct Panel {
    /// k * 8 bytes: [k/32 blocks][8 groups of 4 values][8 rows][4 bytes]. Q4_K: 0..15; Q8_0: signed.
    pub q: Vec<u8>,
    /// Q4_K: 16 per block of 32 (each row's 6-bit scale, twice: one per pair of i16 lanes).
    pub sc: Vec<i16>,
    /// Q4_K: 8 per block of 32 (each row's dmin * min).
    pub mn: Vec<f32>,
    /// Q4_K: 8 per 256 values (each row's d); Q8_0: 8 per block of 32.
    pub d: Vec<f32>,
    /// Q4_K: 8 per block of 32 (each row's d * scale), for the VNNI kernels.
    pub fs: Vec<f32>,
}

/// Whether the 8-bit tile kernel serves this weight type here.
pub fn igemm_ok(t: DType) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        let f = features();
        return f.avx2 && f.f16c && matches!(t, DType::Q8_0 | DType::Q4_K) && std::env::var("SAMEHASR_FLOAT_TILES").is_err();
    }
    #[allow(unreachable_code)]
    {
        let _ = t;
        false
    }
}

/// Packs weight rows (raw GGUF bytes of one Q4_K or Q8_0 matrix; up to 8, the rest of the panel zero).
pub fn pack8(t: DType, rows: &[&[u8]], k: usize, p: &mut Panel) {
    assert!(rows.len() <= 8);
    p.q.resize(k * 8, 0);
    match t {
        DType::Q4_K => {
            p.sc.resize(k / 32 * 16, 0);
            p.mn.resize(k / 32 * 8, 0.0);
            p.d.resize(k / 256 * 8, 0.0);
            p.fs.resize(k / 32 * 8, 0.0);
        }
        DType::Q8_0 => p.d.resize(k / 32 * 8, 0.0),
        _ => unreachable!("{t:?} has no 8-bit panel"),
    }
    #[cfg(target_arch = "x86_64")]
    unsafe {
        avx2::pack8(t, rows, k, p)
    }
    #[cfg(not(target_arch = "x86_64"))]
    unreachable!()
}

/// out[r * 8 + c] += dot(activation row r, panel row c) over values k0..k0 + kl, for up to 4 activation rows (8-bit,
/// a scale per 32 values; `xsum`: each block's sum of values, for Q4_K's minimums). Q4_K: k0 and kl multiples of 256.
#[allow(clippy::too_many_arguments)]
pub fn igemm(t: DType, p: &Panel, xs: &[&[i8]], xd: &[&[f32]], xsum: &[&[f32]], k0: usize, kl: usize, out: &mut [f32]) {
    assert!(out.len() >= xs.len() * 8);
    assert!(k0 % 32 == 0 && kl % 32 == 0 && (t != DType::Q4_K || (k0 % 256 == 0 && kl % 256 == 0)));
    let (b0, nb) = (k0 / 32, kl / 32);
    #[cfg(target_arch = "x86_64")]
    unsafe {
        macro_rules! go {
            ($r:expr) => {{
                let mut px = [std::ptr::null::<i8>(); $r];
                let mut pd = [std::ptr::null::<f32>(); $r];
                let mut ps = [std::ptr::null::<f32>(); $r];
                for j in 0..$r {
                    px[j] = xs[j].as_ptr();
                    pd[j] = xd[j].as_ptr();
                    if t == DType::Q4_K {
                        ps[j] = xsum[j].as_ptr();
                    }
                }
                let f = features();
                let o = out.as_mut_ptr();
                match t {
                    DType::Q4_K if f.vnni512 => avx2::igemm_q4k_vnni512::<$r>(p, &px, &pd, &ps, b0, nb, o),
                    DType::Q4_K if f.avxvnni => avx2::igemm_q4k_avxvnni::<$r>(p, &px, &pd, &ps, b0, nb, o),
                    DType::Q4_K => avx2::igemm_q4k::<$r>(p, &px, &pd, &ps, b0, nb, o),
                    DType::Q8_0 if f.vnni512 => avx2::igemm_q8_0_vnni512::<$r>(p, &px, &pd, b0, nb, o),
                    DType::Q8_0 if f.avxvnni => avx2::igemm_q8_0_avxvnni::<$r>(p, &px, &pd, b0, nb, o),
                    DType::Q8_0 => avx2::igemm_q8_0::<$r>(p, &px, &pd, b0, nb, o),
                    _ => unreachable!(),
                }
            }};
        }
        match xs.len() {
            1 => go!(1),
            2 => go!(2),
            3 => go!(3),
            _ => go!(4),
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (t, p, xs, xd, xsum, b0, nb, out);
        unreachable!()
    }
}

impl Unpacked {
    fn reset(&mut self, k: usize, has_mn: bool) {
        self.q.resize(k, 0);
        self.sc8.resize(k / 32 * 8, 0.0);
        self.has_mn = has_mn;
        if has_mn {
            self.mn.resize(k / 16, 0.0);
        }
    }
    #[inline]
    fn set_sc(&mut self, g: usize, s: f32) {
        let b = g / 2;
        let o = b * 8 + (g % 2) * 4;
        self.sc8[o..o + 4].fill(s);
    }
}

pub fn unpack(t: DType, b: &[u8], k: usize, u: &mut Unpacked) {
    match t {
        DType::Q8_0 => {
            u.reset(k, false);
            for bi in 0..k / 32 {
                let x = &b[bi * 34..];
                let d = h2f(x, 0);
                for l in 0..32 {
                    u.q[bi * 32 + l] = x[2 + l] as i8;
                }
                u.set_sc(2 * bi, d);
                u.set_sc(2 * bi + 1, d);
            }
        }
        DType::Q4_0 => {
            u.reset(k, false);
            for bi in 0..k / 32 {
                let x = &b[bi * 18..];
                let d = h2f(x, 0);
                for j in 0..16 {
                    u.q[bi * 32 + j] = (x[2 + j] & 0xF) as i8 - 8;
                    u.q[bi * 32 + 16 + j] = (x[2 + j] >> 4) as i8 - 8;
                }
                u.set_sc(2 * bi, d);
                u.set_sc(2 * bi + 1, d);
            }
        }
        DType::Q4_1 => {
            u.reset(k, true);
            for bi in 0..k / 32 {
                let x = &b[bi * 20..];
                let (d, m) = (h2f(x, 0), h2f(x, 2));
                for j in 0..16 {
                    u.q[bi * 32 + j] = (x[4 + j] & 0xF) as i8;
                    u.q[bi * 32 + 16 + j] = (x[4 + j] >> 4) as i8;
                }
                u.set_sc(2 * bi, d);
                u.set_sc(2 * bi + 1, d);
                u.mn[2 * bi] = -m;
                u.mn[2 * bi + 1] = -m;
            }
        }
        DType::Q5_0 | DType::Q5_1 => {
            let (bb, off, has_m) = if t == DType::Q5_0 { (22, 6, false) } else { (24, 8, true) };
            u.reset(k, has_m);
            for bi in 0..k / 32 {
                let x = &b[bi * bb..];
                let d = h2f(x, 0);
                let qh = u32::from_le_bytes([x[off - 4], x[off - 3], x[off - 2], x[off - 1]]);
                let sub = if has_m { 0 } else { 16 };
                for j in 0..16 {
                    let h0 = ((qh >> j) << 4) & 0x10;
                    let h1 = (qh >> (j + 12)) & 0x10;
                    u.q[bi * 32 + j] = (((x[off + j] as u32 & 0xF) | h0) as i32 - sub) as i8;
                    u.q[bi * 32 + 16 + j] = (((x[off + j] as u32 >> 4) | h1) as i32 - sub) as i8;
                }
                u.set_sc(2 * bi, d);
                u.set_sc(2 * bi + 1, d);
                if has_m {
                    let m = h2f(x, 2);
                    u.mn[2 * bi] = -m;
                    u.mn[2 * bi + 1] = -m;
                }
            }
        }
        DType::Q4_K => {
            u.reset(k, true);
            for bi in 0..k / 256 {
                let x = &b[bi * 144..];
                let (d, dmin) = (h2f(x, 0), h2f(x, 2));
                let sc = &x[4..16];
                let q = &x[16..144];
                let base = bi * 256;
                for j in 0..4 {
                    for l in 0..32 {
                        u.q[base + 64 * j + l] = (q[32 * j + l] & 0xF) as i8;
                        u.q[base + 64 * j + 32 + l] = (q[32 * j + l] >> 4) as i8;
                    }
                }
                for s in 0..8 {
                    let (a, m) = scale_min_k4(s, sc);
                    let g = bi * 16 + 2 * s;
                    u.set_sc(g, d * a as f32);
                    u.set_sc(g + 1, d * a as f32);
                    u.mn[g] = dmin * m as f32;
                    u.mn[g + 1] = dmin * m as f32;
                }
            }
        }
        DType::Q5_K => {
            u.reset(k, true);
            for bi in 0..k / 256 {
                let x = &b[bi * 176..];
                let (d, dmin) = (h2f(x, 0), h2f(x, 2));
                let sc = &x[4..16];
                let qh = &x[16..48];
                let ql = &x[48..176];
                let base = bi * 256;
                let (mut u1, mut u2) = (1u8, 2u8);
                for j in 0..4 {
                    for l in 0..32 {
                        u.q[base + 64 * j + l] = ((ql[32 * j + l] & 0xF) + if qh[l] & u1 != 0 { 16 } else { 0 }) as i8;
                        u.q[base + 64 * j + 32 + l] = ((ql[32 * j + l] >> 4) + if qh[l] & u2 != 0 { 16 } else { 0 }) as i8;
                    }
                    u1 <<= 2;
                    u2 <<= 2;
                }
                for s in 0..8 {
                    let (a, m) = scale_min_k4(s, sc);
                    let g = bi * 16 + 2 * s;
                    u.set_sc(g, d * a as f32);
                    u.set_sc(g + 1, d * a as f32);
                    u.mn[g] = dmin * m as f32;
                    u.mn[g + 1] = dmin * m as f32;
                }
            }
        }
        DType::Q6_K => {
            u.reset(k, false);
            for bi in 0..k / 256 {
                let x = &b[bi * 210..];
                let d = h2f(x, 208);
                let base = bi * 256;
                for half in 0..2 {
                    let ql = &x[64 * half..];
                    let qh = &x[128 + 32 * half..];
                    let o = base + 128 * half;
                    for l in 0..32 {
                        u.q[o + l] = (((ql[l] & 0xF) | ((qh[l] & 3) << 4)) as i32 - 32) as i8;
                        u.q[o + l + 32] = (((ql[l + 32] & 0xF) | (((qh[l] >> 2) & 3) << 4)) as i32 - 32) as i8;
                        u.q[o + l + 64] = (((ql[l] >> 4) | (((qh[l] >> 4) & 3) << 4)) as i32 - 32) as i8;
                        u.q[o + l + 96] = (((ql[l + 32] >> 4) | (((qh[l] >> 6) & 3) << 4)) as i32 - 32) as i8;
                    }
                }
                for g in 0..16 {
                    u.set_sc(bi * 16 + g, d * (x[192 + g] as i8) as f32);
                }
            }
        }
        DType::Q2_K => {
            u.reset(k, true);
            for bi in 0..k / 256 {
                let x = &b[bi * 84..];
                let scales = &x[0..16];
                let qs = &x[16..80];
                let (d, dmin) = (h2f(x, 80), h2f(x, 82));
                let base = bi * 256;
                let mut is = 0;
                let mut yi = 0;
                for half in 0..2 {
                    let q = &qs[32 * half..];
                    let mut shift = 0;
                    for _ in 0..4 {
                        for part in 0..2 {
                            let s = scales[is];
                            u.set_sc(bi * 16 + is, d * (s & 0xF) as f32);
                            u.mn[bi * 16 + is] = dmin * (s >> 4) as f32;
                            is += 1;
                            for l in 0..16 {
                                u.q[base + yi] = ((q[16 * part + l] >> shift) & 3) as i8;
                                yi += 1;
                            }
                        }
                        shift += 2;
                    }
                }
            }
        }
        DType::Q3_K => {
            u.reset(k, false);
            let mut tmp = vec![0f32; 256];
            for bi in 0..k / 256 {
                // (rare: decoded through f32 to get the scales right, then re-expressed per group)
                let x = &b[bi * 110..];
                crate::quant::dequantize(DType::Q3_K, &x[..110], &mut tmp);
                let hm = &x[0..32];
                let qs = &x[32..96];
                let base = bi * 256;
                let mut m = 1u8;
                let mut yi = 0;
                for half in 0..2 {
                    let q = &qs[32 * half..];
                    let mut shift = 0;
                    for _ in 0..4 {
                        for part in 0..2 {
                            for l in 0..16 {
                                let kk = 16 * part + l;
                                u.q[base + yi] = (((q[kk] >> shift) & 3) as i32 - if hm[kk] & m != 0 { 0 } else { 4 }) as i8;
                                yi += 1;
                            }
                        }
                        shift += 2;
                        m <<= 1;
                    }
                }
                for g in 0..16 {
                    // scale = value / q for any non-zero q of the group
                    let mut s = 0f32;
                    for l in 0..16 {
                        let qv = u.q[base + 16 * g + l];
                        if qv != 0 {
                            s = tmp[16 * g + l] / qv as f32;
                            break;
                        }
                    }
                    u.set_sc(bi * 16 + g, s);
                }
            }
        }
        DType::F32 | DType::F16 | DType::BF16 => panic!("unpack is for quantized types"),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Activation blocks

#[inline]
pub fn quantize_block32(src: &[f32], q: &mut [i8]) -> (f32, i32, i32) {
    #[cfg(target_arch = "x86_64")]
    {
        if features().avx2 {
            assert!(src.len() >= 32 && q.len() >= 32);
            return unsafe { avx2::quantize_block32(src.as_ptr(), q.as_mut_ptr()) };
        }
    }
    crate::quant::quantize_block32_scalar(src, q)
}

// ---------------------------------------------------------------------------------------------------------------
// Dot products of one unpacked weight row with up to 4 activation rows.

/// out[j] = sum over the row of (sc * q) * (xd * xq) for activation row j (the minimum part is added by the caller).
pub fn dot_unpacked(u: &Unpacked, xs: &[&[i8]], xd: &[&[f32]], out: &mut [f32]) {
    let nb = u.q.len() / 32;
    #[cfg(target_arch = "x86_64")]
    {
        if features().avx2 {
            unsafe {
                match xs.len() {
                    4 => return avx2::dot4(u, xs, xd, nb, out),
                    _ => {
                        for j in 0..xs.len() {
                            out[j] = avx2::dot1(u, xs[j], xd[j], nb);
                        }
                        return;
                    }
                }
            }
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        unsafe {
            for j in 0..xs.len() {
                out[j] = neon::dot1(u, xs[j], xd[j], nb);
            }
        }
        return;
    }
    #[allow(unreachable_code)]
    for j in 0..xs.len() {
        out[j] = dot1_scalar(u, xs[j], xd[j], nb);
    }
}

pub fn dot1_scalar(u: &Unpacked, x: &[i8], xd: &[f32], nb: usize) -> f32 {
    let mut acc = 0f32;
    for b in 0..nb {
        let (mut s0, mut s1) = (0i32, 0i32);
        for l in 0..16 {
            s0 += u.q[b * 32 + l] as i32 * x[b * 32 + l] as i32;
            s1 += u.q[b * 32 + 16 + l] as i32 * x[b * 32 + 16 + l] as i32;
        }
        acc += xd[b] * (u.sc8[b * 8] * s0 as f32 + u.sc8[b * 8 + 4] * s1 as f32);
    }
    acc
}

#[inline]
pub fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len());
    #[cfg(target_arch = "x86_64")]
    {
        if features().avx2 {
            return unsafe { avx2::dot_f32(a.as_ptr(), b.as_ptr(), n) };
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        return unsafe { neon::dot_f32(a.as_ptr(), b.as_ptr(), n) };
    }
    #[allow(unreachable_code)]
    {
        let mut s = [0f32; 8];
        let mut i = 0;
        while i + 8 <= n {
            for l in 0..8 {
                s[l] += a[i + l] * b[i + l];
            }
            i += 8;
        }
        let mut t: f32 = s.iter().sum();
        while i < n {
            t += a[i] * b[i];
            i += 1;
        }
        t
    }
}

/// y += a * x
#[inline]
pub fn axpy(a: f32, x: &[f32], y: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    {
        if features().avx2 {
            return unsafe { avx2::axpy(a, x.as_ptr(), y.as_mut_ptr(), y.len().min(x.len())) };
        }
    }
    for (yv, xv) in y.iter_mut().zip(x) {
        *yv += a * xv;
    }
}

/// Whether the direct (no unpacking) kernels serve this type here.
pub fn direct(t: DType) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        let f = features();
        return f.avx2 && f.f16c && matches!(t, DType::Q8_0 | DType::Q4_K | DType::F16);
    }
    #[cfg(target_arch = "aarch64")]
    {
        return features().neon_dot && matches!(t, DType::Q8_0 | DType::Q4_K);
    }
    #[allow(unreachable_code)]
    {
        let _ = t;
        false
    }
}

/// Dot products of one weight row (raw GGUF bytes, Q8_0 or Q4_K) with up to 4 quantized activation rows.
/// `xs`, `xd`, `sd` are the activation rows' values, scales per 32 and scaled sums per 16.
pub fn dot_direct(t: DType, w: &[u8], k: usize, xs: &[&[i8]], xd: &[&[f32]], sd: &[&[f32]], out: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        macro_rules! go {
            ($r:expr) => {{
                let mut px = [std::ptr::null::<i8>(); $r];
                let mut pd = [std::ptr::null::<f32>(); $r];
                let mut ps = [std::ptr::null::<f32>(); $r];
                for j in 0..$r {
                    px[j] = xs[j].as_ptr();
                    pd[j] = xd[j].as_ptr();
                    ps[j] = sd[j].as_ptr();
                }
                match t {
                    DType::Q8_0 => avx2::q8_0::<$r>(w.as_ptr(), &px, &pd, k / 32, out),
                    DType::Q4_K => avx2::q4_k::<$r>(w.as_ptr(), &px, &pd, &ps, k / 256, out),
                    _ => unreachable!(),
                }
            }};
        }
        match xs.len() {
            1 => go!(1),
            2 => go!(2),
            3 => go!(3),
            _ => go!(4),
        }
    }
    #[cfg(target_arch = "aarch64")]
    unsafe {
        macro_rules! go {
            ($r:expr) => {{
                let mut px = [std::ptr::null::<i8>(); $r];
                let mut pd = [std::ptr::null::<f32>(); $r];
                let mut ps = [std::ptr::null::<f32>(); $r];
                for j in 0..$r {
                    px[j] = xs[j].as_ptr();
                    pd[j] = xd[j].as_ptr();
                    ps[j] = sd[j].as_ptr();
                }
                match t {
                    DType::Q8_0 => neon::q8_0::<$r>(w.as_ptr(), &px, &pd, k / 32, out),
                    DType::Q4_K => neon::q4_k::<$r>(w.as_ptr(), &px, &pd, &ps, k / 256, out),
                    _ => unreachable!(),
                }
            }};
        }
        match xs.len() {
            1 => go!(1),
            2 => go!(2),
            3 => go!(3),
            _ => go!(4),
        }
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        let _ = (t, w, k, xs, xd, sd, out);
        unreachable!()
    }
}

/// Dot products of one f16 weight row with up to 4 f32 activation rows.
pub fn dot_f16_rows(w: &[u8], k: usize, xs: &[&[f32]], out: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        macro_rules! go {
            ($r:expr) => {{
                let mut px = [std::ptr::null::<f32>(); $r];
                for j in 0..$r {
                    px[j] = xs[j].as_ptr();
                }
                avx2::f16_rows::<$r>(w.as_ptr(), &px, k, out)
            }};
        }
        match xs.len() {
            1 => go!(1),
            2 => go!(2),
            3 => go!(3),
            _ => go!(4),
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (w, k, xs, out);
        unreachable!()
    }
}

/// x * sigmoid(x) in place (silu), vectorised.
pub fn silu(x: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    {
        if features().avx2 {
            return unsafe { avx2::silu(x.as_mut_ptr(), x.len()) };
        }
    }
    for v in x.iter_mut() {
        *v /= 1.0 + (-*v).exp();
    }
}

/// a * sigmoid(b) (GLU), vectorised: out[i] = a[i] / (1 + exp(-b[i])).
pub fn glu(a: &[f32], b: &[f32], out: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    {
        if features().avx2 {
            return unsafe { avx2::glu(a.as_ptr(), b.as_ptr(), out.as_mut_ptr(), out.len()) };
        }
    }
    for i in 0..out.len() {
        out[i] = a[i] / (1.0 + (-b[i]).exp());
    }
}

/// silu(g) * u in place in g.
pub fn swiglu(g: &mut [f32], u: &[f32]) {
    #[cfg(target_arch = "x86_64")]
    {
        if features().avx2 {
            unsafe { avx2::silu(g.as_mut_ptr(), g.len()) };
            for (a, b) in g.iter_mut().zip(u) {
                *a *= b;
            }
            return;
        }
    }
    for (a, b) in g.iter_mut().zip(u) {
        *a = *a / (1.0 + (-*a).exp()) * b;
    }
}

/// exp in place (for softmax), vectorised.
pub fn exp_inplace(x: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    {
        if features().avx2 {
            return unsafe { avx2::exp_inplace(x.as_mut_ptr(), x.len()) };
        }
    }
    for v in x.iter_mut() {
        *v = v.exp();
    }
}

/// Whether the float tile kernel runs here.
pub fn tiles() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        return features().avx2 && features().f16c;
    }
    #[allow(unreachable_code)]
    false
}

/// One weight row (raw bytes of type t) decoded to f32, fast for the common types.
pub fn dequant_row(t: DType, b: &[u8], out: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    {
        if features().avx2 && features().f16c {
            match t {
                DType::Q8_0 => return unsafe { avx2::deq_q8_0(b.as_ptr(), out.as_mut_ptr(), out.len() / 32) },
                DType::Q4_K => return unsafe { avx2::deq_q4_k(b.as_ptr(), out.as_mut_ptr(), out.len() / 256) },
                DType::F16 => return unsafe { avx2::f16_to_f32(b.as_ptr(), out.as_mut_ptr(), out.len()) },
                _ => {}
            }
        }
    }
    crate::quant::dequantize(t, b, out);
}

/// c[j][i] (6 weight rows x 16 activation rows) = sum over k of w[j][k] * at[k][i], for one 16-row panel of
/// activations stored k-major (`at`: k x 16) and 6 decoded weight rows (`w`: 6 x k, row stride `ws`).
pub fn micro_6x16(at: &[f32], w: &[f32], ws: usize, k: usize, c: &mut [f32; 96]) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        avx2::micro_6x16(at.as_ptr(), w.as_ptr(), ws, k, c.as_mut_ptr());
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (at, w, ws, k, c);
        unreachable!()
    }
}

/// out += w * x (element-wise)
#[inline]
pub fn fma_mul(w: &[f32], x: &[f32], out: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    {
        if features().avx2 {
            return unsafe { avx2::fma_mul(w.as_ptr(), x.as_ptr(), out.as_mut_ptr(), out.len()) };
        }
    }
    for i in 0..out.len() {
        out[i] += w[i] * x[i];
    }
}

/// f16 bytes to f32.
pub fn f16_to_f32(b: &[u8], out: &mut [f32]) {
    let n = out.len();
    #[cfg(target_arch = "x86_64")]
    {
        if features().avx2 && features().f16c {
            return unsafe { avx2::f16_to_f32(b.as_ptr(), out.as_mut_ptr(), n) };
        }
    }
    for i in 0..n {
        out[i] = h2f(b, 2 * i);
    }
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use super::Unpacked;
    use std::arch::x86_64::*;

    #[inline]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn hsum(v: __m256) -> f32 {
        let lo = _mm256_castps256_ps128(v);
        let hi = _mm256_extractf128_ps(v, 1);
        let s = _mm_add_ps(lo, hi);
        let s = _mm_add_ps(s, _mm_movehl_ps(s, s));
        let s = _mm_add_ss(s, _mm_shuffle_ps(s, s, 1));
        _mm_cvtss_f32(s)
    }

    #[inline]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn idot(aw: __m256i, w: __m256i, x: __m256i, ones: __m256i) -> __m256 {
        // |w| * (x with w's sign): 16 sums of 2 in i16, then 8 sums of 4 in i32: lanes 0-3 = values 0-15, 4-7 = 16-31
        let sx = _mm256_sign_epi8(x, w);
        let p = _mm256_maddubs_epi16(aw, sx);
        _mm256_cvtepi32_ps(_mm256_madd_epi16(p, ones))
    }

    /// exp(x) for 8 floats (Cephes-style: 2^n * p(r), relative error about 2e-7; clamped to +-88)
    #[inline]
    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn exp8(x: __m256) -> __m256 {
        let x = _mm256_min_ps(_mm256_max_ps(x, _mm256_set1_ps(-87.3)), _mm256_set1_ps(88.3));
        let fx = _mm256_round_ps(_mm256_mul_ps(x, _mm256_set1_ps(std::f32::consts::LOG2_E)), _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC);
        let r = _mm256_fnmadd_ps(fx, _mm256_set1_ps(0.693359375), x);
        let r = _mm256_fnmadd_ps(fx, _mm256_set1_ps(-2.12194440e-4), r);
        let mut p = _mm256_set1_ps(1.9875691500e-4);
        p = _mm256_fmadd_ps(p, r, _mm256_set1_ps(1.3981999507e-3));
        p = _mm256_fmadd_ps(p, r, _mm256_set1_ps(8.3334519073e-3));
        p = _mm256_fmadd_ps(p, r, _mm256_set1_ps(4.1665795894e-2));
        p = _mm256_fmadd_ps(p, r, _mm256_set1_ps(1.6666665459e-1));
        p = _mm256_fmadd_ps(p, r, _mm256_set1_ps(5.0000001201e-1));
        let r2 = _mm256_mul_ps(r, r);
        p = _mm256_fmadd_ps(p, r2, _mm256_add_ps(r, _mm256_set1_ps(1.0)));
        let n = _mm256_slli_epi32(_mm256_add_epi32(_mm256_cvtps_epi32(fx), _mm256_set1_epi32(127)), 23);
        _mm256_mul_ps(p, _mm256_castsi256_ps(n))
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn silu(x: *mut f32, n: usize) {
        unsafe {
            let one = _mm256_set1_ps(1.0);
            let mut i = 0;
            while i + 8 <= n {
                let v = _mm256_loadu_ps(x.add(i));
                let e = exp8(_mm256_sub_ps(_mm256_setzero_ps(), v));
                _mm256_storeu_ps(x.add(i), _mm256_div_ps(v, _mm256_add_ps(one, e)));
                i += 8;
            }
            while i < n {
                let v = *x.add(i);
                *x.add(i) = v / (1.0 + (-v).exp());
                i += 1;
            }
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn glu(a: *const f32, b: *const f32, out: *mut f32, n: usize) {
        unsafe {
            let one = _mm256_set1_ps(1.0);
            let mut i = 0;
            while i + 8 <= n {
                let e = exp8(_mm256_sub_ps(_mm256_setzero_ps(), _mm256_loadu_ps(b.add(i))));
                _mm256_storeu_ps(out.add(i), _mm256_div_ps(_mm256_loadu_ps(a.add(i)), _mm256_add_ps(one, e)));
                i += 8;
            }
            while i < n {
                *out.add(i) = *a.add(i) / (1.0 + (-*b.add(i)).exp());
                i += 1;
            }
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn exp_inplace(x: *mut f32, n: usize) {
        unsafe {
            let mut i = 0;
            while i + 8 <= n {
                _mm256_storeu_ps(x.add(i), exp8(_mm256_loadu_ps(x.add(i))));
                i += 8;
            }
            while i < n {
                *x.add(i) = (*x.add(i)).exp();
                i += 1;
            }
        }
    }

    #[inline]
    #[target_feature(enable = "avx2,fma,f16c")]
    unsafe fn h(p: *const u8) -> f32 {
        unsafe { _mm_cvtss_f32(_mm_cvtph_ps(_mm_cvtsi32_si128(u16::from_le_bytes([*p, *p.add(1)]) as i32))) }
    }

    #[target_feature(enable = "avx2,fma,f16c")]
    pub unsafe fn q8_0<const R: usize>(w: *const u8, xs: &[*const i8; R], xd: &[*const f32; R], nb: usize, out: &mut [f32]) {
        unsafe {
            let ones = _mm256_set1_epi16(1);
            let mut acc = [_mm256_setzero_ps(); R];
            for b in 0..nb {
                let blk = w.add(b * 34);
                let dw = h(blk);
                let wq = _mm256_loadu_si256(blk.add(2) as *const __m256i);
                let aw = _mm256_sign_epi8(wq, wq);
                for r in 0..R {
                    let x = _mm256_loadu_si256(xs[r].add(b * 32) as *const __m256i);
                    let p = _mm256_madd_epi16(_mm256_maddubs_epi16(aw, _mm256_sign_epi8(x, wq)), ones);
                    acc[r] = _mm256_fmadd_ps(_mm256_cvtepi32_ps(p), _mm256_set1_ps(dw * *xd[r].add(b)), acc[r]);
                }
            }
            for r in 0..R {
                out[r] = hsum(acc[r]);
            }
        }
    }

    #[target_feature(enable = "avx2,fma,f16c")]
    pub unsafe fn q4_k<const R: usize>(w: *const u8, xs: &[*const i8; R], xd: &[*const f32; R], sd: &[*const f32; R], nsb: usize,
                                       out: &mut [f32]) {
        unsafe {
            let ones = _mm256_set1_epi16(1);
            let m4 = _mm256_set1_epi8(0x0F);
            let mut acc = [_mm256_setzero_ps(); R];
            let mut mins = [0f32; R];
            for sb in 0..nsb {
                let blk = w.add(sb * 144);
                let d = h(blk);
                let dmin = h(blk.add(2));
                let scr = std::slice::from_raw_parts(blk.add(4), 12);
                let mut sc = [0f32; 8];
                let mut mn = [0f32; 8];
                for j in 0..8 {
                    let (a, m) = crate::quant::scale_min_k4(j, scr);
                    sc[j] = d * a as f32;
                    mn[j] = dmin * m as f32;
                }
                let q = blk.add(16);
                for j in 0..4 {
                    let qb = _mm256_loadu_si256(q.add(32 * j) as *const __m256i);
                    let lo = _mm256_and_si256(qb, m4);
                    let hi = _mm256_and_si256(_mm256_srli_epi16(qb, 4), m4);
                    let e0 = sb * 256 + 64 * j;
                    let b0 = e0 / 32;
                    for r in 0..R {
                        let xl = _mm256_loadu_si256(xs[r].add(e0) as *const __m256i);
                        let xh = _mm256_loadu_si256(xs[r].add(e0 + 32) as *const __m256i);
                        let pl = _mm256_madd_epi16(_mm256_maddubs_epi16(lo, xl), ones);
                        let ph = _mm256_madd_epi16(_mm256_maddubs_epi16(hi, xh), ones);
                        acc[r] = _mm256_fmadd_ps(_mm256_cvtepi32_ps(pl), _mm256_set1_ps(sc[2 * j] * *xd[r].add(b0)), acc[r]);
                        acc[r] = _mm256_fmadd_ps(_mm256_cvtepi32_ps(ph), _mm256_set1_ps(sc[2 * j + 1] * *xd[r].add(b0 + 1)), acc[r]);
                    }
                }
                for r in 0..R {
                    let g = sd[r].add(sb * 16);
                    let mut t = 0f32;
                    for j in 0..8 {
                        t += mn[j] * (*g.add(2 * j) + *g.add(2 * j + 1));
                    }
                    mins[r] += t;
                }
            }
            for r in 0..R {
                out[r] = hsum(acc[r]) - mins[r];
            }
        }
    }

    #[target_feature(enable = "avx2,fma,f16c")]
    pub unsafe fn f16_rows<const R: usize>(w: *const u8, xs: &[*const f32; R], k: usize, out: &mut [f32]) {
        unsafe {
            let mut acc = [_mm256_setzero_ps(); R];
            let mut acc2 = [_mm256_setzero_ps(); R];
            let mut i = 0;
            while i + 16 <= k {
                let w0 = _mm256_cvtph_ps(_mm_loadu_si128(w.add(2 * i) as *const __m128i));
                let w1 = _mm256_cvtph_ps(_mm_loadu_si128(w.add(2 * i + 16) as *const __m128i));
                for r in 0..R {
                    acc[r] = _mm256_fmadd_ps(w0, _mm256_loadu_ps(xs[r].add(i)), acc[r]);
                    acc2[r] = _mm256_fmadd_ps(w1, _mm256_loadu_ps(xs[r].add(i + 8)), acc2[r]);
                }
                i += 16;
            }
            while i + 8 <= k {
                let w0 = _mm256_cvtph_ps(_mm_loadu_si128(w.add(2 * i) as *const __m128i));
                for r in 0..R {
                    acc[r] = _mm256_fmadd_ps(w0, _mm256_loadu_ps(xs[r].add(i)), acc[r]);
                }
                i += 8;
            }
            for r in 0..R {
                let mut t = hsum(_mm256_add_ps(acc[r], acc2[r]));
                for e in i..k {
                    t += h(w.add(2 * e)) * *xs[r].add(e);
                }
                out[r] = t;
            }
        }
    }

    #[target_feature(enable = "avx2,fma,f16c")]
    pub unsafe fn deq_q8_0(b: *const u8, out: *mut f32, nb: usize) {
        unsafe {
            for i in 0..nb {
                let blk = b.add(i * 34);
                let d = _mm256_set1_ps(h(blk));
                let q = blk.add(2);
                for j in 0..4 {
                    let v = _mm256_cvtepi8_epi32(_mm_loadl_epi64(q.add(8 * j) as *const __m128i));
                    _mm256_storeu_ps(out.add(i * 32 + 8 * j), _mm256_mul_ps(_mm256_cvtepi32_ps(v), d));
                }
            }
        }
    }

    #[target_feature(enable = "avx2,fma,f16c")]
    pub unsafe fn deq_q4_k(b: *const u8, out: *mut f32, nsb: usize) {
        unsafe {
            for sb in 0..nsb {
                let blk = b.add(sb * 144);
                let d = h(blk);
                let dmin = h(blk.add(2));
                let scr = std::slice::from_raw_parts(blk.add(4), 12);
                let q = blk.add(16);
                for j in 0..4 {
                    let (s1, m1) = crate::quant::scale_min_k4(2 * j, scr);
                    let (s2, m2) = crate::quant::scale_min_k4(2 * j + 1, scr);
                    let (d1, mm1) = (_mm256_set1_ps(d * s1 as f32), _mm256_set1_ps(dmin * m1 as f32));
                    let (d2, mm2) = (_mm256_set1_ps(d * s2 as f32), _mm256_set1_ps(dmin * m2 as f32));
                    let o = out.add(sb * 256 + 64 * j);
                    for l in 0..4 {
                        let bytes = _mm_loadl_epi64(q.add(32 * j + 8 * l) as *const __m128i);
                        let w = _mm256_cvtepu8_epi32(bytes);
                        let lo = _mm256_and_si256(w, _mm256_set1_epi32(0xF));
                        let hi = _mm256_srli_epi32(w, 4);
                        _mm256_storeu_ps(o.add(8 * l), _mm256_fmsub_ps(_mm256_cvtepi32_ps(lo), d1, mm1));
                        _mm256_storeu_ps(o.add(32 + 8 * l), _mm256_fmsub_ps(_mm256_cvtepi32_ps(hi), d2, mm2));
                    }
                }
            }
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn micro_6x16(at: *const f32, w: *const f32, ws: usize, k: usize, c: *mut f32) {
        unsafe {
            let mut c00 = _mm256_setzero_ps();
            let mut c01 = _mm256_setzero_ps();
            let mut c10 = _mm256_setzero_ps();
            let mut c11 = _mm256_setzero_ps();
            let mut c20 = _mm256_setzero_ps();
            let mut c21 = _mm256_setzero_ps();
            let mut c30 = _mm256_setzero_ps();
            let mut c31 = _mm256_setzero_ps();
            let mut c40 = _mm256_setzero_ps();
            let mut c41 = _mm256_setzero_ps();
            let mut c50 = _mm256_setzero_ps();
            let mut c51 = _mm256_setzero_ps();
            let (w0, w1, w2, w3, w4, w5) = (w, w.add(ws), w.add(2 * ws), w.add(3 * ws), w.add(4 * ws), w.add(5 * ws));
            for kk in 0..k {
                let a0 = _mm256_loadu_ps(at.add(kk * 16));
                let a1 = _mm256_loadu_ps(at.add(kk * 16 + 8));
                let b = _mm256_broadcast_ss(&*w0.add(kk));
                c00 = _mm256_fmadd_ps(b, a0, c00);
                c01 = _mm256_fmadd_ps(b, a1, c01);
                let b = _mm256_broadcast_ss(&*w1.add(kk));
                c10 = _mm256_fmadd_ps(b, a0, c10);
                c11 = _mm256_fmadd_ps(b, a1, c11);
                let b = _mm256_broadcast_ss(&*w2.add(kk));
                c20 = _mm256_fmadd_ps(b, a0, c20);
                c21 = _mm256_fmadd_ps(b, a1, c21);
                let b = _mm256_broadcast_ss(&*w3.add(kk));
                c30 = _mm256_fmadd_ps(b, a0, c30);
                c31 = _mm256_fmadd_ps(b, a1, c31);
                let b = _mm256_broadcast_ss(&*w4.add(kk));
                c40 = _mm256_fmadd_ps(b, a0, c40);
                c41 = _mm256_fmadd_ps(b, a1, c41);
                let b = _mm256_broadcast_ss(&*w5.add(kk));
                c50 = _mm256_fmadd_ps(b, a0, c50);
                c51 = _mm256_fmadd_ps(b, a1, c51);
            }
            for (j, (x0, x1)) in [(c00, c01), (c10, c11), (c20, c21), (c30, c31), (c40, c41), (c50, c51)].into_iter().enumerate() {
                _mm256_storeu_ps(c.add(j * 16), x0);
                _mm256_storeu_ps(c.add(j * 16 + 8), x1);
            }
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn dot4(u: &Unpacked, xs: &[&[i8]], xd: &[&[f32]], nb: usize, out: &mut [f32]) {
        unsafe {
            let ones = _mm256_set1_epi16(1);
            let (mut a0, mut a1, mut a2, mut a3) = (_mm256_setzero_ps(), _mm256_setzero_ps(), _mm256_setzero_ps(), _mm256_setzero_ps());
            let qp = u.q.as_ptr();
            let sp = u.sc8.as_ptr();
            let (x0, x1, x2, x3) = (xs[0].as_ptr(), xs[1].as_ptr(), xs[2].as_ptr(), xs[3].as_ptr());
            let (d0, d1, d2, d3) = (xd[0].as_ptr(), xd[1].as_ptr(), xd[2].as_ptr(), xd[3].as_ptr());
            for b in 0..nb {
                let w = _mm256_loadu_si256(qp.add(b * 32) as *const __m256i);
                let aw = _mm256_sign_epi8(w, w);
                let sc = _mm256_loadu_ps(sp.add(b * 8));
                let t0 = _mm256_mul_ps(idot(aw, w, _mm256_loadu_si256(x0.add(b * 32) as *const __m256i), ones), sc);
                a0 = _mm256_fmadd_ps(t0, _mm256_set1_ps(*d0.add(b)), a0);
                let t1 = _mm256_mul_ps(idot(aw, w, _mm256_loadu_si256(x1.add(b * 32) as *const __m256i), ones), sc);
                a1 = _mm256_fmadd_ps(t1, _mm256_set1_ps(*d1.add(b)), a1);
                let t2 = _mm256_mul_ps(idot(aw, w, _mm256_loadu_si256(x2.add(b * 32) as *const __m256i), ones), sc);
                a2 = _mm256_fmadd_ps(t2, _mm256_set1_ps(*d2.add(b)), a2);
                let t3 = _mm256_mul_ps(idot(aw, w, _mm256_loadu_si256(x3.add(b * 32) as *const __m256i), ones), sc);
                a3 = _mm256_fmadd_ps(t3, _mm256_set1_ps(*d3.add(b)), a3);
            }
            out[0] = hsum(a0);
            out[1] = hsum(a1);
            out[2] = hsum(a2);
            out[3] = hsum(a3);
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn dot1(u: &Unpacked, x: &[i8], xd: &[f32], nb: usize) -> f32 {
        unsafe {
            let ones = _mm256_set1_epi16(1);
            let mut a0 = _mm256_setzero_ps();
            let mut a1 = _mm256_setzero_ps();
            let qp = u.q.as_ptr();
            let sp = u.sc8.as_ptr();
            let xp = x.as_ptr();
            let mut b = 0;
            while b + 2 <= nb {
                let w = _mm256_loadu_si256(qp.add(b * 32) as *const __m256i);
                let t = _mm256_mul_ps(idot(_mm256_sign_epi8(w, w), w, _mm256_loadu_si256(xp.add(b * 32) as *const __m256i), ones), _mm256_loadu_ps(sp.add(b * 8)));
                a0 = _mm256_fmadd_ps(t, _mm256_set1_ps(xd[b]), a0);
                let w = _mm256_loadu_si256(qp.add(b * 32 + 32) as *const __m256i);
                let t = _mm256_mul_ps(idot(_mm256_sign_epi8(w, w), w, _mm256_loadu_si256(xp.add(b * 32 + 32) as *const __m256i), ones), _mm256_loadu_ps(sp.add(b * 8 + 8)));
                a1 = _mm256_fmadd_ps(t, _mm256_set1_ps(xd[b + 1]), a1);
                b += 2;
            }
            if b < nb {
                let w = _mm256_loadu_si256(qp.add(b * 32) as *const __m256i);
                let t = _mm256_mul_ps(idot(_mm256_sign_epi8(w, w), w, _mm256_loadu_si256(xp.add(b * 32) as *const __m256i), ones), _mm256_loadu_ps(sp.add(b * 8)));
                a0 = _mm256_fmadd_ps(t, _mm256_set1_ps(xd[b]), a0);
            }
            hsum(_mm256_add_ps(a0, a1))
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn dot_f32(a: *const f32, b: *const f32, n: usize) -> f32 {
        unsafe {
            let (mut s0, mut s1, mut s2, mut s3) = (_mm256_setzero_ps(), _mm256_setzero_ps(), _mm256_setzero_ps(), _mm256_setzero_ps());
            let mut i = 0;
            while i + 32 <= n {
                s0 = _mm256_fmadd_ps(_mm256_loadu_ps(a.add(i)), _mm256_loadu_ps(b.add(i)), s0);
                s1 = _mm256_fmadd_ps(_mm256_loadu_ps(a.add(i + 8)), _mm256_loadu_ps(b.add(i + 8)), s1);
                s2 = _mm256_fmadd_ps(_mm256_loadu_ps(a.add(i + 16)), _mm256_loadu_ps(b.add(i + 16)), s2);
                s3 = _mm256_fmadd_ps(_mm256_loadu_ps(a.add(i + 24)), _mm256_loadu_ps(b.add(i + 24)), s3);
                i += 32;
            }
            while i + 8 <= n {
                s0 = _mm256_fmadd_ps(_mm256_loadu_ps(a.add(i)), _mm256_loadu_ps(b.add(i)), s0);
                i += 8;
            }
            let mut t = hsum(_mm256_add_ps(_mm256_add_ps(s0, s1), _mm256_add_ps(s2, s3)));
            while i < n {
                t += *a.add(i) * *b.add(i);
                i += 1;
            }
            t
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn fma_mul(w: *const f32, x: *const f32, y: *mut f32, n: usize) {
        unsafe {
            let mut i = 0;
            while i + 8 <= n {
                _mm256_storeu_ps(y.add(i), _mm256_fmadd_ps(_mm256_loadu_ps(w.add(i)), _mm256_loadu_ps(x.add(i)), _mm256_loadu_ps(y.add(i))));
                i += 8;
            }
            while i < n {
                *y.add(i) += *w.add(i) * *x.add(i);
                i += 1;
            }
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn axpy(a: f32, x: *const f32, y: *mut f32, n: usize) {
        unsafe {
            let av = _mm256_set1_ps(a);
            let mut i = 0;
            while i + 8 <= n {
                _mm256_storeu_ps(y.add(i), _mm256_fmadd_ps(av, _mm256_loadu_ps(x.add(i)), _mm256_loadu_ps(y.add(i))));
                i += 8;
            }
            while i < n {
                *y.add(i) += a * *x.add(i);
                i += 1;
            }
        }
    }

    #[target_feature(enable = "avx2,fma,f16c")]
    pub unsafe fn f16_to_f32(b: *const u8, out: *mut f32, n: usize) {
        unsafe {
            let mut i = 0;
            while i + 8 <= n {
                let h = _mm_loadu_si128(b.add(2 * i) as *const __m128i);
                _mm256_storeu_ps(out.add(i), _mm256_cvtph_ps(h));
                i += 8;
            }
            while i < n {
                *out.add(i) = half::f16::from_bits(u16::from_le_bytes([*b.add(2 * i), *b.add(2 * i + 1)])).to_f32();
                i += 1;
            }
        }
    }

    /// 32 values to 8 bits with one scale (max |x| / 127), rounding to nearest; also the sums of the first and the
    /// last 16 (as ggml's quantize_row_q8_0 does on AVX2).
    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn quantize_block32(src: *const f32, q: *mut i8) -> (f32, i32, i32) {
        unsafe {
            let sign = _mm256_set1_ps(-0.0);
            let v0 = _mm256_loadu_ps(src);
            let v1 = _mm256_loadu_ps(src.add(8));
            let v2 = _mm256_loadu_ps(src.add(16));
            let v3 = _mm256_loadu_ps(src.add(24));
            let m = _mm256_max_ps(_mm256_max_ps(_mm256_andnot_ps(sign, v0), _mm256_andnot_ps(sign, v1)),
                                  _mm256_max_ps(_mm256_andnot_ps(sign, v2), _mm256_andnot_ps(sign, v3)));
            let m4 = _mm_max_ps(_mm256_extractf128_ps(m, 1), _mm256_castps256_ps128(m));
            let m4 = _mm_max_ps(m4, _mm_movehl_ps(m4, m4));
            let m4 = _mm_max_ss(m4, _mm_movehdup_ps(m4));
            let amax = _mm_cvtss_f32(m4);
            let d = amax / 127.0;
            let id = _mm256_set1_ps(if amax > 0.0 { 127.0 / amax } else { 0.0 });
            let i0 = _mm256_cvtps_epi32(_mm256_mul_ps(v0, id));
            let i1 = _mm256_cvtps_epi32(_mm256_mul_ps(v1, id));
            let i2 = _mm256_cvtps_epi32(_mm256_mul_ps(v2, id));
            let i3 = _mm256_cvtps_epi32(_mm256_mul_ps(v3, id));
            let hs = |v: __m256i| -> i32 {
                let s4 = _mm_add_epi32(_mm256_castsi256_si128(v), _mm256_extracti128_si256(v, 1));
                let s4 = _mm_add_epi32(s4, _mm_shuffle_epi32(s4, 0b01_00_11_10));
                let s4 = _mm_add_epi32(s4, _mm_shuffle_epi32(s4, 0b10_11_00_01));
                _mm_cvtsi128_si32(s4)
            };
            let sa = hs(_mm256_add_epi32(i0, i1));
            let sb = hs(_mm256_add_epi32(i2, i3));
            let p = _mm256_packs_epi16(_mm256_packs_epi32(i0, i1), _mm256_packs_epi32(i2, i3));
            let p = _mm256_permutevar8x32_epi32(p, _mm256_setr_epi32(0, 4, 1, 5, 2, 6, 3, 7));
            _mm256_storeu_si256(q as *mut __m256i, p);
            (d, sa, sb)
        }
    }

    /// 8 rows of 8 groups of 4 bytes (one register a row) stored group by group: out[g][r] = rows[r][g].
    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn transpose8_store(r: &[__m256i; 8], out: *mut u8) {
        unsafe {
            let t0 = _mm256_unpacklo_epi32(r[0], r[1]);
            let t1 = _mm256_unpackhi_epi32(r[0], r[1]);
            let t2 = _mm256_unpacklo_epi32(r[2], r[3]);
            let t3 = _mm256_unpackhi_epi32(r[2], r[3]);
            let t4 = _mm256_unpacklo_epi32(r[4], r[5]);
            let t5 = _mm256_unpackhi_epi32(r[4], r[5]);
            let t6 = _mm256_unpacklo_epi32(r[6], r[7]);
            let t7 = _mm256_unpackhi_epi32(r[6], r[7]);
            let u0 = _mm256_unpacklo_epi64(t0, t2);
            let u1 = _mm256_unpackhi_epi64(t0, t2);
            let u2 = _mm256_unpacklo_epi64(t1, t3);
            let u3 = _mm256_unpackhi_epi64(t1, t3);
            let u4 = _mm256_unpacklo_epi64(t4, t6);
            let u5 = _mm256_unpackhi_epi64(t4, t6);
            let u6 = _mm256_unpacklo_epi64(t5, t7);
            let u7 = _mm256_unpackhi_epi64(t5, t7);
            let o = out as *mut __m256i;
            _mm256_storeu_si256(o, _mm256_permute2x128_si256(u0, u4, 0x20));
            _mm256_storeu_si256(o.add(1), _mm256_permute2x128_si256(u1, u5, 0x20));
            _mm256_storeu_si256(o.add(2), _mm256_permute2x128_si256(u2, u6, 0x20));
            _mm256_storeu_si256(o.add(3), _mm256_permute2x128_si256(u3, u7, 0x20));
            _mm256_storeu_si256(o.add(4), _mm256_permute2x128_si256(u0, u4, 0x31));
            _mm256_storeu_si256(o.add(5), _mm256_permute2x128_si256(u1, u5, 0x31));
            _mm256_storeu_si256(o.add(6), _mm256_permute2x128_si256(u2, u6, 0x31));
            _mm256_storeu_si256(o.add(7), _mm256_permute2x128_si256(u3, u7, 0x31));
        }
    }

    #[target_feature(enable = "avx2,fma,f16c")]
    pub unsafe fn pack8(t: crate::quant::DType, rows: &[&[u8]], k: usize, p: &mut super::Panel) {
        use crate::quant::DType;
        unsafe {
            let nr = rows.len();
            let m4 = _mm256_set1_epi8(0x0F);
            let q = p.q.as_mut_ptr();
            match t {
                DType::Q4_K => {
                    for sb in 0..k / 256 {
                        for r in 0..8 {
                            if r < nr {
                                let blk = &rows[r][sb * 144..sb * 144 + 144];
                                let (d, dmin) = (h(blk.as_ptr()), h(blk.as_ptr().add(2)));
                                p.d[sb * 8 + r] = d;
                                for j in 0..8 {
                                    let (s, m) = crate::quant::scale_min_k4(j, &blk[4..16]);
                                    let si = sb * 8 + j;
                                    p.sc[si * 16 + 2 * r] = s as i16;
                                    p.sc[si * 16 + 2 * r + 1] = s as i16;
                                    p.mn[si * 8 + r] = dmin * m as f32;
                                    p.fs[si * 8 + r] = d * s as f32;
                                }
                            } else {
                                p.d[sb * 8 + r] = 0.0;
                                for j in 0..8 {
                                    let si = sb * 8 + j;
                                    p.sc[si * 16 + 2 * r] = 0;
                                    p.sc[si * 16 + 2 * r + 1] = 0;
                                    p.mn[si * 8 + r] = 0.0;
                                    p.fs[si * 8 + r] = 0.0;
                                }
                            }
                        }
                        // 64 values a chunk: low nibbles are block 2c, high nibbles block 2c + 1
                        for c in 0..4 {
                            let mut lo = [_mm256_setzero_si256(); 8];
                            let mut hi = [_mm256_setzero_si256(); 8];
                            for r in 0..nr {
                                let qb = _mm256_loadu_si256(rows[r].as_ptr().add(sb * 144 + 16 + 32 * c) as *const __m256i);
                                lo[r] = _mm256_and_si256(qb, m4);
                                hi[r] = _mm256_and_si256(_mm256_srli_epi16(qb, 4), m4);
                            }
                            let b0 = sb * 8 + 2 * c;
                            transpose8_store(&lo, q.add(b0 * 256));
                            transpose8_store(&hi, q.add((b0 + 1) * 256));
                        }
                    }
                }
                DType::Q8_0 => {
                    for b in 0..k / 32 {
                        let mut v = [_mm256_setzero_si256(); 8];
                        for r in 0..8 {
                            if r < nr {
                                let blk = rows[r].as_ptr().add(b * 34);
                                p.d[b * 8 + r] = h(blk);
                                v[r] = _mm256_loadu_si256(blk.add(2) as *const __m256i);
                            } else {
                                p.d[b * 8 + r] = 0.0;
                            }
                        }
                        transpose8_store(&v, q.add(b * 256));
                    }
                }
                _ => unreachable!(),
            }
        }
    }

    /// R activation rows x 8 Q4_K weight rows. Within a block of 32, the 8 products of 4 add up in i16 (at most
    /// 8 * 2 * 15 * 127 = 30480), then one multiply by the rows' 6-bit scales widens them to i32.
    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn igemm_q4k<const R: usize>(p: &super::Panel, xs: &[*const i8; R], xd: &[*const f32; R], xsum: &[*const f32; R],
                                            b0: usize, nb: usize, out: *mut f32) {
        unsafe {
            let (q, sc, mn, d) = (p.q.as_ptr(), p.sc.as_ptr(), p.mn.as_ptr(), p.d.as_ptr());
            let mut acc = [_mm256_setzero_ps(); R];
            for r in 0..R {
                acc[r] = _mm256_loadu_ps(out.add(r * 8));
            }
            for sb in b0 / 8..(b0 + nb) / 8 {
                let dv = _mm256_loadu_ps(d.add(sb * 8));
                for j in 0..8 {
                    let s = sb * 8 + j;
                    let wq = q.add(s * 256);
                    let mut s16 = [_mm256_setzero_si256(); R];
                    for g in 0..8 {
                        let w = _mm256_loadu_si256(wq.add(g * 32) as *const __m256i);
                        for r in 0..R {
                            let a = _mm256_set1_epi32(std::ptr::read_unaligned(xs[r].add(s * 32 + g * 4) as *const i32));
                            s16[r] = _mm256_add_epi16(s16[r], _mm256_maddubs_epi16(w, a));
                        }
                    }
                    let scv = _mm256_loadu_si256(sc.add(s * 16) as *const __m256i);
                    let mnv = _mm256_loadu_ps(mn.add(s * 8));
                    for r in 0..R {
                        let f = _mm256_cvtepi32_ps(_mm256_madd_epi16(s16[r], scv));
                        acc[r] = _mm256_fmadd_ps(f, _mm256_mul_ps(dv, _mm256_set1_ps(*xd[r].add(s))), acc[r]);
                        acc[r] = _mm256_fnmadd_ps(mnv, _mm256_set1_ps(*xsum[r].add(s)), acc[r]);
                    }
                }
            }
            for r in 0..R {
                _mm256_storeu_ps(out.add(r * 8), acc[r]);
            }
        }
    }

    /// R activation rows x 8 Q8_0 weight rows (|w| times x with w's sign, as in q8_0 above).
    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn igemm_q8_0<const R: usize>(p: &super::Panel, xs: &[*const i8; R], xd: &[*const f32; R], b0: usize, nb: usize,
                                             out: *mut f32) {
        unsafe {
            let (q, d) = (p.q.as_ptr(), p.d.as_ptr());
            let ones = _mm256_set1_epi16(1);
            let mut acc = [_mm256_setzero_ps(); R];
            for r in 0..R {
                acc[r] = _mm256_loadu_ps(out.add(r * 8));
            }
            for b in b0..b0 + nb {
                let wq = q.add(b * 256);
                let mut s32 = [_mm256_setzero_si256(); R];
                for g in 0..8 {
                    let w = _mm256_loadu_si256(wq.add(g * 32) as *const __m256i);
                    let aw = _mm256_sign_epi8(w, w);
                    for r in 0..R {
                        let a = _mm256_set1_epi32(std::ptr::read_unaligned(xs[r].add(b * 32 + g * 4) as *const i32));
                        let pr = _mm256_maddubs_epi16(aw, _mm256_sign_epi8(a, w));
                        s32[r] = _mm256_add_epi32(s32[r], _mm256_madd_epi16(pr, ones));
                    }
                }
                let dv = _mm256_loadu_ps(d.add(b * 8));
                for r in 0..R {
                    acc[r] = _mm256_fmadd_ps(_mm256_cvtepi32_ps(s32[r]), _mm256_mul_ps(dv, _mm256_set1_ps(*xd[r].add(b))), acc[r]);
                }
            }
            for r in 0..R {
                _mm256_storeu_ps(out.add(r * 8), acc[r]);
            }
        }
    }

    /// The two 8-bit tile kernels again with VPDPBUSD (4 products added into an i32 lane in one instruction; two
    /// chains a row so the adds do not wait on each other), for each instruction set that has it on 256 bits.
    macro_rules! vnni_kernels {
        ($q4:ident, $q8:ident, $feat:literal, $dp:ident) => {
            #[target_feature(enable = $feat)]
            pub unsafe fn $q4<const R: usize>(p: &super::Panel, xs: &[*const i8; R], xd: &[*const f32; R],
                                              xsum: &[*const f32; R], b0: usize, nb: usize, out: *mut f32) {
                unsafe {
                    let (q, fs, mn) = (p.q.as_ptr(), p.fs.as_ptr(), p.mn.as_ptr());
                    let mut acc = [_mm256_setzero_ps(); R];
                    for r in 0..R {
                        acc[r] = _mm256_loadu_ps(out.add(r * 8));
                    }
                    for s in b0..b0 + nb {
                        let wq = q.add(s * 256);
                        let mut i0 = [_mm256_setzero_si256(); R];
                        let mut i1 = [_mm256_setzero_si256(); R];
                        for g in (0..8).step_by(2) {
                            let w0 = _mm256_loadu_si256(wq.add(g * 32) as *const __m256i);
                            let w1 = _mm256_loadu_si256(wq.add(g * 32 + 32) as *const __m256i);
                            for r in 0..R {
                                let x = xs[r].add(s * 32 + g * 4);
                                let a0 = _mm256_set1_epi32(std::ptr::read_unaligned(x as *const i32));
                                let a1 = _mm256_set1_epi32(std::ptr::read_unaligned(x.add(4) as *const i32));
                                i0[r] = $dp(i0[r], w0, a0);
                                i1[r] = $dp(i1[r], w1, a1);
                            }
                        }
                        let fsv = _mm256_loadu_ps(fs.add(s * 8));
                        let mnv = _mm256_loadu_ps(mn.add(s * 8));
                        for r in 0..R {
                            let f = _mm256_cvtepi32_ps(_mm256_add_epi32(i0[r], i1[r]));
                            acc[r] = _mm256_fmadd_ps(f, _mm256_mul_ps(fsv, _mm256_set1_ps(*xd[r].add(s))), acc[r]);
                            acc[r] = _mm256_fnmadd_ps(mnv, _mm256_set1_ps(*xsum[r].add(s)), acc[r]);
                        }
                    }
                    for r in 0..R {
                        _mm256_storeu_ps(out.add(r * 8), acc[r]);
                    }
                }
            }

            #[target_feature(enable = $feat)]
            pub unsafe fn $q8<const R: usize>(p: &super::Panel, xs: &[*const i8; R], xd: &[*const f32; R], b0: usize,
                                              nb: usize, out: *mut f32) {
                unsafe {
                    let (q, d) = (p.q.as_ptr(), p.d.as_ptr());
                    let mut acc = [_mm256_setzero_ps(); R];
                    for r in 0..R {
                        acc[r] = _mm256_loadu_ps(out.add(r * 8));
                    }
                    for b in b0..b0 + nb {
                        let wq = q.add(b * 256);
                        let mut i0 = [_mm256_setzero_si256(); R];
                        let mut i1 = [_mm256_setzero_si256(); R];
                        for g in (0..8).step_by(2) {
                            let w0 = _mm256_loadu_si256(wq.add(g * 32) as *const __m256i);
                            let w1 = _mm256_loadu_si256(wq.add(g * 32 + 32) as *const __m256i);
                            let (aw0, aw1) = (_mm256_sign_epi8(w0, w0), _mm256_sign_epi8(w1, w1));
                            for r in 0..R {
                                let x = xs[r].add(b * 32 + g * 4);
                                let a0 = _mm256_set1_epi32(std::ptr::read_unaligned(x as *const i32));
                                let a1 = _mm256_set1_epi32(std::ptr::read_unaligned(x.add(4) as *const i32));
                                i0[r] = $dp(i0[r], aw0, _mm256_sign_epi8(a0, w0));
                                i1[r] = $dp(i1[r], aw1, _mm256_sign_epi8(a1, w1));
                            }
                        }
                        let dv = _mm256_loadu_ps(d.add(b * 8));
                        for r in 0..R {
                            let f = _mm256_cvtepi32_ps(_mm256_add_epi32(i0[r], i1[r]));
                            acc[r] = _mm256_fmadd_ps(f, _mm256_mul_ps(dv, _mm256_set1_ps(*xd[r].add(b))), acc[r]);
                        }
                    }
                    for r in 0..R {
                        _mm256_storeu_ps(out.add(r * 8), acc[r]);
                    }
                }
            }
        };
    }
    vnni_kernels!(igemm_q4k_vnni512, igemm_q8_0_vnni512, "avx2,fma,avx512f,avx512vl,avx512vnni", _mm256_dpbusd_epi32);
    vnni_kernels!(igemm_q4k_avxvnni, igemm_q8_0_avxvnni, "avx2,fma,avxvnni", _mm256_dpbusd_avx_epi32);
}

#[cfg(target_arch = "aarch64")]
mod neon {
    use super::Unpacked;
    use std::arch::aarch64::*;

    #[inline]
    fn h(p: *const u8) -> f32 {
        unsafe { half::f16::from_bits(u16::from_le_bytes([*p, *p.add(1)])).to_f32() }
    }

    #[target_feature(enable = "neon,dotprod")]
    pub unsafe fn q8_0<const R: usize>(w: *const u8, xs: &[*const i8; R], xd: &[*const f32; R], nb: usize, out: &mut [f32]) {
        unsafe {
            let z = vdupq_n_s32(0);
            let mut acc = [vdupq_n_f32(0.0); R];
            for b in 0..nb {
                let blk = w.add(b * 34);
                let dw = h(blk);
                let w0 = vld1q_s8(blk.add(2) as *const i8);
                let w1 = vld1q_s8(blk.add(18) as *const i8);
                for r in 0..R {
                    let x = xs[r].add(b * 32);
                    let p = vdotq_s32(vdotq_s32(z, w0, vld1q_s8(x)), w1, vld1q_s8(x.add(16)));
                    acc[r] = vfmaq_n_f32(acc[r], vcvtq_f32_s32(p), dw * *xd[r].add(b));
                }
            }
            for r in 0..R {
                out[r] = vaddvq_f32(acc[r]);
            }
        }
    }

    #[target_feature(enable = "neon,dotprod")]
    pub unsafe fn q4_k<const R: usize>(w: *const u8, xs: &[*const i8; R], xd: &[*const f32; R], sd: &[*const f32; R], nsb: usize,
                                       out: &mut [f32]) {
        unsafe {
            let z = vdupq_n_s32(0);
            let m4 = vdupq_n_u8(0x0F);
            let mut acc = [vdupq_n_f32(0.0); R];
            let mut mins = [0f32; R];
            for sb in 0..nsb {
                let blk = w.add(sb * 144);
                let d = h(blk);
                let dmin = h(blk.add(2));
                let scr = std::slice::from_raw_parts(blk.add(4), 12);
                let mut sc = [0f32; 8];
                let mut mn = [0f32; 8];
                for j in 0..8 {
                    let (a, m) = crate::quant::scale_min_k4(j, scr);
                    sc[j] = d * a as f32;
                    mn[j] = dmin * m as f32;
                }
                let q = blk.add(16);
                for j in 0..4 {
                    let q0 = vld1q_u8(q.add(32 * j));
                    let q1 = vld1q_u8(q.add(32 * j + 16));
                    let l0 = vreinterpretq_s8_u8(vandq_u8(q0, m4));
                    let l1 = vreinterpretq_s8_u8(vandq_u8(q1, m4));
                    let h0 = vreinterpretq_s8_u8(vshrq_n_u8(q0, 4));
                    let h1 = vreinterpretq_s8_u8(vshrq_n_u8(q1, 4));
                    let e0 = sb * 256 + 64 * j;
                    let b0 = e0 / 32;
                    for r in 0..R {
                        let x = xs[r].add(e0);
                        let pl = vdotq_s32(vdotq_s32(z, l0, vld1q_s8(x)), l1, vld1q_s8(x.add(16)));
                        let ph = vdotq_s32(vdotq_s32(z, h0, vld1q_s8(x.add(32))), h1, vld1q_s8(x.add(48)));
                        acc[r] = vfmaq_n_f32(acc[r], vcvtq_f32_s32(pl), sc[2 * j] * *xd[r].add(b0));
                        acc[r] = vfmaq_n_f32(acc[r], vcvtq_f32_s32(ph), sc[2 * j + 1] * *xd[r].add(b0 + 1));
                    }
                }
                for r in 0..R {
                    let g = sd[r].add(sb * 16);
                    let mut t = 0f32;
                    for j in 0..8 {
                        t += mn[j] * (*g.add(2 * j) + *g.add(2 * j + 1));
                    }
                    mins[r] += t;
                }
            }
            for r in 0..R {
                out[r] = vaddvq_f32(acc[r]) - mins[r];
            }
        }
    }

    pub unsafe fn dot1(u: &Unpacked, x: &[i8], xd: &[f32], nb: usize) -> f32 {
        unsafe {
            let qp = u.q.as_ptr();
            let xp = x.as_ptr();
            let mut acc = 0f32;
            for b in 0..nb {
                // two groups of 16: widening multiplies, then pairwise adds down to one sum per group
                let w0 = vld1q_s8(qp.add(b * 32));
                let w1 = vld1q_s8(qp.add(b * 32 + 16));
                let x0 = vld1q_s8(xp.add(b * 32));
                let x1 = vld1q_s8(xp.add(b * 32 + 16));
                let p0 = vpaddlq_s16(vaddq_s16(vmull_s8(vget_low_s8(w0), vget_low_s8(x0)), vmull_high_s8(w0, x0)));
                let p1 = vpaddlq_s16(vaddq_s16(vmull_s8(vget_low_s8(w1), vget_low_s8(x1)), vmull_high_s8(w1, x1)));
                let s0 = vaddvq_s32(p0) as f32;
                let s1 = vaddvq_s32(p1) as f32;
                acc += *xd.get_unchecked(b) * (*u.sc8.get_unchecked(b * 8) * s0 + *u.sc8.get_unchecked(b * 8 + 4) * s1);
            }
            acc
        }
    }

    pub unsafe fn dot_f32(a: *const f32, b: *const f32, n: usize) -> f32 {
        unsafe {
            let (mut s0, mut s1, mut s2, mut s3) = (vdupq_n_f32(0.0), vdupq_n_f32(0.0), vdupq_n_f32(0.0), vdupq_n_f32(0.0));
            let mut i = 0;
            while i + 16 <= n {
                s0 = vfmaq_f32(s0, vld1q_f32(a.add(i)), vld1q_f32(b.add(i)));
                s1 = vfmaq_f32(s1, vld1q_f32(a.add(i + 4)), vld1q_f32(b.add(i + 4)));
                s2 = vfmaq_f32(s2, vld1q_f32(a.add(i + 8)), vld1q_f32(b.add(i + 8)));
                s3 = vfmaq_f32(s3, vld1q_f32(a.add(i + 12)), vld1q_f32(b.add(i + 12)));
                i += 16;
            }
            let mut t = vaddvq_f32(vaddq_f32(vaddq_f32(s0, s1), vaddq_f32(s2, s3)));
            while i < n {
                t += *a.add(i) * *b.add(i);
                i += 1;
            }
            t
        }
    }
}

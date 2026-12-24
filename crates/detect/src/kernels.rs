//! The heavy loops: many dot products at once, in two forms.
//! - `gemm_nt`: rows of `a` against rows of `b` (both along k), for few of them (the voice detector's layers, the
//!   LSTM, a Gemm); each dot product keeps one running sum per vector lane, added up at its end.
//! - `gemm_nn`: `a` (rows along k) times `b` (k rows, along the outputs), for many outputs (the singing detector's
//!   convolutions): each number of `a` is spread over a vector of `b`, with no adding up at the end; the bias and the
//!   ReLU that follows a convolution are done as it is written out.
//! On x86-64 they are written with the processor's vector instructions, in three copies (SSE2, which every x86-64 has;
//! AVX2 with fused multiply-add; AVX-512), the best the processor has chosen when a network is loaded; elsewhere (ARM)
//! as plain loops the compiler turns into vector instructions (`Generic`, which the tests also run on x86-64).

/// Which copy of the loops runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Isa {
    /// plain loops (ARM; on x86-64 only for the tests)
    Generic,
    /// SSE2: every x86-64
    Sse2,
    /// AVX2 with fused multiply-add
    Avx2,
    /// AVX-512
    Avx512,
}

impl Isa {
    /// The best this processor has.
    pub fn best() -> Isa {
        [Isa::Avx512, Isa::Avx2, Isa::Sse2].into_iter().find(|i| i.available()).unwrap_or(Isa::Generic)
    }

    /// Can this processor run it?
    pub fn available(self) -> bool {
        match self {
            Isa::Generic => true,
            #[cfg(target_arch = "x86_64")]
            Isa::Sse2 => true,
            #[cfg(target_arch = "x86_64")]
            Isa::Avx2 => std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma"),
            #[cfg(target_arch = "x86_64")]
            Isa::Avx512 => std::arch::is_x86_feature_detected!("avx512f") && std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma"),
            #[cfg(not(target_arch = "x86_64"))]
            _ => false,
        }
    }

    /// Every copy this processor can run.
    pub fn all() -> Vec<Isa> {
        [Isa::Generic, Isa::Sse2, Isa::Avx2, Isa::Avx512].into_iter().filter(|i| i.available()).collect()
    }
}

/// `gemm_nn`'s `b` rows must be readable this far past the last output (a multiple of every copy's tile width).
pub const NN_PAD: usize = 48;

fn fits(rows: usize, ld: usize, w: usize, len: usize) -> bool {
    rows == 0 || (rows - 1).checked_mul(ld).and_then(|x| x.checked_add(w)).is_some_and(|x| x <= len)
}

/// c[i·ldc + j] = Σ_p a[i·lda + p] · b[j·ldb + p], for i < m, j < n, p < k: row i of `a` against row j of `b`.
pub fn gemm_nt(isa: Isa, m: usize, n: usize, k: usize, a: &[f32], lda: usize, b: &[f32], ldb: usize, c: &mut [f32], ldc: usize) -> Result<(), String> {
    if m == 0 || n == 0 {
        return Ok(());
    }
    if !(lda >= k && ldb >= k && ldc >= n && fits(m, lda, k, a.len()) && fits(n, ldb, k, b.len()) && fits(m, ldc, n, c.len())) {
        return Err(format!("internal: matrix sizes do not fit ({m}x{k} by {n}x{k})"));
    }
    match isa {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: the processor has AVX-512, AVX2 and FMA (checked)
        Isa::Avx512 if isa.available() => unsafe { x86::nt_avx512(m, n, k, a, lda, b, ldb, c, ldc) },
        #[cfg(target_arch = "x86_64")]
        // SAFETY: the processor has AVX2 and FMA (checked)
        Isa::Avx2 if isa.available() => unsafe { x86::nt_avx2(m, n, k, a, lda, b, ldb, c, ldc) },
        #[cfg(target_arch = "x86_64")]
        // SAFETY: every x86-64 processor has SSE2
        Isa::Sse2 => unsafe { x86::nt_sse2(m, n, k, a, lda, b, ldb, c, ldc) },
        _ => generic::nt(m, n, k, a, lda, b, ldb, c, ldc),
    }
    Ok(())
}

/// c[i·ldc + j] = relu?(bias[i] + Σ_p a[i·lda + p] · b[p·ldb + j]), for i < m, j < n, p < k. `b`'s rows must be
/// readable to n rounded up to NN_PAD (what is there past n is not used).
#[allow(clippy::too_many_arguments)]
pub fn gemm_nn(isa: Isa, m: usize, n: usize, k: usize, a: &[f32], lda: usize, b: &[f32], ldb: usize, bias: Option<&[f32]>, relu: bool, c: &mut [f32], ldc: usize) -> Result<(), String> {
    if m == 0 || n == 0 {
        return Ok(());
    }
    let wide = n.div_ceil(NN_PAD) * NN_PAD;
    if !(k > 0 && lda >= k && ldb >= wide && ldc >= n && fits(m, lda, k, a.len()) && fits(k, ldb, wide, b.len()) && fits(m, ldc, n, c.len()) && bias.is_none_or(|b| b.len() >= m)) {
        return Err(format!("internal: matrix sizes do not fit ({m}x{k} by {k}x{n})"));
    }
    let job = Nn { m, n, k, a, lda, b, ldb, bias, relu };
    match isa {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: the processor has AVX-512, AVX2 and FMA (checked)
        Isa::Avx512 if isa.available() => unsafe { x86::nn_avx512(&job, c, ldc) },
        #[cfg(target_arch = "x86_64")]
        // SAFETY: the processor has AVX2 and FMA (checked)
        Isa::Avx2 if isa.available() => unsafe { x86::nn_avx2(&job, c, ldc) },
        #[cfg(target_arch = "x86_64")]
        // SAFETY: every x86-64 processor has SSE2
        Isa::Sse2 => unsafe { x86::nn_sse2(&job, c, ldc) },
        _ => generic::nn(&job, c, ldc),
    }
    Ok(())
}

/// A `gemm_nn` job (sizes checked).
struct Nn<'a> {
    m: usize,
    n: usize,
    k: usize,
    a: &'a [f32],
    lda: usize,
    b: &'a [f32],
    ldb: usize,
    bias: Option<&'a [f32]>,
    relu: bool,
}

impl Nn<'_> {
    /// Write the tile's rows (from row i, column j: as many columns as there are), with the ReLU.
    #[inline(always)]
    fn put<const R: usize, const W: usize>(&self, t: &[[f32; W]; R], i: usize, j: usize, c: &mut [f32], ldc: usize) {
        let w = W.min(self.n - j);
        for r in 0..R {
            let row = &mut c[(i + r) * ldc + j..(i + r) * ldc + j + w];
            if self.relu {
                for (d, s) in row.iter_mut().zip(&t[r][..w]) {
                    *d = s.max(0.0);
                }
            } else {
                row.copy_from_slice(&t[r][..w]);
            }
        }
    }

    /// The bias of rows i..i+R.
    #[inline(always)]
    fn init<const R: usize>(&self, i: usize) -> [f32; R] {
        std::array::from_fn(|r| self.bias.map_or(0.0, |b| b[i + r]))
    }
}

/// `R` rows of `x` from row `i` (each `k` long, rows `ld` apart).
#[inline(always)]
fn rows<const R: usize>(x: &[f32], i: usize, ld: usize, k: usize) -> [&[f32]; R] {
    std::array::from_fn(|r| &x[(i + r) * ld..(i + r) * ld + k])
}

/// gemm_nt's tiles: MR rows of `a` by NR rows of `b`; the rows left over in tiles of MR x 1, 1 x NR and 1 x 1.
macro_rules! drive_nt {
    ($tile:ident, $mr:literal, $nr:literal, $m:ident, $n:ident, $k:ident, $a:ident, $lda:ident, $b:ident, $ldb:ident, $c:ident, $ldc:ident) => {{
        let mut i = 0;
        while i + $mr <= $m {
            let ar = rows::<$mr>($a, i, $lda, $k);
            let mut j = 0;
            while j + $nr <= $n {
                let t = $tile::<$mr, $nr>(&ar, &rows::<$nr>($b, j, $ldb, $k), $k);
                for r in 0..$mr {
                    $c[(i + r) * $ldc + j..(i + r) * $ldc + j + $nr].copy_from_slice(&t[r]);
                }
                j += $nr;
            }
            while j < $n {
                let t = $tile::<$mr, 1>(&ar, &rows::<1>($b, j, $ldb, $k), $k);
                for r in 0..$mr {
                    $c[(i + r) * $ldc + j] = t[r][0];
                }
                j += 1;
            }
            i += $mr;
        }
        while i < $m {
            let ar = rows::<1>($a, i, $lda, $k);
            let mut j = 0;
            while j + $nr <= $n {
                let t = $tile::<1, $nr>(&ar, &rows::<$nr>($b, j, $ldb, $k), $k);
                $c[i * $ldc + j..i * $ldc + j + $nr].copy_from_slice(&t[0]);
                j += $nr;
            }
            while j < $n {
                $c[i * $ldc + j] = $tile::<1, 1>(&ar, &rows::<1>($b, j, $ldb, $k), $k)[0][0];
                j += 1;
            }
            i += 1;
        }
    }};
}

/// gemm_nn's tiles: MR rows of `a` by W columns of `b` (the last tile of a row only partly written); rows left over
/// one at a time.
macro_rules! drive_nn {
    ($tile:ident, $mr:literal, $w:literal, $job:ident, $c:ident, $ldc:ident) => {{
        let mut i = 0;
        while i + $mr <= $job.m {
            let ar = rows::<$mr>($job.a, i, $job.lda, $job.k);
            let init = $job.init::<$mr>(i);
            let mut j = 0;
            while j < $job.n {
                let t = $tile::<$mr>(&ar, $job.b, $job.ldb, j, init);
                $job.put::<$mr, $w>(&t, i, j, $c, $ldc);
                j += $w;
            }
            i += $mr;
        }
        while i < $job.m {
            let ar = rows::<1>($job.a, i, $job.lda, $job.k);
            let init = $job.init::<1>(i);
            let mut j = 0;
            while j < $job.n {
                let t = $tile::<1>(&ar, $job.b, $job.ldb, j, init);
                $job.put::<1, $w>(&t, i, j, $c, $ldc);
                j += $w;
            }
            i += 1;
        }
    }};
}

#[cfg(target_arch = "x86_64")]
mod x86 {
    use std::arch::x86_64::*;

    use super::{rows, Nn};

    // ------------------------------------------------------------------------------- SSE2 (every x86-64): 4 lanes
    #[target_feature(enable = "sse2")]
    pub fn nt_sse2(m: usize, n: usize, k: usize, a: &[f32], lda: usize, b: &[f32], ldb: usize, c: &mut [f32], ldc: usize) {
        drive_nt!(nt_tile_sse2, 3, 3, m, n, k, a, lda, b, ldb, c, ldc);
    }

    #[target_feature(enable = "sse2")]
    #[inline]
    fn nt_tile_sse2<const R: usize, const C: usize>(a: &[&[f32]; R], b: &[&[f32]; C], k: usize) -> [[f32; C]; R] {
        let nk = k / 4;
        let mut acc = [[_mm_setzero_ps(); C]; R];
        for p in 0..nk {
            let o = p * 4;
            let mut av = [_mm_setzero_ps(); R];
            for r in 0..R {
                // SAFETY: o + 4 <= k, and every row is k long
                av[r] = unsafe { _mm_loadu_ps(a[r].as_ptr().add(o)) };
            }
            for q in 0..C {
                // SAFETY: as above
                let bv = unsafe { _mm_loadu_ps(b[q].as_ptr().add(o)) };
                for r in 0..R {
                    acc[r][q] = _mm_add_ps(acc[r][q], _mm_mul_ps(av[r], bv));
                }
            }
        }
        let mut out = [[0f32; C]; R];
        for r in 0..R {
            for q in 0..C {
                let v = acc[r][q];
                let s = _mm_add_ps(v, _mm_movehl_ps(v, v));
                let mut s = _mm_cvtss_f32(_mm_add_ss(s, _mm_shuffle_ps::<0x55>(s, s)));
                for p in nk * 4..k {
                    s += a[r][p] * b[q][p];
                }
                out[r][q] = s;
            }
        }
        out
    }

    #[target_feature(enable = "sse2")]
    pub fn nn_sse2(job: &Nn, c: &mut [f32], ldc: usize) {
        // (4 rows x 8: 8 sums, 2 of b, the spread number and a product in 12 of the 16 registers)
        drive_nn!(nn_tile_sse2, 4, 8, job, c, ldc);
    }

    #[target_feature(enable = "sse2")]
    #[inline]
    fn nn_tile_sse2<const R: usize>(a: &[&[f32]; R], b: &[f32], ldb: usize, j: usize, init: [f32; R]) -> [[f32; 8]; R] {
        let k = a[0].len();
        let mut acc = [[_mm_setzero_ps(); 2]; R];
        for r in 0..R {
            acc[r] = [_mm_set1_ps(init[r]); 2];
        }
        for p in 0..k {
            let o = p * ldb + j;
            // SAFETY: b holds k rows of ldb numbers, readable to j + 8 (sizes checked by gemm_nn)
            let bv = unsafe { [_mm_loadu_ps(b.as_ptr().add(o)), _mm_loadu_ps(b.as_ptr().add(o + 4))] };
            for r in 0..R {
                let av = _mm_set1_ps(a[r][p]);
                for v in 0..2 {
                    acc[r][v] = _mm_add_ps(acc[r][v], _mm_mul_ps(av, bv[v]));
                }
            }
        }
        let mut out = [[0f32; 8]; R];
        for r in 0..R {
            for v in 0..2 {
                // SAFETY: out[r] has 8 numbers
                unsafe { _mm_storeu_ps(out[r].as_mut_ptr().add(v * 4), acc[r][v]) };
            }
        }
        out
    }

    // ---------------------------------------------------------------------------------- AVX2 + FMA: 8 lanes
    #[target_feature(enable = "avx2,fma")]
    pub fn nt_avx2(m: usize, n: usize, k: usize, a: &[f32], lda: usize, b: &[f32], ldb: usize, c: &mut [f32], ldc: usize) {
        drive_nt!(nt_tile_avx2, 4, 3, m, n, k, a, lda, b, ldb, c, ldc);
    }

    #[target_feature(enable = "avx2,fma")]
    #[inline]
    fn nt_tile_avx2<const R: usize, const C: usize>(a: &[&[f32]; R], b: &[&[f32]; C], k: usize) -> [[f32; C]; R] {
        let nk = k / 8;
        let mut acc = [[_mm256_setzero_ps(); C]; R];
        for p in 0..nk {
            let o = p * 8;
            let mut av = [_mm256_setzero_ps(); R];
            for r in 0..R {
                // SAFETY: o + 8 <= k, and every row is k long
                av[r] = unsafe { _mm256_loadu_ps(a[r].as_ptr().add(o)) };
            }
            for q in 0..C {
                // SAFETY: as above
                let bv = unsafe { _mm256_loadu_ps(b[q].as_ptr().add(o)) };
                for r in 0..R {
                    acc[r][q] = _mm256_fmadd_ps(av[r], bv, acc[r][q]);
                }
            }
        }
        let mut out = [[0f32; C]; R];
        for r in 0..R {
            for q in 0..C {
                let v = acc[r][q];
                let s = _mm_add_ps(_mm256_castps256_ps128(v), _mm256_extractf128_ps::<1>(v));
                let s = _mm_add_ps(s, _mm_movehl_ps(s, s));
                let mut s = _mm_cvtss_f32(_mm_add_ss(s, _mm_shuffle_ps::<0x55>(s, s)));
                for p in nk * 8..k {
                    s = a[r][p].mul_add(b[q][p], s);
                }
                out[r][q] = s;
            }
        }
        out
    }

    #[target_feature(enable = "avx2,fma")]
    pub fn nn_avx2(job: &Nn, c: &mut [f32], ldc: usize) {
        // (6 rows x 16: 12 sums, 2 of b and the spread number in 15 of the 16 registers; 4 x 24 needed one more and
        // spilled a sum to memory every step, 21 Dec 2026)
        drive_nn!(nn_tile_avx2, 6, 16, job, c, ldc);
    }

    #[target_feature(enable = "avx2,fma")]
    #[inline]
    fn nn_tile_avx2<const R: usize>(a: &[&[f32]; R], b: &[f32], ldb: usize, j: usize, init: [f32; R]) -> [[f32; 16]; R] {
        let k = a[0].len();
        let mut acc = [[_mm256_setzero_ps(); 2]; R];
        for r in 0..R {
            acc[r] = [_mm256_set1_ps(init[r]); 2];
        }
        for p in 0..k {
            let o = p * ldb + j;
            // SAFETY: b holds k rows of ldb numbers, readable to j + 16 (sizes checked by gemm_nn)
            let bv = unsafe { [_mm256_loadu_ps(b.as_ptr().add(o)), _mm256_loadu_ps(b.as_ptr().add(o + 8))] };
            for r in 0..R {
                let av = _mm256_set1_ps(a[r][p]);
                for v in 0..2 {
                    acc[r][v] = _mm256_fmadd_ps(av, bv[v], acc[r][v]);
                }
            }
        }
        let mut out = [[0f32; 16]; R];
        for r in 0..R {
            for v in 0..2 {
                // SAFETY: out[r] has 16 numbers
                unsafe { _mm256_storeu_ps(out[r].as_mut_ptr().add(v * 8), acc[r][v]) };
            }
        }
        out
    }

    // ---------------------------------------------------------------------------------------- AVX-512: 16 lanes
    #[target_feature(enable = "avx512f,avx2,fma")]
    pub fn nt_avx512(m: usize, n: usize, k: usize, a: &[f32], lda: usize, b: &[f32], ldb: usize, c: &mut [f32], ldc: usize) {
        drive_nt!(nt_tile_avx512, 4, 4, m, n, k, a, lda, b, ldb, c, ldc);
    }

    #[target_feature(enable = "avx512f,avx2,fma")]
    #[inline]
    fn nt_tile_avx512<const R: usize, const C: usize>(a: &[&[f32]; R], b: &[&[f32]; C], k: usize) -> [[f32; C]; R] {
        let nk = k / 16;
        let mut acc = [[_mm512_setzero_ps(); C]; R];
        for p in 0..nk {
            let o = p * 16;
            let mut av = [_mm512_setzero_ps(); R];
            for r in 0..R {
                // SAFETY: o + 16 <= k, and every row is k long
                av[r] = unsafe { _mm512_loadu_ps(a[r].as_ptr().add(o)) };
            }
            for q in 0..C {
                // SAFETY: as above
                let bv = unsafe { _mm512_loadu_ps(b[q].as_ptr().add(o)) };
                for r in 0..R {
                    acc[r][q] = _mm512_fmadd_ps(av[r], bv, acc[r][q]);
                }
            }
        }
        let mut out = [[0f32; C]; R];
        for r in 0..R {
            for q in 0..C {
                let mut s = _mm512_reduce_add_ps(acc[r][q]);
                for p in nk * 16..k {
                    s = a[r][p].mul_add(b[q][p], s);
                }
                out[r][q] = s;
            }
        }
        out
    }

    #[target_feature(enable = "avx512f,avx2,fma")]
    pub fn nn_avx512(job: &Nn, c: &mut [f32], ldc: usize) {
        // (8 rows x 48: 24 sums, 3 of b and the spread number in 28 of the 32 registers)
        drive_nn!(nn_tile_avx512, 8, 48, job, c, ldc);
    }

    #[target_feature(enable = "avx512f,avx2,fma")]
    #[inline]
    fn nn_tile_avx512<const R: usize>(a: &[&[f32]; R], b: &[f32], ldb: usize, j: usize, init: [f32; R]) -> [[f32; 48]; R] {
        let k = a[0].len();
        let mut acc = [[_mm512_setzero_ps(); 3]; R];
        for r in 0..R {
            acc[r] = [_mm512_set1_ps(init[r]); 3];
        }
        for p in 0..k {
            let o = p * ldb + j;
            // SAFETY: b holds k rows of ldb numbers, readable to j + 48 (sizes checked by gemm_nn)
            let bv = unsafe { [_mm512_loadu_ps(b.as_ptr().add(o)), _mm512_loadu_ps(b.as_ptr().add(o + 16)), _mm512_loadu_ps(b.as_ptr().add(o + 32))] };
            for r in 0..R {
                let av = _mm512_set1_ps(a[r][p]);
                for v in 0..3 {
                    acc[r][v] = _mm512_fmadd_ps(av, bv[v], acc[r][v]);
                }
            }
        }
        let mut out = [[0f32; 48]; R];
        for r in 0..R {
            for v in 0..3 {
                // SAFETY: out[r] has 48 numbers
                unsafe { _mm512_storeu_ps(out[r].as_mut_ptr().add(v * 16), acc[r][v]) };
            }
        }
        out
    }
}

/// Plain loops (ARM, where NEON has 32 registers and fused multiply-add; on x86-64 for the tests, without fusing,
/// which would need a library call there).
mod generic {
    use super::{rows, Nn};

    const FUSED: bool = cfg!(target_arch = "aarch64");

    #[inline(always)]
    fn madd(a: f32, b: f32, c: f32) -> f32 {
        if FUSED { a.mul_add(b, c) } else { c + a * b }
    }

    pub fn nt(m: usize, n: usize, k: usize, a: &[f32], lda: usize, b: &[f32], ldb: usize, c: &mut [f32], ldc: usize) {
        drive_nt!(nt_tile, 4, 1, m, n, k, a, lda, b, ldb, c, ldc);
    }

    #[inline(always)]
    fn nt_tile<const R: usize, const C: usize>(a: &[&[f32]; R], b: &[&[f32]; C], k: usize) -> [[f32; C]; R] {
        const L: usize = 8;
        let nk = k / L;
        let av: [&[[f32; L]]; R] = std::array::from_fn(|r| &a[r].as_chunks::<L>().0[..nk]);
        let bv: [&[[f32; L]]; C] = std::array::from_fn(|q| &b[q].as_chunks::<L>().0[..nk]);
        let mut acc = [[[0f32; L]; C]; R];
        for p in 0..nk {
            for q in 0..C {
                let y = &bv[q][p];
                for r in 0..R {
                    let x = &av[r][p];
                    for l in 0..L {
                        acc[r][q][l] = madd(x[l], y[l], acc[r][q][l]);
                    }
                }
            }
        }
        let mut out = [[0f32; C]; R];
        for r in 0..R {
            for q in 0..C {
                let v = acc[r][q];
                let mut s = ((v[0] + v[4]) + (v[2] + v[6])) + ((v[1] + v[5]) + (v[3] + v[7]));
                for p in nk * L..k {
                    s = madd(a[r][p], b[q][p], s);
                }
                out[r][q] = s;
            }
        }
        out
    }

    pub fn nn(job: &Nn, c: &mut [f32], ldc: usize) {
        drive_nn!(nn_tile, 4, 16, job, c, ldc);
    }

    #[inline(always)]
    fn nn_tile<const R: usize>(a: &[&[f32]; R], b: &[f32], ldb: usize, j: usize, init: [f32; R]) -> [[f32; 16]; R] {
        let k = a[0].len();
        let mut acc = [[0f32; 16]; R];
        for r in 0..R {
            acc[r] = [init[r]; 16];
        }
        for p in 0..k {
            let Some(bv) = b[p * ldb + j..].first_chunk::<16>() else { break };
            for r in 0..R {
                let x = a[r][p];
                for l in 0..16 {
                    acc[r][l] = madd(x, bv[l], acc[r][l]);
                }
            }
        }
        acc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rnd(seed: &mut u64) -> f32 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((*seed >> 40) as f32 / (1u64 << 24) as f32) - 0.5
    }

    #[test]
    fn every_copy_gives_the_dot_products() {
        let mut seed = 12345u64;
        for &(m, n, k) in &[(1, 1, 1), (5, 7, 3), (4, 3, 8), (9, 13, 37), (17, 5, 256), (258, 5, 256), (64, 1, 192), (3, 2, 33), (6, 9, 400)] {
            let a: Vec<f32> = (0..m * k).map(|_| rnd(&mut seed)).collect();
            let b: Vec<f32> = (0..n * k).map(|_| rnd(&mut seed)).collect();
            for isa in Isa::all() {
                let mut c = vec![f32::NAN; m * n];
                gemm_nt(isa, m, n, k, &a, k, &b, k, &mut c, n).expect("sizes");
                for i in 0..m {
                    for j in 0..n {
                        let want: f64 = (0..k).map(|p| a[i * k + p] as f64 * b[j * k + p] as f64).sum();
                        assert!((c[i * n + j] as f64 - want).abs() < 1e-4, "{isa:?} {m}x{n}x{k}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_copy_gives_the_products_with_bias_and_relu() {
        let mut seed = 777u64;
        for &(m, n, k) in &[(1usize, 1usize, 1usize), (5, 7, 3), (4, 48, 9), (9, 13, 37), (24, 100, 216), (7, 49, 5), (128, 200, 64)] {
            let wide = n.div_ceil(NN_PAD) * NN_PAD;
            let a: Vec<f32> = (0..m * k).map(|_| rnd(&mut seed)).collect();
            let b: Vec<f32> = (0..k * wide).map(|_| rnd(&mut seed)).collect();
            let bias: Vec<f32> = (0..m).map(|_| rnd(&mut seed)).collect();
            for isa in Isa::all() {
                for (bi, relu) in [(None, false), (Some(&bias[..]), false), (Some(&bias[..]), true)] {
                    let mut c = vec![f32::NAN; m * n + 3];
                    gemm_nn(isa, m, n, k, &a, k, &b, wide, bi, relu, &mut c, n).expect("sizes");
                    for i in 0..m {
                        for j in 0..n {
                            let mut want: f64 = bi.map_or(0.0, |b| b[i] as f64) + (0..k).map(|p| a[i * k + p] as f64 * b[p * wide + j] as f64).sum::<f64>();
                            if relu {
                                want = want.max(0.0);
                            }
                            assert!((c[i * n + j] as f64 - want).abs() < 1e-4, "{isa:?} {m}x{n}x{k}");
                        }
                    }
                    assert!(c[m * n..].iter().all(|v| v.is_nan()), "{isa:?}: wrote past the end");
                }
            }
        }
    }

    #[test]
    fn sizes_that_do_not_fit_are_an_error() {
        let a = vec![0f32; 10];
        let mut c = vec![0f32; 4];
        assert!(gemm_nt(Isa::Generic, 2, 2, 6, &a, 6, &a, 6, &mut c, 2).is_err());
        // b's rows not readable to a multiple of NN_PAD
        assert!(gemm_nn(Isa::Generic, 2, 2, 2, &a, 2, &a, 2, None, false, &mut c, 2).is_err());
    }
}

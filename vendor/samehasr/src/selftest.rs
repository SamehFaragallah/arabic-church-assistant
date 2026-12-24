//! `SamehASR selftest`: every matrix-product path of this processor (and the graphics card, if any) against a plain
//! f32 reference on random weights. A wrong kernel on a new machine shows here, not in a church.

use crate::quant::{self, DType};
use crate::tensor::Weight;

fn rnd(seed: &mut u64) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    ((*seed >> 11) as f64 / (1u64 << 53) as f64) as f32 - 0.5
}

/// Returns (lines, all passed)
pub fn run(gpu: Option<&std::sync::Arc<crate::gpu::Gpu>>) -> (Vec<String>, bool) {
    let mut out = vec![];
    let mut ok = true;
    let pool = crate::cpu::pool::Pool::new(4);
    let mut seed = 0x9E3779B97F4A7C15u64;
    // (n, k, row counts): the usual shapes, then a tall one (many rows, a small weight: the front end's case)
    let cases: [(usize, usize, &[usize]); 2] = [(100, 512, &[1, 3, 4, 5, 8, 20, 37]), (40, 256, &[300])];
    for (t, (n, k, ms)) in [DType::F32, DType::F16, DType::Q8_0, DType::Q4_K, DType::Q6_K]
        .into_iter()
        .flat_map(|t| cases.iter().map(move |c| (t, *c)))
    {
        let wf: Vec<f32> = (0..n * k).map(|_| rnd(&mut seed)).collect();
        let mut bytes = Vec::new();
        for r in 0..n {
            bytes.extend_from_slice(&quant::quantize(t, &wf[r * k..(r + 1) * k]));
        }
        let w = Weight::owned(bytes, t, n, k, "selftest");
        let wd = w.to_f32();
        for &m in ms {
            let x: Vec<f32> = (0..m * k).map(|_| rnd(&mut seed)).collect();
            let mut want = vec![0f32; m * n];
            for i in 0..m {
                for j in 0..n {
                    want[i * n + j] = (0..k).map(|e| x[i * k + e] * wd[j * k + e]).sum();
                }
            }
            let mut y = vec![0f32; m * n];
            crate::cpu::pool::with_pool(&pool, || crate::cpu::matmul(&x, m, &w, None, &mut y));
            let (mut e, mut s) = (0f64, 0f64);
            for (a, b) in y.iter().zip(&want) {
                e += ((a - b) as f64).powi(2);
                s += (*b as f64).powi(2);
            }
            let rel = (e / s.max(1e-30)).sqrt();
            // (8-bit activations: about 1 %)
            let pass = rel < 0.02;
            ok &= pass;
            out.push(format!("processor {} rows {m}: relative error {rel:.1e} {}", t.name(), if pass { "ok" } else { "WRONG" }));
            #[cfg(feature = "gpu")]
            if let Some(g) = gpu {
                let mut p = g.pass();
                let xg = p.tmp(m * k);
                g.write(&xg, &x);
                let yg = p.matmul(&xg, m, &w, None);
                let y = p.run(&[&yg]).pop().unwrap();
                let (mut e, mut s) = (0f64, 0f64);
                for (a, b) in y.iter().zip(&want) {
                    e += ((a - b) as f64).powi(2);
                    s += (*b as f64).powi(2);
                }
                let rel = (e / s.max(1e-30)).sqrt();
                let pass = rel < 0.02;
                ok &= pass;
                out.push(format!("graphics card {} rows {m}: relative error {rel:.1e} {}", t.name(), if pass { "ok" } else { "WRONG" }));
            }
        }
    }
    let _ = gpu;
    (out, ok)
}

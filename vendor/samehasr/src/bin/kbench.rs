//! Matrix-product speed on random weights: SamehASR kbench [type] [m] [k] [n] [threads]
use std::time::Instant;
use samehasr::quant::{self, DType};
use samehasr::tensor::Weight;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = DType::parse(a.get(1).map(|s| s.as_str()).unwrap_or("q8_0")).unwrap();
    let m: usize = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(4);
    let k: usize = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(1024);
    let n: usize = a.get(4).and_then(|v| v.parse().ok()).unwrap_or(4096);
    let th: usize = a.get(5).and_then(|v| v.parse().ok()).unwrap_or(1);
    if std::env::var("GPU").is_ok() {
        let g = samehasr::gpu::Gpu::new(true).expect("no graphics card");
        let w = {
            let wf: Vec<f32> = (0..n * k).map(|i| ((i * 7919 % 1000) as f32 / 500.0 - 1.0) * 0.1).collect();
            let mut bytes = Vec::new();
            for r in 0..n { bytes.extend_from_slice(&quant::quantize(t, &wf[r * k..(r + 1) * k])); }
            Weight::owned(bytes, t, n, k, "bench")
        };
        let x: Vec<f32> = (0..m * k).map(|i| ((i * 31 % 97) as f32 / 97.0) - 0.5).collect();
        let reps = 50;
        for round in 0..2 {
            let mut pass = g.pass();
            let xg = pass.tmp(m * k);
            g.write(&xg, &x);
            let mut last = None;
            for _ in 0..reps { last = Some(pass.matmul(&xg, m, &w, None)); }
            let t0 = std::time::Instant::now();
            let _ = pass.run(&[last.as_ref().unwrap()]);
            let dt = t0.elapsed().as_secs_f64() / reps as f64;
            if round == 1 {
                println!("gpu {} m={m} k={k} n={n}: {:.3} ms, {:.0} GMAC/s", t.name(), dt * 1e3, (m * n * k) as f64 / dt / 1e9);
            }
        }
        return;
    }
    let pool = samehasr::cpu::pool::Pool::new(th);
    let mut seed = 12345u64;
    let mut rnd = || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; ((seed >> 11) as f64 / (1u64 << 53) as f64) as f32 - 0.5 };
    let wf: Vec<f32> = (0..n * k).map(|_| rnd()).collect();
    let x: Vec<f32> = (0..m * k).map(|_| rnd()).collect();
    let mut bytes = Vec::new();
    for r in 0..n { bytes.extend_from_slice(&quant::quantize(t, &wf[r * k..(r + 1) * k])); }
    let w = Weight::owned(bytes, t, n, k, "bench");
    let mut y = vec![0f32; m * n];
    samehasr::cpu::pool::with_pool(&pool, || samehasr::cpu::matmul(&x, m, &w, None, &mut y));
    // check against f32
    let mut err = 0f64; let mut nrm = 0f64;
    for i in 0..m.min(4) { for j in 0..n.min(64) {
        let r: f32 = (0..k).map(|e| x[i * k + e] * wf[j * k + e]).sum();
        err += ((y[i * n + j] - r) as f64).powi(2); nrm += (r as f64).powi(2);
    } }
    let reps = (2e9 / (m * n * k) as f64).max(3.0) as usize;
    let t0 = Instant::now();
    samehasr::cpu::pool::with_pool(&pool, || { for _ in 0..reps { samehasr::cpu::matmul(&x, m, &w, None, &mut y); } });
    let dt = t0.elapsed().as_secs_f64() / reps as f64;
    println!("{} m={m} k={k} n={n} threads={th}: {:.3} ms, {:.1} GMAC/s, rel err {:.2e}", t.name(), dt * 1e3, (m * n * k) as f64 / dt / 1e9, (err / nrm).sqrt());
}

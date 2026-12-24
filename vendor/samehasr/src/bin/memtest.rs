//! How much does "keeping only the weights it needs in memory" cost? Maps a model file, touches every page
//! (as one pass of the model would), then measures: the working set, the cost of a pass when the pages were
//! trimmed out of the working set (they wait in Windows' standby list), and a layer-by-layer pass that trims
//! each layer after use (the "stream the weights" pattern).
use std::time::Instant;

mod os {
    pub fn ws() -> (f64, f64, f64) {
        let (now, peak) = samehasr::mem::resident_mb();
        (now, peak, samehasr::mem::private_mb())
    }
    pub fn trim(p: *const u8, n: usize) {
        samehasr::mem::drop_pages(p, n);
    }
    pub fn prefetch(p: *const u8, n: usize) {
        samehasr::mem::prefetch(p, n);
    }
}

fn touch(m: &[u8]) -> u64 {
    let mut s = 0u64;
    let mut i = 0;
    while i < m.len() {
        s = s.wrapping_add(m[i] as u64);
        i += 4096;
    }
    std::hint::black_box(s)
}

fn main() {
    let path = std::env::args().nth(1).expect("file");
    let layers: usize = std::env::args().nth(2).map(|s| s.parse().unwrap()).unwrap_or(24);
    let f = std::fs::File::open(&path).unwrap();
    let m = unsafe { memmap2::Mmap::map(&f).unwrap() };
    let n = m.len();
    println!("file {:.1} MB, {} layers", n as f64 / 1e6, layers);
    println!("start: working set {:.1} MB, private {:.1} MB", os::ws().0, os::ws().2);
    let t = Instant::now();
    let s = touch(&m);
    println!("pass 1 (first touch): {:.1} ms  -> working set {:.1} MB (private {:.1} MB) [{}]", t.elapsed().as_secs_f64() * 1e3, os::ws().0, os::ws().2, s & 1);
    let t = Instant::now();
    std::hint::black_box(touch(&m));
    println!("pass 2 (all resident): {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
    os::trim(m.as_ptr(), n);
    println!("trimmed: working set {:.1} MB", os::ws().0);
    let t = Instant::now();
    std::hint::black_box(touch(&m));
    println!("pass 3 (pages back from the standby list, one fault each): {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    os::trim(m.as_ptr(), n);
    let t = Instant::now();
    os::prefetch(m.as_ptr(), n);
    std::hint::black_box(touch(&m));
    println!("pass 4 (prefetch whole file, then touch): {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    // layer by layer: prefetch a layer, touch it, trim it
    os::trim(m.as_ptr(), n);
    let per = n / layers;
    let mut peak = 0f64;
    let t = Instant::now();
    for l in 0..layers {
        let p = &m[l * per..((l + 1) * per).min(n)];
        os::prefetch(p.as_ptr(), p.len());
        std::hint::black_box(touch(p));
        peak = peak.max(os::ws().0);
        os::trim(p.as_ptr(), p.len());
    }
    println!("pass 5 (layer by layer, each trimmed after use): {:.1} ms, working set peak {:.1} MB", t.elapsed().as_secs_f64() * 1e3, peak);
    let t = Instant::now();
    for _ in 0..5 {
        for l in 0..layers {
            let p = &m[l * per..((l + 1) * per).min(n)];
            std::hint::black_box(touch(p));
            os::trim(p.as_ptr(), p.len());
        }
    }
    println!("pass 6 (same without prefetch, 5 rounds): {:.1} ms a round", t.elapsed().as_secs_f64() * 1e3 / 5.0);
}

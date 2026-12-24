//! A few counters to see where time goes (SAMEHASR_PROF=1 prints them).
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

pub const N: usize = 16;
static T: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
pub const NAMES: [&str; N] = ["mel", "subsample", "ff", "attn-proj", "attn", "conv", "prompt+joint-enc", "decode", "lstm", "joint",
    "enc", "dec", "sub-conv0", "sub-conv1", "sub-conv2", "sub-pw"];

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("SAMEHASR_PROF").is_ok())
}

pub struct Span(usize, Option<Instant>);
pub fn span(i: usize) -> Span {
    Span(i, if on() { Some(Instant::now()) } else { None })
}
impl Drop for Span {
    fn drop(&mut self) {
        if let Some(t) = self.1 {
            T[self.0].fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
        }
    }
}
pub fn report() -> String {
    let mut s = String::new();
    for i in 0..N {
        let v = T[i].swap(0, Ordering::Relaxed);
        if v > 0 {
            s += &format!("{}={:.1}ms ", NAMES[i], v as f64 / 1e6);
        }
    }
    s
}

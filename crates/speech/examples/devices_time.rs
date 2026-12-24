//! How long this computer takes to list its sound devices and to start its default microphone (22 Dec 2026: an old laptop
//! took longer than the engine waited). Opens the microphone for a moment and keeps nothing.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
fn main() {
    for _ in 0..3 {
        let t = Instant::now();
        let (m, s, e) = aca_speech::system::devices();
        println!("listed {} microphones and {} speakers in {} ms {e}", m.len(), s.len(), t.elapsed().as_millis());
    }
    if std::env::args().nth(1).as_deref() != Some("--open") {
        return;
    }
    let t = Instant::now();
    let host = cpal::default_host();
    let Some(d) = host.default_input_device() else { return println!("no microphone") };
    println!("the default one found after {} ms", t.elapsed().as_millis());
    let c = d.default_input_config().expect("its settings");
    println!("its settings after {} ms", t.elapsed().as_millis());
    let first = Arc::new(AtomicU64::new(0));
    let f = first.clone();
    let st = d.build_input_stream_raw(&c.config(), c.sample_format(), move |_, _| { let _ = f.compare_exchange(0, t.elapsed().as_millis() as u64, Ordering::Relaxed, Ordering::Relaxed); }, |e| println!("{e}"), None).expect("a stream");
    st.play().expect("playing");
    println!("started after {} ms", t.elapsed().as_millis());
    std::thread::sleep(Duration::from_secs(2));
    println!("its first sound came after {} ms", first.load(Ordering::Relaxed));
}

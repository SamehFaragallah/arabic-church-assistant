//! What Windows and the drivers say of this computer's microphones (22 Dec 2026): whether each one has raw sound, past
//! its driver's noise removal. `--open`: opens the default one for 3 seconds each way and prints how loud its sound was
//! and how often it stopped dead; nothing of the sound is kept. `--plays`: the same with what this computer plays.
#[cfg(not(windows))]
fn main() {}
#[cfg(windows)]
fn main() {
    use aca_speech::check::SoundCheck;
    use aca_speech::input::{FrameQueue, InputCore};
    use aca_speech::wasapi::{Pick, raw_list, run};
    use std::time::{Duration, Instant};
    let t = Instant::now();
    for (i, (_, raw)) in raw_list().iter().enumerate() {
        println!("microphone {}: raw sound: {}", i + 1, if raw.is_empty() { "its driver does not say" } else { raw });
    }
    println!("asked in {} ms", t.elapsed().as_millis());
    let what = std::env::args().nth(1).unwrap_or_default();
    if what != "--open" && what != "--plays" {
        return;
    }
    let loopback = what == "--plays";
    for raw in if loopback { vec![false] } else { vec![true, false] } {
        let q = FrameQueue::new(2000);
        let c = InputCore::new(if loopback { "loopback" } else { "mic" }, "", q.clone());
        let (c2, t) = (c.clone(), Instant::now());
        let h = std::thread::spawn(move || {
            // (the device's name stays out of what this prints)
            run(&c2, &Pick { name: None, loopback }, raw, &|m| println!("  {}", m.split_once('”').map_or(m.as_str(), |x| x.1)))
        });
        let (mut look, mut first, mut n) = (SoundCheck::default(), None, 0);
        while t.elapsed() < Duration::from_millis(6500) && !h.is_finished() {
            if let Some(f) = q.pop(Duration::from_millis(50)) {
                first.get_or_insert(t.elapsed().as_millis());
                n += 1;
                look.feed(&f);
            }
        }
        c.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        println!("asked for raw: {raw}; is raw: {}; first sound after {:?} ms; {n} pieces of 32 ms in {} ms; it ended with {:?}", c.is_raw(), first, t.elapsed().as_millis(), h.join());
        println!("  {}", look.line().unwrap_or_else(|| "too little sound to say more".into()));
    }
}

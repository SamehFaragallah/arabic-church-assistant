//! Many presentations opened and drawn small, by a few threads, with no word or name of theirs shown: how many open, what
//! is said of the others, how long it takes. The files' paths come in, a line each:
//!   ... | cargo run --profile fast -p aca-decks --example many -- <width> <slides of each> [threads]
//! SLOW=<ms>: the lines' numbers of those that take longer to open or draw. BAD=1: of those that do not open.
use std::collections::BTreeMap;
use std::io::BufRead;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn main() {
    let a: Vec<usize> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let (width, most, threads) = (a.first().copied().unwrap_or(360) as u32, a.get(1).copied().unwrap_or(3), a.get(2).copied().unwrap_or(8));
    let slow = std::env::var("SLOW").ok().and_then(|s| s.parse::<f32>().ok()).unwrap_or(f32::INFINITY);
    let bad = std::env::var_os("BAD").is_some();
    let files: Arc<Vec<String>> = Arc::new(std::io::stdin().lock().lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()).collect());
    let next = Arc::new(AtomicUsize::new(0));
    #[derive(Default)]
    struct Sums {
        said: BTreeMap<String, usize>,
        opened: usize,
        slides: usize,
        drawn: usize,
        lost: usize,
        open: Vec<f32>,
        draw: Vec<f32>,
    }
    let sums = Arc::new(Mutex::new(Sums::default()));
    let start = Instant::now();
    let all: Vec<_> = (0..threads)
        .map(|_| {
            let (files, next, sums) = (files.clone(), next.clone(), sums.clone());
            std::thread::spawn(move || {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(f) = files.get(i) else { return };
                    let t = Instant::now();
                    let d = aca_decks::Deck::open(Path::new(f.trim()));
                    let open = t.elapsed().as_secs_f32() * 1000.0;
                    let mut times = Vec::new();
                    let (mut n, mut lost) = (0, 0);
                    match &d {
                        Ok(d) => {
                            n = d.slides().len();
                            for s in 0..n.min(most) {
                                let t = Instant::now();
                                lost += d.draw(s, width).is_none() as usize;
                                times.push(t.elapsed().as_secs_f32() * 1000.0);
                            }
                        }
                        Err(_) if bad => println!("{i}: does not open"),
                        Err(_) => {}
                    }
                    if open > slow || times.iter().any(|t| *t > slow) || lost > 0 {
                        println!("{i}: open {open:.0} ms, {n} slides, {lost} not drawn, the slowest {:.0} ms", times.iter().copied().fold(0.0, f32::max));
                    }
                    let mut s = sums.lock().unwrap();
                    match d {
                        Ok(_) => s.opened += 1,
                        Err(e) => *s.said.entry(e).or_default() += 1,
                    }
                    s.slides += n;
                    s.drawn += times.len() - lost;
                    s.lost += lost;
                    s.open.push(open);
                    s.draw.extend(times);
                }
            })
        })
        .collect();
    all.into_iter().for_each(|t| t.join().unwrap());
    let mut s = sums.lock().unwrap();
    let mid = |v: &mut Vec<f32>| {
        v.sort_by(f32::total_cmp);
        let at = |p: f32| v.get(((v.len() as f32 * p) as usize).min(v.len().saturating_sub(1))).copied().unwrap_or(0.0);
        format!("half in {:.1} ms, 95 of 100 in {:.1}, the slowest {:.0}", at(0.5), at(0.95), at(1.0))
    };
    let s = &mut *s;
    println!("{} files, {} opened, {} slides; drawn {}, not drawn {}; {:.1} s", files.len(), s.opened, s.slides, s.drawn, s.lost, start.elapsed().as_secs_f32());
    println!("open: {}\ndraw at {width}: {}", mid(&mut s.open), mid(&mut s.draw));
    for (e, n) in &s.said {
        println!("{n} x {e}");
    }
}

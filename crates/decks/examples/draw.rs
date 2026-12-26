//! Presentations drawn, timed, and set against another program's pictures of the same slides.
//!   cargo run --profile fast -p aca-decks --example draw -- <out folder> <width> <file> ...
//! REF=<folder>: pictures called <file name>-001.png there are compared (mean difference, 0 to 255). MOST=<n>: slides a file. EACH=1: the time of each.
use std::path::{Path, PathBuf};
use std::time::Instant;

fn main() {
    let mut a = std::env::args_os().skip(1).map(PathBuf::from);
    let (out, width) = (a.next().expect("a folder"), a.next().and_then(|w| w.to_str()?.parse::<u32>().ok()).expect("a width"));
    let refs = std::env::var_os("REF").map(PathBuf::from);
    let most = std::env::var("MOST").ok().and_then(|m| m.parse().ok()).unwrap_or(usize::MAX);
    let _ = std::fs::create_dir_all(&out);
    let ms = |t: Instant| t.elapsed().as_secs_f32() * 1000.0;
    let (mut all, mut n) = (0.0f32, 0u32);
    for f in a {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let t = Instant::now();
        let d = match aca_decks::Deck::open(&f) {
            Ok(d) => d,
            Err(e) => {
                println!("{name}: {e}");
                continue;
            }
        };
        let opened = ms(t);
        let (mut sum, mut worst, mut diffs) = (0.0f32, 0.0f32, Vec::new());
        let k = d.slides().len().min(most);
        for i in 0..k {
            let t = Instant::now();
            let Some(p) = d.draw(i, width) else {
                println!("{name} {}: not drawn", i + 1);
                continue;
            };
            let v = ms(t);
            sum += v;
            if std::env::var_os("EACH").is_some() {
                println!("{name} {}: {v:.0} ms", i + 1);
            }
            worst = worst.max(v);
            let file = format!("{name}-{:03}.png", i + 1);
            if let Some(d) = refs.as_ref().and_then(|r| compare(&r.join(&file), &p)) {
                diffs.push(d);
            }
            if std::env::var_os("NOSAVE").is_none() {
                let _ = p.save(out.join(&file));
            }
        }
        let s = d.size();
        let diff = if diffs.is_empty() { String::new() } else { format!("; differ {}", diffs.iter().map(|d| format!("{d:.1}")).collect::<Vec<_>>().join(" ")) };
        println!("{name}: {} slides, {}x{}, open {opened:.1} ms, a slide {:.1} ms, the slowest {worst:.1}{diff}", d.slides().len(), s.0, s.1, sum / k.max(1) as f32);
        all += diffs.iter().sum::<f32>();
        n += diffs.len() as u32;
    }
    if n > 0 {
        println!("all: {:.2} over {n} slides", all / n as f32);
    }
}

fn compare(r: &Path, p: &image::RgbaImage) -> Option<f32> {
    let r = image::open(r).ok()?.into_rgba8();
    let r = if r.dimensions() == p.dimensions() { r } else { image::imageops::resize(&r, p.width(), p.height(), image::imageops::FilterType::Triangle) };
    let sum: u64 = r.pixels().zip(p.pixels()).map(|(a, b)| (0..3).map(|i| a.0[i].abs_diff(b.0[i]) as u64).sum::<u64>()).sum();
    Some(sum as f32 / (p.width() * p.height() * 3) as f32)
}

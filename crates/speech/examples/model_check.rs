//! Loads Sameh's AI Speech Model in this process and writes the first 30 s of a recording (default: the Bible
//! reading of the test sets) as one piece, then as 10-second pieces.
//!   cargo run -p aca-speech --example model_check --profile fast -- [wav] [auto|gpu|cpu]
use std::sync::Arc;

use aca_speech::model::{Device, MODEL_FILE, MODEL_NAME, Model};
use aca_speech::rules::{Decoder, transcribe};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let wav = a.get(1).cloned().unwrap_or_else(|| r"C:\Users\sameh\AppData\Local\Temp\claude\s\727860892717\scratchpad\music-compare\sets\bible.wav".into());
    let device = a.get(2).and_then(|d| Device::parse(d)).unwrap_or(Device::Auto);
    let gguf = aca_speech::engine_dir().join("models").join(MODEL_NAME).join(MODEL_FILE);
    if !gguf.is_file() || !std::path::Path::new(&wav).is_file() {
        println!("skipped: the model ({}) or the recording ({wav}) is not here", gguf.display());
        return;
    }
    let audio = match aca_speech::wav::read_16k_mono(std::path::Path::new(&wav)) {
        Ok(x) => x,
        Err(e) => {
            println!("{wav}: {e}");
            return;
        }
    };
    let t0 = std::time::Instant::now();
    let log: aca_speech::model::Logger = Arc::new(|s: &str| eprintln!("{s}"));
    let mut m = match Model::load_with_fallback(&gguf, device, None, log) {
        Ok(m) => m,
        Err(e) => {
            println!("could not load: {e}");
            return;
        }
    };
    println!("loaded in {:.2} s on the {} ({} threads), test {:.3} s", t0.elapsed().as_secs_f64(), m.describe(), m.threads, m.test_s);
    let n = audio.len().min(30 * 16000);
    let t1 = std::time::Instant::now();
    match m.decode(&audio[..n], Some("ar"), 1) {
        Ok((t, s)) => println!("30 s at once ({:.2} s): score {s:.3}\n  {t}", t1.elapsed().as_secs_f64()),
        Err(e) => println!("error: {e}"),
    }
    for k in 0..3 {
        let part = &audio[k * 160000..((k + 1) * 160000).min(n)];
        match transcribe(&mut m, part, "ar", true, false) {
            Ok(h) => println!("[{} {}ms] {}", h.lang, (h.took * 1000.0) as u64, h.text),
            Err(e) => println!("error: {e}"),
        }
    }
}

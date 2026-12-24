//! Do the two small networks give the same numbers in our own code (aca-detect, as the program runs them) as in
//! onnxruntime? The voice detector on 250 frames of real sound, the singing detector on 3 looks of 2 s.
//!   tools/low.sh cargo run -p aca-speech --example onnx_check --profile fast
use std::time::Instant;

use aca_speech::kind::SoundKind;
use aca_speech::vad::VoiceDetector;

fn main() -> Result<(), String> {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let text = std::fs::read_to_string(root.join("crates/speech/tests/data/onnx_expected.json")).map_err(|e| e.to_string())?;
    let j: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let nums = |v: &serde_json::Value| -> Vec<f32> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect()).unwrap_or_default() };
    let (audio, want) = (nums(&j["audio_16k"]), nums(&j["vad_probs"]));

    let t0 = Instant::now();
    let mut vad = VoiceDetector::load(&root.join("engine/silero_vad.onnx"))?;
    println!("voice detector loaded in {:.3} s", t0.elapsed().as_secs_f32());
    let (mut worst, t1) = (0f32, Instant::now());
    for (k, w) in want.iter().enumerate() {
        let fr = audio.get(k * 512..k * 512 + 512).ok_or("the sound is too short")?;
        worst = worst.max((vad.prob(fr)? - w).abs());
    }
    println!("voice detector: {} frames, largest difference {:.6}, {:.3} ms a frame", want.len(), worst, t1.elapsed().as_secs_f32() * 1000.0 / want.len() as f32);

    let t0 = Instant::now();
    let kind = SoundKind::load(&root.join("engine/sound_kind.onnx"))?;
    println!("singing detector loaded in {:.3} s", t0.elapsed().as_secs_f32());
    let need = 400 + 160 * 199;
    let (mut worst, t1, mut n) = (0f32, Instant::now(), 0);
    for (i, s) in j["kind_starts"].as_array().ok_or("no kind_starts")?.iter().enumerate() {
        let s = s.as_u64().ok_or("kind_starts")? as usize;
        let f = kind.features(audio.get(s..s + need).ok_or("the sound is too short")?);
        let l = kind.logits(&f[f.len() - 200..])?;
        let w = nums(&j["kind_logits"][i]);
        for q in 0..4 {
            worst = worst.max((l[q] - w.get(q).copied().unwrap_or(f32::NAN)).abs());
        }
        n += 1;
    }
    println!("singing detector: {n} looks, largest difference {worst:.6}, {:.2} ms a look (with the features)", t1.elapsed().as_secs_f32() * 1000.0 / n.max(1) as f32);
    Ok(())
}

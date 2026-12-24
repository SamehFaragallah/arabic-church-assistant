//! Time per frame (the voice detector, 31 a second) and per look (the singing detector, 2 a second) on church_cut.wav:
//! ours with each set of loops this processor has, and tract's (the library this replaced). One thread, as the program
//! runs them. Best of 3 passes.
//!   tools/low.sh cargo run --profile fast -p aca-detect --example speed --target-dir target/rel
use std::path::PathBuf;
use std::time::Instant;

use aca_detect::{Isa, Net};
use aca_speech::gain::Framer;
use aca_speech::kind::Features;
use tract_onnx::prelude::*;

fn main() -> Result<(), String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let audio = aca_speech::wav::read_16k_mono(&root.join("crates/speech/tests/data/church_cut.wav"))?;
    let frames = Framer::default().push(&audio);
    let vad_bytes = std::fs::read(root.join("engine/silero_vad.onnx")).map_err(|e| e.to_string())?;
    let kind_bytes = std::fs::read(root.join("engine/sound_kind.onnx")).map_err(|e| e.to_string())?;
    // 40 looks of 2 s, half a second apart
    let feats = Features::default();
    let need = 400 + 160 * 199;
    let looks: Vec<Vec<f32>> = (0..40)
        .map(|i| {
            let f = feats.compute(&audio[i * 8000..i * 8000 + need]);
            f[f.len() - 200..].iter().flat_map(|r| r.iter().copied()).collect()
        })
        .collect();
    let best = |f: &mut dyn FnMut()| -> f64 {
        (0..3)
            .map(|_| {
                let t = Instant::now();
                f();
                t.elapsed().as_secs_f64()
            })
            .fold(f64::INFINITY, f64::min)
    };
    let x_of = |ctx: &[f32], fr: &[f32]| -> Vec<f32> { ctx.iter().chain(fr).copied().collect() };

    for isa in [Isa::Generic, Isa::Sse2, Isa::Avx2, Isa::Avx512] {
        if !isa.available() {
            println!("{isa:?}: not on this processor");
            continue;
        }
        let t0 = Instant::now();
        let vad = Net::with_isa(&vad_bytes, &[&[1, 576], &[1, 1, 128], &[1, 1, 128]], isa)?;
        let lv = t0.elapsed().as_secs_f64();
        let t0 = Instant::now();
        let kind = Net::with_isa(&kind_bytes, &[&[1, 200, 64]], isa)?;
        let lk = t0.elapsed().as_secs_f64();
        let tv = best(&mut || {
            let (mut h, mut c, mut ctx) = (vec![0f32; 128], vec![0f32; 128], vec![0f32; 64]);
            for fr in &frames {
                let out = vad.run(&[&x_of(&ctx, fr), &h, &c]).unwrap_or_default();
                if out.len() == 3 {
                    h = out[1].clone();
                    c = out[2].clone();
                }
                ctx = fr[448..].to_vec();
            }
        });
        let tk = best(&mut || {
            for x in &looks {
                let _ = kind.run(&[x]);
            }
        });
        println!(
            "ours, {isa:?}: voice detector {:.4} ms a frame, singing detector {:.2} ms a look (loaded in {:.0} ms and {:.0} ms)",
            tv * 1000.0 / frames.len() as f64,
            tk * 1000.0 / looks.len() as f64,
            lv * 1000.0,
            lk * 1000.0
        );
    }

    let t0 = Instant::now();
    let vad = tract_onnx::onnx()
        .model_for_path(root.join("engine/silero_vad.onnx"))
        .and_then(|m| m.with_input_fact(0, f32::fact([1, 576]).into()))
        .and_then(|m| m.with_input_fact(1, f32::fact([1, 1, 128]).into()))
        .and_then(|m| m.with_input_fact(2, f32::fact([1, 1, 128]).into()))
        .and_then(|m| m.into_optimized())
        .and_then(|m| m.into_runnable())
        .map_err(|e| e.to_string())?;
    let lv = t0.elapsed().as_secs_f64();
    let t0 = Instant::now();
    let kind = tract_onnx::onnx()
        .model_for_path(root.join("engine/sound_kind.onnx"))
        .and_then(|m| m.with_input_fact(0, f32::fact([1, 200, 64]).into()))
        .and_then(|m| m.into_optimized())
        .and_then(|m| m.into_runnable())
        .map_err(|e| e.to_string())?;
    let lk = t0.elapsed().as_secs_f64();
    let zero = || Tensor::zero::<f32>(&[1, 1, 128]).unwrap_or_else(|_| tensor0(0f32));
    let tv = best(&mut || {
        let (mut h, mut c, mut ctx) = (zero(), zero(), vec![0f32; 64]);
        for fr in &frames {
            let Ok(x) = Tensor::from_shape(&[1, 576], &x_of(&ctx, fr)) else { return };
            if let Ok(out) = vad.run(tvec!(x.into(), h.clone().into(), c.clone().into())) {
                h = out[1].clone().into_tensor();
                c = out[2].clone().into_tensor();
            }
            ctx = fr[448..].to_vec();
        }
    });
    let tk = best(&mut || {
        for x in &looks {
            if let Ok(t) = Tensor::from_shape(&[1, 200, 64], x) {
                let _ = kind.run(tvec!(t.into()));
            }
        }
    });
    println!(
        "tract: voice detector {:.4} ms a frame, singing detector {:.2} ms a look (loaded in {:.0} ms and {:.0} ms)",
        tv * 1000.0 / frames.len() as f64,
        tk * 1000.0 / looks.len() as f64,
        lv * 1000.0,
        lk * 1000.0
    );
    Ok(())
}

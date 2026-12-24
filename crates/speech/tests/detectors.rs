//! The detectors and meters against the old engine's own classes on 80 s of real church sound (singing, a Bible
//! reading, singing): expected values from `tests/py/dump_detectors.py`.
#![cfg(church_recording)]
use aca_speech::gain::{AutoGain, Framer};
use aca_speech::kind::SoundKind;
use aca_speech::music::MusicMeter;
use aca_speech::segmenter::{Kind, Segmenter};
use aca_speech::vad::VoiceDetector;
use aca_speech::{FRAME, RATE};
use serde_json::Value;

fn data() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("data")
}

fn load() -> (Vec<Vec<f32>>, Value) {
    let audio = aca_speech::wav::read_16k_mono(&data().join("church_cut.wav")).expect("church_cut.wav");
    let frames = Framer::default().push(&audio);
    let j: Value = serde_json::from_str(&std::fs::read_to_string(data().join("detectors_expected.json")).expect("expected")).expect("json");
    assert_eq!(frames.len() as u64, j["frames"].as_u64().unwrap_or(0));
    (frames, j)
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

#[test]
fn voice_detector() {
    let (frames, j) = load();
    let mut vad = VoiceDetector::load(&aca_speech::engine_dir().join("silero_vad.onnx")).expect("vad");
    let mut worst = 0f64;
    for (i, fr) in frames.iter().enumerate() {
        let p = vad.prob(fr).expect("prob") as f64;
        worst = worst.max((p - f(&j["vad"][i])).abs());
    }
    println!("voice detector: {} frames, largest difference {worst:.2e}", frames.len());
    assert!(worst < 1e-3);
}

#[test]
fn segmenter_same_cuts() {
    let (frames, j) = load();
    let probs: Vec<f64> = j["pseg"].as_array().expect("pseg").iter().map(f).collect();
    for (name, mut s) in [("default", Segmenter::new(0.5, 15.0, 0.5, 1.0)), ("other", Segmenter::new(0.3, 8.0, 0.7, 0.7))] {
        let mut got: Vec<(String, u64, usize, usize, f64)> = vec![];
        let mut t = 0.0;
        for (i, fr) in frames.iter().enumerate() {
            t += FRAME as f64 / RATE as f64;
            for e in s.feed(fr, probs[i], t) {
                got.push((if e.kind == Kind::Final { "final" } else { "partial" }.into(), e.id, e.audio.len(), i, e.started));
            }
        }
        for e in s.flush() {
            got.push(("final".into(), e.id, e.audio.len(), frames.len(), e.started));
        }
        let want = j["segments"][name].as_array().expect("segments");
        assert_eq!(got.len(), want.len(), "{name}: number of pieces");
        for (g, w) in got.iter().zip(want) {
            assert_eq!((g.0.as_str(), g.1, g.2 as u64, g.3 as u64), (w[0].as_str().unwrap_or(""), w[1].as_u64().unwrap_or(0), w[2].as_u64().unwrap_or(0), w[3].as_u64().unwrap_or(0)), "{name}");
            assert!((g.4 - f(&w[4])).abs() < 1e-9, "{name}: start");
        }
        println!("segmenter {name}: {} pieces, all the same", got.len());
    }
}

#[test]
fn sound_kind() {
    let (frames, j) = load();
    let mut k = SoundKind::load(&aca_speech::engine_dir().join("sound_kind.onnx")).expect("sound kind");
    let looks = j["looks"].as_array().expect("looks");
    let mut n = 0;
    let (mut worst_l, mut worst_p) = (0f64, 0f64);
    for (i, fr) in frames.iter().enumerate() {
        if let Some(l) = k.feed(fr).expect("feed") {
            let w = &looks[n];
            assert_eq!(w[0].as_u64(), Some(i as u64), "look {n} at the same frame");
            assert_eq!(w[1].as_str(), Some(l.kind), "look {n}: the same kind");
            for q in 0..4 {
                worst_l = worst_l.max((l.logits[q] as f64 - f(&w[3][q])).abs());
                worst_p = worst_p.max((l.p[q] - f(&w[2][q])).abs());
            }
            n += 1;
        }
    }
    assert_eq!(n, looks.len());
    println!("sound kind: {n} looks, the same kinds; logits within {worst_l:.2e}, chances (3 decimals) within {worst_p:.3}");
    assert!(worst_l < 1e-3);
    assert!(worst_p <= 0.0011);
    // the features of the first look (the 2 s ending at frame 63's end)
    let need = 400 + 160 * 199;
    let end = (looks[0][0].as_u64().unwrap_or(0) as usize + 1) * FRAME;
    let all: Vec<f32> = frames.concat();
    let feats = k.features(&all[end - need..end]);
    let mut worst = 0f64;
    for (ri, r) in [0usize, 100, 199].iter().enumerate() {
        for m in 0..64 {
            worst = worst.max((feats[*r][m] as f64 - f(&j["mel_first_look"]["values"][ri][m])).abs());
        }
    }
    println!("mel features: within {worst:.2e}");
    assert!(worst < 1e-3);
}

#[test]
fn music_meter() {
    let (frames, j) = load();
    let mut m = MusicMeter::default();
    let want = j["music"].as_array().expect("music");
    let (mut t, mut at, mut n) = (0.0, -1e9, 0);
    let (mut worst_music, mut worst_s) = (0f64, 0f64);
    for (i, fr) in frames.iter().enumerate() {
        t += FRAME as f64 / RATE as f64;
        m.feed(fr, t);
        if t - at >= 0.5 {
            at = t;
            if let Some(r) = m.analyze() {
                let w = &want[n];
                assert_eq!(w[0].as_u64(), Some(i as u64));
                worst_music = worst_music.max((r.music - f(&w[1])).abs());
                let bpm = r.bpm.map(|b| aca_speech::py_round(b, 1));
                assert!(match bpm { Some(b) => (b - f(&w[3])).abs() < 0.11, None => w[3].is_null() }, "bpm at {i}: {bpm:?} {}", w[3]);
                assert!(match r.beat { Some(b) => (b - f(&w[4])).abs() < 0.002, None => w[4].is_null() }, "beat at {i}");
                worst_s = worst_s.max((aca_speech::py_round(r.strength, 2) - f(&w[5])).abs()).max((aca_speech::py_round(r.steady, 2) - f(&w[6])).abs());
                n += 1;
            }
        }
    }
    assert_eq!(n, want.len());
    let mut worst_env = 0f64;
    for (q, v) in m.env.iter().enumerate() {
        let w = f(&j["music_env"][q]);
        worst_env = worst_env.max((*v as f64 - w).abs() / w.abs().max(1.0));
    }
    println!("music meter: {n} looks, music within {worst_music:.2e}, strength/steady (2 decimals) within {worst_s:.2}, onsets within {worst_env:.2e} (relative)");
    assert!(worst_music < 1e-4);
    assert!(worst_s <= 0.0101);
    assert!(worst_env < 1e-4);
    assert!((m.t_last - f(&j["music_t_last"])).abs() < 1e-9);
}

#[test]
fn auto_gain() {
    let (frames, j) = load();
    let mut g = AutoGain::default();
    let mut worst = 0f64;
    for (i, fr) in frames.iter().enumerate() {
        let s = if i < 1250 { 0.01f32 } else { 0.25 };
        let x: Vec<f32> = fr.iter().map(|v| v * s).collect();
        let y = g.process(&x);
        let rms = (y.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / y.len() as f64).sqrt();
        let peak = y.iter().fold(0f64, |a, v| a.max(v.abs() as f64));
        let w = &j["gain"][i];
        worst = worst.max((g.gain - f(&w[0])).abs()).max((rms - f(&w[1])).abs()).max((peak - f(&w[2])).abs());
    }
    println!("auto gain: {} frames, gain, level and peak within {worst:.2e}", frames.len());
    assert!(worst < 1e-5);
}

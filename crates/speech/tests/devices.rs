//! Device names matched as the old engine matched them (audio_io.device_key / same_device, run by the old app's Python on
//! the same names: tests/py/dump_devices.py), and the resampler that brings a device's or a file's rate to 16 kHz.
use aca_speech::devices::{choose_mic, device_key, same_device};
use aca_speech::resample::{Resampler, To16k, to_16k};
use serde_json::Value;

#[test]
fn device_names_as_the_python() {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("data").join("devices_expected.json");
    let j: Value = serde_json::from_str(&std::fs::read_to_string(p).expect("expected")).expect("json");
    let names: Vec<&str> = j["names"].as_array().expect("names").iter().map(|n| n.as_str().unwrap_or("")).collect();
    for (i, n) in names.iter().enumerate() {
        assert_eq!(device_key(n), j["keys"][i].as_str().unwrap_or(""), "key of {n:?}");
        for (k, m) in names.iter().enumerate() {
            assert_eq!(same_device(n, m), j["same"][i][k].as_bool().unwrap_or(false), "{n:?} / {m:?}");
        }
    }
    // the chosen microphone found by the name Windows gives it later; the default (with a warning) when it is not there
    let mics = vec![("Microphone (2- UMC204HD 192k)".to_string(), false), ("Microphone (Realtek(R) Audio)".to_string(), true)];
    let said = std::cell::RefCell::new(vec![]);
    let warn = |m: String| said.borrow_mut().push(m);
    assert_eq!(choose_mic(&mics, "Microphone (UMC204HD 192k)", &warn), Some(("Microphone (2- UMC204HD 192k)".into(), false)));
    assert_eq!(choose_mic(&mics, "", &warn), Some(("Microphone (Realtek(R) Audio)".into(), false)));
    assert_eq!(choose_mic(&mics, "USB mic", &warn), Some(("Microphone (Realtek(R) Audio)".into(), true)));
    assert_eq!(said.borrow().len(), 1);
}

fn sine(f: f64, rate: u32, secs: f64) -> Vec<f32> {
    (0..(secs * rate as f64) as usize).map(|i| (0.5 * (2.0 * std::f64::consts::PI * f * i as f64 / rate as f64).sin()) as f32).collect()
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

#[test]
fn the_resampler_keeps_speech_and_drops_what_would_fold_back() {
    for rate in [48000u32, 44100, 22050, 8000] {
        // a 1 kHz tone keeps its place in time and its level; the file keeps its length
        let x = sine(1000.0, rate, 2.0);
        let y = to_16k(&x, rate).expect("resample");
        assert_eq!(y.len(), (x.len() as f64 * 16000.0 / rate as f64).round() as usize, "{rate}");
        // fitted as a sin + b cos: its level, its delay, and what is left (noise and distortion)
        let w = 2.0 * std::f64::consts::PI * 1000.0 / 16000.0;
        let mid = &y[800..y.len() - 800];
        let (mut a, mut b) = (0.0, 0.0);
        for (i, v) in mid.iter().enumerate() {
            let t = (i + 800) as f64 * w;
            a += *v as f64 * t.sin() * 2.0 / mid.len() as f64;
            b += *v as f64 * t.cos() * 2.0 / mid.len() as f64;
        }
        let rest = (mid.iter().enumerate().map(|(i, v)| { let t = (i + 800) as f64 * w; (*v as f64 - a * t.sin() - b * t.cos()).powi(2) }).sum::<f64>() / mid.len() as f64).sqrt();
        let (level, delay_us) = ((a * a + b * b).sqrt(), -b.atan2(a) / (2.0 * std::f64::consts::PI * 1000.0) * 1e6);
        println!("{rate} Hz -> 16 kHz: 1 kHz tone at {:.4} of its level, {delay_us:.1} µs late, the rest {:.0} dB below it", level / 0.5, db(rest / (0.5 / 2f64.sqrt())));
        assert!((level / 0.5 - 1.0).abs() < 0.01 && delay_us.abs() < 62.5 && db(rest / (0.5 / 2f64.sqrt())) < -60.0, "{rate}");
        if rate > 16000 {
            // 12 kHz (above 16 kHz's half) would fold back to 4 kHz with plain interpolation
            let y = to_16k(&sine(12000.0, rate, 1.0), rate).expect("resample");
            let rms = (y[400..y.len() - 400].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (y.len() - 800) as f64).sqrt();
            println!("{rate} Hz: a 12 kHz tone comes out {:.0} dB down", db(rms / (0.5 / 2f64.sqrt())));
            assert!(db(rms / (0.5 / 2f64.sqrt())) < -60.0, "{rate}");
        }
    }
    // a stream in pieces of any size gives what the whole did
    let x = sine(440.0, 48000, 1.0);
    let mut r = To16k::new(48000).expect("resampler");
    let mut out = vec![];
    for c in x.chunks(333) {
        r.push(c, &mut out);
    }
    r.finish(&mut out);
    assert_eq!(out, to_16k(&x, 48000).expect("whole"));
    // stereo, interleaved, for the speakers
    let mut st = Resampler::new(16000, 48000, 2).expect("stereo");
    let mut o = vec![];
    st.push(&[0.1; 3200], &mut o);
    st.finish(&mut o);
    assert_eq!(o.len(), 9600);
}

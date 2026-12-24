//! The engine on this computer's devices, for trying a microphone or "what this computer plays":
//!   speech-live --list
//!   speech-live [--input "name" | --loopback "name"] [--seconds N] [--no-model] [--record folder]
//! One JSON line per event on stdout. --no-model: only the sound's levels and the number of frames (nothing is
//! transcribed or kept): `{"ev":"level",...}` ten times a second, then `{"frames", "seconds", "expected"}`.
use std::io::Write;
use std::time::{Duration, Instant};

use aca_speech::input::{AudioHost, FrameQueue, InputSpec};
use aca_speech::system::SystemAudio;
use aca_speech::{FRAME, RATE, Speech};
use aca_speech_api::{SpeechEngine, SpeechEvent};
use serde_json::json;

fn out(v: serde_json::Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let has = |k: &str| args.iter().any(|a| a == k);
    if has("--list") {
        out(SystemAudio.list());
        return Ok(());
    }
    let seconds: f64 = get("--seconds").map(|s| s.parse().map_err(|_| format!("--seconds {s}: a number"))).transpose()?.unwrap_or(10.0);
    let spec = match (get("--input"), get("--loopback")) {
        (_, Some(n)) => json!({"kind": "loopback", "name": n}),
        (Some(n), _) => json!({"kind": "mic", "name": n}),
        _ => json!({"kind": if has("--loopback") { "loopback" } else { "mic" }, "name": ""}),
    };
    if has("--no-model") {
        // the input alone: levels and frames, in memory only
        let q = FrameQueue::new(2000);
        let emit: aca_speech::pipeline::Emit = std::sync::Arc::new(|ev| {
            if let SpeechEvent::Warn(m) = ev {
                out(json!({"ev": "warn", "message": m}));
            }
        });
        let inp = SystemAudio.open(&InputSpec::from_json(&spec), q.clone(), emit)?;
        let t0 = Instant::now();
        let (mut frames, mut acc, mut n) = (0usize, 0f64, 0usize);
        let mut first: Option<f64> = None;
        let mut next = 0.1;
        while t0.elapsed().as_secs_f64() < seconds {
            if let Some(f) = q.pop(Duration::from_millis(20)) {
                frames += 1;
                first.get_or_insert(t0.elapsed().as_secs_f64());
                acc += f.iter().map(|&x| x as f64 * x as f64).sum::<f64>() / f.len().max(1) as f64;
                n += 1;
            }
            if t0.elapsed().as_secs_f64() >= next && n > 0 {
                next += 0.1;
                let rms = (acc / n as f64).sqrt();
                out(json!({"ev": "level", "db": aca_speech::py_round(if rms > 1e-9 { 20.0 * rms.log10() } else { -100.0 }, 1)}));
                (acc, n) = (0.0, 0);
            }
        }
        let c = inp.core();
        inp.stop();
        inp.join();
        out(json!({"input": c.label(), "kind": c.kind, "error": c.error(), "frames": frames, "seconds": seconds,
                   "first_after": first.map(|f| aca_speech::py_round(f, 2)),
                   "expected_from_first": first.map(|f| ((seconds - f) * RATE as f64 / FRAME as f64).round())}));
        return Ok(());
    }
    let s = Speech::system();
    let rx = s.subscribe();
    let mut cfg = json!({});
    if let Some(r) = get("--record") {
        cfg["record"] = json!(r);
    }
    s.set_config(cfg);
    s.set_input(spec);
    s.set_listening(true);
    let t0 = Instant::now();
    while t0.elapsed().as_secs_f64() < seconds {
        let Ok(ev) = rx.recv_timeout(Duration::from_millis(100)) else { continue };
        out(match ev {
            SpeechEvent::Status(v) => json!({"ev": "status", "v": v}),
            SpeechEvent::Devices(v) => json!({"ev": "devices", "v": v}),
            SpeechEvent::Level(v) => json!({"ev": "level", "v": v}),
            SpeechEvent::Music(v) => json!({"ev": "music", "v": v}),
            SpeechEvent::Transcript(v) => json!({"ev": "transcript", "v": v}),
            SpeechEvent::Billed(v) => json!({"ev": "billed", "v": v}),
            SpeechEvent::File(v) => json!({"ev": "file", "v": v}),
            SpeechEvent::Recording(v) => json!({"ev": "recording", "v": v}),
            SpeechEvent::Warn(m) => json!({"ev": "warn", "message": m}),
            SpeechEvent::Log(m) => json!({"ev": "log", "message": m}),
        });
    }
    s.set_listening(false);
    s.stop();
    std::thread::sleep(Duration::from_millis(500));
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

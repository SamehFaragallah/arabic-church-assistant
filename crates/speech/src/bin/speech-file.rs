//! A recording through the speech engine, as `engine.py --file <wav> --fast` did: one JSON line per finished sentence
//! on stdout ({start, end, text, lang, seg, ms, score}; start and end in seconds of the recording), the engine's log on
//! stderr.
//!   speech-file <wav> [--phrases file] [--verse-phrases file] [--language auto|ar|en] [--boost 1.5]
//!               [--device auto|cpu|gpu] [--fast | --realtime] [--seg-log] [--model file.gguf]
//! --phrases: the songs' lines (listened for while singing is heard), one a line; --verse-phrases: the verses' (always).
//! --fast (the default): as fast as the model goes (the sound waits while two sentences wait for the model);
//! --realtime: one frame every 32 ms. Nothing is played on the speakers.
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use aca_speech::model::{Device, MODEL_FILE, MODEL_NAME};
use aca_speech::pipeline::{Config, Pipeline};
use aca_speech::{FRAME, RATE};
use aca_speech_api::SpeechEvent;
use serde_json::json;

fn lines(path: &str) -> Result<Vec<String>, String> {
    let t = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    Ok(t.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).take(400).collect())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let has = |k: &str| args.iter().any(|a| a == k);
    let takes_value = ["--phrases", "--verse-phrases", "--language", "--boost", "--device", "--model"];
    let mut wav = None;
    let mut i = 0;
    while i < args.len() {
        if takes_value.contains(&args[i].as_str()) {
            i += 2;
            continue;
        }
        if !args[i].starts_with("--") && wav.is_none() {
            wav = Some(args[i].clone());
        }
        i += 1;
    }
    let wav = wav.ok_or("usage: speech-file <wav> [--phrases file] [--verse-phrases file] [--language auto|ar|en] [--boost 1.5] [--device auto|cpu|gpu] [--fast | --realtime] [--seg-log]")?;
    let mut cfg = Config::default();
    if let Some(l) = get("--language") {
        if !["auto", "ar", "en"].contains(&l.as_str()) {
            return Err(format!("--language {l}: auto, ar or en"));
        }
        cfg.language = l;
    }
    if let Some(b) = get("--boost") {
        cfg.boost = Some(b.parse().map_err(|_| format!("--boost {b}: a number"))?);
    }
    if let Some(d) = get("--device") {
        cfg.device = Device::parse(&d).ok_or(format!("--device {d}: auto, cpu or gpu"))?;
    }
    cfg.seg_log = cfg.seg_log || has("--seg-log");
    cfg.auto_gain = false;
    let realtime = has("--realtime");
    let songs = get("--phrases").map(|f| lines(&f)).transpose()?.unwrap_or_default();
    let verses = get("--verse-phrases").map(|f| lines(&f)).transpose()?.unwrap_or_default();
    let audio = aca_speech::wav::read_16k_mono(&PathBuf::from(&wav)).map_err(|e| format!("{wav}: {e}"))?;
    let dir = aca_speech::engine_dir();
    let gguf = get("--model").map(PathBuf::from).unwrap_or_else(|| dir.join("models").join(MODEL_NAME).join(MODEL_FILE));

    let t0 = Instant::now();
    let (tx, rx) = channel::<SpeechEvent>();
    let printer = std::thread::spawn(move || {
        let mut n = 0usize;
        for ev in rx {
            match ev {
                SpeechEvent::Transcript(v) if v["final"] == json!(true) => {
                    let start = v["start"].as_f64().unwrap_or(0.0);
                    let end = aca_speech::py_round(start + v["dur"].as_f64().unwrap_or(0.0), 2);
                    let line = json!({"start": start, "end": end, "text": v["text"], "lang": v["lang"], "seg": v["seg"], "ms": v["ms"], "score": v["score"]});
                    let mut o = std::io::stdout().lock();
                    let _ = writeln!(o, "{line}");
                    let _ = o.flush();
                    n += 1;
                }
                SpeechEvent::Log(s) => eprintln!("{:7.2} {s}", t0.elapsed().as_secs_f64()),
                SpeechEvent::Warn(s) => eprintln!("{:7.2} warning: {s}", t0.elapsed().as_secs_f64()),
                _ => {}
            }
        }
        n
    });

    let loader: std::sync::Arc<dyn aca_speech::asr::ModelLoader> = std::sync::Arc::new(aca_speech::asr::GgufLoader(gguf));
    let mut pipe = Pipeline::new(cfg, &dir, Some(loader), aca_speech::pipeline::emit_to(tx))?;
    pipe.file_input = true;
    pipe.set_phrases(songs, verses);
    // (testing a file: the model is loaded first)
    let place = pipe.wait_ready(Duration::from_secs(180))?;
    let started = Instant::now();
    let mut frames: Vec<Vec<f32>> = audio.chunks(FRAME).map(|c| c.to_vec()).collect();
    if let Some(last) = frames.last_mut() {
        last.resize(FRAME, 0.0);
    }
    // a little silence so the last sentence is finished off (FileInput's 40 frames). (The old engine then went on
    // listening to the default microphone until it stopped itself, 0.5 to 2 s later, which closed a sentence still
    // open; here silence goes on instead, up to 10 s, while a sentence is open.)
    let silence = vec![0f32; FRAME];
    let total = frames.len();
    let mut k = 0usize;
    loop {
        let fr: &[f32] = if k < total {
            &frames[k]
        } else if k < total + 40 || (pipe.in_sentence() && k < total + 40 + 312) {
            &silence
        } else {
            break;
        };
        if realtime {
            let due = started + Duration::from_secs_f64(k as f64 * FRAME as f64 / RATE as f64);
            if let Some(w) = due.checked_duration_since(Instant::now()) {
                std::thread::sleep(w);
            }
        } else {
            // testing a file at full speed: let the model catch up
            while pipe.backlog() >= 2 {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let now = pipe.audio_t + FRAME as f64 / RATE as f64;
        pipe.push(fr, now);
        k += 1;
    }
    frames.clear();
    while !pipe.idle() {
        std::thread::sleep(Duration::from_millis(20));
    }
    let took = started.elapsed().as_secs_f64();
    drop(pipe);
    let n = printer.join().unwrap_or(0);
    eprintln!("{} sentences from {:.1} s of sound in {:.1} s on the {place}", n, audio.len() as f64 / RATE as f64, took);
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

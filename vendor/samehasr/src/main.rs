//! SamehASR: run speech models from GGUF files, as a server compatible with CrispASR's, or on files.
//!
//!   SamehASR --server -m model.gguf [-m another.gguf] [--host 127.0.0.1] [--port 8080] [--ws-port P] [-t N] [-l ar]
//!   SamehASR -m model.gguf [-l ar] [-t N] clip.wav [more.wav ...]
//!   SamehASR info -m model.gguf

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use samehasr::engine::Engine;

fn args_of(args: &[String], k: &str) -> Vec<String> {
    let mut v = vec![];
    let mut i = 0;
    while i < args.len() {
        if args[i] == k {
            if let Some(x) = args.get(i + 1) {
                v.push(x.clone());
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    v
}

fn arg(args: &[String], k: &str) -> Option<String> {
    args_of(args, k).pop()
}

fn has(args: &[String], k: &str) -> bool {
    args.iter().any(|a| a == k)
}

fn default_threads() -> usize {
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    // physical cores, roughly (two threads a core on most of these processors), at most 8
    (n / 2).clamp(1, 8)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if has(&args, "--version") || has(&args, "-V") {
        println!("SamehASR {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    #[cfg(feature = "gpu")]
    if has(&args, "--list-gpus") {
        for a in samehasr::gpu::probe::list() {
            println!("{a}");
        }
        return;
    }
    if has(&args, "--help") || has(&args, "-h") || args.len() < 2 {
        println!("{}", HELP);
        return;
    }
    if args.get(1).map(|a| a == "selftest").unwrap_or(false) {
        let g = if has(&args, "--cpu") { None } else { samehasr::gpu::Gpu::new(true) };
        println!("processor: {}", samehasr::cpu::simd::describe());
        if let Some(g) = &g {
            println!("graphics card: {}", g.describe());
        }
        let (lines, ok) = samehasr::selftest::run(g.as_ref());
        for l in lines {
            println!("{l}");
        }
        println!("{}", if ok { "all kernels agree with the reference" } else { "SOME KERNELS ARE WRONG on this machine" });
        std::process::exit(if ok { 0 } else { 1 });
    }
    if args.get(1).map(|a| a == "quantize").unwrap_or(false) {
        let (Some(i), Some(o)) = (arg(&args, "-i"), arg(&args, "-o")) else {
            eprintln!("SamehASR quantize -i in.gguf -o out.gguf (--mix nemotron-q4 | --type q4_k [--rule 'pattern=q8_0|keep' ...])");
            std::process::exit(2);
        };
        let (mut ty, mut rules) = match arg(&args, "--mix") {
            Some(m) => match samehasr::gguf_write::builtin_mix(&m) {
                Some(x) => x,
                None => {
                    eprintln!("unknown mix {m}");
                    std::process::exit(2);
                }
            },
            None => (samehasr::quant::DType::Q8_0, vec![]),
        };
        if let Some(t) = arg(&args, "--type").and_then(|t| samehasr::quant::DType::parse(&t)) {
            ty = t;
        }
        for r in args_of(&args, "--rule") {
            if let Some((p, t)) = r.split_once('=') {
                let t = if t == "keep" { None } else { samehasr::quant::DType::parse(t) };
                rules.insert(0, (p.to_string(), t));
            }
        }
        let t0 = Instant::now();
        match samehasr::gguf_write::quantize_file(std::path::Path::new(&i), std::path::Path::new(&o), ty, &rules, |s| eprintln!("{s}")) {
            Ok(()) => eprintln!("wrote {o} in {:.1} s", t0.elapsed().as_secs_f64()),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let threads: usize = arg(&args, "-t").or_else(|| arg(&args, "--threads")).and_then(|v| v.parse().ok()).unwrap_or_else(default_threads);
    // look-ahead: --right N, or CrispASR's preset variable (0: 0.32 s chunks, 1: 0.08, 2: 0.56, 3: 1.12)
    let right: usize = arg(&args, "--right").and_then(|v| v.parse().ok()).unwrap_or_else(|| {
        match std::env::var("CRISPASR_NEMOTRON_CONTEXT_PRESET").ok().and_then(|v| v.parse::<usize>().ok()) {
            Some(1) => 0,
            Some(2) => 6,
            Some(3) => 13,
            _ => 3,
        }
    });
    let tail: usize = arg(&args, "--tail-ms").and_then(|v| v.parse().ok()).unwrap_or(480);
    let lang = arg(&args, "-l").or_else(|| arg(&args, "--language")).unwrap_or_else(|| "auto".into());
    let models: Vec<PathBuf> = args_of(&args, "-m").into_iter().chain(args_of(&args, "--model")).map(PathBuf::from).collect();
    if models.is_empty() {
        eprintln!("give a model with -m model.gguf");
        std::process::exit(2);
    }
    let t0 = Instant::now();
    // the graphics card first when there is a real one (a discrete card, or an Apple chip); --device cpu|gpu|auto
    // (CrispASR's -ng / --no-gpu: the processor only)
    let device = if has(&args, "-ng") || has(&args, "--no-gpu") {
        "cpu".to_string()
    } else {
        arg(&args, "--device").or_else(|| std::env::var("SAMEHASR_DEVICE").ok()).unwrap_or_else(|| "auto".into())
    };
    let gpu = match device.as_str() {
        "cpu" => None,
        "gpu" => samehasr::gpu::Gpu::new(true),
        _ => samehasr::gpu::Gpu::new(false),
    };
    if device == "gpu" && gpu.is_none() {
        eprintln!("no graphics card found: running on the processor");
    }
    let mut loaded = vec![];
    for m in &models {
        match Engine::load(m, threads, right, tail, gpu.as_ref()) {
            Ok(l) => loaded.push(l),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    if let Some(b) = arg(&args, "--block").and_then(|v| v.parse::<usize>().ok()) {
        for l in &mut loaded {
            if let samehasr::models::Model::Rnnt(r) = &mut l.model {
                r.max_block = b.max(1);
            }
        }
    }
    let partial_ms = arg(&args, "--partials-ms").and_then(|v| v.parse().ok()).unwrap_or(0);
    let low_memory = has(&args, "--low-memory");
    let two_pass = has(&args, "--two-pass");
    let two_pass_lead = match arg(&args, "--two-pass-lead") {
        Some(v) => match samehasr::engine::parse_lead(&v) {
            Some(l) => l,
            None => {
                eprintln!("--two-pass-lead {v}: seconds (such as 2 or 1.5), or all");
                std::process::exit(2);
            }
        },
        None => samehasr::engine::two_pass_lead_default(),
    };
    let two_pass_gap = match arg(&args, "--two-pass-gap") {
        Some(v) => match samehasr::engine::parse_gap(&v) {
            Some(g) => g,
            None => {
                eprintln!("--two-pass-gap {v}: seconds (such as 5), or off");
                std::process::exit(2);
            }
        },
        None => samehasr::engine::two_pass_gap_default(),
    };
    let live_lag = match arg(&args, "--live-lag") {
        Some(v) => match samehasr::engine::parse_lag(&v) {
            Some(l) => l,
            None => {
                eprintln!("--live-lag {v}: seconds (such as 1 or 0.5), or off");
                std::process::exit(2);
            }
        },
        None => samehasr::engine::live_lag_default(),
    };
    let carry = match arg(&args, "--carry") {
        Some(v) => match samehasr::engine::parse_switch(&v) {
            Some(c) => c,
            None => {
                eprintln!("--carry {v}: on or off");
                std::process::exit(2);
            }
        },
        None => samehasr::engine::carry_default(),
    };
    // beam search and phrase boosting (beam 1 and no phrases: greedy decoding, as without them)
    let num = |k: &str| arg(&args, k).and_then(|v| v.parse::<usize>().ok());
    let beam = num("--beam").unwrap_or(1);
    let mut boost = samehasr::engine::BoostCfg::default();
    if let Some(b) = arg(&args, "--boost").and_then(|v| v.parse::<f32>().ok()) {
        boost.bonus = b.max(0.0);
    }
    if let Some(f) = arg(&args, "--boost-floor").and_then(|v| v.parse::<f32>().ok()) {
        boost.floor = f.max(0.0);
    }
    if let Some(w) = num("--boost-words") {
        boost.min_words = w;
    }
    if let Some(v) = arg(&args, "--boost-suffixes") {
        boost.suffixes = !matches!(v.as_str(), "0" | "off" | "no" | "false");
    }
    let phrases = match arg(&args, "--phrases") {
        Some(f) => match std::fs::read_to_string(&f) {
            Ok(t) => boost.build(&samehasr::engine::phrase_list(&serde_json::Value::String(t)), None),
            Err(e) => {
                eprintln!("{f}: {e}");
                std::process::exit(2);
            }
        },
        None => None,
    };
    let decode = samehasr::engine::Decode {
        beam_stream: num("--beam-stream").unwrap_or(beam).clamp(1, 32),
        beam_sentence: num("--beam-sentence").unwrap_or(beam).clamp(1, 32),
        phrases,
    };
    let engine = Arc::new(Engine { models: loaded, default_lang: lang.clone(), partial_ms, gpu, low_memory, two_pass, two_pass_lead, two_pass_gap,
                                     live_lag, carry, decode, boost });
    eprintln!("loaded in {:.2} s: {}; {}", t0.elapsed().as_secs_f64(), engine.describe(), engine.decode.describe());
    if two_pass {
        let from = if two_pass_lead.is_finite() { format!("{two_pass_lead} s before its first word") } else { "its start".into() };
        let gap = if two_pass_gap > 0.0 { format!(" (the first after its last {two_pass_gap} s with no word)") } else { String::new() };
        eprintln!("two passes: each turn's second pass reads from {from}{gap}; a turn with no word has none");
    }
    if args.get(1).map(|a| a == "detok").unwrap_or(false) {
        // (a check: token ids from the model's own tokenizer, one line each, back to text as the server writes it)
        use std::io::BufRead;
        let m = &engine.models[0];
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let ids: Vec<u32> = line.split_whitespace().filter_map(|v| v.parse().ok()).collect();
            let text = match &m.model {
                samehasr::models::Model::Rnnt(r) => r.detok(&ids),
                samehasr::models::Model::Aed(c) => c.detok(&ids),
            };
            println!("{text}");
        }
        return;
    }
    if args.get(1).map(|a| a == "info").unwrap_or(false) {
        for m in &engine.models {
            let g = &m.gguf;
            println!("{}: {} ({} tensors, {:.1} MB)", m.name, g.arch(), g.tensors.len(), g.map.len() as f64 / 1e6);
        }
        return;
    }
    if has(&args, "--server") || has(&args, "serve") {
        let host = arg(&args, "--host").unwrap_or_else(|| "127.0.0.1".into());
        let port: u16 = arg(&args, "--port").and_then(|v| v.parse().ok()).unwrap_or(8080);
        let ws_port = arg(&args, "--ws-port").and_then(|v| v.parse().ok());
        if let Err(e) = samehasr::server::serve(engine, samehasr::server::Opts { host, port, ws_port }) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    // files
    for f in args.iter().filter(|a| a.to_ascii_lowercase().ends_with(".wav")) {
        let bytes = match std::fs::read(f) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("{f}: {e}");
                continue;
            }
        };
        let (a, sr) = match samehasr::audio::read_wav(&bytes) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("{f}: {e}");
                continue;
            }
        };
        let a = samehasr::audio::resample(&a, sr, 16000);
        let m = engine.pick_offline(arg(&args, "--use").as_deref()).unwrap();
        let t = Instant::now();
        let (text, toks) = engine.transcribe(m, &a, &lang, 440, &engine.decode);
        let dt = t.elapsed().as_secs_f64();
        if samehasr::prof::on() {
            println!("  {}", samehasr::prof::report());
        }
        println!("{f}: {:.2}s audio in {:.3}s ({:.1}x), {} tokens\n  {}", a.len() as f64 / 16000.0, dt, a.len() as f64 / 16000.0 / dt, toks.len(), text);
    }
}

const HELP: &str = "SamehASR: speech models from GGUF files, with no Python

  SamehASR --server -m model.gguf [-m another.gguf] [--host 127.0.0.1] [--port 8080] [--ws-port P] [-t N] [-l ar]
  SamehASR -m model.gguf [-l ar] [-t N] clip.wav [more.wav ...]
  SamehASR info -m model.gguf

  -t N           threads for each model (default: about the number of cores, at most 8)
  -l LANG        default language (ar, en, auto, ...)
  --right N      streaming look-ahead in frames: 0, 3, 6 or 13 (0.08, 0.32, 0.56, 1.12 s chunks); default 3
  --tail-ms N    silence fed after a turn so its last word is heard (default 480)
  --partials-ms N  for a sentence model over /v1/realtime: re-read the turn every N ms of new sound
  --use NAME     which loaded model reads files (its file name or backend)
  --device D     auto (the graphics card when there is a real one), gpu, or cpu
  --low-memory   let go of the sentence model's weights after each sentence (read again from the file cache)
  --block N      most streaming chunks run together when they are waiting (default 64)
  --two-pass     with a streaming and a sentence model: live words from the first, each turn's final text from the
                 second (the streaming text kept as \"streaming_transcript\"); a turn with no streamed word keeps
                 its empty text
  --two-pass-lead S  the second pass reads a turn from S seconds before its first streamed word (default 2, or
                 SAMEHASR_TWO_PASS_LEAD; all: the whole turn)
  --two-pass-gap S   ... before the first word after the turn's last S seconds with no word written; the words before
                 keep the streaming text (default 5, or SAMEHASR_TWO_PASS_GAP; off: from the turn's first word)
  --carry on|off a live turn committed while the sound goes on (a word may still be being said) ends before its last
                 word, which begins the next turn, in the live words and the final text alike (default on, or
                 SAMEHASR_CARRY; a session can change it: session.update \"carry\")
  --beam N       beam search with N hypotheses for both models (default 1: greedy decoding, no beam search)
  --beam-stream N, --beam-sentence N   the same for one model only
  --live-lag S   live, with beam search: words written after one the likely hypotheses disagree about (a stray word
                 over music) go out at most S seconds after they were written (default 0.5; off: they wait)
  --phrases FILE phrases to boost, one a line (requests and sessions can give their own; none by default); a list
                 always runs with a beam of at least 4
  --boost B      phrase bonus per matched letter (default 0.6; 0 turns boosting off)
  --boost-floor F  only pieces within F (log-probability) of their step's best get the bonus (default: no floor)
  --boost-words N  words a match spans before its words keep their bonus (default 0: only whole phrases)
  --boost-suffixes on|off  a match may start at any word of a phrase (default off)

  SamehASR quantize -i in.gguf -o out.gguf --mix nemotron-q4 | --type q4_k [--rule 'pattern=q8_0|keep' ...]";

//! Sameh's AI Speech Model in this process, through the `samehasr` library: the port of the old engine's
//! `samehasr.py` (SamehTranscriber), which started SamehASR.exe as a server and posted each sentence to its
//! `/inference` over HTTP. Here the library is called directly with the same settings: the server's
//! `--device auto|cpu --boost-suffixes on --boost-words 3 --boost-floor 5`, and for each sentence the form fields
//! `language`, `max_tokens`, `beam` and `phrases`/`boost` as `_post` sent them. The sound is put through 16-bit
//! samples as the WAV of each request did, and the score is read from the token probabilities as they came back in the
//! JSON (rounded to 6 decimals), so the text and the score are the server's.
//!
//! The model is Cohere Transcribe 2 Nano trained further on about 1,170 hours of Arabic and English church speech
//! (v3, 21 Dec 2026), in 4 bits: 284 MB. It runs on the graphics card when there is one (Vulkan, DirectX 12 or Metal),
//! else on the processor; if the card fails, the engine loads it on the processor.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use samehasr::boost::Phrases;
use samehasr::engine::{BoostCfg, Decode, Engine};

use crate::rules::Decoder;
use crate::{RATE, fmt_g};

/// A graphics card's result further than this from the processor's is not used (a card that works: 0.02 to 0.1).
const CARD_OFF: f32 = 0.35;

pub const LABEL: &str = "Sameh's AI Speech Model";
pub const MODEL_NAME: &str = "sameh-speech-model-v3";
pub const MODEL_FILE: &str = "model-q4_k.gguf";

/// How the lines on the screen are matched (20 Dec 2026, in the AI model test copy, after the user played a hymn
/// through the speakers with its slides up: "Make it listen for all words in the song from the slides ... Maybe give it
/// a slider"): from any word of a line, kept once 3 words match, and only for pieces the model itself finds fairly
/// likely (within 5 of the best, in log-probability). Settings' slider is the strength, a letter's bonus: 1.5 by
/// default (the user, 21 Dec). Stronger pulls harder on unclear singing but writes lines that were not sung; the songs'
/// lines are used only while singing is heard (the pipeline), as a song's lines left on pulled a sermon's words
/// (5.8 -> 10.7 % at 1.5). VF_BOOST_* for tests.
pub const BOOST_DEFAULT: f64 = 1.5;
/// An answer with the lines on the screen that is less sure than this (the mean log-probability of its pieces) is asked for
/// again without them, and one that is surer by as much is taken instead (`Decoder::decode` below).
const LINES_DOUBT: f64 = 0.3;

fn boost_cfg() -> BoostCfg {
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.to_string());
    BoostCfg {
        bonus: 0.6, // (SamehASR's default; every request with lines gives its own)
        floor: env("VF_BOOST_FLOOR", "5").parse::<f32>().map(|f| f.max(0.0)).unwrap_or(5.0),
        min_words: env("VF_BOOST_WORDS", "3").parse().unwrap_or(3),
        suffixes: !matches!(env("VF_BOOST_SUFFIXES", "on").as_str(), "0" | "off" | "no" | "false"),
    }
}

/// Settings' strength (a letter's bonus), kept between 0.25 and 3.
pub fn boost_value(b: Option<f64>) -> f64 {
    match b {
        None => BOOST_DEFAULT,
        Some(x) if x.is_nan() => 3.0, // (Python's min/max with nan)
        Some(x) => x.clamp(0.25, 3.0),
    }
}

/// The model's file in its folder, or None.
pub fn model_file(model_dir: &Path) -> Option<PathBuf> {
    let p = model_dir.join(MODEL_FILE);
    p.is_file().then_some(p)
}

/// Where the model runs: "auto" (the graphics card when there is a real one: a discrete card, or an Apple chip),
/// "gpu" (integrated graphics too) or "cpu".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Auto,
    Gpu,
    Cpu,
}

impl Device {
    pub fn parse(s: &str) -> Option<Device> {
        match s {
            "auto" => Some(Device::Auto),
            "gpu" => Some(Device::Gpu),
            "cpu" => Some(Device::Cpu),
            _ => None,
        }
    }
}

pub type Logger = Arc<dyn Fn(&str) + Send + Sync>;

fn panic_text(e: Box<dyn std::any::Any + Send>) -> String {
    e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "it stopped".into())
}

/// The model, loaded. Decodes one sentence at a time (the pipeline's worker thread owns it).
pub struct Model {
    engine: Engine,
    /// 4 (q4), 8 (q8) or 16
    pub bits: u32,
    /// "gpu" or "cpu"
    pub device: &'static str,
    pub gpu_name: String,
    /// "graphics card (NVIDIA GeForce RTX 4070)" or "processor"
    pub place: String,
    pub threads: usize,
    /// the 3-second test: seconds the faster of two runs took
    pub test_s: f64,
    /// seconds of work for a second of sound, smoothed (asr.Transcriber.speed)
    pub speed: f64,
    pub label: &'static str,
    beams: usize,
    phrases: Vec<String>,
    boost: f64,
    /// a song's lines are among them (singing is heard)
    sung: bool,
    built: Option<Arc<Phrases>>,
    log: Logger,
}

impl Model {
    /// Loads the model's file on the device asked for, then the 3-second test. `threads`: None for about half the
    /// processor's threads (2 to 8). A graphics card that cannot be used is an error here: the caller loads it again
    /// with Device::Cpu (`load_with_fallback`).
    pub fn load(gguf: &Path, device: Device, threads: Option<usize>, log: Logger) -> Result<Model, String> {
        let base = gguf.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let bits = if base.contains("q4") { 4 } else if base.contains("q8") { 8 } else { 16 };
        let threads = threads.unwrap_or_else(|| (std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) / 2).clamp(2, 8));
        let gguf = gguf.to_path_buf();
        let made = catch_unwind(AssertUnwindSafe(|| -> Result<Model, String> {
            let gpu = match device {
                Device::Cpu => None,
                Device::Gpu => samehasr::gpu::Gpu::new(true),
                Device::Auto => samehasr::gpu::Gpu::new(false),
            };
            if device == Device::Gpu && gpu.is_none() {
                log("no graphics card found: running on the processor");
            }
            // (the streaming look-ahead and silence tail are SamehASR's defaults: whole sentences do not use them)
            let loaded = Engine::load(&gguf, threads, 3, 480, gpu.as_ref())?;
            let (dev, gpu_name, place) = match &gpu {
                Some(g) => ("gpu", g.name.clone(), format!("graphics card ({})", g.name)),
                None => ("cpu", String::new(), "processor".to_string()),
            };
            let engine = Engine {
                models: vec![loaded],
                default_lang: "auto".into(),
                partial_ms: 0,
                gpu,
                low_memory: false,
                two_pass: false,
                two_pass_lead: samehasr::engine::two_pass_lead_default(),
                two_pass_gap: samehasr::engine::two_pass_gap_default(),
                live_lag: samehasr::engine::live_lag_default(),
                carry: samehasr::engine::carry_default(),
                decode: Decode::default(),
                boost: boost_cfg(),
            };
            Ok(Model {
                engine,
                bits,
                device: dev,
                gpu_name,
                place,
                threads,
                test_s: 0.0,
                speed: 0.0,
                label: LABEL,
                beams: 1,
                phrases: vec![],
                boost: BOOST_DEFAULT,
                sung: false,
                built: None,
                log: log.clone(),
            })
        }))
        .map_err(panic_text)??;
        let mut m = made;
        let t0 = Instant::now();
        if let Some(d) = m.card_differs()? {
            if d > CARD_OFF {
                return Err(format!("it does not count right: {} % off the processor's result", if d.is_finite() { format!("{:.0}", d * 100.0) } else { "far".into() }));
            }
            (m.log)(&format!("The graphics card counts as the processor does ({:.1} % off, looked at in {:.1} s).", d * 100.0, t0.elapsed().as_secs_f64()));
        }
        let took = m.warm_up()?;
        m.test_s = crate::py_round(took, 3);
        (m.log)(&format!("Speech model on the {}: 3 seconds of sound took {:.2}s", m.describe(), took));
        Ok(m)
    }

    /// As engine.py `load_model`: the graphics card first (unless `force_cpu`), and when it cannot be used, the processor.
    pub fn load_with_fallback(gguf: &Path, device: Device, threads: Option<usize>, log: Logger) -> Result<Model, String> {
        if device == Device::Cpu {
            return Model::load(gguf, Device::Cpu, threads, log);
        }
        match Model::load(gguf, device, threads, log.clone()) {
            Ok(m) => Ok(m),
            Err(e) => {
                log(&format!("The graphics card could not be used ({e}); loading the model on the processor."));
                Model::load(gguf, Device::Cpu, threads, log)
            }
        }
    }

    /// The graphics card's result beside the processor's for one short sound (None: no card). On the first Mac this ran on
    /// (24 Dec 2026) the card wrote fluent nonsense: a shader that other cards read another way. No church is to find that
    /// out by itself.
    fn card_differs(&mut self) -> Result<Option<f32>, String> {
        let pool = self.engine.models[0].pool.clone();
        let samehasr::models::Model::Aed(c) = &mut self.engine.models[0].model else { return Ok(None) };
        let a = noise(RATE * 2, 7);
        catch_unwind(AssertUnwindSafe(|| samehasr::cpu::pool::with_pool(&pool, || c.gpu_differs(&a)))).map_err(panic_text)
    }

    /// The 3-second test: one run to warm up, then the faster of two timed ones. (Since 3.4.27. On 12 Dec 2026 an
    /// i5-5300U laptop's first test, just after the model had downloaded, took 0.83 s, just over the 0.8 s Automatic
    /// allows, and at its next start 0.55 s: the PC was still busy with the new files.)
    fn warm_up(&mut self) -> Result<f64, String> {
        let a = noise(RATE * 3, 1);
        self.decode_raw(&a, Some("ar"), 1)?;
        let mut best = f64::INFINITY;
        for _ in 0..2 {
            let t0 = Instant::now();
            self.decode_raw(&a, Some("ar"), 1)?;
            best = best.min(t0.elapsed().as_secs_f64());
        }
        Ok(best)
    }

    pub fn describe(&self) -> String {
        format!("{} (SamehASR, {}-bit)", self.place, self.bits)
    }

    /// The lines to listen out for ([] for none), how strongly (a letter's bonus; None: as before), and the beam for
    /// each sentence's final text (1: greedy; SamehASR uses a beam of 4 at least while there are lines), from the next
    /// sentence on.
    pub fn set_decoding(&mut self, beam: usize, phrases: &[String], boost: Option<f64>) {
        let beams = beam.clamp(1, 8);
        let phrases: Vec<String> = phrases.iter().filter(|p| !crate::py_strip(p).is_empty()).cloned().collect();
        let boost = boost_value(Some(boost.unwrap_or(self.boost)));
        if beams != self.beams || phrases != self.phrases || boost != self.boost {
            (self.log)(&format!(
                "SamehASR: {}{}.",
                if beams > 1 { format!("beam search {beams}, ") } else { String::new() },
                if phrases.is_empty() { "no lines to listen out for".to_string() } else { format!("listening out for {} lines at {}", phrases.len(), fmt_g(boost)) }
            ));
        }
        if phrases != self.phrases || boost != self.boost {
            self.built = None;
        }
        self.beams = beams;
        self.phrases = phrases;
        self.boost = boost;
    }

    /// Whether a song's lines are among those of `set_decoding` (it is singing that is heard).
    pub fn set_sung(&mut self, sung: bool) {
        self.sung = sung;
    }

    pub fn phrases(&self) -> &[String] {
        &self.phrases
    }

    /// One sentence: the model's text and how sure it is (the mean log-probability of its pieces). lang: Some("ar"),
    /// Some("en"), or None (the model finds the language itself).
    pub fn decode_raw(&mut self, audio: &[f32], lang: Option<&str>, beams: usize) -> Result<(String, f64), String> {
        // (the request's WAV: 16-bit samples)
        let pcm: Vec<f32> = audio.iter().map(|&x| ((x * 32768.0f32).clamp(-32768.0, 32767.0) as i16) as f32 / 32768.0).collect();
        let max_new = (440f64).min(audio.len() as f64 / RATE as f64 * 12.0 + 16.0) as usize;
        let mut d = Decode::default();
        if beams > 1 {
            d.beam_stream = beams.clamp(1, 32);
            d.beam_sentence = beams.clamp(1, 32);
        }
        if !self.phrases.is_empty() {
            if self.built.is_none() {
                // (the boost went as f"{boost:g}" and was read as an f32)
                let bonus = fmt_g(self.boost).parse::<f32>().ok();
                self.built = self.engine.boost.build(&self.phrases, bonus);
            }
            d.phrases = self.built.clone();
        }
        let lang = lang.unwrap_or("auto");
        let engine = &self.engine;
        let (text, toks) = catch_unwind(AssertUnwindSafe(|| engine.transcribe(&engine.models[0], &pcm, lang, max_new.max(1), &d))).map_err(panic_text)?;
        let text = crate::py_strip(&text).to_string();
        let mut lps: Vec<f64> = vec![];
        for (t, p) in &toks {
            if t.starts_with("<|") && t.ends_with("|>") {
                continue;
            }
            // (as the server's JSON gave it: rounded to 6 decimals, an f32 written out and read back)
            let r = (*p * 1e6f32).round() / 1e6f32;
            if !r.is_finite() {
                continue; // (null in the JSON: skipped)
            }
            let p64: f64 = r.to_string().parse().unwrap_or(r as f64);
            lps.push(p64.max(1e-12).ln());
        }
        let score = if lps.is_empty() {
            if text.is_empty() { -9.0 } else { 0.0 }
        } else {
            let mut s = 0.0;
            for v in &lps {
                s += v;
            }
            s / lps.len() as f64
        };
        Ok((text, score))
    }
}

impl Decoder for Model {
    /// (A verse's lines stay on for ten minutes, and a sentence that has nothing to do with them was sometimes pulled into
    /// their words, up to a whole answer of them again and again: with the wrong verse on the screen 19.4 % word errors
    /// instead of 13.8 % over 391 sentences of services, sermons and English, 24 Dec 2026. The model says so itself: it is
    /// not sure of such an answer. It is then asked without the lines, and that answer is taken when it is clearly surer:
    /// 14.4 %, and Bible readings with their own verse on the screen 4.9 % instead of 5.8 %. Not while singing: a song's
    /// lines are right where the model alone is not sure either.)
    fn decode(&mut self, audio: &[f32], lang: Option<&str>, beams: usize) -> Result<(String, f64), String> {
        let (text, score) = self.decode_raw(audio, lang, beams)?;
        if self.phrases.is_empty() || self.sung || score > -LINES_DOUBT {
            return Ok((text, score));
        }
        let (lines, built) = (std::mem::take(&mut self.phrases), self.built.take());
        let alone = self.decode_raw(audio, lang, beams);
        (self.phrases, self.built) = (lines, built);
        Ok(match alone {
            Ok((t, s)) if s > score + LINES_DOUBT => {
                (self.log)(&format!("The lines on the screen had pulled a sentence out of shape: taken without them (sure {s:.2}, with them {score:.2})."));
                (t, s)
            }
            _ => (text, score),
        })
    }
    fn beams(&self) -> usize {
        self.beams
    }
    fn speed_mut(&mut self) -> &mut f64 {
        &mut self.speed
    }
}

/// Gaussian noise at 0.01 (the warm-up's sound; any seed does).
fn noise(n: usize, seed: u64) -> Vec<f32> {
    let mut s = seed.wrapping_mul(0x9E3779B97F4A7C15) | 1;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        ((s >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    };
    (0..n)
        .map(|_| {
            let (u, v) = (next(), next());
            ((-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos() * 0.01) as f32
        })
        .collect()
}

//! The computer's own sound devices and sound files. A microphone or "what this computer plays" (Windows only) is opened
//! on the input's own thread, at the device's own rate and channels, and turned into 16 kHz mono frames
//! (`resample::To16k`). On Windows our own code reads it (`wasapi`); on a Mac, and where that could not open it, cpal
//! does (Core Audio, WASAPI; a cpal stream stays on the thread that made it, and an input stream on a speaker is
//! WASAPI's loopback): a panic in its callback is caught and becomes the input's error, and the engine opens it again.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use aca_speech_api::SpeechEvent;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde_json::Value;

use crate::devices::{DEFAULT_MIC_LABEL, choose_mic, list_json};
use crate::gain::Framer;
use crate::input::{AudioHost, FileInput, FrameQueue, Input, InputCore, InputSpec, SoundSource, ThreadInput};
use crate::pipeline::Emit;
use crate::resample::To16k;
use crate::{FRAME, RATE, wall};

/// Opens a sound file for reading.
pub fn open_sound(path: &Path) -> Result<Box<dyn SoundSource>, String> {
    crate::decode::open(path)
}

/// (name, is the default) of the microphones and the speakers; "" or why they could not be read.
pub fn devices() -> (Vec<(String, bool)>, Vec<(String, bool)>, String) {
    // (Windows' own list, names only: cpal's opens every device and asks it about every format, half a second on a fast
    // PC and several on an old laptop, every 2 seconds: 22 Dec 2026)
    #[cfg(windows)]
    match catch_unwind(crate::wasapi::list) {
        Ok(Ok((mics, speakers))) => return (mics, speakers, String::new()),
        Ok(Err(_)) | Err(_) => {}
    }
    // (and a Mac's: mac.rs says why. Its own sound can't be listened to without extra software: no speakers)
    #[cfg(target_os = "macos")]
    match catch_unwind(crate::mac::microphones) {
        Ok(Ok(mics)) => return (mics, vec![], String::new()),
        Ok(Err(_)) | Err(_) => {}
    }
    let r = catch_unwind(|| {
        let host = cpal::default_host();
        let mut err = String::new();
        let dmic = host.default_input_device().and_then(|d| d.name().ok()).unwrap_or_default();
        let mics: Vec<(String, bool)> = match host.input_devices() {
            Ok(it) => it.filter_map(|d| d.name().ok()).map(|n| (n.clone(), n == dmic)).collect(),
            Err(e) => {
                err = e.to_string();
                vec![]
            }
        };
        // (a Mac: its own sound can't be listened to without extra software)
        let speakers: Vec<(String, bool)> = if cfg!(target_os = "macos") {
            vec![]
        } else {
            let dspk = host.default_output_device().and_then(|d| d.name().ok()).unwrap_or_default();
            match host.output_devices() {
                Ok(it) => it.filter_map(|d| d.name().ok()).map(|n| (n.clone(), n == dspk)).collect(),
                Err(e) => {
                    if err.is_empty() {
                        err = e.to_string();
                    }
                    vec![]
                }
            }
        };
        (mics, speakers, err)
    });
    r.unwrap_or_else(|e| (vec![], vec![], crate::pipeline::panic_text(e)))
}

#[derive(Default)]
pub struct SystemAudio;

impl AudioHost for SystemAudio {
    fn list(&self) -> Value {
        let (mics, speakers, err) = devices();
        list_json(&mics, &speakers, &err)
    }
    fn open(&self, spec: &InputSpec, q: Arc<FrameQueue>, emit: Emit) -> Result<Box<dyn Input>, String> {
        match spec.kind.as_str() {
            "file" => Ok(Box::new(FileInput::start(spec, q, emit, open_sound, Some(crate::play::opener()))?)),
            "loopback" if cfg!(target_os = "macos") => Err("A Mac cannot listen to its own sound without extra software.".into()),
            kind => {
                let loopback = kind == "loopback";
                let core = InputCore::new(if loopback { "loopback" } else { "mic" }, "", q);
                let (name, raw) = (spec.name.clone(), spec.raw);
                Ok(Box::new(ThreadInput::spawn(core, move |c| run_live(c, &name, loopback, raw, emit))?))
            }
        }
    }
}

/// The microphone (`input`) or speaker of this name (only the one of that name is asked whether it is one).
fn find(host: &cpal::Host, name: &str, input: bool) -> Option<cpal::Device> {
    host.devices().ok()?.filter(|d| d.name().is_ok_and(|n| n == name)).find(|d| if input { d.default_input_config().is_ok() } else { d.default_output_config().is_ok() })
}

/// Which device to open: Some(name), or None for the default one; and what the operator is told it is.
#[cfg(windows)]
fn pick(c: &Arc<InputCore>, name: &str, loopback: bool, emit: &Emit) -> Result<(crate::wasapi::Pick, String), String> {
    let name = crate::py_strip(name);
    let (mics, speakers, err) = if name.is_empty() { Default::default() } else { devices() };
    if loopback {
        // a speaker = everything this computer plays
        let names: Vec<String> = speakers.into_iter().map(|s| s.0).collect();
        let found = crate::devices::find_device(&names, name).map(|i| names[i].clone());
        return Ok((crate::wasapi::Pick { name: found.clone(), loopback }, found.unwrap_or_default()));
    }
    let default = (crate::wasapi::Pick { name: None, loopback }, DEFAULT_MIC_LABEL.to_string());
    if name.is_empty() {
        return Ok(default);
    }
    let Some((dev, fallback)) = choose_mic(&mics, name, &|m| emit(SpeechEvent::Warn(m))) else { return Err(if err.is_empty() { "no microphone".into() } else { err }) };
    c.fallback.store(fallback, std::sync::atomic::Ordering::Relaxed);
    Ok(if fallback { default } else { (crate::wasapi::Pick { name: Some(dev.clone()), loopback }, dev) })
}

fn run_live(c: &Arc<InputCore>, name: &str, loopback: bool, _raw: bool, emit: Emit) -> Result<(), String> {
    c.opening();
    #[cfg(windows)]
    {
        use crate::wasapi::{Stop, run};
        let (what, label) = pick(c, name, loopback, &emit)?;
        *crate::lock(&c.label) = label;
        let log = |m: String| emit(SpeechEvent::Log(m));
        match run(c, &what, _raw, &log) {
            Ok(()) => return Ok(()),
            Err(Stop::Stopped(e)) => return Err(e),
            Err(Stop::NotOpened(e)) => log(format!("The input could not be opened our own way ({e}): the other way is tried.")),
        }
        c.set_raw(false);
    }
    #[cfg(target_os = "macos")]
    if !loopback {
        crate::mac::may_hear(&|| c.stopped(), &|m| emit(SpeechEvent::Log(m.into())))?;
    }
    let host = cpal::default_host();
    let dev = if loopback {
        // a speaker = everything this computer plays
        let names: Vec<String> = if name.is_empty() { vec![] } else { devices().1.into_iter().map(|s| s.0).collect() };
        let pick = crate::devices::find_device(&names, name).map(|i| names[i].clone());
        let dev = pick.and_then(|n| find(&host, &n, false)).or_else(|| host.default_output_device());
        dev.ok_or("no speakers to listen to")?
    } else if crate::py_strip(name).is_empty() {
        // (the default one: nothing to look for in the list)
        host.default_input_device().ok_or("no microphone")?
    } else {
        let (mics, _, err) = devices();
        let e = emit.clone();
        let chosen = choose_mic(&mics, name, &|m| e(SpeechEvent::Warn(m)));
        let Some((dev_name, fallback)) = chosen else { return Err(if err.is_empty() { "no microphone".into() } else { err }) };
        c.fallback.store(fallback, std::sync::atomic::Ordering::Relaxed);
        let dev = if fallback { host.default_input_device() } else { find(&host, &dev_name, true) };
        dev.ok_or("the microphone could not be found")?
    };
    let label = if !loopback && (crate::py_strip(name).is_empty() || c.fallback.load(std::sync::atomic::Ordering::Relaxed)) {
        DEFAULT_MIC_LABEL.to_string()
    } else {
        dev.name().unwrap_or_default()
    };
    *crate::lock(&c.label) = label;
    let sc = if loopback { dev.default_output_config() } else { dev.default_input_config() }.map_err(|e| e.to_string())?;
    let (rate, ch, fmt) = (sc.sample_rate().0, sc.channels().max(1) as usize, sc.sample_format());
    let mut rs = To16k::new(rate)?;
    let mut framer = Framer::default();
    let (cc, ce) = (c.clone(), c.clone());
    let mut buf = Vec::new();
    // when the device last gave sound
    let real = Arc::new(std::sync::atomic::AtomicU64::new(0f64.to_bits()));
    let real2 = real.clone();
    let data = move |d: &cpal::Data, _: &cpal::InputCallbackInfo| {
        let r = catch_unwind(AssertUnwindSafe(|| {
            use cpal::SampleFormat as F;
            let x: Vec<f32> = match fmt {
                F::F32 => d.as_slice::<f32>().map(|s| s.to_vec()),
                F::I16 => d.as_slice::<i16>().map(|s| s.iter().map(|v| *v as f32 / 32768.0).collect()),
                F::U16 => d.as_slice::<u16>().map(|s| s.iter().map(|v| (*v as f32 - 32768.0) / 32768.0).collect()),
                F::I32 => d.as_slice::<i32>().map(|s| s.iter().map(|v| *v as f32 / 2147483648.0).collect()),
                _ => None,
            }
            .unwrap_or_default();
            let mono: Vec<f32> = if ch == 1 { x } else { x.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32).collect() };
            buf.clear();
            rs.push(&mono, &mut buf);
            cc.put(framer.push(&buf));
            real2.store(wall().to_bits(), std::sync::atomic::Ordering::Relaxed);
        }));
        if let Err(e) = r {
            cc.set_error(&format!("the sound driver's data could not be read ({})", crate::pipeline::panic_text(e)));
        }
    };
    let err = move |e: cpal::StreamError| ce.set_error(&e.to_string());
    let stream = dev.build_input_stream_raw(&sc.config(), fmt, data, err, None).map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    c.open_now();
    // (Windows gives "what this computer plays" only while something plays: the silence in between is made here, so
    // the engine is fed and does not take the quiet for a stopped input)
    let mut covered = wall();
    while !c.stopped() && c.error().is_empty() {
        std::thread::sleep(Duration::from_millis(50));
        if loopback {
            let now = wall();
            covered = covered.max(f64::from_bits(real.load(std::sync::atomic::Ordering::Relaxed)));
            if now - covered > 0.25 {
                let n = ((now - covered) * RATE as f64 / FRAME as f64) as usize;
                c.put(vec![vec![0f32; FRAME]; n]);
                covered += n as f64 * FRAME as f64 / RATE as f64;
            }
        }
    }
    drop(stream);
    Ok(())
}

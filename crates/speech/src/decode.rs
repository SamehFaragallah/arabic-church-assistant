//! Sound files: test recordings and phones' spoken commands. WAV through hound (16-bit = x / 32768, as PyAV gave it:
//! stage A's numbers); MP3, M4A/AAC, FLAC, Ogg Vorbis, and WAV that hound does not read, through symphonia (pure Rust);
//! Opus in Ogg or WebM (what phones' browsers record: Chrome WebM, Firefox Ogg; Safari M4A) demuxed by symphonia and
//! decoded by libopus (`opus.rs`), the pre-skip taken off.
use std::fs::File;
use std::path::Path;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, CODEC_TYPE_OPUS, DecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::{Time, TimeBase};

use crate::input::{SoundSource, WavSource};

enum Dec {
    Sym(Box<dyn symphonia::core::codecs::Decoder>),
    Opus(crate::opus::Decoder),
}

/// Any sound file symphonia reads.
pub struct SymphoniaSource {
    format: Box<dyn FormatReader>,
    dec: Dec,
    track: u32,
    rate: u32,
    channels: usize,
    duration: f64,
    tb: Option<TimeBase>,
    /// samples still to drop at the start (Opus's pre-skip)
    skip: usize,
    pre_skip: usize,
    /// seconds read so far (when packets carry no time)
    t: f64,
    /// the first piece, read when the file was opened: what the sound really is, its rate and channels
    first: Option<(f64, Vec<f32>)>,
}

fn err(e: SymError) -> String {
    e.to_string()
}

impl SymphoniaSource {
    pub fn open(path: &Path) -> Result<Box<dyn SoundSource>, String> {
        let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        // (an operator reads these: a test recording that will not play, or a phone's recording)
        if file.metadata().is_ok_and(|m| m.len() == 0) {
            return Err("That file is empty: there is no sound in it.".into());
        }
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let probed = symphonia::default::get_probe()
            .format(&hint, mss, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
            .map_err(|e| match e {
                symphonia::core::errors::Error::Unsupported(_) => {
                    "That is not a sound file this app can play (it plays WAV, MP3, M4A, FLAC, Ogg and WebM).".to_string()
                }
                e => format!("That sound file could not be read ({e})."),
            })?;
        let format = probed.format;
        let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or("That file has no sound in it.")?;
        let p = track.codec_params.clone();
        let id = track.id;
        let (dec, rate, channels, pre_skip) = if p.codec == CODEC_TYPE_OPUS {
            // OpusHead: channels at 9, pre-skip at 10-11 (RFC 7845)
            let head = p.extra_data.as_deref().filter(|h| h.len() >= 12 && h.starts_with(b"OpusHead"));
            let ch = head.map(|h| h[9] as usize).or(p.channels.map(|c| c.count())).unwrap_or(1).clamp(1, 2);
            let pre = head.map(|h| u16::from_le_bytes([h[10], h[11]]) as usize).or(p.delay.map(|d| d as usize)).unwrap_or(312);
            (Dec::Opus(crate::opus::Decoder::new(48000, ch)?), 48000, ch, pre)
        } else {
            let d = symphonia::default::get_codecs().make(&p, &DecoderOptions::default()).map_err(|e| format!("not a sound this reads ({e})"))?;
            (Dec::Sym(d), p.sample_rate.unwrap_or(0), p.channels.map(|c| c.count()).unwrap_or(0), 0)
        };
        let duration = match (p.n_frames, p.time_base) {
            (Some(n), Some(tb)) => {
                let t = tb.calc_time(n);
                t.seconds as f64 + t.frac
            }
            (Some(n), None) if rate > 0 => n as f64 / rate as f64,
            _ => 0.0,
        };
        let mut s = SymphoniaSource { format, dec, track: id, rate, channels, duration, tb: p.time_base, skip: pre_skip, pre_skip, t: 0.0, first: None };
        // An M4A or an MP4 does not say how many channels it has, and a livestream's HE-AAC is half the rate it says (its other
        // half is made up by players that know how): the first piece tells. (26 Dec 2026: every iPhone recording was "no sound in
        // it" here since 4.0.0, and Facebook's sound would have been twice as fast.)
        s.first = s.read()?;
        Ok(Box::new(s))
    }
    /// The next piece of the file.
    fn read(&mut self) -> Result<Option<(f64, Vec<f32>)>, String> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
                Err(SymError::ResetRequired) => return Ok(None),
                Err(e) => return Err(err(e)),
            };
            if packet.track_id() != self.track {
                continue;
            }
            let t = self.tb.map(|tb| tb.calc_time(packet.ts())).map(|t| t.seconds as f64 + t.frac).unwrap_or(self.t);
            let mut x: Vec<f32> = match &mut self.dec {
                Dec::Opus(d) => match d.decode(&packet.data) {
                    Ok(x) => x,
                    Err(_) => continue, // (a damaged packet: the next one)
                },
                Dec::Sym(d) => match d.decode(&packet) {
                    Ok(buf) => {
                        let spec = *buf.spec();
                        (self.rate, self.channels) = (spec.rate, spec.channels.count());
                        let mut sb = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
                        sb.copy_interleaved_ref(buf);
                        sb.samples().to_vec()
                    }
                    Err(SymError::DecodeError(_)) => continue,
                    Err(e) => return Err(err(e)),
                },
            };
            let ch = self.channels.max(1);
            if self.skip > 0 {
                let n = (self.skip * ch).min(x.len());
                x.drain(..n);
                self.skip -= n / ch;
            }
            self.t = t + x.len() as f64 / ch as f64 / self.rate.max(1) as f64;
            if x.is_empty() {
                continue;
            }
            return Ok(Some((t, x)));
        }
    }
}

impl SoundSource for SymphoniaSource {
    fn rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> usize {
        self.channels
    }
    fn duration(&self) -> f64 {
        self.duration
    }
    fn next(&mut self) -> Result<Option<(f64, Vec<f32>)>, String> {
        if let Some(x) = self.first.take() {
            return Ok(Some(x));
        }
        self.read()
    }
    fn seek(&mut self, t: f64) -> Result<f64, String> {
        let to = SeekTo::Time { time: Time::from(t.max(0.0)), track_id: Some(self.track) };
        self.first = None;
        let s = self.format.seek(SeekMode::Accurate, to).map_err(err)?;
        match &mut self.dec {
            Dec::Sym(d) => d.reset(),
            Dec::Opus(d) => *d = crate::opus::Decoder::new(48000, d.channels())?,
        }
        if s.actual_ts == 0 {
            self.skip = self.pre_skip;
        }
        let at = self.tb.map(|tb| tb.calc_time(s.actual_ts)).map(|t| t.seconds as f64 + t.frac).unwrap_or(t);
        self.t = at;
        Ok(at)
    }
}

/// Opens a sound file: WAV with hound when it can, everything else with symphonia.
pub fn open(path: &Path) -> Result<Box<dyn SoundSource>, String> {
    let wav = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    if wav {
        if let Ok(s) = WavSource::open(path) {
            return Ok(s);
        }
    }
    SymphoniaSource::open(path)
}

/// The whole file, 16 kHz mono (channels averaged).
pub fn read_16k_mono(path: &Path) -> Result<Vec<f32>, String> {
    let wav = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    if wav {
        if let Ok(x) = crate::wav::read_16k_mono(path) {
            return Ok(x);
        }
    }
    let mut src = SymphoniaSource::open(path)?;
    let mut mono = Vec::new();
    while let Some((_, x)) = src.next()? {
        let ch = src.channels().max(1);
        mono.extend(x.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32));
    }
    if src.rate() == 0 {
        return Err("That file has no sound in it.".into());
    }
    crate::resample::to_16k(&mono, src.rate())
}

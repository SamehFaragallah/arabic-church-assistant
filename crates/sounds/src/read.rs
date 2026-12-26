//! A sound file read from any place in it, each frame at its exact place: what the wave's picture shows, where a sound is
//! trimmed and what is heard are the same frames. (crates/speech's `decode` reads test recordings; it is right to about a
//! tenth of a second after a jump, which is enough there.)
//!
//! - `Reader`: the frames (left, right) at the file's own rate, from the frame asked for. What an encoder puts before the
//!   sound is taken off: Opus's pre-skip, an MP3's LAME delay, an M4A's edit list.
//! - `Stream`: the same at the mixer's rate, `RATE`.
use crate::mp4;
use aca_speech::opus;
use aca_speech::resample::Resampler;
use std::fs::File;
use std::path::{Path, PathBuf};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_AAC, CODEC_TYPE_NULL, CODEC_TYPE_OPUS, CodecParameters, Decoder, DecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// The rate the mixer works at (most speakers' own).
pub const RATE: u32 = 48_000;

/// What the operator is told of a file this cannot read (one line).
pub const NOT_A_SOUND: &str = "That is not a sound this app can read. It reads MP3, M4A, WAV, FLAC, OGG and video files.";
pub const NO_SOUND: &str = "There is no sound in that file.";
pub const OTHER_KIND: &str = "The sound in that file is of a kind this app cannot read.";

enum Dec {
    Sym(Box<dyn Decoder>),
    Opus(opus::Decoder),
}

/// A file taken apart by its container: the packets of its sound.
pub(crate) struct Packets {
    pub format: Box<dyn FormatReader>,
    pub track: u32,
    pub params: CodecParameters,
    /// it holds other tracks too (a video), or is a container only videos and browsers' recordings come in
    pub video: bool,
}
impl Packets {
    pub fn open(path: &Path) -> Result<Packets, String> {
        let file = File::open(path).map_err(crate::why)?;
        if file.metadata().is_ok_and(|m| m.len() == 0) {
            return Err(NO_SOUND.into());
        }
        let mut hint = Hint::new();
        if let Some(e) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(e);
        }
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let probed = symphonia::default::get_probe()
            .format(&hint, mss, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
            .map_err(|_| NOT_A_SOUND.to_string())?;
        let format = probed.format;
        // (sound of a kind symphonia has no name for is there all the same)
        let other = || if format.tracks().iter().any(|t| t.codec_params.sample_rate.is_some()) || mp4::has_sound(path) { OTHER_KIND } else { NO_SOUND };
        let t = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or_else(other)?;
        let (track, params) = (t.id, t.codec_params.clone());
        let video = format.tracks().len() > 1;
        Ok(Packets { format, track, params, video })
    }
    /// The next packet of the sound, None at the end.
    pub fn next(&mut self) -> Result<Option<symphonia::core::formats::Packet>, String> {
        loop {
            match self.format.next_packet() {
                Ok(p) if p.track_id() == self.track => return Ok(Some(p)),
                Ok(_) => {}
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
                Err(Error::ResetRequired) => return Ok(None),
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

pub struct Reader {
    path: PathBuf,
    p: Packets,
    dec: Dec,
    ch: usize,
    /// frames in a second
    pub rate: u32,
    /// frames in the packets' own time before the sound begins
    lead: u64,
    /// the sound's length in frames, as the file says it (0: it does not)
    pub len: u64,
    /// the next frame `next` gives (what is decoded before it is left out)
    at: u64,
    /// where the next packet's frames go: straight after the last one's (a container's clock may be coarser than a frame)
    goes_on: Option<i64>,
    /// `len` is where the sound ends to the frame: an encoder's last packet goes on a little after it
    ends: bool,
}

impl Reader {
    pub fn open(path: &Path) -> Result<Reader, String> {
        let p = Packets::open(path)?;
        let c = &p.params;
        let (dec, ch, rate, mut lead) = if c.codec == CODEC_TYPE_OPUS {
            // OpusHead: channels at 9, pre-skip at 10-11 (RFC 7845)
            let head = c.extra_data.as_deref().filter(|h| h.len() >= 12 && h.starts_with(b"OpusHead"));
            let ch = head.map(|h| h[9] as usize).or(c.channels.map(|c| c.count())).unwrap_or(2).clamp(1, 2);
            let lead = head.map_or(312, |h| u16::from_le_bytes([h[10], h[11]]) as u64);
            (Dec::Opus(opus::Decoder::new(RATE, ch)?), ch, RATE, lead)
        } else {
            let d = symphonia::default::get_codecs().make(c, &DecoderOptions::default()).map_err(|_| OTHER_KIND.to_string())?;
            let real = if c.codec == CODEC_TYPE_AAC { real_rate(path) } else { None };
            (Dec::Sym(d), c.channels.map_or(0, |c| c.count()), real.or(c.sample_rate).unwrap_or(0), 0)
        };
        if rate == 0 {
            return Err(OTHER_KIND.into());
        }
        let mut len = c.n_frames.unwrap_or(0);
        if let Some(tb) = c.time_base {
            len = frames(len, tb.numer, tb.denom, rate);
        }
        if let Dec::Opus(_) = dec {
            len = len.saturating_sub(lead);
        }
        let mut ends = matches!(dec, Dec::Opus(_)) && len > 0;
        // (an M4A says in its edit list where its sound begins and how long it is)
        if let Some(e) = mp4::edit_of(path) {
            lead = frames(e.start, 1, e.scale, rate);
            if e.len > 0.0 {
                (len, ends) = ((e.len * rate as f64).round() as u64, true);
            }
        }
        Ok(Reader { path: path.to_path_buf(), p, dec, ch, rate, lead, len, at: 0, goes_on: None, ends })
    }

    /// The next frames, left and right one after the other; None at the end.
    pub fn next(&mut self) -> Result<Option<Vec<f32>>, String> {
        loop {
            if self.ends && self.at >= self.len {
                return Ok(None);
            }
            let Some(packet) = self.p.next()? else { return Ok(None) };
            let mut x: Vec<f32> = match &mut self.dec {
                // (a damaged packet: the next one)
                Dec::Opus(d) => match d.decode(&packet.data) {
                    Ok(x) => x,
                    Err(_) => continue,
                },
                Dec::Sym(d) => match d.decode(&packet) {
                    Ok(buf) => {
                        let spec = *buf.spec();
                        (self.ch, self.rate) = (spec.channels.count().max(1), if self.rate == 0 { spec.rate } else { self.rate });
                        let mut sb = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
                        sb.copy_interleaved_ref(buf);
                        sb.samples().to_vec()
                    }
                    Err(Error::DecodeError(_)) => continue,
                    Err(e) => return Err(e.to_string()),
                },
            };
            let n = (x.len() / self.ch) as u64;
            // (the first packet after a jump only makes the next one whole, in Vorbis)
            if n == 0 {
                self.goes_on = None;
                continue;
            }
            // where these frames are in the sound (below 0: before it begins)
            let said = match self.p.params.time_base {
                Some(tb) => frames(packet.ts(), tb.numer, tb.denom, self.rate),
                None => packet.ts(),
            } as i64
                - self.lead as i64;
            let ts = self.goes_on.filter(|g| (g - said).abs() < self.rate as i64 / 20).unwrap_or(said);
            self.goes_on = Some(ts + n as i64);
            let before = (self.at as i64 - ts).max(0) as u64;
            if before >= n {
                continue;
            }
            x.drain(..before as usize * self.ch);
            self.at = (ts + n as i64) as u64;
            if self.ends && self.at > self.len {
                x.truncate(x.len().saturating_sub((self.at - self.len) as usize * self.ch));
            }
            return Ok(Some(stereo(x, self.ch)));
        }
    }

    /// The next frame given is this one.
    pub fn seek(&mut self, frame: u64) -> Result<(), String> {
        // (a quarter of a second before it is decoded and left out: what a codec carries from one packet to the next)
        let from = frame.saturating_sub(self.rate as u64 / 4);
        if from > 0 || self.at > 0 {
            let ts = match self.p.params.time_base {
                Some(tb) => ((from + self.lead) as u128 * tb.denom as u128 / (self.rate as u128 * tb.numer as u128)) as u64,
                None => from + self.lead,
            };
            let r = self.p.format.seek(SeekMode::Accurate, SeekTo::TimeStamp { ts, track_id: self.p.track });
            match r {
                Ok(s) if s.actual_ts <= ts => match &mut self.dec {
                    Dec::Sym(d) => d.reset(),
                    Dec::Opus(d) => *d = opus::Decoder::new(RATE, d.channels())?,
                },
                // (a file that cannot be jumped in: read again from its start)
                _ => *self = Reader::open(&self.path)?,
            }
        }
        (self.at, self.goes_on) = (frame, None);
        Ok(())
    }
}

/// The rate of an AAC file's sound, by its first piece: HE-AAC's is half of what the file says (its other half is made up by
/// players that know how; 26 Dec 2026: Facebook's sound would have played at twice its speed)
fn real_rate(path: &Path) -> Option<u32> {
    let mut p = Packets::open(path).ok()?;
    let mut d = symphonia::default::get_codecs().make(&p.params, &DecoderOptions::default()).ok()?;
    for _ in 0..50 {
        let packet = p.next().ok()??;
        if let Ok(b) = d.decode(&packet) {
            return Some(b.spec().rate);
        }
    }
    None
}

/// `n` units of `numer`/`denom` seconds as frames at `rate`
fn frames(n: u64, numer: u32, denom: u32, rate: u32) -> u64 {
    if numer == 1 && denom == rate {
        return n;
    }
    let (d, x) = (denom.max(1) as u128, n as u128 * numer as u128 * rate as u128);
    ((x + d / 2) / d) as u64
}

/// Any number of channels as two: one on both sides; of a film's six (left, right, middle, low, two behind) the middle
/// and those behind a little lower on both, none of it louder than it was.
pub(crate) fn stereo(x: Vec<f32>, ch: usize) -> Vec<f32> {
    match ch {
        2 => x,
        1 => x.into_iter().flat_map(|v| [v, v]).collect(),
        _ => x
            .chunks_exact(ch)
            .flat_map(|f| {
                let more = |i: usize| f.get(i).copied().unwrap_or(0.0) * 0.7;
                let (l, r) = if ch >= 6 { (more(4), more(5)) } else { (more(3), more(if ch > 4 { 4 } else { 3 })) };
                [(f[0] + more(2) + l) / 2.4, (f[1] + more(2) + r) / 2.4]
            })
            .collect(),
    }
}

/// The sound from a place on at the mixer's rate.
pub struct Stream {
    r: Reader,
    rs: Option<Resampler>,
    /// frames of the resampler's still to leave out
    drop: usize,
    ended: bool,
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

impl Stream {
    /// From frame `at` (at `RATE`) on.
    pub fn open(path: &Path, at: u64) -> Result<Stream, String> {
        let mut r = Reader::open(path)?;
        if r.rate == RATE {
            r.seek(at)?;
            return Ok(Stream { r, rs: None, drop: 0, ended: false });
        }
        // the two rates meet every `i` frames in and `o` frames out: it begins at such a place, a little before `at`, so
        // that the filter has what comes before, and each frame out is at its exact place
        let g = gcd(r.rate, RATE);
        let (i, o) = ((r.rate / g) as u64, (RATE / g) as u64);
        let from = (at / o).saturating_sub(4096 / i + 1);
        r.seek(from * i)?;
        let rs = Resampler::new(r.rate, RATE, 2)?;
        Ok(Stream { r, rs: Some(rs), drop: (at - from * o) as usize, ended: false })
    }

    /// The next frames, None at the end.
    pub fn next(&mut self) -> Result<Option<Vec<[f32; 2]>>, String> {
        loop {
            if self.ended {
                return Ok(None);
            }
            let x = self.r.next()?;
            self.ended = x.is_none();
            let mut out = match (&mut self.rs, x) {
                (None, Some(x)) => x,
                (None, None) => return Ok(None),
                (Some(rs), x) => {
                    let mut out = Vec::new();
                    match x {
                        Some(x) => rs.push(&x, &mut out),
                        None => rs.finish(&mut out),
                    }
                    out
                }
            };
            let n = (self.drop * 2).min(out.len());
            out.drain(..n);
            self.drop -= n / 2;
            if !out.is_empty() {
                return Ok(Some(out.chunks_exact(2).map(|f| [f[0], f[1]]).collect()));
            }
        }
    }
}

/// The wave's picture: this many columns, each the loudest of its frames, 0 to 255.
pub const COLUMNS: usize = 1000;

/// A whole file looked through: its length in seconds as it is really heard, and its wave.
pub fn look(path: &Path, stop: &dyn Fn() -> bool) -> Result<(f64, Vec<u8>), String> {
    const STEP: usize = 512;
    let mut r = Reader::open(path)?;
    let (mut peaks, mut n, mut top) = (Vec::<f32>::new(), 0usize, 0f32);
    while let Some(x) = r.next()? {
        if stop() {
            return Err("stopped".into());
        }
        for f in x.chunks_exact(2) {
            top = top.max(f[0].abs()).max(f[1].abs());
            n += 1;
            if n % STEP == 0 {
                peaks.push(std::mem::take(&mut top));
            }
        }
    }
    if n == 0 {
        return Err(NO_SOUND.into());
    }
    if n % STEP != 0 {
        peaks.push(top);
    }
    let all = n as f64 / STEP as f64;
    let at = |c: usize| (c as f64 * all / COLUMNS as f64) as usize;
    let wave = (0..COLUMNS)
        .map(|c| {
            let a = at(c).min(peaks.len() - 1);
            let b = at(c + 1).clamp(a + 1, peaks.len());
            (peaks[a..b].iter().copied().fold(0.0, f32::max).min(1.0) * 255.0).round() as u8
        })
        .collect();
    Ok((n as f64 / r.rate as f64, wave))
}

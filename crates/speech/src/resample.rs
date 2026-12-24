//! Sound to 16 kHz (the model's and the detectors' rate) with a real low-pass resampler: rubato's synchronous FFT
//! resampler (a windowed-sinc low-pass applied by FFT, so nothing above the new rate's half comes back as noise). The
//! old engine had Windows' or libswresample's converters do it; plain linear interpolation would fold the 8-24 kHz of a
//! 48 kHz microphone into the speech band, and the model's accuracy depends on clean sound. One resampler for
//! microphones (a stream: pieces of any size) and files (the filter's delay taken off, so a file keeps its timing and
//! its length).
use rubato::{FftFixedIn, Resampler as _};

use crate::RATE;

/// Any rate to any rate, `ch` channels interleaved, a piece at a time.
pub struct Resampler {
    r: Option<FftFixedIn<f32>>,
    ch: usize,
    from: u32,
    to: u32,
    pending: Vec<Vec<f32>>,
    /// output frames still to drop at the start: the filter's delay
    skip: usize,
    fed: u64,
    given: u64,
}

impl Resampler {
    pub fn new(from: u32, to: u32, ch: usize) -> Result<Resampler, String> {
        let ch = ch.max(1);
        if from == 0 || to == 0 {
            return Err(format!("a sound at {from} Hz cannot be converted to {to} Hz"));
        }
        let r = if from == to {
            None
        } else {
            // (1024 frames in a piece: about 20 ms at 48 kHz; two FFTs in each)
            Some(FftFixedIn::<f32>::new(from as usize, to as usize, 1024, 2, ch).map_err(|e| e.to_string())?)
        };
        let skip = r.as_ref().map(|r| r.output_delay()).unwrap_or(0);
        Ok(Resampler { r, ch, from, to, pending: vec![Vec::new(); ch], skip, fed: 0, given: 0 })
    }

    /// `x`: frames interleaved; the converted ones are added to `out`.
    pub fn push(&mut self, x: &[f32], out: &mut Vec<f32>) {
        let ch = self.ch;
        self.fed += (x.len() / ch) as u64;
        if self.r.is_none() {
            out.extend_from_slice(&x[..x.len() / ch * ch]);
            self.given = self.fed;
            return;
        }
        for (i, v) in x.iter().enumerate() {
            self.pending[i % ch].push(*v);
        }
        self.run(out);
    }

    fn run(&mut self, out: &mut Vec<f32>) {
        let Some(r) = self.r.as_mut() else { return };
        loop {
            let n = r.input_frames_next();
            if self.pending[0].len() < n {
                return;
            }
            let chunk: Vec<&[f32]> = self.pending.iter().map(|c| &c[..n]).collect();
            let res = r.process(&chunk, None);
            for c in self.pending.iter_mut() {
                c.drain(..n);
            }
            let Ok(o) = res else { continue };
            let frames = o.first().map(|c| c.len()).unwrap_or(0);
            for i in 0..frames {
                if self.skip > 0 {
                    self.skip -= 1;
                    continue;
                }
                for c in &o {
                    out.push(c[i]);
                }
                self.given += 1;
            }
        }
    }

    /// The end of the sound: what is still in the filter, to exactly the length the sound has at the new rate.
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        let want = (self.fed as f64 * self.to as f64 / self.from as f64).round() as u64;
        if self.r.is_none() {
            return;
        }
        let start = out.len();
        let mut guard = 0;
        while self.given < want && guard < 64 {
            guard += 1;
            let n = self.r.as_ref().map(|r| r.input_frames_next()).unwrap_or(0);
            for c in self.pending.iter_mut() {
                c.resize(c.len().max(n), 0.0);
            }
            self.run(out);
        }
        let extra = self.given.saturating_sub(want) as usize * self.ch;
        out.truncate(out.len().saturating_sub(extra).max(start));
        self.given = want;
    }
}

/// Mono sound at any rate to 16 kHz.
pub struct To16k(Resampler);

impl To16k {
    pub fn new(from: u32) -> Result<To16k, String> {
        Ok(To16k(Resampler::new(from, RATE as u32, 1)?))
    }
    pub fn push(&mut self, x: &[f32], out: &mut Vec<f32>) {
        self.0.push(x, out)
    }
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        self.0.finish(out)
    }
}

/// A whole sound (mono) to 16 kHz, with its timing and length kept.
pub fn to_16k(x: &[f32], from: u32) -> Result<Vec<f32>, String> {
    let mut r = To16k::new(from)?;
    let mut out = Vec::with_capacity((x.len() as f64 * RATE as f64 / from.max(1) as f64) as usize + 16);
    r.push(x, &mut out);
    r.finish(&mut out);
    Ok(out)
}

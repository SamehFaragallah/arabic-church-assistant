//! What is being heard, live: quiet, speech, singing, or music with no voice (the old engine's `sound_kind.py`).
//! Fed the same 16 kHz sound as the speech engine; twice a second it looks at the last 2 s (64 log-mel bands, exactly
//! as the network learned them) with the small network `sound_kind.onnx` (aca-detect, our own code, on the processor:
//! about 6 ms a look with AVX2) and gives the chances of the four kinds, smoothed over the last looks.
use std::path::Path;
use std::sync::Arc;

use aca_detect::Net;
use realfft::{RealFftPlanner, RealToComplex};

use crate::music::hanning;

const RATE: usize = 16000;
const N_FFT: usize = 512;
const WIN: usize = 400;
const HOP: usize = 160;
const N_MELS: usize = 64;
const CTX: usize = 200; // 2 s of frames
pub const KINDS: [&str; 4] = ["quiet", "speech", "singing", "music"];

/// The mel filters (64 x 257), as float32.
fn mel_filters() -> Vec<Vec<f32>> {
    let hz2mel = |f: f64| 2595.0 * (1.0 + f / 700.0).log10();
    let mel2hz = |m: f64| 700.0 * (10f64.powf(m / 2595.0) - 1.0);
    let (a, b) = (hz2mel(50.0), hz2mel(7600.0));
    let num = N_MELS + 2;
    let step = (b - a) / (num - 1) as f64;
    let pts: Vec<f64> = (0..num).map(|i| mel2hz(if i == num - 1 { b } else { i as f64 * step + a })).collect();
    let val = 1.0 / (N_FFT as f64 * (1.0 / RATE as f64));
    let bins: Vec<f64> = (0..N_FFT / 2 + 1).map(|k| k as f64 * val).collect();
    (0..N_MELS)
        .map(|m| {
            let (lo, c, hi) = (pts[m], pts[m + 1], pts[m + 2]);
            bins.iter().map(|&f| (0f64.max(((f - lo) / (c - lo).max(1e-6)).min((hi - f) / (hi - c).max(1e-6)))) as f32).collect()
        })
        .collect()
}

pub struct Features {
    fb: Vec<Vec<f32>>,
    window: Vec<f32>,
    fft: Arc<dyn RealToComplex<f64>>,
}

impl Default for Features {
    fn default() -> Self {
        Features { fb: mel_filters(), window: hanning(WIN), fft: RealFftPlanner::<f64>::new().plan_fft_forward(N_FFT) }
    }
}

impl Features {
    /// (frames, 64) log-mel, one frame every 10 ms.
    pub fn compute(&self, audio: &[f32]) -> Vec<[f32; N_MELS]> {
        let n = 1 + audio.len().saturating_sub(WIN) / HOP;
        let mut inp = vec![0f64; N_FFT];
        let mut spec = self.fft.make_output_vec();
        let mut out = Vec::with_capacity(n);
        for f in 0..n {
            inp.iter_mut().for_each(|v| *v = 0.0);
            for i in 0..WIN {
                inp[i] = audio.get(f * HOP + i).map(|&x| (x * self.window[i]) as f64).unwrap_or(0.0);
            }
            let mut row = [0f32; N_MELS];
            if self.fft.process(&mut inp, &mut spec).is_ok() {
                let pw: Vec<f64> = spec.iter().map(|c| c.norm_sqr()).collect();
                for (m, fb) in self.fb.iter().enumerate() {
                    let s: f64 = pw.iter().zip(fb).map(|(p, w)| p * *w as f64).sum();
                    row[m] = (s + 1e-6).ln() as f32;
                }
            }
            out.push(row);
        }
        out
    }
}

/// One look: the kind (of the smoothed chances), the smoothed chances rounded to 3 decimals as the old engine gave them,
/// the network's own numbers, and the time (seconds of sound fed).
#[derive(Clone, Debug)]
pub struct KindNow {
    pub kind: &'static str,
    pub p: [f64; 4],
    pub logits: [f32; 4],
    pub t: f64,
}

pub struct SoundKind {
    net: Net,
    feats: Features,
    need: usize,
    buf: Vec<f32>,
    every: usize,
    since: usize,
    pub t: f64,
    hist: Vec<[f32; 4]>,
    smooth: usize,
}

impl SoundKind {
    pub fn load(path: &Path) -> Result<SoundKind, String> {
        let net = Net::load(path, &[&[1, CTX, N_MELS]]).map_err(|e| format!("{}: {e}", path.display()))?;
        if net.outputs().first().is_none_or(|(_, s)| s.iter().product::<usize>() < 4) {
            return Err(format!("{}: not the sound-kind network (its outputs are {:?})", path.display(), net.outputs()));
        }
        Ok(SoundKind { net, feats: Features::default(), need: WIN + HOP * (CTX - 1), buf: vec![], every: RATE / 2, since: 0, t: 0.0, hist: vec![], smooth: 3 })
    }

    pub fn reset(&mut self) {
        self.buf.clear();
        self.since = 0;
        self.hist.clear();
    }

    /// The network's four numbers for 200 frames of features.
    pub fn logits(&self, f: &[[f32; N_MELS]]) -> Result<[f32; 4], String> {
        let flat: Vec<f32> = f.iter().flat_map(|r| r.iter().copied()).collect();
        let out = self.net.run(&[&flat])?;
        let mut l = [0f32; 4];
        for (i, x) in out.first().into_iter().flatten().take(4).enumerate() {
            l[i] = *x;
        }
        Ok(l)
    }

    pub fn features(&self, audio: &[f32]) -> Vec<[f32; N_MELS]> {
        self.feats.compute(audio)
    }

    /// frame: float samples at 16 kHz, any length. None, or a look (every half second once 2 s are in).
    pub fn feed(&mut self, frame: &[f32]) -> Result<Option<KindNow>, String> {
        self.t += frame.len() as f64 / RATE as f64;
        self.buf.extend_from_slice(frame);
        if self.buf.len() > self.need {
            let k = self.buf.len() - self.need;
            self.buf.drain(..k);
        }
        self.since += frame.len();
        if self.since < self.every || self.buf.len() < self.need {
            return Ok(None);
        }
        self.since = 0;
        let f = self.feats.compute(&self.buf);
        let logits = self.logits(&f[f.len() - CTX..])?;
        let mx = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let mut p = [0f32; 4];
        for i in 0..4 {
            p[i] = (logits[i] - mx).exp();
        }
        let s = p.iter().sum::<f32>();
        p.iter_mut().for_each(|v| *v /= s);
        self.hist.push(p);
        if self.hist.len() > self.smooth {
            self.hist.remove(0);
        }
        let mut ps = [0f32; 4];
        for h in &self.hist {
            for i in 0..4 {
                ps[i] += h[i];
            }
        }
        ps.iter_mut().for_each(|v| *v /= self.hist.len() as f32);
        let mut best = 0;
        for i in 1..4 {
            if ps[i] > ps[best] {
                best = i;
            }
        }
        Ok(Some(KindNow { kind: KINDS[best], p: ps.map(|v| crate::py_round(v as f64, 3)), logits, t: crate::py_round(self.t, 2) }))
    }
}

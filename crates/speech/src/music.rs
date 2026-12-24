//! Is music being played, and at what beat (the old engine's `music.py`): for keeping a song's slides in time when its
//! words are not heard. The console moves a song's slides by the lines it hears sung; a singer often lets the people
//! sing a part, or the band plays a part alone: then no words come, and the slide should still move when that part is
//! over. This listens to the music itself, from the same 16 kHz sound the speech engine gets:
//! - how strongly the sound beats in time (the onsets of notes and drums, a beat between 70 and 180 a minute), and
//! - how steady the sound is (a band plays on between the lines; talk stops between its sentences).
//! Checked on the 4 December 2026 evening service (the church laptop, the sound desk's feed).
use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex};

use crate::gain::percentile;

const RATE: f64 = 16000.0;
const HOP: usize = 256; // 16 ms: 62.5 onset values a second
const WIN: usize = 1024;
const ENV_RATE: f64 = RATE / HOP as f64;
const SPAN: f64 = 8.0; // seconds looked at for the beat
const STEADY_SPAN: f64 = 4.0; // seconds looked at for steadiness
const QUIET: f64 = 0.1; // a gap: the sound under a tenth of the loud level (20 dB down)
const LEVEL_SPAN: f64 = 30.0; // seconds the loud level is taken from
const MIN_BPM: f64 = 70.0;
const MAX_BPM: f64 = 180.0;

/// numpy's `np.hanning(m)`, as float32.
pub(crate) fn hanning(m: usize) -> Vec<f32> {
    let mf = m as f64;
    (0..m).map(|i| (0.5 + 0.5 * (std::f64::consts::PI * ((1.0 - mf) + 2.0 * i as f64) / (mf - 1.0)).cos()) as f32).collect()
}

/// numpy's sum of a float64 array (the first value, then a pairwise sum of the rest).
pub(crate) fn np_sum(a: &[f64]) -> f64 {
    fn pairwise(a: &[f64]) -> f64 {
        let n = a.len();
        if n < 8 {
            let mut r = 0.0;
            for v in a {
                r += v;
            }
            r
        } else if n <= 128 {
            let mut r = [0.0; 8];
            r.copy_from_slice(&a[..8]);
            let mut i = 8;
            while i < n - (n % 8) {
                for j in 0..8 {
                    r[j] += a[i + j];
                }
                i += 8;
            }
            let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
            while i < n {
                res += a[i];
                i += 1;
            }
            res
        } else {
            let mut n2 = n / 2;
            n2 -= n2 % 8;
            pairwise(&a[..n2]) + pairwise(&a[n2..])
        }
    }
    match a.len() {
        0 => 0.0,
        _ => a[0] + pairwise(&a[1..]),
    }
}

/// What the meter says, twice a second.
#[derive(Clone, Debug, PartialEq)]
pub struct MusicNow {
    /// 0 to 1, smoothed (not rounded)
    pub music: f64,
    pub bpm: Option<f64>,
    /// the time of the last beat on the caller's clock
    pub beat: Option<f64>,
    pub strength: f64,
    pub steady: f64,
}

pub struct MusicMeter {
    window: Vec<f32>,
    fft: Arc<dyn RealToComplex<f64>>,
    buf: Vec<f32>,
    prev: Option<Vec<f32>>,
    /// onset strength, newest last
    pub env: Vec<f32>,
    pub rms: Vec<f32>,
    /// hops seen
    pub count: usize,
    /// the time of the newest hop (the caller's clock)
    pub t_last: f64,
    pub music: f64,
}

impl Default for MusicMeter {
    fn default() -> Self {
        let n = (LEVEL_SPAN * ENV_RATE) as usize;
        MusicMeter {
            window: hanning(WIN),
            fft: RealFftPlanner::<f64>::new().plan_fft_forward(WIN),
            buf: vec![],
            prev: None,
            env: vec![0.0; n],
            rms: vec![0.0; n],
            count: 0,
            t_last: 0.0,
            music: 0.0,
        }
    }
}

impl MusicMeter {
    /// frame: samples at 16 kHz; now: the time the frame's end was heard (seconds).
    pub fn feed(&mut self, frame: &[f32], now: f64) {
        self.buf.extend_from_slice(frame);
        let mut hops = 0;
        let mut inp = vec![0f64; WIN];
        let mut spec = self.fft.make_output_vec();
        while self.buf.len() >= WIN {
            for i in 0..WIN {
                inp[i] = (self.buf[i] * self.window[i]) as f64;
            }
            let rms = {
                let mut s = 0.0f64;
                for &x in &self.buf[WIN - HOP..WIN] {
                    s += (x as f64) * (x as f64);
                }
                (s / HOP as f64).sqrt()
            };
            self.buf.drain(..HOP);
            let lm: Vec<f32> = match self.fft.process(&mut inp, &mut spec) {
                Ok(()) => spec.iter().map(|c| (1000.0 * c.norm()).ln_1p() as f32).collect(),
                Err(_) => vec![0.0; WIN / 2 + 1],
            };
            let flux = match &self.prev {
                Some(p) => {
                    let d: Vec<f64> = lm.iter().zip(p).map(|(a, b)| ((a - b).max(0.0)) as f64).collect();
                    np_sum(&d)
                }
                None => 0.0,
            };
            self.prev = Some(lm);
            self.env.rotate_left(1);
            *self.env.last_mut().unwrap_or(&mut 0.0) = flux as f32;
            self.rms.rotate_left(1);
            *self.rms.last_mut().unwrap_or(&mut 0.0) = rms as f32;
            self.count += 1;
            hops += 1;
        }
        if hops > 0 {
            // (the newest hop ended WIN - HOP samples before the newest sample still waiting in buf)
            self.t_last = now - (self.buf.len() + WIN - HOP - WIN / 2) as f64 / RATE;
        }
    }

    /// None until there is enough sound.
    pub fn analyze(&mut self) -> Option<MusicNow> {
        let n = (SPAN * ENV_RATE) as usize;
        if self.count < n {
            return None;
        }
        let e: Vec<f64> = self.env[self.env.len() - n..].iter().map(|&v| v as f64).collect();
        // the onsets above their surroundings (a running mean over half a second taken off)
        let k = ((0.5 * ENV_RATE) as usize) | 1;
        let (half, w) = (k / 2, 1.0 / k as f64);
        let mut d: Vec<f64> = (0..n)
            .map(|i| {
                let mut s = 0.0;
                for v in &e[i.saturating_sub(half)..(i + half + 1).min(n)] {
                    s += v * w;
                }
                (e[i] - s).max(0.0)
            })
            .collect();
        let mean = np_sum(&d) / n as f64;
        for v in d.iter_mut() {
            *v -= mean;
        }
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        let r0 = dot(&d, &d);
        let lo = (ENV_RATE * 60.0 / MAX_BPM) as usize;
        let hi = (ENV_RATE * 60.0 / MIN_BPM) as usize + 1;
        let (strength, period, beat);
        if r0 <= 1e-9 {
            (strength, period, beat) = (0.0, None, None);
        } else {
            let ac: Vec<f64> = (lo..=hi).map(|lag| dot(&d[..n - lag], &d[lag..]) / r0).collect();
            // a beat twice as slow that is about as strong is the beat (people sing to it), so look at both
            let mut j = 0;
            for (q, v) in ac.iter().enumerate() {
                if *v > ac[j] {
                    j = q;
                }
            }
            let mut lag = lo + j;
            if 2 * lag <= hi && ac[2 * lag - lo] >= 0.8 * ac[j] {
                lag *= 2;
            }
            // the peak between whole lags (parabola through the three values)
            let i = lag - lo;
            let mut frac = 0.0;
            if 0 < i && i < ac.len() - 1 {
                let (a, b, c) = (ac[i - 1], ac[i], ac[i + 1]);
                let den = a - 2.0 * b + c;
                if den < 0.0 {
                    frac = (0.5 * (a - c) / den).clamp(-0.5, 0.5);
                }
            }
            period = Some((lag as f64 + frac) / ENV_RATE);
            strength = 0f64.max(ac[i]);
            // where the beats fall: the phase whose comb of beats covers the most onset
            let p = lag as f64 + frac;
            let (mut best, mut phase) = (-1.0, 0.0);
            let mut ph = 0.0;
            while ph < p {
                let a = (n - 1) as f64 - ph;
                let m = a % p;
                let mut q = ((a - m) / p).floor();
                if (a - m) / p - q > 0.5 {
                    q += 1.0;
                }
                let vals: Vec<f64> = (0..=(q as usize)).map(|t| e[((n - 1) as f64 - ph - p * t as f64).max(0.0) as usize]).collect();
                let s = np_sum(&vals);
                if s > best {
                    (best, phase) = (s, ph);
                }
                ph += 1.0;
            }
            beat = Some(self.t_last - phase / ENV_RATE);
        }
        // steady: the share of the last seconds that is not much quieter than the loud parts of the last half minute
        let m = (STEADY_SPAN * ENV_RATE) as usize;
        let have = self.count.min(self.rms.len());
        let loud = if have > 0 {
            let v: Vec<f64> = self.rms[self.rms.len() - have..].iter().map(|&x| x as f64).collect();
            percentile(&v, 90.0) as f32 as f64
        } else {
            0.0
        };
        let steady = if loud > 1e-5 {
            let thr = (QUIET * loud) as f32;
            self.rms[self.rms.len() - m..].iter().filter(|&&x| x > thr).count() as f64 / m as f64
        } else {
            0.0
        };
        // music: the sound goes on without gaps (a band plays on between the lines; talk stops between its words and
        // sentences), more surely when it also beats in time
        let score = ((steady - 0.86) / 0.1).clamp(0.0, 1.0) * (0.7 + 0.3 * ((strength - 0.1) / 0.15).clamp(0.0, 1.0));
        self.music = 0.6 * self.music + 0.4 * score;
        Some(MusicNow { music: self.music, bpm: period.map(|p| 60.0 / p), beat, strength, steady })
    }
}

//! Sound in: WAV files (PCM 8/16/24/32-bit or float, any channels and rate, made mono 16 kHz), and the log-mel
//! front-end (pre-emphasis, centred STFT, mel filters from the model file, log, optional per-feature
//! normalisation), whole-clip or streaming. The streaming form gives the same frames as a whole-clip pass.

use std::f32::consts::PI;

pub fn read_wav(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let mut p = 12;
    let (mut fmt, mut ch, mut rate, mut bits) = (0u16, 0u16, 0u32, 0u16);
    let mut data: Option<&[u8]> = None;
    while p + 8 <= bytes.len() {
        let id = &bytes[p..p + 4];
        let mut len = u32::from_le_bytes([bytes[p + 4], bytes[p + 5], bytes[p + 6], bytes[p + 7]]) as usize;
        let body = p + 8;
        if body + len > bytes.len() {
            len = bytes.len() - body; // (streamed WAVs carry a wrong length)
        }
        if id == b"fmt " && len >= 16 {
            let b = &bytes[body..];
            fmt = u16::from_le_bytes([b[0], b[1]]);
            ch = u16::from_le_bytes([b[2], b[3]]);
            rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
            bits = u16::from_le_bytes([b[14], b[15]]);
            if fmt == 0xFFFE && len >= 26 {
                fmt = u16::from_le_bytes([b[24], b[25]]);
            }
        } else if id == b"data" {
            data = Some(&bytes[body..body + len]);
        }
        p = body + len + (len & 1);
    }
    let data = data.ok_or("WAV has no data")?;
    if ch == 0 || rate == 0 {
        return Err("WAV has no format".into());
    }
    let bps = (bits as usize).div_ceil(8);
    let frame = bps * ch as usize;
    let n = data.len() / frame;
    let mut out = vec![0f32; n];
    for i in 0..n {
        let mut acc = 0f32;
        for c in 0..ch as usize {
            let s = &data[i * frame + c * bps..];
            acc += match (fmt, bits) {
                (1, 8) => (s[0] as f32 - 128.0) / 128.0,
                (1, 16) => i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0,
                (1, 24) => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8388608.0,
                (1, 32) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2147483648.0,
                (3, 32) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                (3, 64) => f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]) as f32,
                _ => return Err(format!("WAV format {fmt} with {bits} bits is not supported")),
            };
        }
        out[i] = acc / ch as f32;
    }
    Ok((out, rate))
}

/// Windowed-sinc resampling (good enough for speech; used only when a client sends another rate).
pub fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || x.is_empty() {
        return x.to_vec();
    }
    let ratio = to as f64 / from as f64;
    let n_out = (x.len() as f64 * ratio).round() as usize;
    let cutoff = ratio.min(1.0) * 0.95;
    let half = 16.0 / cutoff.min(1.0);
    let mut out = vec![0f32; n_out];
    for (i, o) in out.iter_mut().enumerate() {
        let t = i as f64 / ratio;
        let lo = (t - half).ceil().max(0.0) as usize;
        let hi = ((t + half).floor() as usize).min(x.len() - 1);
        let mut acc = 0f64;
        let mut wsum = 0f64;
        for j in lo..=hi {
            let u = j as f64 - t;
            let s = if u.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * u * cutoff).sin() / (std::f64::consts::PI * u * cutoff) };
            let w = 0.5 + 0.5 * (std::f64::consts::PI * u / half).cos();
            acc += x[j] as f64 * s * w;
            wsum += s * w;
        }
        *o = if wsum.abs() > 1e-9 { (acc / wsum) as f32 } else { 0.0 };
    }
    out
}

/// A plain complex FFT for power-of-two sizes; other sizes fall back to a direct DFT.
struct Dft {
    n: usize,
    pow2: bool,
    cos: Vec<f32>,
    sin: Vec<f32>,
    rev: Vec<usize>,
}

impl Dft {
    fn new(n: usize) -> Dft {
        let pow2 = n.is_power_of_two();
        if pow2 {
            let bits = n.trailing_zeros();
            let rev = (0..n).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect();
            let cos = (0..n / 2).map(|i| (2.0 * PI * i as f32 / n as f32).cos()).collect();
            let sin = (0..n / 2).map(|i| (2.0 * PI * i as f32 / n as f32).sin()).collect();
            Dft { n, pow2, cos, sin, rev }
        } else {
            let bins = n / 2 + 1;
            let mut cos = vec![0f32; bins * n];
            let mut sin = vec![0f32; bins * n];
            for k in 0..bins {
                for t in 0..n {
                    let a = 2.0 * std::f64::consts::PI * ((k * t) % n) as f64 / n as f64;
                    cos[k * n + t] = a.cos() as f32;
                    sin[k * n + t] = a.sin() as f32;
                }
            }
            Dft { n, pow2, cos, sin, rev: vec![] }
        }
    }
    /// Power spectrum |X[k]|^2 for k = 0..n/2 of a real frame.
    fn power(&self, x: &[f32], re: &mut [f32], im: &mut [f32], out: &mut [f32]) {
        let n = self.n;
        if self.pow2 {
            for i in 0..n {
                re[self.rev[i]] = x[i];
                im[i] = 0.0;
            }
            let mut len = 2;
            while len <= n {
                let step = n / len;
                for s in (0..n).step_by(len) {
                    for j in 0..len / 2 {
                        let (c, sn) = (self.cos[j * step], -self.sin[j * step]);
                        let (a, b) = (s + j, s + j + len / 2);
                        let tr = re[b] * c - im[b] * sn;
                        let ti = re[b] * sn + im[b] * c;
                        re[b] = re[a] - tr;
                        im[b] = im[a] - ti;
                        re[a] += tr;
                        im[a] += ti;
                    }
                }
                len <<= 1;
            }
            for k in 0..=n / 2 {
                out[k] = re[k] * re[k] + im[k] * im[k];
            }
        } else {
            for k in 0..=n / 2 {
                let (mut r, mut i) = (0f32, 0f32);
                for t in 0..n {
                    r += x[t] * self.cos[k * n + t];
                    i -= x[t] * self.sin[k * n + t];
                }
                out[k] = r * r + i * i;
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Norm {
    None,
    /// mean 0, standard deviation 1 per mel bin over the clip (n-1 in the variance, eps added to the deviation)
    PerFeature,
}

pub struct Mel {
    pub n_fft: usize,
    pub hop: usize,
    pub n_mels: usize,
    pub preemph: f32,
    pub guard: f32,
    pub norm: Norm,
    win: Vec<f32>, // n_fft long (the window centred, zero-padded)
    fb: Vec<f32>,  // n_mels x (n_fft/2+1)
    span: Vec<(usize, usize)>, // each filter's first and last+1 non-zero bin (the rest add nothing)
    dft: Dft,
}

impl Mel {
    pub fn new(n_fft: usize, hop: usize, win: &[f32], fb: &[f32], n_mels: usize, preemph: f32, guard: f32, norm: Norm) -> Mel {
        let mut w = vec![0f32; n_fft];
        let off = (n_fft - win.len()) / 2;
        w[off..off + win.len()].copy_from_slice(win);
        assert_eq!(fb.len(), n_mels * (n_fft / 2 + 1), "mel filter bank size");
        let bins = n_fft / 2 + 1;
        let span = (0..n_mels)
            .map(|m| {
                let f = &fb[m * bins..(m + 1) * bins];
                match f.iter().position(|&v| v != 0.0) {
                    Some(a) => (a, bins - f.iter().rev().position(|&v| v != 0.0).unwrap()),
                    None => (0, 0),
                }
            })
            .collect();
        Mel { n_fft, hop, n_mels, preemph, guard, norm, win: w, fb: fb.to_vec(), span, dft: Dft::new(n_fft) }
    }

    /// Hann window (symmetric) of length n, as torch.hann_window(n, periodic=False).
    pub fn hann(n: usize) -> Vec<f32> {
        (0..n).map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / (n - 1) as f64).cos()) as f32).collect()
    }

    /// One frame from n_fft samples (already pre-emphasised) to n_mels log-mel values.
    fn frame(&self, s: &[f32], out: &mut [f32], scratch: &mut FrameScratch) {
        let n = self.n_fft;
        for i in 0..n {
            scratch.x[i] = s[i] * self.win[i];
        }
        self.dft.power(&scratch.x, &mut scratch.re, &mut scratch.im, &mut scratch.p);
        let bins = n / 2 + 1;
        for m in 0..self.n_mels {
            // (the same sum as over every bin: only zero terms are left out)
            let (a, b) = self.span[m];
            let f = &self.fb[m * bins..(m + 1) * bins];
            let mut acc = 0f32;
            for k in a..b {
                acc += f[k] * scratch.p[k];
            }
            out[m] = (acc + self.guard).ln();
        }
    }

    pub fn preemphasise(&self, x: &[f32]) -> Vec<f32> {
        let mut y = x.to_vec();
        if self.preemph != 0.0 {
            for i in (1..x.len()).rev() {
                y[i] = x[i] - self.preemph * x[i - 1];
            }
        }
        y
    }

    /// Whole clip: [frames x n_mels], frames = len / hop (the frames a centred STFT counts as real).
    pub fn features(&self, audio: &[f32]) -> (Vec<f32>, usize) {
        let y = self.preemphasise(audio);
        let n = self.n_fft;
        let frames = audio.len() / self.hop;
        let mut out = vec![0f32; frames * self.n_mels];
        // frames in parallel, 32 a task (each frame on its own: the same numbers in any order)
        const PER: usize = 32;
        let o = crate::cpu::Out::new(&mut out);
        crate::cpu::par_for(frames.div_ceil(PER), |task| {
            let mut sc = FrameScratch::new(n);
            let mut buf = vec![0f32; n];
            for t in task * PER..((task + 1) * PER).min(frames) {
                let start = (t * self.hop) as isize - (n / 2) as isize;
                for i in 0..n {
                    let p = start + i as isize;
                    buf[i] = if p >= 0 && (p as usize) < y.len() { y[p as usize] } else { 0.0 };
                }
                self.frame(&buf, unsafe { o.part(t * self.n_mels, self.n_mels) }, &mut sc);
            }
        });
        if self.norm == Norm::PerFeature && frames > 1 {
            for m in 0..self.n_mels {
                let mut mean = 0f64;
                for t in 0..frames {
                    mean += out[t * self.n_mels + m] as f64;
                }
                mean /= frames as f64;
                let mut var = 0f64;
                for t in 0..frames {
                    let d = out[t * self.n_mels + m] as f64 - mean;
                    var += d * d;
                }
                var /= (frames - 1) as f64;
                let sd = var.sqrt() + 1e-5;
                for t in 0..frames {
                    let v = &mut out[t * self.n_mels + m];
                    *v = ((*v as f64 - mean) / sd) as f32;
                }
            }
        }
        (out, frames)
    }
}

pub struct FrameScratch {
    x: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    p: Vec<f32>,
}

impl FrameScratch {
    pub fn new(n: usize) -> FrameScratch {
        FrameScratch { x: vec![0.0; n], re: vec![0.0; n], im: vec![0.0; n], p: vec![0.0; n / 2 + 1] }
    }
}

/// Streaming front-end: push sound as it comes, take the frames that are complete. The same numbers as
/// `Mel::features` over the whole stream (no normalisation: streaming models do not use it).
pub struct MelStream {
    y: Vec<f32>,     // pre-emphasised samples from absolute index `base`
    base: usize,     // absolute index of y[0]
    total: usize,    // samples received
    prev: f32,       // last raw sample (for the pre-emphasis)
    next: usize,     // next frame to make
    buf: Vec<f32>,
    sc: FrameScratch,
}

impl MelStream {
    pub fn new(mel: &Mel) -> MelStream {
        MelStream { y: Vec::new(), base: 0, total: 0, prev: 0.0, next: 0, buf: vec![0.0; mel.n_fft], sc: FrameScratch::new(mel.n_fft) }
    }
    pub fn samples(&self) -> usize {
        self.total
    }
    /// Digital silence is about to be fed: start it at zero after the pre-emphasis too (as a whole-clip pass pads).
    pub fn silence_follows(&mut self) {
        self.prev = 0.0;
    }
    pub fn frames_made(&self) -> usize {
        self.next
    }
    pub fn push(&mut self, mel: &Mel, x: &[f32], out: &mut Vec<f32>) {
        for &v in x {
            let e = if self.total == 0 { v } else { v - mel.preemph * self.prev };
            self.prev = v;
            self.y.push(e);
            self.total += 1;
        }
        let n = mel.n_fft;
        let half_win = n / 2;
        // frame t needs samples up to t*hop + n/2 - 1 (the window's zero padding inside n_fft excluded below)
        let wl = mel.win.iter().rposition(|&w| w != 0.0).map(|p| p + 1).unwrap_or(n);
        loop {
            let t = self.next;
            let need = t * mel.hop + wl - half_win; // samples needed (exclusive end, absolute)
            if (need as isize) > self.total as isize {
                break;
            }
            let start = (t * mel.hop) as isize - half_win as isize;
            for i in 0..n {
                let p = start + i as isize;
                self.buf[i] = if p >= self.base as isize && ((p as usize) < self.total) { self.y[p as usize - self.base] } else { 0.0 };
            }
            let o = out.len();
            out.resize(o + mel.n_mels, 0.0);
            mel.frame(&self.buf, &mut out[o..], &mut self.sc);
            self.next += 1;
        }
        // forget samples no later frame can read
        let keep_from = (self.next * mel.hop).saturating_sub(half_win);
        if keep_from > self.base + 48000 {
            let drop = keep_from - self.base;
            self.y.drain(..drop);
            self.base += drop;
        }
    }
}

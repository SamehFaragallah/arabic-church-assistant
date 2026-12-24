//! AutoGain and Framer (the old engine's `audio_io.py`).
use crate::FRAME;

/// Evens out a quiet microphone (Settings -> Listening, on by default). Some laptops' microphones come in so low that
/// the speech service hears little and the recording can hardly be heard (6 Dec). The voice's level is the loud end
/// (90th percentile) of the frames that are voice: 10 dB or more above the room (the quiet end, 20th percentile, of the
/// last 8 s) and above -70 dBFS, for 3 frames in a row (about 100 ms: a click is not a voice), the last 250 of them (8 s
/// of voice, however long the pauses between). The gain brings it to about -24 dBFS, between 1x and 8x (+18 dB): only
/// raised, never lowered, so a good microphone is left as it is. It goes up 6 dB a second at most, and only while
/// someone is speaking (held through pauses); it comes down 12 dB a second, and at once for a frame that would come out
/// more than 6 dB over the target. It changes smoothly across each frame, and a limiter keeps peaks below full scale.
/// (Since 3.4.27. On a weak laptop on 12 Dec 2026 its microphone's driver silenced the sound between words, and the
/// rule before took the loudest tenth of the last 8 s as the voice: after a pause that tenth was the clicks between
/// words, the gain rose to +18 dB, and the next phrase hit the limiter. -70 dBFS and 6 dB a second came closest of
/// -60/-66/-70 and 3/6 on that microphone's sound.) Not used on a test recording played in.
pub struct AutoGain {
    levels: Vec<f64>,
    voice: Vec<f64>,
    room: f64,
    run: u32,
    pub gain: f64,
    want: f64,
    n: u64,
    raw: bool,
}

const TARGET: f64 = 0.063; // -24 dBFS: speech at a level the speech services and the ear like
const MAX: f64 = 8.0;
const VOICE_MIN: f64 = 0.000316; // -70 dBFS: quieter than this is not taken for a voice
const UP: f64 = 1.0223; // per 32 ms frame of voice: +6 dB a second
// A raw microphone (src/wasapi.rs) is not made louder by its driver: a voice at arm's length comes at about -60 to
// -45 dBFS. More gain for it, and a lower floor for what may be a voice.
const MAX_RAW: f64 = 31.6; // +30 dB
const VOICE_MIN_RAW: f64 = 0.000126; // -78 dBFS
const START_RAW: f64 = 4.0; // +12 dB until its voice is known (a loud one comes down at once)

/// numpy's `percentile` (linear), on a copy
pub(crate) fn percentile(v: &[f64], q: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let n = s.len();
    if n == 0 {
        return f64::NAN;
    }
    let vi = (n - 1) as f64 * (q / 100.0);
    let lo = vi.floor();
    let g = vi - lo;
    let (a, b) = (s[lo as usize], s[((lo as usize) + 1).min(n - 1)]);
    let d = b - a;
    if g >= 0.5 { b - d * (1.0 - g) } else { a + d * g }
}

impl Default for AutoGain {
    fn default() -> Self {
        AutoGain { levels: vec![], voice: vec![], room: 0.0, run: 0, gain: 1.0, want: 1.0, n: 0, raw: false }
    }
}

impl AutoGain {
    /// The sound comes from a raw microphone from now on (or not any more).
    pub fn raw(&mut self, on: bool) {
        self.raw = on;
        if on && self.voice.is_empty() {
            (self.gain, self.want) = (START_RAW, START_RAW);
        }
    }
    pub fn process(&mut self, frame: &[f32]) -> Vec<f32> {
        let rms = if frame.is_empty() { 0.0 } else { (frame.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>() / frame.len() as f64).sqrt() };
        self.levels.push(rms);
        if self.levels.len() > 250 {
            let k = self.levels.len() - 250;
            self.levels.drain(..k);
        }
        self.n += 1;
        if self.n % 16 == 0 && self.levels.len() >= 60 {
            self.room = percentile(&self.levels, 20.0);
        }
        let (most, floor) = if self.raw { (MAX_RAW, VOICE_MIN_RAW) } else { (MAX, VOICE_MIN) };
        // (a raw microphone in an empty room: nothing is a voice before the room is known, in its first 2 s)
        let known = !self.raw || self.room > 0.0;
        self.run = if known && rms >= floor && rms > self.room * 3.16 { self.run + 1 } else { 0 };
        let voiced = self.run >= 3;
        if voiced {
            self.voice.push(rms);
            if self.voice.len() > 250 {
                let k = self.voice.len() - 250;
                self.voice.drain(..k);
            }
            if self.voice.len() >= 30 && self.voice.len() % 8 == 0 {
                self.want = most.min(1f64.max(TARGET / percentile(&self.voice, 90.0)));
            }
        }
        let mut g0 = self.gain; // per 32 ms frame: up UP while speaking, -12 dB/s down (x0.9568)
        let mut g1 = if self.want > g0 { if voiced { self.want.min(g0 * UP) } else { g0 } } else { self.want.max(g0 * 0.9568) };
        if g1 > 1.0 && rms * g1 > TARGET * 2.0 {
            // would come out over -18 dBFS: down at once, the whole frame
            g1 = 1f64.max(TARGET * 2.0 / rms);
            g0 = g1;
        }
        self.gain = g1;
        if g0 == 1.0 && g1 == 1.0 {
            return frame.to_vec();
        }
        let n = frame.len();
        let step = if n > 1 { (g1 - g0) / (n - 1) as f64 } else { 0.0 };
        let mut y: Vec<f32> = frame
            .iter()
            .enumerate()
            .map(|(i, &x)| {
                let g = if i + 1 == n && n > 1 { g1 } else if step == 0.0 { g0 } else { i as f64 * step + g0 };
                x * g as f32
            })
            .collect();
        if y.iter().any(|v| v.abs() > 0.9) {
            // soft limit above -1 dBFS
            for v in y.iter_mut() {
                let a = v.abs();
                if a > 0.9 {
                    *v = v.signum() * (0.9 + 0.1 * ((a - 0.9) / 0.1).tanh());
                }
            }
        }
        y
    }
}

/// Cuts audio blocks of any length into FRAME-sized pieces.
#[derive(Default)]
pub struct Framer {
    pub buf: Vec<f32>,
}

impl Framer {
    pub fn push(&mut self, x: &[f32]) -> Vec<Vec<f32>> {
        self.buf.extend_from_slice(x);
        let n = self.buf.len() / FRAME;
        let out: Vec<Vec<f32>> = self.buf[..n * FRAME].chunks(FRAME).map(|c| c.to_vec()).collect();
        self.buf.drain(..n * FRAME);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(x: &[f32]) -> f64 {
        10.0 * (x.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / x.len().max(1) as f64).max(1e-14).log10()
    }
    /// A room (noise) with a voice (a tone) in it for 1.5 s of every 2 s; -> how loud the voice comes out in the last 4 s,
    /// and the loudest sample.
    fn heard(raw: bool, voice: f64, noise: f64) -> (f64, f32) {
        let (mut g, mut r) = (AutoGain::default(), 9u32);
        g.raw(raw);
        let (a, n) = (10f64.powf(voice / 20.0) * 2f64.sqrt(), 10f64.powf(noise / 20.0) * 3f64.sqrt());
        let (mut out, mut top) = (vec![], 0f32);
        for f in 0..(16000 * 20 / FRAME) {
            let said = f * FRAME % 32000 < 24000;
            let x: Vec<f32> = (0..FRAME)
                .map(|i| {
                    r = r.wrapping_mul(1664525).wrapping_add(1013904223);
                    let s = if said { a * (((f * FRAME + i) as f64) * 0.15).sin() } else { 0.0 };
                    (s + n * (r as f64 / u32::MAX as f64 * 2.0 - 1.0)) as f32
                })
                .collect();
            let y = g.process(&x);
            top = y.iter().fold(top, |t, v| t.max(v.abs()));
            if said && f * FRAME > 16000 * 16 {
                out.extend(y);
            }
        }
        (db(&out), top)
    }

    #[test]
    fn a_raw_microphone_is_made_louder_than_a_usual_one() {
        // a voice at arm's length from a laptop's raw microphone
        let (v, _) = heard(true, -52.0, -72.0);
        assert!((-26.0..=-21.0).contains(&v), "raw: {v}");
        let (v, _) = heard(false, -52.0, -72.0);
        assert!((-36.0..=-33.0).contains(&v), "usual: +18 dB at most: {v}");
        // a sound desk's feed (raw as well, and loud enough): as it is, and never too loud
        let (v, top) = heard(true, -22.0, -80.0);
        assert!((-23.5..=-20.5).contains(&v) && top <= 0.95, "a good level: {v}, {top}");
        // nobody speaks: only its start is added
        let (v, _) = heard(true, -120.0, -66.0);
        assert!((-55.0..=-52.0).contains(&v), "a quiet room: {v}");
    }
}

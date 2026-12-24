//! How the sound listened to was, one line for the log when listening stops (22 Dec 2026: a laptop's microphone whose
//! driver cut parts of words out; the reports show from this line whether a microphone does that, without listening to
//! them): how loud the voice and the quiet around it are, and how often the sound stopped dead for a moment.
use crate::{FRAME, RATE, py_round};

/// Sound under this for 4 ms in a row has stopped (2 of a 16-bit sample's 32768 steps), or under a quarter of the
/// quiet's own level, for a microphone that is quieter than that.
const DEAD: f32 = 2.0 / 32768.0;
const CUT: usize = RATE / 250;

#[derive(Clone)]
pub struct SoundCheck {
    /// frames by their level, 1 dB each, from -120 dBFS to 0
    levels: [u32; 121],
    frames: u64,
    under: f32,
    run: usize,
    /// moments of 4 ms to half a second in which the sound had stopped
    pub cuts: u32,
    /// … and longer ones, in samples: a feed that is muted, or nothing plays
    silent: u64,
}

impl Default for SoundCheck {
    fn default() -> Self {
        SoundCheck { levels: [0; 121], frames: 0, under: DEAD, run: 0, cuts: 0, silent: 0 }
    }
}

impl SoundCheck {
    /// One frame as it came in (before the volume is evened out).
    pub fn feed(&mut self, x: &[f32]) {
        if x.is_empty() {
            return;
        }
        for v in x {
            if v.abs() < self.under {
                self.run += 1;
            } else {
                self.end();
            }
        }
        let rms = (x.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / x.len() as f64).sqrt();
        let db = if rms > 1e-6 { 20.0 * rms.log10() } else { -120.0 };
        self.levels[(db + 120.0).clamp(0.0, 120.0) as usize] += 1;
        self.frames += 1;
        if self.frames % 32 == 0 {
            let quiet = 10f64.powf(self.level(20.0) / 20.0);
            self.under = DEAD.min((quiet * 0.25) as f32).max(1e-7);
        }
    }
    fn end(&mut self) {
        if self.run >= RATE / 2 {
            self.silent += self.run as u64;
        } else if self.run >= CUT {
            self.cuts += 1;
        }
        self.run = 0;
    }
    /// The level (dBFS) that this share (%) of the sound is at or under.
    pub fn level(&self, share: f64) -> f64 {
        let want = (self.frames as f64 * share / 100.0).max(1.0);
        let mut n = 0.0;
        for (i, c) in self.levels.iter().enumerate() {
            n += *c as f64;
            if n >= want {
                return i as f64 - 120.0;
            }
        }
        0.0
    }
    pub fn seconds(&self) -> f64 {
        self.frames as f64 * FRAME as f64 / RATE as f64
    }
    /// The line for the log (None: under 5 s of sound says nothing).
    pub fn line(mut self) -> Option<String> {
        self.end();
        if self.seconds() < 5.0 {
            return None;
        }
        let silent = self.silent as f64 / RATE as f64;
        let still = if silent > 0.0 { format!("; no sound at all for {} s", py_round(silent, 1)) } else { String::new() };
        Some(format!("The sound in {} s of listening: the loudest at {:.0} dB, the quiet at {:.0} dB, {} short cuts{still}.", py_round(self.seconds(), 1), self.level(95.0), self.level(20.0), self.cuts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noise at this level (dBFS), and a voice (a tone) at -20 dBFS for the first second of every three.
    fn room(secs: usize, noise: f64) -> Vec<f32> {
        let (mut r, a) = (12345u32, 10f64.powf(noise / 20.0) * 3f64.sqrt());
        (0..RATE * secs)
            .map(|i| {
                r = r.wrapping_mul(1664525).wrapping_add(1013904223);
                let n = (r as f64 / u32::MAX as f64 * 2.0 - 1.0) * a;
                let v = if (i / RATE) % 3 == 0 { 0.1414 * (i as f64 * 0.12).sin() } else { 0.0 };
                (n + v) as f32
            })
            .collect()
    }
    fn look(x: &[f32]) -> SoundCheck {
        let mut c = SoundCheck::default();
        x.chunks(FRAME).for_each(|f| c.feed(f));
        c
    }

    #[test]
    fn a_whole_sound_and_one_with_holes() {
        for noise in [-50.0, -70.0, -90.0] {
            let c = look(&room(60, noise));
            assert_eq!(c.cuts, 0, "noise at {noise}");
            assert!((c.level(95.0) + 20.0).abs() < 2.5 && (c.level(20.0) - noise).abs() < 2.5, "{} {}", c.level(95.0), c.level(20.0));
        }
        // a hole of 3 to 21 ms every half second, as the laptop's driver made them
        let mut x = room(60, -72.0);
        for i in 0..120 {
            let n = RATE * (3 + i % 19) / 1000;
            x[RATE / 2 * i + 4000..][..n].fill(0.0);
        }
        let c = look(&x);
        assert!((108..=120).contains(&c.cuts), "{}", c.cuts);
        assert!(c.line().is_some_and(|l| l.contains("short cuts") && !l.contains("no sound at all")));
        // muted for 20 s: not a cut
        x[RATE * 30..RATE * 50].fill(0.0);
        let l = look(&x).line().unwrap_or_default();
        assert!(l.contains("no sound at all for 20"), "{l}");
        assert!(look(&room(4, -60.0)).line().is_none());
    }
}

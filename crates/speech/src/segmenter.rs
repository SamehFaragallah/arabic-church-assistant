//! Sentence cutting (the old engine's `asr.py` Segmenter). Collects the frames of one stretch of speech. Gives
//! a partial every ~0.7 s while someone speaks (live preview), and a final after a short pause, or after max_len seconds
//! without one: then it cuts at the quietest moment of the last few seconds, between two words.
use crate::FRAME_S;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Partial,
    Final,
}

/// A piece of speech: (kind, sentence id, its sound, when it started on the caller's clock).
#[derive(Clone, Debug)]
pub struct Piece {
    pub kind: Kind,
    pub id: u64,
    pub audio: Vec<f32>,
    pub started: f64,
}

pub struct Segmenter {
    end_frames: usize,
    max_frames: usize,
    start_p: f64,
    cont_p: f64,
    partial_frames: usize,
    pub seg_id: u64,
    frames: Vec<Vec<f32>>,
    probs: Vec<f64>,
    pre: Vec<Vec<f32>>,
    in_speech: bool,
    silence: usize,
    speech: usize,
    since_partial: usize,
    started_at: f64,
}

const PRE: usize = 10; // 0.32 s kept from before the speech starts
const POST: usize = 6; // 0.19 s kept after it ends
const MIN_SPEECH: usize = 8; // shorter sounds are coughs and clicks

fn join(frames: &[Vec<f32>]) -> Vec<f32> {
    frames.concat()
}

impl Default for Segmenter {
    fn default() -> Self {
        Segmenter::new(0.5, 15.0, 0.5, 0.7)
    }
}

impl Segmenter {
    pub fn new(pause: f64, max_len: f64, sensitivity: f64, partial_every: f64) -> Segmenter {
        let mut s = Segmenter {
            end_frames: 0,
            max_frames: 0,
            start_p: 0.5,
            cont_p: 0.35,
            partial_frames: 0,
            seg_id: 0,
            frames: vec![],
            probs: vec![],
            pre: vec![],
            in_speech: false,
            silence: 0,
            speech: 0,
            since_partial: 0,
            started_at: 0.0,
        };
        s.configure(Some(pause), Some(max_len), Some(sensitivity), Some(partial_every));
        s
    }

    pub fn configure(&mut self, pause: Option<f64>, max_len: Option<f64>, sensitivity: Option<f64>, partial_every: Option<f64>) {
        if let Some(p) = pause {
            self.end_frames = ((p / FRAME_S).round_ties_even() as i64).max(6) as usize;
        }
        if let Some(m) = max_len {
            self.max_frames = (m / FRAME_S).max(0.0) as usize;
        }
        if let Some(s) = sensitivity {
            let s = s.clamp(0.1, 0.9);
            self.start_p = 1.0 - s; // sensitivity 0.5 -> starts at 0.5
            self.cont_p = 0.15f64.max(self.start_p - 0.15);
        }
        if let Some(e) = partial_every {
            self.partial_frames = ((e / FRAME_S).max(0.0) as usize).max(10);
        }
    }

    pub fn reset(&mut self) {
        self.frames.clear();
        self.probs.clear();
        self.pre.clear();
        self.in_speech = false;
        self.silence = 0;
        self.speech = 0;
        self.since_partial = 0;
        self.started_at = 0.0;
    }

    pub fn in_speech(&self) -> bool {
        self.in_speech
    }

    // (Singing over a band, which the voice detector mostly takes for no voice, reaches the model through the
    // pipeline: it gives such frames the sound-kind network's chance of singing (kind.rs), since 3.4.30. The way of
    // 14-15 Dec 2026, any sound over -50 dB counted as voice while the music meter heard a band, in 8-second pieces, was
    // measured against it on 21 Dec: our church's singing 45.9 % word errors against 19.9 %, song videos 70.9 against
    // 24.6, a band before the singing 200 (words made up over the band) against 30.)
    pub fn feed(&mut self, frame: &[f32], prob: f64, now: f64) -> Vec<Piece> {
        let mut out = vec![];
        if !self.in_speech {
            self.pre.push(frame.to_vec());
            if self.pre.len() > PRE {
                self.pre.remove(0);
            }
            if prob >= self.start_p {
                self.in_speech = true;
                self.seg_id += 1;
                self.frames = std::mem::take(&mut self.pre);
                self.probs = vec![0.0; self.frames.len() - 1];
                self.probs.push(prob);
                self.speech = 1;
                self.silence = 0;
                self.since_partial = 0;
                self.started_at = now - self.frames.len() as f64 * FRAME_S;
            }
            return out;
        }
        self.frames.push(frame.to_vec());
        self.probs.push(prob);
        self.since_partial += 1;
        if prob >= self.cont_p {
            self.silence = 0;
            self.speech += 1;
        } else {
            self.silence += 1;
        }
        if self.silence >= self.end_frames {
            let keep = (self.frames.len() - self.silence + POST).min(self.frames.len());
            if self.speech >= MIN_SPEECH {
                out.push(Piece { kind: Kind::Final, id: self.seg_id, audio: join(&self.frames[..keep]), started: self.started_at });
            }
            let tail: Vec<Vec<f32>> = self.frames[self.frames.len().saturating_sub(PRE)..].to_vec();
            self.reset();
            self.pre = tail;
            return out;
        }
        if self.frames.len() >= self.max_frames {
            // no pause for a long time: cut at the quietest moment of the last 4 seconds
            let look = (self.frames.len() - 1).min((4.0 / FRAME_S) as usize);
            let lo = ((3.0 / FRAME_S) as usize).max(self.frames.len() - look);
            let cut = lo + argmin_smoothed(&self.probs[lo.min(self.probs.len())..]) + 1;
            let cut = cut.min(self.frames.len());
            out.push(Piece { kind: Kind::Final, id: self.seg_id, audio: join(&self.frames[..cut]), started: self.started_at });
            let rest = self.frames.split_off(cut);
            let rest_p = self.probs.split_off(cut.min(self.probs.len()));
            self.seg_id += 1;
            self.started_at += cut as f64 * FRAME_S;
            self.frames = rest;
            self.speech = rest_p.iter().filter(|&&p| p >= self.cont_p).count();
            self.probs = rest_p;
            self.since_partial = 0;
            return out;
        }
        if self.since_partial >= self.partial_frames && self.speech >= 12 {
            self.since_partial = 0;
            out.push(Piece { kind: Kind::Partial, id: self.seg_id, audio: join(&self.frames), started: self.started_at });
        }
        out
    }

    /// The sentence being said, as far as it was heard: live words out of turn (none while live words are off).
    pub fn so_far(&mut self) -> Option<Piece> {
        if !self.in_speech || self.speech < 12 || self.partial_frames >= self.max_frames {
            return None;
        }
        self.since_partial = 0;
        Some(Piece { kind: Kind::Partial, id: self.seg_id, audio: join(&self.frames), started: self.started_at })
    }

    pub fn flush(&mut self) -> Vec<Piece> {
        let mut out = vec![];
        if self.in_speech && self.speech >= MIN_SPEECH {
            out.push(Piece { kind: Kind::Final, id: self.seg_id, audio: join(&self.frames), started: self.started_at });
        }
        self.reset();
        out
    }
}

/// `np.argmin(np.convolve(p, np.ones(5) / 5, mode="same"))`, summed in numpy's order (each output from 0, left to
/// right), so ties fall the same way.
fn argmin_smoothed(p: &[f64]) -> usize {
    let n = p.len();
    if n == 0 {
        return 0;
    }
    let k = 1.0 / 5.0;
    let (mut best, mut at) = (f64::INFINITY, 0);
    for i in 0..n {
        let mut s = 0.0;
        for j in i.saturating_sub(2)..(i + 3).min(n) {
            s += p[j] * k;
        }
        if s < best {
            best = s;
            at = i;
        }
    }
    at
}

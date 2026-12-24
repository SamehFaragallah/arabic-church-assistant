//! The voice detector: Silero VAD (MIT licence), the chance that a 32 ms frame holds speech. Unlike a loudness
//! threshold it isn't fooled by music, the PA system's hum or the room getting louder. Run by our own code (aca-detect,
//! pure Rust; tract before 21 Dec 2026) where the old engine used onnxruntime: within 0.00002 of it on real sound.
use std::path::Path;

use aca_detect::Net;

pub struct VoiceDetector {
    net: Net,
    h: Vec<f32>,
    c: Vec<f32>,
    ctx: Vec<f32>,
}

impl VoiceDetector {
    pub fn load(path: &Path) -> Result<VoiceDetector, String> {
        let net = Net::load(path, &[&[1, 576], &[1, 1, 128], &[1, 1, 128]]).map_err(|e| format!("{}: {e}", path.display()))?;
        let sizes: Vec<usize> = net.outputs().iter().map(|(_, s)| s.iter().product()).collect();
        if sizes.len() != 3 || sizes[0] < 1 || sizes[1] != 128 || sizes[2] != 128 {
            return Err(format!("{}: not the voice detector (its outputs are {:?})", path.display(), net.outputs()));
        }
        Ok(VoiceDetector { net, h: vec![0.0; 128], c: vec![0.0; 128], ctx: vec![0.0; 64] })
    }

    pub fn reset(&mut self) {
        self.h = vec![0.0; 128];
        self.c = vec![0.0; 128];
        self.ctx = vec![0.0; 64];
    }

    /// The chance of speech in one frame of 512 samples.
    pub fn prob(&mut self, frame: &[f32]) -> Result<f32, String> {
        let mut x = self.ctx.clone();
        x.extend_from_slice(frame);
        x.resize(576, 0.0);
        let mut out = self.net.run(&[&x, &self.h, &self.c])?.into_iter();
        let p = out.next().and_then(|v| v.first().copied()).unwrap_or(0.0);
        if let (Some(h), Some(c)) = (out.next(), out.next()) {
            self.h = h;
            self.c = c;
        }
        if frame.len() >= 64 {
            self.ctx = frame[frame.len() - 64..].to_vec();
        }
        Ok(p)
    }
}

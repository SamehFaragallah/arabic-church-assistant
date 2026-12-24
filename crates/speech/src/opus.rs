//! Opus through `unsafe-libopus` (libopus 1.3 turned into Rust: it builds on Windows and macOS with no C compiler or
//! cmake). The recordings are encoded with it, as the old engine's were with libopus through PyAV, and phones' spoken
//! commands (WebM or Ogg Opus) are decoded with it.
use unsafe_libopus::{
    OPUS_APPLICATION_AUDIO, OPUS_GET_LOOKAHEAD_REQUEST, OPUS_SET_BITRATE_REQUEST, OPUS_SET_COMPLEXITY_REQUEST, OPUS_SET_VBR_REQUEST, OpusDecoder,
    OpusEncoder, opus_decode_float, opus_decoder_create, opus_decoder_destroy, opus_encode, opus_encoder_create, opus_encoder_ctl,
    opus_encoder_destroy,
};

pub struct Encoder {
    st: *mut OpusEncoder,
    ch: usize,
}

// (the state is only ever used by one thread at a time: the recorder's)
unsafe impl Send for Encoder {}

impl Encoder {
    /// As ffmpeg's libopus encoder: application "audio", variable bit rate, complexity 10.
    pub fn new(rate: u32, ch: usize, bitrate: i32) -> Result<Encoder, String> {
        let mut err = 0;
        // SAFETY: plain construction; the state is freed in Drop.
        let st = unsafe { opus_encoder_create(rate as i32, ch as i32, OPUS_APPLICATION_AUDIO, &mut err) };
        if st.is_null() || err != 0 {
            return Err(format!("the Opus encoder could not be made ({err})"));
        }
        // SAFETY: `st` is a live encoder.
        unsafe {
            opus_encoder_ctl!(st, OPUS_SET_BITRATE_REQUEST, bitrate);
            opus_encoder_ctl!(st, OPUS_SET_VBR_REQUEST, 1);
            opus_encoder_ctl!(st, OPUS_SET_COMPLEXITY_REQUEST, 10);
        }
        Ok(Encoder { st, ch })
    }

    /// Samples (at the encoder's rate) it holds back: the decoder skips them (the Ogg header's pre-skip).
    pub fn lookahead(&self) -> usize {
        let mut v: i32 = 0;
        // SAFETY: `st` is a live encoder; the request writes one i32.
        unsafe { opus_encoder_ctl!(self.st, OPUS_GET_LOOKAHEAD_REQUEST, &mut v) };
        v.max(0) as usize
    }

    /// One frame (20 ms: 320 samples a channel at 16 kHz), interleaved -> one packet.
    pub fn encode(&mut self, pcm: &[i16]) -> Result<Vec<u8>, String> {
        let mut out = vec![0u8; 4000];
        // SAFETY: the buffers are as long as said.
        let n = unsafe { opus_encode(self.st, pcm.as_ptr(), (pcm.len() / self.ch) as i32, out.as_mut_ptr(), out.len() as i32) };
        if n < 0 {
            return Err(format!("Opus could not encode ({n})"));
        }
        out.truncate(n as usize);
        Ok(out)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: made by opus_encoder_create, freed once.
        unsafe { opus_encoder_destroy(self.st) }
    }
}

pub struct Decoder {
    st: *mut OpusDecoder,
    ch: usize,
}

unsafe impl Send for Decoder {}

impl Decoder {
    /// rate: 8, 12, 16, 24 or 48 kHz (the packets are decoded at that rate).
    pub fn new(rate: u32, ch: usize) -> Result<Decoder, String> {
        let mut err = 0;
        let ch = ch.clamp(1, 2);
        // SAFETY: plain construction; freed in Drop.
        let st = unsafe { opus_decoder_create(rate as i32, ch as i32, &mut err) };
        if st.is_null() || err != 0 {
            return Err(format!("the Opus decoder could not be made ({err})"));
        }
        Ok(Decoder { st, ch })
    }

    pub fn channels(&self) -> usize {
        self.ch
    }

    /// One packet -> samples, interleaved.
    pub fn decode(&mut self, packet: &[u8]) -> Result<Vec<f32>, String> {
        let max = 5760; // 120 ms at 48 kHz: the longest packet
        let mut out = vec![0f32; max * self.ch];
        // SAFETY: the buffers are as long as said.
        let n = unsafe { opus_decode_float(self.st, packet.as_ptr(), packet.len() as i32, out.as_mut_ptr(), max as i32, 0) };
        if n < 0 {
            return Err(format!("Opus could not decode ({n})"));
        }
        out.truncate(n as usize * self.ch);
        Ok(out)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: made by opus_decoder_create, freed once.
        unsafe { opus_decoder_destroy(self.st) }
    }
}

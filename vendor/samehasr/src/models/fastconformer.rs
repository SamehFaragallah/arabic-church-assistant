//! NVIDIA's FastConformer with an RNN-T head, as cache-aware streaming models use it (Nemotron 3.5 ASR Streaming
//! and its fine-tunes). Every size comes from the file; the language prompt network is used when present.
//!
//! Streaming follows the reference (NeMo / transformers) exactly: every cache keeps the real earlier frames (the
//! depthwise convolution's 8, the attention's 56, the sub-sampling's 1), so a stream gives the same encoder output
//! as the whole clip run with the "chunked_limited" attention mask. The prediction network's state is kept across
//! turns; a turn ends by feeding silence until the last word has had its look-ahead.

use std::sync::Arc;

use crate::audio::{Mel, MelStream, Norm};
use crate::boost::Vocab;
use crate::cpu;
use crate::prof::span;
use crate::gguf::Gguf;
use crate::tensor::Weight;

pub struct Lin {
    pub w: Weight,
    pub b: Option<Vec<f32>>,
}

impl Lin {
    fn load(g: &Arc<Gguf>, name: &str) -> Result<Lin, String> {
        Ok(Lin { w: g.weight(&format!("{name}.weight"))?, b: g.f32s_opt(&format!("{name}.bias")) })
    }
    pub fn fwd(&self, x: &[f32], m: usize, y: &mut [f32]) {
        cpu::matmul(x, m, &self.w, self.b.as_deref(), y);
    }
    pub fn out(&self) -> usize {
        self.w.rows
    }
}

struct Norm2 {
    w: Vec<f32>,
    b: Option<Vec<f32>>,
}

impl Norm2 {
    fn load(g: &Gguf, name: &str) -> Result<Norm2, String> {
        Ok(Norm2 { w: g.f32s(&format!("{name}.weight"))?, b: g.f32s_opt(&format!("{name}.bias")) })
    }
    fn apply_to(&self, x: &[f32], out: &mut [f32], cols: usize) {
        cpu::layer_norm_to(x, out, cols, &self.w, self.b.as_deref(), 1e-5);
    }
    fn apply(&self, x: &mut [f32], cols: usize) {
        cpu::layer_norm(x, cols, &self.w, self.b.as_deref(), 1e-5);
    }
}

struct Layer {
    norm_ff1: Norm2,
    ff1: (Lin, Lin),
    norm_att: Norm2,
    q: Lin,
    k: Lin,
    v: Lin,
    o: Lin,
    bias_u: Vec<f32>,
    bias_v: Vec<f32>,
    norm_conv: Norm2,
    pw1: Lin,
    dw: Vec<f32>, // [c x k]
    dw_b: Option<Vec<f32>>,
    conv_ln: Norm2,
    pw2: Lin,
    norm_ff2: Norm2,
    ff2: (Lin, Lin),
    norm_out: Norm2,
    /// the position keys W_pos * pe(d) for every distance d the chunks can meet (row = d + rel_off)
    rel: Vec<f32>,
}

pub struct Config {
    pub d: usize,
    pub layers: usize,
    pub heads: usize,
    pub head_dim: usize,
    pub ff: usize,
    pub kernel: usize,
    pub sub_channels: usize,
    pub n_mels: usize,
    pub left: usize,
    pub rights: Vec<usize>,
    pub pred_hidden: usize,
    pub pred_layers: usize,
    pub vocab: usize,
    pub blank: usize,
    pub n_prompts: usize,
    pub max_symbols: usize,
}

pub struct FastConformer {
    pub cfg: Config,
    pub mel: Mel,
    pre_conv: Vec<(Vec<f32>, Vec<f32>)>, // conv.0, .2, .3, .5, .6 (weights, bias)
    pre_pw: Vec<Weight>,                  // conv.3 and conv.6 as matrices
    pre_out: Lin,
    layers: Vec<Layer>,
    prompt1: Option<Lin>,
    prompt2: Option<Lin>,
    enc_proj: Lin,
    embed: Weight,
    lstm: Vec<(Weight, Weight, Vec<f32>)>, // w_ih, w_hh, b_ih + b_hh
    pred_proj: Lin,
    joint_out: Lin,
    pub pieces: Vec<String>,
    pub langs: Vec<(String, usize)>,
    rel_off: usize, // distances from -rel_off
    /// most chunks run together
    pub max_block: usize,
    /// the pieces as phrase boosting compares them (made the first time a phrase list is used)
    boost_vocab: std::sync::OnceLock<Vocab>,
    #[cfg(feature = "gpu")]
    gpu: Option<GpuNem>,
}

#[path = "rnnt_beam.rs"]
mod beam;
pub use beam::Beam;

impl FastConformer {
    pub fn load(g: &Arc<Gguf>) -> Result<FastConformer, String> {
        let a = "nemotron";
        let d = g.u_or(&format!("{a}.d_model"), 1024);
        let heads = g.u_or(&format!("{a}.n_heads"), 8);
        let cfg = Config {
            d,
            layers: g.u_or(&format!("{a}.n_layers"), 24),
            heads,
            head_dim: g.u_or(&format!("{a}.head_dim"), d / heads),
            ff: g.u_or(&format!("{a}.ff_dim"), 4 * d),
            kernel: g.u_or(&format!("{a}.conv_kernel"), 9),
            sub_channels: g.u_or(&format!("{a}.subsampling_channels"), 256),
            n_mels: g.u_or(&format!("{a}.n_mels"), 128),
            left: *g.ints(&format!("{a}.att_context_left")).first().unwrap_or(&56) as usize,
            rights: {
                let r = g.ints(&format!("{a}.att_context_right"));
                if r.is_empty() { vec![3, 0, 6, 13] } else { r.iter().map(|&v| v as usize).collect() }
            },
            pred_hidden: g.u_or(&format!("{a}.pred_hidden"), 640),
            pred_layers: g.u_or(&format!("{a}.pred_layers"), 2),
            vocab: g.u_or(&format!("{a}.vocab_size"), 13087),
            blank: g.u_or(&format!("{a}.blank_id"), 13087),
            n_prompts: g.u_or(&format!("{a}.num_prompts"), 0),
            max_symbols: 10,
        };
        if g.u_or(&format!("{a}.subsampling_factor"), 8) != 8 || !g.b_or(&format!("{a}.causal_downsampling"), true) {
            return Err("only causal 8x sub-sampling is supported for this family".into());
        }
        let n_fft = g.u_or(&format!("{a}.n_fft"), 512);
        let hop = g.u_or(&format!("{a}.hop_length"), 160);
        let win = g.f32s_opt("preprocessor.window").unwrap_or_else(|| Mel::hann(g.u_or(&format!("{a}.win_length"), 400)));
        let fb = g.f32s("preprocessor.fb")?;
        let mel = Mel::new(n_fft, hop, &win, &fb, cfg.n_mels, 0.97, 2f32.powi(-24), Norm::None);

        let mut pre_conv = vec![];
        for i in [0, 2, 3, 5, 6] {
            pre_conv.push((g.f32s(&format!("encoder.pre.conv.{i}.weight"))?, g.f32s(&format!("encoder.pre.conv.{i}.bias"))?));
        }
        let ch = cfg.sub_channels;
        let pre_pw = vec![g.weight_as("encoder.pre.conv.3.weight", ch, ch)?, g.weight_as("encoder.pre.conv.6.weight", ch, ch)?];
        let pre_out = Lin::load(g, "encoder.pre.out")?;
        let max_right = *cfg.rights.iter().max().unwrap_or(&13);
        let rel_off = max_right; // distances from -(max chunk - 1) = -max_right
        let rel_n = rel_off + cfg.left + max_right + 1; // .. up to left + max_right
        let mut layers = Vec::with_capacity(cfg.layers);
        for l in 0..cfg.layers {
            let p = format!("encoder.layers.{l}");
            let pos = g.weight(&format!("{p}.attn.pos.weight"))?;
            let rel = rel_table(&pos, d, rel_off, rel_n);
            let lw = Layer {
                norm_ff1: Norm2::load(g, &format!("{p}.norm_ff1"))?,
                ff1: (Lin::load(g, &format!("{p}.ff1.linear1"))?, Lin::load(g, &format!("{p}.ff1.linear2"))?),
                norm_att: Norm2::load(g, &format!("{p}.norm_attn"))?,
                q: Lin::load(g, &format!("{p}.attn.q"))?,
                k: Lin::load(g, &format!("{p}.attn.k"))?,
                v: Lin::load(g, &format!("{p}.attn.v"))?,
                o: Lin::load(g, &format!("{p}.attn.out"))?,
                bias_u: g.f32s(&format!("{p}.attn.pos_bias_u"))?,
                bias_v: g.f32s(&format!("{p}.attn.pos_bias_v"))?,
                norm_conv: Norm2::load(g, &format!("{p}.norm_conv"))?,
                pw1: Lin::load(g, &format!("{p}.conv.pw1"))?,
                dw: g.f32s(&format!("{p}.conv.dw.weight"))?,
                dw_b: g.f32s_opt(&format!("{p}.conv.dw.bias")),
                conv_ln: Norm2::load(g, &format!("{p}.conv.ln"))?,
                pw2: Lin::load(g, &format!("{p}.conv.pw2"))?,
                norm_ff2: Norm2::load(g, &format!("{p}.norm_ff2"))?,
                ff2: (Lin::load(g, &format!("{p}.ff2.linear1"))?, Lin::load(g, &format!("{p}.ff2.linear2"))?),
                norm_out: Norm2::load(g, &format!("{p}.norm_out"))?,
                rel,
            };
            layers.push(lw);
        }
        let (prompt1, prompt2) = if g.has("prompt_kernel.0.weight") {
            (Some(Lin::load(g, "prompt_kernel.0")?), Some(Lin::load(g, "prompt_kernel.2")?))
        } else {
            (None, None)
        };
        let mut lstm = vec![];
        for l in 0..cfg.pred_layers {
            let mut b = g.f32s(&format!("decoder.lstm.{l}.b_ih"))?;
            let b2 = g.f32s(&format!("decoder.lstm.{l}.b_hh"))?;
            for (x, y) in b.iter_mut().zip(&b2) {
                *x += y;
            }
            lstm.push((g.weight(&format!("decoder.lstm.{l}.w_ih"))?, g.weight(&format!("decoder.lstm.{l}.w_hh"))?, b));
        }
        let pieces = g.strs("tokenizer.ggml.tokens");
        let names = g.strs(&format!("{a}.prompt_langs"));
        let ids = g.ints(&format!("{a}.prompt_ids"));
        let langs = names.into_iter().zip(ids).map(|(n, i)| (n, i as usize)).collect();
        Ok(FastConformer {
            mel,
            pre_conv,
            pre_pw,
            pre_out,
            layers,
            prompt1,
            prompt2,
            enc_proj: Lin::load(g, "joint.enc")?,
            embed: g.weight("decoder.embed.weight")?,
            lstm,
            pred_proj: Lin::load(g, "joint.pred")?,
            joint_out: Lin::load(g, "joint.out")?,
            pieces,
            langs,
            rel_off,
            max_block: 64,
            boost_vocab: std::sync::OnceLock::new(),
            #[cfg(feature = "gpu")]
            gpu: None,
            cfg,
        })
    }

    /// Samples of sound in one encoder frame (8 feature frames).
    pub fn frame_samples(&self) -> usize {
        self.mel.hop * 8
    }

    /// The prompt id for a language ("ar", "ar-AR", "en", "auto"...).
    pub fn prompt_id(&self, lang: &str) -> Option<usize> {
        if self.cfg.n_prompts == 0 {
            return None;
        }
        let l = lang.trim();
        let find = |k: &str| self.langs.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|&(_, i)| i);
        if let Some(i) = find(l).or_else(|| find(l.split(['-', '_']).next().unwrap_or(""))) {
            return Some(i);
        }
        if !l.is_empty() && !l.eq_ignore_ascii_case("auto") {
            crate::warn_once(&format!("language '{l}' is not one this model knows: it listens for any language instead"));
        }
        find("auto").or(Some(101))
    }

    pub fn new_stream(&self, right: usize, lang: &str) -> Stream {
        let c = &self.cfg;
        let right = if c.rights.contains(&right) { right } else { c.rights[0] };
        let mut s = Stream {
            mel: MelStream::new(&self.mel),
            feats: Vec::new(),
            first: true,
            right,
            pre_cache: vec![Vec::new(); 3],
            kc: vec![Vec::new(); c.layers],
            vc: vec![Vec::new(); c.layers],
            cc: vec![vec![0f32; (c.kernel - 1) * c.d]; c.layers],
            prompt: self.prompt_id(lang),
            h: vec![vec![0f32; c.pred_hidden]; c.pred_layers],
            cst: vec![vec![0f32; c.pred_hidden]; c.pred_layers],
            g: vec![0f32; c.pred_hidden],
            last: c.blank,
            frames: 0,
            tokens: Vec::new(),
            token_probs: Vec::new(),
            token_frames: Vec::new(),
            audio_in: 0,
            restrict: None,
            beam: None,
            live_margin: None,
            live_lag: None,
            #[cfg(feature = "gpu")]
            gs: None,
        };
        self.pred_step(&mut s, c.blank);
        s
    }

    /// Feed sound (16 kHz mono); runs every complete chunk. Returns the tokens added.
    pub fn push(&self, s: &mut Stream, audio: &[f32]) -> Vec<u32> {
        s.audio_in += audio.len();
        let mut f = std::mem::take(&mut s.feats);
        let sp = span(0);
        s.mel.push(&self.mel, audio, &mut f);
        drop(sp);
        s.feats = f;
        let before = s.tokens.len();
        loop {
            // every complete chunk waiting goes through together (the same result as one by one; far less overhead
            // when a whole file or a backlog is there)
            let nm = self.cfg.n_mels;
            let have = s.feats.len() / nm;
            let mut take = 0;
            let mut n = 0;
            let mut first = s.first;
            while n < self.max_block {
                let need = if first { 1 + 8 * s.right } else { 8 * (s.right + 1) };
                if take + need > have {
                    break;
                }
                take += need;
                n += 1;
                first = false;
            }
            if n == 0 {
                break;
            }
            let block: Vec<f32> = s.feats.drain(..take * nm).collect();
            self.run_chunk(s, &block, take);
        }
        s.tokens[before..].to_vec()
    }

    /// Ends a turn: silence is fed until every real frame has been through a chunk and `tail_ms` more have passed
    /// (the model often writes a word's last piece a few frames after it ends). The state is kept.
    pub fn finish(&self, s: &mut Stream, tail_ms: usize) -> Vec<u32> {
        let before = s.tokens.len();
        let hop = self.mel.hop;
        let nm = self.cfg.n_mels;
        // frames the real sound fills, frames already through a chunk, then the tail
        let real = s.mel.samples() / hop;
        let done = s.mel.frames_made() - s.feats.len() / nm;
        let want = real.saturating_sub(done) + tail_ms * 16 / hop;
        if want == 0 {
            self.beam_end_turn(s, true);
            return s.tokens[before..].to_vec();
        }
        let (mut got, mut first) = (0, s.first);
        while got < want {
            got += if first { 1 + 8 * s.right } else { 8 * (s.right + 1) };
            first = false;
        }
        let target = done + got; // frames that must exist
        // frame f needs the samples up to f * hop + (window end - n_fft / 2)
        let need = (target - 1) * hop + self.mel.n_fft / 2;
        let pad = need.saturating_sub(s.mel.samples());
        s.mel.silence_follows();
        self.push(s, &vec![0f32; pad]);
        self.beam_end_turn(s, true);
        s.tokens[before..].to_vec()
    }

    fn run_chunk(&self, s: &mut Stream, mel: &[f32], tm: usize) {
        self.run_block(s, mel, tm, false)
    }

    /// `last`: the end of a whole recording: each sub-sampling stage gets the one frame of right padding the
    /// whole-clip reference uses, and the last chunk may be short.
    fn run_block(&self, s: &mut Stream, mel: &[f32], tm: usize, last: bool) {
        let c = &self.cfg;
        let d = c.d;
        // ---- sub-sampling (channels last: [t x f x ch])
        let ch = c.sub_channels;
        let sp = span(1);
        let first = s.first;
        s.first = false;
        let mut x = mel.to_vec();
        let (mut t, mut f, mut cin) = (tm, c.n_mels, 1usize);
        for (stage, ci) in [(0usize, 0usize), (1, 1), (2, 3)] {
            // left context: 2 zero frames on the first chunk, else the cached last input frame
            let left = if first { vec![0f32; 2 * f * cin] } else { s.pre_cache[stage].clone() };
            let lf = left.len() / (f * cin);
            let mut inp = left;
            inp.extend_from_slice(&x);
            s.pre_cache[stage] = x[(t - 1) * f * cin..t * f * cin].to_vec();
            let (w, b) = &self.pre_conv[ci];
            let groups = if cin == 1 { 1 } else { ch };
            let act: Option<fn(&mut [f32])> = if stage == 0 { Some(cpu::relu_here) } else { None };
            let (mut y, to, fo) = cpu::conv2d(&inp, lf + t, f, cin, w, b, ch, 3, 2, groups, 0, last as usize, 2, 1, act);
            if stage > 0 {
                // pointwise 1x1 after the depthwise one
                let pb = &self.pre_conv[ci + 1].1;
                let mut z = vec![0f32; to * fo * ch];
                cpu::matmul(&y, to * fo, &self.pre_pw[stage - 1], Some(pb), &mut z);
                y = z;
                cpu::relu(&mut y);
            }
            x = y;
            t = to;
            f = fo;
            cin = ch;
        }
        // [t x f x ch] -> [t x (ch*f)]
        let mut flat = vec![0f32; t * ch * f];
        for ti in 0..t {
            for fi in 0..f {
                for cc in 0..ch {
                    flat[ti * ch * f + cc * f + fi] = x[(ti * f + fi) * ch + cc];
                }
            }
        }
        let mut h = vec![0f32; t * d];
        self.pre_out.fwd(&flat, t, &mut h);
        drop(sp);
        // ---- conformer layers, prompt network and the encoder side of the joint
        #[cfg(feature = "gpu")]
        let on_gpu = self.gpu.is_some();
        #[cfg(not(feature = "gpu"))]
        let on_gpu = false;
        let enc = if on_gpu {
            #[cfg(feature = "gpu")]
            {
                let _sp = span(10);
                self.gpu_layers(s, &h, t)
            }
            #[cfg(not(feature = "gpu"))]
            unreachable!()
        } else {
            for (li, l) in self.layers.iter().enumerate() {
                self.layer(l, li, s, &mut h, t);
            }
            let _sp = span(6);
            self.encoder_out(&h, t, s.prompt)
        };
        if let Ok(p) = std::env::var("SAMEHASR_DUMP") {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(format!("{p}_enc.f32")).unwrap();
            f.write_all(&enc.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(format!("{p}_mel.f32")).unwrap();
            f.write_all(&mel.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        }
        // ---- RNN-T decoding (greedy, or beam search with phrase boosting when the stream has a beam)
        let _sp = span(7);
        if s.beam.is_some() {
            // (the vocabulary restriction is not used by the beam: it scores every piece)
            self.beam_frames(s, &enc, t);
            return;
        }
        for ti in 0..t {
            self.decode_frame(s, &enc[ti * c.pred_hidden..(ti + 1) * c.pred_hidden]);
            s.frames += 1;
        }
    }

    /// Ends a whole recording exactly as the whole-clip reference does: the frames the sound fills and no more, the
    /// last chunk short if it has to be. (A live turn ends with `finish`, which keeps the chunks whole.)
    pub fn finish_exact(&self, s: &mut Stream) {
        let hop = self.mel.hop;
        let nm = self.cfg.n_mels;
        let real = s.mel.samples() / hop;
        if real == 0 {
            self.beam_end_turn(s, true);
            return;
        }
        let need = (real - 1) * hop + self.mel.n_fft / 2;
        let pad = need.saturating_sub(s.mel.samples());
        s.mel.silence_follows();
        self.push(s, &vec![0f32; pad]);
        let done = s.mel.frames_made() - s.feats.len() / nm;
        if real > done {
            let left = real - done;
            let block: Vec<f32> = s.feats.drain(..left * nm).collect();
            self.run_block(s, &block, left, true);
        }
        s.feats.clear();
        self.beam_end_turn(s, true);
    }

    fn encoder_out(&self, h: &[f32], t: usize, prompt: Option<usize>) -> Vec<f32> {
        let c = &self.cfg;
        let d = c.d;
        let fused = match (&self.prompt1, &self.prompt2, prompt) {
            (Some(p1), Some(p2), Some(pid)) => {
                let np = c.n_prompts;
                let mut x = vec![0f32; t * (d + np)];
                for ti in 0..t {
                    x[ti * (d + np)..ti * (d + np) + d].copy_from_slice(&h[ti * d..(ti + 1) * d]);
                    x[ti * (d + np) + d + pid] = 1.0;
                }
                let mut a = vec![0f32; t * p1.out()];
                p1.fwd(&x, t, &mut a);
                cpu::relu(&mut a);
                let mut b = vec![0f32; t * d];
                p2.fwd(&a, t, &mut b);
                b
            }
            _ => h.to_vec(),
        };
        let mut e = vec![0f32; t * c.pred_hidden];
        self.enc_proj.fwd(&fused, t, &mut e);
        e
    }

    fn layer(&self, l: &Layer, li: usize, s: &mut Stream, x: &mut [f32], t: usize) {
        let c = &self.cfg;
        let d = c.d;
        let mut n = vec![0f32; t * d];
        // feed-forward 1 (half step)
        let sp = span(2);
        l.norm_ff1.apply_to(x, &mut n, d);
        let mut a = vec![0f32; t * c.ff];
        l.ff1.0.fwd(&n, t, &mut a);
        cpu::silu(&mut a);
        let mut b = vec![0f32; t * d];
        l.ff1.1.fwd(&a, t, &mut b);
        cpu::add_scaled(x, &b, 0.5);
        drop(sp);
        // self-attention with relative positions over [cache + chunk]
        let sp = span(3);
        l.norm_att.apply_to(x, &mut n, d);
        let mut q = vec![0f32; t * d];
        let mut k = vec![0f32; t * d];
        let mut v = vec![0f32; t * d];
        l.q.fwd(&n, t, &mut q);
        l.k.fwd(&n, t, &mut k);
        l.v.fwd(&n, t, &mut v);
        let mut kk = std::mem::take(&mut s.kc[li]);
        let mut vv = std::mem::take(&mut s.vc[li]);
        kk.extend_from_slice(&k);
        vv.extend_from_slice(&v);
        let tk = kk.len() / d;
        drop(sp);
        let sp = span(4);
        let att = self.rel_attention(l, &q, t, &kk, &vv, tk, s.right + 1);
        drop(sp);
        let sp = span(3);
        // keep the last `left` frames
        let keep = tk.min(c.left);
        s.kc[li] = kk[(tk - keep) * d..].to_vec();
        s.vc[li] = vv[(tk - keep) * d..].to_vec();
        l.o.fwd(&att, t, &mut b);
        cpu::add(x, &b);
        drop(sp);
        // convolution module
        let sp = span(5);
        l.norm_conv.apply_to(x, &mut n, d);
        let mut p = vec![0f32; t * 2 * d];
        l.pw1.fwd(&n, t, &mut p);
        let mut gl = vec![0f32; t * d];
        cpu::glu(&p, t, d, &mut gl);
        let kz = c.kernel - 1;
        let mut conv = vec![0f32; t * d];
        cpu::depthwise_conv1d(&gl, t, d, &l.dw, c.kernel, l.dw_b.as_deref(), &s.cc[li], 0, &mut conv);
        // new cache: the last k-1 frames of [old cache + this chunk] (the earlier frames carried over when the
        // chunk is shorter than the cache: CrispASR 0.8.59 zero-filled them)
        let mut all = std::mem::take(&mut s.cc[li]);
        all.extend_from_slice(&gl);
        let nfr = all.len() / d;
        s.cc[li] = all[(nfr - kz) * d..].to_vec();
        l.conv_ln.apply(&mut conv, d);
        cpu::silu(&mut conv);
        l.pw2.fwd(&conv, t, &mut b);
        cpu::add(x, &b);
        drop(sp);
        // feed-forward 2 (half step)
        let _sp = span(2);
        l.norm_ff2.apply_to(x, &mut n, d);
        l.ff2.0.fwd(&n, t, &mut a);
        cpu::silu(&mut a);
        l.ff2.1.fwd(&a, t, &mut b);
        cpu::add_scaled(x, &b, 0.5);
        l.norm_out.apply(x, d);
    }

    /// Transformer-XL attention: score(i, j) = ((q_i + u) . k_j + (q_i + v) . R(pos_i - pos_j)) / sqrt(dh)
    fn rel_attention(&self, l: &Layer, q: &[f32], t: usize, k: &[f32], v: &[f32], tk: usize, tc: usize) -> Vec<f32> {
        let c = &self.cfg;
        let (h, dh, d) = (c.heads, c.head_dim, c.d);
        let scale = 1.0 / (dh as f32).sqrt();
        let mut out = vec![0f32; t * d];
        let oo = cpu::Out::new(&mut out);
        cpu::par_for(t * h, |idx| {
            let o = unsafe { oo.part(idx * dh, dh) };
            let (i, hh) = (idx / h, idx % h);
            let qi = &q[i * d + hh * dh..i * d + hh * dh + dh];
            let mut qu = vec![0f32; dh];
            let mut qv = vec![0f32; dh];
            for e in 0..dh {
                qu[e] = qi[e] + l.bias_u[hh * dh + e];
                qv[e] = qi[e] + l.bias_v[hh * dh + e];
            }
            let cache = tk - t; // keys before this block
            let pos_i = cache + i;
            // chunked_limited: the query's own chunk and the `left` frames before it
            let ch = i / tc;
            let hi = (cache + (ch + 1) * tc).min(tk); // (the last chunk of a recording may be short)
            let lo = (cache + ch * tc).saturating_sub(c.left);
            let mut sc = vec![0f32; hi - lo];
            for j in lo..hi {
                let dist = pos_i as isize - j as isize;
                let r = (dist + self.rel_off as isize) as usize;
                let ac = cpu::simd::dot_f32(&qu, &k[j * d + hh * dh..j * d + hh * dh + dh]);
                let bd = cpu::simd::dot_f32(&qv, &l.rel[r * d + hh * dh..r * d + hh * dh + dh]);
                sc[j - lo] = (ac + bd) * scale;
            }
            cpu::softmax(&mut sc);
            o.fill(0.0);
            for j in lo..hi {
                cpu::simd::axpy(sc[j - lo], &v[j * d + hh * dh..j * d + hh * dh + dh], o);
            }
        });
        out
    }

    fn pred_step(&self, s: &mut Stream, tok: usize) {
        let _sp = span(8);
        let c = &self.cfg;
        let hdim = c.pred_hidden;
        let mut x = vec![0f32; hdim];
        if tok < self.embed.rows {
            self.embed.row_f32(tok, &mut x);
        }
        for (li, (wih, whh, b)) in self.lstm.iter().enumerate() {
            let mut g1 = vec![0f32; 4 * hdim];
            let mut g2 = vec![0f32; 4 * hdim];
            cpu::matmul(&x, 1, wih, Some(b), &mut g1);
            cpu::matmul(&s.h[li], 1, whh, None, &mut g2);
            let hs = &mut s.h[li];
            let cs = &mut s.cst[li];
            for e in 0..hdim {
                let i = cpu::sigmoid(g1[e] + g2[e]);
                let f = cpu::sigmoid(g1[hdim + e] + g2[hdim + e]);
                let gg = (g1[2 * hdim + e] + g2[2 * hdim + e]).tanh();
                let o = cpu::sigmoid(g1[3 * hdim + e] + g2[3 * hdim + e]);
                cs[e] = f * cs[e] + i * gg;
                hs[e] = o * cs[e].tanh();
            }
            x.copy_from_slice(hs);
        }
        let mut gout = vec![0f32; self.pred_proj.out()];
        self.pred_proj.fwd(&x, 1, &mut gout);
        s.g = gout;
    }

    fn decode_frame(&self, s: &mut Stream, enc: &[f32]) {
        let c = &self.cfg;
        let jh = enc.len();
        let mut z = vec![0f32; jh];
        for _ in 0..c.max_symbols {
            for e in 0..jh {
                z[e] = (enc[e] + s.g[e]).max(0.0);
            }
            let sp = span(9);
            let (tok, lg, ai) = match &s.restrict {
                Some(rows) => {
                    let mut lg = vec![0f32; rows.len()];
                    cpu::matmul_rows(&z, 1, &self.joint_out.w, rows, self.joint_out.b.as_deref(), &mut lg);
                    let ai = cpu::argmax(&lg).0;
                    (rows[ai] as usize, lg, ai)
                }
                None => {
                    let mut lg = vec![0f32; self.joint_out.out()];
                    self.joint_out.fwd(&z, 1, &mut lg);
                    let ai = cpu::argmax(&lg).0;
                    (ai, lg, ai)
                }
            };
            drop(sp);
            if tok == c.blank {
                break;
            }
            s.tokens.push(tok as u32);
            s.token_probs.push(cpu::log_softmax_at(&lg, ai).exp());
            s.token_frames.push(s.frames as u32);
            s.last = tok;
            self.pred_step(s, tok);
        }
    }

    /// Forgets the tokens before `n` (finished turns), so a stream of hours keeps a small record.
    pub fn forget_before(s: &mut Stream, n: usize) {
        let n = n.min(s.tokens.len());
        s.tokens.drain(..n);
        s.token_probs.drain(..n.min(s.token_probs.len()));
        s.token_frames.drain(..n.min(s.token_frames.len()));
    }

    /// Text of tokens: pieces joined, "▁" as a space, language tags such as <ar-AR> taken out.
    pub fn detok(&self, toks: &[u32]) -> String {
        let mut s = String::new();
        for &t in toks {
            if let Some(p) = self.pieces.get(t as usize) {
                if is_tag(p) {
                    s.push(' ');
                    continue;
                }
                s.push_str(&p.replace('\u{2581}', " "));
            }
        }
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Restrict the output to the pieces of some scripts (e.g. Arabic + Latin): fewer rows of the joint to compute.
    pub fn vocab_rows(&self, keep: impl Fn(&str) -> bool) -> Vec<u32> {
        let mut rows: Vec<u32> = self.pieces.iter().enumerate().filter(|(_, p)| keep(p)).map(|(i, _)| i as u32).collect();
        rows.push(self.cfg.blank as u32);
        rows
    }

    /// Whole clip, through the same streaming path (so offline tests match live use).
    pub fn transcribe(&self, audio: &[f32], lang: &str, right: usize, tail_ms: usize) -> (String, Vec<u32>) {
        let mut s = self.new_stream(right, lang);
        self.push(&mut s, audio);
        if tail_ms == 0 {
            self.finish_exact(&mut s);
        } else {
            self.finish(&mut s, tail_ms);
        }
        (self.detok(&s.tokens), s.tokens.clone())
    }
}

/// A piece that is not text: a language tag such as <ar-AR>, or <unk> (written for characters the tokenizer lacks).
pub fn is_tag(p: &str) -> bool {
    let b = p.as_bytes();
    p == "<unk>" || (b.len() >= 6 && b[0] == b'<' && b[b.len() - 1] == b'>' && p[1..p.len() - 1].contains('-') && !p.contains('|'))
}

fn rel_table(pos: &Weight, d: usize, off: usize, n: usize) -> Vec<f32> {
    // pe(dist) interleaves sin and cos: pe[2i] = sin(dist * f_i), pe[2i + 1] = cos(dist * f_i), f_i = 10000^(-2i/d)
    let mut pe = vec![0f32; n * d];
    for r in 0..n {
        let dist = r as f32 - off as f32;
        for i in 0..d / 2 {
            let f = 1.0 / 10000f32.powf((2 * i) as f32 / d as f32);
            let a = dist * f;
            pe[r * d + 2 * i] = a.sin();
            pe[r * d + 2 * i + 1] = a.cos();
        }
    }
    let mut out = vec![0f32; n * d];
    cpu::matmul(&pe, n, pos, None, &mut out);
    out
}

pub struct Stream {
    mel: MelStream,
    feats: Vec<f32>,
    first: bool,
    pub right: usize,
    pre_cache: Vec<Vec<f32>>,
    kc: Vec<Vec<f32>>,
    vc: Vec<Vec<f32>>,
    cc: Vec<Vec<f32>>,
    pub prompt: Option<usize>,
    h: Vec<Vec<f32>>,
    cst: Vec<Vec<f32>>,
    g: Vec<f32>,
    last: usize,
    pub frames: usize,
    pub tokens: Vec<u32>,
    pub token_probs: Vec<f32>,
    pub token_frames: Vec<u32>,
    pub audio_in: usize,
    pub restrict: Option<Vec<u32>>,
    /// beam search and phrase boosting (None: greedy decoding); set with FastConformer::set_decoding
    pub beam: Option<Box<Beam>>,
    /// a live stream: the beam's words are settled once the hypotheses within this margin (log-probability) of the
    /// best agree (None: once every hypothesis does, as for a whole recording)
    pub live_margin: Option<f32>,
    /// a live stream: the best hypothesis's pieces written this many frames ago or more are settled even while likely
    /// hypotheses still disagree about them (None: no such limit)
    pub live_lag: Option<u32>,
    #[cfg(feature = "gpu")]
    gs: Option<GStream>,
}

// ---------------------------------------------------------------------------------------------------------------
// On the graphics card: the 24 conformer layers, the prompt network and the joint's encoder side. The sub-sampling
// (small) and the decoder (sequential, tiny) stay on the processor.

#[cfg(feature = "gpu")]
use crate::gpu::{Gpu, GT};

#[cfg(feature = "gpu")]
struct GLayer {
    n: [(GT, Option<GT>); 6], // ff1, att, conv, conv-ln, ff2, out
    bu: GT,
    bv: GT,
    rel: GT,
    dw: GT,
    dwb: Option<GT>,
}

#[cfg(feature = "gpu")]
struct GpuNem {
    g: std::sync::Arc<Gpu>,
    layers: Vec<GLayer>,
    p1b: Option<GT>,
    p2b: Option<GT>,
    eb: Option<GT>,
}

#[cfg(feature = "gpu")]
pub(crate) struct GStream {
    kc: Vec<GT>,
    vc: Vec<GT>,
    klen: usize,
    cc: Vec<GT>,
}

#[cfg(feature = "gpu")]
impl FastConformer {
    /// Puts the encoder on the graphics card (the weights go up the first time they are used).
    pub fn enable_gpu(&mut self, g: std::sync::Arc<Gpu>) {
        let up = |v: &[f32]| g.constant(v);
        let opt = |v: &Option<Vec<f32>>| v.as_ref().map(|v| g.constant(v));
        let layers = self.layers.iter().map(|l| {
            let nn = |n: &Norm2| (up(&n.w), opt(&n.b));
            GLayer {
                n: [nn(&l.norm_ff1), nn(&l.norm_att), nn(&l.norm_conv), nn(&l.conv_ln), nn(&l.norm_ff2), nn(&l.norm_out)],
                bu: up(&l.bias_u),
                bv: up(&l.bias_v),
                rel: up(&l.rel),
                dw: up(&l.dw),
                dwb: opt(&l.dw_b),
            }
        }).collect();
        let gp = GpuNem {
            layers,
            p1b: self.prompt1.as_ref().and_then(|p| opt(&p.b)),
            p2b: self.prompt2.as_ref().and_then(|p| opt(&p.b)),
            eb: opt(&self.enc_proj.b),
            g,
        };
        self.gpu = Some(gp);
        // weights up and every shader compiled now, not at the first words: one chunk, then a block of 8
        let mut s = self.new_stream(self.cfg.rights[0], "ar");
        let d = self.cfg.d;
        let _ = self.gpu_layers(&mut s, &vec![0f32; 4 * d], 4);
        let _ = self.gpu_layers(&mut s, &vec![0f32; 32 * d], 32);
        // the copies on the card are the ones used now: the system can have these pages back
        for l in &self.layers {
            for w in [&l.ff1.0.w, &l.ff1.1.w, &l.q.w, &l.k.w, &l.v.w, &l.o.w, &l.pw1.w, &l.pw2.w, &l.ff2.0.w, &l.ff2.1.w] {
                w.drop_pages();
            }
        }
        for w in [self.prompt1.as_ref().map(|p| &p.w), self.prompt2.as_ref().map(|p| &p.w), Some(&self.enc_proj.w)].into_iter().flatten() {
            w.drop_pages();
        }
    }

    fn gpu_layers(&self, s: &mut Stream, h: &[f32], t: usize) -> Vec<f32> {
        let gp = self.gpu.as_ref().unwrap();
        let c = &self.cfg;
        let d = c.d;
        let g = &gp.g;
        let kz = c.kernel - 1;
        if s.gs.is_none() {
            s.gs = Some(GStream {
                kc: (0..c.layers).map(|_| g.constant(&vec![0f32; c.left * d])).collect(),
                vc: (0..c.layers).map(|_| g.constant(&vec![0f32; c.left * d])).collect(),
                klen: 0,
                cc: (0..c.layers).map(|_| g.constant(&vec![0f32; kz * d])).collect(),
            });
        }
        let gs = s.gs.as_mut().unwrap();
        let mut pass = g.pass();
        let mut x = pass.tmp(t * d);
        g.write(&x, h);
        let lc = gs.klen;
        let tk = lc + t;
        let keep = tk.min(c.left);
        for (li, (l, gl)) in self.layers.iter().zip(&gp.layers).enumerate() {
            let nrm = |pass: &mut crate::gpu::Pass, x: &GT, i: usize| pass.norm(x, t, d, Some(&gl.n[i].0), gl.n[i].1.as_ref(), 1e-5, false);
            // feed-forward 1
            let n = nrm(&mut pass, &x, 0);
            let a = pass.matmul(&n, t, &l.ff1.0.w, None);
            pass.silu(&a);
            let b = pass.matmul(&a, t, &l.ff1.1.w, None);
            pass.add_scaled(&x, &b, 0.5);
            // attention over [cache + chunk]
            let n = nrm(&mut pass, &x, 1);
            let q = pass.matmul(&n, t, &l.q.w, None);
            let k = pass.matmul(&n, t, &l.k.w, None);
            let v = pass.matmul(&n, t, &l.v.w, None);
            let kall = pass.tmp(tk * d);
            let vall = pass.tmp(tk * d);
            pass.copy(&gs.kc[li], 0, &kall, 0, lc * d);
            pass.copy(&k, 0, &kall, lc * d, t * d);
            pass.copy(&gs.vc[li], 0, &vall, 0, lc * d);
            pass.copy(&v, 0, &vall, lc * d, t * d);
            let att = pass.relattn(&q, t, &kall, &vall, tk, &gl.rel, &gl.bu, &gl.bv, c.heads, c.head_dim, s.right + 1, c.left, self.rel_off);
            pass.copy(&kall, (tk - keep) * d, &gs.kc[li], 0, keep * d);
            pass.copy(&vall, (tk - keep) * d, &gs.vc[li], 0, keep * d);
            let o = pass.matmul(&att, t, &l.o.w, None);
            pass.add_scaled(&x, &o, 1.0);
            // convolution, its cache the last k-1 frames of [cache + chunk]
            let n = nrm(&mut pass, &x, 2);
            let pw = pass.matmul(&n, t, &l.pw1.w, None);
            let gl_out = pass.glu(&pw, t, d);
            let conv = pass.dwconv(&gl_out, t, d, &gl.dw, c.kernel, gl.dwb.as_ref(), &gs.cc[li], kz, 0);
            let all = pass.tmp((kz + t) * d);
            pass.copy(&gs.cc[li], 0, &all, 0, kz * d);
            pass.copy(&gl_out, 0, &all, kz * d, t * d);
            pass.copy(&all, t * d, &gs.cc[li], 0, kz * d);
            let cn = nrm(&mut pass, &conv, 3);
            pass.silu(&cn);
            let b = pass.matmul(&cn, t, &l.pw2.w, None);
            pass.add_scaled(&x, &b, 1.0);
            // feed-forward 2
            let n = nrm(&mut pass, &x, 4);
            let a = pass.matmul(&n, t, &l.ff2.0.w, None);
            pass.silu(&a);
            let b = pass.matmul(&a, t, &l.ff2.1.w, None);
            pass.add_scaled(&x, &b, 0.5);
            x = nrm(&mut pass, &x, 5);
        }
        gs.klen = keep;
        let fused = match (&self.prompt1, &self.prompt2, s.prompt) {
            (Some(p1), Some(p2), Some(pid)) => {
                let oh = pass.onehot(&x, t, d, pid, c.n_prompts);
                let a = pass.matmul(&oh, t, &p1.w, gp.p1b.as_ref());
                pass.relu(&a);
                pass.matmul(&a, t, &p2.w, gp.p2b.as_ref())
            }
            _ => x,
        };
        let e = pass.matmul(&fused, t, &self.enc_proj.w, gp.eb.as_ref());
        pass.run(&[&e]).pop().unwrap()
    }
}

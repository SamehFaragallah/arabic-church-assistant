//! Cohere Transcribe 2 (and fine-tunes such as Sameh's AI Speech Model): a Conformer encoder (RMSNorm, rotary
//! attention with per-head q/k norms, SwiGLU feed-forward, depthwise convolution with batch norm) and a Transformer
//! decoder (grouped-query self-attention with rotary positions, cross-attention, SwiGLU), greedy decoding.
//! Every size comes from the file. Of the word-timing heads only the CTC one is read, and only when the words of a clip
//! are to be timed (`transcribe_timed`: its labels forced onto its frames, 80 ms each); the word-boundary head's weights
//! stay on disk.

use std::sync::Arc;

use crate::audio::{Mel, Norm};
use crate::boost::{Phrases, Vocab};
use crate::cpu;
use crate::gguf::Gguf;
use crate::prof::span;
use crate::tensor::Weight;

struct Lin {
    w: Weight,
    b: Option<Vec<f32>>,
}

impl Lin {
    fn load(g: &Arc<Gguf>, name: &str) -> Result<Lin, String> {
        Ok(Lin { w: g.weight(&format!("{name}.weight"))?, b: g.f32s_opt(&format!("{name}.bias")) })
    }
    fn fwd(&self, x: &[f32], m: usize) -> Vec<f32> {
        let mut y = vec![0f32; m * self.w.rows];
        cpu::matmul(x, m, &self.w, self.b.as_deref(), &mut y);
        y
    }
}

struct EncLayer {
    ff1_norm: Vec<f32>,
    ff1: (Lin, Lin, Lin), // gate, up, down
    att_norm: Vec<f32>,
    q: Lin,
    k: Lin,
    v: Lin,
    q_norm: Vec<f32>,
    k_norm: Vec<f32>,
    o: Lin,
    conv_norm: Vec<f32>,
    pw1: Lin,
    dw: Vec<f32>, // [c x k], batch norm folded in
    dw_b: Vec<f32>,
    pw2: Lin,
    ff2_norm: Vec<f32>,
    ff2: (Lin, Lin, Lin),
}

struct DecLayer {
    att_norm: Vec<f32>,
    q: Lin,
    k: Lin,
    v: Lin,
    o: Lin,
    q_norm: Vec<f32>,
    k_norm: Vec<f32>,
    cross_norm: Vec<f32>,
    cq: Lin,
    ck: Lin,
    cv: Lin,
    co: Lin,
    cq_norm: Vec<f32>,
    ck_norm: Vec<f32>,
    ffn_norm: Vec<f32>,
    gate: Lin,
    up: Lin,
    down: Lin,
}

pub struct Config {
    pub d: usize,
    pub heads: usize,
    pub head_dim: usize,
    pub kernel: usize,
    pub eps: f32,
    pub theta: f32,
    pub ff_scale: f32,
    pub dd: usize,
    pub dheads: usize,
    pub dkv: usize,
    pub dhead_dim: usize,
    pub deps: f32,
    pub dtheta: f32,
    pub start: u32,
    pub max_len: usize,
    pub vocab: usize,
    pub sub_channels: usize,
    pub n_mels: usize,
    pub max_clip_s: f32,
    pub overlap_s: f32,
}

pub struct Cohere {
    pub cfg: Config,
    pub mel: Mel,
    pre_conv: Vec<(Vec<f32>, Vec<f32>)>,
    pre_pw: Vec<Weight>,
    pre_out: Lin,
    enc: Vec<EncLayer>,
    enc_norm: Vec<f32>,
    bridge: Lin,
    emb: Weight,
    dec: Vec<DecLayer>,
    dec_norm: Vec<f32>,
    pub pieces: Vec<String>,
    pub special: Vec<bool>,
    pub eos: u32,
    #[cfg(feature = "gpu")]
    gpu: Option<GpuCoh>,
    /// with the encoder on the card: the decoder there too (else on the processor)
    pub gpu_decoder: bool,
    /// the pieces as phrase boosting compares them (made the first time a phrase list is used)
    boost_vocab: std::sync::OnceLock<Vocab>,
    /// the word-timing (CTC) head, when the file has it
    ctc: Option<Ctc>,
}

/// The word-timing head: a CTC layer on the states of one encoder block (before the final norm), over its own labels
/// (the file's ctc.vocab, a byte-fallback BPE whose merges go by the labels' order) and the blank, which is also the word
/// mark.
struct Ctc {
    head: Lin,
    layer: usize,
    rank: std::collections::HashMap<String, u32>,
    bytes: Vec<Option<u32>>,
    blank: u32,
}

#[path = "aed_beam.rs"]
mod beam;

pub struct Token {
    pub id: u32,
    pub p: f32,
}

/// Cross-attention keys and values per decoder layer ([frames x d_dec] each), and the frame count.
pub struct Cross {
    pub ck: Vec<Vec<f32>>,
    pub cv: Vec<Vec<f32>>,
    pub te: usize,
    /// the same, kept on the graphics card (when the decoder runs there)
    #[cfg(feature = "gpu")]
    pub g: Vec<(crate::gpu::GT, crate::gpu::GT)>,
    /// the states of the word-timing head's encoder block ([frames x d]), when asked for (cross_mid)
    pub mid: Option<Vec<f32>>,
}

impl Cohere {
    pub fn load(g: &Arc<Gguf>) -> Result<Cohere, String> {
        let a = "cohere_transcribe_v2";
        let d = g.u_or(&format!("{a}.encoder.d_model"), 768);
        let heads = g.u_or(&format!("{a}.encoder.n_heads"), 8);
        let dd = g.u_or(&format!("{a}.decoder.d_model"), 1024);
        let dheads = g.u_or(&format!("{a}.decoder.n_heads"), 8);
        let cfg = Config {
            d,
            heads,
            head_dim: g.u_or(&format!("{a}.encoder.head_dim"), d / heads),
            kernel: g.u_or(&format!("{a}.encoder.conv_kernel"), 9),
            eps: g.f_or(&format!("{a}.encoder.rms_norm_eps"), 1e-6) as f32,
            theta: g.f_or(&format!("{a}.encoder.rope_theta"), 10000.0) as f32,
            ff_scale: g.f_or(&format!("{a}.encoder.ff_residual_scale"), 0.5) as f32,
            dd,
            dheads,
            dkv: g.u_or(&format!("{a}.decoder.n_kv_heads"), dheads),
            dhead_dim: g.u_or(&format!("{a}.decoder.head_dim"), dd / dheads),
            deps: g.f_or(&format!("{a}.decoder.rms_norm_eps"), 1e-6) as f32,
            dtheta: g.f_or(&format!("{a}.decoder.rope_theta"), 10000.0) as f32,
            start: g.u_or(&format!("{a}.decoder.start_token_id"), 13764) as u32,
            max_len: g.u_or(&format!("{a}.decoder.max_length"), 512),
            vocab: g.u_or(&format!("{a}.vocab_size"), 16384),
            sub_channels: g.u_or(&format!("{a}.encoder.subsampling_channels"), 256),
            n_mels: g.u_or(&format!("{a}.audio.n_mels"), 128),
            max_clip_s: g.f_or(&format!("{a}.audio.max_clip_s"), 35.0) as f32,
            overlap_s: g.f_or(&format!("{a}.audio.overlap_chunk_s"), 5.0) as f32,
        };
        if g.u_or(&format!("{a}.encoder.subsampling_factor"), 8) != 8 {
            return Err("only 8x sub-sampling is supported for this family".into());
        }
        let n_fft = g.u_or(&format!("{a}.audio.n_fft"), 512);
        let hop = g.u_or(&format!("{a}.audio.hop_length"), 160);
        let win = g.f32s_opt("fe.window").unwrap_or_else(|| Mel::hann(g.u_or(&format!("{a}.audio.win_length"), 400)));
        let fb = g.f32s("fe.mel_fb")?;
        let pre = g.f_or(&format!("{a}.audio.preemphasis"), 0.97) as f32;
        let mel = Mel::new(n_fft, hop, &win, &fb, cfg.n_mels, pre, 2f32.powi(-24), Norm::PerFeature);

        let mut pre_conv = vec![];
        for i in [0, 2, 3, 5, 6] {
            pre_conv.push((g.f32s(&format!("enc.pre.conv.{i}.weight"))?, g.f32s(&format!("enc.pre.conv.{i}.bias"))?));
        }
        let ch = cfg.sub_channels;
        let pre_pw = vec![g.weight_as("enc.pre.conv.3.weight", ch, ch)?, g.weight_as("enc.pre.conv.6.weight", ch, ch)?];
        let n_enc = g.u_or(&format!("{a}.encoder.n_layers"), 24);
        let mut enc = vec![];
        for l in 0..n_enc {
            let p = format!("enc.blk.{l}");
            // batch norm (eval) folded into the depthwise convolution
            let mut dw = g.f32s(&format!("{p}.conv.dw.weight"))?;
            let mut dw_b = g.f32s_opt(&format!("{p}.conv.dw.bias")).unwrap_or_else(|| vec![0.0; d]);
            let (bw, bb) = (g.f32s(&format!("{p}.conv.bn.weight"))?, g.f32s(&format!("{p}.conv.bn.bias"))?);
            let (bm, bv) = (g.f32s(&format!("{p}.conv.bn.mean"))?, g.f32s(&format!("{p}.conv.bn.var"))?);
            let k = cfg.kernel;
            for c in 0..d {
                let s = bw[c] / (bv[c] + 1e-5).sqrt();
                for j in 0..k {
                    dw[c * k + j] *= s;
                }
                dw_b[c] = (dw_b[c] - bm[c]) * s + bb[c];
            }
            let ff = |n: &str| -> Result<(Lin, Lin, Lin), String> {
                Ok((Lin::load(g, &format!("{p}.{n}.gate"))?, Lin::load(g, &format!("{p}.{n}.up"))?, Lin::load(g, &format!("{p}.{n}.down"))?))
            };
            enc.push(EncLayer {
                ff1_norm: g.f32s(&format!("{p}.ff1.norm.weight"))?,
                ff1: ff("ff1")?,
                att_norm: g.f32s(&format!("{p}.attn.norm.weight"))?,
                q: Lin::load(g, &format!("{p}.attn.q"))?,
                k: Lin::load(g, &format!("{p}.attn.k"))?,
                v: Lin::load(g, &format!("{p}.attn.v"))?,
                q_norm: g.f32s(&format!("{p}.attn.q_norm.weight"))?,
                k_norm: g.f32s(&format!("{p}.attn.k_norm.weight"))?,
                o: Lin::load(g, &format!("{p}.attn.out"))?,
                conv_norm: g.f32s(&format!("{p}.conv.norm.weight"))?,
                pw1: Lin::load(g, &format!("{p}.conv.pw1"))?,
                dw,
                dw_b,
                pw2: Lin::load(g, &format!("{p}.conv.pw2"))?,
                ff2_norm: g.f32s(&format!("{p}.ff2.norm.weight"))?,
                ff2: ff("ff2")?,
            });
        }
        let n_dec = g.u_or(&format!("{a}.decoder.n_layers"), 4);
        let mut dec = vec![];
        for l in 0..n_dec {
            let p = format!("dec.blk.{l}");
            let lin = |n: &str| Lin::load(g, &format!("{p}.{n}"));
            let nw = |n: &str| g.f32s(&format!("{p}.{n}.weight"));
            dec.push(DecLayer {
                att_norm: nw("attn_norm")?,
                q: lin("attn_q")?,
                k: lin("attn_k")?,
                v: lin("attn_v")?,
                o: lin("attn_o")?,
                q_norm: nw("attn_q_norm")?,
                k_norm: nw("attn_k_norm")?,
                cross_norm: nw("cross_norm")?,
                cq: lin("cross_q")?,
                ck: lin("cross_k")?,
                cv: lin("cross_v")?,
                co: lin("cross_o")?,
                cq_norm: nw("cross_q_norm")?,
                ck_norm: nw("cross_k_norm")?,
                ffn_norm: nw("ffn_norm")?,
                gate: lin("ffn_gate")?,
                up: lin("ffn_up")?,
                down: lin("ffn_down")?,
            });
        }
        let pieces = g.strs("tokenizer.ggml.tokens");
        let types = g.ints("tokenizer.ggml.token_type");
        let special = (0..pieces.len()).map(|i| types.get(i).copied().unwrap_or(1) == 3).collect();
        let eos = g.u_or("tokenizer.ggml.eos_token_id", 3) as u32;
        let ctc = if g.has("ctc.weight") {
            let labels = g.strs(&format!("{a}.ctc.vocab"));
            let rank: std::collections::HashMap<String, u32> = labels.iter().enumerate().map(|(i, p)| (p.clone(), i as u32)).collect();
            let blank = (g.u_or(&format!("{a}.ctc.vocab_size"), labels.len() + 1) - 1) as u32;
            let bytes = (0..256).map(|b| rank.get(&format!("<0x{b:02X}>")).copied()).collect();
            let layer = g.u_or(&format!("{a}.ctc.layer"), 8);
            match Lin::load(g, "ctc") {
                Ok(head) if !labels.is_empty() && layer < n_enc => Some(Ctc { head, layer, rank, bytes, blank }),
                _ => None,
            }
        } else {
            None
        };
        Ok(Cohere {
            mel,
            pre_conv,
            pre_pw,
            pre_out: Lin::load(g, "enc.pre.out")?,
            enc,
            enc_norm: g.f32s("enc.out_norm.weight")?,
            bridge: Lin { w: g.weight("enc.bridge.weight")?, b: g.f32s_opt("enc.bridge.bias") },
            emb: g.weight("dec.emb.weight")?,
            dec,
            dec_norm: g.f32s("dec.out_norm.weight")?,
            pieces,
            special,
            eos,
            #[cfg(feature = "gpu")]
            gpu: None,
            gpu_decoder: std::env::var("SAMEHASR_GPU_DECODER").map(|v| v == "1").unwrap_or(false),
            boost_vocab: std::sync::OnceLock::new(),
            ctc,
            cfg,
        })
    }

    pub fn token_id(&self, piece: &str) -> Option<u32> {
        self.pieces.iter().position(|p| p == piece).map(|i| i as u32)
    }

    /// The decoder prompt: "▁" <|startofcontext|> <|startoftranscript|> <|pnc|> <|verbatim|> <|lang|>
    pub fn prompt(&self, lang: &str, pnc: bool, mode: &str) -> Vec<u32> {
        let l = lang.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
        let lang_tok = if l.is_empty() || l == "auto" { None } else { self.token_id(&format!("<|{l}|>")) };
        if lang_tok.is_none() && !l.is_empty() && l != "auto" {
            crate::warn_once(&format!("language '{lang}' is not one this model knows: it listens for any language instead"));
        }
        let mut p = vec![self.cfg.start];
        for s in ["<|startofcontext|>", "<|startoftranscript|>", if pnc { "<|pnc|>" } else { "<|nopnc|>" }] {
            if let Some(t) = self.token_id(s) {
                p.push(t);
            }
        }
        if let Some(t) = self.token_id(&format!("<|{mode}|>")).or_else(|| self.token_id("<|verbatim|>")) {
            p.push(t);
        }
        p.push(lang_tok.or_else(|| self.token_id("<|unklang|>")).unwrap_or(0));
        p
    }

    /// The encoder over one clip (at most max_clip_s): [frames x d_dec] after the bridge.
    pub fn encode(&self, audio: &[f32]) -> (Vec<f32>, usize) {
        let (e, t, _) = self.encode_mid(audio, None);
        (e, t)
    }

    /// The same, with the states after encoder block `mid` too (on the processor; on the graphics card the blocks run in
    /// gpu_cross, which keeps them).
    fn encode_mid(&self, audio: &[f32], mid: Option<usize>) -> (Vec<f32>, usize, Option<Vec<f32>>) {
        let c = &self.cfg;
        let sp = span(0);
        // (very short sound: padded with silence to a quarter second, the least the sub-sampling takes well)
        let padded;
        let audio = if audio.len() < 4000 {
            padded = [audio, &vec![0f32; 4000 - audio.len()][..]].concat();
            &padded[..]
        } else {
            audio
        };
        let (feats, tm) = self.mel.features(audio);
        drop(sp);
        let sp = span(1);
        let ch = c.sub_channels;
        let (mut x, mut t, mut f, mut cin) = (feats, tm, c.n_mels, 1usize);
        for (stage, ci) in [(0usize, 0usize), (1, 1), (2, 3)] {
            let (w, b) = &self.pre_conv[ci];
            let groups = if cin == 1 { 1 } else { ch };
            // (the first stage's activation is applied inside the convolution, row by row)
            let act: Option<fn(&mut [f32])> = if stage == 0 { Some(cpu::silu_here) } else { None };
            let spx = span(12 + stage);
            let (mut y, to, fo) = cpu::conv2d(&x, t, f, cin, w, b, ch, 3, 2, groups, 1, 1, 1, 1, act);
            drop(spx);
            let _spx = span(15);
            if stage > 0 {
                let pb = &self.pre_conv[ci + 1].1;
                let mut z = vec![0f32; to * fo * ch];
                cpu::matmul(&y, to * fo, &self.pre_pw[stage - 1], Some(pb), &mut z);
                y = z;
                cpu::silu(&mut y);
            }
            x = y;
            t = to;
            f = fo;
            cin = ch;
        }
        let mut flat = vec![0f32; t * ch * f];
        for ti in 0..t {
            for fi in 0..f {
                for cc in 0..ch {
                    flat[ti * ch * f + cc * f + fi] = x[(ti * f + fi) * ch + cc];
                }
            }
        }
        let mut h = self.pre_out.fwd(&flat, t);
        drop(sp);
        #[cfg(feature = "gpu")]
        if self.gpu.is_some() {
            return (h, t, None);
        }
        let mut kept = None;
        for (i, l) in self.enc.iter().enumerate() {
            self.enc_layer(l, &mut h, t);
            if mid == Some(i) {
                kept = Some(h.clone());
            }
        }
        cpu::rms_norm(&mut h, c.d, Some(&self.enc_norm), c.eps);
        let e = self.bridge.fwd(&h, t);
        (e, t, kept)
    }

    fn enc_layer(&self, l: &EncLayer, x: &mut [f32], t: usize) {
        let c = &self.cfg;
        let d = c.d;
        let mut n = vec![0f32; t * d];
        let sp = span(2);
        cpu::rms_norm_to(x, &mut n, d, Some(&l.ff1_norm), c.eps);
        let y = swiglu_ff(&l.ff1, &n, t);
        cpu::add_scaled(x, &y, c.ff_scale);
        drop(sp);
        let sp = span(3);
        cpu::rms_norm_to(x, &mut n, d, Some(&l.att_norm), c.eps);
        let mut q = l.q.fwd(&n, t);
        let mut k = l.k.fwd(&n, t);
        let v = l.v.fwd(&n, t);
        let hd = c.head_dim;
        cpu::rms_norm(&mut q, hd, Some(&l.q_norm), c.eps);
        cpu::rms_norm(&mut k, hd, Some(&l.k_norm), c.eps);
        cpu::rope(&mut q, t, c.heads, hd, 0, c.theta);
        cpu::rope(&mut k, t, c.heads, hd, 0, c.theta);
        drop(sp);
        let sp = span(4);
        let mut a = vec![0f32; t * d];
        cpu::attention(&q, t, &k, &v, t, c.heads, c.heads, hd, 1.0 / (hd as f32).sqrt(), None, &mut a);
        drop(sp);
        let sp = span(3);
        let y = l.o.fwd(&a, t);
        cpu::add(x, &y);
        drop(sp);
        let sp = span(5);
        cpu::rms_norm_to(x, &mut n, d, Some(&l.conv_norm), c.eps);
        let p = l.pw1.fwd(&n, t);
        let mut gl = vec![0f32; t * d];
        cpu::glu(&p, t, d, &mut gl);
        let mut cv = vec![0f32; t * d];
        let half = c.kernel / 2;
        cpu::depthwise_conv1d(&gl, t, d, &l.dw, c.kernel, Some(&l.dw_b), &vec![0f32; half * d], half, &mut cv);
        cpu::silu(&mut cv);
        let y = l.pw2.fwd(&cv, t);
        cpu::add(x, &y);
        drop(sp);
        let _sp = span(2);
        cpu::rms_norm_to(x, &mut n, d, Some(&l.ff2_norm), c.eps);
        let y = swiglu_ff(&l.ff2, &n, t);
        cpu::add_scaled(x, &y, c.ff_scale);
    }

    /// The cross-attention keys and values of every decoder layer for one clip (encoder included).
    pub fn cross(&self, audio: &[f32]) -> Cross {
        self.cross_mid(audio, None)
    }

    /// The same, keeping the states after encoder block `mid` (Cross::mid).
    pub fn cross_mid(&self, audio: &[f32], mid: Option<usize>) -> Cross {
        let c = &self.cfg;
        let hd = c.dhead_dim;
        #[cfg(feature = "gpu")]
        if self.gpu.is_some() {
            let (h, t, _) = self.encode_mid(audio, None);
            let _sp = span(10);
            return self.gpu_cross(&h, t, mid);
        }
        let (enc, te, kept) = self.encode_mid(audio, mid);
        let _sp = span(11);
        let mut ck = vec![];
        let mut cv = vec![];
        for l in &self.dec {
            let mut k = l.ck.fwd(&enc, te);
            cpu::rms_norm(&mut k, hd, Some(&l.ck_norm), c.deps);
            ck.push(k);
            cv.push(l.cv.fwd(&enc, te));
        }
        Cross {
            ck,
            cv,
            te,
            #[cfg(feature = "gpu")]
            g: vec![],
            mid: kept,
        }
    }

    /// Greedy decoding over one clip. Returns the tokens (prompt excluded) with probabilities.
    pub fn decode(&self, cross: &Cross, prompt: &[u32], max_new: usize) -> Vec<Token> {
        #[cfg(feature = "gpu")]
        if self.gpu.is_some() && !cross.g.is_empty() {
            let _sp = span(11);
            if self.gpu_decoder {
                return self.gpu_decode(cross, prompt, max_new);
            }
            // (decoder on the processor: the cross keys and values come back from the card)
            let c2 = self.cross_to_cpu(cross);
            return self.decode(&c2, prompt, max_new);
        }
        let _sp = span(11);
        let c = &self.cfg;
        let mut kc: Vec<Vec<f32>> = vec![Vec::new(); self.dec.len()];
        let mut vc: Vec<Vec<f32>> = vec![Vec::new(); self.dec.len()];
        let mut out = vec![];
        let mut pos = 0usize;
        let mut step_in: Vec<u32> = prompt.to_vec();
        let limit = max_new.min(c.max_len.saturating_sub(prompt.len()));
        while out.len() < limit {
            let logits = self.dec_rows(&step_in, pos, &mut kc, &mut vc, cross);
            pos += step_in.len();
            let (id, _) = cpu::argmax(&logits);
            let p = cpu::log_softmax_at(&logits, id).exp();
            if id as u32 == self.eos {
                break;
            }
            out.push(Token { id: id as u32, p });
            step_in = vec![id as u32];
        }
        out
    }

    /// How far the graphics card's work is from the processor's on this sound (None: no card is used): the whole encoder's
    /// result, as a share of itself, and the decoder's first words, both from the same result (1: other words). A card
    /// that works is a few hundredths off (the processor's 8-bit steps); one whose driver or shaders do something else is
    /// near 1, and would write nonsense.
    #[cfg(feature = "gpu")]
    pub fn gpu_differs(&mut self, audio: &[f32]) -> Option<f32> {
        self.gpu.as_ref()?;
        let on_card = self.cross(audio);
        let back = self.cross_to_cpu(&on_card);
        let prompt = self.prompt("ar", true, "");
        let said = self.decode(&on_card, &prompt, 4);
        // (the same on the processor: the card put aside for a moment)
        let card = self.gpu.take();
        let here = self.cross(audio);
        let want = self.decode(&back, &prompt, 4);
        self.gpu = card;
        let (mut e, mut s) = (0f64, 0f64);
        for (a, b) in back.ck.iter().chain(&back.cv).flatten().zip(here.ck.iter().chain(&here.cv).flatten()) {
            e += ((a - b) as f64).powi(2);
            s += (*b as f64).powi(2);
        }
        let off = (e / s.max(1e-30)).sqrt() as f32;
        // (another word where the processor was not sure of its own is no sign of anything)
        let mut other = 0f32;
        for (i, w) in want.iter().enumerate() {
            match said.get(i) {
                Some(t) if t.id == w.id => other = other.max((t.p - w.p).abs()),
                _ if w.p > 0.7 => other = 1.0,
                _ => {}
            }
            if said.get(i).is_none_or(|t| t.id != w.id) {
                break;
            }
        }
        Some(if off.is_finite() { off.max(other) } else { f32::INFINITY })
    }

    /// The cross-attention keys and values back from the graphics card.
    #[cfg(feature = "gpu")]
    pub(crate) fn cross_to_cpu(&self, cross: &Cross) -> Cross {
        let pass = self.gpu.as_ref().unwrap().g.pass();
        let refs: Vec<&GT> = cross.g.iter().flat_map(|(k, v)| [k, v]).collect();
        let mut res = pass.run(&refs);
        let mut c2 = Cross { ck: vec![], cv: vec![], te: cross.te, g: vec![], mid: None };
        while !res.is_empty() {
            c2.ck.push(res.remove(0));
            c2.cv.push(res.remove(0));
        }
        c2
    }

    /// Rows of one sequence through the decoder from position `pos` (its memory grows): the last row's logits.
    pub(crate) fn dec_rows(&self, step_in: &[u32], pos: usize, kc: &mut [Vec<f32>], vc: &mut [Vec<f32>], cross: &Cross) -> Vec<f32> {
        let c = &self.cfg;
        let dd = c.dd;
        let (hq, hk, hd) = (c.dheads, c.dkv, c.dhead_dim);
        let (ck, cv, te) = (&cross.ck, &cross.cv, cross.te);
        let m = step_in.len();
        let mut x = vec![0f32; m * dd];
        for (i, &t) in step_in.iter().enumerate() {
            self.emb.row_f32(t as usize, &mut x[i * dd..(i + 1) * dd]);
        }
        for (li, l) in self.dec.iter().enumerate() {
            let mut n = vec![0f32; m * dd];
            cpu::rms_norm_to(&x, &mut n, dd, Some(&l.att_norm), c.deps);
            let mut q = l.q.fwd(&n, m);
            let mut k = l.k.fwd(&n, m);
            let v = l.v.fwd(&n, m);
            cpu::rms_norm(&mut q, hd, Some(&l.q_norm), c.deps);
            cpu::rms_norm(&mut k, hd, Some(&l.k_norm), c.deps);
            cpu::rope(&mut q, m, hq, hd, pos, c.dtheta);
            cpu::rope(&mut k, m, hk, hd, pos, c.dtheta);
            kc[li].extend_from_slice(&k);
            vc[li].extend_from_slice(&v);
            let tk = kc[li].len() / (hk * hd);
            let mut a = vec![0f32; m * hq * hd];
            cpu::attention(&q, m, &kc[li], &vc[li], tk, hq, hk, hd, 1.0 / (hd as f32).sqrt(), Some(pos), &mut a);
            let y = l.o.fwd(&a, m);
            cpu::add(&mut x, &y);
            // cross-attention
            cpu::rms_norm_to(&x, &mut n, dd, Some(&l.cross_norm), c.deps);
            let mut q = l.cq.fwd(&n, m);
            cpu::rms_norm(&mut q, hd, Some(&l.cq_norm), c.deps);
            cpu::attention(&q, m, &ck[li], &cv[li], te, hq, hq, hd, 1.0 / (hd as f32).sqrt(), None, &mut a);
            let y = l.co.fwd(&a, m);
            cpu::add(&mut x, &y);
            // feed-forward
            cpu::rms_norm_to(&x, &mut n, dd, Some(&l.ffn_norm), c.deps);
            let mut g = l.gate.fwd(&n, m);
            let u = l.up.fwd(&n, m);
            cpu::swiglu(&mut g, &u);
            let y = l.down.fwd(&g, m);
            cpu::add(&mut x, &y);
        }
        // only the last position's logits
        let last = &mut x[(m - 1) * dd..m * dd];
        cpu::rms_norm(last, dd, Some(&self.dec_norm), c.deps);
        let mut logits = vec![0f32; self.emb.rows];
        cpu::matmul(last, 1, &self.emb, None, &mut logits);
        logits
    }

    /// Text of tokens: byte pieces put back together, "▁" as a space, special tokens left out.
    pub fn detok(&self, toks: &[u32]) -> String {
        let mut bytes = Vec::new();
        for &t in toks {
            let Some(p) = self.pieces.get(t as usize) else { continue };
            if self.special.get(t as usize).copied().unwrap_or(false) {
                continue;
            }
            if p.len() == 6 && p.starts_with("<0x") && p.ends_with('>') {
                if let Ok(b) = u8::from_str_radix(&p[3..5], 16) {
                    bytes.push(b);
                    continue;
                }
            }
            bytes.extend_from_slice(p.replace('\u{2581}', " ").as_bytes());
        }
        String::from_utf8_lossy(&bytes).split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Split long sound at the quietest 0.1 s near each limit (as the reference feature extractor does).
    pub fn split(&self, audio: &[f32]) -> Vec<(usize, usize)> {
        let sr = 16000usize;
        let chunk = (self.cfg.max_clip_s * sr as f32) as usize;
        let ctx = (self.cfg.overlap_s * sr as f32) as usize;
        let n = audio.len();
        if n as f32 <= (self.cfg.max_clip_s - self.cfg.overlap_s) * sr as f32 {
            return vec![(0, n)];
        }
        let win = 1600;
        let mut out = vec![];
        let mut i = 0;
        while i < n {
            if i + chunk >= n {
                out.push((i, n));
                break;
            }
            let (s, e) = ((i + chunk).saturating_sub(ctx).max(i), (i + chunk).min(n));
            let mut split = (s + e) / 2;
            if e - s > win {
                let mut best = f32::INFINITY;
                let mut j = 0;
                while j < e - s - win {
                    let w = &audio[s + j..s + j + win];
                    let en = (w.iter().map(|v| v * v).sum::<f32>() / win as f32).sqrt();
                    if en < best {
                        best = en;
                        split = s + j;
                    }
                    j += win;
                }
            }
            let split = split.clamp(i + 1, n);
            out.push((i, split));
            i = split;
        }
        out
    }

    /// Whole recording: (text, tokens with probabilities). `width` 1 and no phrases: greedy decoding.
    pub fn transcribe(&self, audio: &[f32], lang: &str, max_new: usize, width: usize, phrases: Option<&Phrases>) -> (String, Vec<Token>) {
        let prompt = self.prompt(lang, true, "verbatim");
        let mut all = vec![];
        let mut texts = vec![];
        for (s, e) in self.split(audio) {
            let cross = self.cross(&audio[s..e]);
            let toks = if width > 1 || phrases.is_some() {
                self.decode_beam(&cross, &prompt, max_new, width, phrases)
            } else {
                self.decode(&cross, &prompt, max_new)
            };
            let ids: Vec<u32> = toks.iter().map(|t| t.id).collect();
            let t = self.detok(&ids);
            if !t.is_empty() {
                texts.push(t);
            }
            all.extend(toks);
        }
        (texts.join(" "), all)
    }

    /// One clip (at most max_clip_s less its overlap: else as `transcribe`, untimed), with each word of the text timed
    /// by the word-timing head: (start, end) in seconds from the clip's start, None for a word with no label
    /// (punctuation only); None for all when the file has no such head or the labels do not fit the frames.
    pub fn transcribe_timed(&self, audio: &[f32], lang: &str, max_new: usize, width: usize, phrases: Option<&Phrases>)
                            -> (String, Option<Vec<Option<(f32, f32)>>>) {
        let Some(ctc) = self.ctc.as_ref() else { return (self.transcribe(audio, lang, max_new, width, phrases).0, None) };
        if self.split(audio).len() != 1 {
            return (self.transcribe(audio, lang, max_new, width, phrases).0, None);
        }
        let prompt = self.prompt(lang, true, "verbatim");
        let cross = self.cross_mid(audio, Some(ctc.layer));
        let toks = if width > 1 || phrases.is_some() {
            self.decode_beam(&cross, &prompt, max_new, width, phrases)
        } else {
            self.decode(&cross, &prompt, max_new)
        };
        let text = self.detok(&toks.iter().map(|t| t.id).collect::<Vec<_>>());
        let times = cross.mid.as_ref().and_then(|h| self.word_times(ctc, &text, h, cross.te));
        (text, times)
    }

    /// The CTC labels of one word: letters and digits only (punctuation and symbols out, lower case), after the word mark,
    /// merged pair by pair, the earliest label first; a character with no label of its own by its bytes; the word mark
    /// alone (the blank) left out.
    fn ctc_labels(ctc: &Ctc, word: &str) -> Vec<u32> {
        let mut sym: Vec<String> = vec!["\u{2581}".to_string()];
        sym.extend(word.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).map(|c| c.to_string()));
        if sym.len() == 1 {
            return vec![];
        }
        loop {
            let mut best: Option<(u32, usize)> = None;
            for i in 0..sym.len() - 1 {
                if let Some(&r) = ctc.rank.get(&format!("{}{}", sym[i], sym[i + 1])) {
                    if best.is_none_or(|b| r < b.0) {
                        best = Some((r, i));
                    }
                }
            }
            let Some((_, i)) = best else { break };
            let m = format!("{}{}", sym[i], sym[i + 1]);
            sym.splice(i..i + 2, [m]);
        }
        let mut out = vec![];
        for p in &sym {
            match ctc.rank.get(p) {
                Some(&r) => out.push(r),
                None if p == "\u{2581}" => out.push(ctc.blank),
                None => out.extend(p.bytes().filter_map(|b| ctc.bytes[b as usize])),
            }
        }
        out.retain(|&l| l != ctc.blank);
        out
    }

    /// Each word of `text` timed on the head's frames: its labels forced onto them (the most likely path), a word from
    /// its first label's first frame to its last label's last (80 ms a frame).
    fn word_times(&self, ctc: &Ctc, text: &str, h: &[f32], t: usize) -> Option<Vec<Option<(f32, f32)>>> {
        let words: Vec<Vec<u32>> = text.split_whitespace().map(|w| Self::ctc_labels(ctc, w)).collect();
        let labels: Vec<u32> = words.iter().flatten().copied().collect();
        let s = labels.len();
        let repeats = labels.windows(2).filter(|w| w[0] == w[1]).count();
        if s == 0 || t < s + repeats || h.len() < t * self.cfg.d {
            return None;
        }
        let mut lp = ctc.head.fwd(&h[..t * self.cfg.d], t);
        let v = ctc.head.w.rows;
        for row in lp.chunks_mut(v) {
            crate::models::search::log_softmax(row);
        }
        // the path: states 0..=2s, even ones the blank, odd ones the labels
        let n = 2 * s + 1;
        let z = |k: usize| if k % 2 == 0 { ctc.blank } else { labels[k / 2] };
        let neg = f32::NEG_INFINITY;
        let mut prev = vec![neg; n];
        let mut back = vec![0u8; t * n];
        prev[0] = lp[ctc.blank as usize];
        prev[1] = lp[labels[0] as usize];
        for f in 1..t {
            let row = &lp[f * v..(f + 1) * v];
            let mut cur = vec![neg; n];
            // (a state can be reached only if the rest of the path still fits in the frames left)
            let lo = n.saturating_sub(2 * (t - f));
            for k in lo..n.min(2 * f + 2) {
                let mut best = (prev[k], 0u8);
                if k >= 1 && prev[k - 1] > best.0 {
                    best = (prev[k - 1], 1);
                }
                if k >= 2 && k % 2 == 1 && z(k) != z(k - 2) && prev[k - 2] > best.0 {
                    best = (prev[k - 2], 2);
                }
                if best.0 > neg {
                    cur[k] = best.0 + row[z(k) as usize];
                    back[f * n + k] = best.1;
                }
            }
            prev = cur;
        }
        let mut k = if prev[n - 1] >= prev[n - 2] { n - 1 } else { n - 2 };
        if !prev[k].is_finite() {
            return None;
        }
        // each label's frames
        let mut span = vec![(usize::MAX, 0usize); s];
        for f in (0..t).rev() {
            if k % 2 == 1 {
                let l = k / 2;
                span[l].0 = span[l].0.min(f);
                span[l].1 = span[l].1.max(f);
            }
            if f > 0 {
                k -= back[f * n + k] as usize;
            }
        }
        let frame = 8.0 * self.mel.hop as f32 / 16000.0;
        let mut out = vec![];
        let mut i = 0;
        for w in &words {
            if w.is_empty() {
                out.push(None);
                continue;
            }
            let (a, b) = (span[i].0, span[i + w.len() - 1].1);
            out.push((a != usize::MAX).then(|| (a as f32 * frame, (b + 1) as f32 * frame)));
            i += w.len();
        }
        Some(out)
    }
}

fn swiglu_ff(f: &(Lin, Lin, Lin), x: &[f32], t: usize) -> Vec<f32> {
    let mut g = f.0.fwd(x, t);
    let u = f.1.fwd(x, t);
    cpu::swiglu(&mut g, &u);
    f.2.fwd(&g, t)
}

#[cfg(feature = "gpu")]
use crate::gpu::{Gpu, GT};

#[cfg(feature = "gpu")]
struct GEnc {
    n: [GT; 4], // ff1, att, conv, ff2 norms
    qn: GT,
    kn: GT,
    b: [Option<GT>; 9], // ff1 gate/up/down, o, pw1, pw2, ff2 gate/up/down
    dw: GT,
    dwb: GT,
}

#[cfg(feature = "gpu")]
struct GDec {
    n: [GT; 6], // attn norm, q norm, k norm, cross norm, cross q norm, ffn norm
}

#[cfg(feature = "gpu")]
struct GpuCoh {
    g: std::sync::Arc<Gpu>,
    enc: Vec<GEnc>,
    enc_norm: GT,
    ckn: Vec<GT>,
    zeros: GT,
    dec: Vec<GDec>,
    dec_norm: GT,
}

#[cfg(feature = "gpu")]
impl Cohere {
    /// Puts the encoder (and the decoder's cross-attention keys and values) on the graphics card.
    pub fn enable_gpu(&mut self, g: std::sync::Arc<Gpu>) {
        let up = |v: &[f32]| g.constant(v);
        let ob = |l: &Lin| l.b.as_ref().map(|b| g.constant(b));
        let enc = self.enc.iter().map(|l| GEnc {
            n: [up(&l.ff1_norm), up(&l.att_norm), up(&l.conv_norm), up(&l.ff2_norm)],
            qn: up(&l.q_norm),
            kn: up(&l.k_norm),
            b: [ob(&l.ff1.0), ob(&l.ff1.1), ob(&l.ff1.2), ob(&l.o), ob(&l.pw1), ob(&l.pw2), ob(&l.ff2.0), ob(&l.ff2.1), ob(&l.ff2.2)],
            dw: up(&l.dw),
            dwb: up(&l.dw_b),
        }).collect();
        let half = self.cfg.kernel / 2;
        self.gpu = Some(GpuCoh {
            enc,
            enc_norm: up(&self.enc_norm),
            ckn: self.dec.iter().map(|l| up(&l.ck_norm)).collect(),
            zeros: up(&vec![0f32; half * self.cfg.d]),
            dec: self.dec.iter().map(|l| GDec { n: [up(&l.att_norm), up(&l.q_norm), up(&l.k_norm), up(&l.cross_norm), up(&l.cq_norm), up(&l.ffn_norm)] }).collect(),
            dec_norm: up(&self.dec_norm),
            g: g.clone(),
        });
        // weights up and shaders compiled now
        let d = self.cfg.d;
        let _ = self.gpu_cross(&vec![0f32; 4 * d], 4, None);
        let cr = self.gpu_cross(&vec![0f32; 40 * d], 40, None);
        let p = self.prompt("ar", true, "verbatim");
        let _ = self.gpu_decode(&cr, &p, 2);
        // the copies on the card are the ones used now: the system can have these pages back
        for l in &self.enc {
            for w in [&l.ff1.0.w, &l.ff1.1.w, &l.ff1.2.w, &l.q.w, &l.k.w, &l.v.w, &l.o.w, &l.pw1.w, &l.pw2.w, &l.ff2.0.w, &l.ff2.1.w, &l.ff2.2.w] {
                w.drop_pages();
            }
        }
        self.bridge.w.drop_pages();
        for l in &self.dec {
            for w in [&l.ck.w, &l.cv.w, &l.q.w, &l.k.w, &l.v.w, &l.o.w, &l.cq.w, &l.co.w, &l.gate.w, &l.up.w, &l.down.w] {
                w.drop_pages();
            }
        }
        self.emb.drop_pages();
    }

    fn gpu_cross(&self, h: &[f32], t: usize, mid: Option<usize>) -> Cross {
        let gp = self.gpu.as_ref().unwrap();
        let g = &gp.g;
        let c = &self.cfg;
        let d = c.d;
        let hd = c.head_dim;
        let mut pass = g.pass();
        let x = pass.tmp(t * d);
        g.write(&x, h);
        let kept = mid.map(|_| pass.tmp(t * d));
        for (li, (l, gl)) in self.enc.iter().zip(&gp.enc).enumerate() {
            // feed-forward 1
            let n = pass.norm(&x, t, d, Some(&gl.n[0]), None, c.eps, true);
            let gg = pass.matmul(&n, t, &l.ff1.0.w, gl.b[0].as_ref());
            let u = pass.matmul(&n, t, &l.ff1.1.w, gl.b[1].as_ref());
            pass.swiglu(&gg, &u);
            let y = pass.matmul(&gg, t, &l.ff1.2.w, gl.b[2].as_ref());
            pass.add_scaled(&x, &y, c.ff_scale);
            // attention
            let n = pass.norm(&x, t, d, Some(&gl.n[1]), None, c.eps, true);
            let q = pass.matmul(&n, t, &l.q.w, None);
            let k = pass.matmul(&n, t, &l.k.w, None);
            let v = pass.matmul(&n, t, &l.v.w, None);
            let q = pass.norm(&q, t * c.heads, hd, Some(&gl.qn), None, c.eps, true);
            let k = pass.norm(&k, t * c.heads, hd, Some(&gl.kn), None, c.eps, true);
            pass.rope(&q, t, c.heads, hd, 0, c.theta);
            pass.rope(&k, t, c.heads, hd, 0, c.theta);
            let a = pass.attention(&q, t, &k, &v, t, c.heads, c.heads, hd, 1.0 / (hd as f32).sqrt(), None);
            let y = pass.matmul(&a, t, &l.o.w, gl.b[3].as_ref());
            pass.add_scaled(&x, &y, 1.0);
            // convolution
            let n = pass.norm(&x, t, d, Some(&gl.n[2]), None, c.eps, true);
            let pw = pass.matmul(&n, t, &l.pw1.w, gl.b[4].as_ref());
            let glu = pass.glu(&pw, t, d);
            let half = c.kernel / 2;
            let cv = pass.dwconv(&glu, t, d, &gl.dw, c.kernel, Some(&gl.dwb), &gp.zeros, half, half);
            pass.silu(&cv);
            let y = pass.matmul(&cv, t, &l.pw2.w, gl.b[5].as_ref());
            pass.add_scaled(&x, &y, 1.0);
            // feed-forward 2
            let n = pass.norm(&x, t, d, Some(&gl.n[3]), None, c.eps, true);
            let gg = pass.matmul(&n, t, &l.ff2.0.w, gl.b[6].as_ref());
            let u = pass.matmul(&n, t, &l.ff2.1.w, gl.b[7].as_ref());
            pass.swiglu(&gg, &u);
            let y = pass.matmul(&gg, t, &l.ff2.2.w, gl.b[8].as_ref());
            pass.add_scaled(&x, &y, c.ff_scale);
            if let (Some(k), true) = (&kept, mid == Some(li)) {
                pass.copy(&x, 0, k, 0, t * d);
            }
        }
        let xn = pass.norm(&x, t, d, Some(&gp.enc_norm), None, c.eps, true);
        let e = pass.matmul(&xn, t, &self.bridge.w, None);
        let mut outs: Vec<GT> = vec![];
        for (l, kn) in self.dec.iter().zip(&gp.ckn) {
            let k = pass.matmul(&e, t, &l.ck.w, None);
            let k = pass.norm(&k, t * c.dheads, c.dhead_dim, Some(kn), None, c.deps, true);
            let v = pass.matmul(&e, t, &l.cv.w, None);
            outs.push(k);
            outs.push(v);
        }
        let back = pass.run(&kept.iter().collect::<Vec<_>>());
        let g = outs.chunks(2).map(|kv| (kv[0].clone(), kv[1].clone())).collect();
        Cross { ck: vec![], cv: vec![], te: t, g, mid: back.into_iter().next() }
    }

    /// Greedy decoding on the card: one submission per token, 8 bytes read back.
    fn gpu_decode(&self, cross: &Cross, prompt: &[u32], max_new: usize) -> Vec<Token> {
        let gp = self.gpu.as_ref().unwrap();
        let g = &gp.g;
        let c = &self.cfg;
        let dd = c.dd;
        let (hq, hk, hd) = (c.dheads, c.dkv, c.dhead_dim);
        let kvd = hk * hd;
        let cap = c.max_len + prompt.len() + 1;
        let kc: Vec<GT> = (0..self.dec.len()).map(|_| g.tensor(cap * kvd)).collect();
        let vc: Vec<GT> = (0..self.dec.len()).map(|_| g.tensor(cap * kvd)).collect();
        let scale = 1.0 / (hd as f32).sqrt();
        let mut out = vec![];
        let mut pos = 0usize;
        let mut step_in: Vec<u32> = prompt.to_vec();
        let limit = max_new.min(c.max_len.saturating_sub(prompt.len()));
        while out.len() < limit && pos + step_in.len() < cap {
            let m = step_in.len();
            let mut pass = g.pass();
            let ids = pass.tmp(m);
            g.write(&ids, &step_in.iter().map(|&t| f32::from_bits(t)).collect::<Vec<f32>>());
            let x = pass.gather(&self.emb, &ids, m);
            for (li, (l, gl)) in self.dec.iter().zip(&gp.dec).enumerate() {
                let n = pass.norm(&x, m, dd, Some(&gl.n[0]), None, c.deps, true);
                let q = pass.matmul(&n, m, &l.q.w, None);
                let k = pass.matmul(&n, m, &l.k.w, None);
                let v = pass.matmul(&n, m, &l.v.w, None);
                let q = pass.norm(&q, m * hq, hd, Some(&gl.n[1]), None, c.deps, true);
                let k = pass.norm(&k, m * hk, hd, Some(&gl.n[2]), None, c.deps, true);
                pass.rope(&q, m, hq, hd, pos, c.dtheta);
                pass.rope(&k, m, hk, hd, pos, c.dtheta);
                pass.copy(&k, 0, &kc[li], pos * kvd, m * kvd);
                pass.copy(&v, 0, &vc[li], pos * kvd, m * kvd);
                let a = pass.attention(&q, m, &kc[li], &vc[li], pos + m, hq, hk, hd, scale, Some(pos));
                let o = pass.matmul(&a, m, &l.o.w, None);
                pass.add_scaled(&x, &o, 1.0);
                let n = pass.norm(&x, m, dd, Some(&gl.n[3]), None, c.deps, true);
                let q = pass.matmul(&n, m, &l.cq.w, None);
                let q = pass.norm(&q, m * hq, hd, Some(&gl.n[4]), None, c.deps, true);
                let (gk, gv) = &cross.g[li];
                let a = pass.attention(&q, m, gk, gv, cross.te, hq, hq, hd, scale, None);
                let o = pass.matmul(&a, m, &l.co.w, None);
                pass.add_scaled(&x, &o, 1.0);
                let n = pass.norm(&x, m, dd, Some(&gl.n[5]), None, c.deps, true);
                let gg = pass.matmul(&n, m, &l.gate.w, None);
                let u = pass.matmul(&n, m, &l.up.w, None);
                pass.swiglu(&gg, &u);
                let o = pass.matmul(&gg, m, &l.down.w, None);
                pass.add_scaled(&x, &o, 1.0);
            }
            let last = pass.tmp(dd);
            pass.copy(&x, (m - 1) * dd, &last, 0, dd);
            let ln = pass.norm(&last, 1, dd, Some(&gp.dec_norm), None, c.deps, true);
            let logits = pass.matmul(&ln, 1, &self.emb, None);
            let am = pass.argmax(&logits, self.emb.rows);
            let r = pass.run(&[&am]).pop().unwrap();
            let (id, p) = (r[0].to_bits(), r[1]);
            pos += m;
            if id == self.eos {
                break;
            }
            out.push(Token { id, p });
            step_in = vec![id];
        }
        out
    }
}


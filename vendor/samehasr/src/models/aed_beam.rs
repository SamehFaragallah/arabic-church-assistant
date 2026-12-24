//! Beam search for the sentence model's decoder, with phrase boosting (boost.rs). The `width` best sequences go on
//! together (one pass of the decoder for all of them, each with its own self-attention memory; the cross-attention
//! keys and values are shared); a sequence that writes the end mark is finished. The search goes on while an unfinished
//! sequence still scores better per piece than the `width`-th best finished one (stopping as soon as `width` are
//! finished, as Whisper does, ends lines early when phrases are boosted). The finished ones are ranked by their score
//! per piece.

use super::{Cohere, Cross, Token};
use crate::boost::{FollowCache, Phrases, State as PState, Vocab};
use crate::cpu;
use crate::models::search::{log_sum_exp, top_k};

/// How near its end (letters) an unfinished line must be to lose its bonus at the end of a sentence.
fn end_left() -> u16 {
    static V: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var("SAMEHASR_BOOST_END_LEFT").ok().and_then(|v| v.parse().ok()).unwrap_or(4))
}

struct Seq {
    toks: Vec<u32>,
    probs: Vec<f32>,
    score: f32,
    st: Option<PState>,
    kc: Vec<Vec<f32>>,
    vc: Vec<Vec<f32>>,
}

struct Cand {
    score: f32,
    parent: usize,
    tok: u32,
    lp: f32,
    st: Option<PState>,
}

impl Cohere {
    pub(crate) fn boost_vocab(&self) -> &Vocab {
        self.boost_vocab.get_or_init(|| {
            Vocab::new(self.pieces.len(), |i| {
                let p = self.pieces.get(i)?;
                if self.special.get(i).copied().unwrap_or(false) {
                    None
                } else if p.len() == 6 && p.starts_with("<0x") && p.ends_with('>') {
                    Some(String::new())
                } else {
                    Some(p.clone())
                }
            })
        })
    }

    /// One step for several sequences, each one new piece at position `pos` with its own memory: their logits.
    fn dec_beams(&self, toks: &[u32], pos: usize, kcs: &mut [Vec<Vec<f32>>], vcs: &mut [Vec<Vec<f32>>], cross: &Cross) -> Vec<f32> {
        let c = &self.cfg;
        let dd = c.dd;
        let (hq, hk, hd) = (c.dheads, c.dkv, c.dhead_dim);
        let m = toks.len();
        let scale = 1.0 / (hd as f32).sqrt();
        let mut x = vec![0f32; m * dd];
        for (i, &t) in toks.iter().enumerate() {
            self.emb.row_f32(t as usize, &mut x[i * dd..(i + 1) * dd]);
        }
        let mut n = vec![0f32; m * dd];
        let mut a = vec![0f32; m * hq * hd];
        for (li, l) in self.dec.iter().enumerate() {
            cpu::rms_norm_to(&x, &mut n, dd, Some(&l.att_norm), c.deps);
            let mut q = l.q.fwd(&n, m);
            let mut k = l.k.fwd(&n, m);
            let v = l.v.fwd(&n, m);
            cpu::rms_norm(&mut q, hd, Some(&l.q_norm), c.deps);
            cpu::rms_norm(&mut k, hd, Some(&l.k_norm), c.deps);
            for i in 0..m {
                let (qs, ks) = (i * hq * hd..(i + 1) * hq * hd, i * hk * hd..(i + 1) * hk * hd);
                cpu::rope(&mut q[qs.clone()], 1, hq, hd, pos, c.dtheta);
                cpu::rope(&mut k[ks.clone()], 1, hk, hd, pos, c.dtheta);
                kcs[i][li].extend_from_slice(&k[ks.clone()]);
                vcs[i][li].extend_from_slice(&v[ks]);
                let tk = kcs[i][li].len() / (hk * hd);
                cpu::attention(&q[qs.clone()], 1, &kcs[i][li], &vcs[i][li], tk, hq, hk, hd, scale, None, &mut a[qs]);
            }
            let y = l.o.fwd(&a, m);
            cpu::add(&mut x, &y);
            cpu::rms_norm_to(&x, &mut n, dd, Some(&l.cross_norm), c.deps);
            let mut q = l.cq.fwd(&n, m);
            cpu::rms_norm(&mut q, hd, Some(&l.cq_norm), c.deps);
            cpu::attention(&q, m, &cross.ck[li], &cross.cv[li], cross.te, hq, hq, hd, scale, None, &mut a);
            let y = l.co.fwd(&a, m);
            cpu::add(&mut x, &y);
            cpu::rms_norm_to(&x, &mut n, dd, Some(&l.ffn_norm), c.deps);
            let mut g = l.gate.fwd(&n, m);
            let u = l.up.fwd(&n, m);
            cpu::swiglu(&mut g, &u);
            let y = l.down.fwd(&g, m);
            cpu::add(&mut x, &y);
        }
        cpu::rms_norm(&mut x, dd, Some(&self.dec_norm), c.deps);
        let mut logits = vec![0f32; m * self.emb.rows];
        cpu::matmul(&x, m, &self.emb, None, &mut logits);
        logits
    }

    /// Beam search over one clip (the decoder on the processor). Returns the tokens (prompt excluded).
    pub fn decode_beam(&self, cross: &Cross, prompt: &[u32], max_new: usize, width: usize, ph: Option<&Phrases>) -> Vec<Token> {
        #[cfg(feature = "gpu")]
        if cross.ck.is_empty() && !cross.g.is_empty() {
            // (the cross keys and values come back from the card: the search runs on the processor)
            let c2 = self.cross_to_cpu(cross);
            return self.decode_beam(&c2, prompt, max_new, width, ph);
        }
        let _sp = crate::prof::span(11);
        let c = &self.cfg;
        let k = width.max(1);
        let nl = self.dec.len();
        let v = self.emb.rows;
        let eos = self.eos;
        let voc = ph.map(|_| self.boost_vocab());
        let mut follow = FollowCache::default();
        // the prompt, once
        let mut kc: Vec<Vec<f32>> = vec![Vec::new(); nl];
        let mut vc: Vec<Vec<f32>> = vec![Vec::new(); nl];
        let mut logits = self.dec_rows(prompt, 0, &mut kc, &mut vc, cross);
        let mut pos = prompt.len();
        let mut beams = vec![Seq { toks: vec![], probs: vec![], score: 0.0, st: ph.map(|p| p.start_once()), kc, vc }];
        let mut finished: Vec<(f32, Vec<u32>, Vec<f32>)> = vec![];
        let limit = max_new.min(c.max_len.saturating_sub(prompt.len()));
        let mut tmp = vec![];
        for _ in 0..limit {
            let m = beams.len();
            let mut cands: Vec<Cand> = vec![];
            for (i, b) in beams.iter().enumerate() {
                let row = &logits[i * v..(i + 1) * v];
                let lse = log_sum_exp(row, &mut tmp);
                let mut tried: Vec<u32> = vec![];
                let top = top_k(row, k + 1, None);
                let best = top.first().map(|t| t.1).unwrap_or(0.0);
                let best_lp = best - lse;
                let add = |tok: u32, lp: f32, cands: &mut Vec<Cand>| {
                    let (mut sc, mut st) = (b.score + lp, b.st);
                    if let (Some(ph), Some(voc), Some(s0)) = (ph, voc, st.as_mut()) {
                        // (at the end of the sentence a line far from its end keeps what matched: taking its bonus
                        // back would push the model to write the rest of the line after the sound has ended; a line
                        // within END_LEFT letters of its end loses it, so a nearly sung line is not left short)
                        if tok == eos {
                            sc += ph.finish_near(s0, end_left());
                        } else {
                            sc += ph.step_gain(s0, voc.chars(tok), ph.gain(lp, best_lp));
                        }
                    }
                    cands.push(Cand { score: sc, parent: i, tok, lp, st });
                };
                for &(t, x) in &top {
                    add(t, x - lse, &mut cands);
                    tried.push(t);
                }
                if let (Some(ph), Some(voc), Some(st)) = (ph, voc, b.st) {
                    let start = ph.start_once();
                    for set in [follow.get(voc, ph, &st), follow.get(voc, ph, &start)] {
                        for &t in set.iter() {
                            if t as usize >= v {
                                continue;
                            }
                            let x = row[t as usize];
                            if x < best - 15.0 || tried.contains(&t) {
                                continue;
                            }
                            tried.push(t);
                            add(t, x - lse, &mut cands);
                        }
                    }
                }
            }
            let _ = m;
            cands.sort_by(|x, y| y.score.total_cmp(&x.score));
            let mut next: Vec<Cand> = vec![];
            for cd in cands {
                if cd.tok == eos {
                    let b = &beams[cd.parent];
                    finished.push((cd.score, b.toks.clone(), b.probs.clone()));
                } else {
                    next.push(cd);
                    if next.len() == k {
                        break;
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            if finished.len() >= k {
                let mut fs: Vec<f32> = finished.iter().map(|f| f.0 / (f.1.len() + 1) as f32).collect();
                fs.sort_by(|x, y| y.total_cmp(x));
                let best_live = next
                    .iter()
                    .map(|cd| cd.score / (beams[cd.parent].toks.len() + 2) as f32)
                    .fold(f32::NEG_INFINITY, f32::max);
                if best_live <= fs[k - 1] {
                    break;
                }
            }
            // the new sequences: a parent's memory moves to its last child, the others get copies
            let mut uses = vec![0usize; beams.len()];
            for cd in &next {
                uses[cd.parent] += 1;
            }
            let mut new_beams: Vec<Seq> = Vec::with_capacity(next.len());
            for cd in &next {
                let p = cd.parent;
                uses[p] -= 1;
                let (kc, vc) = if uses[p] == 0 {
                    (std::mem::take(&mut beams[p].kc), std::mem::take(&mut beams[p].vc))
                } else {
                    (beams[p].kc.clone(), beams[p].vc.clone())
                };
                let mut toks = beams[p].toks.clone();
                toks.push(cd.tok);
                let mut probs = beams[p].probs.clone();
                probs.push(cd.lp.exp());
                new_beams.push(Seq { toks, probs, score: cd.score, st: cd.st, kc, vc });
            }
            beams = new_beams;
            let toks: Vec<u32> = beams.iter().map(|b| *b.toks.last().unwrap()).collect();
            let mut kcs: Vec<Vec<Vec<f32>>> = beams.iter_mut().map(|b| std::mem::take(&mut b.kc)).collect();
            let mut vcs: Vec<Vec<Vec<f32>>> = beams.iter_mut().map(|b| std::mem::take(&mut b.vc)).collect();
            logits = self.dec_beams(&toks, pos, &mut kcs, &mut vcs, cross);
            for ((b, kc), vc) in beams.iter_mut().zip(kcs).zip(vcs) {
                b.kc = kc;
                b.vc = vc;
            }
            pos += 1;
        }
        if finished.is_empty() {
            // (the length limit came first: the live sequences as they are)
            for b in &beams {
                finished.push((b.score, b.toks.clone(), b.probs.clone()));
            }
        }
        let best = finished
            .into_iter()
            .max_by(|x, y| (x.0 / (x.1.len() + 1) as f32).total_cmp(&(y.0 / (y.1.len() + 1) as f32)))
            .unwrap();
        best.1.into_iter().zip(best.2).map(|(id, p)| Token { id, p }).collect()
    }
}

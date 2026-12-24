//! Beam search for the RNN-T head, with phrase boosting (boost.rs). Frame by frame, as the stream goes: every
//! hypothesis may write up to `max_sym` pieces in a frame and then ends the frame with a blank (the transducer's own
//! rule, so the scores are true path probabilities); hypotheses that have written the same pieces are merged (their
//! probabilities added), and the `width` best go on. Pieces every hypothesis agrees on are final at once (the live
//! words never change once sent); the rest wait until the hypotheses agree or the turn ends, when the best is taken.
//! Live (a stream with `live_margin`), only the hypotheses within that margin of the best must agree, and the others,
//! which disagree with what is then sent, are dropped: words go up while they are spoken instead of at the pause. And
//! live (`live_lag`), a word the likely hypotheses disagree about may wait, but not the words written after it: once
//! the best hypothesis has had a piece written at least LATER after the disputed one for `live_lag` frames, its pieces
//! up to there go up (a stray word written over band music, which one likely hypothesis has and another has not, held
//! back every word after it: 13 s once, sermon words waiting until the hypotheses agreed). A disputed word with nothing
//! written after it still waits: sent at once, a stray word over music made the beam keep writing more of them.

use std::collections::HashMap;
use std::sync::Arc;

/// Live (`live_lag`): how much later than a disputed piece (in seconds) a piece must have been written for the wait for
/// it to send the disputed one too.
const LATER: f32 = 0.5;

use super::{FastConformer, Stream};
use crate::boost::{FollowCache, Phrases, State as PState, Vocab};
use crate::cpu;
use crate::models::search::{hash_push, log_add, log_sum_exp, top_k};

/// The prediction network's state after a hypothesis's last piece, shared by the hypotheses that have it.
pub(crate) struct Pred {
    h: Vec<f32>, // LSTM h, every layer
    c: Vec<f32>, // LSTM c, every layer
    g: Vec<f32>, // its projection, the joint's prediction side
}

/// Pieces written, newest first (shared tails).
pub(crate) struct Piece {
    tok: u32,
    frame: u32,
    p: f32,
    prev: Option<Arc<Piece>>,
}

impl Drop for Piece {
    fn drop(&mut self) {
        // (a long list is let go of in a loop, not by recursion)
        let mut next = self.prev.take();
        while let Some(a) = next {
            match Arc::try_unwrap(a) {
                Ok(mut p) => next = p.prev.take(),
                Err(_) => break,
            }
        }
    }
}

#[derive(Clone)]
pub(crate) struct Hyp {
    score: f32,
    pred: Arc<Pred>,
    /// the pieces after the ones every hypothesis agreed on (those are in the stream's tokens)
    last: Option<Arc<Piece>>,
    n: usize,
    hash: u64,
    st: Option<PState>,
}

impl Hyp {
    fn pieces(&self) -> Vec<(u32, u32, f32)> {
        let mut v = Vec::with_capacity(self.n);
        let mut p = self.last.as_ref();
        while let Some(x) = p {
            v.push((x.tok, x.frame, x.p));
            p = x.prev.as_ref();
        }
        v.reverse();
        v
    }
}

pub struct Beam {
    pub width: usize,
    pub phrases: Option<Arc<Phrases>>,
    /// most pieces one hypothesis writes in one frame
    pub max_sym: usize,
    pub(crate) hyps: Vec<Hyp>,
    follow: FollowCache,
}

struct Cand {
    score: f32,
    parent: usize,
    tok: u32,
    lp: f32,
    st: Option<PState>,
}

impl FastConformer {
    pub(crate) fn boost_vocab(&self) -> &Vocab {
        self.boost_vocab.get_or_init(|| {
            Vocab::new(self.cfg.vocab, |i| {
                let p = self.pieces.get(i)?;
                if super::is_tag(p) { None } else { Some(p.clone()) }
            })
        })
    }

    /// Beam search and phrase boosting for a stream: `width` 1 and no phrases is greedy decoding as before (the beam
    /// is let go of; the best hypothesis carries on). Can change at any time: hypotheses carry over.
    pub fn set_decoding(&self, s: &mut Stream, width: usize, phrases: Option<Arc<Phrases>>) {
        let width = width.clamp(1, 32);
        if width == 1 && phrases.is_none() {
            if s.beam.is_some() {
                self.to_greedy(s);
            }
            return;
        }
        if s.beam.is_none() {
            let pred = Arc::new(Pred { h: s.h.concat(), c: s.cst.concat(), g: s.g.clone() });
            let hyp = Hyp { score: 0.0, pred, last: None, n: 0, hash: 0, st: None };
            s.beam = Some(Box::new(Beam { width, phrases: None, max_sym: 4, hyps: vec![hyp], follow: FollowCache::default() }));
        }
        let changed = {
            let b = s.beam.as_mut().unwrap();
            b.width = width;
            let changed = b.phrases.as_ref().map(|p| p.key) != phrases.as_ref().map(|p| p.key);
            b.phrases = phrases;
            changed
        };
        if changed {
            self.rekey(s);
        }
    }

    /// Each hypothesis's place in the (new) phrases, from the turn's pieces.
    fn rekey(&self, s: &mut Stream) {
        let Some(b) = s.beam.as_mut() else { return };
        let Some(ph) = b.phrases.clone() else {
            for h in b.hyps.iter_mut() {
                h.st = None;
            }
            return;
        };
        let voc = self.boost_vocab();
        let mut base = ph.start();
        for &t in &s.tokens {
            ph.step(&mut base, voc.chars(t));
        }
        for h in b.hyps.iter_mut() {
            let mut st = base;
            for (t, _, _) in h.pieces() {
                ph.step(&mut st, voc.chars(t));
            }
            h.st = Some(st);
        }
    }

    /// Back to greedy decoding: the best hypothesis's pieces and state carry on.
    fn to_greedy(&self, s: &mut Stream) {
        self.beam_end_turn(s, false);
        let Some(b) = s.beam.take() else { return };
        let h = &b.hyps[0];
        let hd = self.cfg.pred_hidden;
        for l in 0..self.cfg.pred_layers {
            s.h[l].copy_from_slice(&h.pred.h[l * hd..(l + 1) * hd]);
            s.cst[l].copy_from_slice(&h.pred.c[l * hd..(l + 1) * hd]);
        }
        s.g = h.pred.g.clone();
        s.last = s.tokens.last().map(|&t| t as usize).unwrap_or(self.cfg.blank);
    }

    /// The prediction network for several hypotheses' new pieces at once.
    fn pred_batch(&self, toks: &[u32], parents: &[&Pred]) -> Vec<Pred> {
        let _sp = crate::prof::span(8);
        let c = &self.cfg;
        let (m, hd) = (toks.len(), c.pred_hidden);
        let mut x = vec![0f32; m * hd];
        for (i, &t) in toks.iter().enumerate() {
            if (t as usize) < self.embed.rows {
                self.embed.row_f32(t as usize, &mut x[i * hd..(i + 1) * hd]);
            }
        }
        let mut hs = vec![0f32; m * c.pred_layers * hd];
        let mut cs = vec![0f32; m * c.pred_layers * hd];
        let mut hprev = vec![0f32; m * hd];
        let mut g1 = vec![0f32; m * 4 * hd];
        let mut g2 = vec![0f32; m * 4 * hd];
        for (li, (wih, whh, b)) in self.lstm.iter().enumerate() {
            for (i, p) in parents.iter().enumerate() {
                hprev[i * hd..(i + 1) * hd].copy_from_slice(&p.h[li * hd..(li + 1) * hd]);
            }
            cpu::matmul(&x, m, wih, Some(b), &mut g1);
            cpu::matmul(&hprev, m, whh, None, &mut g2);
            for (i, p) in parents.iter().enumerate() {
                let (a1, a2) = (&g1[i * 4 * hd..(i + 1) * 4 * hd], &g2[i * 4 * hd..(i + 1) * 4 * hd]);
                let o = (i * c.pred_layers + li) * hd;
                for e in 0..hd {
                    let ig = cpu::sigmoid(a1[e] + a2[e]);
                    let fg = cpu::sigmoid(a1[hd + e] + a2[hd + e]);
                    let gg = (a1[2 * hd + e] + a2[2 * hd + e]).tanh();
                    let og = cpu::sigmoid(a1[3 * hd + e] + a2[3 * hd + e]);
                    let cc = fg * p.c[li * hd + e] + ig * gg;
                    cs[o + e] = cc;
                    hs[o + e] = og * cc.tanh();
                    x[i * hd + e] = hs[o + e];
                }
            }
        }
        let jo = self.pred_proj.out();
        let mut g = vec![0f32; m * jo];
        self.pred_proj.fwd(&x, m, &mut g);
        (0..m)
            .map(|i| {
                let span = i * c.pred_layers * hd..(i + 1) * c.pred_layers * hd;
                Pred { h: hs[span.clone()].to_vec(), c: cs[span].to_vec(), g: g[i * jo..(i + 1) * jo].to_vec() }
            })
            .collect()
    }

    /// One encoder frame through the beam.
    pub(crate) fn beam_frame(&self, b: &mut Beam, enc: &[f32], frame: u32) {
        let c = &self.cfg;
        let jh = enc.len();
        let v = self.joint_out.out();
        let blank = c.blank;
        let k = b.width.max(1);
        let voc = b.phrases.as_ref().map(|_| self.boost_vocab());
        let ph = b.phrases.clone();
        let mut a: Vec<Hyp> = std::mem::take(&mut b.hyps);
        let mut done: Vec<Hyp> = Vec::with_capacity(4 * k);
        let mut index: HashMap<(u64, usize), usize> = HashMap::new();
        let mut z = vec![];
        let mut lg = vec![];
        let mut tmp = vec![];
        for s in 0..=b.max_sym {
            if a.is_empty() {
                break;
            }
            let m = a.len();
            // the joint for every hypothesis at once
            z.clear();
            z.resize(m * jh, 0f32);
            for (i, h) in a.iter().enumerate() {
                for e in 0..jh {
                    z[i * jh + e] = (enc[e] + h.pred.g[e]).max(0.0);
                }
            }
            lg.clear();
            lg.resize(m * v, 0f32);
            {
                let _sp = crate::prof::span(9);
                self.joint_out.fwd(&z, m, &mut lg);
            }
            // (log-probabilities are the logits less each row's normaliser, taken only where needed)
            let lse: Vec<f32> = (0..m).map(|i| log_sum_exp(&lg[i * v..(i + 1) * v], &mut tmp)).collect();
            let expand = s < b.max_sym;
            let mut cands: Vec<Cand> = vec![];
            if expand {
                for (i, h) in a.iter().enumerate() {
                    let row = &lg[i * v..(i + 1) * v];
                    let mut tried: Vec<u32> = vec![];
                    let top = top_k(row, k, Some(blank));
                    let best = top.first().map(|t| t.1).unwrap_or(0.0);
                    // (the step's most likely piece, the blank included: only pieces near it earn a bonus)
                    let best_lp = best.max(row[blank]) - lse[i];
                    let add = |tok: u32, lp: f32, cands: &mut Vec<Cand>| {
                        let (mut sc, mut st) = (h.score + lp, h.st);
                        if let (Some(ph), Some(voc), Some(s0)) = (ph.as_deref(), voc, st.as_mut()) {
                            sc += ph.step_gain(s0, voc.chars(tok), ph.gain(lp, best_lp));
                        }
                        cands.push(Cand { score: sc, parent: i, tok, lp, st });
                    };
                    for &(t, x) in &top {
                        add(t, x - lse[i], &mut cands);
                        tried.push(t);
                    }
                    // pieces that go on with a phrase (or start one), even if the model ranks them lower
                    if let (Some(ph), Some(voc), Some(st)) = (ph.as_deref(), voc, h.st) {
                        let start = ph.start();
                        let sets = [b.follow.get(voc, ph, &st), b.follow.get(voc, ph, &start)];
                        for set in sets.iter() {
                            for &t in set.iter() {
                                let x = row[t as usize];
                                if x < best - 15.0 || tried.contains(&t) {
                                    continue;
                                }
                                tried.push(t);
                                add(t, x - lse[i], &mut cands);
                            }
                        }
                    }
                }
            }
            // every hypothesis here may end the frame with a blank
            for (i, h) in a.iter().enumerate() {
                let sc = h.score + lg[i * v + blank] - lse[i];
                match index.get(&(h.hash, h.n)) {
                    Some(&j) => done[j].score = log_add(done[j].score, sc),
                    None => {
                        index.insert((h.hash, h.n), done.len());
                        let mut hb = h.clone();
                        hb.score = sc;
                        done.push(hb);
                    }
                }
            }
            if !expand || cands.is_empty() {
                break;
            }
            // the best new pieces go on (only those that could still be among the best at the frame's end)
            let floor = if done.len() >= k {
                let mut sc: Vec<f32> = done.iter().map(|h| h.score).collect();
                sc.sort_by(|x, y| y.total_cmp(x));
                sc[k - 1]
            } else {
                f32::NEG_INFINITY
            };
            cands.retain(|c| c.score > floor);
            cands.sort_by(|x, y| y.score.total_cmp(&x.score));
            cands.truncate(k);
            if cands.is_empty() {
                break;
            }
            let toks: Vec<u32> = cands.iter().map(|c| c.tok).collect();
            let parents: Vec<&Pred> = cands.iter().map(|c| &*a[c.parent].pred).collect();
            let preds = self.pred_batch(&toks, &parents);
            let next: Vec<Hyp> = cands
                .iter()
                .zip(preds)
                .map(|(cd, pred)| {
                    let h = &a[cd.parent];
                    Hyp {
                        score: cd.score,
                        pred: Arc::new(pred),
                        last: Some(Arc::new(Piece { tok: cd.tok, frame, p: cd.lp.exp(), prev: h.last.clone() })),
                        n: h.n + 1,
                        hash: hash_push(h.hash, cd.tok),
                        st: cd.st,
                    }
                })
                .collect();
            a = next;
        }
        done.sort_by(|x, y| y.score.total_cmp(&x.score));
        done.truncate(k);
        // scores relative to the best (they only compare)
        if let Some(top) = done.first().map(|h| h.score) {
            for h in done.iter_mut() {
                h.score -= top;
            }
        }
        b.hyps = done;
    }

    /// The frames of a block through the beam, then the pieces every hypothesis agrees on become final.
    pub(crate) fn beam_frames(&self, s: &mut Stream, enc: &[f32], t: usize) {
        let jh = self.cfg.pred_hidden;
        let mut b = s.beam.take().unwrap();
        for ti in 0..t {
            self.beam_frame(&mut b, &enc[ti * jh..(ti + 1) * jh], s.frames as u32);
            s.frames += 1;
        }
        s.beam = Some(b);
        self.settle(s);
    }

    /// Moves the pieces all hypotheses share (live: all the likely ones; and the best one's pieces written `live_lag`
    /// frames ago or more, once one of them was written at least LATER after the first piece the likely ones disagree
    /// about) into the stream's tokens.
    fn settle(&self, s: &mut Stream) {
        let margin = s.live_margin;
        let (lag, now) = (s.live_lag, s.frames as u32);
        let Some(b) = s.beam.as_mut() else { return };
        // (the hypotheses are best first, scored against the best)
        let lists: Vec<Vec<(u32, u32, f32)>> = b.hyps.iter().map(|h| h.pieces()).collect();
        let Some(first) = lists.first() else { return };
        let top = b.hyps[0].score;
        let mut n = first.len();
        for (h, l) in b.hyps.iter().zip(&lists).skip(1) {
            if margin.is_some_and(|m| h.score < top - m) {
                continue;
            }
            n = n.min(l.iter().zip(first).take_while(|(x, y)| x.0 == y.0).count());
        }
        if let Some(lag) = lag {
            let old = first.iter().take_while(|x| now.saturating_sub(x.1) >= lag).count();
            let later = ((LATER * 16000.0) as usize).div_ceil(self.frame_samples().max(1)) as u32;
            if old > n && first[old - 1].1 >= first[n].1 + later {
                n = old;
            }
        }
        self.settle_n(s, lists, n);
    }

    /// The best hypothesis's pieces not settled yet: (piece, frame it was written in), oldest first.
    pub(crate) fn beam_best(&self, s: &Stream) -> Vec<(u32, u32)> {
        match s.beam.as_ref().and_then(|b| b.hyps.first()) {
            Some(h) => h.pieces().into_iter().map(|(t, f, _)| (t, f)).collect(),
            None => vec![],
        }
    }

    /// Settles the best hypothesis's first `n` pieces not settled yet (a turn closed before its last word: the words
    /// before it); the hypotheses that disagree with them are dropped.
    pub(crate) fn beam_settle_best(&self, s: &mut Stream, n: usize) {
        let Some(b) = s.beam.as_ref() else { return };
        let lists: Vec<Vec<(u32, u32, f32)>> = b.hyps.iter().map(|h| h.pieces()).collect();
        let n = n.min(lists.first().map(|l| l.len()).unwrap_or(0));
        self.settle_n(s, lists, n);
    }

    /// Moves the best hypothesis's (`lists[0]`'s) first `n` pieces into the stream's tokens and keeps only the
    /// hypotheses that agree with them.
    fn settle_n(&self, s: &mut Stream, lists: Vec<Vec<(u32, u32, f32)>>, n: usize) {
        let Some(b) = s.beam.as_mut() else { return };
        let Some(first) = lists.first() else { return };
        if n == 0 {
            return;
        }
        let first = first.clone();
        for &(t, f, p) in &first[..n] {
            s.tokens.push(t);
            s.token_frames.push(f);
            s.token_probs.push(p);
        }
        // (an unlikely hypothesis that disagrees with what was settled is dropped)
        let agrees = |l: &Vec<(u32, u32, f32)>| l.len() >= n && l[..n].iter().zip(&first[..n]).all(|(x, y)| x.0 == y.0);
        let keep: Vec<bool> = lists.iter().map(agrees).collect();
        let mut i = 0;
        b.hyps.retain(|_| {
            i += 1;
            keep[i - 1]
        });
        let lists: Vec<Vec<(u32, u32, f32)>> = lists.into_iter().zip(&keep).filter(|(_, k)| **k).map(|(l, _)| l).collect();
        for (h, l) in b.hyps.iter_mut().zip(&lists) {
            let mut last: Option<Arc<Piece>> = None;
            let mut hash = 0u64;
            for &(t, f, p) in &l[n..] {
                last = Some(Arc::new(Piece { tok: t, frame: f, p, prev: last }));
                hash = hash_push(hash, t);
            }
            h.last = last;
            h.n = l.len() - n;
            h.hash = hash;
        }
    }

    /// The end of a turn (or of a recording): the best hypothesis (a phrase not finished loses its bonus) gives the
    /// rest of the pieces, and the beam starts again from it alone.
    pub(crate) fn beam_end_turn(&self, s: &mut Stream, new_turn: bool) {
        let Some(b) = s.beam.as_mut() else { return };
        if b.hyps.is_empty() {
            return;
        }
        let ph = b.phrases.clone();
        let mut best = 0;
        let mut best_sc = f32::NEG_INFINITY;
        for (i, h) in b.hyps.iter().enumerate() {
            let sc = h.score + match (ph.as_deref(), h.st.as_ref()) {
                (Some(p), Some(st)) => p.finish(st),
                _ => 0.0,
            };
            if sc > best_sc {
                best_sc = sc;
                best = i;
            }
        }
        let h = b.hyps.swap_remove(best);
        for (t, f, p) in h.pieces() {
            s.tokens.push(t);
            s.token_frames.push(f);
            s.token_probs.push(p);
        }
        let st = match (&ph, new_turn) {
            (Some(p), true) => Some(p.start()),
            _ => h.st,
        };
        b.hyps = vec![Hyp { score: 0.0, pred: h.pred.clone(), last: None, n: 0, hash: 0, st }];
    }
}

impl Beam {
    /// Hypotheses kept (for tests and logs).
    pub fn len(&self) -> usize {
        self.hyps.len()
    }
    pub fn is_empty(&self) -> bool {
        self.hyps.is_empty()
    }
}

#[allow(dead_code)]
fn _unused(_: &Stream) {}

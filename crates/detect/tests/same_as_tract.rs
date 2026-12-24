//! Our own running of the two networks against tract's (the library it replaced), number for number: the voice
//! detector frame by frame over the whole of church_cut.wav with its state carried, the singing detector at every
//! 2-second look of it, both on made-up sound (silence, a loud sine, noise), and the decisions built on them (where
//! speech starts and ends, the kind chosen at each look). Run with --nocapture to see the largest differences.
#![cfg(church_recording)]
use std::path::PathBuf;
use std::sync::Arc;

use aca_detect::{Isa, Net};
use aca_speech::gain::Framer;
use aca_speech::kind::Features;
use aca_speech::segmenter::{Kind, Segmenter};
use tract_onnx::prelude::*;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn engine(f: &str) -> PathBuf {
    root().join("engine").join(f)
}

fn church() -> Vec<Vec<f32>> {
    let audio = aca_speech::wav::read_16k_mono(&root().join("crates/speech/tests/data/church_cut.wav")).expect("church_cut.wav");
    Framer::default().push(&audio)
}

/// Made-up sound, 4 s: silence, a loud sine (440 Hz at 0.9 with 3 kHz at 0.05), noise (even, -0.5 to 0.5).
fn made_up() -> Vec<(&'static str, Vec<f32>)> {
    let n = 4 * 16000;
    let sine = (0..n).map(|i| {
        let t = i as f32 / 16000.0;
        0.9 * (2.0 * std::f32::consts::PI * 440.0 * t).sin() + 0.05 * (2.0 * std::f32::consts::PI * 3000.0 * t).sin()
    });
    let mut seed = 0x2545F4914F6CDD1Du64;
    let noise = (0..n).map(move |_| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 40) as f32 / (1u64 << 24) as f32 - 0.5
    });
    vec![("silence", vec![0.0; n]), ("loud sine", sine.collect()), ("noise", noise.collect())]
}

type Plan = Arc<TypedRunnableModel>;

fn tract_vad() -> Plan {
    tract_onnx::onnx()
        .model_for_path(engine("silero_vad.onnx"))
        .and_then(|m| m.with_input_fact(0, f32::fact([1, 576]).into()))
        .and_then(|m| m.with_input_fact(1, f32::fact([1, 1, 128]).into()))
        .and_then(|m| m.with_input_fact(2, f32::fact([1, 1, 128]).into()))
        .and_then(|m| m.into_optimized())
        .and_then(|m| m.into_runnable())
        .expect("tract: silero_vad.onnx")
}

fn tract_kind() -> Plan {
    tract_onnx::onnx()
        .model_for_path(engine("sound_kind.onnx"))
        .and_then(|m| m.with_input_fact(0, f32::fact([1, 200, 64]).into()))
        .and_then(|m| m.into_optimized())
        .and_then(|m| m.into_runnable())
        .expect("tract: sound_kind.onnx")
}

fn ours_vad(isa: Isa) -> Net {
    let bytes = std::fs::read(engine("silero_vad.onnx")).expect("silero_vad.onnx");
    Net::with_isa(&bytes, &[&[1, 576], &[1, 1, 128], &[1, 1, 128]], isa).expect("ours: silero_vad.onnx")
}

fn ours_kind(isa: Isa) -> Net {
    let bytes = std::fs::read(engine("sound_kind.onnx")).expect("sound_kind.onnx");
    Net::with_isa(&bytes, &[&[1, 200, 64]], isa).expect("ours: sound_kind.onnx")
}

fn isas() -> Vec<Isa> {
    Isa::all()
}

/// The voice detector as vad.rs runs it: 64 samples of the frame before + the frame, h and c carried.
struct Vad {
    ctx: Vec<f32>,
    h: Vec<f32>,
    c: Vec<f32>,
}

impl Vad {
    fn new() -> Vad {
        Vad { ctx: vec![0.0; 64], h: vec![0.0; 128], c: vec![0.0; 128] }
    }

    fn x(&self, frame: &[f32]) -> Vec<f32> {
        let mut x = self.ctx.clone();
        x.extend_from_slice(frame);
        x.resize(576, 0.0);
        x
    }

    /// -> (chance, h, c)
    fn ours(&mut self, net: &Net, frame: &[f32]) -> (f32, Vec<f32>, Vec<f32>) {
        let out = net.run(&[&self.x(frame), &self.h, &self.c]).expect("ours: run");
        self.h = out[1].clone();
        self.c = out[2].clone();
        self.ctx = frame[frame.len() - 64..].to_vec();
        (out[0][0], out[1].clone(), out[2].clone())
    }

    fn tract(&mut self, plan: &Plan, frame: &[f32]) -> (f32, Vec<f32>, Vec<f32>) {
        let t = |s: &[usize], v: &[f32]| Tensor::from_shape(s, v).expect("tensor");
        let out = plan.run(tvec!(t(&[1, 576], &self.x(frame)).into(), t(&[1, 1, 128], &self.h).into(), t(&[1, 1, 128], &self.c).into())).expect("tract: run");
        let v = |i: usize| -> Vec<f32> { out[i].to_plain_array_view::<f32>().expect("f32").iter().copied().collect() };
        let (p, h, c) = (v(0)[0], v(1), v(2));
        self.h = h.clone();
        self.c = c.clone();
        self.ctx = frame[frame.len() - 64..].to_vec();
        (p, h, c)
    }
}

fn diff(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).fold(0f32, |m, (x, y)| m.max((x - y).abs()))
}

/// Both voice detectors over the same frames, each with its own state carried. -> (the chances: ours, tract's),
/// largest differences of the chance, of h (between -1 and 1), of c relative to its size (the cell's sums grow, to 56
/// on this recording), and the largest c. (21 Dec 2026, against the network worked out in float64 over the whole
/// recording: tract and onnxruntime are within 1.7e-6 and 1.1e-6 on the chance, 7.5e-6 on h, 2.5e-5 and 2.7e-5 on c
/// relative to its size; ours with AVX2 1.7e-6, 8.2e-6, 1.2e-5; AVX-512 1.6e-6, 6.6e-6, 1.0e-5; SSE2 without fused
/// multiply-add 2.1e-6, 1.5e-5, 2.5e-5. Two float32 runs differ by about that much, whichever is nearer the truth.)
fn both_vad(net: &Net, plan: &Plan, frames: &[Vec<f32>]) -> (Vec<f32>, Vec<f32>, f32, f32, f32, f32) {
    let (mut a, mut b) = (Vad::new(), Vad::new());
    let (mut pa, mut pb) = (vec![], vec![]);
    let (mut dp, mut dh, mut dc, mut top_c) = (0f32, 0f32, 0f32, 0f32);
    for fr in frames {
        let (p1, h1, c1) = a.ours(net, fr);
        let (p2, h2, c2) = b.tract(plan, fr);
        dp = dp.max((p1 - p2).abs());
        dh = dh.max(diff(&h1, &h2));
        dc = c1.iter().zip(&c2).fold(dc, |m, (x, y)| m.max((x - y).abs() / y.abs().max(1.0)));
        top_c = c2.iter().fold(top_c, |m, y| m.max(y.abs()));
        pa.push(p1);
        pb.push(p2);
    }
    (pa, pb, dp, dh, dc, top_c)
}

#[test]
fn voice_detector_frame_by_frame() {
    let frames = church();
    let plan = tract_vad();
    let want: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root().join("crates/speech/tests/data/detectors_expected.json")).expect("expected")).expect("json");
    for isa in isas() {
        let net = ours_vad(isa);
        let (pa, _, dp, dh, dc, top_c) = both_vad(&net, &plan, &frames);
        let ort = pa.iter().enumerate().fold(0f64, |m, (i, p)| m.max((*p as f64 - want["vad"][i].as_f64().unwrap_or(f64::NAN)).abs()));
        println!(
            "voice detector, {isa:?}, church_cut.wav ({} frames, state carried): largest difference from tract: chance {dp:.2e}, h {dh:.2e}, c {dc:.2e} of its size (c up to {top_c:.1}); from onnxruntime: chance {ort:.2e}",
            frames.len()
        );
        assert!(dp < 1e-4 && dh < 1e-4 && dc < 1e-4, "{isa:?}");
        assert!(ort < 1e-4, "{isa:?}: onnxruntime");
        for (name, sound) in made_up() {
            let fr = Framer::default().push(&sound);
            let (pa, pb, dp, dh, dc, _) = both_vad(&net, &plan, &fr);
            let top = |p: &[f32]| p.iter().fold(0f32, |m, x| m.max(*x));
            println!(
                "voice detector, {isa:?}, {name} ({} frames): largest difference chance {dp:.2e}, h {dh:.2e}, c {dc:.2e} of its size (highest chance: ours {:.4}, tract {:.4})",
                fr.len(),
                top(&pa),
                top(&pb)
            );
            assert!(dp < 1e-4 && dh < 1e-4 && dc < 1e-4, "{isa:?} {name}");
        }
    }
}

/// The looks SoundKind::feed takes (kind.rs): every half second once 2 s are in, the last 200 frames of features.
fn looks(sound: &[f32]) -> Vec<(usize, Vec<f32>)> {
    let feats = Features::default();
    let need = 400 + 160 * 199;
    let (mut buf, mut since, mut out) = (Vec::<f32>::new(), 0usize, vec![]);
    for (i, fr) in Framer::default().push(sound).iter().enumerate() {
        buf.extend_from_slice(fr);
        if buf.len() > need {
            let k = buf.len() - need;
            buf.drain(..k);
        }
        since += fr.len();
        if since < 8000 || buf.len() < need {
            continue;
        }
        since = 0;
        let f = feats.compute(&buf);
        out.push((i, f[f.len() - 200..].iter().flat_map(|r| r.iter().copied()).collect()));
    }
    out
}

fn tract_logits(plan: &Plan, x: &[f32]) -> Vec<f32> {
    let out = plan.run(tvec!(Tensor::from_shape(&[1, 200, 64], x).expect("tensor").into())).expect("tract: run");
    out[0].to_plain_array_view::<f32>().expect("f32").iter().copied().collect()
}

/// SoundKind::feed's choice: the softmax of each look, the mean of the last three, the largest (kind.rs).
fn kinds(logits: &[Vec<f32>]) -> Vec<(usize, [f64; 4])> {
    let mut hist: Vec<[f32; 4]> = vec![];
    logits
        .iter()
        .map(|l| {
            let mx = l.iter().take(4).copied().fold(f32::NEG_INFINITY, f32::max);
            let mut p = [0f32; 4];
            for i in 0..4 {
                p[i] = (l[i] - mx).exp();
            }
            let s = p.iter().sum::<f32>();
            p.iter_mut().for_each(|v| *v /= s);
            hist.push(p);
            if hist.len() > 3 {
                hist.remove(0);
            }
            let mut ps = [0f32; 4];
            for h in &hist {
                for i in 0..4 {
                    ps[i] += h[i];
                }
            }
            ps.iter_mut().for_each(|v| *v /= hist.len() as f32);
            let mut best = 0;
            for i in 1..4 {
                if ps[i] > ps[best] {
                    best = i;
                }
            }
            (best, ps.map(|v| aca_speech::py_round(v as f64, 3)))
        })
        .collect()
}

#[test]
fn singing_detector_every_look() {
    let audio: Vec<f32> = church().concat();
    let plan = tract_kind();
    let want: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root().join("crates/speech/tests/data/detectors_expected.json")).expect("expected")).expect("json");
    let church_looks = looks(&audio);
    let tract_church: Vec<Vec<f32>> = church_looks.iter().map(|(_, x)| tract_logits(&plan, x)).collect();
    for isa in isas() {
        let net = ours_kind(isa);
        let mut worst = 0f32;
        let mut ours_church = vec![];
        for ((_, x), t) in church_looks.iter().zip(&tract_church) {
            let o = net.run(&[x]).expect("ours: run").remove(0);
            worst = worst.max(diff(&o, t));
            ours_church.push(o);
        }
        let (ko, kt) = (kinds(&ours_church), kinds(&tract_church));
        let same = ko.iter().zip(&kt).filter(|(a, b)| a.0 == b.0).count();
        let dchance = ko.iter().zip(&kt).fold(0f64, |m, (a, b)| (0..4).fold(m, |m, q| m.max((a.1[q] - b.1[q]).abs())));
        let ort = church_looks.iter().zip(&ours_church).enumerate().fold(0f64, |m, (n, (_, o))| {
            (0..4).fold(m, |m, q| m.max((o[q] as f64 - want["looks"][n][3][q].as_f64().unwrap_or(f64::NAN)).abs()))
        });
        let names = ["quiet", "speech", "singing", "music"];
        let same_ort = ko.iter().enumerate().filter(|(n, k)| want["looks"][*n][1].as_str() == Some(names[k.0])).count();
        println!(
            "singing detector, {isa:?}, church_cut.wav: {} looks, largest difference of the 4 numbers from tract {worst:.2e} (onnxruntime {ort:.2e}); the same kind at {same} of {} looks (onnxruntime's: {same_ort}); smoothed chances (3 decimals) within {dchance:.3}",
            church_looks.len(),
            kt.len()
        );
        assert_eq!(church_looks.len(), want["looks"].as_array().map(|a| a.len()).unwrap_or(0));
        assert!(worst < 1e-4, "{isa:?}");
        assert!(ort < 1e-4, "{isa:?}: onnxruntime");
        assert_eq!(same, ko.len(), "{isa:?}: the kinds");
        assert!(dchance <= 0.0011, "{isa:?}: the chances");
        assert_eq!(same_ort, ko.len(), "{isa:?}: onnxruntime's kinds");
        for (name, sound) in made_up() {
            let mut worst = 0f32;
            let (mut lo, mut lt) = (vec![], vec![]);
            for (_, x) in looks(&sound) {
                let o = net.run(&[&x]).expect("ours: run").remove(0);
                let t = tract_logits(&plan, &x);
                worst = worst.max(diff(&o, &t));
                lo.push(o);
                lt.push(t);
            }
            let (ko, kt) = (kinds(&lo), kinds(&lt));
            println!("singing detector, {isa:?}, {name}: {} looks, largest difference {worst:.2e}, kinds {:?}", lo.len(), ko.iter().map(|k| names[k.0]).collect::<Vec<_>>());
            assert!(worst < 1e-4, "{isa:?} {name}");
            assert!(ko.iter().zip(&kt).all(|(a, b)| a.0 == b.0), "{isa:?} {name}: the kinds");
        }
    }
}

/// What the pipeline does with the two detectors on a test recording (pipeline.rs `push`, file input: no gain): the
/// chance the sentence cutter gets, frame by frame.
fn p_seg(vad: &[f32], audio: &[f32], kind_logits: &dyn Fn(&[f32]) -> Vec<f32>) -> Vec<f64> {
    let need = 400 + 160 * 199;
    let feats = Features::default();
    let (mut buf, mut since, mut hist) = (Vec::<f32>::new(), 0usize, vec![]);
    let (mut sing_p, mut sing_at, mut kind_now, mut t) = (0f64, -1e9f64, 0usize, 0f64);
    let mut out = vec![];
    for (i, fr) in Framer::default().push(audio).iter().enumerate() {
        t += fr.len() as f64 / 16000.0;
        buf.extend_from_slice(fr);
        if buf.len() > need {
            let k = buf.len() - need;
            buf.drain(..k);
        }
        since += fr.len();
        if since >= 8000 && buf.len() >= need {
            since = 0;
            let f = feats.compute(&buf);
            let x: Vec<f32> = f[f.len() - 200..].iter().flat_map(|r| r.iter().copied()).collect();
            hist.push(kind_logits(&x));
            let k = kinds(&hist);
            let (best, ps) = k[k.len() - 1];
            sing_p = ps[2];
            kind_now = best;
            if best == 2 {
                sing_at = t;
            }
        }
        let p = vad[i] as f64;
        out.push(if sing_p >= 0.5 {
            p.max(sing_p)
        } else if t - sing_at < 3.0 && (kind_now == 2 || kind_now == 3) {
            p.max(0.6)
        } else {
            p
        });
    }
    out
}

/// The sentence cutter (segmenter.rs) on those chances: the frames where speech starts and ends, and each piece cut
/// (kind, number, samples, frame, start).
fn cuts(frames: &[Vec<f32>], probs: &[f64], s: &mut Segmenter) -> (Vec<(usize, bool)>, Vec<(bool, u64, usize, usize, f64)>) {
    let (mut edges, mut pieces) = (vec![], vec![]);
    let (mut was, mut t) = (false, 0.0);
    for (i, fr) in frames.iter().enumerate() {
        t += 512.0 / 16000.0;
        for e in s.feed(fr, probs[i], t) {
            pieces.push((e.kind == Kind::Final, e.id, e.audio.len(), i, e.started));
        }
        if s.in_speech() != was {
            was = s.in_speech();
            edges.push((i, was));
        }
    }
    for e in s.flush() {
        pieces.push((e.kind == Kind::Final, e.id, e.audio.len(), frames.len(), e.started));
    }
    (edges, pieces)
}

#[test]
fn the_same_decisions_on_church_cut() {
    let frames = church();
    let audio: Vec<f32> = frames.concat();
    let (vplan, kplan) = (tract_vad(), tract_kind());
    let (vnet, knet) = (ours_vad(Isa::best()), ours_kind(Isa::best()));
    let (pa, pb, ..) = both_vad(&vnet, &vplan, &frames);
    let seg_ours = p_seg(&pa, &audio, &|x| knet.run(&[x]).expect("ours").remove(0));
    let seg_tract = p_seg(&pb, &audio, &|x| tract_logits(&kplan, x));
    let want: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root().join("crates/speech/tests/data/detectors_expected.json")).expect("expected")).expect("json");
    let worst_ort = seg_ours.iter().enumerate().fold(0f64, |m, (i, p)| m.max((p - want["pseg"][i].as_f64().unwrap_or(f64::NAN)).abs()));
    for (name, mk) in [("default", (0.5, 15.0, 0.5, 1.0)), ("other", (0.3, 8.0, 0.7, 0.7))] {
        let (eo, po) = cuts(&frames, &seg_ours, &mut Segmenter::new(mk.0, mk.1, mk.2, mk.3));
        let (et, pt) = cuts(&frames, &seg_tract, &mut Segmenter::new(mk.0, mk.1, mk.2, mk.3));
        println!(
            "decisions ({name} cutter): speech starts/ends at {} frames, {} pieces cut; the same as tract's: {}",
            eo.len(),
            po.len(),
            eo == et && po == pt
        );
        assert_eq!(eo, et, "{name}: where speech starts and ends");
        assert_eq!(po, pt, "{name}: the pieces");
    }
    println!("the cutter's chances: largest difference from onnxruntime's {worst_ort:.2e}");
    assert!(worst_ort < 1e-4);
}

//! The mixer into a buffer instead of speakers: when a sound begins, its fades, its part, over and over, several at once.
mod common;
use aca_sounds::play::{Cmd, Frame, Mixer, Plan, Told, Voice, frames, head, voice};
use aca_sounds::read::RATE;
use common::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Desk {
    m: Mixer,
    tx: Sender<Cmd>,
    over: Receiver<u64>,
}
fn desk() -> Desk {
    let ((tx, rx), (o, over)) = (channel(), channel());
    Desk { m: Mixer::new(rx, o, 1.0), tx, over }
}
impl Desk {
    /// so many frames, as speakers would take them (each piece waited for: a test runs faster than a sound)
    fn hear(&mut self, n: usize) -> Vec<Frame> {
        let mut out = Vec::with_capacity(n);
        while out.len() < n {
            let mut b = vec![[0.0; 2]; 480.min(n - out.len())];
            self.m.render(&mut b);
            out.extend(b);
            std::thread::sleep(Duration::from_micros(300));
        }
        out
    }
    fn say(&self, c: Cmd) {
        self.tx.send(c).expect("the mixer");
    }
}
fn plan(path: &Path, from: f64, to: f64, repeat: bool) -> Plan {
    let whole = from == 0.0 && to == LENGTH;
    Plan { path: path.into(), from: frames(from), to: frames(to), whole, repeat: Arc::new(AtomicBool::new(repeat)), at: frames(from) }
}
/// a sound as the program starts it: its beginning at hand
fn start(n: u64, p: Plan, volume: f32, fade: (f64, f64)) -> (Voice, Arc<Told>) {
    let told = Arc::new(Told::default());
    let h = head(&p.path, p.from, p.to).expect("its beginning");
    (voice(n, p, Some(Arc::new(h)), volume, (frames(fade.0), frames(fade.1)), told.clone(), |e| panic!("{e}")), told)
}
fn tone_wav(name: &str) -> PathBuf {
    let p = folder(name).join("tone.wav");
    wav(&p, RATE, &whole(RATE));
    p
}
/// the furthest `got` is from `want`
fn worst(got: &[Frame], want: impl Fn(usize) -> Frame) -> f32 {
    got.iter().enumerate().map(|(i, g)| (g[0] - want(i)[0]).abs().max((g[1] - want(i)[1]).abs())).fold(0.0, f32::max)
}
fn at(s: f64, i: usize) -> Frame {
    tone(s + i as f64 / RATE as f64)
}

#[test]
fn a_press_is_heard_from_its_first_frame() {
    let p = tone_wav("first");
    let mut d = desk();
    let (v, told) = start(1, plan(&p, 0.0, LENGTH, false), 1.0, (0.0, 0.0));
    assert!(told.heard.get().is_none());
    d.say(Cmd::Start(v));
    // the very first frames the speakers ask for are the sound's own; and all the rest of it follows without a hole
    let x = d.hear(frames(LENGTH) as usize + 4800);
    assert!(told.heard.get().is_some());
    assert_eq!(told.missed.load(Relaxed), 0, "nothing came late");
    let w = worst(&x[..frames(LENGTH) as usize], |i| at(0.0, i));
    assert!(w < 0.0002, "{w}");
    assert!(x[frames(LENGTH) as usize..].iter().all(|f| *f == [0.0; 2]), "quiet after its end");
    assert_eq!(d.over.try_recv(), Ok(1));
}

#[test]
fn a_part_is_cut_to_the_frame() {
    let p = tone_wav("part");
    for (from, to) in [(1.5, 1.9), (0.2001, 3.0), (2.0, LENGTH)] {
        let mut d = desk();
        d.say(Cmd::Start(start(1, plan(&p, from, to, false), 1.0, (0.0, 0.0)).0));
        let n = (frames(to) - frames(from)) as usize;
        let x = d.hear(n + 960);
        let f = frames(from) as f64 / RATE as f64;
        // (but for the 3 ms at each cut, which only keep it from clicking)
        assert!(worst(&x[144..n - 144], |i| at(f, i + 144)) < 0.0002, "{from} to {to}");
        assert!(x[n..].iter().all(|f| *f == [0.0; 2]) && x[n - 400..n - 144].iter().any(|f| f[0].abs() > 0.05), "it ends where it should");
        assert!(x[0][0].abs() < 0.001 && x[n - 1][0].abs() < 0.001, "no click at the cuts");
    }
}

#[test]
fn fades_have_no_steps() {
    // (a steady level, so that what is heard is the fade itself)
    let p = folder("fades").join("level.wav");
    wav(&p, RATE, &vec![[0.5, 0.5]; RATE as usize * 6]);
    let step = |x: &[Frame]| x.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
    let mut d = desk();
    d.say(Cmd::Start(start(1, plan(&p, 0.0, LENGTH, false), 1.0, (0.5, 1.0)).0));
    let x = d.hear(frames(LENGTH) as usize);
    // in: up for half a second, half way at its middle; out: the last second
    assert!(x[0][0] == 0.0 && (x[12000][0] - 0.25).abs() < 0.002 && (x[24000][0] - 0.5).abs() < 0.0001);
    let end = x.len();
    assert!((x[end - 48000][0] - 0.5).abs() < 0.0001 && (x[end - 24000][0] - 0.25).abs() < 0.002 && x[end - 1][0] < 0.0001);
    assert!(x.windows(2).take(24000).all(|w| w[1][0] >= w[0][0] - 1e-6) && step(&x) < 0.00006, "{}", step(&x));
    // stopped in the middle of its fade in, then at once in the middle of that: never a step
    let mut d = desk();
    d.say(Cmd::Start(start(2, plan(&p, 0.0, LENGTH, false), 1.0, (1.0, 0.0)).0));
    let mut x = d.hear(20000);
    d.say(Cmd::Stop(Some(2), frames(0.5)));
    x.extend(d.hear(9600));
    d.say(Cmd::Stop(None, 0));
    let from = x.len();
    x.extend(d.hear(9600));
    assert!(step(&x) < 0.006, "{}", step(&x));
    assert!(x[from + 480..].iter().all(|f| *f == [0.0; 2]), "at once is within 3 ms");
    assert_eq!(d.over.try_recv(), Ok(2));
    // the volumes: of one, of all
    let mut d = desk();
    d.say(Cmd::Start(start(3, plan(&p, 0.0, LENGTH, false), 1.0, (0.0, 0.0)).0));
    let mut x = d.hear(4800);
    d.say(Cmd::Volume(3, 0.5));
    x.extend(d.hear(4800));
    assert!((x[9599][0] - 0.25).abs() < 0.0001);
    d.say(Cmd::Master(0.2));
    x.extend(d.hear(4800));
    assert!((x[14399][0] - 0.05).abs() < 0.0001 && step(&x[1..]) < 0.0004, "{}", step(&x[1..]));
}

#[test]
fn over_and_over_without_a_gap() {
    let p = tone_wav("repeat");
    // the whole file: its last frame, then its first
    let short = folder("repeat-whole").join("loop.wav");
    let one: Vec<Frame> = (0..9600).map(|i| at(1.0, i)).collect();
    wav(&short, RATE, &one);
    let mut d = desk();
    let mut pl = plan(&short, 0.0, 0.2, true);
    pl.whole = true;
    let again = pl.repeat.clone();
    let (v, told) = start(1, pl, 1.0, (0.0, 0.0));
    d.say(Cmd::Start(v));
    let x = d.hear(96000);
    assert!(worst(&x, |i| one[i % 9600]) < 0.0002, "each time the same, one right after another");
    assert_eq!(told.missed.load(Relaxed), 0);
    // no longer over and over: to the end of this time (or the next, already on its way), then over
    again.store(false, Relaxed);
    d.hear(96000);
    assert_eq!(d.over.try_recv(), Ok(1));
    // a part of a longer one: as long each time, its end going into its beginning
    let (from, to) = (1.0, 2.5);
    let mut d = desk();
    d.say(Cmd::Start(start(2, plan(&p, from, to, true), 1.0, (0.0, 0.0)).0));
    let n = frames(to - from) as usize;
    let x = d.hear(n * 3 + 4800);
    for k in 0..3 {
        let w = worst(&x[k * n + 144..(k + 1) * n - 384], |i| at(from, i + 144));
        assert!(w < 0.0002, "time {k}: {w}");
    }
    // (over the 8 ms where one goes into the other no frame is further from the next than the tones themselves go)
    let most = |x: &[Frame]| x.windows(2).map(|w| (w[1][0] - w[0][0]).abs().max((w[1][1] - w[0][1]).abs())).fold(0.0, f32::max);
    let (seam, else_) = (most(&x[n - 400..n + 16]), most(&x[2000..n - 2000]));
    assert!(seam < else_ * 1.3, "{seam} at the seam, {else_} elsewhere");
}

#[test]
fn two_at_once_and_never_too_loud() {
    let p = tone_wav("two");
    let mut d = desk();
    d.say(Cmd::Start(start(1, plan(&p, 0.0, LENGTH, false), 0.6, (0.0, 0.0)).0));
    let a = d.hear(4800);
    d.say(Cmd::Start(start(2, plan(&p, 3.0, LENGTH, false), 0.6, (0.0, 0.0)).0));
    let b = d.hear(9600);
    assert!(worst(&a, |i| at(0.0, i).map(|v| v * 0.6)) < 0.0002);
    let w = worst(&b[144..], |i| {
        let (x, y) = (at(0.1, i + 144), at(3.0, i + 144));
        [(x[0] + y[0]) * 0.6, (x[1] + y[1]) * 0.6]
    });
    assert!(w < 0.0002, "{w}");
    // five at full level: held down as a whole, nothing cut off flat at the top
    for n in 3..8 {
        d.say(Cmd::Start(start(n, plan(&p, 0.0, LENGTH, false), 2.0, (0.0, 0.0)).0));
    }
    let x = d.hear(48000);
    let top = x.iter().flatten().map(|v| v.abs()).fold(0.0, f32::max);
    assert!((0.9..=1.0).contains(&top), "{top}");
    let flat = x.windows(4).filter(|w| w.iter().all(|f| f[0].abs() > 0.9999)).count();
    assert!(flat < 240, "{flat} of 48000 flat at the top");
}

#[test]
fn a_file_not_at_hand_begins_soon_too() {
    // (Play from here, or a press before the beginnings were read)
    for f in ["tone.mp3", "tone.m4a", "tone.ogg", "tone.opus"] {
        let mut d = desk();
        let t = Instant::now();
        let mut pl = plan(&data(f), 0.0, LENGTH, false);
        pl.at = frames(3.0);
        let told = Arc::new(Told::default());
        d.say(Cmd::Start(voice(1, pl, None, 1.0, (0, 0), told.clone(), |e| panic!("{e}"))));
        while told.heard.get().is_none() {
            assert!(t.elapsed().as_secs() < 3, "{f}");
            d.hear(48);
        }
        println!("{f}: from the middle after {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
        let x = d.hear(12000);
        let (off, like) = off_by(&x[480..], RATE as f64, told.at.load(Relaxed) as f64 / RATE as f64 - (x.len() - 480) as f64 / RATE as f64);
        assert!(off.abs() <= 12 && like > 0.98, "{f}: {off}, {like}");
    }
}

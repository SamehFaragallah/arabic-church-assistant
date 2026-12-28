//! The mixer: what is heard while sounds play. Each playing sound is a `Voice` with its frames coming from a thread of
//! its own (`feed`), so that no file is read where the speakers wait. Gains only ever move smoothly: fades follow a
//! raised cosine, a volume takes 20 ms, a cut at least 3 ms, so nothing clicks. `render` gives the next frames; the
//! speakers' callback (`out`) and the tests call the same.
use crate::read::{RATE, Stream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, sync_channel};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

pub type Frame = [f32; 2];

/// frames in `s` seconds
pub fn frames(s: f64) -> u64 {
    (s.max(0.0) * RATE as f64).round() as u64
}
/// the shortest fade there is, where a sound is cut (3 ms)
const EDGE: u64 = 144;
/// how long a volume takes to change (20 ms)
const RAMP: f32 = 960.0;
/// over which a repeated part's end goes into its beginning (8 ms)
const SEAM: u64 = 384;
/// over which a jump goes from the old place into the new one (10 ms)
const TURN: u64 = 480;

/// 0 to 1 with no corner at either end
fn shape(x: f32) -> f32 {
    0.5 - 0.5 * (x.clamp(0.0, 1.0) * std::f32::consts::PI).cos()
}

struct Ramp {
    now: f32,
    to: f32,
    step: f32,
}
impl Ramp {
    fn at(v: f32) -> Ramp {
        Ramp { now: v, to: v, step: 0.0 }
    }
    fn set(&mut self, v: f32) {
        (self.to, self.step) = (v, (v - self.now) / RAMP);
    }
    fn next(&mut self) -> f32 {
        if self.now != self.to {
            let n = self.now + self.step;
            self.now = if (self.to - n) * self.step <= 0.0 { self.to } else { n };
        }
        self.now
    }
}

/// Frames of a sound, in its order.
#[derive(Default)]
pub struct Block {
    pub f: Vec<Frame>,
    /// where in the sound the first one is
    pub at: u64,
    /// how many there are from the first one to the sound's end (None: it begins again)
    pub left: Option<u64>,
}

/// What the rest of the program reads of a playing sound.
#[derive(Default)]
pub struct Told {
    /// where in the sound it is (frames)
    pub at: AtomicU64,
    /// it is on its way out
    pub going: AtomicBool,
    /// when its first frame was given to the speakers
    pub heard: OnceLock<Instant>,
    /// frames the speakers waited for in vain (a slow disk)
    pub missed: AtomicU64,
}

pub struct Voice {
    pub n: u64,
    /// the sound's first voice since it began: a jump to another place in it is a new voice of the same line
    line: u64,
    /// it takes the place of the others of its line as soon as its first frames are there
    waits: bool,
    cur: Block,
    i: usize,
    rx: Receiver<Block>,
    volume: Ramp,
    played: u64,
    fade: (u64, u64),
    /// what its place in the sound makes of its level now (a jump there still takes a millisecond and a half)
    level: f32,
    /// stopping: from this level, over so many frames, so many done
    stop: Option<(f32, u64, u64)>,
    told: Arc<Told>,
}
impl Voice {
    /// The same sound from another place on: what plays of this line goes on until it is there (a disk takes a moment).
    pub fn in_place_of(mut self, line: u64) -> Voice {
        (self.line, self.waits, self.fade.0) = (line, true, self.fade.0.max(TURN));
        self
    }
    /// The level a stop has come to.
    fn stopped_to(&self) -> f32 {
        self.stop.map_or(1.0, |(from, all, done)| from * (1.0 - shape(done as f32 / all as f32)))
    }
    fn leave(&mut self, over: u64) {
        self.stop = Some((self.stopped_to(), over.max(EDGE), 0));
    }
    /// Its first frames are there, or it is known that there are none.
    fn here(&mut self) -> bool {
        if self.cur.f.is_empty() {
            match self.rx.try_recv() {
                Ok(b) => self.cur = b,
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => {}
            }
        }
        true
    }
    /// Its next frames added to `out`; false: it is over.
    fn add(&mut self, out: &mut [Frame]) -> bool {
        if self.waits {
            return true;
        }
        // (stopped before anything of it came)
        if self.stop.is_some() && self.played == 0 {
            return false;
        }
        let mut k = 0;
        while k < out.len() {
            if self.i >= self.cur.f.len() {
                match self.rx.try_recv() {
                    Ok(b) => (self.cur, self.i) = (b, 0),
                    Err(TryRecvError::Disconnected) => return false,
                    Err(TryRecvError::Empty) => {
                        if self.played > 0 {
                            self.told.missed.fetch_add((out.len() - k) as u64, Relaxed);
                        }
                        break;
                    }
                }
                continue;
            }
            let mut level = 1.0;
            if self.played < self.fade.0 {
                level = shape(self.played as f32 / self.fade.0 as f32);
            }
            if let Some(left) = self.cur.left.map(|l| l.saturating_sub(self.i as u64)).filter(|l| *l < self.fade.1) {
                level *= shape(left as f32 / self.fade.1 as f32);
            }
            if self.played == 0 {
                self.told.heard.get_or_init(Instant::now);
                self.level = level;
            }
            const MOST: f32 = 2.0 / EDGE as f32;
            self.level += (level - self.level).clamp(-MOST, MOST);
            let mut g = self.volume.next() * self.level;
            if self.stop.is_some() {
                g *= self.stopped_to();
                if let Some((_, all, done)) = &mut self.stop {
                    *done += 1;
                    if done >= all {
                        return false;
                    }
                }
            }
            let f = self.cur.f[self.i];
            out[k][0] += f[0] * g;
            out[k][1] += f[1] * g;
            (self.i, self.played, k) = (self.i + 1, self.played + 1, k + 1);
        }
        self.told.at.store(self.cur.at + self.i as u64, Relaxed);
        true
    }
}

/// What the mixer is told, between two of its turns.
pub enum Cmd {
    Start(Voice),
    /// one line (None: all) goes, over so many frames
    Stop(Option<u64>, u64),
    /// of one line
    Volume(u64, f32),
    /// how many frames before its end one line begins to fade
    FadeOut(u64, u64),
    Master(f32),
}

pub struct Mixer {
    rx: Receiver<Cmd>,
    /// the voices that are over
    over: Sender<u64>,
    voices: Vec<Voice>,
    master: Ramp,
    /// what several loud sounds together are held down to, so that nothing is cut off at full scale; for how many frames
    /// yet at least
    held: f32,
    hold: u32,
}
impl Mixer {
    pub fn new(rx: Receiver<Cmd>, over: Sender<u64>, master: f32) -> Mixer {
        Mixer { rx, over, voices: vec![], master: Ramp::at(master), held: 1.0, hold: 0 }
    }
    /// Nothing is played, nor what was asked for and has not begun.
    pub fn drop_all(&mut self) {
        while self.rx.try_recv().is_ok() {}
        self.voices.clear();
    }
    /// The next frames.
    pub fn render(&mut self, out: &mut [Frame]) {
        while let Ok(c) = self.rx.try_recv() {
            match c {
                Cmd::Start(v) => self.voices.push(v),
                Cmd::Stop(n, over) => self.voices.iter_mut().filter(|v| n.is_none_or(|n| n == v.line)).for_each(|v| v.leave(over)),
                Cmd::Volume(n, x) => self.voices.iter_mut().filter(|v| v.line == n).for_each(|v| v.volume.set(x)),
                Cmd::FadeOut(n, x) => self.voices.iter_mut().filter(|v| v.line == n).for_each(|v| v.fade.1 = x.max(EDGE)),
                Cmd::Master(x) if self.voices.is_empty() => self.master = Ramp::at(x),
                Cmd::Master(x) => self.master.set(x),
            }
        }
        // (a jump: the new place is there, and the old one goes into it)
        for i in 0..self.voices.len() {
            let v = &mut self.voices[i];
            if v.waits && v.stop.is_none() && v.here() {
                v.waits = false;
                let (n, line) = (v.n, v.line);
                self.voices.iter_mut().filter(|v| v.line == line && v.n < n).for_each(|v| v.leave(TURN));
            }
        }
        out.fill([0.0; 2]);
        let over = &self.over;
        self.voices.retain_mut(|v| {
            let on = v.add(out);
            if !on {
                let _ = over.send(v.n);
            }
            on
        });
        // (a place that was still awaited when its line was stopped goes with what played meanwhile, not before it: until
        // then the line is not over)
        let mut i = 0;
        while let Some(v) = self.voices.get(i) {
            if v.waits && v.stop.is_some() && !self.voices.iter().any(|o| o.line == v.line && o.n < v.n && !o.waits) {
                let _ = self.over.send(self.voices.remove(i).n);
            } else {
                i += 1;
            }
        }
        for f in out {
            let g = self.master.next();
            let x = [f[0] * g, f[1] * g];
            let top = x[0].abs().max(x[1].abs());
            // (at once down, up again slowly after a tenth of a second; one sound at its own level never comes to it)
            if top * self.held > 1.0 {
                (self.held, self.hold) = (1.0 / top, RATE / 10);
            } else if self.hold > 0 {
                self.hold -= 1;
            } else if self.held < 1.0 {
                self.held = (self.held + 0.00005).min(1.0 / top.max(1.0));
            }
            *f = [x[0] * self.held, x[1] * self.held];
        }
    }
}

// ------------------------------------------------------------------ where a voice's frames come from
/// The first second of a sound, kept so that a press is heard at once (16-bit: a second is 192 KB).
pub struct Head {
    /// the part it is of (frames)
    pub from: u64,
    pub to: u64,
    pub f: Vec<[i16; 2]>,
}
/// how much of each sound is kept ready
pub const READY: u64 = RATE as u64;

/// What is played: which part of which file, once or over and over.
#[derive(Clone)]
pub struct Plan {
    pub path: PathBuf,
    pub from: u64,
    pub to: u64,
    /// the whole file is the part: its end goes into its beginning as whoever made it meant it
    pub whole: bool,
    pub repeat: Arc<AtomicBool>,
    /// where it begins (in the part or before it)
    pub at: u64,
}

pub fn head(path: &std::path::Path, from: u64, to: u64) -> Result<Head, String> {
    let want = (to.saturating_sub(from)).min(READY) as usize;
    let mut s = Stream::open(path, from)?;
    let mut f = Vec::with_capacity(want);
    while f.len() < want {
        let Some(x) = s.next()? else { break };
        f.extend(x.iter().take(want - f.len()).map(|v| v.map(|v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16)));
    }
    Ok(Head { from, to, f })
}

/// A voice ready to be given to the mixer. `fail`: told when the file cannot be read after all.
pub fn voice(n: u64, plan: Plan, head: Option<Arc<Head>>, volume: f32, fade: (u64, u64), told: Arc<Told>, fail: impl FnOnce(String) + Send + 'static) -> Voice {
    // (two thirds of a second wait here; with the head it is a second and a half)
    let (tx, rx) = sync_channel(16);
    let edge = |cut: bool, f: u64| if cut { f.max(EDGE) } else { f };
    let fade = (edge(plan.at > 0, fade.0), edge(!plan.whole, fade.1));
    let mut cur = Block::default();
    let mut from = plan.at;
    let head = head.filter(|h| h.from == plan.at && h.to == plan.to && !h.f.is_empty());
    if let Some(h) = &head {
        from += h.f.len() as u64;
        cur = Block { f: h.f.iter().map(|x| x.map(|v| v as f32 / 32767.0)).collect(), at: plan.at, left: left(&plan, plan.at) };
    }
    let _ = std::thread::Builder::new().name("aca-sound".into()).spawn(move || {
        if let Err(e) = feed(&plan, from, head.as_deref(), &tx) {
            fail(e);
        }
    });
    Voice { n, line: n, waits: false, cur, i: 0, rx, volume: Ramp::at(volume), played: 0, fade, level: 1.0, stop: None, told }
}
fn left(p: &Plan, at: u64) -> Option<u64> {
    (!p.repeat.load(Relaxed)).then(|| p.to.saturating_sub(at))
}

/// The part's frames from `from` on, and over again while it repeats; ends when nobody listens any more.
fn feed(p: &Plan, mut from: u64, head: Option<&Head>, tx: &SyncSender<Block>) -> Result<(), String> {
    const ONE: usize = 2048;
    let send = |f: Vec<Frame>, at: u64| tx.send(Block { left: left(p, at), f, at }).is_ok();
    // (a short one wholly at hand: no file is opened for it again)
    let all: Option<Vec<Frame>> = head.filter(|h| h.f.len() as u64 >= p.to - p.from && p.at == p.from).map(|h| h.f.iter().map(|x| x.map(|v| v as f32 / 32767.0)).collect());
    let seam = if p.whole || (p.to - p.from) < 4 * SEAM { 0 } else { SEAM };
    // what comes before the part: its end goes into that, which goes on into its beginning
    let mut before: Option<Vec<Frame>> = None;
    loop {
        let (mut at, first) = (from, from);
        let mut s = None;
        let mut wait: Vec<Frame> = Vec::new();
        while at < p.to {
            if wait.is_empty() {
                wait = match &all {
                    Some(a) => a[(at - p.from) as usize..].to_vec(),
                    None => {
                        if s.is_none() {
                            s = Some(Stream::open(&p.path, at)?);
                        }
                        match s.as_mut().map(Stream::next).transpose()?.flatten() {
                            Some(x) => x,
                            // (the file is a little shorter than it says)
                            None => break,
                        }
                    }
                };
                wait.truncate((p.to - at) as usize);
            }
            // in even pieces, one of which begins where the seam does
            let mut n = wait.len().min(ONE);
            if seam > 0 && at < p.to - seam {
                n = n.min((p.to - seam - at) as usize);
            }
            let mut x: Vec<Frame> = if n == wait.len() { std::mem::take(&mut wait) } else { wait.drain(..n).collect() };
            if seam > 0 && at >= p.to - seam && p.repeat.load(Relaxed) {
                if before.is_none() {
                    before = Some(lead_in(p, seam)?);
                }
                let b = before.as_deref().unwrap_or(&[]);
                for (i, f) in x.iter_mut().enumerate() {
                    let k = (at - (p.to - seam)) as usize + i;
                    let g = shape(k as f32 / seam as f32);
                    let b = b.get(k).copied().unwrap_or_default();
                    *f = [f[0] * (1.0 - g) + b[0] * g, f[1] * (1.0 - g) + b[1] * g];
                }
            }
            if !send(x, at) {
                return Ok(());
            }
            at += n as u64;
        }
        // (over, or nothing came of it)
        if !p.repeat.load(Relaxed) || p.to <= p.from || (at == first && first == p.from) {
            return Ok(());
        }
        from = p.from;
    }
}
/// The `seam` frames before the part (nothing where the sound has not begun).
fn lead_in(p: &Plan, seam: u64) -> Result<Vec<Frame>, String> {
    let have = p.from.min(seam);
    let mut out = vec![[0.0; 2]; (seam - have) as usize];
    if have > 0 {
        let mut s = Stream::open(&p.path, p.from - have)?;
        while (out.len() as u64) < seam {
            let Some(x) = s.next()? else { break };
            out.extend(x);
        }
        out.truncate(seam as usize);
    }
    Ok(out)
}

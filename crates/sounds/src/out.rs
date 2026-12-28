//! The speakers: opened for the first sound that plays and closed a moment after the last one. While the tab is in view
//! they are kept open but stopped (`arm`): opening them takes Windows 5 to 200 ms (a USB one), starting them 1 ms, and a
//! press must be heard at once. Nothing runs then: no sound is asked for, and the thread sleeps until a press.
//!
//! They are the computer's default ones, looked up again every second while they play and at a press after a rest: plugged
//! in, taken out or chosen anew in Windows, the sounds go on there.
//!
//! `ACA_SOUNDS_OUT` (tests): `none`: no device is ever opened, the mixer runs as if there were one; `silent`: the real
//! device is opened and given silence (its time to open can then be measured with nothing heard); `missing`: as on a
//! computer with no speakers.
use crate::play::{Cmd, Frame, Mixer, Voice};
use crate::read::RATE;
use aca_speech::resample::Resampler;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub(crate) fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Speakers,
    Silent,
    Nowhere,
    Missing,
    /// a test takes the frames from the mixer itself
    #[cfg(test)]
    ByHand,
}
impl Where {
    /// `devices`: the program uses this computer's sound devices at all (not with `--speech off` or `silent`).
    pub fn of(devices: bool) -> Where {
        match std::env::var("ACA_SOUNDS_OUT").as_deref() {
            Ok("none") => Where::Nowhere,
            Ok("silent") => Where::Silent,
            Ok("missing") => Where::Missing,
            _ if devices => Where::Speakers,
            _ => Where::Nowhere,
        }
    }
}

/// What the player tells: a voice is over, or nothing can be heard at all.
pub enum Tell {
    Over(u64),
    Failed(String),
}

/// How long the speakers go on after the last sound.
const LINGER: Duration = Duration::from_millis(1500);
/// How much sound waits in them: enough for a computer busy with other things, little enough for a press.
const KEPT_MS: u32 = 40;

pub struct Player {
    inner: Arc<Inner>,
    cmd: Mutex<Sender<Cmd>>,
    /// wakes the speakers' thread (a voice's own end comes the same way: its number; 0 is nobody's)
    wake: Mutex<Sender<u64>>,
}
#[derive(Default)]
struct Run {
    /// the speakers' thread is there
    on: bool,
    /// the voices given to it that are not over
    voices: usize,
    /// kept open, though nothing plays
    armed: bool,
}
struct Inner {
    mixer: Arc<Mutex<Mixer>>,
    over: Mutex<Receiver<u64>>,
    run: Mutex<Run>,
    to: Where,
    tell: Box<dyn Fn(Tell) + Send + Sync>,
    log: Box<dyn Fn(&str) + Send + Sync>,
    /// the speakers the log last spoke of
    named: Mutex<String>,
    quit: AtomicBool,
    #[cfg(test)]
    stand_in: tests::StandIn,
}

impl Player {
    pub fn new(to: Where, master: f32, tell: impl Fn(Tell) + Send + Sync + 'static, log: impl Fn(&str) + Send + Sync + 'static) -> Player {
        let ((cmd, rx), (over, said)) = (channel(), channel());
        let mixer = Arc::new(Mutex::new(Mixer::new(rx, over.clone(), master)));
        let inner = Inner {
            mixer,
            over: Mutex::new(said),
            run: Mutex::default(),
            to,
            tell: Box::new(tell),
            log: Box::new(log),
            named: Mutex::default(),
            quit: AtomicBool::new(false),
            #[cfg(test)]
            stand_in: None,
        };
        Player { inner: Arc::new(inner), cmd: Mutex::new(cmd), wake: Mutex::new(over) }
    }
    pub fn start(&self, v: Voice) {
        self.tell(Cmd::Start(v));
        self.with(|r| r.voices += 1);
    }
    /// Kept open from now on, or only while something plays.
    pub fn arm(&self, on: bool) {
        self.with(|r| r.armed = on);
    }
    fn with(&self, f: impl FnOnce(&mut Run)) {
        let mut run = lk(&self.inner.run);
        f(&mut run);
        if run.on {
            let _ = lk(&self.wake).send(0);
        } else if run.armed || run.voices > 0 {
            let me = self.inner.clone();
            run.on = std::thread::Builder::new().name("aca-sounds-out".into()).spawn(move || me.work()).is_ok();
        }
    }
    pub fn tell(&self, c: Cmd) {
        let _ = lk(&self.cmd).send(c);
    }
    #[cfg(test)]
    pub fn mixer(&self) -> &Mutex<Mixer> {
        &self.inner.mixer
    }
    /// The program closes: everything out within a moment.
    pub fn quit(&self) {
        self.tell(Cmd::Stop(None, 480));
        std::thread::sleep(Duration::from_millis(if lk(&self.inner.run).voices > 0 { 60 } else { 0 }));
        self.inner.quit.store(true, Relaxed);
        self.arm(false);
        let t = Instant::now();
        while lk(&self.inner.run).on && t.elapsed() < Duration::from_millis(400) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// An output, stopped until it is started.
enum Open {
    Real { stream: cpal::Stream, device: cpal::Device },
    Not,
}
impl Open {
    fn go(&self, on: bool) -> bool {
        match self {
            Open::Real { stream, .. } => if on { stream.play().is_ok() } else { stream.pause().is_ok() },
            Open::Not => true,
        }
    }
    /// The computer's default speakers are others by now.
    fn changed(&self) -> bool {
        match (self, cpal::default_host().default_output_device()) {
            (Open::Real { device, .. }, Some(now)) => !same(device, &now),
            _ => false,
        }
    }
}

impl Inner {
    fn work(&self) {
        keep_com();
        let mut tries = 0;
        'open: loop {
            let lost = Arc::new(AtomicBool::new(false));
            let t = Instant::now();
            let open = match self.open(&lost) {
                Ok(o) => o,
                Err(e) if tries < 5 && !self.quit.load(Relaxed) => {
                    // (a device just taken out: the next default one is there in a moment)
                    tries += 1;
                    if tries == 1 {
                        (self.log)(&format!("The speakers could not be opened ({e}): tried again."));
                    }
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                }
                Err(e) => return self.give_up(&e),
            };
            if let Open::Real { device, .. } = &open {
                let name = device.name().unwrap_or_default();
                if *lk(&self.named) != name {
                    (self.log)(&format!("The speakers: {name}, open in {} ms.", t.elapsed().as_millis()));
                    *lk(&self.named) = name;
                }
            }
            tries = 0;
            // (runs: since when they play, and when they were last looked up)
            let (mut runs, mut looked, mut idle) = (false, Instant::now(), None::<Instant>);
            loop {
                {
                    let mut run = lk(&self.run);
                    let quit = self.quit.load(Relaxed);
                    if quit || (run.voices == 0 && !run.armed && !runs) {
                        run.on = false;
                        return;
                    }
                    match (run.voices > 0, runs) {
                        (true, false) => {
                            // (after a rest they may be others)
                            if lost.load(Relaxed) || (looked.elapsed() > Duration::from_secs(1) && open.changed()) || !open.go(true) {
                                continue 'open;
                            }
                            (runs, looked, idle) = (true, Instant::now(), None);
                        }
                        (true, true) => idle = None,
                        (false, true) if idle.get_or_insert_with(Instant::now).elapsed() > LINGER => {
                            open.go(false);
                            runs = false;
                            if !run.armed {
                                run.on = false;
                                return;
                            }
                        }
                        _ => {}
                    }
                }
                if runs {
                    if lost.load(Relaxed) {
                        (self.log)("The speakers went: the default ones are opened again.");
                        continue 'open;
                    } else if let Open::Not = open {
                        self.pretend(&mut looked);
                    } else if looked.elapsed() > Duration::from_secs(1) {
                        looked = Instant::now();
                        if open.changed() {
                            (self.log)("The computer's speakers changed: the sounds go on there.");
                            continue 'open;
                        }
                    }
                }
                // (stopped: until something is asked)
                let said = {
                    let over = lk(&self.over);
                    if runs { over.recv_timeout(Duration::from_millis(50)) } else { over.recv().map_err(|_| RecvTimeoutError::Disconnected) }
                };
                match said {
                    Ok(0) | Err(RecvTimeoutError::Timeout) => {}
                    Ok(n) => {
                        lk(&self.run).voices -= 1;
                        (self.tell)(Tell::Over(n));
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        lk(&self.run).on = false;
                        return;
                    }
                }
            }
        }
    }
    /// Nothing can be heard: every voice let go.
    fn give_up(&self, e: &str) {
        let wanted = {
            let mut run = lk(&self.run);
            lk(&self.mixer).drop_all();
            while lk(&self.over).try_recv().is_ok() {}
            std::mem::take(&mut *run).voices > 0
        };
        (self.log)(&format!("The speakers could not be opened: {e}."));
        if wanted {
            (self.tell)(Tell::Failed("The sound could not be played: this PC has no speakers now.".into()));
        }
    }
    /// (`none`) The mixer runs as fast as speakers would ask.
    fn pretend(&self, at: &mut Instant) {
        let n = (at.elapsed().as_secs_f64() * RATE as f64) as usize;
        *at += Duration::from_secs_f64(n as f64 / RATE as f64);
        let mut m = lk(&self.mixer);
        let mut buf = vec![[0.0; 2]; 480];
        for i in (0..n).step_by(480) {
            let k = 480.min(n - i);
            m.render(&mut buf[..k]);
        }
    }

    fn open(&self, lost: &Arc<AtomicBool>) -> Result<Open, String> {
        #[cfg(test)]
        if let Some(open) = &self.stand_in {
            return open(lost);
        }
        #[cfg(test)]
        while self.to == Where::ByHand {
            std::thread::park();
        }
        if self.to == Where::Nowhere {
            return Ok(Open::Not);
        }
        let device = cpal::default_host().default_output_device().filter(|_| self.to != Where::Missing).ok_or("there are none")?;
        let sc = device.default_output_config().map_err(|e| e.to_string())?;
        let (rate, ch) = (sc.sample_rate().0, sc.channels().max(1) as usize);
        if sc.sample_format() != cpal::SampleFormat::F32 {
            return Err(format!("they take {:?}", sc.sample_format()));
        }
        let mut c = sc.config();
        if cfg!(windows) {
            c.buffer_size = cpal::BufferSize::Fixed(rate * KEPT_MS / 1000);
        }
        let (mut given, lost, mut first) = (Given::new(self.mixer.clone(), rate, ch)?, lost.clone(), true);
        let silent = self.to == Where::Silent;
        let stream = device
            .build_output_stream(
                &c,
                move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    if std::mem::take(&mut first) {
                        urgent();
                    }
                    given.fill(out);
                    if silent {
                        out.fill(0.0);
                    }
                },
                move |_| lost.store(true, Relaxed),
                None,
            )
            .map_err(|e| e.to_string())?;
        Ok(Open::Real { stream, device })
    }
}

/// What the mixer makes as the speakers take it: at their rate, for as many channels as they have.
struct Given {
    mixer: Arc<Mutex<Mixer>>,
    ch: usize,
    /// (speakers at another rate than the mixer's, and what was made for them and not taken yet)
    to: Option<(Resampler, Vec<f32>)>,
    buf: Vec<Frame>,
}
impl Given {
    fn new(mixer: Arc<Mutex<Mixer>>, rate: u32, ch: usize) -> Result<Given, String> {
        let to = if rate == RATE { None } else { Some((Resampler::new(RATE, rate, 2)?, vec![])) };
        Ok(Given { mixer, ch, to, buf: vec![] })
    }
    fn fill(&mut self, out: &mut [f32]) {
        let n = out.len() / self.ch;
        let mut m = lk(&self.mixer);
        let frames: &[Frame] = match &mut self.to {
            None => {
                self.buf.resize(n, [0.0; 2]);
                m.render(&mut self.buf);
                &self.buf
            }
            Some((rs, made)) => {
                self.buf.resize(512, [0.0; 2]);
                while made.len() < n * 2 {
                    m.render(&mut self.buf);
                    rs.push(self.buf.as_flattened(), made);
                }
                made[..n * 2].as_chunks().0
            }
        };
        drop(m);
        for (o, f) in out.chunks_mut(self.ch).zip(frames) {
            // (the first two; what is behind or above stays quiet)
            o.fill(0.0);
            if self.ch == 1 {
                o[0] = (f[0] + f[1]) / 2.0;
            } else {
                o[..2].copy_from_slice(f);
            }
        }
        if let Some((_, made)) = &mut self.to {
            made.drain(..n * 2);
        }
    }
}

/// The same speakers (by what the system calls them, not by their name: two may have the same).
fn same(a: &cpal::Device, b: &cpal::Device) -> bool {
    use cpal::platform::DeviceInner as D;
    match (a.as_inner(), b.as_inner()) {
        #[cfg(windows)]
        (D::Wasapi(a), D::Wasapi(b)) => a == b,
        #[cfg(target_os = "macos")]
        (D::CoreAudio(a), D::CoreAudio(b)) => a == b,
        #[allow(unreachable_patterns)]
        _ => true,
    }
}

/// cpal finds the devices with one object of Windows', made on the first thread that asks and used by all after it. This
/// thread ends with the last sound, and where no other one holds COM (a run without a window) Windows took the object's
/// code out of memory with it: the next press crashed. So COM stays as long as the program.
pub(crate) fn keep_com() {
    #[cfg(windows)]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| unsafe {
            let mut kept = std::mem::zeroed();
            windows_sys::Win32::System::Com::CoIncrementMTAUsage(&mut kept);
        });
    }
}

/// The speakers' thread before the program's others: a busy computer must not make holes in the sound. (cpal asks for
/// this too, but gives the thread's number where Windows wants a handle.)
fn urgent() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common;
    use crate::play::{Plan, Told, voice};
    use std::sync::atomic::{AtomicU64, AtomicUsize};
    /// speakers made by a test: given the flag that says they went
    pub type StandIn = Option<Box<dyn Fn(&Arc<AtomicBool>) -> Result<Open, String> + Send + Sync>>;

    /// Speakers at another rate than ours, with one channel or six: the same sound, at its own pitch and in its own time.
    #[test]
    fn speakers_of_every_kind() {
        let p = common::folder("speakers-kinds").join("a.wav");
        common::wav(&p, 48000, &common::whole(48000));
        for (rate, ch) in [(48000, 2), (44100, 2), (96000, 2), (192000, 8), (48000, 6), (44100, 1), (16000, 1)] {
            let ((cmd, rx), (over, _said)) = (channel(), channel());
            let mixer = Arc::new(Mutex::new(Mixer::new(rx, over, 1.0)));
            let plan = Plan { path: p.clone(), from: 0, to: 6 * 48000, whole: true, repeat: Arc::new(AtomicBool::new(false)), at: 0 };
            cmd.send(Cmd::Start(voice(1, plan, None, 1.0, (0, 0), Arc::default(), |_| {}))).expect("sent");
            std::thread::sleep(Duration::from_millis(60));
            let mut g = Given::new(mixer, rate, ch).expect("made");
            // (asked for in pieces of 10 ms and of odd sizes, as speakers ask)
            let mut x: Vec<Frame> = vec![];
            for i in 0..220 {
                let mut out = vec![9.0f32; (rate as usize / 100 + i % 7) * ch];
                g.fill(&mut out);
                assert!(out.chunks(ch).all(|o| o.iter().skip(2).all(|v| *v == 0.0)), "only the first two");
                x.extend(out.chunks(ch).map(|o| [o[0], if ch > 1 { o[1] } else { o[0] }]));
                std::thread::sleep(Duration::from_micros(400));
            }
            // where in the sound a piece of it is: near its start, and later on (nothing drifts). One channel has both sides.
            let both = |t: f64| {
                let s = common::tone(t);
                [(s[0] + s[1]) / 2.0; 2]
            };
            for at in [0.2, 1.9] {
                let y = &x[(at * rate as f64) as usize..];
                let (off, like) = if ch == 1 { common::off_from(y, rate as f64, at, both) } else { common::off_by(y, rate as f64, at) };
                let ms = off as f64 / rate as f64 * 1000.0;
                assert!(ms.abs() < 6.0 && like > if rate < 20000 { 0.95 } else { 0.98 }, "{rate} Hz, {ch} channels, at {at}: {ms:.2} ms off, {like:.3} alike");
            }
        }
    }

    /// The speakers are pulled out while a sound plays and others are there only half a second later: it goes on there from
    /// where it was. None come: said once, the sound is let go, and the next one is tried anew.
    #[test]
    fn speakers_that_go() {
        let p = common::folder("speakers-go").join("a.wav");
        common::wav(&p, 48000, &common::whole(48000));
        let (told, said) = (Arc::new(Mutex::new(Vec::<String>::new())), Arc::new(Mutex::new(Vec::<String>::new())));
        let (t, l) = (told.clone(), said.clone());
        let tell = move |x| {
            lk(&t).push(match x {
                Tell::Over(n) => format!("over {n}"),
                Tell::Failed(m) => m,
            })
        };
        let mut player = Player::new(Where::Nowhere, 1.0, tell, move |s| lk(&l).push(s.into()));
        let (flags, none) = (Arc::new(Mutex::new(Vec::<Arc<AtomicBool>>::new())), Arc::new(AtomicUsize::new(0)));
        let (f, n) = (flags.clone(), none.clone());
        let open = move |lost: &Arc<AtomicBool>| {
            if n.try_update(Relaxed, Relaxed, |x| x.checked_sub(1)).is_ok() {
                return Err("there are none".into());
            }
            lk(&f).push(lost.clone());
            Ok(Open::Not)
        };
        Arc::get_mut(&mut player.inner).expect("no thread yet").stand_in = Some(Box::new(open));
        let play = |n: u64| -> Arc<Told> {
            let told = Arc::new(Told { at: AtomicU64::new(0), ..Told::default() });
            let plan = Plan { path: p.clone(), from: 0, to: 6 * 48000, whole: true, repeat: Arc::new(AtomicBool::new(false)), at: 0 };
            player.start(voice(n, plan, None, 1.0, (0, 0), told.clone(), |_| {}));
            told
        };
        let a = play(1);
        common::until("it plays", || a.at.load(Relaxed) > 9600);
        // out, and nothing there for two looks
        none.store(2, Relaxed);
        lk(&flags)[0].store(true, Relaxed);
        common::until("other speakers are taken", || lk(&flags).len() == 2);
        let at = a.at.load(Relaxed);
        assert!(at < 3 * 48000, "it did not run on meanwhile: {at}");
        common::until("it goes on there", || a.at.load(Relaxed) > at + 9600);
        assert!(lk(&told).is_empty() && lk(&said).iter().any(|s| s.starts_with("The speakers went")), "{:?} {:?}", lk(&told), lk(&said));
        // out for good
        none.store(usize::MAX, Relaxed);
        lk(&flags)[1].store(true, Relaxed);
        common::until("it is said", || lk(&told).len() == 1);
        assert_eq!(*lk(&told), ["The sound could not be played: this PC has no speakers now."]);
        common::until("nothing runs any more", || !lk(&player.inner.run).on);
        // speakers again: the next sound is heard to its end
        none.store(0, Relaxed);
        let b = play(2);
        common::until("it plays", || b.at.load(Relaxed) > 9600);
        assert_eq!(lk(&flags).len(), 3);
        player.quit();
    }
}

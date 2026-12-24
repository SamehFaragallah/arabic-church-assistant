//! Windows' microphones and speakers, listed and read by our own code (22 Dec 2026). cpal read them until then; it still
//! does on a Mac, and here when this could not open one.
//!
//! Two things were wrong on an old laptop (the user: «the laptop's mic is messed up and cuts off some voice»):
//! - Its microphone's driver takes noise out of the sound before any program gets it, and parts of words go with it: in
//!   its recordings the sound falls to -72 dB within 10-20 ms between words, with holes of 3 to 21 ms. A program may ask
//!   Windows for the sound as it is before that: a *raw* stream (AUDCLNT_STREAMOPTIONS_RAW), when the driver has one. No
//!   setting of the computer is changed, and other programs keep what they have.
//! - cpal has Windows keep the least sound it can for the program (22 ms), and its thread never gets the priority it
//!   asks for (it gives the thread's number where Windows wants a handle), so a busy computer can lose sound. Here
//!   200 ms are kept, the thread is one of Windows' own class for sound, and what is lost all the same is counted.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMOPTIONS_NONE, AUDCLNT_STREAMOPTIONS_RAW,
    AudioCategory_Other, AudioCategory_Speech, AudioClientProperties, DEVICE_STATE_ACTIVE, EDataFlow, IAudioCaptureClient, IAudioClient, IAudioClient2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX,
    WAVEFORMATEXTENSIBLE, eCapture, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, STGM_READ};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL, WaitForSingleObject,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::core::{GUID, Interface, PCWSTR, w};

use crate::gain::Framer;
use crate::input::InputCore;
use crate::resample::To16k;
use crate::{FRAME, RATE, lock, wall};

/// "This microphone gives raw sound", as its driver tells Windows (System.Devices.AudioDevice.RawProcessingSupported).
const RAW_SUPPORTED: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x8943b373_388c_4395_b557_bc6dbaffafdb), pid: 2 };
/// How much sound Windows keeps for us while we are late (in its 100 ns).
const KEPT: i64 = 2_000_000;

type Named = Vec<(String, bool)>;

/// COM for this thread while it works with the devices (a thread that has it another way already keeps that).
struct Com(bool);
impl Com {
    fn new() -> Com {
        Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// This thread in Windows' own class for sound: it gets the processor before the rest of the program and of the computer.
struct Urgent(Option<HANDLE>);
impl Urgent {
    fn new() -> Urgent {
        let mut n = 0u32;
        match unsafe { AvSetMmThreadCharacteristicsW(w!("Audio"), &mut n) } {
            Ok(h) => Urgent(Some(h)),
            Err(_) => {
                let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
                Urgent(None)
            }
        }
    }
}
impl Drop for Urgent {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            let _ = unsafe { AvRevertMmThreadCharacteristics(h) };
        }
    }
}

// ------------------------------------------------------------------------------------------------- the devices

fn devices() -> windows::core::Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}
fn id(d: &IMMDevice) -> Option<String> {
    unsafe {
        let p = d.GetId().ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}
fn name(d: &IMMDevice) -> Option<String> {
    unsafe {
        let v = d.OpenPropertyStore(STGM_READ).ok()?.GetValue(&DEVPKEY_Device_FriendlyName as *const _ as *const PROPERTYKEY).ok()?;
        Some(v.to_string()).filter(|s| !s.is_empty())
    }
}
/// What the driver says of its raw sound: "yes", "no", or "" (it says nothing).
fn says_raw(d: &IMMDevice) -> &'static str {
    let v = unsafe { d.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&RAW_SUPPORTED)) }.map(|v| v.to_string()).unwrap_or_default();
    match v.to_ascii_lowercase().as_str() {
        "true" | "-1" | "1" | "65535" => "yes",
        "false" | "0" => "no",
        _ => "",
    }
}
fn all(en: &IMMDeviceEnumerator, flow: EDataFlow) -> windows::core::Result<Vec<IMMDevice>> {
    unsafe {
        let c = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        Ok((0..c.GetCount()?).filter_map(|i| c.Item(i).ok()).collect())
    }
}
fn named(en: &IMMDeviceEnumerator, flow: EDataFlow) -> windows::core::Result<Named> {
    let default = unsafe { en.GetDefaultAudioEndpoint(flow, eConsole) }.ok().and_then(|d| id(&d));
    Ok(all(en, flow)?.iter().filter_map(|d| name(d).map(|n| (n, default.is_some() && id(d) == default))).collect())
}

/// Windows' own list of its microphones and speakers: their names and which are the default ones (nothing is opened).
/// (cpal's opens every device and asks it about every format: half a second on a fast PC, several on an old laptop.)
pub fn list() -> windows::core::Result<(Named, Named)> {
    let _com = Com::new();
    let en = devices()?;
    Ok((named(&en, eCapture)?, named(&en, eRender)?))
}

/// The microphones, and what each one's driver says of its raw sound (for the check in examples/mic_check.rs).
pub fn raw_list() -> Vec<(String, &'static str)> {
    let _com = Com::new();
    devices().and_then(|en| all(&en, eCapture)).map(|v| v.iter().map(|d| (name(d).unwrap_or_default(), says_raw(d))).collect()).unwrap_or_default()
}

/// What to open: the device of this name (None: the default one), a microphone or what a speaker plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub name: Option<String>,
    pub loopback: bool,
}
impl Pick {
    fn find(&self) -> Result<IMMDevice, String> {
        let flow = if self.loopback { eRender } else { eCapture };
        let en = devices().map_err(said)?;
        let none = || if self.loopback { "no speakers to listen to".to_string() } else { "no microphone".to_string() };
        match &self.name {
            None => unsafe { en.GetDefaultAudioEndpoint(flow, eConsole) }.map_err(|_| none()),
            Some(n) => all(&en, flow).map_err(said)?.into_iter().find(|d| name(d).as_deref() == Some(n)).ok_or_else(none),
        }
    }
}
fn said(e: windows::core::Error) -> String {
    let m = e.message().to_string();
    let m = m.trim().trim_end_matches('.');
    if m.is_empty() { format!("Windows error {:#010x}", e.code().0) } else { format!("{m} ({:#010x})", e.code().0) }
}

// ------------------------------------------------------------------------------------------------- one opened device

/// Which of a microphone's sounds is asked for.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    /// as it is, past the driver's effects
    Raw,
    /// what the driver makes for speech recognition (the usual one, when it makes no other)
    Speech,
    /// what every program gets that asks for nothing
    Usual,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Fmt {
    F32,
    I16,
    I24,
    I32,
}

/// An opened microphone, or what a speaker plays, giving its sound at its own rate and channels.
pub struct Source {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    event: HANDLE,
    fmt: Fmt,
    bytes: usize,
    pub rate: u32,
    pub ch: usize,
    /// its raw sound
    pub raw: bool,
    /// where in the device's own count of its sound the next piece begins
    next: Option<u64>,
    x: Vec<f32>,
}

impl Drop for Source {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            let _ = CloseHandle(self.event);
        }
    }
}

impl Source {
    fn open(dev: &IMMDevice, loopback: bool, way: Way) -> Result<Source, String> {
        // (a client that refused cannot be asked again: a new one each time)
        let first = unsafe { Source::start(dev, loopback, way, KEPT) };
        first.or_else(|_| unsafe { Source::start(dev, loopback, way, 0) }).map_err(said)
    }
    unsafe fn start(dev: &IMMDevice, loopback: bool, way: Way, kept: i64) -> windows::core::Result<Source> {
        unsafe {
            let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
            if way != Way::Usual {
                // (before anything else is asked: the format may be another one)
                let (what, how) = if way == Way::Raw { (AudioCategory_Other, AUDCLNT_STREAMOPTIONS_RAW) } else { (AudioCategory_Speech, AUDCLNT_STREAMOPTIONS_NONE) };
                let p = AudioClientProperties { cbSize: size_of::<AudioClientProperties>() as u32, bIsOffload: false.into(), eCategory: what, Options: how };
                client.cast::<IAudioClient2>()?.SetClientProperties(&p)?;
            }
            let f = client.GetMixFormat()?;
            let r = (|| -> windows::core::Result<(Fmt, usize, u32, usize)> {
                let (fmt, bytes, rate, ch) = format(f).ok_or_else(|| windows::core::Error::new(windows::Win32::Media::Audio::AUDCLNT_E_UNSUPPORTED_FORMAT, "a kind of sound this does not read"))?;
                let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | if loopback { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 };
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, kept, 0, f, None)?;
                Ok((fmt, bytes, rate, ch))
            })();
            CoTaskMemFree(Some(f as *const _));
            let (fmt, bytes, rate, ch) = r?;
            let capture: IAudioCaptureClient = client.GetService()?;
            let event = CreateEventW(None, false, false, PCWSTR::null())?;
            // (from here on its Drop closes the event)
            let s = Source { client, capture, event, fmt, bytes, rate, ch, raw: way == Way::Raw, next: None, x: vec![] };
            s.client.SetEventHandle(s.event)?;
            s.client.Start()?;
            Ok(s)
        }
    }

    /// Waits for sound (`ms` at most) and gives every piece there is: its samples interleaved, and how many seconds of
    /// sound were lost before it. (Looked at after the wait whatever ended it: a driver that never signals is read too.)
    pub fn read(&mut self, ms: u32, f: &mut dyn FnMut(&[f32], f64)) -> Result<(), String> {
        unsafe {
            WaitForSingleObject(self.event, ms);
            while self.capture.GetNextPacketSize().map_err(said)? > 0 {
                let (mut p, mut n, mut flags, mut at) = (std::ptr::null_mut::<u8>(), 0u32, 0u32, 0u64);
                self.capture.GetBuffer(&mut p, &mut n, &mut flags, Some(&mut at), None).map_err(said)?;
                if n == 0 {
                    let _ = self.capture.ReleaseBuffer(0);
                    break;
                }
                let lost = match self.next {
                    Some(want) if flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0 && at > want => (at - want) as f64 / self.rate as f64,
                    _ => 0.0,
                };
                self.next = Some(at + n as u64);
                let len = n as usize * self.ch;
                self.x.clear();
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                    self.x.resize(len, 0.0);
                } else {
                    samples(std::slice::from_raw_parts(p, len * self.bytes), self.fmt, &mut self.x);
                }
                self.capture.ReleaseBuffer(n).map_err(said)?;
                f(&self.x, lost);
            }
        }
        Ok(())
    }
}

/// (kind of sample, bytes in one, rate, channels)
unsafe fn format(f: *const WAVEFORMATEX) -> Option<(Fmt, usize, u32, usize)> {
    let w = unsafe { f.read_unaligned() };
    let mut tag = w.wFormatTag as u32;
    if tag == 0xFFFE && w.cbSize >= 22 {
        // (extensible: the kind is the first number of its GUID)
        let e = unsafe { (f as *const WAVEFORMATEXTENSIBLE).read_unaligned() };
        let g = e.SubFormat;
        tag = g.data1;
    }
    let (bits, ch, rate) = (w.wBitsPerSample, w.nChannels as usize, w.nSamplesPerSec);
    let k = match (tag, bits) {
        (3, 32) => Fmt::F32,
        (1, 16) => Fmt::I16,
        (1, 24) => Fmt::I24,
        (1, 32) => Fmt::I32,
        _ => return None,
    };
    (ch > 0 && rate > 0).then_some((k, bits as usize / 8, rate, ch))
}
fn samples(b: &[u8], f: Fmt, out: &mut Vec<f32>) {
    match f {
        Fmt::F32 => out.extend(b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c))),
        Fmt::I16 => out.extend(b.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c) as f32 / 32768.0)),
        Fmt::I24 => out.extend(b.as_chunks::<3>().0.iter().map(|c| i32::from_le_bytes([0, c[0], c[1], c[2]]) as f32 / 2147483648.0)),
        Fmt::I32 => out.extend(b.as_chunks::<4>().0.iter().map(|c| i32::from_le_bytes(*c) as f32 / 2147483648.0)),
    }
}

// ------------------------------------------------------------------------------------------------- to one channel

/// Several channels to one: their average, as it always was. But a microphone's channel that gives nothing at all is
/// left out (half of the voice went with it), and one that gives the same voice upside down is turned over first: some
/// laptops' digital microphones do (Linux knows them as "inverted"), their driver's processing puts it right, and raw
/// sound does not go through that: averaged, the voice would cancel itself.
pub struct Mono {
    ch: usize,
    /// a microphone (what a speaker plays is averaged and nothing else)
    look: bool,
    /// the energy of each channel, and its likeness to the first one, over the last second or so
    e: Vec<f64>,
    c: Vec<f64>,
    down: Vec<bool>,
    w: Vec<f32>,
    fade: f64,
}

impl Mono {
    pub fn new(ch: usize, rate: u32, mic: bool) -> Mono {
        let ch = ch.max(1);
        Mono { ch, look: mic && ch > 1, e: vec![0.0; ch], c: vec![0.0; ch], down: vec![false; ch], w: vec![1.0 / ch as f32; ch], fade: rate.max(1) as f64 }
    }
    pub fn mix(&mut self, x: &[f32], out: &mut Vec<f32>) {
        out.clear();
        if self.ch == 1 {
            out.extend_from_slice(x);
            return;
        }
        let was = self.w.clone();
        if self.look {
            self.weigh(x);
        }
        let n = x.len() / self.ch;
        for (i, f) in x.chunks_exact(self.ch).enumerate() {
            // (a change comes in over the whole piece: no click)
            let t = (i + 1) as f32 / n as f32;
            out.push(f.iter().zip(was.iter().zip(&self.w)).map(|(v, (a, b))| v * (a + (b - a) * t)).sum());
        }
    }
    fn weigh(&mut self, x: &[f32]) {
        let keep = (-((x.len() / self.ch) as f64) / self.fade).exp();
        for i in 0..self.ch {
            let (mut e, mut c) = (0.0, 0.0);
            for f in x.chunks_exact(self.ch) {
                e += f[i] as f64 * f[i] as f64;
                c += f[0] as f64 * f[i] as f64;
            }
            self.e[i] = self.e[i] * keep + e;
            self.c[i] = self.c[i] * keep + c;
        }
        let most = self.e.iter().copied().fold(0.0, f64::max);
        if most / self.fade < 1e-9 {
            return; // (next to silence, -90 dB: nothing to tell from)
        }
        let on: Vec<bool> = self.e.iter().map(|e| *e > most * 1e-6).collect();
        for i in 1..self.ch {
            let same = self.c[i] / (self.e[0] * self.e[i]).sqrt().max(1e-30);
            if on[0] && on[i] && (same < -0.6 || (self.down[i] && same > 0.2)) {
                self.down[i] = same < 0.0;
            }
        }
        let n = on.iter().filter(|o| **o).count().max(1) as f32;
        for i in 0..self.ch {
            self.w[i] = if !on[i] { 0.0 } else if self.down[i] { -1.0 / n } else { 1.0 / n };
        }
    }
    /// The channels turned over (for the log).
    pub fn turned(&self) -> usize {
        self.down.iter().filter(|d| **d).count()
    }
}

/// Takes away what lies under a voice (the hum of a table, a microphone's own constant offset): a raw microphone gives
/// it, a driver's processing does not. A second-order Butterworth high-pass.
pub struct HighPass {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}
impl HighPass {
    pub fn new(rate: u32, hz: f64) -> HighPass {
        let w = 2.0 * std::f64::consts::PI * hz / rate.max(1) as f64;
        let (s, c) = w.sin_cos();
        let al = s / std::f64::consts::SQRT_2;
        let a0 = 1.0 + al;
        HighPass { b: [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0], a: [-2.0 * c / a0, (1.0 - al) / a0], z: [0.0; 2] }
    }
    pub fn run(&mut self, x: &mut [f32]) {
        for v in x {
            let i = *v as f64;
            let o = self.b[0] * i + self.z[0];
            self.z[0] = self.b[1] * i - self.a[0] * o + self.z[1];
            self.z[1] = self.b[2] * i - self.a[1] * o;
            *v = o as f32;
        }
    }
}

// ------------------------------------------------------------------------------------------------- the input's thread

/// The microphones whose raw sound was nothing but silence while their usual sound was not: opened the usual way for as
/// long as the program runs.
static MUTE_RAW: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Why `run` ended with an error: it could not be opened (another way may), or it stopped in the middle.
#[derive(Debug, PartialEq)]
pub enum Stop {
    NotOpened(String),
    Stopped(String),
}

/// Reads the input into `c`'s queue until it is told to stop: 16 kHz mono frames, as every input gives them. `raw`: its
/// raw sound, when the driver has one. `log`: a line for the log.
pub fn run(c: &Arc<InputCore>, pick: &Pick, raw: bool, log: &dyn Fn(String)) -> Result<(), Stop> {
    let _com = Com::new();
    let _urgent = Urgent::new();
    let dev = pick.find().map_err(Stop::NotOpened)?;
    let label = name(&dev).unwrap_or_default();
    let mut raw = raw && !pick.loopback;
    if raw && lock(&MUTE_RAW).contains(&label) {
        raw = false;
    }
    let mut looked = false;
    loop {
        let mut why = String::new();
        let mut s = if raw {
            // (no raw sound: what the driver makes for speech recognition is asked for, before its usual one)
            Source::open(&dev, false, Way::Raw).or_else(|e| {
                why = e;
                Source::open(&dev, false, Way::Speech)
            })
        } else {
            Err(String::new())
        }
        .or_else(|_| Source::open(&dev, pick.loopback, Way::Usual))
        .map_err(Stop::NotOpened)?;
        c.set_raw(s.raw);
        if !pick.loopback {
            log(match (s.raw, raw) {
                (true, _) => format!("Microphone “{label}”: its raw sound, past the driver's noise removal ({} Hz, {} channel(s)).", s.rate, s.ch),
                (false, true) => format!("Microphone “{label}”: the sound as its driver makes it; it has no raw sound: {why}{}.", if says_raw(&dev) == "yes" { ", though it says it has" } else { "" }),
                _ => format!("Microphone “{label}”: the sound as its driver makes it ({} Hz, {} channel(s)).", s.rate, s.ch),
            });
        }
        c.open_now();
        if !read_on(c, &mut s, pick.loopback, !looked, log)? {
            return Ok(());
        }
        // Raw sound that is nothing but zeros: is it the driver, or is the microphone muted (a laptop's key)? Its usual
        // sound is listened to for a moment.
        drop(s);
        looked = true;
        let mut u = Source::open(&dev, false, Way::Usual).map_err(Stop::NotOpened)?;
        let (t, mut sound) = (Instant::now(), false);
        while !sound && t.elapsed() < Duration::from_millis(1500) && !c.stopped() {
            u.read(50, &mut |x, _| sound |= x.iter().any(|v| v.abs() > 1e-7)).map_err(Stop::Stopped)?;
        }
        if sound {
            log(format!("Microphone “{label}”: its raw sound was silence: opened the usual way."));
            lock(&MUTE_RAW).push(label.clone());
            raw = false;
        }
    }
}

/// -> true: three seconds of raw sound were nothing but zeros (asked for with `watch`)
fn read_on(c: &Arc<InputCore>, s: &mut Source, loopback: bool, watch: bool, log: &dyn Fn(String)) -> Result<bool, Stop> {
    let mut to = To16k::new(s.rate).map_err(Stop::NotOpened)?;
    let (mut mono, mut high, mut framer) = (Mono::new(s.ch, s.rate, !loopback), HighPass::new(s.rate, 50.0), Framer::default());
    let (mut one, mut at16) = (Vec::new(), Vec::new());
    let (began, mut heard, raw) = (Instant::now(), false, s.raw);
    let (mut lost, mut lost_at, mut turned) = (0.0f64, Instant::now(), 0usize);
    // (what a speaker plays comes only while something plays: the silence in between is made here, so the engine is fed
    // and does not take the quiet for a stopped input)
    let real = AtomicU64::new(0f64.to_bits());
    let mut covered = wall();
    while !c.stopped() && c.error().is_empty() {
        s.read(50, &mut |x, gone| {
            lost += gone;
            mono.mix(x, &mut one);
            heard |= one.iter().any(|v| v.abs() > 1e-7);
            if raw {
                high.run(&mut one);
            }
            at16.clear();
            to.push(&one, &mut at16);
            c.put(framer.push(&at16));
            real.store(wall().to_bits(), Ordering::Relaxed);
        })
        .map_err(Stop::Stopped)?;
        if loopback {
            let now = wall();
            covered = covered.max(f64::from_bits(real.load(Ordering::Relaxed)));
            if now - covered > 0.25 {
                let n = ((now - covered) * RATE as f64 / FRAME as f64) as usize;
                c.put(vec![vec![0f32; FRAME]; n]);
                covered += n as f64 * FRAME as f64 / RATE as f64;
            }
        }
        if mono.turned() != turned {
            turned = mono.turned();
            log(format!("The microphone's channels: {turned} of {} give the sound upside down; turned over.", s.ch));
        }
        if lost > 0.0 && lost_at.elapsed() > Duration::from_secs(60) {
            log(format!("The computer was too busy for the sound: {:.2} s of it lost in the last minute.", lost));
            (lost, lost_at) = (0.0, Instant::now());
        }
        if raw && watch && !heard && began.elapsed() > Duration::from_secs(3) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, rate: u32, secs: f64, level: f64) -> Vec<f32> {
        (0..(rate as f64 * secs) as usize).map(|i| (level * (2.0 * std::f64::consts::PI * hz * i as f64 / rate as f64).sin()) as f32).collect()
    }
    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / x.len().max(1) as f64).sqrt()
    }
    fn through(m: &mut Mono, ch: &[Vec<f32>]) -> Vec<f32> {
        let x: Vec<f32> = (0..ch[0].len()).flat_map(|i| ch.iter().map(move |c| c[i])).collect();
        let (mut all, mut one) = (vec![], vec![]);
        for p in x.chunks(480 * ch.len()) {
            m.mix(p, &mut one);
            all.extend_from_slice(&one);
        }
        all
    }

    #[test]
    fn channels_to_one() {
        let v = tone(300.0, 48000, 2.0, 0.1);
        let not: Vec<f32> = v.iter().map(|x| -x).collect();
        let none = vec![0f32; v.len()];
        let other = tone(470.0, 48000, 2.0, 0.1);
        let level = rms(&v);
        let tail = |x: Vec<f32>| rms(&x[24000..]);
        // the same voice on both: as it is
        assert!((tail(through(&mut Mono::new(2, 48000, true), &[v.clone(), v.clone()])) / level - 1.0).abs() < 0.01);
        // one upside down: put right (their average is silence)
        let mut m = Mono::new(2, 48000, true);
        assert!((tail(through(&mut m, &[v.clone(), not.clone()])) / level - 1.0).abs() < 0.01);
        assert_eq!(m.turned(), 1);
        // one gives nothing: the other alone, whole
        assert!((tail(through(&mut Mono::new(2, 48000, true), &[v.clone(), none.clone()])) / level - 1.0).abs() < 0.01);
        assert!((tail(through(&mut Mono::new(2, 48000, true), &[none, v.clone()])) / level - 1.0).abs() < 0.01);
        // two different sounds (a mixer's left and right): averaged, nothing turned over
        let mut m = Mono::new(2, 48000, true);
        let both = tail(through(&mut m, &[v.clone(), other]));
        assert!((both / (level / 2f64.sqrt()) - 1.0).abs() < 0.02, "{both} {level}");
        assert_eq!(m.turned(), 0);
        // what a speaker plays: only averaged
        assert!(tail(through(&mut Mono::new(2, 48000, false), &[v, not])) < 1e-6);
    }

    #[test]
    fn what_lies_under_a_voice_goes() {
        for rate in [16000u32, 44100, 48000] {
            let run = |x: Vec<f32>| {
                let mut x = x;
                HighPass::new(rate, 50.0).run(&mut x);
                rms(&x[rate as usize..])
            };
            let n = rate as usize * 2;
            assert!(run(vec![0.2f32; n]) < 1e-6, "an offset");
            assert!(run(tone(10.0, rate, 2.0, 0.2)) < 0.2 * 0.05, "10 Hz");
            let v = tone(150.0, rate, 2.0, 0.2);
            assert!((run(v.clone()) / rms(&v) - 1.0).abs() < 0.02, "150 Hz stays");
        }
    }

    #[test]
    fn kinds_of_samples() {
        let mut o = vec![];
        samples(&[0, 0, 0, 0x80, 0xff, 0x7f], Fmt::I16, &mut o);
        assert_eq!(o, [0.0, -1.0, 32767.0 / 32768.0]);
        o.clear();
        samples(&[0, 0, 0x80, 0, 0, 0x40], Fmt::I24, &mut o);
        assert_eq!(o, [-1.0, 0.5]);
        o.clear();
        samples(&0.25f32.to_le_bytes(), Fmt::F32, &mut o);
        samples(&i32::MIN.to_le_bytes(), Fmt::I32, &mut o);
        assert_eq!(o, [0.25, -1.0]);
    }
}

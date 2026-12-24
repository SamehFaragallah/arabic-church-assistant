//! What Windows itself can read and symphonia cannot (WMA, WMV, AVI, Apple Lossless, HE-AAC, a film's six channels or Dolby):
//! its Media Foundation, asked only when the other way failed. Its libraries are looked for at that moment, so that a Windows
//! without them (the "N" editions) starts the program all the same. Its objects are called by the places of their methods
//! in their tables, as crates/shell does.
use crate::read::{RATE, stereo};
use aca_speech::resample::Resampler;
use std::ffi::c_void;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_sys::core::GUID;

type Obj = *mut c_void;
const MAJOR: GUID = GUID::from_u128(0x48eba18e_f8c9_4687_bf11_0a74c9f96a8f);
const KIND: GUID = GUID::from_u128(0xf7e34c9a_42e8_4714_b74b_cb29d72c35e5);
const SOUND: GUID = GUID::from_u128(0x73647561_0000_0010_8000_00aa00389b71);
const FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
const PER_SECOND: GUID = GUID::from_u128(0x5faeeae7_0290_4c31_9e8a_c534f68d9dba);
const CHANNELS: GUID = GUID::from_u128(0x37e48bf5_645e_4c5b_89de_ada9e29b696a);
/// every stream of a file; its first one that is sound
const ALL: u32 = 0xffff_fffe;
const FIRST: u32 = 0xffff_fffd;

/// Media Foundation's own functions, once it is started (None: this Windows has none)
struct Mf {
    from_url: unsafe extern "system" fn(*const u16, Obj, *mut Obj) -> i32,
    media_type: unsafe extern "system" fn(*mut Obj) -> i32,
}
fn mf() -> Option<&'static Mf> {
    static MF: OnceLock<Option<Mf>> = OnceLock::new();
    MF.get_or_init(|| unsafe {
        crate::out::keep_com();
        let load = |n: &str| Some(LoadLibraryExW(wide(n).as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32)).filter(|h| !h.is_null());
        let (plat, read) = (load("mfplat.dll")?, load("mfreadwrite.dll")?);
        let start: unsafe extern "system" fn(u32, u32) -> i32 = std::mem::transmute(GetProcAddress(plat, c"MFStartup".as_ptr().cast())?);
        let mf = Mf { from_url: std::mem::transmute(GetProcAddress(read, c"MFCreateSourceReaderFromURL".as_ptr().cast())?), media_type: std::mem::transmute(GetProcAddress(plat, c"MFCreateMediaType".as_ptr().cast())?) };
        // (version 2.0 of its interfaces; without its network part)
        (start(0x0002_0070, 1) >= 0).then_some(mf)
    })
    .as_ref()
}
fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain([0]).collect()
}

/// An object of Windows', given back when it is let go.
struct Com(Obj);
impl Com {
    /// what a call gave, if it went well
    fn got(result: i32, o: Obj) -> Option<Com> {
        (result >= 0 && !o.is_null()).then(|| Com(o))
    }
    /// a method by its place in the object's table
    unsafe fn f<T: Copy>(&self, i: usize) -> T {
        unsafe {
            let table = *(self.0 as *const *const usize);
            std::mem::transmute_copy(&*table.add(i))
        }
    }
    unsafe fn number(&self, key: &GUID) -> Option<u32> {
        let mut v = 0u32;
        unsafe { self.f::<unsafe extern "system" fn(Obj, *const GUID, *mut u32) -> i32>(7)(self.0, key, &mut v) >= 0 }.then_some(v)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { self.f::<unsafe extern "system" fn(Obj) -> u32>(2)(self.0) };
    }
}
/// (used by one thread at a time)
unsafe impl Send for Com {}

/// The sound of a file from its start, at the mixer's rate.
pub struct Reader {
    r: Com,
    rate: u32,
    ch: usize,
    rs: Option<Resampler>,
    ended: bool,
}
impl Reader {
    /// None: Windows cannot read it either, or there is no sound in it.
    pub fn open(path: &Path) -> Option<Reader> {
        let mf = mf()?;
        unsafe {
            let mut o = null_mut();
            let r = Com::got((mf.from_url)(wide(path).as_ptr(), null_mut(), &mut o), o)?;
            let choose = r.f::<unsafe extern "system" fn(Obj, u32, i32) -> i32>(4);
            choose(r.0, ALL, 0);
            if choose(r.0, FIRST, 1) < 0 {
                return None;
            }
            // asked for as numbers between -1 and 1: Windows puts the decoder in
            let mut o = null_mut();
            let t = Com::got((mf.media_type)(&mut o), o)?;
            let set = t.f::<unsafe extern "system" fn(Obj, *const GUID, *const GUID) -> i32>(24);
            set(t.0, &MAJOR, &SOUND);
            set(t.0, &KIND, &FLOAT);
            if r.f::<unsafe extern "system" fn(Obj, u32, *const u32, Obj) -> i32>(7)(r.0, FIRST, null(), t.0) < 0 {
                return None;
            }
            let mut me = Reader { r, rate: 0, ch: 0, rs: None, ended: false };
            me.look().then_some(me)
        }
    }
    /// the rate and the channels it gives now
    fn look(&mut self) -> bool {
        unsafe {
            let mut o = null_mut();
            let Some(t) = Com::got(self.r.f::<unsafe extern "system" fn(Obj, u32, *mut Obj) -> i32>(6)(self.r.0, FIRST, &mut o), o) else { return false };
            let (Some(rate), Some(ch)) = (t.number(&PER_SECOND), t.number(&CHANNELS)) else { return false };
            (self.rate, self.ch) = (rate, ch as usize);
        }
        self.rs = if self.rate == RATE { None } else { Resampler::new(self.rate, RATE, 2).ok() };
        self.rate > 0 && self.ch > 0 && (self.rate == RATE || self.rs.is_some())
    }
    /// The next frames, None at the end.
    pub fn next(&mut self) -> Result<Option<Vec<[f32; 2]>>, String> {
        const BROKEN: &str = "Windows could not read on.";
        loop {
            if self.ended {
                return Ok(None);
            }
            let (mut said, mut o) = (0u32, null_mut());
            let mut x: Vec<f32> = unsafe {
                let read = self.r.f::<unsafe extern "system" fn(Obj, u32, u32, *mut u32, *mut u32, *mut i64, *mut Obj) -> i32>(9);
                let sample = Com::got(read(self.r.0, FIRST, 0, null_mut(), &mut said, null_mut(), &mut o), o);
                // (1: it cannot go on; 2: the end; 32: another rate from here on)
                if said & 1 != 0 || (sample.is_none() && said == 0) {
                    return Err(BROKEN.into());
                }
                self.ended = said & 2 != 0;
                if said & 32 != 0 && !self.look() {
                    return Err(BROKEN.into());
                }
                match sample {
                    None => vec![],
                    Some(s) => {
                        let mut o = null_mut();
                        let b = Com::got(s.f::<unsafe extern "system" fn(Obj, *mut Obj) -> i32>(41)(s.0, &mut o), o).ok_or(BROKEN)?;
                        let (mut p, mut n) = (null_mut::<f32>(), 0u32);
                        if b.f::<unsafe extern "system" fn(Obj, *mut *mut f32, *mut u32, *mut u32) -> i32>(3)(b.0, &mut p, null_mut(), &mut n) < 0 {
                            return Err(BROKEN.into());
                        }
                        let x = std::slice::from_raw_parts(p, n as usize / 4).to_vec();
                        b.f::<unsafe extern "system" fn(Obj) -> i32>(4)(b.0);
                        x
                    }
                }
            };
            x = stereo(x, self.ch);
            if let Some(rs) = &mut self.rs {
                let mut out = Vec::new();
                rs.push(&x, &mut out);
                if self.ended {
                    rs.finish(&mut out);
                }
                x = out;
            }
            if !x.is_empty() {
                return Ok(Some(x.chunks_exact(2).map(|f| [f[0], f[1]]).collect()));
            }
        }
    }
}

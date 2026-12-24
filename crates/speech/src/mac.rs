//! A Mac hears nothing (digital silence) until its person has let the app have the microphone. macOS asks once, with the
//! words in the app's Info.plist; after a "no" only System Settings can change it. So before the microphone is opened it
//! is asked for, and the answer waited for.
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeAudio: &'static NSString;
}

/// The person said no (or a rule of the Mac does).
pub const REFUSED: &str = "this Mac does not let the app hear the microphone: turn on Arabic Church Assistant in System Settings → Privacy & Security → Microphone";
/// No answer yet.
pub const ASKED: &str = "this Mac is asking whether the app may hear the microphone: press Allow";
/// How long an answer is waited for before the input is tried afresh (the engine gives up on one that takes 20 s to open).
const WAIT: Duration = Duration::from_secs(15);
/// The question that has no answer yet: a Mac is asked once, however often the input is tried in the meantime.
static ASKING: Mutex<Option<Receiver<bool>>> = Mutex::new(None);

/// Ok: the microphone may be opened. `log`: what was asked and answered.
pub fn may_hear(stopped: &dyn Fn() -> bool, log: &dyn Fn(&str)) -> Result<(), String> {
    // SAFETY: AVFoundation's own calls, from any thread; the block may be called on any
    let status: isize = unsafe { msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeAudio] };
    match status {
        3 => return Ok(()),
        0 => {}
        _ => return Err(REFUSED.into()),
    }
    let rx = crate::lock(&ASKING).take().unwrap_or_else(|| {
        log("The Mac asks whether the app may hear the microphone.");
        let (tx, rx) = channel();
        let answered = RcBlock::new(move |yes: Bool| {
            let _ = tx.send(yes.as_bool());
        });
        let _: () = unsafe { msg_send![class!(AVCaptureDevice), requestAccessForMediaType: AVMediaTypeAudio, completionHandler: &*answered] };
        rx
    });
    let t0 = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(true) => {
                log("Microphone: allowed.");
                return Ok(());
            }
            Ok(false) => {
                log("Microphone: not allowed (System Settings → Privacy & Security → Microphone).");
                return Err(REFUSED.into());
            }
            Err(RecvTimeoutError::Timeout) if !stopped() && t0.elapsed() < WAIT => {}
            Err(RecvTimeoutError::Timeout) => {
                *crate::lock(&ASKING) = Some(rx);
                return Err(ASKED.into());
            }
            Err(RecvTimeoutError::Disconnected) => return Err(ASKED.into()),
        }
    }
}

/// The microphones' names, and which one the Mac takes by itself: Core Audio's own list, read without opening any of them.
/// (cpal asks each device for its formats, and opens it for that: a Mac that has not let the app hear yet asks its person at
/// that moment, and the list, with the whole engine, stood still until the answer; after 22 s the engine was taken for dead
/// and started again, and the Mac asked again. Found on a real Mac, 24 Dec 2026.)
pub fn microphones() -> Result<Vec<(String, bool)>, String> {
    #[repr(C)]
    struct Address {
        selector: u32,
        scope: u32,
        element: u32,
    }
    #[link(name = "CoreAudio", kind = "framework")]
    unsafe extern "C" {
        fn AudioObjectGetPropertyDataSize(object: u32, address: *const Address, more_size: u32, more: *const c_void, size: *mut u32) -> i32;
        fn AudioObjectGetPropertyData(object: u32, address: *const Address, more_size: u32, more: *const c_void, size: *mut u32, data: *mut c_void) -> i32;
    }
    let address = |what: &[u8; 4], scope: &[u8; 4]| Address { selector: u32::from_be_bytes(*what), scope: u32::from_be_bytes(*scope), element: 0 };
    // a property as 32-bit numbers (in a buffer that suits a pointer)
    let read = |object: u32, what: &[u8; 4], scope: &[u8; 4]| -> Result<Vec<u32>, String> {
        let (a, mut n) = (address(what, scope), 0u32);
        // SAFETY: Core Audio writes as many bytes as it is told there is room for, and says how many it wrote
        unsafe {
            let mut r = AudioObjectGetPropertyDataSize(object, &a, 0, null(), &mut n);
            let mut room = vec![0u64; (n as usize).div_ceil(8)];
            if r == 0 {
                r = AudioObjectGetPropertyData(object, &a, 0, null(), &mut n, room.as_mut_ptr().cast());
            }
            if r != 0 {
                return Err(format!("Core Audio: {} ({r})", String::from_utf8_lossy(what)));
            }
            Ok(room.iter().flat_map(|x| [*x as u32, (*x >> 32) as u32]).take(n as usize / 4).collect())
        }
    };
    let name = |device: u32| -> Option<String> {
        let (a, mut n, mut s) = (address(b"lnam", b"glob"), size_of::<*mut NSString>() as u32, null_mut::<NSString>());
        // SAFETY: a string that is ours to let go (a CFString is an NSString)
        unsafe {
            let r = AudioObjectGetPropertyData(device, &a, 0, null(), &mut n, (&raw mut s).cast());
            Retained::from_raw(s).filter(|_| r == 0).map(|s| s.to_string())
        }
    };
    const SYSTEM: u32 = 1;
    let own = read(SYSTEM, b"dIn ", b"glob").ok().and_then(|d| d.first().copied());
    let mut out = Vec::new();
    for d in read(SYSTEM, b"dev#", b"glob")? {
        // (its input's buffers: how many, then for each its channels, its size and a pointer)
        let hears = read(d, b"slay", b"inpt").is_ok_and(|b| (0..b.first().copied().unwrap_or(0) as usize).any(|i| b.get(2 + 4 * i).is_some_and(|c| *c > 0)));
        if let Some(n) = name(d).filter(|_| hears) {
            out.push((n, Some(d) == own));
        }
    }
    Ok(out)
}

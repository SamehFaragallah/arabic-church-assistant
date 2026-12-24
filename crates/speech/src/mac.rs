//! A Mac hears nothing (digital silence) until its person has let the app have the microphone. macOS asks once, with the
//! words in the app's Info.plist; after a "no" only System Settings can change it. So before the microphone is opened it
//! is asked for, and the answer waited for.
use block2::RcBlock;
use objc2::runtime::Bool;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use std::sync::mpsc::{RecvTimeoutError, channel};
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

/// Ok: the microphone may be opened. `log`: what was asked and answered.
pub fn may_hear(stopped: &dyn Fn() -> bool, log: &dyn Fn(&str)) -> Result<(), String> {
    // SAFETY: AVFoundation's own calls, from any thread; the block may be called on any
    let status: isize = unsafe { msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeAudio] };
    match status {
        3 => return Ok(()),
        0 => {}
        _ => return Err(REFUSED.into()),
    }
    log("The Mac asks whether the app may hear the microphone.");
    let (tx, rx) = channel();
    let answered = RcBlock::new(move |yes: Bool| {
        let _ = tx.send(yes.as_bool());
    });
    let _: () = unsafe { msg_send![class!(AVCaptureDevice), requestAccessForMediaType: AVMediaTypeAudio, completionHandler: &*answered] };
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
            Err(_) => return Err(ASKED.into()),
        }
    }
}

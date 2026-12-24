//! Plays a test recording on the speakers while it is read (the operator hears it), at the device's own rate. Writing
//! waits while the device's buffer is full: that keeps the reading in real time.
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::input::{OpenPlayer, Player};

struct CpalPlayer {
    rate: u32,
    tx: SyncSender<Vec<f32>>,
    /// the stream lives on its own thread (cpal streams stay where they were made); dropping `tx` ends it
    _thread: std::thread::JoinHandle<()>,
}

impl Player for CpalPlayer {
    fn rate(&self) -> u32 {
        self.rate
    }
    fn write(&mut self, stereo: &[f32]) -> Result<(), String> {
        for c in stereo.chunks(1024) {
            self.tx.send(c.to_vec()).map_err(|_| "the speakers stopped".to_string())?;
        }
        Ok(())
    }
}

/// The default speakers, stereo.
pub fn opener() -> OpenPlayer {
    Arc::new(|| -> Result<Box<dyn Player>, String> { open().map(|p| Box::new(p) as Box<dyn Player>) })
}

fn open() -> Result<CpalPlayer, String> {
    let (ready_tx, ready_rx) = sync_channel::<Result<u32, String>>(1);
    // (about 0.1 s of sound waits for the speakers: pieces of 1024 values)
    let (tx, rx) = sync_channel::<Vec<f32>>(8);
    let thread = std::thread::Builder::new()
        .name("player".into())
        .spawn(move || {
            if let Err(e) = run(rx, &ready_tx) {
                let _ = ready_tx.send(Err(e));
            }
        })
        .map_err(|e| e.to_string())?;
    let rate = ready_rx.recv().map_err(|_| "the speakers could not be opened".to_string())??;
    Ok(CpalPlayer { rate, tx, _thread: thread })
}

fn run(rx: Receiver<Vec<f32>>, ready: &SyncSender<Result<u32, String>>) -> Result<(), String> {
    let dev = cpal::default_host().default_output_device().ok_or("no speakers")?;
    let sc = dev.default_output_config().map_err(|e| e.to_string())?;
    let (rate, ch) = (sc.sample_rate().0, sc.channels().max(1) as usize);
    if sc.sample_format() != cpal::SampleFormat::F32 {
        return Err(format!("the speakers take {:?}", sc.sample_format()));
    }
    let (q_tx, q_rx) = std::sync::mpsc::channel::<Vec<f32>>();
    let queued = Arc::new(AtomicUsize::new(0));
    let q2 = queued.clone();
    let mut cur: Vec<f32> = Vec::new();
    let mut at = 0;
    let stream = dev
        .build_output_stream(
            &sc.config(),
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                for f in out.chunks_mut(ch) {
                    if at + 1 >= cur.len() {
                        cur = q_rx.try_recv().inspect(|_| {
                            q2.fetch_sub(1, Ordering::Relaxed);
                        })
                        .unwrap_or_default();
                        at = 0;
                    }
                    let (l, r) = if at + 1 < cur.len() { (cur[at], cur[at + 1]) } else { (0.0, 0.0) };
                    at += 2;
                    for (i, s) in f.iter_mut().enumerate() {
                        *s = if i % 2 == 0 { l } else { r };
                    }
                }
            },
            |_| {},
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    let _ = ready.send(Ok(rate));
    // pieces go on as the device takes them: four ahead at most (about 40 ms)
    for piece in rx {
        while queued.load(Ordering::Relaxed) >= 4 {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        queued.fetch_add(1, Ordering::Relaxed);
        if q_tx.send(piece).is_err() {
            break;
        }
    }
    drop(stream);
    Ok(())
}

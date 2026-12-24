//! Keeps what is listened to as a small sound file (16 kHz mono Opus in an .ogg, 24 kb/s: about 15 MB an hour; the old
//! `audio_io.Recorder`), so that a missed or wrong verse can be checked afterwards against what was really said. One file
//! for each stretch of listening, named by when it began (`2026-12-21_103000.ogg`, local time). The writing happens on a
//! thread of its own and never holds up listening: if the disk is slow, pieces of the recording are dropped, not of the
//! speech. The file is written as it goes, half a second at a time (an Ogg page each): whatever happens to the app or
//! the computer, the recording is there up to that moment.
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ogg::writing::{PacketWriteEndInfo, PacketWriter};

use crate::model::Logger;
use crate::opus::Encoder;
use crate::{FRAME, RATE};

/// 20 ms at 16 kHz: one Opus packet
const PACKET: usize = 320;
/// packets on an Ogg page: half a second
const PAGE: usize = 25;
const BITRATE: i32 = 24000;

pub struct Recorder {
    pub path: PathBuf,
    pub name: String,
    /// when it began (wall clock, s)
    pub began: f64,
    /// samples written so far: where in the file the newest sound is
    pub samples: Arc<AtomicU64>,
    tx: Option<SyncSender<Option<Vec<f32>>>>,
    dropped: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl Recorder {
    pub fn start(folder: &Path, log: Logger) -> Result<Recorder, String> {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let now = chrono::Local::now();
        let began = crate::wall();
        let name = format!("{}.ogg", now.format("%Y-%m-%d_%H%M%S"));
        let path = folder.join(&name);
        // (the file is made here, so that a folder that cannot be written to is said at once)
        let file = File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let (tx, rx) = sync_channel::<Option<Vec<f32>>>(1000); // 32 seconds
        let dropped = Arc::new(AtomicU64::new(0));
        let d = dropped.clone();
        let thread = std::thread::Builder::new()
            .name("recorder".into())
            .spawn(move || {
                if let Err(e) = write_file(file, rx) {
                    log(&format!("The recording stopped: {e}"));
                }
                let n = d.load(Ordering::Relaxed);
                if n > 0 {
                    log(&format!("The recording has {:.0} s missing (the disk was slow).", n as f64 * FRAME as f64 / RATE as f64));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Recorder { path, name, began, samples: Arc::new(AtomicU64::new(0)), tx: Some(tx), dropped, thread: Some(thread) })
    }

    /// Seconds of sound in the file so far.
    pub fn pos(&self) -> f64 {
        self.samples.load(Ordering::Relaxed) as f64 / RATE as f64
    }

    pub fn write(&mut self, frame: &[f32]) {
        let Some(tx) = self.tx.as_ref() else { return };
        match tx.try_send(Some(frame.to_vec())) {
            Ok(()) => {
                self.samples.fetch_add(frame.len() as u64, Ordering::Relaxed);
            }
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// Finishes the file (waits up to 3 s for what is still to be written).
    pub fn close(mut self) {
        if let Some(tx) = self.tx.take() {
            let t0 = Instant::now();
            let mut end = Some(None);
            while let Some(m) = end.take() {
                match tx.try_send(m) {
                    Err(TrySendError::Full(m)) if t0.elapsed() < Duration::from_secs(1) => {
                        std::thread::sleep(Duration::from_millis(10));
                        end = Some(m);
                    }
                    _ => {}
                }
            }
        }
        if let Some(t) = self.thread.take() {
            let t0 = Instant::now();
            while !t.is_finished() && t0.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(10));
            }
            if t.is_finished() {
                let _ = t.join();
            }
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // (dropped without close: the thread finishes the file when the channel closes)
        self.tx.take();
    }
}

/// The Ogg Opus headers (RFC 7845): OpusHead (pre-skip in 48 kHz samples, the input's rate) and OpusTags.
fn headers(pre_skip: u16) -> (Vec<u8>, Vec<u8>) {
    let mut head = b"OpusHead".to_vec();
    head.push(1); // version
    head.push(1); // channels
    head.extend_from_slice(&pre_skip.to_le_bytes());
    head.extend_from_slice(&(RATE as u32).to_le_bytes());
    head.extend_from_slice(&0i16.to_le_bytes()); // output gain
    head.push(0); // channel mapping family
    let vendor = format!("Arabic Church Assistant {}", env!("CARGO_PKG_VERSION"));
    let mut tags = b"OpusTags".to_vec();
    tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    tags.extend_from_slice(vendor.as_bytes());
    tags.extend_from_slice(&0u32.to_le_bytes());
    (head, tags)
}

fn write_file(file: File, rx: Receiver<Option<Vec<f32>>>) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let mut enc = Encoder::new(RATE as u32, 1, BITRATE)?;
    let delay = enc.lookahead(); // (104 samples at 16 kHz)
    let pre_skip = (delay * 3) as u16;
    let serial: u32 = (crate::wall() * 1000.0) as u64 as u32 ^ 0x5a5a_1234;
    let mut w = PacketWriter::new(BufWriter::new(file));
    let (head, tags) = headers(pre_skip);
    w.write_packet(head, serial, PacketWriteEndInfo::EndPage, 0).map_err(io)?;
    w.write_packet(tags, serial, PacketWriteEndInfo::EndPage, 0).map_err(io)?;
    w.inner_mut().flush().map_err(io)?;
    let mut fifo: Vec<i16> = Vec::new();
    let (mut real, mut packets, mut on_page) = (0u64, 0u64, 0usize);
    // the packets of the page being filled, written when it is full (so the page's last one can end the stream)
    let mut held: Vec<Vec<u8>> = Vec::new();
    let flush_page = |w: &mut PacketWriter<BufWriter<File>>, held: &mut Vec<Vec<u8>>, packets: u64, last: Option<u64>| -> Result<(), String> {
        let n = held.len();
        for (i, p) in held.drain(..).enumerate() {
            let gp = packets - (n - 1 - i) as u64;
            // granule: 48 kHz samples up to the end of this packet (the last page: the real sound's end plus the pre-skip)
            let (end, granule) = match (i + 1 < n, last) {
                (true, _) => (PacketWriteEndInfo::NormalPacket, gp * 960),
                (false, Some(g)) => (PacketWriteEndInfo::EndStream, g),
                (false, None) => (PacketWriteEndInfo::EndPage, gp * 960),
            };
            w.write_packet(p, serial, end, granule).map_err(|e| e.to_string())?;
        }
        w.inner_mut().flush().map_err(|e| e.to_string())
    };
    loop {
        let Ok(Some(f)) = rx.recv() else { break };
        real += f.len() as u64;
        fifo.extend(f.iter().map(|&x| (x.clamp(-1.0, 1.0) * 32767.0) as i16));
        while fifo.len() >= PACKET {
            let p = enc.encode(&fifo[..PACKET])?;
            fifo.drain(..PACKET);
            held.push(p);
            packets += 1;
            on_page += 1;
            if on_page == PAGE {
                on_page = 0;
                flush_page(&mut w, &mut held, packets, None)?;
            }
        }
    }
    // the rest, and the encoder's lookahead, with silence after it; the last page says where the real sound ends
    while (packets * PACKET as u64) < real + delay as u64 || held.is_empty() {
        fifo.resize(fifo.len().max(PACKET), 0);
        let p = enc.encode(&fifo[..PACKET])?;
        fifo.drain(..PACKET);
        held.push(p);
        packets += 1;
    }
    flush_page(&mut w, &mut held, packets, Some(pre_skip as u64 + real * 3))?;
    w.into_inner().flush().map_err(io)
}

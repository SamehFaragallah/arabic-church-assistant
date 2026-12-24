//! Sound kept as it came, without coding it again: Opus packets in an Ogg file, AAC packets in an M4A, cut to the frame
//! (the file says where in its first packets the sound begins and where it ends). A part of a YouTube video out of what
//! its player was fed (`Fed`), the sound of a video file, and of what cannot be kept so, coded anew as Opus.
use crate::mp4::{self, Aac, M4a};
use crate::read::{NO_SOUND, Packets, RATE, Reader, Stream};
use crate::webm::{self, frames_of};
use crate::why;
use aca_speech::opus::Encoder;
use ogg::writing::{PacketWriteEndInfo as End, PacketWriter};
use serde_json::Value;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use symphonia::core::codecs::{CODEC_TYPE_AAC, CODEC_TYPE_OPUS};

/// how much is kept before the place where the sound begins, for the decoder to be right there (RFC 7845: 80 ms)
const BEFORE: i64 = 3840;

// ------------------------------------------------------------------ an Ogg file of Opus packets
struct OggOpus {
    w: PacketWriter<'static, BufWriter<File>>,
    serial: u32,
    /// the packets waiting for their page, and how many frames were written with each
    held: Vec<(Vec<u8>, u64)>,
    frames: u64,
}
impl OggOpus {
    /// `head`: an OpusHead; `skip`: frames before the sound begins
    fn new(path: &Path, head: &[u8], skip: u16) -> Result<OggOpus, String> {
        let mut head = head.to_vec();
        head[10..12].copy_from_slice(&skip.to_le_bytes());
        let vendor = b"Arabic Church Assistant";
        let mut tags = b"OpusTags".to_vec();
        tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        tags.extend_from_slice(vendor);
        tags.extend_from_slice(&[0; 4]);
        let serial = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos() ^ d.as_secs() as u32);
        let mut w = PacketWriter::new(BufWriter::new(File::create(path).map_err(why)?));
        w.write_packet(head, serial, End::EndPage, 0).map_err(why)?;
        w.write_packet(tags, serial, End::EndPage, 0).map_err(why)?;
        Ok(OggOpus { w, serial, held: vec![], frames: 0 })
    }
    fn packet(&mut self, p: Vec<u8>) -> Result<(), String> {
        // (half a second to a page: a jump into the file lands near)
        if self.held.len() == 25 {
            self.page(None)?;
        }
        self.frames += frames_of(&p) as u64;
        self.held.push((p, self.frames));
        Ok(())
    }
    fn page(&mut self, last: Option<u64>) -> Result<(), String> {
        let n = self.held.len();
        for (i, (p, at)) in self.held.drain(..).enumerate() {
            let (end, at) = match (i + 1 == n, last) {
                (true, Some(l)) => (End::EndStream, l.min(at)),
                (true, None) => (End::EndPage, at),
                _ => (End::NormalPacket, at),
            };
            self.w.write_packet(p, self.serial, end, at).map_err(why)?;
        }
        Ok(())
    }
    /// `end`: frames from the first packet's on to the sound's end
    fn finish(mut self, end: u64) -> Result<(), String> {
        self.page(Some(end))?;
        self.w.into_inner().flush().map_err(why)
    }
}
/// An OpusHead of two channels (or one).
fn opus_head(channels: u8) -> Vec<u8> {
    let mut h = b"OpusHead".to_vec();
    h.extend_from_slice(&[1, channels, 0, 0]);
    h.extend_from_slice(&RATE.to_le_bytes());
    h.extend_from_slice(&[0, 0, 0]);
    h
}

// ------------------------------------------------------------------ what a player was fed
/// The sound a web page's player was fed, put together: packets in their order, each once.
pub struct Fed {
    kind: Kind,
    packets: Vec<mp4::Sample>,
}
enum Kind {
    Opus(Vec<u8>),
    Aac(Aac),
}
impl Fed {
    /// `body`: 4 bytes (how long the next part is), JSON `{ runs: [{ bytes, shift }] }`, and the runs' bytes one after
    /// another: each what was appended between two jumps, `shift` the seconds added to its times (web/sound.html).
    pub fn read(body: &[u8]) -> Result<Fed, String> {
        let bad = || "The sound did not come whole.".to_string();
        let n = u32::from_le_bytes(body.get(..4).and_then(|b| b.try_into().ok()).ok_or_else(bad)?) as usize;
        let said: Value = serde_json::from_slice(body.get(4..4 + n).ok_or_else(bad)?).map_err(|_| bad())?;
        let (mut at, mut packets) = (4 + n, Vec::new());
        let (mut webm, mut mp4) = (webm::Fragments::default(), mp4::Fragments::default());
        for r in said.get("runs").and_then(Value::as_array).ok_or_else(bad)? {
            let len = r.get("bytes").and_then(Value::as_u64).ok_or_else(bad)? as usize;
            let b = body.get(at..at + len).ok_or_else(bad)?;
            at += len;
            let shift = r.get("shift").and_then(Value::as_f64).unwrap_or(0.0);
            // (an MP4 box has its name at 4; a WebM element begins with its own number)
            if b.get(4..8).is_some_and(|n| n.iter().all(|c| c.is_ascii_lowercase())) {
                mp4.read(b, shift, &mut packets);
            } else {
                webm.read(b, shift, &mut packets);
            }
        }
        let kind = match (webm.head, mp4.aac) {
            (Some(h), _) if (1..=2).contains(&h[9]) => Kind::Opus(h),
            (_, Some(a)) if mp4::config_says(&a.config).is_some() => Kind::Aac(a),
            _ => return Err("This video's sound is of a kind this app cannot keep.".into()),
        };
        packets.sort_by_key(|p| p.0);
        // (come twice, after a jump back; two of a millisecond clock's times may be a few frames apart)
        packets.dedup_by(|b, a| b.0 - a.0 < a.1 as i64 / 2);
        if packets.is_empty() { Err(bad()) } else { Ok(Fed { kind, packets }) }
    }
    fn rate(&self) -> u32 {
        match &self.kind {
            Kind::Opus(_) => RATE,
            Kind::Aac(a) => a.rate,
        }
    }
    /// The part from `from` to `to` (s) into `stem` with its own ending: the file, and the part's length (s).
    pub fn cut(&self, from: f64, to: f64, stem: &Path) -> Result<(PathBuf, f64), String> {
        let rate = self.rate() as f64;
        let p = &self.packets;
        let all = p.last().map_or(0, |l| l.0 + l.1 as i64);
        let a = ((from * rate).round() as i64).max(p[0].0.max(0));
        let b = if to.is_finite() { ((to * rate).round() as i64).min(all) } else { all };
        if b - a < rate as i64 / 100 {
            return Err("The sound did not come whole.".into());
        }
        // the packets from a little before `a` to the one `b` is in, with nothing missing between them
        let i = p.partition_point(|x| x.0 <= a - if matches!(self.kind, Kind::Opus(_)) { BEFORE } else { 1024 }).saturating_sub(1);
        let j = p.partition_point(|x| x.0 < b);
        let part = &p[i..j];
        if part.windows(2).any(|w| w[1].0 - (w[0].0 + w[0].1 as i64) > rate as i64 / 100) {
            return Err("The sound did not come whole.".into());
        }
        let (skip, len) = ((a - part[0].0).max(0) as u64, (b - a) as u64);
        let path = match &self.kind {
            Kind::Opus(head) => {
                let path = stem.with_added_extension("ogg");
                let mut o = OggOpus::new(&path, head, skip.min(u16::MAX as u64) as u16)?;
                part.iter().try_for_each(|x| o.packet(x.2.clone()))?;
                o.finish(skip + len)?;
                path
            }
            Kind::Aac(aac) => {
                let path = stem.with_added_extension("m4a");
                let mut m = M4a::new(BufWriter::new(File::create(&path).map_err(why)?), aac.clone()).map_err(why)?;
                part.iter().try_for_each(|x| m.packet(&x.2)).map_err(why)?;
                m.finish(skip, len).map_err(why)?;
                path
            }
        };
        Ok((path, len as f64 / rate))
    }
}

// ------------------------------------------------------------------ files
/// The files kept as they are: the sound alone, in a container that can be jumped in exactly, of a kind that is read here.
pub fn kept_as_is(p: &Path) -> bool {
    let e = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    ["mp3", "wav", "flac", "ogg", "oga", "opus", "m4a"].contains(&e.as_str()) && Packets::open(p).is_ok_and(|p| !p.video) && Reader::open(p).is_ok()
}
/// The sound of a video (or of a file that holds it in another way) into `stem` with its own ending.
pub fn sound_of(from: &Path, stem: &Path) -> Result<PathBuf, String> {
    // (what is not read here Windows may read; it cannot either: what was wrong with it here)
    if let Err(e) = Reader::open(from) {
        #[cfg(windows)]
        if let Some(mut w) = crate::windows::Reader::open(from) {
            return coded(|| w.next(), stem).map_err(|_| e);
        }
        return Err(e);
    }
    let mut p = Packets::open(from)?;
    let c = p.params.clone();
    let head = c.extra_data.as_deref().filter(|h| c.codec == CODEC_TYPE_OPUS && h.len() >= 19 && h.starts_with(b"OpusHead") && h[9] <= 2).map(<[u8]>::to_vec);
    if let Some(head) = head {
        let path = stem.with_added_extension("ogg");
        let skip = u16::from_le_bytes([head[10], head[11]]);
        let mut o = OggOpus::new(&path, &head, skip)?;
        while let Some(x) = p.next()? {
            o.packet(x.data.into_vec())?;
        }
        let end = o.frames;
        o.finish(end)?;
        return Ok(path);
    }
    if c.codec == CODEC_TYPE_AAC {
        // (an .aac file says it in each packet; its reader in the track)
        let config = c.extra_data.as_deref().map(<[u8]>::to_vec).or_else(|| mp4::config(c.sample_rate?, c.channels?.count() as u16));
        if let Some((config, (rate, channels))) = config.and_then(|x| mp4::config_says(&x).map(|s| (x, s))) {
            let path = stem.with_added_extension("m4a");
            let mut m = M4a::new(BufWriter::new(File::create(&path).map_err(why)?), Aac { config, rate, channels }).map_err(why)?;
            let mut n = 0;
            while let Some(x) = p.next()? {
                m.packet(&x.data).map_err(why)?;
                n += 1024;
            }
            // (the film's own edit list: where its sound begins)
            let start = mp4::edit_of(from).map_or(0, |e| (e.start as f64 * rate as f64 / e.scale.max(1) as f64).round() as u64);
            m.finish(start.min(n), n).map_err(why)?;
            return Ok(path);
        }
    }
    drop(p);
    let mut s = Stream::open(from, 0)?;
    coded(|| s.next(), stem)
}
/// Coded anew as Opus, 160 kb/s. `next`: the next frames, None at the end.
fn coded(mut next: impl FnMut() -> Result<Option<Vec<[f32; 2]>>, String>, stem: &Path) -> Result<PathBuf, String> {
    const ONE: usize = 960;
    let mut enc = Encoder::new(RATE, 2, 160_000)?;
    let skip = enc.lookahead();
    let path = stem.with_added_extension("ogg");
    let mut o = OggOpus::new(&path, &opus_head(2), skip as u16)?;
    let (mut wait, mut n, mut more) = (Vec::<i16>::new(), 0u64, true);
    while more || (o.frames as usize) < n as usize + skip {
        match next()? {
            Some(x) => {
                n += x.len() as u64;
                wait.extend(x.iter().flatten().map(|v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16));
            }
            // (its last frames, and what the coder still holds back)
            None => {
                more = false;
                wait.resize(wait.len().next_multiple_of(ONE * 2).max(ONE * 2), 0);
            }
        }
        while wait.len() >= ONE * 2 {
            let p = enc.encode(&wait[..ONE * 2])?;
            wait.drain(..ONE * 2);
            o.packet(p)?;
        }
    }
    if n == 0 {
        return Err(NO_SOUND.into());
    }
    o.finish(skip as u64 + n)?;
    Ok(path)
}

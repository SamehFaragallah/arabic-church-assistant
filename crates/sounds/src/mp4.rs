//! MP4: its boxes read (an M4A's edit list; the pieces a browser's player is fed: `moov` first, then `moof` and `mdat`),
//! and an M4A written from AAC packets as they are.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// The boxes one after another in `b`: (name, what is in it, where that begins in `b`). A box cut short at the end is
/// given with what there is of it.
fn boxes(b: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8], usize)> {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        let h = b.get(at..at + 8)?;
        let name = [h[4], h[5], h[6], h[7]];
        let (mut size, mut head) = (u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64, 8usize);
        if size == 1 {
            size = be(b, at + 8, 8)?;
            head = 16;
        } else if size == 0 {
            size = (b.len() - at) as u64;
        }
        if size < head as u64 {
            return None;
        }
        let end = at.saturating_add(size as usize).min(b.len());
        let from = (at + head).min(end);
        at = end;
        Some((name, &b[from..end], from))
    })
}
fn inside<'a>(b: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(b, |b, n| boxes(b).find(|x| x.0 == **n).map(|x| x.1))
}
fn be(b: &[u8], at: usize, n: usize) -> Option<u64> {
    Some(b.get(at..at + n)?.iter().fold(0u64, |a, x| a << 8 | *x as u64))
}

/// An M4A's edit list: where in the track the sound begins (in its time scale) and how long it is (s; 0: not said).
pub struct Edit {
    pub start: u64,
    pub scale: u32,
    pub len: f64,
}

/// A track of `moov` that holds sound.
struct Trak<'a> {
    id: u32,
    scale: u32,
    /// `mp4a`'s own box: rate, channels, `esds`
    entry: &'a [u8],
    name: [u8; 4],
    edit: Option<(u64, u64)>,
}
fn sound_track(moov: &[u8]) -> Option<Trak<'_>> {
    boxes(moov).filter(|b| b.0 == *b"trak").find_map(|(_, t, _)| {
        if inside(t, &[b"mdia", b"hdlr"])?.get(8..12)? != b"soun" {
            return None;
        }
        let (tkhd, mdhd) = (inside(t, &[b"tkhd"])?, inside(t, &[b"mdia", b"mdhd"])?);
        let id = be(tkhd, if tkhd.first() == Some(&1) { 20 } else { 12 }, 4)? as u32;
        let scale = be(mdhd, if mdhd.first() == Some(&1) { 20 } else { 12 }, 4)? as u32;
        let stsd = inside(t, &[b"mdia", b"minf", b"stbl", b"stsd"])?;
        let (name, entry, _) = boxes(stsd.get(8..)?).next()?;
        // (the first entry that is not an empty one)
        let edit = inside(t, &[b"edts", b"elst"]).and_then(|e| {
            let (long, n) = (e.first() == Some(&1), be(e, 4, 4)? as usize);
            let one = if long { 20 } else { 12 };
            (0..n.min(16)).find_map(|i| {
                let at = 8 + i * one;
                let (len, start) = if long { (be(e, at, 8)?, be(e, at + 8, 8)? as i64) } else { (be(e, at, 4)?, be(e, at + 4, 4)? as u32 as i32 as i64) };
                (start >= 0).then_some((start as u64, len))
            })
        });
        Some(Trak { id, scale, entry, name, edit })
    })
}

/// An MP4's `moov` box: what is said of its tracks.
fn moov_of(path: &Path) -> Option<Vec<u8>> {
    let mut f = File::open(path).ok()?;
    let all = f.metadata().ok()?.len();
    let (mut at, mut h) = (0u64, [0u8; 16]);
    loop {
        f.seek(SeekFrom::Start(at)).ok()?;
        let n = f.read(&mut h).ok()?;
        if n < 8 || (at == 0 && &h[4..8] != b"ftyp") {
            return None;
        }
        let mut size = be(&h, 0, 4)?;
        if size == 1 {
            size = be(&h, 8, 8)?;
        }
        if &h[4..8] == b"moov" {
            // (a film's may be large: 64 MB at most)
            let mut b = vec![0u8; size.min(all - at).min(64 << 20) as usize];
            f.seek(SeekFrom::Start(at)).ok()?;
            f.read_exact(&mut b).ok()?;
            return Some(b);
        }
        if size < 8 {
            return None;
        }
        at = at.checked_add(size)?;
    }
}
/// The edit list of a file's sound, when it is an MP4 and has one.
pub fn edit_of(path: &Path) -> Option<Edit> {
    let b = moov_of(path)?;
    let moov = boxes(&b).next()?.1;
    let t = sound_track(moov)?;
    let (start, len) = t.edit?;
    let mvhd = inside(moov, &[b"mvhd"])?;
    let scale = be(mvhd, if mvhd.first() == Some(&1) { 20 } else { 12 }, 4)?;
    Some(Edit { start, scale: t.scale, len: if scale > 0 { len as f64 / scale as f64 } else { 0.0 } })
}
/// It is an MP4 with sound in it, of whatever kind.
pub fn has_sound(path: &Path) -> bool {
    moov_of(path).is_some_and(|b| boxes(&b).next().is_some_and(|m| sound_track(m.1).is_some()))
}

/// AAC as its decoder is told of it: the AudioSpecificConfig, its rate, its channels.
#[derive(Clone, Debug, PartialEq)]
pub struct Aac {
    pub config: Vec<u8>,
    pub rate: u32,
    pub channels: u16,
}

/// The sound in what a player was fed (MP4 pieces, in order).
#[derive(Default)]
pub struct Fragments {
    pub aac: Option<Aac>,
    scale: u32,
    track: u32,
    /// where the sound begins in the track's time (the edit list)
    start: u64,
    /// `trex`: a sample's length and size where the pieces do not say it
    usual: (u32, u32),
}
/// One AAC packet: its time and its length, in frames at the sound's rate.
pub type Sample = (i64, u32, Vec<u8>);

impl Fragments {
    /// The pieces that came one after another (the first ones, or after a jump): what sound is in them. `shift`: seconds
    /// the player added to their times.
    pub fn read(&mut self, b: &[u8], shift: f64, out: &mut Vec<Sample>) {
        let mut moof: Option<(&[u8], usize)> = None;
        for (name, x, from) in boxes(b) {
            match &name {
                b"moov" => self.head(x),
                b"moof" => moof = Some((x, from - 8)),
                b"mdat" => {
                    if let Some((m, at)) = moof.take() {
                        self.piece(m, &b[at..], shift, out);
                    }
                }
                _ => {}
            }
        }
    }
    fn head(&mut self, moov: &[u8]) {
        let Some(t) = sound_track(moov) else { return };
        (self.track, self.scale, self.start) = (t.id, t.scale.max(1), t.edit.map_or(0, |e| e.0));
        self.usual = inside(moov, &[b"mvex", b"trex"]).and_then(|x| Some((be(x, 12, 4)? as u32, be(x, 16, 4)? as u32))).unwrap_or_default();
        self.aac = (t.name == *b"mp4a").then(|| aac_of(t.entry)).flatten();
    }
    /// b: from the `moof` box on
    fn piece(&self, moof: &[u8], b: &[u8], shift: f64, out: &mut Vec<Sample>) {
        let Some(aac) = &self.aac else { return };
        for (_, traf, _) in boxes(moof).filter(|x| x.0 == *b"traf") {
            let Some(tfhd) = inside(traf, &[b"tfhd"]) else { continue };
            if be(tfhd, 4, 4) != Some(self.track as u64) {
                continue;
            }
            let (flags, mut at) = (be(tfhd, 1, 3).unwrap_or(0), 8usize);
            let mut take = |on: bool, n: usize| {
                let v = on.then(|| be(tfhd, at, n)).flatten();
                at += if on { n } else { 0 };
                v
            };
            (take(flags & 1 != 0, 8), take(flags & 2 != 0, 4));
            let long = take(flags & 8 != 0, 4).map_or(self.usual.0, |v| v as u32);
            let size = take(flags & 0x10 != 0, 4).map_or(self.usual.1, |v| v as u32);
            let mut ts = inside(traf, &[b"tfdt"]).and_then(|d| if d.first() == Some(&1) { be(d, 4, 8) } else { be(d, 4, 4) }).unwrap_or(0) as i64;
            let mut data = 0usize;
            for (_, r, _) in boxes(traf).filter(|x| x.0 == *b"trun") {
                let (flags, n) = (be(r, 1, 3).unwrap_or(0), be(r, 4, 4).unwrap_or(0));
                let mut p = 8usize;
                let mut take = |on: bool| {
                    let v = on.then(|| be(r, p, 4)).flatten();
                    p += if on { 4 } else { 0 };
                    v
                };
                if let Some(o) = take(flags & 1 != 0) {
                    data = o as usize;
                }
                take(flags & 4 != 0);
                for _ in 0..n {
                    let long = take(flags & 0x100 != 0).map_or(long, |v| v as u32);
                    let size = take(flags & 0x200 != 0).map_or(size, |v| v as u32) as usize;
                    (take(flags & 0x400 != 0), take(flags & 0x800 != 0));
                    // (a piece cut short: what has come of it)
                    let Some(x) = b.get(data..data + size).filter(|x| !x.is_empty()) else { return };
                    let at = (ts - self.start as i64) as f64 / self.scale as f64 + shift;
                    let frames = (long as f64 * aac.rate as f64 / self.scale as f64).round() as u32;
                    out.push(((at * aac.rate as f64).round() as i64, frames, x.to_vec()));
                    data += size;
                    ts += long as i64;
                }
            }
        }
    }
}

/// `mp4a`'s box: the AudioSpecificConfig out of its `esds`
fn aac_of(entry: &[u8]) -> Option<Aac> {
    // (six bytes kept, one index, the sound's version: 0 has nothing more before its boxes, QuickTime's 1 and 2 have)
    let more = match be(entry, 8, 2)? {
        1 => 16,
        2 => 36,
        _ => 0,
    };
    let (channels, rate) = (be(entry, 16, 2)? as u16, be(entry, 24, 2)? as u32);
    let esds = boxes(entry.get(28 + more..)?).find(|b| b.0 == *b"esds")?.1;
    // the descriptors one in another: 3, then 4, then 5 (what the decoder is told)
    let mut d = esds.get(4..)?;
    for (tag, skip) in [(3u8, 3usize), (4, 13)] {
        d = descriptor(d, tag)?.get(skip..)?;
    }
    let config = descriptor(d, 5)?.to_vec();
    let (r, c) = config_says(&config).unwrap_or((rate, channels));
    Some(Aac { config, rate: r, channels: c })
}
fn descriptor(b: &[u8], tag: u8) -> Option<&[u8]> {
    let (mut len, mut at) = (0usize, 1usize);
    if *b.first()? != tag {
        return None;
    }
    loop {
        let x = *b.get(at)?;
        (len, at) = (len << 7 | (x & 0x7f) as usize, at + 1);
        if x & 0x80 == 0 {
            return b.get(at..(at + len).min(b.len()));
        }
    }
}
const RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];
/// rate and channels in an AudioSpecificConfig
pub fn config_says(c: &[u8]) -> Option<(u32, u16)> {
    let v = be(c, 0, 2)?;
    let (kind, rate, ch) = (v >> 11, (v >> 7 & 15) as usize, (v >> 3 & 15) as u16);
    (kind == 2 && rate < RATES.len() && (1..=7).contains(&ch)).then(|| (RATES[rate], if ch == 7 { 8 } else { ch }))
}
/// the AudioSpecificConfig of plain AAC (an .aac file has none of its own)
pub fn config(rate: u32, channels: u16) -> Option<Vec<u8>> {
    let r = RATES.iter().position(|r| *r == rate)? as u16;
    Some((2u16 << 11 | r << 7 | channels << 3).to_be_bytes().to_vec())
}

/// An M4A written as its packets come. `Write` it to its end with `finish`.
pub struct M4a<W: Write + Seek> {
    w: W,
    aac: Aac,
    sizes: Vec<u32>,
    bytes: u64,
}
const HEAD: &[u8] = b"\0\0\0\x1cftypM4A \0\0\0\0M4A isommp42";
impl<W: Write + Seek> M4a<W> {
    pub fn new(mut w: W, aac: Aac) -> std::io::Result<Self> {
        w.write_all(HEAD)?;
        // (its size is put in at the end)
        w.write_all(b"\0\0\0\x01mdat\0\0\0\0\0\0\0\0")?;
        Ok(M4a { w, aac, sizes: vec![], bytes: 0 })
    }
    pub fn packet(&mut self, p: &[u8]) -> std::io::Result<()> {
        self.w.write_all(p)?;
        self.sizes.push(p.len() as u32);
        self.bytes += p.len() as u64;
        Ok(())
    }
    /// The sound: `len` frames from frame `start` on of what was written (each packet is 1024 frames).
    pub fn finish(mut self, start: u64, len: u64) -> std::io::Result<W> {
        let (n, rate) = (self.sizes.len() as u32, self.aac.rate);
        let all = n as u64 * 1024;
        let len = len.min(all.saturating_sub(start));
        let bx = |name: &[u8; 4], parts: &[&[u8]]| -> Vec<u8> {
            let size: usize = 8 + parts.iter().map(|p| p.len()).sum::<usize>();
            let mut v = (size as u32).to_be_bytes().to_vec();
            v.extend_from_slice(name);
            parts.iter().for_each(|p| v.extend_from_slice(p));
            v
        };
        // numbers one after another, 4 bytes each
        let w4 = |x: &[u32]| -> Vec<u8> { x.iter().flat_map(|v| v.to_be_bytes()).collect() };
        let desc = |tag: u8, x: Vec<u8>| -> Vec<u8> { [vec![tag, x.len() as u8], x].concat() };
        const SQUARE: [u32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];
        let (c, long) = (&self.aac.config, |v: u64| v.min(u32::MAX as u64) as u32);
        let told = desc(4, [vec![0x40, 0x15, 0, 0, 0], w4(&[0, 0]), desc(5, c.clone())].concat());
        let esds = bx(b"esds", &[&w4(&[0]), &desc(3, [vec![0, 0, 0], told, desc(6, vec![2])].concat())]);
        let mut entry = vec![0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0];
        entry.extend_from_slice(&self.aac.channels.to_be_bytes());
        entry.extend_from_slice(&[0, 16, 0, 0, 0, 0]);
        entry.extend_from_slice(&(rate << 16).to_be_bytes());
        let mp4a = bx(b"mp4a", &[&entry, &esds]);
        // (all packets in one piece, right after the head)
        let stbl = bx(
            b"stbl",
            &[
                &bx(b"stsd", &[&w4(&[0, 1]), &mp4a]),
                &bx(b"stts", &[&w4(&[0, 1, n, 1024])]),
                &bx(b"stsc", &[&w4(&[0, 1, 1, n, 1])]),
                &bx(b"stsz", &[&w4(&[0, 0, n]), &w4(&self.sizes)]),
                &bx(b"stco", &[&w4(&[0, 1, HEAD.len() as u32 + 16])]),
            ],
        );
        let minf = bx(b"minf", &[&bx(b"smhd", &[&w4(&[0, 0])]), &bx(b"dinf", &[&bx(b"dref", &[&w4(&[0, 1]), &bx(b"url ", &[&w4(&[1])])])]), &stbl]);
        // (`und`: no language said)
        let mdhd = bx(b"mdhd", &[&w4(&[0, 0, 0, rate, long(all), 0x55C4_0000])]);
        let hdlr = bx(b"hdlr", &[&w4(&[0, 0]), b"soun", &w4(&[0, 0, 0]), b"\0"]);
        let mdia = bx(b"mdia", &[&mdhd, &hdlr, &minf]);
        let tkhd = bx(b"tkhd", &[&w4(&[7, 0, 0, 1, 0, long(len), 0, 0, 0, 0x0100_0000]), &w4(&SQUARE), &w4(&[0, 0])]);
        let edts = bx(b"edts", &[&bx(b"elst", &[&w4(&[0, 1, long(len), long(start), 0x10000])])]);
        let trak = bx(b"trak", &[&tkhd, &edts, &mdia]);
        let mvhd = bx(b"mvhd", &[&w4(&[0, 0, 0, rate, long(len), 0x10000, 0x0100_0000, 0, 0]), &w4(&SQUARE), &w4(&[0; 6]), &w4(&[2])]);
        self.w.write_all(&bx(b"moov", &[&mvhd, &trak]))?;
        self.w.seek(SeekFrom::Start(HEAD.len() as u64 + 8))?;
        self.w.write_all(&(self.bytes + 16).to_be_bytes())?;
        self.w.flush()?;
        Ok(self.w)
    }
}

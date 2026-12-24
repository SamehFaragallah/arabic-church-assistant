//! WebM as a browser's player is fed it (and as its recorder writes it): the head with the tracks, then clusters of
//! packets. Only what is needed for the sound: Opus.

/// `OpusHead`, and one Opus packet: its time and its length, in frames at 48,000 a second.
#[derive(Default)]
pub struct Fragments {
    /// (an OpusHead: channels at 9)
    pub head: Option<Vec<u8>>,
    /// the codec's own delay, taken off each packet's time (frames)
    delay: i64,
    track: u64,
    /// nanoseconds in the clusters' unit
    unit: u64,
}

const SEGMENT: u32 = 0x18538067;
const INFO: u32 = 0x1549A966;
const UNIT: u32 = 0x2AD7B1;
const TRACKS: u32 = 0x1654AE6B;
const ENTRY: u32 = 0xAE;
const NUMBER: u32 = 0xD7;
const CODEC: u32 = 0x86;
const PRIVATE: u32 = 0x63A2;
const DELAY: u32 = 0x56AA;
const CLUSTER: u32 = 0x1F43B675;
const TIME: u32 = 0xE7;
const SIMPLE: u32 = 0xA3;
const GROUP: u32 = 0xA0;
const BLOCK: u32 = 0xA1;

/// (id, where its data begins, its length: None when it is not said, a recorder's)
fn element(b: &[u8], at: usize) -> Option<(u32, usize, Option<usize>)> {
    let first = *b.get(at)?;
    let n = first.leading_zeros() as usize + 1;
    if n > 4 {
        return None;
    }
    let id = b.get(at..at + n)?.iter().fold(0u32, |a, x| a << 8 | *x as u32);
    let at = at + n;
    let first = *b.get(at)?;
    let n = first.leading_zeros() as usize + 1;
    if n > 8 {
        return None;
    }
    let all = b.get(at..at + n)?;
    let size = all[1..].iter().fold((first as u64) & (0xff >> n), |a, x| a << 8 | *x as u64);
    let unknown = size == (1u64 << (7 * n)) - 1;
    Some((id, at + n, (!unknown).then_some(size as usize)))
}
fn number(b: &[u8]) -> u64 {
    b.iter().take(8).fold(0, |a, x| a << 8 | *x as u64)
}

impl Fragments {
    /// The pieces that came one after another (the first ones, or after a jump): what sound is in them. `shift`: seconds
    /// the player added to their times.
    pub fn read(&mut self, b: &[u8], shift: f64, out: &mut Vec<(i64, u32, Vec<u8>)>) {
        let (mut at, mut time) = (0usize, 0u64);
        while let Some((id, from, len)) = element(b, at) {
            // (cut short at the end: what there is of it)
            let end = len.map_or(b.len(), |l| from.saturating_add(l).min(b.len()));
            let whole = len.is_some_and(|l| from.saturating_add(l) <= b.len());
            let data = &b[from..end];
            at = match id {
                // gone into
                SEGMENT | CLUSTER | INFO | TRACKS => from,
                _ => end,
            };
            match id {
                UNIT => self.unit = number(data),
                ENTRY => self.entry(data),
                TIME => time = number(data),
                SIMPLE if whole => self.block(data, time, shift, out),
                GROUP => {
                    let mut at = 0;
                    while let Some((id, from, len)) = element(data, at) {
                        let end = from + len.unwrap_or(data.len());
                        if let (BLOCK, Some(x)) = (id, data.get(from..end)) {
                            self.block(x, time, shift, out);
                        }
                        at = end;
                    }
                }
                _ => {}
            }
        }
    }
    fn entry(&mut self, b: &[u8]) {
        let (mut at, mut n, mut opus, mut head, mut delay) = (0, 0, false, None, 0);
        while let Some((id, from, len)) = element(b, at) {
            let end = (from + len.unwrap_or(b.len())).min(b.len());
            let x = &b[from.min(end)..end];
            match id {
                NUMBER => n = number(x),
                CODEC => opus = x.starts_with(b"A_OPUS"),
                PRIVATE => head = Some(x.to_vec()),
                DELAY => delay = number(x),
                _ => {}
            }
            at = end;
        }
        if let (true, Some(h)) = (opus, head.filter(|h| h.len() >= 19 && h.starts_with(b"OpusHead"))) {
            // (a recorder says no delay of its own: the head has it)
            let said = (delay as f64 * 48e-6).round() as i64;
            (self.track, self.delay) = (n, if said > 0 { said } else { u16::from_le_bytes([h[10], h[11]]) as i64 });
            self.head = Some(h);
        }
    }
    fn block(&self, b: &[u8], time: u64, shift: f64, out: &mut Vec<(i64, u32, Vec<u8>)>) {
        let Some(first) = b.first().filter(|_| self.head.is_some()) else { return };
        // the track's number, two bytes of time from the cluster's, one of flags; the packet
        let n = first.leading_zeros() as usize + 1;
        if n > 4 || b.len() < n + 3 {
            return;
        }
        let track = b[1..n].iter().fold((*first as u64) & (0xff >> n), |a, x| a << 8 | *x as u64);
        // (several packets in one block: no player's sound comes so)
        if track != self.track || b[n + 2] & 6 != 0 {
            return;
        }
        let ms = time as i64 + i16::from_be_bytes([b[n], b[n + 1]]) as i64;
        let unit = if self.unit == 0 { 1_000_000 } else { self.unit };
        let packet = &b[n + 3..];
        let long = frames_of(packet);
        if long == 0 {
            return;
        }
        // (a clock of milliseconds, and one that may be half of one off: packets of one length stand a whole number of
        // them from the beginning, which is exact)
        let mut at = ms as f64 * unit as f64 * 48e-6;
        let even = (at / long as f64).round() * long as f64;
        if (at - even).abs() <= 72.0 {
            at = even;
        }
        out.push(((at + shift * 48000.0).round() as i64 - self.delay, long, packet.to_vec()));
    }
}

/// An Opus packet's length in frames at 48,000 a second (RFC 6716, 3.1).
pub fn frames_of(p: &[u8]) -> u32 {
    let Some(&toc) = p.first() else { return 0 };
    let one = match toc >> 3 {
        c @ 0..=11 => [480, 960, 1920, 2880][c as usize & 3],
        c @ 12..=15 => [480, 960][c as usize & 1],
        c => [120, 240, 480, 960][c as usize & 3],
    };
    let n = match toc & 3 {
        0 => 1,
        3 => p.get(1).map_or(0, |b| (b & 63) as u32),
        _ => 2,
    };
    one * n
}

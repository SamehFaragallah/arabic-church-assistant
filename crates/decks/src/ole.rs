//! The kind of file PowerPoint 97 to 2003 wrote (.ppt, .pps, .pot): a small disk of its own inside the file, with a table
//! that says which piece follows which, and streams with names. A presentation behind a password is one too, whatever it
//! is called.
use crate::zip::Source;

pub const MARK: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// Numbers from here on say something else than a piece's place.
const LAST: u32 = 0xFFFF_FFFA;

struct Entry {
    name: String,
    /// 1: a folder, 2: a stream, 5: the top
    kind: u8,
    left: u32,
    right: u32,
    child: u32,
    first: u32,
    size: u64,
}
pub struct Ole {
    src: Source,
    shift: u32,
    table: Vec<u32>,
    small_table: Vec<u32>,
    /// the pieces of the stream that the small streams are in
    small: Vec<u32>,
    limit: u64,
    entries: Vec<Entry>,
}
/// Where a stream's pieces are.
#[derive(Default)]
pub struct Stream {
    pieces: Vec<u32>,
    small: bool,
    pub size: u64,
}

fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn numbers(b: &[u8]) -> Vec<u32> {
    b.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

impl Ole {
    pub fn open(src: Source) -> Option<Ole> {
        let head = src.read(0, 512)?;
        if !head.starts_with(&MARK) {
            return None;
        }
        let shift = u16_at(&head, 30)? as u32;
        if !(9..=12).contains(&shift) {
            return None;
        }
        let mut o = Ole { src, shift, table: Vec::new(), small_table: Vec::new(), small: Vec::new(), limit: u32_at(&head, 56)? as u64, entries: Vec::new() };
        // where the table is: the first 109 of its pieces here, the rest in a chain of its own
        let mut parts = numbers(&head[76..512]);
        let (mut next, most) = (u32_at(&head, 68)?, o.src.len() >> shift);
        let mut seen = 0;
        while next < LAST && seen <= most {
            let mut more = numbers(&o.piece(next)?);
            next = more.pop()?;
            parts.append(&mut more);
            seen += 1;
        }
        for p in parts.into_iter().filter(|p| *p < LAST).take(most as usize + 1) {
            let mut b = o.piece(p).unwrap_or_default();
            // (a piece the disk or a broken file does not give is read as one that leads nowhere)
            b.resize(1 << shift, 0xFF);
            o.table.extend(numbers(&b));
        }
        let list = o.chain(u32_at(&head, 48)?);
        let list = o.join(&list, u64::MAX);
        for e in list.chunks_exact(128) {
            let n = (u16_at(e, 64)? as usize).saturating_sub(2).min(62);
            let name = String::from_utf16_lossy(&e[..n].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
            let size = u32_at(e, 120)? as u64 | if shift > 9 { (u32_at(e, 124)? as u64) << 32 } else { 0 };
            o.entries.push(Entry { name, kind: e[66], left: u32_at(e, 68)?, right: u32_at(e, 72)?, child: u32_at(e, 76)?, first: u32_at(e, 116)?, size });
        }
        let small = o.chain(u32_at(&head, 60)?);
        o.small_table = numbers(&o.join(&small, u64::MAX));
        o.small = o.chain(o.entries.first()?.first);
        Some(o)
    }
    fn piece(&self, n: u32) -> Option<Vec<u8>> {
        let (at, size) = ((n as u64 + 1) << self.shift, 1usize << self.shift);
        // (the last one of a file may be cut short)
        let there = self.src.len().checked_sub(at)?.min(size as u64) as usize;
        let mut b = self.src.read(at, there)?;
        b.resize(size, 0);
        Some(b)
    }
    fn chain(&self, first: u32) -> Vec<u32> {
        follow(first, &self.table)
    }
    fn join(&self, pieces: &[u32], size: u64) -> Vec<u8> {
        let mut out = Vec::new();
        for p in pieces {
            if out.len() as u64 >= size {
                break;
            }
            out.extend(self.piece(*p).unwrap_or_else(|| vec![0; 1 << self.shift]));
        }
        out.truncate(size.min(usize::MAX as u64) as usize);
        out
    }

    /// A stream by its name, in the folder at the top or in one in it.
    pub fn stream(&self, folder: Option<&str>, name: &str) -> Option<Stream> {
        let mut at = self.entries.first()?.child;
        if let Some(f) = folder {
            at = self.find(at, f).filter(|e| e.kind == 1)?.child;
        }
        let e = self.find(at, name).filter(|e| e.kind == 2)?;
        let small = e.size < self.limit;
        let pieces = if small { follow(e.first, &self.small_table) } else { self.chain(e.first) };
        Some(Stream { pieces, small, size: e.size })
    }
    fn find(&self, at: u32, name: &str) -> Option<&Entry> {
        // (each is looked at once: in a broken file they can lead back to each other)
        let (mut left, mut seen) = (vec![at], vec![false; self.entries.len()]);
        while let Some(i) = left.pop() {
            let Some(e) = self.entries.get(i as usize).filter(|_| !std::mem::replace(&mut seen[i as usize], true)) else { continue };
            if e.name.eq_ignore_ascii_case(name) {
                return Some(e);
            }
            left.extend([e.right, e.left]);
        }
        None
    }
    /// A part of a stream; what is missing in a broken file is left out at its end.
    pub fn read(&self, s: &Stream, at: u64, n: usize) -> Vec<u8> {
        let n = n.min(s.size.saturating_sub(at) as usize);
        let size = if s.small { 64 } else { 1u64 << self.shift };
        let mut out = Vec::with_capacity(n.min(1 << 28));
        let mut at = at;
        while out.len() < n {
            let Some(&p) = s.pieces.get((at / size) as usize) else { break };
            let within = at % size;
            // (pieces that lie one behind the other are read at once: a picture is thousands of them)
            let mut run = 1;
            while (run * size - within) < (n - out.len()) as u64 && s.pieces.get((at / size + run) as usize) == Some(&(p + run as u32)) {
                run += 1;
            }
            let take = (run * size - within).min((n - out.len()) as u64);
            let from = if s.small {
                // (inside the stream that holds the small ones: one of its pieces at a time)
                let q = p as u64 * 64 + within;
                let Some(&b) = self.small.get((q >> self.shift) as usize) else { break };
                let in_piece = q & ((1 << self.shift) - 1);
                let take = take.min((1 << self.shift) - in_piece).min(64 - within);
                let Some(b) = self.src.read(((b as u64 + 1) << self.shift) + in_piece, take as usize) else { break };
                out.extend(b);
                at += take;
                continue;
            } else {
                ((p as u64 + 1) << self.shift) + within
            };
            let there = self.src.len().saturating_sub(from).min(take);
            let Some(b) = self.src.read(from, there as usize) else { break };
            out.extend(b);
            if there < take {
                break;
            }
            at += take;
        }
        out
    }
    pub fn all(&self, s: &Stream) -> Vec<u8> {
        self.read(s, 0, s.size.min(1 << 30) as usize)
    }
}
fn follow(first: u32, table: &[u32]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut n = first;
    while n < LAST && (n as usize) < table.len() && out.len() <= table.len() {
        out.push(n);
        n = table[n as usize];
    }
    out
}

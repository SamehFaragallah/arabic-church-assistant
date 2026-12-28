//! Zip files, as far as the program needs them. Read (`Zip`): a .pptx, .odp or .key file and the Sounds tab's own; the list
//! at its end once, each part unpacked when it is needed and not kept. Written (`Writer`): the Sounds tab's Export.
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::sync::Arc;

/// The file: read whole when it is small (the stick it is on can be pulled out then), else kept open and read where
/// needed. Others may change, move and delete it all the same.
#[derive(Clone)]
pub enum Source {
    Whole(Arc<Vec<u8>>),
    Open(Arc<File>, u64),
}
thread_local! {
    /// The disk did not give this thread what it asked for: the stick was pulled out, or it is broken there.
    pub static FAILED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Up to this size it is read whole.
const SMALL: u64 = 24 << 20;

impl Source {
    pub fn open(p: &std::path::Path) -> std::io::Result<Source> {
        let mut f = File::open(p)?;
        let n = f.metadata()?.len();
        if n > SMALL {
            return Ok(Source::Open(Arc::new(f), n));
        }
        let mut b = Vec::with_capacity(n as usize);
        f.read_to_end(&mut b)?;
        Ok(Source::Whole(Arc::new(b)))
    }
    pub fn len(&self) -> u64 {
        match self {
            Source::Whole(b) => b.len() as u64,
            Source::Open(_, n) => *n,
        }
    }
    /// `n` bytes from `at` on; none when the file ends before.
    pub fn read(&self, at: u64, n: usize) -> Option<Vec<u8>> {
        if at.checked_add(n as u64)? > self.len() {
            return None;
        }
        match self {
            Source::Whole(b) => Some(b[at as usize..at as usize + n].to_vec()),
            Source::Open(f, _) => {
                let mut b = vec![0; n];
                if read_at(f, &mut b, at).is_none() {
                    FAILED.set(true);
                    return None;
                }
                Some(b)
            }
        }
    }
    /// The same without a copy where there is one in memory already.
    pub fn with<R>(&self, at: u64, n: usize, f: impl FnOnce(&[u8]) -> R) -> Option<R> {
        match self {
            Source::Whole(b) => Some(f(b.get(usize::try_from(at).ok()?..usize::try_from(at).ok()?.checked_add(n)?)?)),
            Source::Open(..) => Some(f(&self.read(at, n)?)),
        }
    }
}
#[cfg(windows)]
fn read_at(f: &File, b: &mut [u8], at: u64) -> Option<()> {
    use std::os::windows::fs::FileExt;
    let mut done = 0;
    while done < b.len() {
        match f.seek_read(&mut b[done..], at + done as u64) {
            Ok(n) if n > 0 => done += n,
            _ => return None,
        }
    }
    Some(())
}
#[cfg(unix)]
fn read_at(f: &File, b: &mut [u8], at: u64) -> Option<()> {
    use std::os::unix::fs::FileExt;
    f.read_exact_at(b, at).ok()
}

struct Part {
    name: Box<str>,
    /// where its own small header is
    at: u64,
    packed: u64,
    size: u64,
    sum: u32,
    how: u16,
}
pub struct Zip {
    src: Source,
    parts: Vec<Part>,
    /// (names are the same whatever their capitals)
    by_name: HashMap<Box<str>, usize>,
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
fn u64_at(b: &[u8], i: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(i..i + 8)?.try_into().ok()?))
}

impl Zip {
    pub fn open(src: Source) -> Option<Zip> {
        // the end of the file: a mark, then where the list is (a remark of up to 64 KB can follow it)
        let tail = (src.len().min(66_000)) as usize;
        let from = src.len() - tail as u64;
        let end = src.read(from, tail)?;
        let e = (0..end.len().saturating_sub(21)).rev().find(|&i| end[i..].starts_with(b"PK\x05\x06"))?;
        let (mut count, mut size, mut at) = (u16_at(&end, e + 10)? as u64, u32_at(&end, e + 12)? as u64, u32_at(&end, e + 16)? as u64);
        // (a file of more than 4 GB or 65,535 parts has the numbers in another place)
        if (count == 0xFFFF || size == 0xFFFF_FFFF || at == 0xFFFF_FFFF) && e >= 20 && end[e - 20..].starts_with(b"PK\x06\x07") {
            let z = src.read(u64_at(&end, e - 20 + 8)?, 56)?;
            if z.starts_with(b"PK\x06\x06") {
                (count, size, at) = (u64_at(&z, 32)?, u64_at(&z, 40)?, u64_at(&z, 48)?);
            }
        }
        // (something before the zip, as some programs put there: the list ends where its end mark begins)
        let shift = (from + e as u64).checked_sub(at.checked_add(size)?).filter(|&s| s > 0 && s < 1 << 20 && count != 0xFFFF).unwrap_or(0);
        let shift = if src.read(at, 4).is_some_and(|b| b == b"PK\x01\x02") { 0 } else { shift };
        let list = src.read(at + shift, usize::try_from(size).ok()?)?;
        let mut parts = Vec::with_capacity(count.min(100_000) as usize);
        let mut i = 0;
        while parts.len() < count as usize && list.get(i..i + 4) == Some(b"PK\x01\x02") {
            let (how, sum, mut packed, mut size) = (u16_at(&list, i + 10)?, u32_at(&list, i + 16)?, u32_at(&list, i + 20)? as u64, u32_at(&list, i + 24)? as u64);
            let (n, x, c) = (u16_at(&list, i + 28)? as usize, u16_at(&list, i + 30)? as usize, u16_at(&list, i + 32)? as usize);
            let mut at = u32_at(&list, i + 42)? as u64;
            let name = String::from_utf8_lossy(list.get(i + 46..i + 46 + n)?).replace('\\', "/");
            let extra = list.get(i + 46 + n..i + 46 + n + x)?;
            let mut j = 0;
            while let (Some(id), Some(len)) = (u16_at(extra, j), u16_at(extra, j + 2)) {
                if id == 1 {
                    let mut k = j + 4;
                    for v in [&mut size, &mut packed, &mut at] {
                        if *v == 0xFFFF_FFFF {
                            *v = u64_at(extra, k)?;
                            k += 8;
                        }
                    }
                }
                j += 4 + len as usize;
            }
            parts.push(Part { name: name.trim_start_matches('/').into(), at: at + shift, packed, size, sum, how });
            i += 46 + n + x + c;
        }
        let by_name = parts.iter().enumerate().map(|(i, p)| (p.name.to_lowercase().into(), i)).collect();
        Some(Zip { src, parts, by_name })
    }

    /// Which part this is, by its whole path in the file ("ppt/slides/slide1.xml").
    pub fn find(&self, name: &str) -> Option<usize> {
        self.by_name.get(name).or_else(|| self.by_name.get(name.to_lowercase().as_str())).copied()
    }
    pub fn name(&self, i: usize) -> &str {
        self.parts.get(i).map_or("", |p| &p.name)
    }
    pub fn len(&self) -> usize {
        self.parts.len()
    }
    pub fn size(&self, i: usize) -> u64 {
        self.parts.get(i).map_or(0, |p| p.size)
    }
    /// The sum of a part's bytes (`sum_of`): with its size it says which file it is.
    pub fn sum(&self, i: usize) -> u32 {
        self.parts.get(i).map_or(0, |p| p.sum)
    }
    /// where a part's own bytes are
    fn place(&self, p: &Part) -> Option<u64> {
        let head = self.src.read(p.at, 30)?;
        head.starts_with(b"PK\x03\x04").then_some(())?;
        Some(p.at + 30 + u16_at(&head, 26)? as u64 + u16_at(&head, 28)? as u64)
    }
    /// A part written out piece by piece (however long, little of it is in memory). An error of the kind `InvalidData`:
    /// it is not what it was when it was put in.
    pub fn copy(&self, i: usize, to: &mut impl Write) -> io::Result<()> {
        let bad = || io::Error::from(ErrorKind::InvalidData);
        let p = self.parts.get(i).ok_or_else(bad)?;
        let from = On { src: &self.src, at: self.place(p).ok_or_else(bad)?, left: p.packed };
        let mut from: Box<dyn Read + '_> = match p.how {
            0 => Box::new(from),
            8 => Box::new(flate2::read::DeflateDecoder::new(from)),
            _ => return Err(bad()),
        };
        if pass_on(&mut from, to, p.size)? != (p.size, p.sum) { Err(bad()) } else { Ok(()) }
    }

    /// A part's bytes, unpacked.
    pub fn read(&self, i: usize) -> Option<Vec<u8>> {
        let p = self.parts.get(i)?;
        let at = self.place(p)?;
        let packed = usize::try_from(p.packed).ok()?;
        match p.how {
            0 => self.src.read(at, packed),
            8 => self
                .src
                .with(at, packed, |b| {
                    // (the size it says is not believed: nothing packs to less than a thousandth)
                    let most = (p.size as usize).min(packed.saturating_mul(1032).saturating_add(64));
                    let mut out = Vec::with_capacity(most);
                    flate2::read::DeflateDecoder::new(b).take(1 << 30).read_to_end(&mut out).ok().map(|_| out)
                })
                .flatten(),
            _ => None,
        }
    }
    /// A part that is text (XML), whatever its letters are kept as.
    pub fn text(&self, i: usize) -> Option<String> {
        let b = self.read(i)?;
        let wide = |le: bool| char::decode_utf16(b[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })).map(|c| c.unwrap_or('\u{fffd}')).collect();
        Some(match b.get(..2) {
            Some([0xFF, 0xFE]) => wide(true),
            Some([0xFE, 0xFF]) => wide(false),
            _ => String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()),
        })
    }
}

/// The file read on from a place in it.
struct On<'a> {
    src: &'a Source,
    at: u64,
    left: u64,
}
impl Read for On<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = b.len().min(self.left.min(PIECE as u64) as usize);
        let x = self.src.read(self.at, n).ok_or(ErrorKind::UnexpectedEof)?;
        b[..n].copy_from_slice(&x);
        (self.at, self.left) = (self.at + n as u64, self.left - n as u64);
        Ok(n)
    }
}
const PIECE: usize = 1 << 16;
/// All of `from` (little more than `most` of it: what is damaged can be endless) into `to`: how much it was, and its sum.
fn pass_on(from: &mut dyn Read, to: &mut dyn Write, most: u64) -> io::Result<(u64, u32)> {
    let (mut b, mut n, mut sum) = (vec![0; PIECE], 0, flate2::Crc::new());
    while n <= most {
        let k = from.read(&mut b)?;
        if k == 0 {
            break;
        }
        to.write_all(&b[..k])?;
        sum.update(&b[..k]);
        n += k as u64;
    }
    Ok((n, sum.sum()))
}
/// A file's size and the sum of its bytes, as a zip file holds them.
pub fn sum_of(p: &std::path::Path) -> io::Result<(u64, u32)> {
    pass_on(&mut File::open(p)?, &mut io::sink(), u64::MAX)
}

/// A zip file being written: its parts as they are (sounds do not get smaller), each copied piece by piece.
pub struct Writer<W: Write + Seek> {
    to: W,
    /// the list that goes to the end, how many it has, where the next part goes
    list: Vec<u8>,
    count: u16,
    at: u32,
    when: [u16; 2],
}
impl<W: Write + Seek> Writer<W> {
    /// `when`: year, month, day, hour, minute, second (what an unpacked part says of its age).
    pub fn new(to: W, [y, mo, d, h, mi, s]: [u32; 6]) -> Writer<W> {
        let when = [h << 11 | mi << 5 | s / 2, y.saturating_sub(1980) << 9 | mo << 5 | d].map(|x| x as u16);
        Writer { to, list: vec![], count: 0, at: 0, when }
    }
    /// An error of the kind `FileTooLarge`: over 4 GB together.
    pub fn add(&mut self, name: &str, from: &mut dyn Read) -> io::Result<()> {
        // (2.0 is enough to unpack it; the name is UTF-8; as it is)
        let head = |size: u32, sum: u32| -> Vec<u8> {
            let two = [20, 0x0800, 0, self.when[0], self.when[1]].map(u16::to_le_bytes);
            let four = [sum, size, size].map(u32::to_le_bytes);
            [two.as_flattened(), four.as_flattened(), &(name.len() as u16).to_le_bytes(), &[0, 0]].concat()
        };
        self.to.write_all(b"PK\x03\x04")?;
        self.to.write_all(&head(0, 0))?;
        self.to.write_all(name.as_bytes())?;
        let room = (u32::MAX - self.at) as u64;
        let (size, sum) = pass_on(from, &mut self.to, room)?;
        let end = self.at as u64 + 30 + name.len() as u64 + size;
        // (the list at the end has its room too)
        if end + (self.list.len() + 200) as u64 >= u32::MAX as u64 {
            return Err(ErrorKind::FileTooLarge.into());
        }
        // (its size and its sum are known only now)
        let head = head(size as u32, sum);
        self.to.seek(SeekFrom::Start(self.at as u64 + 4))?;
        self.to.write_all(&head)?;
        self.to.seek(SeekFrom::Start(end))?;
        self.list.extend(b"PK\x01\x02\x14\0");
        self.list.extend(&head);
        self.list.extend([0; 10]);
        self.list.extend(self.at.to_le_bytes());
        self.list.extend(name.as_bytes());
        (self.count, self.at) = (self.count.checked_add(1).ok_or(ErrorKind::FileTooLarge)?, end as u32);
        Ok(())
    }
    /// The list and its end mark: only then is it a zip file.
    pub fn finish(mut self) -> io::Result<W> {
        self.to.write_all(&self.list)?;
        self.to.write_all(b"PK\x05\x06\0\0\0\0")?;
        self.to.write_all([self.count, self.count].map(u16::to_le_bytes).as_flattened())?;
        self.to.write_all([self.list.len() as u32, self.at].map(u32::to_le_bytes).as_flattened())?;
        self.to.write_all(&[0, 0])?;
        self.to.flush()?;
        Ok(self.to)
    }
}

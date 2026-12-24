//! `GET /display/picture`: the program's display as it is, picture after picture, for a page that shows it on a TV
//! (web/display.html with ?cast=1 while a video plays; aca_shell::tv says why). Each picture: its length (4 bytes), then a
//! JPEG; a length of 0: nothing changed. Taken only while a page asks, 20 a second at most and in at most half of the time of
//! one core; 409 while the display is not open.
use aca_host::{Body, Module, Request, Response};
use aca_shell::tv;
use std::io::{self, Read};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const EACH: Duration = Duration::from_millis(50);
const QUALITY: u8 = 80;
/// pictures wider than this are halved
const WIDEST: u32 = 1920;

#[derive(Default)]
struct State {
    /// how many were made, and the newest (None: the display is gone)
    n: u64,
    jpeg: Option<Arc<Vec<u8>>>,
    pages: usize,
    busy: bool,
}
#[derive(Default)]
struct Shared {
    st: Mutex<State>,
    new: Condvar,
}
impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
}
#[derive(Default)]
pub struct Tv(Arc<Shared>);

impl Module for Tv {
    fn name(&self) -> &'static str {
        "tv"
    }
    fn handle(&self, req: &Request) -> Option<Response> {
        if req.path != "/display/picture" || req.method != "GET" {
            return None;
        }
        if req.outside || tv::display().is_none() {
            return Some(Response::error(409, "The display is not open on this PC."));
        }
        let headers = vec![("Content-Type".into(), "application/octet-stream".into()), ("Cache-Control".into(), "no-store".into())];
        Some(Response { status: 200, headers, body: Body::Stream(Box::new(Pictures::of(self.0.clone()))) })
    }
}

/// What one page reads.
struct Pictures {
    s: Arc<Shared>,
    last: u64,
    buf: Vec<u8>,
    pos: usize,
}
impl Pictures {
    fn of(s: Arc<Shared>) -> Pictures {
        let mut st = s.lock();
        st.pages += 1;
        let last = st.n;
        if !std::mem::replace(&mut st.busy, true) {
            let me = s.clone();
            let on = std::thread::Builder::new().name("aca-tv".into()).spawn(move || work(&me)).is_ok();
            st.busy = on;
        } else {
            // (one that comes later has the newest at once)
            st.n += 1;
            s.new.notify_all();
        }
        drop(st);
        Pictures { s, last, buf: vec![], pos: 0 }
    }
}
impl Drop for Pictures {
    fn drop(&mut self) {
        self.s.lock().pages -= 1;
    }
}
impl Read for Pictures {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos == self.buf.len() {
            let mut st = self.s.lock();
            if st.n == self.last {
                st = self.s.new.wait_timeout(st, Duration::from_secs(1)).unwrap_or_else(|e| e.into_inner()).0;
            }
            self.pos = 0;
            self.buf.clear();
            if st.n == self.last {
                // (nothing changed, or nobody makes them any more: then it ends)
                if !st.busy {
                    return Ok(0);
                }
                self.buf.extend_from_slice(&[0; 4]);
            } else {
                self.last = st.n;
                let Some(j) = st.jpeg.clone() else {
                    if st.busy {
                        self.buf.extend_from_slice(&[0; 4]);
                        drop(st);
                        return self.read(out);
                    }
                    return Ok(0);
                };
                drop(st);
                self.buf.extend_from_slice(&(j.len() as u32).to_le_bytes());
                self.buf.extend_from_slice(&j);
            }
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

fn work(s: &Shared) {
    let (mut grab, mut was, mut half) = (tv::Grab::default(), Vec::new(), Vec::new());
    loop {
        let t = Instant::now();
        let took = tv::display().and_then(|h| grab.take(h));
        let gone = took.is_none();
        let made = took.and_then(|(w, h, px)| {
            // (a still picture is not made again)
            if was == px {
                return None;
            }
            was.clear();
            was.extend_from_slice(px);
            jpeg(w, h, px, &mut half)
        });
        {
            let mut st = s.lock();
            if gone || st.pages == 0 {
                (st.busy, st.jpeg) = (false, None);
                st.n += 1;
                s.new.notify_all();
                return;
            }
            if let Some(j) = made {
                st.jpeg = Some(Arc::new(j));
                st.n += 1;
                s.new.notify_all();
            }
        }
        let took = t.elapsed();
        std::thread::sleep(EACH.saturating_sub(took).max(took));
    }
}

/// BGRX as a JPEG, a very wide one at half its size
fn jpeg(w: u32, h: u32, px: &[u8], half: &mut Vec<u8>) -> Option<Vec<u8>> {
    let (w, h, px) = if w > WIDEST {
        let (hw, hh, row) = (w / 2, h / 2, w as usize * 4);
        half.clear();
        for y in 0..hh as usize {
            let (a, b) = (&px[2 * y * row..][..row], &px[(2 * y + 1) * row..][..row]);
            for (a, b) in a.chunks_exact(8).zip(b.chunks_exact(8)) {
                half.extend((0..4).map(|i| ((a[i] as u16 + a[i + 4] as u16 + b[i] as u16 + b[i + 4] as u16 + 2) / 4) as u8));
            }
        }
        (hw, hh, half.as_slice())
    } else {
        (w, h, px)
    };
    let mut out = Vec::with_capacity(200_000);
    jpeg_encoder::Encoder::new(&mut out, QUALITY).encode(px, w.try_into().ok()?, h.try_into().ok()?, jpeg_encoder::ColorType::Bgra).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_picture_and_a_wide_one() {
        let px: Vec<u8> = (0..4000 * 20).flat_map(|i| if i % 4000 < 2000 { [10, 200, 30, 255] } else { [220, 40, 60, 255] }).collect();
        let j = jpeg(4000, 20, &px, &mut vec![]).expect("a jpeg");
        assert_eq!(&j[..2], [0xff, 0xd8]);
        // (its size is in the frame's head: height, width)
        let at = j.windows(2).position(|w| w == [0xff, 0xc0]).expect("its frame");
        assert_eq!((u16::from_be_bytes([j[at + 5], j[at + 6]]), u16::from_be_bytes([j[at + 7], j[at + 8]])), (10, 2000));
    }
    #[test]
    fn no_display_no_picture() {
        let t = Tv::default();
        let q = |path: &str| Request { method: "GET".into(), path: path.into(), query: vec![], headers: vec![], body: vec![], remote: "127.0.0.1".into(), outside: false };
        assert_eq!(t.handle(&q("/display/picture")).map(|r| r.status), Some(409));
        assert!(t.handle(&q("/display")).is_none());
        // (a page that asked while it was open: its end comes)
        let mut p = Pictures::of(t.0.clone());
        let (mut all, since) = (vec![], Instant::now());
        p.read_to_end(&mut all).expect("read");
        assert!(all.is_empty() && since.elapsed() < Duration::from_secs(3), "{all:?}");
    }
}

//! A phone as this program's microphone (26 Dec 2026, the user: "Scan this QR code to use your phone's microphone. This should
//! take them to a unique dashboard where they can stream their microphone live to the program and it uses that. The QR code
//! should be using cloudflared tunnel"). Its page (web/mic.html) comes through the temporary tunnel, with a code of its own,
//! and opens one connection (a WebSocket, `/api/mic/live`) that takes sound and nothing else.
//!
//! One phone at a time: another takes over once the first was stopped, or gone for 10 seconds. While a phone is there the
//! program listens to it (`State::phone_in`, the engine's input `phone`), whatever input is chosen in the settings; when it is
//! stopped, or gone, to this computer's own again, if it has one.
use crate::{Server, State, js, lk};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::{Message, WebSocket};

/// a phone nothing came from for this long is gone
const GONE: Duration = Duration::from_secs(10);
/// its page is told something at least this often (it tries another connection after 6 s without a word)
const ANSWER: Duration = Duration::from_secs(2);
/// the most a message may hold; and a piece of sound (two seconds; the page sends 100 ms)
const MESSAGE: usize = 256 * 1024;
const PIECE: usize = 16 + 800 * sound::BYTES;

/// The sound as it is sent, 45 MB an hour (as it is it would be 115): blocks of 40 samples, each sample guessed from the two
/// before it, and what is left written in 6 bits, in the smallest step that holds the block's largest. A piece begins with
/// where it is (samples of the phone's sound), the phone's clock when it was cut (ms) and the two samples before it, so that
/// a lost piece spoils no other. (26 Dec 2026, the words of the speech model over 27 minutes of songs, sermon and Bible, six
/// times each: wrong as often as with the sound itself. The usual ADPCM of 4 to 8 bits cost it one word in a hundred, all in the
/// songs: its steps grow too slowly for a sudden sound.)
pub mod sound {
    /// how a sample is guessed from the last one and the one before (64ths)
    const GUESS: [(i32, i32); 4] = [(0, 0), (60, 0), (115, -52), (98, -55)];
    const BLOCK: usize = 40;
    pub(super) const BYTES: usize = 1 + BLOCK * 6 / 8;

    #[derive(Debug, Clone, PartialEq)]
    pub struct Piece {
        pub at: u32,
        pub ms: f64,
        pub pcm: Vec<i16>,
    }
    /// one sample on: `c` steps of 2^shift from what was guessed
    fn next(last: &mut (i32, i32), (a, b): (i32, i32), shift: u32, c: i32) -> i32 {
        let v = (((last.0 * a + last.1 * b) >> 6) + (c << shift)).clamp(-32768, 32767);
        *last = (v, last.0);
        v
    }
    /// None: not a piece of sound
    pub fn read(b: &[u8]) -> Option<Piece> {
        let (head, blocks) = (b.get(..16)?, &b[16..]);
        let ms = f64::from_le_bytes(head[4..12].try_into().ok()?);
        let two = |i: usize| i16::from_le_bytes([head[i], head[i + 1]]) as i32;
        let (at, mut last) = (u32::from_le_bytes(head[..4].try_into().ok()?), (two(12), two(14)));
        if !ms.is_finite() || blocks.is_empty() || blocks.len() % BYTES != 0 || blocks.chunks(BYTES).any(|b| b[0] > 0x3f || b[0] & 15 > 12) {
            return None;
        }
        let mut pcm = Vec::with_capacity(blocks.len() / BYTES * BLOCK);
        for b in blocks.chunks(BYTES) {
            let (guess, shift) = (GUESS[(b[0] >> 4) as usize], (b[0] & 15) as u32);
            for t in b[1..].chunks(3) {
                let four = u32::from_le_bytes([t[0], t[1], t[2], 0]);
                for i in 0..4 {
                    // (6 bits with their sign)
                    let c = ((four >> (6 * i)) << 26) as i32 >> 26;
                    pcm.push(next(&mut last, guess, shift, c) as i16);
                }
            }
        }
        Some(Piece { at, ms, pcm })
    }
    /// As the page makes them, in JavaScript (for tests). Whole blocks only.
    #[derive(Default)]
    pub struct Writer {
        last: (i32, i32),
        at: u32,
    }
    impl Writer {
        pub fn write(&mut self, pcm: &[i16], ms: f64) -> Vec<u8> {
            let mut b: Vec<u8> = [&self.at.to_le_bytes()[..], &ms.to_le_bytes(), &(self.last.0 as i16).to_le_bytes(), &(self.last.1 as i16).to_le_bytes()].concat();
            for x in pcm.chunks_exact(BLOCK) {
                let mut best: Option<(i64, (i32, i32), u8, Vec<i32>)> = None;
                for (g, guess) in GUESS.iter().enumerate() {
                    for shift in 0..=12u32 {
                        let (mut last, mut off, mut codes) = (self.last, 0i64, Vec::with_capacity(BLOCK));
                        for x in x {
                            let w = (last.0 * guess.0 + last.1 * guess.1) >> 6;
                            let c = (*x as i32 - w + ((1 << shift) >> 1)) >> shift;
                            if !(-32..32).contains(&c) {
                                break;
                            }
                            off += ((next(&mut last, *guess, shift, c) - *x as i32) as i64).pow(2);
                            codes.push(c);
                        }
                        if codes.len() == BLOCK {
                            if best.as_ref().is_none_or(|b| off < b.0) {
                                best = Some((off, last, (g as u8) << 4 | shift as u8, codes));
                            }
                            break;
                        }
                    }
                }
                // (always one: with no guess at all, the largest step holds everything)
                let Some((_, last, head, codes)) = best else { continue };
                self.last = last;
                b.push(head);
                for f in codes.chunks(4) {
                    let four = f.iter().enumerate().fold(0u32, |a, (i, c)| a | (*c as u32 & 63) << (6 * i));
                    b.extend(&four.to_le_bytes()[..3]);
                }
            }
            self.at = self.at.wrapping_add(pcm.len() as u32);
            b
        }
    }
}

/// How late a piece came: its phone's clock against this one, by the quickest piece of the last half minute.
#[derive(Default)]
struct Clock(VecDeque<(f64, f64)>);
impl Clock {
    fn late(&mut self, now: f64, sent: f64) -> f64 {
        let d = now - sent;
        while self.0.back().is_some_and(|l| l.1 >= d) {
            self.0.pop_back();
        }
        self.0.push_back((now, d));
        while self.0.front().is_some_and(|l| l.0 < now - 30.0) {
            self.0.pop_front();
        }
        self.0.front().map_or(0.0, |l| (d - l.1).clamp(0.0, 30.0))
    }
}

struct Phone {
    /// which phone (a number its page keeps), and which opening of its page: the sound's places are counted from that
    by: String,
    page: String,
    /// its connection (0: none now)
    conn: u64,
    last: Instant,
    /// where its next piece should begin, and the phone's clock at the end of the last one (ms)
    next: Option<u32>,
    ms: f64,
    clock: Clock,
    /// until its first piece: when the one before it (another phone, or its page before it was opened again) was heard last
    before: Option<Instant>,
    /// its page says that the phone gives it nothing but silence; true: with its screen off
    muted: Option<bool>,
}

/// (never locked while the state is asked for: the state first, then this)
#[derive(Default)]
pub(crate) struct Mic {
    phone: Option<Phone>,
    conns: u64,
    /// listening was off until the phone began: it ends with it
    began: bool,
    /// the words understood last, for the phone's page, and how often they changed
    said: (u64, String),
}

fn query(url: &str, k: &str) -> String {
    let q = url.split_once('?').map_or("", |q| q.1);
    // (its codes and numbers: letters and digits, - and _)
    let v = q.split('&').filter_map(|p| p.split_once('=')).find(|(n, _)| *n == k).map_or("", |p| p.1);
    v.chars().filter(|c| c.is_ascii_alphanumeric() || "-_".contains(*c)).take(64).collect()
}

/// Whether a request wants to go on as something else than HTTP.
pub(crate) fn upgrade(rq: &tiny_http::Request) -> bool {
    rq.headers().iter().any(|h| h.field.equiv("Connection") && h.value.as_str().to_ascii_lowercase().contains("upgrade"))
}

/// A phone's connection, until it ends: on the tunnel's own server, with the microphone's code; any other is refused.
pub(crate) fn connection(s: &Server, rq: tiny_http::Request) {
    let header = |k: &'static str| rq.headers().iter().find(|h| h.field.equiv(k)).map(|h| h.value.as_str().to_string());
    let (url, key) = (rq.url().to_string(), header("Sec-WebSocket-Key"));
    let status = if url.split('?').next() != Some("/api/mic/live") {
        404
    } else if !s.parts().tunnel.is_mic_code(&query(&url, "c")) {
        403
    } else if key.is_none() || !header("Upgrade").is_some_and(|u| u.eq_ignore_ascii_case("websocket")) {
        400
    } else {
        101
    };
    let accept = tungstenite::handshake::derive_accept_key(key.unwrap_or_default().as_bytes());
    let Some(accept) = tiny_http::Header::from_bytes("Sec-WebSocket-Accept", accept).ok().filter(|_| status == 101) else {
        let _ = rq.respond(tiny_http::Response::empty(status));
        return;
    };
    let line = rq.upgrade("websocket", tiny_http::Response::empty(101).with_header(accept));
    let set = WebSocketConfig::default().max_message_size(Some(MESSAGE)).max_frame_size(Some(MESSAGE)).read_buffer_size(16 * 1024).write_buffer_size(0);
    let mut ws = WebSocket::from_raw_socket(line, Role::Server, Some(set));
    let last = match s.mic_open(&query(&url, "by"), &query(&url, "page")) {
        Some((conn, next)) => {
            let last = if ws.send(Message::text(json!({ "on": true, "next": next }).to_string())).is_ok() { s.mic_listen(conn, &mut ws) } else { None };
            s.mic_left(conn);
            last
        }
        None => Some(json!({ "busy": true })),
    };
    if let Some(v) = last {
        let _ = ws.send(Message::text(v.to_string()));
    }
    // (what was said last is read before the connection goes)
    if ws.close(None).and_then(|_| ws.flush()).is_ok() {
        while ws.read().is_ok() {}
    }
}

impl Server {
    /// The phone's sound taken, until it stops. What it is told last, if there is anything to say.
    fn mic_listen<S: std::io::Read + std::io::Write>(&self, conn: u64, ws: &mut WebSocket<S>) -> Option<Value> {
        // (what was said before this page opened is not its own)
        let (mut said, mut state, mut told) = (lk(&self.mic).said.0, String::new(), Instant::now());
        loop {
            match ws.read() {
                Ok(Message::Binary(b)) => {
                    if self.stopping() {
                        lk(&self.mic).phone = None;
                        return Some(json!({ "closed": true }));
                    }
                    if let Err(last) = self.mic_piece(conn, &b) {
                        return last;
                    }
                }
                Ok(Message::Text(t)) if t.as_str() == "stop" => {
                    self.mic_stop(conn);
                    return None;
                }
                Ok(Message::Text(t)) => self.mic_muted(conn, t.as_str()),
                Ok(Message::Close(_)) | Err(_) => return None,
                Ok(_) => {}
            }
            let mut tell = vec![];
            let (now, words) = lk(&self.mic).said.clone();
            if now != said {
                said = now;
                tell.push(json!({ "said": words }));
            }
            let now = js::string(self.speech_engine().status().get("state"));
            if now != state {
                state = now;
                tell.push(json!({ "state": state }));
            }
            // (its sound arrives: a connection can be dead without a word, as when a phone goes from Wi-Fi to mobile data)
            if tell.is_empty() && told.elapsed() >= ANSWER {
                tell.push(json!({ "here": true }));
            }
            for v in tell {
                told = Instant::now();
                ws.send(Message::text(v.to_string())).ok()?;
            }
        }
    }

    /// A phone's page began: its connection's number, and where in its sound to go on from (one that came back). None: another
    /// phone is the microphone.
    fn mic_open(&self, by: &str, page: &str) -> Option<(u64, Option<u32>)> {
        let here = lk(&self.st).phone_in;
        let (conn, next, same) = {
            let mut m = lk(&self.mic);
            let same = m.phone.as_ref().is_some_and(|p| p.by == by && !by.is_empty());
            if !same && m.phone.as_ref().is_some_and(|p| p.last.elapsed() < GONE) {
                return None;
            }
            m.conns += 1;
            let conn = m.conns;
            match m.phone.as_mut().filter(|p| same && p.page == page) {
                Some(p) => (p.conn, p.last) = (conn, Instant::now()),
                None => {
                    let before = m.phone.as_ref().filter(|_| here).map(|p| p.last);
                    m.phone = Some(Phone { by: by.into(), page: page.into(), conn, last: Instant::now(), next: None, ms: f64::MAX, clock: Clock::default(), before, muted: None });
                }
            }
            (conn, m.phone.as_ref().and_then(|p| p.next), same)
        };
        if !same || !here {
            self.mic_begins();
        }
        self.mic_there(true);
        // whether it is still there, for as long as this is its last connection
        let me = self.me.clone();
        let _ = std::thread::Builder::new().name("aca-phone-mic".into()).spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let Some(s) = me.upgrade().filter(|s| !s.stopping()) else { return };
                let gone = {
                    let m = lk(&s.mic);
                    let Some(p) = m.phone.as_ref().filter(|_| m.conns == conn) else { return };
                    p.last.elapsed() >= GONE
                };
                if gone {
                    return s.mic_gone();
                }
            }
        });
        Some((conn, next))
    }

    /// The program listens to the phone, at once: also when it was not listening.
    fn mic_begins(&self) {
        let sp = self.speech_engine().clone();
        self.log_line("speech", "A phone is the microphone now");
        {
            let mut st = lk(&self.st);
            st.phone_in = true;
            self.clear_notice_in(&mut st, "phoneGone");
            if js::string(sp.input().get("kind")) == "file" {
                sp.file_control("stop", None);
            }
            sp.set_input(Self::live_input(&st));
        }
        if !sp.listening() {
            lk(&self.mic).began = true;
            self.set_listening(true, "a phone's microphone");
        }
    }

    /// One message. Err: its connection ends, with what its phone is told last.
    fn mic_piece(&self, conn: u64, b: &[u8]) -> Result<(), Option<Value>> {
        let (piece, late, lost) = {
            let mut m = lk(&self.mic);
            // (another input was chosen on the computer, or another phone is the microphone now)
            let Some(p) = m.phone.as_mut().filter(|p| p.conn == conn) else { return Err(Some(json!({ "off": true }))) };
            // (it was gone, in a call, and speaks again: its page opens another connection by itself, and with that it begins anew)
            if p.last.elapsed() >= GONE {
                return Err(None);
            }
            let Some(mut piece) = Some(b).filter(|b| b.len() <= PIECE).and_then(sound::read) else { return Ok(()) };
            p.last = Instant::now();
            let late = p.clock.late(crate::disk::now_ms() as f64 / 1000.0, piece.ms / 1000.0);
            // (its place against the one expected: some were lost before it, or it was here already)
            let (from, end) = (p.next.unwrap_or(piece.at), piece.at.wrapping_add(piece.pcm.len() as u32));
            let on = piece.at.wrapping_sub(from) as i32;
            // (a call, another app: the phone heard nothing for a while, which its count does not show)
            let deaf = (piece.ms - p.ms) * 16.0 - piece.pcm.len() as f64 - on.max(0) as f64;
            let deaf = if deaf > 3.0 * 16_000.0 { deaf as usize } else { 0 };
            let before = p.before.take().map_or(0, |t| (t.elapsed().as_secs_f64() * 16_000.0) as usize);
            p.ms = piece.ms;
            piece.pcm.drain(..(on.min(0).unsigned_abs() as usize).min(piece.pcm.len()));
            if end.wrapping_sub(from) as i32 > 0 {
                p.next = Some(end);
            }
            (piece, late, before + deaf + on.max(0) as usize)
        };
        if !piece.pcm.is_empty() {
            self.speech_engine().phone_sound(&piece.pcm, late, lost);
        }
        Ok(())
    }

    /// `{ muted, off }`: the phone gives its page nothing but silence, with its screen off or on, or gives it sound again (26 Dec
    /// 2026: an Android phone mutes a page's microphone the moment its screen goes off; the engine says so only 20 s later).
    fn mic_muted(&self, conn: u64, said: &str) {
        let Some(v) = serde_json::from_str::<Value>(said).ok().filter(|v| v.get("muted").is_some()) else { return };
        let muted = js::truthy(v.get("muted")).then(|| js::truthy(v.get("off")));
        match lk(&self.mic).phone.as_mut().filter(|p| p.conn == conn && p.muted != muted) {
            Some(p) => p.muted = muted,
            None => return,
        }
        let what = match muted {
            Some(true) => "The phone's screen went off, and its microphone with it",
            Some(false) => "The phone's microphone gives no sound",
            None => "The phone's microphone gives sound again",
        };
        self.log_line("speech", what);
        self.broadcast("mic", &json!({ "phone": true, "muted": muted.is_some(), "off": muted == Some(true) }));
    }

    /// Stop was pressed on the phone.
    fn mic_stop(&self, conn: u64) {
        let began = {
            let mut m = lk(&self.mic);
            if m.phone.as_ref().is_none_or(|p| p.conn != conn) {
                return;
            }
            m.phone = None;
            std::mem::take(&mut m.began)
        };
        self.log_line("speech", "The phone's microphone was stopped on the phone");
        self.mic_there(false);
        if began && self.speech_engine().listening() {
            self.set_listening(false, "the phone stopped");
        }
        self.mic_own_input();
    }
    /// Its connection ended: it has 10 seconds to come back, then another may take over.
    fn mic_left(&self, conn: u64) {
        if let Some(p) = lk(&self.mic).phone.as_mut().filter(|p| p.conn == conn) {
            p.conn = 0;
        }
    }
    /// Nothing from it for 10 seconds: this computer's own input until it is back, if there is one.
    fn mic_gone(&self) {
        self.log_line("speech", "Nothing from the phone that is the microphone for 10 s");
        self.mic_there(false);
        if self.mic_own_input() {
            self.notice_with("phoneGone", "The phone does not answer: this computer's own input is used until it is back.", None, 0);
        }
    }
    /// The consoles are told: a phone is the microphone, or not any more
    fn mic_there(&self, there: bool) {
        self.broadcast("mic", &json!({ "phone": there }));
    }
    /// Back to the input in the settings. false: there is none (no microphone at all), and the phone is waited for.
    fn mic_own_input(&self) -> bool {
        let sp = self.speech_engine().clone();
        let mics = sp.devices().get("mics").and_then(Value::as_array).is_some_and(|m| !m.is_empty());
        let mut st = lk(&self.st);
        if !st.phone_in || !(mics || st.settings.str("inputKind") == "loopback") {
            return false;
        }
        st.phone_in = false;
        if js::string(sp.input().get("kind")) == "phone" {
            sp.set_input(Self::live_input(&st));
        }
        true
    }
    /// Another input was chosen on the computer: the phone's page is told with its next piece.
    pub(crate) fn mic_let_go(&self, st: &mut State) {
        st.phone_in = false;
        self.clear_notice_in(st, "phoneGone");
        let mut m = lk(&self.mic);
        if m.phone.take().is_some() {
            self.mic_there(false);
        }
        m.began = false;
    }
    /// The program closes: a phone that speaks is told, before its way here is gone (it would go on trying to come back)
    pub(crate) fn mic_closing(&self) {
        let there = || lk(&self.mic).phone.as_ref().is_some_and(|p| p.conn != 0 && p.last.elapsed() < Duration::from_secs(1));
        let until = Instant::now() + Duration::from_millis(400);
        let was = there();
        while there() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        if was {
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    /// The words as they are understood, for the phone's page
    pub(crate) fn mic_heard(&self, text: &str) {
        let mut m = lk(&self.mic);
        m.said = (m.said.0 + 1, js::slice_end(text, 300));
    }

    /// `GET /api/mic/link`: the phone's page: `{ state, message, url }` of its tunnel (its address, with its code, only told on
    /// this PC), and whether a phone is the microphone now
    pub fn mic_link(&self, local: bool) -> Value {
        let st = self.parts().tunnel.mic();
        let s = |k: &str| js::str_or(st.get(k), "");
        let phone = lk(&self.st).phone_in && lk(&self.mic).phone.as_ref().is_some_and(|p| p.last.elapsed() < GONE);
        json!({ "state": s("state"), "message": s("message"), "url": if local { s("url") } else { String::new() }, "phone": phone })
    }
    /// `POST /api/mic/link`: its tunnel opened, if it is not; the consoles are told when it is (the event `tunnel`)
    pub fn open_mic_link(&self) -> Value {
        self.link_opened(self.mic_link(true), |t| {
            t.open_mic();
            t.mic()
        })
    }
    /// For a phone's page, before it begins: its code holds, and whether another phone is the microphone
    pub(crate) fn mic_hello(&self, by: &str) -> Value {
        let busy = lk(&self.mic).phone.as_ref().is_some_and(|p| p.by != by && p.last.elapsed() < GONE);
        json!({ "ok": true, "busy": busy })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sound comes out as it went in, near enough; each piece alone; and what is no piece is refused.
    #[test]
    fn sound_there_and_back() {
        let pcm: Vec<i16> = (0..16_000).map(|i| ((i as f64 * 0.05).sin() * 3000.0 + (i as f64 * 0.31).sin() * 900.0) as i16).collect();
        let mut w = sound::Writer::default();
        let pieces: Vec<Vec<u8>> = pcm.chunks(1600).enumerate().map(|(i, c)| w.write(c, 1000.0 + 100.0 * i as f64)).collect();
        assert_eq!(pieces[1].len(), 16 + 40 * 31);
        // (the ones after a lost piece are not spoilt)
        let (mut wrong, mut all) = (0.0, 0.0);
        for (i, b) in pieces.iter().enumerate().filter(|(i, _)| *i != 4) {
            let p = sound::read(b).expect("a piece");
            assert_eq!((p.at, p.ms, p.pcm.len()), (1600 * i as u32, 1000.0 + 100.0 * i as f64, 1600));
            for (a, b) in p.pcm.iter().zip(&pcm[1600 * i..]) {
                wrong += (*a as f64 - *b as f64).powi(2);
                all += (*b as f64).powi(2);
            }
        }
        assert!(10.0 * (all / wrong).log10() > 42.0, "{} dB", 10.0 * (all / wrong).log10());
        // the page's own (web/mic.html, run in node): the same bytes
        let x: Vec<i16> = (0..160i32).map(|i| ((i * i * 37 % 4001 - 2000) * if i < 80 { 1 } else { 9 }) as i16).collect();
        let mut w = sound::Writer::default();
        w.write(&x[..80], 1.0);
        let hex: String = w.write(&x[80..], 1_790_000_000_000.5).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "\
            500000000008c006450c7a42400340fc0ab5511ff7c247c4ed0c7874fcf6bb14bf6ecb2fe4344de3406f5ce7fe90400969ae742a60a1c1163ba6\
            010e6051326fe693d26e5ec42c66cb3fa7e09751");
        // the loudest and most sudden there is
        let wild: Vec<i16> = (0..1600).map(|i| if i % 7 < 3 { 32767 } else { -32768 }).collect();
        let p = sound::read(&sound::Writer::default().write(&wild, 0.0)).expect("a piece");
        assert!(p.pcm.iter().zip(&wild).all(|(a, b)| (*a as i32 - *b as i32).abs() <= 2048));
        let ok = &pieces[2];
        let with = |at: usize, x: &[u8]| {
            let mut b = ok.clone();
            b[at..at + x.len()].copy_from_slice(x);
            b
        };
        for b in [&ok[..16], &ok[..7], b"", b"GET / HTTP/1.1\r\n\r\n", &ok[..200], &with(16, &[0x40]), &with(47, &[0x0d]), &with(4, &f64::NAN.to_le_bytes())] {
            assert!(sound::read(b).is_none(), "{} bytes", b.len());
        }
    }

    #[test]
    fn how_late_a_piece_is() {
        let mut c = Clock::default();
        // (the phone's clock is 7 s behind this one's; 80 ms on the way, then two seconds held up)
        assert_eq!(c.late(100.08, 93.0), 0.0);
        assert!((c.late(100.20, 93.1) - 0.02).abs() < 1e-9);
        assert!((c.late(102.30, 93.2) - 2.02).abs() < 1e-9);
        assert!((c.late(102.31, 95.2) - 0.03).abs() < 1e-9);
        // the clock was put right on the phone: known again after half a minute
        for i in 0..400 {
            c.late(103.0 + i as f64 / 10.0, 90.0 + i as f64 / 10.0);
        }
        assert!(c.late(143.0, 130.0) < 1e-9);
    }
}

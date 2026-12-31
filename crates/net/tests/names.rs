//! `aca_net::names`: checked with stand-ins on this computer for the servers that hold a zone (what they send is what
//! Cloudflare's sent, 24 Dec 2026). The internet is never asked.
mod common;

use aca_net::names::{PUBLIC, answers, asker, found_here, has, led, place, servers};
use common::{Reply, StandIn};
use serde_json::json;
use std::net::{SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_millis(400);

/// A name server on this computer: `answer(question's number in the row, the name)` gives the two bytes of flags and how many
/// answers it counts (`None`: it says nothing). The questions as they came.
fn stand(answer: impl Fn(usize, &str) -> Option<([u8; 2], u8)> + Send + 'static) -> (SocketAddr, Arc<Mutex<Vec<Vec<u8>>>>) {
    let s = UdpSocket::bind("127.0.0.1:0").unwrap();
    let (at, got) = (s.local_addr().unwrap(), Arc::new(Mutex::new(Vec::new())));
    let g = got.clone();
    std::thread::spawn(move || {
        let mut b = [0u8; 600];
        while let Ok((n, from)) = s.recv_from(&mut b) {
            let q = b[..n].to_vec();
            // (the name in it: each part after its length)
            let (mut i, mut name) = (12, String::new());
            while q[i] != 0 {
                let l = q[i] as usize;
                if !name.is_empty() {
                    name.push('.');
                }
                name.push_str(std::str::from_utf8(&q[i + 1..i + 1 + l]).unwrap());
                i += l + 1;
            }
            let k = g.lock().unwrap().len();
            g.lock().unwrap().push(q.clone());
            if let Some((flags, answers)) = answer(k, &name) {
                // (something else first: another question's answer is not this one's)
                let mut other = q.clone();
                other[0] ^= 0x55;
                (other[2], other[7]) = (0x84, 9);
                s.send_to(&other, from).unwrap();
                let mut a = q;
                (a[2], a[3], a[7]) = (flags[0], flags[1], answers);
                s.send_to(&a, from).unwrap();
            }
        }
    });
    (at, got)
}
const THERE: ([u8; 2], u8) = ([0x84, 0], 2);
const NOT_THERE: ([u8; 2], u8) = ([0x84, 3], 0);

#[test]
fn a_server_that_holds_the_name() {
    let (at, got) = stand(|_, name| Some(if name == "quiet-river.trycloudflare.com" { THERE } else { NOT_THERE }));
    assert_eq!(has(at, "quiet-river.trycloudflare.com", WAIT), Some(true));
    assert_eq!(has(at, "loud-river.trycloudflare.com", WAIT), Some(false));
    // the question: one, for its IPv4 address, "look further" not asked for
    let q = got.lock().unwrap()[0].clone();
    assert_eq!(q[2..12], [0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    assert_eq!(q[12..], *b"\x0bquiet-river\x0dtrycloudflare\x03com\0\0\x01\0\x01");
    assert_ne!(got.lock().unwrap()[1][..2], q[..2]);
}

#[test]
fn one_that_cannot_be_asked() {
    // nothing said; a router that answers in its place (not its own answer); a server in trouble; nobody there
    let t = Instant::now();
    let (silent, _) = stand(|_, _| None);
    assert_eq!(has(silent, "a.trycloudflare.com", WAIT), None);
    assert!(t.elapsed() + Duration::from_millis(20) >= WAIT); // (Windows waits whole milliseconds, now and then one less)
    let (router, _) = stand(|_, _| Some(([0x81, 0x83], 0)));
    assert_eq!(has(router, "a.trycloudflare.com", WAIT), None);
    let (trouble, _) = stand(|_, _| Some(([0x84, 2], 0)));
    assert_eq!(has(trouble, "a.trycloudflare.com", WAIT), None);
    let gone = UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    assert_eq!(has(gone, "a.trycloudflare.com", WAIT), None);
    // (not a name at all)
    assert_eq!((has(router, "", WAIT), has(router, "a..b", WAIT), has(router, &"x".repeat(70), WAIT)), (None, None, None));
}

/// Where a name is, out of an answer as Cloudflare's server gave it (26 Dec 2026): another record first, then two addresses
#[test]
fn where_a_name_is() {
    let s = UdpSocket::bind("127.0.0.1:0").unwrap();
    let at = s.local_addr().unwrap();
    let t = std::thread::spawn(move || {
        for all in [true, false] {
            let mut b = [0u8; 600];
            let (n, from) = s.recv_from(&mut b).unwrap();
            let mut a = b[..n].to_vec();
            (a[2], a[7]) = (0x84, 3);
            a.extend(b"\xc0\x0c\0\x05\0\x01\0\0\x01\x2c\0\x04\x01x\xc0\x18"); // (another name for it)
            a.extend(b"\x01x\xc0\x18\0\x01\0\x01\0\0\x01\x2c\0\x04\x68\x10\xe6\x84");
            a.extend(b"\xc0\x0c\0\x01\0\x01\0\0\x01\x2c\0\x04\x68\x10\xe7\x84");
            // (the second time it is cut off in the middle)
            s.send_to(&a[..if all { a.len() } else { n + 20 }], from).unwrap();
        }
    });
    assert_eq!(place(at, "quiet-river.trycloudflare.com", WAIT), Some("104.16.230.132".parse().unwrap()));
    assert_eq!(place(at, "quiet-river.trycloudflare.com", WAIT), None);
    t.join().unwrap();
    let (none, _) = stand(|_, _| Some(NOT_THERE));
    assert_eq!(place(none, "loud-river.trycloudflare.com", WAIT), None);
}

/// Whether it leads to this computer: anything but a server's error (Cloudflare's 530 until then), asked at the place named
/// whatever the name says
#[test]
fn whether_it_leads_here() {
    let page = StandIn::start(|hit| Reply { status: if hit.url == "/up" { 404 } else { 530 }, ..Reply::json(&json!({})) });
    let at: SocketAddr = page.url.trim_start_matches("http://").parse().unwrap();
    assert_eq!(led("http://quiet-river.trycloudflare.com/up", at), Some(true));
    assert_eq!(led("http://quiet-river.trycloudflare.com/early", at), Some(false));
    let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    assert_eq!(led("http://quiet-river.trycloudflare.com/up", gone), None);
    // the zone's servers cannot be asked: at the zone's own place, as this computer finds it (here: where nobody answers). The new
    // name is asked of nobody: whoever is asked for it too early remembers that it is not there
    static LOOKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let leads = answers("http://127.0.0.1:9/dns-query", "trycloudflare.com", |n| {
        assert_eq!(n, "trycloudflare.com");
        (LOOKED.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0).then(|| "127.0.0.9".parse().unwrap())
    });
    assert_eq!((leads("a.trycloudflare.com"), leads("a.trycloudflare.com")), (None, None));
    assert_eq!(LOOKED.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert_eq!(found_here("127.0.0.1"), Some("127.0.0.1".parse().unwrap()));
}

#[test]
fn which_servers_hold_a_zone() {
    let public = StandIn::start(|hit| match hit.url.as_str() {
        "/dns-query?name=trycloudflare.com&type=NS" => Reply::json(&json!({ "Status": 0, "Answer": [
            { "name": "trycloudflare.com", "type": 2, "TTL": 86400, "data": "kevin.ns.cloudflare.com." },
            { "name": "trycloudflare.com", "type": 46, "TTL": 86400, "data": "something else" },
            { "name": "trycloudflare.com", "type": 2, "TTL": 86400, "data": "marjory.ns.cloudflare.com." }] })),
        "/dns-query?name=kevin.ns.cloudflare.com&type=A" => Reply::json(&json!({ "Status": 0, "Answer": [
            { "type": 1, "data": "108.162.193.191" }, { "type": 1, "data": "172.64.33.191" }] })),
        "/dns-query?name=marjory.ns.cloudflare.com&type=A" => Reply::json(&json!({ "Status": 0, "Answer": [{ "type": 1, "data": "108.162.192.193" }] })),
        _ => Reply::json(&json!({ "Status": 3 })),
    });
    let at = format!("{}/dns-query", public.url);
    assert_eq!(servers(&at, "trycloudflare.com"), ["108.162.193.191:53".parse().unwrap(), "108.162.192.193:53".parse().unwrap()]);
    assert_eq!(servers(&at, "another.zone"), []);
    assert_eq!(servers("http://127.0.0.1:9/dns-query", "trycloudflare.com"), []);
    assert_eq!(PUBLIC, "https://1.1.1.1/dns-query");
    // nobody to ask: not known, whether it is there
    assert_eq!(asker("http://127.0.0.1:9/dns-query", "trycloudflare.com")("a.trycloudflare.com"), None);
}

/// The internet itself (by hand, no address is made: `cargo test -p aca-net --test names -- --ignored`): a name that is there,
/// and one nobody ever asked for.
#[test]
#[ignore]
fn on_the_internet() {
    let held = servers(PUBLIC, "trycloudflare.com");
    assert!(held.len() >= 2, "{held:?}");
    let nobody = format!("nobody-{}.trycloudflare.com", std::time::UNIX_EPOCH.elapsed().unwrap().as_millis());
    for s in held {
        let t = Instant::now();
        assert_eq!((has(s, "api.trycloudflare.com", Duration::from_secs(2)), has(s, &nobody, Duration::from_secs(2))), (Some(true), Some(false)), "{s}");
        println!("{s}: both asked in {:.0?}", t.elapsed());
        assert!(place(s, "api.trycloudflare.com", Duration::from_secs(2)).is_some());
    }
    // (a page of Cloudflare's own at that name; and one with nothing behind it: Cloudflare's entry says so)
    let leads = answers(PUBLIC, "trycloudflare.com", found_here);
    assert_eq!((leads("api.trycloudflare.com"), leads(&nobody)), (Some(true), Some(false)));
    // (where only this computer's own way of finding names is left)
    let leads = answers("http://127.0.0.1:9/dns-query", "trycloudflare.com", found_here);
    assert_eq!((leads("api.trycloudflare.com"), leads(&nobody)), (Some(true), Some(false)));
}

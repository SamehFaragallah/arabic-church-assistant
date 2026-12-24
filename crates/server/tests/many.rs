//! A web server that ran out of room for a moment answers again afterwards (24 Dec 2026, a Mac: it had stopped for good, and
//! with it the phones, the display's page and the app's own windows).
#![cfg(unix)]
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

fn answers(at: SocketAddr) -> bool {
    let Ok(mut s) = TcpStream::connect_timeout(&at, Duration::from_secs(2)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let mut b = [0u8; 15];
    s.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").is_ok() && s.read_exact(&mut b).is_ok() && b == *b"HTTP/1.1 200 OK"
}

// (the only test of this program: the limit is the whole program's)
#[test]
fn a_moment_with_too_many_connections() {
    // SAFETY: both only read and write the one structure given
    unsafe {
        let mut l: libc::rlimit = std::mem::zeroed();
        assert_eq!(libc::getrlimit(libc::RLIMIT_NOFILE, &mut l), 0);
        l.rlim_cur = 60;
        assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &l), 0);
    }
    let server = std::sync::Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
    let at = server.server_addr().to_ip().unwrap();
    let s = server.clone();
    std::thread::spawn(move || {
        for rq in s.incoming_requests() {
            let _ = rq.respond(tiny_http::Response::from_string("here"));
        }
    });
    assert!(answers(at));
    // (each takes three here: ours, and two of the server's)
    let mut held = Vec::new();
    while let Ok(s) = TcpStream::connect_timeout(&at, Duration::from_millis(300)) {
        held.push(s);
        if held.len() > 100 {
            break;
        }
    }
    assert!((5..100).contains(&held.len()), "{} were held", held.len());
    std::thread::sleep(Duration::from_millis(300));
    drop(held);
    let t = Instant::now();
    while !answers(at) {
        assert!(t.elapsed() < Duration::from_secs(5), "it does not answer any more");
        std::thread::sleep(Duration::from_millis(100));
    }
}

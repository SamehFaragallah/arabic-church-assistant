//! HTTP on threads (tiny_http), the phone remote's HTTPS port (rustls; the phone's microphone needs https: a certificate
//! for this PC is made once, the phone warns about it the first time, then it works), and the tunnel's own port.
//! server.js 2803-2990.
//!
//! The HTTPS port takes the TLS off and passes the bytes to the HTTP port over this computer's own network, saying
//! which phone each connection is from (by the connection's own port), so every route answers the same on both.
use crate::{Server, lk, settings};
use aca_host::{Body, Request, Response};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Where to listen.
#[derive(Clone, Debug)]
pub struct StartOptions {
    /// `0.0.0.0` (phones, other PCs) in the app; `127.0.0.1` in tests
    pub host: IpAddr,
    /// 5050 (`PORT`); 0: a free port
    pub port: u16,
    /// the next ports tried when it is in use or refused (10), then a free port from the system; 0: only `port`
    pub port_tries: u16,
    /// the phone remote's HTTPS port: the HTTP port + 393 (5443); `Some(0)`: a free port; `None`: none
    pub https_port: Option<u16>,
    /// the tunnel's own port on 127.0.0.1 (free), for tunnel.js's cloudflared
    pub tunnel: bool,
    /// start the speech engine (with the settings), as the app does
    pub speech: bool,
}
impl Default for StartOptions {
    fn default() -> Self {
        let port = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(5050);
        StartOptions { host: IpAddr::V4(Ipv4Addr::UNSPECIFIED), port, port_tries: 10, https_port: Some(port.wrapping_add(393)), tunnel: true, speech: true }
    }
}

/// What it listens on.
#[derive(Clone, Debug, Default)]
pub struct Started {
    pub port: u16,
    pub https_port: Option<u16>,
    pub tunnel_port: Option<u16>,
}

#[derive(Default)]
pub(crate) struct Listening {
    pub started: Started,
    servers: Vec<Arc<tiny_http::Server>>,
    https: Option<(Arc<AtomicBool>, SocketAddr)>,
    /// the HTTPS port's connections to the HTTP port: their own port -> the phone's address
    proxied: Arc<Mutex<HashMap<u16, SocketAddr>>>,
}

/// `lanAddresses()`: this computer's addresses on its networks (IPv4, not its own, not a link-local 169.254 one). First the
/// one it is on the internet with, where the phones are, too: VMware, WSL and the like have others, which no phone can reach.
pub fn lan_addresses() -> Vec<String> {
    let Ok(list) = if_addrs::get_if_addrs() else { return Vec::new() };
    let mut l: Vec<IpAddr> = list.into_iter().map(|i| i.ip()).filter(|a| matches!(a, IpAddr::V4(v4) if !v4.is_link_local() && !v4.is_loopback())).collect();
    // (nothing is sent: only which way it would go)
    let out = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|s| s.connect((Ipv4Addr::new(1, 1, 1, 1), 53)).and_then(|_| s.local_addr()));
    l.sort_by_key(|a| !out.as_ref().is_ok_and(|o| o.ip() == *a));
    l.iter().map(IpAddr::to_string).collect()
}

/// the most a call over the tunnel says without the right code
const SMALL: u64 = 256 * 1024;

fn decode(s: &str, plus: bool) -> String {
    let s = if plus { s.replace('+', " ") } else { s.to_string() };
    percent_encoding::percent_decode_str(&s).decode_utf8_lossy().into_owned()
}

/// A tiny_http request as the parts see it. `most`: how much of a body is read for it (more: `Err`, with the request as it
/// is without one).
fn to_request(rq: &mut tiny_http::Request, outside: bool, proxied: &Mutex<HashMap<u16, SocketAddr>>, most: impl Fn(&Request) -> u64) -> Result<Request, (u16, Request)> {
    let url = rq.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let path = decode(path.split('#').next().unwrap_or(""), false);
    let query = query.split('#').next().unwrap_or("").split('&').filter(|p| !p.is_empty()).map(|p| {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        (decode(k, true), decode(v, true))
    }).collect();
    let headers: Vec<(String, String)> = rq.headers().iter().map(|h| (h.field.as_str().as_str().to_ascii_lowercase(), h.value.as_str().to_string())).collect();
    let mut remote = rq.remote_addr().copied();
    let mut outside = outside;
    if let Some(a) = remote.filter(|a| a.ip().is_loopback()) {
        if let Some(real) = lk(proxied).get(&a.port()) {
            remote = Some(*real);
            outside = true;
        }
    }
    let remote = match remote.map(|a| a.ip()) {
        Some(IpAddr::V6(v6)) => v6.to_ipv4_mapped().map_or(v6.to_string(), |v4| format!("::ffff:{v4}")),
        Some(ip) => ip.to_string(),
        None => String::new(),
    };
    let mut req = Request { method: rq.method().as_str().to_string(), path, query, headers, body: Vec::new(), remote, outside };
    let most = most(&req);
    if rq.body_length().is_some_and(|n| n as u64 > most) {
        return Err((413, req));
    }
    let mut body = Vec::new();
    if rq.as_reader().take(most + 1).read_to_end(&mut body).is_err() {
        return Err((400, req));
    }
    if body.len() as u64 > most {
        return Err((413, req));
    }
    req.body = body;
    Ok(req)
}

fn header(k: &str, v: &str) -> Option<tiny_http::Header> {
    tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).ok()
}

/// A file, or the part of it asked for (`Range: bytes=a-b`)
fn send_file(rq: tiny_http::Request, status: u16, mut headers: Vec<(String, String)>, path: &Path) {
    let Ok(mut f) = std::fs::File::open(path) else {
        let _ = rq.respond(tiny_http::Response::from_string("Not found").with_status_code(404));
        return;
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let range = rq.headers().iter().find(|h| h.field.equiv("Range")).and_then(|h| {
        let v = h.value.as_str().strip_prefix("bytes=")?;
        let (a, b) = v.split_once('-')?;
        let (a, b) = match (a.trim().parse::<u64>().ok(), b.trim().parse::<u64>().ok()) {
            (Some(a), Some(b)) => (a, b.min(len.saturating_sub(1))),
            (Some(a), None) => (a, len.saturating_sub(1)),
            (None, Some(n)) => (len.saturating_sub(n), len.saturating_sub(1)),
            _ => return None,
        };
        (a <= b && b < len).then_some((a, b))
    });
    headers.push(("Accept-Ranges".into(), "bytes".into()));
    let (status, start, n) = match range {
        Some((a, b)) => {
            headers.push(("Content-Range".into(), format!("bytes {a}-{b}/{len}")));
            (206, a, b - a + 1)
        }
        None => (status, 0, len),
    };
    if start > 0 && std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(start)).is_err() {
        let _ = rq.respond(tiny_http::Response::empty(500));
        return;
    }
    let hs = headers.iter().filter_map(|(k, v)| header(k, v)).collect();
    let _ = rq.respond(tiny_http::Response::new(tiny_http::StatusCode(status), hs, f.take(n), Some(n as usize), None));
}

/// Something sent as it comes (the live events), in chunks, each as soon as it is there.
fn send_stream(rq: tiny_http::Request, status: u16, headers: Vec<(String, String)>, mut stream: Box<dyn Read + Send>) {
    let mut w = rq.into_writer();
    let mut head = format!("HTTP/1.1 {status} OK\r\n");
    for (k, v) in &headers {
        if !k.eq_ignore_ascii_case("Content-Length") && !k.eq_ignore_ascii_case("Transfer-Encoding") {
            head += &format!("{k}: {v}\r\n");
        }
    }
    head += "Transfer-Encoding: chunked\r\n\r\n";
    if w.write_all(head.as_bytes()).and_then(|_| w.flush()).is_err() {
        return;
    }
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        let n = match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let ok = w.write_all(format!("{n:x}\r\n").as_bytes()).and_then(|_| w.write_all(&buf[..n])).and_then(|_| w.write_all(b"\r\n")).and_then(|_| w.flush());
        if ok.is_err() {
            return; // (the page went)
        }
    }
    let _ = w.write_all(b"0\r\n\r\n").and_then(|_| w.flush());
}

fn respond(rq: tiny_http::Request, r: Response) {
    let Response { status, headers, body } = r;
    match body {
        Body::Bytes(b) => {
            let len = b.len();
            let hs = headers.iter().filter_map(|(k, v)| header(k, v)).collect();
            let _ = rq.respond(tiny_http::Response::new(tiny_http::StatusCode(status), hs, std::io::Cursor::new(b), Some(len), None));
        }
        Body::File(p) => send_file(rq, status, headers, &p),
        Body::Stream(s) => send_stream(rq, status, headers, s),
    }
}

/// One request, on a thread of its own (the live events stay open as long as the page)
fn serve(server: &Server, mut rq: tiny_http::Request, tunnel: bool, proxied: &Mutex<HashMap<u16, SocketAddr>>) {
    // (a phone that is the microphone: its connection goes on as long as it speaks)
    if tunnel && crate::mic::upgrade(&rq) {
        return crate::mic::connection(server, rq);
    }
    // (a test recording may be large; nothing else is: the old server refused 2 GB. Over the tunnel a picture or a recording is
    // read only with the right code in its address: without it, no more than a page's own calls have)
    let req = match to_request(&mut rq, tunnel, proxied, |r| if tunnel { server.tunnel_body(r) } else { 1 << 30 }) {
        Ok(r) => r,
        // (what it is told without a body: that its code is not right, or that this is too large)
        Err((413, r)) if tunnel => return respond(rq, if server.tunnel_body(&r) > SMALL { Response::error(413, "That picture is too large (over 40 MB).") } else { server.handle_tunnel(&r) }),
        Err((code, _)) => {
            let _ = rq.respond(tiny_http::Response::from_string("").with_status_code(code));
            return;
        }
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| if tunnel { server.handle_tunnel(&req) } else { server.handle(&req) }));
    let r = r.unwrap_or_else(|e| {
        let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "error".into());
        server.log(&format!("Error: {msg}"));
        Response::error(500, &msg)
    });
    respond(rq, r);
}

fn listen(server: &Server, l: TcpListener, tunnel: bool, proxied: Arc<Mutex<HashMap<u16, SocketAddr>>>) -> std::io::Result<Arc<tiny_http::Server>> {
    let http = Arc::new(tiny_http::Server::from_listener(l, None).map_err(std::io::Error::other)?);
    let (h, me) = (http.clone(), server.me.clone());
    std::thread::spawn(move || {
        for rq in h.incoming_requests() {
            let (me, proxied) = (me.clone(), proxied.clone());
            // (no thread left on this computer: this one request is not answered, the next ones are)
            let _ = std::thread::Builder::new().spawn(move || {
                if let Some(s) = me.upgrade() {
                    serve(&s, rq, tunnel, &proxied);
                }
            });
        }
    });
    Ok(http)
}

impl Server {
    /// Starts everything: the HTTP port (the next ones when it is in use), the HTTPS port, the tunnel's port, the
    /// speech engine, the modules, and the look at settings.json every 1.5 s.
    pub fn start(&self, o: StartOptions) -> std::io::Result<Started> {
        let l = self.bind_moving(o.host, o.port, o.port_tries)?;
        let port = l.local_addr()?.port();
        let proxied = lk(&self.net).proxied.clone();
        let http = listen(self, l, false, proxied.clone())?;
        {
            let mut n = lk(&self.net);
            n.started.port = port;
            n.servers.push(http);
        }
        // old logs, and old recordings of services (Settings -> Listening -> keep a recording), are cleared out
        crate::disk::prune_old(&self.data_dir().join("logs"), 60.0, |f| f.len() == 14 && f.ends_with(".log"));
        let weeks = lk(&self.st).settings.f64("recordKeepWeeks");
        crate::disk::prune_old(&self.data_dir().join("recordings"), 7.0 * weeks, |f| [".ogg", ".opus", ".wav"].iter().any(|e| f.ends_with(e)));
        let mut h = serde_json::Map::new();
        h.insert("version".into(), serde_json::json!(crate::VERSION));
        self.history("start", h);
        self.log(&format!("Arabic Church Assistant {} started (port {port}).", crate::VERSION));
        let line = settings::auto_switches_line(&lk(&self.st).settings);
        self.log_line("settings", &format!("Automatic: {line}"));
        if o.speech {
            self.start_speech();
        }
        if let Some(hp) = o.https_port {
            match self.start_https(o.host, hp, o.port_tries, port, proxied.clone()) {
                Ok(p) => lk(&self.net).started.https_port = Some(p),
                Err(e) => self.log(&format!("Phone remote (https) not available: {e}")),
            }
        }
        if o.tunnel {
            let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            let tp = l.local_addr()?.port();
            let t = listen(self, l, true, proxied)?;
            let mut n = lk(&self.net);
            n.started.tunnel_port = Some(tp);
            n.servers.push(t);
        }
        self.watch_settings();
        for m in self.modules() {
            m.start();
        }
        Ok(lk(&self.net).started.clone())
    }

    /// Listens on `first`, or on the next ports when it is in use or refused, then on a free port the system gives (when
    /// moving on is allowed at all: `tries` > 0). Windows keeps ranges of ports for itself (Hyper-V, WSL; they change
    /// when it starts): listening on one of those is refused ("permission denied"). On 21 Dec 2026 the developer's PC
    /// kept 5041-5140, so 5050 failed and the old server, which moved on only from a port in use, did not start. The
    /// free port the system gives is from its own range for that (49152 and up on Windows), well away from them.
    fn bind_moving(&self, host: IpAddr, first: u16, tries: u16) -> std::io::Result<TcpListener> {
        let moves_on = |e: &std::io::Error| matches!(e.kind(), std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied);
        let mut port = first;
        let mut n = 0;
        loop {
            match TcpListener::bind((host, port)) {
                Ok(l) => return Ok(l),
                Err(e) if port != 0 && tries > 0 && moves_on(&e) => {
                    let why = if e.kind() == std::io::ErrorKind::AddrInUse { "is in use (is the old Arabic Church Assistant still open?)" } else { "is kept by Windows for something else" };
                    if n < tries && port < u16::MAX {
                        n += 1;
                        port += 1;
                        self.log(&format!("Port {} {why}. Trying {port}…", port - 1));
                        continue;
                    }
                    let l = TcpListener::bind((host, 0))?;
                    let free = l.local_addr()?.port();
                    self.log(&format!("Port {port} {why}. Ports {first}-{port} could not be used: listening on port {free}, a free port, instead."));
                    return Ok(l);
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// `shutdown()`: the engine stopped, the modules told, the ports closed, the log and history written.
    pub fn stop(&self) {
        self.set_stopping();
        self.mic_closing();
        for m in self.modules() {
            m.stop();
        }
        self.speech_engine().stop();
        let mut n = lk(&self.net);
        for s in n.servers.drain(..) {
            s.unblock();
        }
        if let Some((stop, addr)) = n.https.take() {
            stop.store(true, Ordering::Relaxed);
            let _ = TcpStream::connect_timeout(&SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), addr.port()), Duration::from_millis(300));
        }
        drop(n);
        self.flush();
    }

    /// How large a body over the tunnel may be: a picture's or a recording's, with the right code in the address.
    fn tunnel_body(&self, req: &Request) -> u64 {
        let tunnel = self.parts().tunnel;
        let q = |k: &str| req.query(k).unwrap_or("").to_string();
        match req.path.as_str() {
            "/api/pictures/add" if tunnel.is_pictures_code(&q("c")) => 41_000_000,
            "/api/remote/image" if tunnel.is_token(&q("pin")) => 41_000_000,
            "/api/remote/voice" if tunnel.is_token(&q("pin")) => 4_100_000,
            _ => SMALL,
        }
    }
    pub fn http_port(&self) -> u16 {
        lk(&self.net).started.port
    }
    pub fn https_port(&self) -> Option<u16> {
        lk(&self.net).started.https_port
    }
    /// The tunnel's own port (127.0.0.1), for tunnel.js's cloudflared to send the phones' requests to.
    pub fn tunnel_port(&self) -> Option<u16> {
        lk(&self.net).started.tunnel_port
    }

    /// The certificate for this PC (data\remote-key.pem and data\remote-cert.pem, as the Mac version kept it): made once,
    /// for localhost and this PC's addresses, for ten years.
    fn certificate(&self) -> Result<rustls::ServerConfig, String> {
        use rustls::pki_types::pem::PemObject;
        use rustls::pki_types::{CertificateDer, PrivateKeyDer};
        let (key_pem, cert_pem) = (self.data_dir().join("remote-key.pem"), self.data_dir().join("remote-cert.pem"));
        if !(key_pem.exists() && cert_pem.exists()) {
            let mut names = vec!["localhost".to_string()];
            names.extend(lan_addresses());
            let mut p = rcgen::CertificateParams::new(names).map_err(|e| e.to_string())?;
            p.distinguished_name.push(rcgen::DnType::CommonName, "Arabic Church Assistant");
            p.not_before = rcgen::date_time_ymd(2026, 1, 1);
            p.not_after = rcgen::date_time_ymd(2036, 12, 31);
            p.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
            let kp = rcgen::KeyPair::generate().map_err(|e| e.to_string())?;
            let cert = p.self_signed(&kp).map_err(|e| e.to_string())?;
            let _ = std::fs::create_dir_all(self.data_dir());
            std::fs::write(&key_pem, kp.serialize_pem()).map_err(|e| e.to_string())?;
            std::fs::write(&cert_pem, cert.pem()).map_err(|e| e.to_string())?;
        }
        let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(&cert_pem).map_err(|e| e.to_string())?
            .collect::<Result<_, _>>().map_err(|e| e.to_string())?;
        let key = PrivateKeyDer::from_pem_file(&key_pem).map_err(|e| e.to_string())?;
        // (ring, as the rest of the app; a phone on the church's network needs no post-quantum key exchange)
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        rustls::ServerConfig::builder_with_provider(provider).with_safe_default_protocol_versions().map_err(|e| e.to_string())?
            .with_no_client_auth().with_single_cert(certs, key).map_err(|e| e.to_string())
    }

    fn start_https(&self, host: IpAddr, port: u16, tries: u16, http_port: u16, proxied: Arc<Mutex<HashMap<u16, SocketAddr>>>) -> Result<u16, String> {
        let cfg = Arc::new(self.certificate().map_err(|e| format!("Could not make the phone remote certificate: {e}"))?);
        let l = self.bind_moving(host, port, tries).map_err(|e| e.to_string())?;
        let addr = l.local_addr().map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        lk(&self.net).https = Some((stop.clone(), addr));
        std::thread::spawn(move || {
            for c in l.incoming() {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(c) = c else {
                    // (no room for it just now: not asked again at once)
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    continue;
                };
                let (cfg, proxied) = (cfg.clone(), proxied.clone());
                let _ = std::thread::Builder::new().spawn(move || tls_connection(c, cfg, http_port, &proxied));
            }
        });
        Ok(addr.port())
    }
}

/// One phone's HTTPS connection: TLS taken off, the bytes to the HTTP port and back (one thread, both ways; it rests a
/// moment when neither side has anything).
fn tls_connection(mut c: TcpStream, cfg: Arc<rustls::ServerConfig>, http_port: u16, proxied: &Mutex<HashMap<u16, SocketAddr>>) {
    use std::io::ErrorKind::WouldBlock;
    let Ok(peer) = c.peer_addr() else { return };
    let Ok(mut conn) = rustls::ServerConnection::new(cfg) else { return };
    let Ok(mut inner) = TcpStream::connect((Ipv4Addr::LOCALHOST, http_port)) else { return };
    let Ok(local) = inner.local_addr() else { return };
    lk(proxied).insert(local.port(), peer);
    let _ = c.set_nodelay(true);
    let _ = inner.set_nodelay(true);
    if c.set_nonblocking(true).is_ok() && inner.set_nonblocking(true).is_ok() {
        let mut buf = vec![0u8; 16 * 1024];
        let mut to_inner: Vec<u8> = Vec::new();
        let mut idle = 0u32;
        'conn: loop {
            let mut busy = false;
            // the phone's bytes, its requests out of them
            if conn.wants_read() {
                match conn.read_tls(&mut c) {
                    Ok(0) => break,
                    Ok(_) => {
                        busy = true;
                        if conn.process_new_packets().is_err() {
                            let _ = conn.write_tls(&mut c);
                            break;
                        }
                    }
                    Err(e) if e.kind() == WouldBlock => {}
                    Err(_) => break,
                }
            }
            loop {
                match conn.reader().read(&mut buf) {
                    Ok(0) => break 'conn, // (the phone closed it)
                    Ok(n) => to_inner.extend_from_slice(&buf[..n]),
                    Err(e) if e.kind() == WouldBlock => break,
                    Err(_) => break 'conn,
                }
            }
            if !to_inner.is_empty() {
                match inner.write(&to_inner) {
                    Ok(n) => {
                        to_inner.drain(..n);
                        busy = true;
                    }
                    Err(e) if e.kind() == WouldBlock => {}
                    Err(_) => break,
                }
            }
            // the server's answers, while the phone takes them
            if !conn.wants_write() {
                match inner.read(&mut buf) {
                    Ok(0) => {
                        conn.send_close_notify();
                        while conn.wants_write() && conn.write_tls(&mut c).is_ok() {}
                        break;
                    }
                    Ok(n) => {
                        busy = true;
                        if conn.writer().write_all(&buf[..n]).is_err() {
                            break;
                        }
                    }
                    Err(e) if e.kind() == WouldBlock => {}
                    Err(_) => break,
                }
            }
            while conn.wants_write() {
                match conn.write_tls(&mut c) {
                    Ok(_) => busy = true,
                    Err(e) if e.kind() == WouldBlock => break,
                    Err(_) => break 'conn,
                }
            }
            if busy {
                idle = 0;
            } else {
                idle += 1;
                std::thread::sleep(Duration::from_millis(if idle < 50 { 1 } else { 25 }));
            }
        }
    }
    let _ = inner.shutdown(std::net::Shutdown::Both);
    let _ = c.shutdown(std::net::Shutdown::Both);
    lk(proxied).remove(&local.port());
}

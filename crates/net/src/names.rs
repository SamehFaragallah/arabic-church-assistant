//! Whether a new name on the internet is there yet, asked of the servers that hold its zone: they answer from their own list,
//! and nothing on the way remembers what they said. (24 Dec 2026: an address on trycloudflare.com is there 4 to 18 seconds
//! after it is given. Whoever is asked for it earlier remembers "no such name" for a minute: a phone, a church's router, the
//! public name servers. Cloudflare's own 1.1.1.1, asked from the start, still said no after 40 seconds, and says so to the
//! phones that ask it, too.)
use crate::{http_agent, http_settings, lock};
use serde_json::Value;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{Duration, Instant};

/// Cloudflare's public name server over HTTPS: asked which servers hold a zone.
pub const PUBLIC: &str = "https://1.1.1.1/dns-query";

/// The servers that hold a zone, one address of each. None of them: that could not be asked.
pub fn servers(public: &str, zone: &str) -> Vec<SocketAddr> {
    let agent = http_agent(Some(Duration::from_secs(4)));
    let ask = |name: &str, kind: &str, number: u64| -> Option<Vec<String>> {
        let r = agent.get(&format!("{public}?name={name}&type={kind}")).header("Accept", "application/dns-json").call().ok()?;
        let j: Value = serde_json::from_str(&r.into_body().read_to_string().ok()?).ok()?;
        let of_it = |a: &Value| Some(a.get("data").filter(|_| a.get("type").and_then(Value::as_u64) == Some(number))?.as_str()?.trim_end_matches('.').to_string());
        Some(j.get("Answer")?.as_array()?.iter().filter_map(of_it).collect())
    };
    let one = |server: &String| ask(server, "A", 1)?.first()?.parse::<IpAddr>().ok();
    ask(zone, "NS", 2).unwrap_or_default().iter().filter_map(one).map(|ip| SocketAddr::new(ip, 53)).collect()
}

/// One of them asked for a name. `None`: no answer within `wait`, or one that is not its own (a router that answers in its
/// place).
pub fn has(server: SocketAddr, name: &str, wait: Duration) -> Option<bool> {
    ask(server, name, wait).map(|a| u16::from_be_bytes([a[6], a[7]]) > 0)
}
/// The first IPv4 address one of them has for a name
pub fn place(server: SocketAddr, name: &str, wait: Duration) -> Option<IpAddr> {
    let a = ask(server, name, wait)?;
    // (a name in an answer: its parts, each after its length, or where it stands already)
    let past = |mut i: usize| loop {
        match *a.get(i)? {
            0 => return Some(i + 1),
            n if n & 0xc0 == 0xc0 => return Some(i + 2),
            n => i += n as usize + 1,
        }
    };
    let mut i = past(12)? + 4;
    for _ in 0..u16::from_be_bytes([a[6], a[7]]) {
        i = past(i)?;
        let (kind, long) = (a.get(i..i + 2)?, u16::from_be_bytes([*a.get(i + 8)?, *a.get(i + 9)?]) as usize);
        let data = a.get(i + 10..i + 10 + long)?;
        if let ([0, 1], [w, x, y, z]) = (kind, data) {
            return Some(Ipv4Addr::new(*w, *x, *y, *z).into());
        }
        i += 10 + long;
    }
    None
}
// its answer, whole
fn ask(server: SocketAddr, name: &str, wait: Duration) -> Option<Vec<u8>> {
    static ASKED: AtomicU16 = AtomicU16::new(1);
    let id = ASKED.fetch_add(1, Ordering::Relaxed).to_be_bytes();
    // (one question, for its IPv4 address; no "look further for me")
    let mut q = vec![id[0], id[1], 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for part in name.split('.') {
        q.push(u8::try_from(part.len()).ok().filter(|n| (1..64).contains(n))?);
        q.extend(part.bytes());
    }
    q.extend([0, 0, 1, 0, 1]);
    let s = UdpSocket::bind(if server.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).ok()?;
    s.connect(server).ok()?;
    s.send(&q).ok()?;
    let until = Instant::now() + wait;
    let mut b = [0u8; 1500];
    loop {
        s.set_read_timeout(Some(until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())?)).ok()?;
        let n = s.recv(&mut b).ok()?;
        if n < 12 || b[..2] != id || b[2] & 0x80 == 0 {
            continue;
        }
        let (its_own, code) = (b[2] & 4 != 0, b[3] & 15);
        return (its_own && (code == 0 || code == 3)).then(|| b[..n].to_vec());
    }
}

/// Whether a name of `zone` can be asked for by anyone: all the servers that hold it have it. `None`: they cannot be asked
/// from here. (Meant to be called again until it is there.)
pub fn asker(public: &str, zone: &str) -> impl Fn(&str) -> Option<bool> + Send + Sync + 'static {
    let (public, zone, held) = (public.to_string(), zone.to_string(), Mutex::new(Vec::new()));
    move |name| {
        let mut held = lock(&held);
        if held.is_empty() {
            *held = servers(&public, &zone);
        }
        let said: Vec<bool> = held.iter().filter_map(|s| has(*s, name, Duration::from_secs(1))).collect();
        if said.is_empty() {
            return None;
        }
        let there = said.iter().all(|y| *y);
        if there {
            // (each of them is many computers around the world: a moment for the others)
            std::thread::sleep(Duration::from_secs(1));
        }
        Some(there)
    }
}

/// Whether an address of `zone` leads to this computer by now: its page asked for, through Cloudflare. (26 Dec 2026: a name was
/// known 7 s after it was given, and for 45 s more whoever opened it got Cloudflare's own error 530, which says that it has no
/// connection to this computer.) Asked at the place the zone's own servers name, for the reason above; while they have none for
/// it, or cannot be asked (a network that lets no such question out), at the zone's own place, which `look` finds: Cloudflare's
/// entry is the same for all of its addresses, and answers with that error for as long as the name is not there (1016; looked at
/// on 30 Dec 2026). Nobody is asked for the new name that way. `None`: that cannot be asked from here.
pub fn answers(public: &str, zone: &str, look: fn(&str) -> Option<IpAddr>) -> impl Fn(&str) -> Option<bool> + Send + Sync + 'static {
    let (public, zone, held) = (public.to_string(), zone.to_string(), Mutex::new(None));
    move |name| {
        let mut held = lock(&held);
        let held = held.get_or_insert_with(|| servers(&public, &zone));
        let at = held.iter().find_map(|s| place(*s, name, Duration::from_secs(1))).or_else(|| look(&zone))?;
        led(&format!("https://{name}/up"), SocketAddr::new(at, 443))
    }
}
/// Where this computer finds a name, as any program on it does
pub fn found_here(name: &str) -> Option<IpAddr> {
    (name, 443).to_socket_addrs().ok()?.map(|a| a.ip()).find(IpAddr::is_ipv4)
}
/// The page at `url` asked for at this place, whatever its name says. Any answer but a server's error is this computer's.
pub fn led(url: &str, at: SocketAddr) -> Option<bool> {
    use ureq::unversioned::{resolver::{ResolvedSocketAddrs, Resolver}, transport::{DefaultConnector, NextTimeout}};
    #[derive(Debug)]
    struct At(SocketAddr);
    impl Resolver for At {
        fn resolve(&self, _: &ureq::http::Uri, _: &ureq::config::Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
            let mut a = self.empty();
            a.push(self.0);
            Ok(a)
        }
    }
    let agent = ureq::Agent::with_parts(http_settings(Some(Duration::from_secs(5))), DefaultConnector::default(), At(at));
    Some(agent.get(url).call().ok()?.status().as_u16() < 500)
}

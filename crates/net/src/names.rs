//! Whether a new name on the internet is there yet, asked of the servers that hold its zone: they answer from their own list,
//! and nothing on the way remembers what they said. (24 Dec 2026: an address on trycloudflare.com is there 4 to 18 seconds
//! after it is given. Whoever is asked for it earlier remembers "no such name" for a minute: a phone, a church's router, the
//! public name servers. Cloudflare's own 1.1.1.1, asked from the start, still said no after 40 seconds, and says so to the
//! phones that ask it, too.)
use crate::{http_agent, lock};
use serde_json::Value;
use std::net::{IpAddr, SocketAddr, UdpSocket};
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
        let (its_own, code, answers) = (b[2] & 4 != 0, b[3] & 15, u16::from_be_bytes([b[6], b[7]]));
        return (its_own && (code == 0 || code == 3)).then_some(answers > 0);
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

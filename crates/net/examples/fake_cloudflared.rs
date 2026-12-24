//! A stand-in for Cloudflare's `cloudflared`, for the tunnel's tests (the real one would open this computer to the
//! internet). Run as the tunnel runs cloudflared,
//! `fake_cloudflared tunnel --no-autoupdate --config <folder>/cloudflared-quick.yml --url http://127.0.0.1:<port>`,
//! it writes on stderr what the real one writes for a quick tunnel (the trycloudflare.com address in its box, written in
//! two pieces) and stays. Told otherwise by a line in `fake-cloudflared.txt` in the folder of `--config` (else by the
//! environment variable FAKE_CLOUDFLARED):
//!   stay              the address, then it stays until it is stopped (5 minutes at most)
//!   die <ms> [code]   the address, then it stops after <ms> with <code> (1)
//!   offline [code]    what the real one writes with no internet (no address, api.trycloudflare.com named), and stops
//!   fail [code]       an ERR line and no address, and stops
//!   silent            no address, and it stays
//! A line `watch <host:port>` there: it connects, says `pid <n>`, an `arg <a>` line for each argument, `address <url>`
//! when it gives one, then `ready`, and keeps the connection open while it runs (so the test sees it end). It stops when
//! the test closes it, so none is left running after the tests.
//! Only the standard library: the tests can build it with rustc alone.
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::exit;
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TS: &str = "2026-12-21T10:00:00Z";

fn say(text: &str) {
    let mut e = std::io::stderr();
    let _ = e.write_all(text.as_bytes());
    let _ = e.flush();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let (config, url) = (after("--config").unwrap_or_default(), after("--url").unwrap_or_default());
    let mut mode = std::env::var("FAKE_CLOUDFLARED").unwrap_or_default();
    let mut watch = None;
    if let Some(dir) = Path::new(&config).parent() {
        if let Ok(t) = std::fs::read_to_string(dir.join("fake-cloudflared.txt")) {
            for line in t.lines().map(str::trim).filter(|l| !l.is_empty()) {
                match line.strip_prefix("watch ") {
                    Some(w) => watch = Some(w.trim().to_string()),
                    None => mode = line.to_string(),
                }
            }
        }
    }
    let words: Vec<&str> = mode.split_whitespace().collect();
    let kind = words.first().copied().unwrap_or("stay");
    let num = |i: usize, d: u64| words.get(i).and_then(|w| w.parse::<u64>().ok()).unwrap_or(d);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    let name = format!("quiet-river-{}-{}", std::process::id(), nanos % 100_000);
    let gives = matches!(kind, "stay" | "die");

    if let Some(w) = watch {
        let Ok(mut s) = TcpStream::connect(&w) else { exit(2) };
        let mut hello = format!("pid {}\n", std::process::id());
        for a in &args {
            hello += &format!("arg {a}\n");
        }
        if gives {
            hello += &format!("address https://{name}.trycloudflare.com\n");
        }
        hello += "ready\n";
        let _ = s.write_all(hello.as_bytes());
        // the test gone: this goes too
        std::thread::spawn(move || {
            let mut b = [0u8; 64];
            loop {
                match s.read(&mut b) {
                    Ok(0) | Err(_) => exit(0),
                    Ok(_) => {}
                }
            }
        });
    }

    say(&format!(
        "{TS} INF Thank you for trying Cloudflare Tunnel. Doing so, without a Cloudflare account, is a quick way to experiment \
         and try it out. However, be aware that these account-less Tunnels have no uptime guarantee, are subject to the \
         Cloudflare Online Services Terms of Use (https://www.cloudflare.com/website-terms/), and Cloudflare reserves the \
         right to investigate your use of Tunnels for violations of such terms. If you intend to use Tunnels in production \
         you should use a pre-created named tunnel by following: https://developers.cloudflare.com/cloudflare-one/connections/connect-apps\n"
    ));
    say(&format!("{TS} INF Requesting new quick Tunnel on trycloudflare.com...\n"));
    match kind {
        "offline" => {
            sleep(Duration::from_millis(50));
            say("failed to request quick Tunnel: Post \"https://api.trycloudflare.com/tunnel\": dial tcp: lookup api.trycloudflare.com: no such host\n");
            exit(num(1, 1) as i32);
        }
        "fail" => {
            say(&format!("{TS} ERR Couldn't start tunnel error=\"failed to unmarshal quick Tunnel: unexpected end of JSON input\"\n"));
            exit(num(1, 1) as i32);
        }
        "silent" => {}
        _ => {
            let edge = format!("{TS} INF +{}+\n", "-".repeat(92));
            say(&edge);
            say(&format!("{TS} INF |  {:<88}  |\n", "Your quick Tunnel has been created! Visit it at (it may take some time to be reachable):"));
            // (the address in two pieces, as a pipe may give it)
            let line = format!("{TS} INF |  {:<88}  |\n", format!("https://{name}.trycloudflare.com"));
            let cut = line.find("https://").map(|i| i + 14).unwrap_or(0);
            say(&line[..cut]);
            sleep(Duration::from_millis(30));
            say(&line[cut..]);
            say(&edge);
            say(&format!("{TS} INF Version 2025.11.1 (Checksum 0000000000000000000000000000000000000000000000000000000000000000)\n"));
            say(&format!("{TS} INF Settings: map[config:{config} no-autoupdate:true url:{url}]\n"));
            say(&format!("{TS} INF Generated Connector ID: 00000000-0000-0000-0000-000000000000\n"));
            say(&format!("{TS} INF Initial protocol quic\n"));
            say(&format!("{TS} INF Starting metrics server on 127.0.0.1:20241/metrics\n"));
            say(&format!("{TS} INF Registered tunnel connection connIndex=0 event=0 ip=198.41.200.13 location=fra08 protocol=quic\n"));
        }
    }
    if kind == "die" {
        sleep(Duration::from_millis(num(1, 0)));
        say(&format!("{TS} ERR Connection terminated error=\"connection with edge closed\" connIndex=0\n"));
        exit(num(2, 1) as i32);
    }
    sleep(Duration::from_secs(300));
}

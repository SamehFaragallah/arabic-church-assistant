//! The Bibles as the program ships them (tools/package.ps1, 21 Dec 2026): packed, `data\<name>.gz` (gzip, the highest
//! level). The server finds them, reads them (the phone's Bible picker) and hands them out (`/api/bible/ar|en`): packed
//! to a client that takes gzip (browsers), unpacked to one that does not (the app's own client), the same bytes as the
//! plain file either way; a plain file is still taken first where both are; a damaged packed copy is passed over.
mod common;
use aca_server::{Server, StartOptions};
use aca_text::Bible;
use common::*;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde_json::json;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SIX: [&str; 6] = ["ar_vandyke.json", "ar_svd.json", "en_kjv.json", "en_bsb.json", "en_web.json", "en_asv.json"];

fn gzip(b: &[u8]) -> Vec<u8> {
    let mut e = GzEncoder::new(Vec::new(), Compression::best());
    e.write_all(b).unwrap();
    e.finish().unwrap()
}
fn gunzip(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    GzDecoder::new(b).read_to_end(&mut out).unwrap();
    out
}
fn plain(name: &str) -> Vec<u8> {
    std::fs::read(common::root().join("data").join(name)).unwrap()
}

/// An app folder as the package makes it: the pages of web\ and the six Bibles packed (with `both`, plain beside them)
fn app_folder(name: &str, both: bool) -> PathBuf {
    let root = scratch(name);
    std::fs::create_dir_all(root.join("web")).unwrap();
    for f in ["remote.html", "i18n.js", "qr.js", "display.html"] {
        std::fs::copy(common::root().join("web").join(f), root.join("web").join(f)).unwrap();
    }
    std::fs::create_dir_all(root.join("data")).unwrap();
    for f in SIX {
        let b = plain(f);
        std::fs::write(root.join("data").join(format!("{f}.gz")), gzip(&b)).unwrap();
        if both {
            std::fs::write(root.join("data").join(f), &b).unwrap();
        }
    }
    root
}

fn serve(root: &Path, data: PathBuf) -> (Arc<Server>, u16) {
    let s = Server::new(root.to_path_buf(), data, Arc::new(FakeSpeech::default()), vec![]);
    let st = s
        .start(StartOptions { host: "127.0.0.1".parse().unwrap(), port: 0, port_tries: 0, https_port: None, tunnel: false, speech: true })
        .unwrap();
    (s, st.port)
}

/// Arabic letters only: no tashkeel, alef wasla as alef (the Van Dyke copy has the full printed marks)
fn bare(t: &str) -> String {
    t.chars().filter(|c| !matches!(*c as u32, 0x064B..=0x065F | 0x0670)).map(|c| if c == '\u{0671}' { 'ا' } else { c }).collect()
}

/// Every verse there is: (book, chapter) -> verse count, summed
fn verses(b: &Bible) -> i64 {
    let mut n = 0;
    for book in 1..=66 {
        for ch in 1..=150 {
            let c = b.verse_count(book, ch);
            if c == 0 {
                break;
            }
            n += c;
        }
    }
    n
}

#[test]
fn packed_bibles_found_read_and_handed_out() {
    let root = app_folder("bibles-packed", false);
    let (s, port) = serve(&root, scratch("bibles-packed-data"));
    // found: the status the pages read
    let st = http(port, "GET", "/api/status", b"", &[]).json();
    assert_eq!(st["bibles"], json!({ "ar": "full", "en": true }), "{}", st["bibles"]);
    assert_eq!(st["english"], json!({ "kjv": true, "bsb": true, "web": true, "asv": true }));
    for (path, file) in [
        ("/api/bible/ar", "ar_vandyke.json"),
        ("/api/bible/en?v=kjv", "en_kjv.json"),
        ("/api/bible/en?v=bsb", "en_bsb.json"),
        ("/api/bible/en?v=web", "en_web.json"),
        ("/api/bible/en?v=asv", "en_asv.json"),
    ] {
        let want = plain(file);
        // a browser: packed on the wire, the same bytes once unpacked
        let r = http(port, "GET", path, b"", &[("Accept-Encoding", "gzip, deflate, br")]);
        assert_eq!(r.status, 200, "{path}");
        assert_eq!(r.header("Content-Encoding"), "gzip", "{path}");
        assert_eq!(r.header("X-Bible-Edition"), file, "{path}");
        assert!(r.body.len() * 3 < want.len(), "{path}: {} bytes packed", r.body.len());
        assert!(gunzip(&r.body) == want, "{path}: unpacked differs");
        // the app's own client (no Accept-Encoding) and one that refuses gzip: the plain bytes
        for h in [vec![], vec![("Accept-Encoding", "gzip;q=0, identity")]] {
            let r = http(port, "GET", path, b"", &h);
            assert_eq!((r.status, r.header("Content-Encoding").as_str()), (200, ""), "{path} {h:?}");
            assert_eq!(r.header("X-Bible-Edition"), file);
            assert!(r.body == want, "{path} {h:?}: body differs");
        }
    }
    // the same verses as the plain files (all six): their count and some known ones, Arabic and English
    for f in SIX {
        let packed = String::from_utf8(gunzip(&std::fs::read(root.join("data").join(format!("{f}.gz"))).unwrap())).unwrap();
        let (p, q) = (Bible::from_json(packed.trim_start_matches('\u{FEFF}')).unwrap(), {
            let t = String::from_utf8(plain(f)).unwrap();
            Bible::from_json(t.trim_start_matches('\u{FEFF}')).unwrap()
        });
        let n = verses(&p);
        assert!(n > 30_000, "{f}: {n} verses");
        assert_eq!(n, verses(&q), "{f}");
        for (b, c, v) in [(1, 1, 1), (19, 23, 1), (43, 3, 16), (66, 22, 21)] {
            let got = p.verse(b, c, v).unwrap_or("");
            assert!(!got.is_empty(), "{f} {b}:{c}:{v}");
            assert_eq!(Some(got), q.verse(b, c, v), "{f} {b}:{c}:{v}");
        }
        let john = p.verse(43, 3, 16).unwrap_or("");
        assert!(if f.starts_with("ar") { bare(john).contains("الله") } else { john.contains("God") }, "{f}: {john}");
    }
    // read where it is opened: the phone's Bible picker (John 3, from the packed Arabic Bible)
    let pin = s.remote_pin();
    let r = http(port, "POST", "/api/remote", json!({ "pin": pin, "action": "chapter", "book": 43, "chapter": 3 }).to_string().as_bytes(),
        &[("Content-Type", "application/json")]);
    let v = r.json();
    let list = v["verses"].as_array().cloned().unwrap_or_default();
    assert_eq!(list.len(), 36, "{}", r.text());
    assert!(bare(list[15].as_str().unwrap_or("")).contains("الله"), "{}", list[15]);
    s.stop();
}

#[test]
fn plain_first_and_a_damaged_packed_copy_passed_over() {
    // both forms beside each other (a church folder updated by the package, which never deletes): the plain one is taken
    let root = app_folder("bibles-both", true);
    let data = scratch("bibles-both-data");
    // a packed copy in the data folder that is not gzip at all: passed over for the app's own
    std::fs::write(data.join("ar_vandyke.json.gz"), vec![b'x'; 200_000]).unwrap();
    let (s, port) = serve(&root, data);
    let r = http(port, "GET", "/api/bible/ar", b"", &[("Accept-Encoding", "gzip")]);
    assert_eq!((r.status, r.header("Content-Encoding").as_str()), (200, ""));
    assert!(r.body == plain("ar_vandyke.json"));
    assert_eq!(r.header("X-Bible-Edition"), "ar_vandyke.json");
    assert_eq!(http(port, "GET", "/api/status", b"", &[]).json()["bibles"]["ar"], json!("full"));
    s.stop();

    // packed only, with a damaged packed copy in the data folder: the app's packed one is taken
    let root = app_folder("bibles-damaged", false);
    let data = scratch("bibles-damaged-data");
    std::fs::write(data.join("ar_vandyke.json.gz"), vec![b'x'; 200_000]).unwrap();
    let (s, port) = serve(&root, data);
    let r = http(port, "GET", "/api/bible/ar", b"", &[]);
    assert_eq!(r.status, 200);
    assert!(r.body == plain("ar_vandyke.json"));
    s.stop();
}

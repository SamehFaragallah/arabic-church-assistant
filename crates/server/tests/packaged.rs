//! The program people get (tools/package.ps1) has `web\` but no `web-dev\` beside it: the bare address a phone or another
//! computer opens must land on the phone remote, not on "Not found".
mod common;
use aca_server::{Server, StartOptions};
use common::*;
use std::io::Write;
use std::sync::Arc;

#[test]
fn bare_address_of_a_packaged_app() {
    // an app folder as the package makes it: the pages of web\ only
    let root = scratch("packaged-root");
    let web = root.join("web");
    std::fs::create_dir_all(&web).unwrap();
    for f in ["remote.html", "i18n.js", "qr.js", "display.html"] {
        std::fs::copy(common::root().join("web").join(f), web.join(f)).unwrap();
    }
    // and the Bibles packed, as the package ships them (data\<name>.gz, nothing plain)
    std::fs::create_dir_all(root.join("data")).unwrap();
    for f in ["ar_vandyke.json", "ar_svd.json", "en_kjv.json", "en_bsb.json", "en_web.json", "en_asv.json"] {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        e.write_all(&std::fs::read(common::root().join("data").join(f)).unwrap()).unwrap();
        std::fs::write(root.join("data").join(format!("{f}.gz")), e.finish().unwrap()).unwrap();
    }
    let data = scratch("packaged-data");
    let s = Server::new(root.clone(), data, Arc::new(FakeSpeech::default()), vec![]);
    let st = s
        .start(StartOptions { host: "127.0.0.1".parse().unwrap(), port: 0, port_tries: 0, https_port: None, tunnel: false, speech: true })
        .unwrap();
    let status = http(st.port, "GET", "/api/status", b"", &[]).json();
    assert_eq!(status["bibles"], serde_json::json!({ "ar": "full", "en": true }));
    let r = http(st.port, "GET", "/", b"", &[]);
    assert_eq!(r.status, 302, "{}", r.text());
    assert_eq!(r.header("Location"), "/remote");
    assert_eq!(http(st.port, "HEAD", "/", b"", &[]).status, 302);
    // where it leads: the phone remote's page
    let r = http(st.port, "GET", "/remote", b"", &[]);
    assert_eq!(r.status, 200);
    assert!(r.header("Content-Type").starts_with("text/html") && r.text().contains("<html"));
    // the other pages are as before; the old console's own pages are not there
    assert_eq!(http(st.port, "GET", "/display", b"", &[]).status, 200);
    assert_eq!(http(st.port, "GET", "/settings", b"", &[]).status, 404);
    assert_eq!(http(st.port, "GET", "/app.js", b"", &[]).status, 404);
    assert_eq!(http(st.port, "POST", "/", b"", &[]).status, 404);
    s.stop();

    // the developer's folder (web-dev\ there; it is not in the repository): "/" is still the old console page
    if !std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web-dev").is_dir() {
        return;
    }
    let t = start("packaged-dev");
    let r = t.get("/");
    assert_eq!(r.status, 200);
    assert!(r.text().contains("<html"));
    t.s.stop();
}

//! Reports to the developer (src/reports.rs): test/reports.test.js ported whole, the old functions and three whole
//! sender runs compared with the JS (tests/js/dump_reports.js -> tests/data/reports_js.json), and the reporter, the
//! sender and the sender's own process against a stand-in for the developer's server on 127.0.0.1 (never the real one).
mod common;
use aca_host::{Module, Request};
use aca_net::reports::{self, Reporter, ReporterOptions, Sender, SenderArgs};
use common::{Hit, Reply, StandIn, TestHost, scratch};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as f64
}
fn sha(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}
fn b64d(s: &str) -> Vec<u8> {
    let v = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let s: Vec<u8> = s.bytes().filter(|c| *c != b'=').collect();
    let mut out = vec![];
    for c in s.chunks(4) {
        let n = c.iter().enumerate().fold(0u32, |n, (i, &x)| n | (u32::from(v(x)) << (18 - 6 * i)));
        out.extend_from_slice(&n.to_be_bytes()[1..c.len()]);
    }
    out
}
fn gunzip(b: &[u8]) -> String {
    let mut s = String::new();
    flate2::read::GzDecoder::new(b).read_to_string(&mut s).unwrap();
    s
}
fn dump() -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/reports_js.json");
    serde_json::from_slice(&std::fs::read(p).expect("tests/data/reports_js.json (node crates/net/tests/js/dump_reports.js)")).unwrap()
}
fn pieces() -> Vec<Vec<u8>> {
    dump()["pieces"].as_array().unwrap().iter().map(|p| b64d(p.as_str().unwrap())).collect()
}
fn read(p: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}
fn write(p: &Path, v: &Value) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, v.to_string()).unwrap();
}
fn crc_of(page: &[u8]) -> (u32, u32) {
    let mut c = page.to_vec();
    let want = u32::from_le_bytes(c[22..26].try_into().unwrap());
    c[22..26].copy_from_slice(&[0; 4]);
    (reports::ogg_crc(&c), want)
}
// the PC's clock as the old test named recordings
fn name_of(t: f64) -> String {
    // (the name whose time on this PC's clock is t, found through began_of itself)
    let secs = (t / 1000.0).floor();
    let mut best = String::new();
    for off in -14 * 60..=14 * 60 {
        let l = secs + f64::from(off) * 60.0;
        let days = (l / 86400.0).floor() as i64;
        let rem = (l - days as f64 * 86400.0) as i64;
        let (y, m, dd) = civil(days);
        let n = format!("{y}-{m:02}-{dd:02}_{:02}{:02}{:02}.ogg", rem / 3600, rem / 60 % 60, rem % 60);
        if reports::began_of(&n) == secs * 1000.0 {
            best = n;
            break;
        }
    }
    best
}
fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

// ------------------------------------------------------------------------------------------------ the server, here
#[derive(Default)]
struct Pi {
    mode: String,
    not_accepting: bool,
    /// The next POST /reports answered 429 with this Retry-After ("" none).
    full: Option<String>,
    /// The next POST /reports answered 500 this many times.
    fail: usize,
    /// Reports taken a day from one place, except these installs (the church laptop's).
    day_limit: Option<(usize, HashSet<String>)>,
    taken: usize,
    reports: Vec<(String, Value, Vec<Value>)>,
    files: HashMap<String, HashMap<String, Vec<u8>>>,
    feedback: Option<Reply>,
}

fn json_reply(status: u16, v: Value) -> Reply {
    Reply { status, headers: vec![("Content-Type".into(), "application/json".into())], body: v.to_string().into_bytes(), delay_ms: 0 }
}

fn pi(state: Arc<Mutex<Pi>>) -> StandIn {
    StandIn::start(move |h: &Hit| {
        let mut p = state.lock().unwrap();
        let path = h.url.split('?').next().unwrap_or("").to_string();
        let seg: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        match (h.method.as_str(), seg.as_slice()) {
            ("GET", ["status"]) => json_reply(200, json!({ "accepting": !p.not_accepting, "mode": if p.mode.is_empty() { "full" } else { &p.mode } })),
            ("POST", ["feedback"]) => p.feedback.take().unwrap_or_else(|| json_reply(200, json!({ "ok": true }))),
            ("POST", ["reports"]) => {
                if let Some(r) = p.full.take() {
                    let reply = json_reply(429, json!({ "detail": "Too many reports today." }));
                    return if r.is_empty() { reply } else { reply.header("Retry-After", &r) };
                }
                if p.fail > 0 {
                    p.fail -= 1;
                    return json_reply(500, json!({ "detail": "disk full" }));
                }
                let j: Value = serde_json::from_slice(&h.body).unwrap();
                let install = j["meta"]["app"]["install"].as_str().unwrap_or("").to_string();
                if let Some((n, free)) = &p.day_limit {
                    if !free.contains(&install) && p.taken >= *n {
                        return json_reply(429, json!({ "detail": "Too many reports today." })).header("Retry-After", "7200");
                    }
                }
                p.taken += 1;
                let id = format!("r{}", p.reports.len() + 1);
                p.reports.push((id.clone(), j["meta"].clone(), j["files"].as_array().cloned().unwrap_or_default()));
                p.files.insert(id.clone(), HashMap::new());
                json_reply(201, json!({ "accepting": true, "id": id, "token": format!("tok-{id}"), "complete": false }))
            }
            ("GET", ["reports", id, "files"]) => {
                let Some((_, _, files)) = p.reports.iter().find(|r| r.0 == *id) else { return json_reply(404, json!({ "detail": "no" })) };
                let got = &p.files[*id];
                let received: serde_json::Map<String, Value> = files
                    .iter()
                    .map(|f| {
                        let n = f["name"].as_str().unwrap().to_string();
                        let len = got.get(&n).map_or(0, Vec::len);
                        (n, json!(len))
                    })
                    .collect();
                json_reply(200, json!({ "complete": false, "received": received }))
            }
            ("PUT", ["reports", id, "files", name]) => {
                let f = p.files.get_mut(*id).unwrap().entry(name.to_string()).or_default();
                f.extend_from_slice(&h.body);
                json_reply(200, json!({ "received": f.len() }))
            }
            ("POST", ["reports", _, "done"]) => json_reply(200, json!({ "ok": true })),
            _ => json_reply(404, json!({ "detail": "no" })),
        }
    })
}

fn sender(data: &Path, base: &str) -> Sender {
    let mut a = SenderArgs::new(data, data.join("settings.json"), base);
    a.version = "0.0.0-test".into();
    a.root = Some(data.to_path_buf());
    a.computer_details = false;
    Sender::new(a)
}

fn log_lines(data: &Path) -> Vec<String> {
    let mut out = vec![];
    for e in std::fs::read_dir(data.join("logs")).into_iter().flatten().flatten() {
        out.extend(std::fs::read_to_string(e.path()).unwrap_or_default().lines().map(|l| l.get(14..).unwrap_or(l).to_string()));
    }
    out
}

// ------------------------------------------------------------------------------------------------ test/reports.test.js
#[test]
fn the_checksum_is_oggs() {
    for b in pieces() {
        for p in reports::ogg_pages(&b).unwrap() {
            let (c, w) = crc_of(p.page);
            assert_eq!(c, w);
        }
    }
}

#[test]
fn one_stream_headers_once_one_serial_pages_numbered_on_end_marked_once() {
    let j = reports::join_ogg(&pieces()).unwrap();
    let jp = reports::ogg_pages(&j.buf).unwrap();
    assert_eq!(jp.iter().filter(|p| p.flags & 2 != 0).count(), 1);
    assert_eq!(jp.iter().filter(|p| p.flags & 4 != 0).count(), 1);
    assert!(jp[jp.len() - 1].flags & 4 != 0);
    assert_eq!(jp.iter().map(|p| &p.page[14..18]).collect::<HashSet<_>>().len(), 1);
    for (i, p) in jp.iter().enumerate() {
        assert_eq!(u32::from_le_bytes(p.page[18..22].try_into().unwrap()) as usize, i);
        let (c, w) = crc_of(p.page);
        assert_eq!(c, w);
    }
    let heads = jp.iter().filter(|p| p.body.len() >= 8 && (&p.body[..8] == b"OpusTags" || &p.body[..8] == b"OpusHead")).count();
    assert_eq!(heads, 2);
}

#[test]
fn positions_only_rise_and_the_whole_is_as_long_as_the_pieces() {
    let (ps, dir) = (pieces(), scratch("rep-len"));
    let j = reports::join_ogg(&ps).unwrap();
    let mut last = -1i64;
    for p in reports::ogg_pages(&j.buf).unwrap() {
        if p.granule != -1 {
            assert!(p.granule >= last);
            last = p.granule;
        }
    }
    let total: f64 = ps
        .iter()
        .enumerate()
        .map(|(k, b)| {
            let f = dir.join(format!("piece-{k}.ogg"));
            std::fs::write(&f, b).unwrap();
            reports::ogg_seconds(&f)
        })
        .sum();
    assert!((j.seconds - total).abs() < 0.1, "{} s joined, {total} s in the pieces", j.seconds);
    let f = dir.join("joined.ogg");
    std::fs::write(&f, &j.buf).unwrap();
    assert!((reports::ogg_seconds(&f) - j.seconds).abs() < 0.05);
}

#[test]
fn each_pieces_place_in_the_whole() {
    let j = reports::join_ogg(&pieces()).unwrap();
    assert_eq!(j.offsets[0], 0.0);
    assert!((j.offsets[1] - 2.0).abs() < 0.03 && (j.offsets[2] - 3.48).abs() < 0.03, "{:?}", j.offsets);
}

#[test]
fn what_is_not_an_ogg_opus_recording_is_not_joined() {
    let ps = pieces();
    assert!(reports::join_ogg(&[ps[0].clone(), b"not a recording at all, not even close to one".to_vec()]).is_err());
}

// a copy of the app's data folder: three pieces, one after another, waiting to be sent as 3.4.16 left them
#[test]
fn sending_as_the_old_test_did() {
    let (ps, data) = (pieces(), scratch("rep-old"));
    let state = Arc::new(Mutex::new(Pi::default()));
    let srv = pi(state.clone());
    let f = reports::places(&data);
    for d in ["recordings", "history", "logs"] {
        std::fs::create_dir_all(data.join(d)).unwrap();
    }
    std::fs::write(data.join("settings.json"), "{}").unwrap();
    write(&f.state, &json!({ "install": "0123456789abcdef", "since": 1 }));
    let t0 = ((now() - 3_600_000.0) / 1000.0).floor() * 1000.0;
    let (mut at, mut files, mut rows) = (t0, vec![], vec![]);
    for (k, s) in [1.98, 1.46, 2.48].iter().enumerate() {
        let began = (at / 1000.0).floor() * 1000.0;
        let file = name_of(began);
        std::fs::write(data.join("recordings").join(&file), &ps[k]).unwrap();
        let item = json!({ "key": format!("rec:{file}"), "kind": "recording", "file": file, "began": began, "ended": began + s * 1000.0,
            "seconds": s, "added": began + s * 1000.0 + 50.0, "tries": 5, "next": 0 });
        write(&f.queue.join(format!("rec_{file}.json")), &item);
        rows.push(json!({ "t": began + 600.0, "type": "heard", "text": format!("sentence {}", k + 1), "rec": file, "at": 0.5 }).to_string());
        files.push(file);
        at = began + s * 1000.0 + 150.0;
    }
    rows.push(json!({ "t": at, "type": "shown", "ref": "John 3:16", "why": "auto" }).to_string());
    let day = &files[0][..10];
    std::fs::write(data.join("history").join(format!("{day}.jsonl")), rows.join("\n") + "\n").unwrap();
    std::fs::write(data.join("logs").join(format!("{day}.log")), "a line\n").unwrap();
    let joined = reports::join_ogg(&ps).unwrap();

    // the server saying no more today: everything waits, nothing counted as failed, nothing tried again meanwhile
    state.lock().unwrap().full = Some("600".into());
    sender(&data, &srv.url).run_all().unwrap();
    let full = read(&f.full);
    let until = full["until"].as_f64().unwrap();
    assert!(until > now() + 590_000.0 && until < now() + 610_000.0, "waits what the server said (600 s)");
    let q: Vec<_> = std::fs::read_dir(&f.queue).unwrap().flatten().map(|e| e.path()).collect();
    assert_eq!(q.len(), 1, "the three pieces wait as one: {q:?}");
    let item = read(&q[0]);
    assert!(item.get("tries").is_none() && item.get("error").is_none(), "not counted as a failure");
    assert!(state.lock().unwrap().reports.is_empty());
    let before = srv.count();
    sender(&data, &srv.url).run_all().unwrap();
    assert_eq!(srv.count(), before, "a sender started meanwhile asks nothing");
    std::fs::remove_file(&f.full).unwrap();

    // the pieces go as one report: one recording, each sentence placed in it
    sender(&data, &srv.url).run_all().unwrap();
    let st = state.lock().unwrap();
    assert_eq!(st.reports.len(), 1);
    let (id, meta, _) = &st.reports[0];
    let rep = &meta["report"];
    assert_eq!(rep["file"], json!(files[0]));
    assert_eq!(rep["parts"].as_array().unwrap().iter().map(|x| x["file"].clone()).collect::<Vec<_>>(), files.iter().map(|f| json!(f)).collect::<Vec<_>>());
    assert_eq!(rep["parts"][0]["at"], json!(0));
    assert!((rep["seconds"].as_f64().unwrap() - joined.seconds).abs() < 0.11);
    assert_eq!(meta["summary"]["heard"], json!(3));
    assert_eq!(st.files[id]["recording.ogg"], joined.buf, "the joined recording, as joined here");
    let hist = gunzip(&st.files[id]["history.jsonl.gz"]);
    let heard: Vec<Value> = hist.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).filter(|h| h["type"] == "heard").collect();
    assert!(heard.iter().all(|h| h["rec"] == json!(files[0])));
    for (k, h) in heard.iter().enumerate() {
        assert!((h["at"].as_f64().unwrap() - (rep["parts"][k]["at"].as_f64().unwrap() + 0.5)).abs() < 0.011);
    }
    drop(st);
    assert_eq!(std::fs::read_dir(&f.queue).unwrap().count(), 0, "nothing left to send");
    let done = read(&f.done);
    let how = |h: &str| done.as_array().unwrap().iter().filter(|d| d["how"] == h).count();
    assert_eq!((how("joined"), how("sent")), (3, 1));
    assert!(!f.work.join(format!("rec_{}_2", files[0])).exists(), "the joined recording is cleared once sent");

    // the pieces are not found again and sent on their own (after the app closes)
    let before = state.lock().unwrap().reports.len();
    for file in &files {
        let fh = std::fs::OpenOptions::new().write(true).open(data.join("recordings").join(file)).unwrap();
        fh.set_modified(SystemTime::now() - Duration::from_secs(600)).unwrap();
    }
    let mut a = SenderArgs::new(&data, data.join("settings.json"), &srv.url);
    (a.scan, a.closing, a.computer_details) = (true, true, false);
    Sender::new(a).run_all().unwrap();
    assert_eq!(state.lock().unwrap().reports.len(), before);
}

// ------------------------------------------------------------------------------------------------ against the JS
// the days and times depend on this PC's clock: compared only where the offsets are the old dump's
fn same_clock(d: &Value) -> bool {
    let ok = d["sender"]["offsets"].as_array().unwrap().iter().all(|o| {
        let (t, off) = (o[0].as_f64().unwrap(), o[1].as_i64().unwrap());
        let l = (t / 1000.0) as i64 + off * 60;
        let (days, s) = (l.div_euclid(86400), l.rem_euclid(86400));
        let (y, m, dd) = civil(days);
        let h = s / 3600;
        let clock = format!("{}:{:02}:{:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, s / 60 % 60, s % 60, if h < 12 { "AM" } else { "PM" });
        reports::time_string(t) == clock && reports::days_of(t, t) == vec![format!("{y}-{m:02}-{dd:02}")]
    });
    if !ok {
        eprintln!("(this PC's clock is not the one the JS was dumped on: the clock's checks are left out)");
    }
    ok
}

#[test]
fn the_old_functions_answer_as_the_js() {
    let d = dump();
    let get = |n: &str| -> Vec<u8> {
        let ps = pieces();
        let head = |b: &[u8]| b.windows(8).position(|w| w == b"OpusHead").unwrap();
        match n {
            "p0" | "p1" | "p2" => ps[n[1..].parse::<usize>().unwrap()].clone(),
            "stereo" => {
                let mut c = ps[1].clone();
                let h = head(&c);
                c[h + 9] = 2;
                c
            }
            "notOpus" => {
                let mut c = ps[0].clone();
                let h = head(&c);
                c[h + 7] = 0x58;
                c
            }
            "junk" => b"not a recording at all, not even close to one".to_vec(),
            cut => {
                let lens = [27, 100, 500, 4000, ps[2].len() - 1, ps[2].len() - 30];
                ps[2][..lens[cut[5..].parse::<usize>().unwrap()]].to_vec()
            }
        }
    };
    for c in d["crc"].as_array().unwrap() {
        assert_eq!(reports::ogg_crc(&b64d(c["b64"].as_str().unwrap())), c["crc"].as_u64().unwrap() as u32);
    }
    for (k, pages) in d["pages"].as_array().unwrap().iter().enumerate() {
        let b = &pieces()[k];
        let mine: Vec<Value> = reports::ogg_pages(b)
            .unwrap()
            .iter()
            .map(|p| json!({ "flags": p.flags, "granule": p.granule.to_string(), "laces": p.laces.len(), "body": p.body.len(), "page": p.page.len() }))
            .collect();
        assert_eq!(&Value::Array(mine), pages);
    }
    for j in d["join"].as_array().unwrap() {
        let names: Vec<&str> = j["names"].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect();
        let bufs: Vec<Vec<u8>> = names.iter().map(|n| get(n)).collect();
        match (reports::join_ogg(&bufs), j.get("error")) {
            (Ok(r), None) => {
                assert_eq!(sha(&r.buf), j["sha256"].as_str().unwrap(), "{names:?}");
                let want: Vec<f64> = j["offsets"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
                assert_eq!(r.offsets, want, "{names:?}");
                assert_eq!(r.seconds, j["seconds"].as_f64().unwrap(), "{names:?}");
            }
            (Err(e), Some(w)) => {
                if !w.as_str().unwrap().starts_with("Cannot read") {
                    assert_eq!(e, w.as_str().unwrap(), "{names:?}");
                }
            }
            (r, w) => panic!("{names:?}: {:?} where the JS said {w:?}", r.map(|r| r.seconds)),
        }
    }
    let dir = scratch("rep-secs");
    for s in d["seconds"].as_array().unwrap() {
        let n = s[0].as_str().unwrap();
        let b = match n {
            "joined" => reports::join_ogg(&pieces()).unwrap().buf,
            "empty" => vec![],
            n => get(n),
        };
        let f = dir.join(format!("{n}.ogg"));
        std::fs::write(&f, b).unwrap();
        assert_eq!(reports::ogg_seconds(&f), s[1].as_f64().unwrap(), "{n}");
    }
    if !same_clock(&d) {
        return;
    }
    for b in d["began"].as_array().unwrap() {
        assert_eq!(reports::began_of(b[0].as_str().unwrap()), b[1].as_f64().unwrap(), "{}", b[0]);
    }
    for x in d["days"].as_array().unwrap() {
        assert_eq!(json!(reports::days_of(x[0].as_f64().unwrap(), x[1].as_f64().unwrap())), x[2], "{x}");
    }
    for t in d["times"].as_array().unwrap() {
        assert_eq!(reports::time_string(t[0].as_f64().unwrap()), t[1].as_str().unwrap());
    }
}

#[test]
fn three_sender_runs_send_what_the_js_sent() {
    let d = dump();
    if !same_clock(&d) {
        return;
    }
    let s = &d["sender"];
    for run in s["runs"].as_array().unwrap() {
        let mode = run["mode"].as_str().unwrap();
        let data = scratch(&format!("rep-js-{mode}"));
        for (p, b) in s["files"].as_object().unwrap() {
            let f = data.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, b64d(b.as_str().unwrap())).unwrap();
        }
        let state = Arc::new(Mutex::new(Pi { mode: mode.into(), ..Pi::default() }));
        let srv = pi(state.clone());
        let mut a = SenderArgs::new(&data, data.join("settings.json"), &srv.url);
        (a.version, a.root, a.computer_details) = ("0.0.0-test".into(), Some(data.join("root")), false);
        Sender::new(a).run_all().unwrap();
        // what the server was asked, in order, with its headers and bodies
        let hits = srv.hits();
        let want = run["requests"].as_array().unwrap();
        assert_eq!(hits.len(), want.len(), "{mode}: {:?}", hits.iter().map(|h| format!("{} {}", h.method, h.url)).collect::<Vec<_>>());
        for (h, w) in hits.iter().zip(want) {
            let what = format!("{mode}: {} {}", h.method, h.url);
            assert_eq!(json!(h.method), w["method"], "{what}");
            assert_eq!(json!(h.url), w["url"], "{what}");
            assert_eq!(h.header("x-aca-key").map(str::to_string), w["key"].as_str().map(str::to_string), "{what}");
            assert_eq!(h.header("x-upload-token").map(str::to_string), w["token"].as_str().map(str::to_string), "{what}");
            assert_eq!(h.header("content-type").map(str::to_string), w["type"].as_str().map(str::to_string), "{what}");
            // (recorded on Windows; only a Mac on the recording's clock comes this far: the first one did on 24 Dec 2026)
            let here = if cfg!(target_os = "macos") { "(darwin)" } else if cfg!(windows) { "(win32)" } else { "(linux)" };
            assert_eq!(h.header("user-agent").map(str::to_string), w["agent"].as_str().map(|a| a.replace("(win32)", here)), "{what}");
            // (gzip's own bytes differ from zlib's: what they hold is compared below)
            let packed = |v: &mut Value| {
                for f in v.get_mut("files").and_then(Value::as_array_mut).into_iter().flatten() {
                    if f["name"].as_str().unwrap().ends_with(".gz") {
                        f["size"] = json!(0);
                        f["sha256"] = json!("");
                    }
                }
            };
            if let Some(j) = w.get("json") {
                let mut mine: Value = serde_json::from_slice(&h.body).unwrap();
                if let Some(m) = mine.get_mut("meta").and_then(Value::as_object_mut) {
                    m.shift_remove("computer");
                }
                let mut j = j.clone();
                packed(&mut mine);
                packed(&mut j);
                assert_eq!(mine, j, "{what}");
                assert_eq!(serde_json::to_string(&mine).unwrap(), serde_json::to_string(&j).unwrap(), "{what}: the same order");
            } else if h.url.contains(".gz?") {
                assert_eq!(h.url.split('?').nth(1), Some("offset=0"), "{what}");
            } else if let Some(n) = w.get("size") {
                assert_eq!(json!(h.body.len()), *n, "{what}");
                assert_eq!(json!(sha(&h.body)), w["sha256"], "{what}");
            }
        }
        // what it got, unpacked
        let st = state.lock().unwrap();
        for g in run["got"].as_array().unwrap() {
            let id = g["id"].as_str().unwrap();
            for f in g["files"].as_array().unwrap() {
                let b = &st.files[id][f["name"].as_str().unwrap()];
                match f.get("text") {
                    Some(t) => assert_eq!(gunzip(b), t.as_str().unwrap(), "{mode} {id} {}", f["name"]),
                    None => assert_eq!(json!(sha(b)), f["sha256"], "{mode} {id}"),
                }
            }
        }
        let done: Vec<Value> = read(&data.join("reports/done.json"))
            .as_array()
            .unwrap()
            .iter()
            .map(|d| {
                let mut d = d.clone();
                d.as_object_mut().unwrap().shift_remove("at");
                d
            })
            .collect();
        assert_eq!(json!(done), run["done"], "{mode}");
        assert_eq!(std::fs::read_dir(data.join("reports/queue")).unwrap().count(), 0);
        let logs: Vec<String> = log_lines(&data).into_iter().filter(|l| l.starts_with("report  ")).collect();
        assert_eq!(json!(logs), run["log"], "{mode}");
    }
}

// ------------------------------------------------------------------------------------------------ the server's limits
fn queue_recording(data: &Path, file: &str, piece: &[u8], extra: Value) {
    let f = reports::places(data);
    std::fs::create_dir_all(data.join("recordings")).unwrap();
    std::fs::write(data.join("recordings").join(file), piece).unwrap();
    let began = reports::began_of(file);
    let mut item = json!({ "key": format!("rec:{file}"), "kind": "recording", "file": file, "began": began, "ended": began + 2480.0,
        "seconds": 2.48, "added": now() });
    for (k, v) in extra.as_object().unwrap() {
        item[k] = v.clone();
    }
    write(&f.queue.join(format!("rec_{file}.json")), &item);
}

fn folder(name: &str, install: &str) -> PathBuf {
    let data = scratch(name);
    std::fs::write(data.join("settings.json"), r#"{"sendReports":true}"#).unwrap();
    write(&reports::places(&data).state, &json!({ "install": install, "since": 1 }));
    data
}

#[test]
fn the_daily_limit_waits_and_the_church_laptop_is_not_held() {
    let p3 = &pieces()[2];
    let state = Arc::new(Mutex::new(Pi { day_limit: Some((1, HashSet::from(["0123456789abcdef".to_string()]))), ..Pi::default() }));
    let srv = pi(state.clone());
    // the church laptop: everything goes, past the day's limit
    let laptop = folder("rep-laptop", "0123456789abcdef");
    let other = folder("rep-other", "5a8effdf00000000");
    let t = now() - 7_200_000.0;
    for (k, data) in [&laptop, &other].iter().enumerate() {
        for i in 0..2 {
            queue_recording(data, &name_of(((t + (k * 600_000 + i * 60_000) as f64) / 1000.0).floor() * 1000.0), p3, json!({}));
        }
    }
    sender(&laptop, &srv.url).run_all().unwrap();
    assert_eq!(state.lock().unwrap().reports.len(), 2);
    assert!(state.lock().unwrap().reports.iter().all(|r| r.1["app"]["install"] == "0123456789abcdef"));
    // another computer: one goes, then the server says no more today; it waits what the server said (2 h)
    state.lock().unwrap().taken = 0;
    sender(&other, &srv.url).run_all().unwrap();
    assert_eq!(state.lock().unwrap().reports.len(), 3);
    let f = reports::places(&other);
    let until = read(&f.full)["until"].as_f64().unwrap();
    assert!((until - (now() + 7_200_000.0)).abs() < 10_000.0, "{until}");
    let left: Vec<Value> = std::fs::read_dir(&f.queue).unwrap().flatten().map(|e| read(&e.path())).collect();
    assert_eq!(left.len(), 1, "nothing sent past the limit");
    assert!(left.iter().all(|q| q.get("tries").is_none() && q.get("error").is_none()), "not counted as failures");
    assert!(log_lines(&other).iter().any(|l| l.starts_with(
        "report  The developer's server takes no more reports from here for now (429 Too many reports today.); sending waits until "
    )));
    let n = srv.count();
    sender(&other, &srv.url).run_all().unwrap();
    assert_eq!(srv.count(), n, "nothing asked while it waits");
    // Retry-After kept between 5 minutes and 12 hours; an hour without it
    for (ra, wait) in [("10", 300_000.0), ("100000", 12.0 * 3_600_000.0), ("", 3_600_000.0)] {
        std::fs::remove_file(&f.full).unwrap();
        state.lock().unwrap().full = Some(ra.into());
        sender(&other, &srv.url).run_all().unwrap();
        let until = read(&f.full)["until"].as_f64().unwrap();
        assert!((until - (now() + wait)).abs() < 10_000.0, "Retry-After {ra:?}: {until}");
    }
    // the next day
    std::fs::remove_file(&f.full).unwrap();
    state.lock().unwrap().day_limit = None;
    sender(&other, &srv.url).run_all().unwrap();
    assert_eq!(state.lock().unwrap().reports.len(), 4, "both sent");
    assert_eq!(std::fs::read_dir(&f.queue).unwrap().count(), 0);
}

#[test]
fn a_failure_is_tried_again_soon_then_later_and_not_after_two_weeks() {
    let p3 = &pieces()[2];
    let state = Arc::new(Mutex::new(Pi { fail: 1, ..Pi::default() }));
    let srv = pi(state.clone());
    let data = folder("rep-retry", "0123456789abcdef");
    let file = name_of((now() / 1000.0 - 3600.0).floor() * 1000.0);
    queue_recording(&data, &file, p3, json!({}));
    let f = reports::places(&data);
    let t0 = Instant::now();
    let d2 = data.clone();
    let url = srv.url.clone();
    let run = std::thread::spawn(move || sender(&d2, &url).run_all());
    // tried again 30 s later, in the same run
    let q = f.queue.join(format!("rec_{file}.json"));
    let deadline = Instant::now() + Duration::from_secs(20);
    let item = loop {
        let item = std::fs::read(&q).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or(json!({}));
        if item.get("tries").is_some() || Instant::now() > deadline {
            break item;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(item["tries"], json!(1));
    assert_eq!(item["error"], json!("500 disk full"));
    assert!((item["next"].as_f64().unwrap() - now() - 30_000.0).abs() < 5_000.0);
    assert!(log_lines(&data).contains(&format!(
        "report  Could not send the recording {file} to the developer yet (500 disk full); trying again soon"
    )));
    run.join().unwrap().unwrap();
    assert!(t0.elapsed() >= Duration::from_secs(29), "{:?}", t0.elapsed());
    assert_eq!(state.lock().unwrap().reports.len(), 1);
    assert!(!q.exists());
    // the fourth failure waits half an hour (for a later run); one added more than two weeks ago is given up
    let file2 = name_of((now() / 1000.0 - 1800.0).floor() * 1000.0);
    let file3 = name_of((now() / 1000.0 - 1700.0).floor() * 1000.0);
    queue_recording(&data, &file2, p3, json!({ "tries": 3 }));
    queue_recording(&data, &file3, p3, json!({ "added": now() - 15.0 * 86_400_000.0 }));
    state.lock().unwrap().fail = 2;
    let t1 = Instant::now();
    sender(&data, &srv.url).run_all().unwrap();
    assert!(t1.elapsed() < Duration::from_secs(20), "not waited for");
    let item = read(&f.queue.join(format!("rec_{file2}.json")));
    assert_eq!(item["tries"], json!(4));
    assert!((item["next"].as_f64().unwrap() - now() - 1_800_000.0).abs() < 10_000.0);
    assert!(!f.queue.join(format!("rec_{file3}.json")).exists());
    let done = read(&f.done);
    assert!(done.as_array().unwrap().iter().any(|d| d["file"] == json!(file3) && d["how"] == "not sent in two weeks (500 disk full)"));
    let logs = log_lines(&data);
    assert!(logs.contains(&format!("report  Could not send the recording {file2} to the developer yet (500 disk full); trying again later")));
    assert!(logs.contains(&format!("report  the recording {file3} was not sent: not sent in two weeks (500 disk full)")));
}

#[test]
fn not_taking_drops_it_and_while_the_app_listens_it_goes_gently() {
    let state = Arc::new(Mutex::new(Pi { not_accepting: true, ..Pi::default() }));
    let srv = pi(state.clone());
    let data = folder("rep-gentle", "0123456789abcdef");
    let file = name_of((now() / 1000.0 - 3600.0).floor() * 1000.0);
    let big: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
    queue_recording(&data, &file, &big, json!({}));
    sender(&data, &srv.url).run_all().unwrap();
    assert!(log_lines(&data).contains(&format!("report  The developer is not taking reports now: the recording {file} was not sent")));
    assert_eq!(read(&reports::places(&data).done)[0]["how"], json!("not taking"));
    // the app's own port says it is listening: pieces of 256 KB, about 64 KB a second
    assert_eq!(std::fs::read_dir(reports::places(&data).queue).unwrap().count(), 0);
    let file = name_of((now() / 1000.0 - 3000.0).floor() * 1000.0);
    queue_recording(&data, &file, &big, json!({}));
    state.lock().unwrap().not_accepting = false;
    let app = StandIn::start(|_| Reply::json(&json!({ "listening": true })));
    let port: u16 = app.url.rsplit(':').next().unwrap().parse().unwrap();
    let mut a = SenderArgs::new(&data, data.join("settings.json"), &srv.url);
    (a.port, a.computer_details) = (port, false);
    let t0 = Instant::now();
    Sender::new(a).run_all().unwrap();
    let puts: Vec<usize> = srv.hits().iter().filter(|h| h.method == "PUT" && h.url.contains("recording.ogg")).map(|h| h.body.len()).collect();
    assert_eq!(puts, vec![262_144, 300_000 - 262_144]);
    assert!(t0.elapsed() >= Duration::from_secs(4), "{:?}", t0.elapsed());
    assert!(app.count() >= 1 && app.hits().iter().all(|h| h.url == "/api/reports"));
    let st = state.lock().unwrap();
    assert_eq!(st.files["r1"]["recording.ogg"], big);
}

// ------------------------------------------------------------------------------------------------ the app's side
fn options(base: &str, exe: Option<PathBuf>) -> ReporterOptions {
    ReporterOptions {
        base: Some(base.into()),
        sender_exe: Some(exe.unwrap_or_else(|| PathBuf::from("Z:/no/such/program.exe"))),
        info: Arc::new(|| json!({ "speech": { "provider": "local" }, "settings": { "listenLang": "ar" }, "paid": {} })),
        started_at: 1_765_000_000_000,
        ..ReporterOptions::default()
    }
}

fn get(r: &Reporter, method: &str, path: &str, body: Value) -> (u16, Value) {
    let req = Request {
        method: method.into(),
        path: path.into(),
        query: vec![],
        headers: vec![],
        body: body.to_string().into_bytes(),
        remote: "127.0.0.1".into(),
        outside: false,
    };
    let res = r.handle(&req).expect("a route of reports");
    let aca_host::Body::Bytes(b) = res.body else { panic!("bytes") };
    (res.status, serde_json::from_slice(&b).unwrap())
}

#[test]
fn the_app_keeps_what_is_to_be_sent() {
    let dir = scratch("rep-app");
    let host = TestHost::new(&dir);
    let r = Reporter::new(host.clone(), options("http://127.0.0.1:9", None));
    let f = reports::places(&host.data);
    let st = read(&f.state);
    assert!(st["install"].as_str().unwrap().len() == 16 && st["since"].as_f64().unwrap() > now() - 60_000.0);
    assert_eq!(r.install(), st["install"].as_str().unwrap());
    // a recording ended: kept with what the app is, and the sender started (here: a program that is not there)
    r.recording_ended(&json!({ "file": "not-a-recording.ogg", "on": false, "seconds": 5 }));
    r.recording_ended(&json!({ "file": "2026-12-21_103000.ogg", "on": false, "seconds": 12.5 }));
    let q = read(&f.queue.join("rec_2026-12-21_103000.ogg.json"));
    let began = reports::began_of("2026-12-21_103000.ogg");
    assert_eq!(q["began"], json!(began as i64));
    assert_eq!(q["ended"], json!(began as i64 + 12_500));
    assert_eq!(q["seconds"], json!(12.5));
    assert_eq!(q["info"]["app"]["startedAt"], json!(1_765_000_000_000u64));
    assert_eq!(q["info"]["app"]["platform"], json!(if cfg!(windows) { "win32" } else { "darwin" }));
    assert_eq!(q["info"]["speech"]["provider"], "local");
    assert_eq!(read(&f.info)["settings"]["listenLang"], "ar");
    assert_eq!(std::fs::read_dir(&f.queue).unwrap().count(), 1);
    assert!(host.logged().iter().any(|l| l.starts_with("Could not start sending to the developer: ")));
    // the same recording again: kept once
    r.recording_ended(&json!({ "file": "2026-12-21_103000.ogg", "seconds": 12.5 }));
    assert_eq!(host.logged().iter().filter(|l| l.starts_with("Could not start")).count(), 1);
    // listening with recording off: two minutes or more
    host.set("recordService", json!(true));
    r.listening_ended(1_000_000, 1_000_000 + 600_000);
    host.set("recordService", json!(false));
    r.listening_ended(1_000_000, 1_000_000 + 119_000);
    r.listening_ended(0, 600_000);
    assert_eq!(std::fs::read_dir(&f.queue).unwrap().count(), 1);
    r.listening_ended(2_000_000, 2_000_000 + 121_400);
    let l = read(&f.queue.join("listen_2000000.json"));
    assert_eq!((l["kind"].clone(), l["seconds"].clone(), l.get("file")), (json!("listening"), json!(121), None));
    // what the console and the sender see
    host.speech.listening.store(true, std::sync::atomic::Ordering::SeqCst);
    let (code, s) = get(&r, "GET", "/api/reports", json!({}));
    assert_eq!(code, 200);
    assert_eq!(s, json!({ "on": true, "waiting": 2, "sending": false, "lastSent": null, "lastFile": null, "error": null, "full": null,
        "to": "127.0.0.1:9", "listening": true }));
    // sending turned off: what waits is taken off; on again: only what is recorded from now
    r.setting_changed(&json!({ "sendReports": true }), &json!({ "sendReports": false }));
    assert_eq!(std::fs::read_dir(&f.queue).unwrap().count(), 0);
    host.set("sendReports", json!(false));
    r.recording_ended(&json!({ "file": "2026-12-21_113000.ogg", "seconds": 3 }));
    assert_eq!(std::fs::read_dir(&f.queue).unwrap().count(), 0);
    std::thread::sleep(Duration::from_millis(5));
    let t = now();
    r.setting_changed(&json!({ "sendReports": false }), &json!({}));
    assert!(read(&f.state)["since"].as_f64().unwrap() >= t);
    let logged = host.logged();
    assert!(logged.contains(&"Sending recordings to the developer: off".to_string()));
    assert!(logged.contains(&"Sending recordings to the developer: on".to_string()));
    assert_eq!(read(&f.state)["install"], st["install"], "the same copy of the app");
    // a later start keeps its id
    let r2 = Reporter::new(host.clone(), options("http://127.0.0.1:9", None));
    assert_eq!(r2.install(), r.install());
    assert!(r.handle(&Request {
        method: "GET".into(),
        path: "/api/other".into(),
        query: vec![],
        headers: vec![],
        body: vec![],
        remote: String::new(),
        outside: false
    })
    .is_none());
}

#[test]
fn feedback_goes_at_once_and_says_what_went_wrong() {
    let dir = scratch("rep-fb");
    let host = TestHost::new(&dir);
    host.set("speechProvider", json!("soniox"));
    host.set("listenLang", json!("ar"));
    host.set("sendReports", json!(false)); // (the person chose to send it)
    let state = Arc::new(Mutex::new(Pi::default()));
    let srv = pi(state.clone());
    let r = Reporter::new(host.clone(), options(&srv.url, None));
    assert_eq!(get(&r, "POST", "/api/feedback", json!({ "kind": "idea", "text": "  ", "email": "a@b.co" })), (400, json!({ "error": "Write what happened, or your idea." })));
    for bad in ["", "a@b", "a b@c.de", "a@b.", "@b.co", "a@@b.co", "a@.b"] {
        assert_eq!(get(&r, "POST", "/api/feedback", json!({ "text": "x", "email": bad })).0, 400, "{bad}");
    }
    let (code, j) = get(&r, "POST", "/api/feedback", json!({ "kind": "idea", "text": " A verse was missed \u{1F600} ", "email": " me@church.org " }));
    assert_eq!((code, j), (200, json!({ "ok": true })));
    let h = srv.hits().pop().unwrap();
    assert_eq!((h.method.as_str(), h.url.as_str()), ("POST", "/feedback"));
    assert_eq!(h.header("x-aca-key"), Some("aca-reports-1"));
    assert_eq!(h.header("content-type"), Some("application/json"));
    let b: Value = serde_json::from_slice(&h.body).unwrap();
    assert_eq!(b, json!({ "kind": "idea", "text": "A verse was missed \u{1F600}", "email": "me@church.org", "app": { "version": "4.0.0",
        "platform": if cfg!(windows) { "win32" } else { "darwin" }, "desktop": true, "install": r.install(),
        "computer": b["app"]["computer"], "speech": "soniox", "language": "ar" } }));
    assert!(!b["app"]["computer"].as_str().unwrap().is_empty());
    assert!(host.logged().contains(&"Sent an idea to the developer (21 letters).".to_string()));
    get(&r, "POST", "/api/feedback", json!({ "kind": "x", "text": "t", "email": "a@b.co" }));
    assert!(host.logged().contains(&"Sent a problem to the developer (1 letters).".to_string()));
    state.lock().unwrap().feedback = Some(json_reply(429, json!({ "detail": "Too many messages today." })));
    assert_eq!(get(&r, "POST", "/api/feedback", json!({ "text": "t", "email": "a@b.co" })), (502, json!({ "error": "Too many messages today." })));
    state.lock().unwrap().feedback = Some(Reply::status(500, "oops"));
    assert_eq!(get(&r, "POST", "/api/feedback", json!({ "text": "t", "email": "a@b.co" })), (502, json!({ "error": "The developer's server answered 500." })));
    let closed = Reporter::new(host.clone(), options("http://127.0.0.1:9", None));
    assert_eq!(
        get(&closed, "POST", "/api/feedback", json!({ "text": "t", "email": "a@b.co" })),
        (502, json!({ "error": "The developer's server could not be reached. Is this PC on the internet?" }))
    );
}

// ------------------------------------------------------------------------------------------------ the sender's process
// the example the program's `main` stands for: target\<profile>\examples\send_reports.exe
fn sender_exe() -> PathBuf {
    // (the test is in <profile>\deps\, or with cargo's newer layout in <profile>\build\aca-net\<hash>\out\)
    let me = std::env::current_exe().unwrap();
    let dir = me
        .ancestors()
        .find(|a| a.file_name().is_some_and(|n| n == "deps" || n == "build"))
        .and_then(Path::parent)
        .expect("the build's folder");
    let exe = dir.join("examples").join(format!("send_reports{}", std::env::consts::EXE_SUFFIX));
    if !exe.exists() {
        // (`cargo test --test reports` builds only the test: the example is built here, as `cargo test` would)
        let profile = dir.file_name().unwrap().to_string_lossy().into_owned();
        let profile = if profile == "debug" { "dev".to_string() } else { profile };
        let ok = std::process::Command::new(env!("CARGO"))
            .args(["build", "-q", "-p", "aca-net", "--example", "send_reports", "--profile", &profile, "--target-dir"])
            .arg(dir.parent().unwrap())
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok && exe.exists(), "build the sender first: cargo build -p aca-net --example send_reports");
    }
    exe
}

fn wait_for(what: &str, secs: u64, mut ok: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(secs);
    while !ok() {
        assert!(Instant::now() < until, "waited {secs} s for {what}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn the_queue_is_kept_across_a_restart_and_the_sender_program_sends_it() {
    let exe = sender_exe();
    assert_eq!(std::process::Command::new(&exe).status().unwrap().code(), Some(2), "no data folder: 2");
    let dir = scratch("rep-restart");
    let host = TestHost::new(&dir);
    std::fs::write(dir.join("settings.json"), "{}").unwrap();
    let state = Arc::new(Mutex::new(Pi::default()));
    let srv = pi(state.clone());
    // the app could not start its sender (the PC turned off): the report waits on disk
    let file = name_of((now() / 1000.0 - 600.0).floor() * 1000.0);
    std::fs::create_dir_all(host.data.join("recordings")).unwrap();
    std::fs::write(host.data.join("recordings").join(&file), &pieces()[2]).unwrap();
    Reporter::new(host.clone(), options(&srv.url, None)).recording_ended(&json!({ "file": file, "seconds": 2.48 }));
    let f = reports::places(&host.data);
    assert!(f.queue.join(format!("rec_{file}.json")).exists());
    // opened again: half a minute later (here at once) a sender of its own finds it and sends it
    let mut o = options(&srv.url, Some(exe));
    o.first_scan_ms = 100;
    let r = Reporter::new(host.clone(), o);
    r.start();
    wait_for("the report", 60, || srv.hits().iter().any(|h| h.url.ends_with("/done")));
    wait_for("done.json", 20, || std::fs::read(&f.done).is_ok() && !f.lock.exists());
    let done = read(&f.done);
    assert_eq!(done[0]["how"], "sent");
    assert_eq!(state.lock().unwrap().files["r1"]["recording.ogg"], pieces()[2]);
    let meta = &state.lock().unwrap().reports[0].1;
    assert_eq!(meta["app"]["version"], "4.0.0");
    assert_eq!(meta["report"]["afterClosing"], json!(false));
    assert!(log_lines(&host.data).contains(&format!("report  Sent the recording {file} to the developer, with its log and history (0.0 MB)")));
    let ua = srv.hits()[0].header("user-agent").unwrap().to_string();
    assert_eq!(ua, format!("ArabicChurchAssistant/4.0.0 ({})", if cfg!(windows) { "win32" } else { "darwin" }));
}

#[test]
fn after_the_app_closed_its_last_recording_is_found_and_sent() {
    let exe = sender_exe();
    let dir = scratch("rep-closed");
    let host = TestHost::new(&dir);
    std::fs::write(dir.join("settings.json"), "{}").unwrap();
    write(&reports::places(&host.data).state, &json!({ "install": "0123456789abcdef", "since": 1 }));
    let state = Arc::new(Mutex::new(Pi::default()));
    let srv = pi(state.clone());
    // the app closed while recording: no "recording ended"; the sender waits for a program to end (the app) first
    let file = name_of((now() / 1000.0 - 30.0).floor() * 1000.0);
    std::fs::create_dir_all(host.data.join("recordings")).unwrap();
    std::fs::write(host.data.join("recordings").join(&file), &pieces()[2]).unwrap();
    let mut app = if cfg!(windows) {
        std::process::Command::new("ping").args(["-n", "4", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap()
    } else {
        std::process::Command::new("sleep").arg("3").spawn().unwrap()
    };
    let r = Reporter::new(host.clone(), options(&srv.url, Some(exe)));
    let t0 = Instant::now();
    r.closing(Some(app.id()));
    r.closing(Some(app.id())); // (once)
    drop(r);
    let _ = app.wait();
    let ended = t0.elapsed();
    wait_for("the report", 60, || srv.hits().iter().any(|h| h.url.ends_with("/done")));
    let first = srv.hits()[0].at;
    assert!(first >= t0 + ended - Duration::from_millis(400), "asked only after the app was gone");
    let st = state.lock().unwrap();
    assert_eq!(st.reports.len(), 1);
    let rep = &st.reports[0].1["report"];
    assert_eq!((rep["file"].clone(), rep["afterClosing"].clone(), rep["seconds"].clone()), (json!(file), json!(true), json!(2.5))); // (its length from its last page, to a tenth)
    assert_eq!(st.files["r1"]["recording.ogg"], pieces()[2]);
}

// What a report says this computer is, against what Node's `os` says of it (needs node; nothing of this PC is kept):
// cargo test -p aca-net --test reports computer -- --ignored
#[test]
#[ignore]
fn the_computer_as_node_sees_it() {
    let js = r#"const os=require('os'),ro=Intl.DateTimeFormat().resolvedOptions(),lan=[];
for(const[name,l]of Object.entries(os.networkInterfaces()))for(const a of l)if(a.family==='IPv4'&&!a.internal)lan.push({name,address:a.address});
console.log(JSON.stringify({name:os.hostname(),os:`${os.type()} ${os.release()}`,osVersion:os.version(),arch:os.arch(),cpu:os.cpus()[0].model.trim(),
cores:os.cpus().length,ramGB:+(os.totalmem()/1073741824).toFixed(1),timeZone:ro.timeZone,locale:ro.locale,lan}))"#;
    let Ok(out) = std::process::Command::new("node").args(["-e", js]).output() else { return eprintln!("(no node here)") };
    let node: Value = serde_json::from_slice(&out.stdout).unwrap();
    let state = Arc::new(Mutex::new(Pi { mode: "stats".into(), ..Pi::default() }));
    let srv = pi(state.clone());
    let data = folder("rep-pc", "0123456789abcdef");
    queue_recording(&data, &name_of((now() / 1000.0 - 600.0).floor() * 1000.0), &pieces()[2], json!({}));
    sender(&data, &srv.url).run_all().unwrap();
    let c = state.lock().unwrap().reports[0].1["computer"].clone();
    for k in ["name", "os", "osVersion", "arch", "cpu", "cores", "ramGB", "timeZone", "locale", "lan"] {
        assert_eq!(c[k], node[k], "{k}");
    }
}

//! A part of a video's sound out of what its player was fed, and the sound of a video file: put together and cut without
//! coding it again. tests/data/pieces.*: the test's sound as YouTube sends a video's (a head, then pieces of a second).
mod common;
use aca_sounds::clip::{self, Fed};
use aca_sounds::read::{RATE, Reader, Stream, look};
use common::*;
use serde_json::json;
use std::path::Path;

/// the head, then each piece
fn pieces(name: &str) -> Vec<Vec<u8>> {
    let b = std::fs::read(data(name)).expect("pieces");
    let mut cuts = vec![0];
    if name.ends_with("webm") {
        cuts.extend((0..b.len() - 4).filter(|i| b[*i..*i + 4] == [0x1f, 0x43, 0xb6, 0x75]));
        cuts.push((0..b.len() - 4).rev().find(|i| b[*i..*i + 4] == [0x1c, 0x53, 0xbb, 0x6b]).expect("the index at the end"));
    } else {
        cuts.extend((0..b.len() - 8).filter(|i| b[*i + 4..*i + 8] == *b"moof"));
        cuts.push((0..b.len() - 8).rev().find(|i| b[*i + 4..*i + 8] == *b"mfra").expect("the index at the end"));
    }
    cuts.windows(2).map(|w| b[w[0]..w[1]].to_vec()).collect()
}
/// what web/sound.html sends: each run what was fed between two jumps
fn body(runs: &[(Vec<u8>, f64)]) -> Vec<u8> {
    let head = json!({ "runs": runs.iter().map(|r| json!({ "bytes": r.0.len(), "shift": r.1 })).collect::<Vec<_>>() }).to_string();
    let mut b = (head.len() as u32).to_le_bytes().to_vec();
    b.extend(head.as_bytes());
    runs.iter().for_each(|r| b.extend(&r.0));
    b
}
fn heard(path: &Path, at: f64) -> (i64, f64, usize) {
    let mut s = Stream::open(path, 0).expect("opens");
    let mut x = vec![];
    while let Some(f) = s.next().expect("reads") {
        x.extend(f);
    }
    let (off, like) = off_by(&x[..x.len().min(12000)], RATE as f64, at);
    (off, like, x.len())
}

#[test]
fn a_part_is_what_was_chosen() {
    let d = folder("parts");
    for (name, end) in [("pieces.webm", "ogg"), ("pieces.mp4", "m4a")] {
        let p = pieces(name);
        assert!(p.len() >= 7, "{name}: {} pieces", p.len());
        let all = body(&[(p.concat(), 0.0)]);
        let fed = Fed::read(&all).expect("reads");
        for (from, to) in [(1.234, 3.456), (0.0, 0.8), (0.05, 5.0), (4.7, 5.5), (2.0, 2.3)] {
            // (St. Mark's: a dot in a name is not an ending)
            let (f, len) = fed.cut(from, to, &d.join(format!("St. Mark {name} {from}"))).expect("cuts");
            assert_eq!(f.extension().and_then(|e| e.to_str()), Some(end));
            assert!(f.to_string_lossy().contains("St. Mark"));
            let (off, like, n) = heard(&f, from);
            println!("{name} {from} to {to}: {off} frames off, {like:.3} alike, {n} frames, {} bytes", std::fs::metadata(&f).map_or(0, |m| m.len()));
            assert!(off.abs() <= 1 && like > 0.97, "{name} {from}: {off}, {like}");
            assert!((len - (to - from)).abs() < 0.0002 && (n as f64 / RATE as f64 - len).abs() < 0.0002, "{len} s, {n} frames");
            // (as it came: the sound's own packets, not coded anew: no larger than its share and a head)
            let size = std::fs::metadata(&f).map_or(0, |m| m.len()) as f64;
            assert!(size < 97000.0 * (to - from + 0.2) / 6.0 + 2500.0, "{size} bytes");
        }
        // all of it, to wherever it ends
        let (f, len) = fed.cut(0.0, f64::INFINITY, &d.join(format!("all {name}"))).expect("cuts");
        let (off, like, _) = heard(&f, 0.0);
        println!("{name} all: {len:.3} s, {off} off, {like:.3}");
        assert!((len - LENGTH).abs() < 0.05 && off.abs() <= 1 && like > 0.97);
        let r = Reader::open(&f).expect("opens");
        assert!((r.len as f64 / r.rate as f64 - len).abs() < 0.001, "its length is said in the file");
    }
}

#[test]
fn pieces_as_a_player_gets_them() {
    let d = folder("pieces");
    for name in ["pieces.webm", "pieces.mp4"] {
        let p = pieces(name);
        // it began, jumped to the middle (its head given again), back a little, then to where it had been: some pieces came
        // twice, one was cut off when it jumped; the times of the last run moved by the player
        let half = p[2][..p[2].len() / 2].to_vec();
        let runs = vec![
            ([p[0].clone(), p[1].clone(), half].concat(), 0.0),
            ([p[0].clone(), p[4].clone(), p[5].clone()].concat(), 0.0),
            ([p[3].clone(), p[4].clone()].concat(), 0.0),
            (p[2].clone(), 0.0),
        ];
        let fed = Fed::read(&body(&runs)).expect("reads");
        let (f, _) = fed.cut(0.5, 4.5, &d.join(name)).expect("cuts");
        let (off, like, n) = heard(&f, 0.5);
        assert!(off.abs() <= 1 && like > 0.97 && n == 192_000, "{name}: {off}, {like}, {n}");
        // (all the way: the tone at its end is the one at 4.4 s)
        let mut s = Stream::open(&f, (3.9 * RATE as f64) as u64).expect("opens");
        let mut x = vec![];
        while let Some(f) = s.next().expect("reads") {
            x.extend(f);
        }
        let (off, like) = off_by(&x, RATE as f64, 4.4);
        assert!(off.abs() <= 1 && like > 0.95, "{name} at its end: {off}, {like}");
        // a hole in the part: said, nothing written
        let runs = vec![([p[0].clone(), p[1].clone(), p[3].clone(), p[4].clone()].concat(), 0.0)];
        let e = Fed::read(&body(&runs)).expect("reads").cut(0.5, 3.0, &d.join("hole")).err();
        assert_eq!(e.as_deref(), Some("The sound did not come whole."), "{name}");
        // times the player moved (ten seconds later)
        let fed = Fed::read(&body(&[(p.concat(), 10.0)])).expect("reads");
        let (f, _) = fed.cut(11.0, 12.0, &d.join(format!("later {name}"))).expect("cuts");
        let (off, like, _) = heard(&f, 1.0);
        assert!(off.abs() <= 1 && like > 0.97, "{name} moved: {off}, {like}");
    }
    // nonsense is said, not taken
    for b in [vec![], vec![1, 2, 3], body(&[(vec![7; 5000], 0.0)]), body(&[(pieces("pieces.webm")[0].clone(), 0.0)])] {
        assert!(Fed::read(&b).is_err());
    }
}

#[test]
fn only_the_sound_of_a_video_is_kept() {
    let d = folder("films");
    for (name, end) in [("film.mp4", "m4a"), ("film.webm", "ogg"), ("film.mkv", "ogg"), ("tone.aac", "m4a")] {
        assert!(!clip::kept_as_is(&data(name)), "{name}");
        let f = clip::sound_of(&data(name), &d.join(name)).expect(name);
        assert_eq!(f.extension().and_then(|e| e.to_str()), Some(end), "{name}");
        let (len, _) = look(&f, &|| false).expect("reads");
        let (off, like, _) = heard(&f, 0.0);
        println!("{name}: {} bytes of {}, {len:.3} s, {off} off, {like:.3} alike", std::fs::metadata(&f).map_or(0, |m| m.len()), std::fs::metadata(data(name)).map_or(0, |m| m.len()));
        // (an .aac says nothing of its coder's delay, nor does an MP3 in a .mkv: a fortieth of a second)
        let (most, whole) = match name {
            "tone.aac" => (1100, 3.0),
            "film.mkv" => (1200, 6.0),
            _ => (1, 6.0),
        };
        assert!(off.abs() <= most && like > 0.97 && (len - whole).abs() < 0.08, "{name}: {off}, {like}, {len} s");
    }
    for name in ["tone.mp3", "tone.m4a", "tone.ogg", "tone.opus", "tone.flac"] {
        assert!(clip::kept_as_is(&data(name)), "{name}");
    }
}

/// what symphonia has no reader for, Windows has: Windows Media, a film with Dolby or with six channels, Apple Lossless
#[cfg(windows)]
#[test]
fn what_windows_reads() {
    let d = folder("windows");
    for (name, whole) in [("tone.wma", 6.0), ("film.wmv", 3.0), ("film.avi", 3.0), ("six.mp4", 3.0), ("lossless.m4a", 2.0), ("tone.aiff", 2.0)] {
        assert!(!clip::kept_as_is(&data(name)), "{name}");
        let f = clip::sound_of(&data(name), &d.join(name)).expect(name);
        let (len, _) = look(&f, &|| false).expect("reads");
        let (off, like, _) = heard(&f, 0.0);
        println!("{name}: {} bytes of {}, {len:.3} s, {off} off, {like:.3} alike", std::fs::metadata(&f).map_or(0, |m| m.len()), std::fs::metadata(data(name)).map_or(0, |m| m.len()));
        assert!(off.abs() <= 1600 && like > 0.9 && (len - whole).abs() < 0.12, "{name}: {off}, {like}, {len} s");
    }
    // (and what nothing reads is said as before)
    std::fs::write(d.join("words.wma"), "words ".repeat(900)).expect("written");
    assert!(clip::sound_of(&d.join("words.wma"), &d.join("words")).is_err_and(|e| e.starts_with("That is not a sound this app can read")));
}

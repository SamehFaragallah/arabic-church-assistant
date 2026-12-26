//! Every kind of file read at its exact place: from its start, and from anywhere in it after a jump.
mod common;
use aca_sounds::read::{COLUMNS, RATE, Reader, Stream, look};
use common::*;
use std::path::Path;

fn from(path: &Path, at: f64, n: usize) -> Vec<[f32; 2]> {
    let mut s = Stream::open(path, (at * RATE as f64).round() as u64).expect("opens");
    let mut out = Vec::new();
    while out.len() < n {
        match s.next().expect("reads") {
            Some(x) => out.extend(x),
            None => break,
        }
    }
    out
}

#[test]
fn every_kind_at_its_place() {
    let d = folder("kinds");
    for r in [48000, 44100, 22050, 96000] {
        wav(&d.join(format!("{r}.wav")), r, &whole(r));
    }
    let mut files = ["tone.mp3", "tone.m4a", "tone.ogg", "tone.opus", "tone.flac"].map(data).to_vec();
    files.extend([48000, 44100, 22050, 96000].map(|r| d.join(format!("{r}.wav"))));
    for f in files {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // (the FLAC is a two-second one, of one channel: the left tone)
        let one = name == "tone.flac";
        // (an ear hears no such thing; an MP3 is cut into pieces of 1152 frames, and this is a hundredth of one)
        let most = if name == "tone.mp3" { 12 } else { 2 };
        let mut said = vec![];
        for at in [0.0, 0.31, 1.2345, 0.75, 3.9, 5.2] {
            if one && at > 1.4 {
                continue;
            }
            let mut x = from(&f, at, 12000);
            assert!(x.len() >= 12000, "{name} at {at}: {} frames", x.len());
            if one {
                x.iter_mut().enumerate().for_each(|(i, v)| v[1] = tone(at + i as f64 / RATE as f64)[1]);
            }
            let (off, like) = off_by(&x[..12000], RATE as f64, at);
            said.push((at, off, (like * 1000.0).round() / 1000.0));
            assert!(off.abs() <= most && like > 0.98, "{name} at {at}: {off} frames off, {like:.3} alike");
        }
        println!("{name}: {said:?}");
    }
}

/// A livestream's sound (HE-AAC: its file says 48 kHz, its sound is 24): two seconds of 440 Hz, then two of 880, at their own speed
#[test]
fn a_livestreams_sound_at_its_own_speed() {
    let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("../speech/tests/data/tone_he.m4a");
    let hz = |at: f64| {
        let x = from(&f, at, 24000);
        assert!(x.len() >= 24000, "at {at}: {} frames", x.len());
        x[..24000].windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count() as f64 * 2.0
    };
    for (at, want) in [(0.4, 440.0), (1.2, 440.0), (2.4, 880.0), (3.2, 880.0), (0.6, 440.0)] {
        assert!((hz(at) - want).abs() < 12.0, "at {at}: {} Hz, not {want}", hz(at));
    }
    let (heard, _) = look(&f, &|| false).expect("reads");
    assert!((heard - 4.0).abs() < 0.2, "{heard} s");
}

#[test]
fn a_file_is_as_long_as_it_is_heard() {
    for (f, want) in [("tone.mp3", 6.0), ("tone.m4a", 6.0), ("tone.ogg", 6.0), ("tone.opus", 6.0), ("tone.flac", 2.0)] {
        let r = Reader::open(&data(f)).expect("opens");
        let said = r.len as f64 / r.rate as f64;
        let (heard, wave) = look(&data(f), &|| false).expect("reads");
        println!("{f}: says {said:.4}, is {heard:.4}");
        assert!((heard - want).abs() < 0.03 && (said - heard).abs() < 0.03, "{f}: says {said}, is {heard}");
        assert_eq!(wave.len(), COLUMNS);
        // (its loudest is half of full, all the way through)
        assert!(wave[10..COLUMNS - 10].iter().all(|v| (110..=150).contains(v)), "{f}: {:?}", wave.iter().min());
    }
}

#[test]
fn what_cannot_be_read_says_so() {
    let d = folder("broken");
    let p = |n: &str| d.join(n);
    std::fs::write(p("empty.mp3"), b"").expect("file");
    std::fs::write(p("words.mp3"), "this is a text and no sound at all ".repeat(400)).expect("file");
    let mp3 = std::fs::read(data("tone.mp3")).expect("file");
    std::fs::write(p("half.mp3"), &mp3[..mp3.len() / 2]).expect("file");
    for n in ["empty.mp3", "words.mp3", "missing.mp3"] {
        let e = Stream::open(&p(n), 0).and_then(|mut s| s.next().map(|_| ())).err();
        println!("{n}: {e:?}");
        assert!(e.is_some_and(|e| !e.is_empty()), "{n}");
    }
    // (cut off in the middle: what there is of it)
    let (len, _) = look(&p("half.mp3"), &|| false).expect("reads");
    assert!((2.5..3.5).contains(&len), "{len}");
    // (nothing before its place, nothing after its end)
    assert!(from(&data("tone.ogg"), 7.0, 10).is_empty());
}

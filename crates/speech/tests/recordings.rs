//! A recording to test with, of the kinds people have (26 Dec 2026: an iPhone's recording was "no sound in it", and a
//! livestream's sound would have played at twice its speed). Two seconds of 440 Hz, then two of 880: AAC as ffmpeg makes it
//! (one channel; its file does not say so, as an iPhone's) and HE-AAC as Apple does (two; its file says 48 kHz, its sound is
//! 24).
use aca_speech::decode;
use aca_speech::input::{FileInput, FrameQueue, Input, InputSpec, Places, SoundSource};
use aca_speech_api::SpeechEvent;
use serde_json::json;
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::Duration;

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("data").join(name)
}
/// the tone heard in the next half second, in Hz (by how often it goes up through zero), and where that began
fn tone(s: &mut Box<dyn SoundSource>) -> (f64, f64) {
    let (mut x, mut at) = (Vec::new(), None);
    let (rate, ch) = (s.rate() as usize, s.channels());
    while x.len() < rate / 2 {
        let (t, p) = s.next().unwrap().expect("half a second more");
        at.get_or_insert(t);
        x.extend(p.chunks(ch).map(|c| c[0]));
    }
    // (without the coder's first pieces)
    let x = &x[rate / 10..rate / 2];
    let up = x.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    (up as f64 / (x.len() as f64 / rate as f64), at.unwrap())
}

#[test]
fn an_iphones_and_a_livestreams() {
    for (name, rate, ch) in [("tone.m4a", 48000, 1), ("tone_he.m4a", 24000, 2)] {
        let mut s = decode::open(&data(name)).unwrap();
        assert_eq!((s.rate(), s.channels()), (rate, ch), "{name}");
        assert!((s.duration() - 4.0).abs() < 0.2, "{name}: {}", s.duration());
        let (hz, at) = tone(&mut s);
        assert!((hz - 440.0).abs() < 12.0 && at < 0.1, "{name}: {hz} Hz at {at}");
        // on, and back
        let to = s.seek(2.6).unwrap();
        let (hz, at) = tone(&mut s);
        assert!((hz - 880.0).abs() < 12.0 && (to - 2.6).abs() < 0.2 && (at - to).abs() < 0.1, "{name}: {hz} Hz at {at}, sought {to}");
        s.seek(0.5).unwrap();
        assert!((tone(&mut s).0 - 440.0).abs() < 12.0, "{name}");
        // all of it, as the speech model gets it
        let n = decode::read_16k_mono(&data(name)).unwrap().len();
        assert!((n as f64 / 16000.0 - 4.0).abs() < 0.25, "{name}: {n}");
    }
}

/// Where in the recording a sentence was said, by the clock: while it plays, over a jump, over a pause
#[test]
fn where_a_sentence_was() {
    let p = Places::default();
    let play = |from: f64, to: f64, place: f64| (0..((to - from) / 0.04).round() as usize).for_each(|i| p.note(from + i as f64 * 0.04, place + i as f64 * 0.04));
    play(100.0, 116.0, 0.0);
    play(116.1, 130.0, 349.0); // sought
    play(190.0, 200.0, 362.9); // a minute's pause
    let near = |when: f64, place: f64| assert!(p.at(when).is_some_and(|x| (x - place).abs() < 0.25), "at {when}: {:?}, not {place}", p.at(when));
    near(100.0, 0.0);
    near(99.9, 0.0);
    near(107.3, 7.3);
    near(116.05, 349.0);
    near(116.12, 349.0);
    near(120.0, 352.9);
    near(129.9, 362.8);
    near(195.0, 367.9);
    near(200.3, 373.2);
    assert_eq!((p.at(160.0), p.at(90.0), p.at(230.0)), (None, None, None), "it was not playing");
}

#[test]
fn it_is_listened_to() {
    let (tx, rx) = channel();
    let q = FrameQueue::new(4000);
    let spec = InputSpec::from_json(&json!({ "kind": "file", "path": data("tone.m4a").to_string_lossy(), "play": false, "realtime": false }));
    let f = FileInput::start(&spec, q.clone(), aca_speech::pipeline::emit_to(tx), decode::open, None).expect("file");
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(20));
        if f.core().finished.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
    }
    let last = rx.try_iter().filter_map(|e| if let SpeechEvent::File(v) = e { Some(v) } else { None }).last().unwrap_or_default();
    assert_eq!(last["state"], json!("ended"), "{last}");
    assert!(q.len() > 120, "four seconds of sound: {} pieces of 32 ms", q.len());
}

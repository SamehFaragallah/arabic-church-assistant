//! Soniox live (src/soniox.rs) against a stand-in server on 127.0.0.1 (tests/common: engine_faults.py's FakeSoniox):
//! the drills of engine_faults.py's t_soniox (words as they are said, sentences closed by Soniox or at the engine's own
//! pause, a stream that drops, a refused key, an empty balance, refused hints, hints off, a long silence, a spoken
//! command, no key), and three more: nothing lost or sent twice after a drop, a server slow to answer at the end, a
//! server that stops answering (pings). Never the real service.
mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aca_speech::live::{LiveContext, LiveOptions, LiveService};
use aca_speech::soniox::{KEY_REFUSED, NO_CREDIT, SonioxLive, SonioxSettings, pcm16};
use aca_speech::{FRAME, FRAME_S, RATE, wall};
use aca_speech_api::SpeechEvent;
use common::FakeSoniox;
use serde_json::Value;

const TERMS: [&str; 4] = ["حبقوق", "فيلبي", "المزامير", "العدد"];
const BYTES_S: usize = 2 * RATE;

#[derive(Default)]
struct Said {
    ev: Mutex<Vec<SpeechEvent>>,
    ready: Mutex<Vec<String>>,
    trouble: Mutex<Vec<(String, bool)>>,
}

impl Said {
    fn transcripts(&self, fin: bool) -> Vec<Value> {
        self.ev.lock().unwrap().iter().filter_map(|e| if let SpeechEvent::Transcript(v) = e { (v["final"] == fin).then(|| v.clone()) } else { None }).collect()
    }
    fn finals(&self) -> Vec<Value> {
        self.transcripts(true)
    }
    fn partials(&self) -> Vec<Value> {
        self.transcripts(false)
    }
    fn logs(&self) -> Vec<String> {
        self.ev.lock().unwrap().iter().filter_map(|e| if let SpeechEvent::Log(s) = e { Some(s.clone()) } else { None }).collect()
    }
    fn billed(&self) -> Vec<Value> {
        self.ev.lock().unwrap().iter().filter_map(|e| if let SpeechEvent::Billed(v) = e { Some(v.clone()) } else { None }).collect()
    }
    fn ready(&self) -> Vec<String> {
        self.ready.lock().unwrap().clone()
    }
    fn trouble(&self) -> Vec<(String, bool)> {
        self.trouble.lock().unwrap().clone()
    }
}

fn start_with(set: SonioxSettings, key: &str, terms: &[&str]) -> (Arc<SonioxLive>, Arc<Said>) {
    let said = Arc::new(Said::default());
    let (a, b, c) = (said.clone(), said.clone(), said.clone());
    let ctx = LiveContext {
        emit: Arc::new(move |e| a.ev.lock().unwrap().push(e)),
        ready: Arc::new(move |m| b.ready.lock().unwrap().push(m)),
        trouble: Arc::new(move |m, p| c.trouble.lock().unwrap().push((m, p))),
    };
    let o = LiveOptions { language: "auto".into(), sensitivity: 0.5, pause: 0.5, key: key.into(), keyterms: terms.iter().map(|t| t.to_string()).collect() };
    (SonioxLive::start(o, ctx, set).expect("started"), said)
}

fn start(fake: &FakeSoniox, key: &str, terms: &[&str]) -> (Arc<SonioxLive>, Arc<Said>) {
    start_with(SonioxSettings { url: fake.url.clone(), ..SonioxSettings::default() }, key, terms)
}

/// Waits for `f`, ticking the service as the engine does several times a second (words held back go out).
fn wait(s: &SonioxLive, secs: f64, mut f: impl FnMut() -> bool) -> bool {
    let t0 = Instant::now();
    while t0.elapsed().as_secs_f64() < secs {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
        s.tick(wall());
    }
    f()
}

/// A sound no stretch of which comes twice (to tell what the server got twice, or not at all): its frame n.
fn frame_of(n: usize) -> Vec<f32> {
    (0..FRAME)
        .map(|k| {
            let mut z = ((n * FRAME + k) as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            (z >> 40) as f32 / (1u64 << 24) as f32 * 0.5 - 0.25
        })
        .collect()
}

/// A speaker: the frames as they come (as fast as they can be fed, on the wall clock), and every byte fed.
#[derive(Default)]
struct Voice {
    n: usize,
    fed: Vec<u8>,
}

impl Voice {
    fn speak(&mut self, s: &SonioxLive, seconds: f64, prob: f64) {
        for _ in 0..(seconds * RATE as f64 / FRAME as f64) as usize {
            let f = frame_of(self.n);
            self.n += 1;
            self.fed.extend(pcm16(&f));
            s.feed(&f, prob, wall());
        }
    }
}

fn words(v: &Value) -> Vec<String> {
    v["text"].as_str().unwrap_or("").split_whitespace().map(String::from).collect()
}

#[test]
fn the_usual_case_a_pause_closes_the_sentence() {
    let fake = FakeSoniox::start("ok");
    let (s, said) = start(&fake, "good-key", &TERMS);
    assert!(wait(&s, 5.0, || !said.ready().is_empty()), "it connects and says it is ready: {:?}", said.logs());
    let r = fake.rec();
    let c: Value = serde_json::from_str(&r.configs[0]).expect("settings");
    assert_eq!(r.auth[0].as_deref(), Some("Bearer good-key"), "the key goes with the connection");
    assert!(c.get("api_key").is_none(), "… not in the settings message");
    assert_eq!(
        (&c["model"], &c["audio_format"], &c["sample_rate"], &c["language_hints"], &c["language_hints_strict"], &c["enable_endpoint_detection"]),
        (&Value::from("stt-rt-v6"), &Value::from("pcm_s16le"), &Value::from(16000), &serde_json::json!(["ar", "en"]), &Value::from(true), &Value::from(true))
    );
    assert_eq!(c["context"]["terms"], serde_json::json!(["حبقوق", "فيلبي", "المزامير", "مزمور"]), "the Bible names as hints");
    assert!(wait(&s, 5.0, || fake.rec().ended == 1), "no stream is left open while nothing is listened to (an open stream is charged)");
    s.set_listening(true);
    let mut v = Voice::default();
    v.speak(&s, 5.0, 0.9);
    assert!(wait(&s, 6.0, || said.partials().iter().any(|p| words(p).contains(&"w3".to_string()))), "words appear while they are said");
    v.speak(&s, 0.7, 0.0); // a pause
    assert!(wait(&s, 6.0, || !said.finals().is_empty() && fake.rec().asks == 1), "a pause closes the sentence: Soniox is asked to confirm it");
    let f = &said.finals()[0];
    assert_eq!(words(f)[..3], ["w1", "w2", "w3"], "… with every word, in order");
    assert!(!f["text"].as_str().unwrap_or("").contains('g'), "… and none that was only a guess: {f}");
    assert_eq!((&f["provider"], &f["seg"]), (&Value::from("soniox"), &Value::from(1)));
    assert!((f["start"].as_f64().unwrap_or(0.0) - wall()).abs() < 30.0, "{f}");
    s.set_listening(false);
    assert!(wait(&s, 6.0, || fake.rec().ended == 2 && !said.billed().is_empty()), "stop listening: the stream is ended and the sound is billed");
    let r = fake.rec();
    assert_eq!(r.streams.len(), 2);
    assert!(r.streams[1] == v.fed, "every frame went out once, in order ({} bytes sent, {} fed)", r.streams[1].len(), v.fed.len());
    let billed: f64 = said.billed().iter().map(|b| b["seconds"].as_f64().unwrap_or(0.0)).sum();
    assert!((billed - v.fed.len() as f64 / BYTES_S as f64).abs() < 0.006, "billed {billed}");
    assert_eq!(said.billed()[0]["provider"], "soniox");
    // the request to confirm went out in the pause, after all the speech
    let at = r.texts.iter().find(|t| t.2 == r#"{"type": "finalize"}"#).map(|t| t.1).expect("asked");
    assert!(at >= 156 * FRAME * 2 && at <= v.fed.len(), "{at}");
    s.close();
}

#[test]
fn soniox_closes_the_sentence_itself() {
    let fake = FakeSoniox::start("endpoint");
    let (s, said) = start(&fake, "good-key", &TERMS);
    assert!(wait(&s, 5.0, || !said.ready().is_empty()));
    s.set_listening(true);
    Voice::default().speak(&s, 3.0, 0.9);
    assert!(wait(&s, 6.0, || !said.finals().is_empty()));
    assert_eq!(words(&said.finals()[0]), ["w1", "w2", "w3", "w4"], "closed at once, without being asked");
    assert_eq!(fake.rec().asks, 0);
    s.close();
}

#[test]
fn a_dropped_stream_carries_on_with_nothing_lost() {
    let fake = FakeSoniox::start("drop");
    let (s, said) = start(&fake, "good-key", &TERMS);
    assert!(wait(&s, 5.0, || !said.ready().is_empty()));
    s.set_listening(true);
    let mut v = Voice::default();
    v.speak(&s, 3.0, 0.9);
    assert!(wait(&s, 12.0, || {
        let st = fake.streams();
        fake.rec().dropped == 1 && st.len() >= 3 && st[2] > 0
    }), "a new stream is opened by itself: {:?}", fake.streams());
    assert!(said.logs().iter().any(|l| l.contains("go again")), "the sound whose words were not confirmed is sent again: {:?}", said.logs());
    v.speak(&s, 2.0, 0.9);
    v.speak(&s, 0.7, 0.0);
    assert!(wait(&s, 8.0, || !said.finals().is_empty()), "the sentence carries on and is closed as usual");
    assert!(said.trouble().is_empty(), "no trouble for one dropped stream: {:?}", said.trouble());
    s.set_listening(false);
    assert!(wait(&s, 6.0, || fake.rec().ended == 2));
    // nothing lost, and only the sound not confirmed went twice: the new stream starts where the confirmed words ended
    // (to the piece), and from there has every byte to the end, in order
    let r = fake.rec();
    let (one, two) = (&r.streams[1], &r.streams[2]);
    assert!(one[..] == v.fed[..one.len()]);
    let from = (0..=one.len()).find(|&i| v.fed[i..].starts_with(&two[..64])).expect("the new stream's sound is the sound fed");
    let confirmed = r.confirmed_at_drop;
    assert!(from <= one.len() && from + BYTES_S > confirmed && from <= confirmed, "sent again from {from}: got {}, confirmed {confirmed}", one.len());
    assert!(two[..] == v.fed[from..], "the new stream has the rest, in order ({} bytes from {from}, {} fed)", two.len(), v.fed.len());
    s.close();
}

#[test]
fn a_refused_key_is_said_plainly_and_not_tried_again() {
    let fake = FakeSoniox::start("ok");
    let (s, said) = start(&fake, "wrong-key", &TERMS);
    assert!(wait(&s, 5.0, || !said.trouble().is_empty()));
    assert_eq!(said.trouble()[0], (KEY_REFUSED.to_string(), true));
    let n = fake.rec().configs.len();
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(fake.rec().configs.len(), n, "it does not keep trying");
    assert!(said.ready().is_empty());
    s.close();
}

#[test]
fn an_empty_balance_is_said_plainly_and_tried_again_at_the_next_listen() {
    let fake = FakeSoniox::start("no_credit");
    let (s, said) = start(&fake, "good-key", &TERMS);
    assert!(wait(&s, 5.0, || !said.trouble().is_empty()));
    let (m, permanent) = said.trouble()[0].clone();
    assert!(permanent && m == NO_CREDIT && m.contains("out of credit") && m.contains("console.soniox.com"), "{m}");
    let n = fake.rec().configs.len();
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(fake.rec().configs.len(), n, "… and it stops there (no connecting again and again)");
    s.set_listening(true); // (it gave up earlier: listening again tries again)
    assert!(wait(&s, 5.0, || said.trouble().len() == 2), "{:?}", said.trouble());
    assert_eq!(fake.rec().configs.len(), n + 1);
    s.close();
}

#[test]
fn settings_refused_with_the_hints_it_carries_on_without_them() {
    let fake = FakeSoniox::start("refuse_terms");
    let (s, said) = start(&fake, "good-key", &TERMS);
    assert!(wait(&s, 10.0, || !said.ready().is_empty()), "{:?}", said.logs());
    let r = fake.rec();
    let last: Value = serde_json::from_str(r.configs.last().expect("settings")).expect("json");
    assert!(last.get("context").is_none() && r.configs.len() == 2 && said.trouble().is_empty(), "{:?}", r.configs);
    assert!(said.logs().iter().any(|l| l == "Soniox would not take the settings (Invalid context.); trying without the names as hints."));
    assert!(said.logs().iter().any(|l| l == "Soniox: connected (stt-rt-v6, no name hints)."), "{:?}", said.logs());
    s.close();
}

#[test]
fn hints_off_and_spoken_commands() {
    // the hints switched off (Settings → Listening): no list is sent, so none is charged
    let fake = FakeSoniox::start("ok");
    let (s, said) = start(&fake, "good-key", &[]);
    assert!(wait(&s, 5.0, || !said.ready().is_empty()));
    let first: Value = serde_json::from_str(&fake.rec().configs[0]).expect("json");
    assert!(first.get("context").is_none(), "{first}");
    // a spoken command from the phone: one short recording on a stream of its own
    let h = s.transcribe(&vec![0.0; (1.6 * RATE as f64) as usize], "auto").expect("heard");
    assert_eq!(h.text.split_whitespace().collect::<Vec<_>>(), ["w1", "w2", "w3"]);
    let last: Value = serde_json::from_str(fake.rec().configs.last().expect("settings")).expect("json");
    assert!(last.get("context").is_none() && last["enable_endpoint_detection"] == false && last["language_hints"] == serde_json::json!(["ar", "en"]), "{last}");
    assert!(said.billed().iter().any(|b| b["seconds"] == 1.6), "{:?}", said.billed());
    s.close();
    // with the hints, and English chosen
    let (s, said) = start(&fake, "good-key", &TERMS);
    assert!(wait(&s, 5.0, || said.ready().len() == 1));
    let h = s.transcribe(&vec![0.0; (1.6 * RATE as f64) as usize], "en").expect("heard");
    assert_eq!((h.text.as_str(), h.lang, h.score), (" w1 w2 w3".trim(), "en", 0.0));
    let last: Value = serde_json::from_str(fake.rec().configs.last().expect("settings")).expect("json");
    assert!(last["language_hints"] == serde_json::json!(["en"]) && last.get("context").is_some(), "{last}");
    s.close();
}

#[test]
fn a_long_silence_closes_the_stream_until_a_voice_comes_back() {
    // 29 Nov: four minutes of silence were paid for before anyone spoke
    let fake = FakeSoniox::start("ok");
    let (s, said) = start_with(SonioxSettings { url: fake.url.clone(), doze_after: 1.0, ..SonioxSettings::default() }, "good-key", &TERMS);
    assert!(wait(&s, 5.0, || !said.ready().is_empty()));
    s.set_listening(true);
    let mut clock = wall();
    let zero = vec![0.0f32; FRAME];
    let mut hear = |seconds: f64, prob: f64| {
        // frames as they come, the clock going on with them
        for _ in 0..(seconds * RATE as f64 / FRAME as f64) as usize {
            clock += FRAME_S;
            s.feed(&zero, prob, clock);
        }
    };
    hear(2.0, 0.9);
    assert!(wait(&s, 5.0, || fake.streams().last().is_some_and(|&n| n > 0)), "speaking: the stream is open");
    hear(1.5, 0.0);
    assert!(wait(&s, 6.0, || s.dozing() && fake.rec().ended >= 2) && said.ready().iter().any(|m| m.starts_with("Paused")), "{:?}", said.ready());
    let sent = fake.streams();
    hear(3.0, 0.0);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(fake.streams(), sent, "nothing more is sent while it is quiet");
    hear(0.2, 0.9); // someone speaks
    assert!(wait(&s, 5.0, || fake.streams().len() > sent.len() && fake.streams().last().is_some_and(|&n| n > 0)), "a voice again: a new stream");
    assert!(!s.dozing() && said.ready().last().is_some_and(|m| m.starts_with("Ready")), "{:?}", said.ready());
    assert!(*fake.streams().last().unwrap_or(&0) as f64 >= 1.5 * BYTES_S as f64, "the 2 s before the voice go first: {:?}", fake.streams());
    assert!(said.logs().iter().any(|l| l == "Soniox (live): a voice or sound again: the stream opens again."));
    s.set_listening(false);
    s.close();
}

#[test]
fn a_server_slow_to_answer_at_the_end() {
    // the request to confirm is answered after 4 s: the sentence is closed after 3 s with what was confirmed
    let fake = FakeSoniox::start("slow");
    let (s, said) = start(&fake, "good-key", &TERMS);
    assert!(wait(&s, 5.0, || !said.ready().is_empty()));
    s.set_listening(true);
    Voice::default().speak(&s, 3.0, 0.9);
    assert!(wait(&s, 6.0, || said.partials().iter().any(|p| words(p).contains(&"w5".to_string()))));
    let t = Instant::now();
    s.set_listening(false);
    assert!(wait(&s, 6.0, || !said.finals().is_empty()));
    let took = t.elapsed().as_secs_f64();
    assert!((2.9..4.5).contains(&took), "{took}");
    assert_eq!(words(&said.finals()[0]), ["w1", "w2", "w3", "w4", "w5"]);
    assert!(wait(&s, 8.0, || fake.rec().ended == 2 && !said.billed().is_empty()));
    assert!(!said.logs().iter().any(|l| l.contains("(attempt")), "not a failure: {:?}", said.logs());
    s.close();
}

#[test]
fn a_server_that_stops_answering_is_given_up() {
    // no answer to the pings (the old library pinged every 20 s): a failed stream; three in a row are reported
    let fake = FakeSoniox::start("mute");
    let set = SonioxSettings { url: fake.url.clone(), ping_interval: 0.3, ping_timeout: 0.3, ..SonioxSettings::default() };
    let (s, said) = start_with(set, "good-key", &TERMS);
    assert!(wait(&s, 12.0, || !said.trouble().is_empty()), "{:?}", said.logs());
    assert_eq!(said.trouble()[0], ("Soniox is not answering (ConnectionClosedError: keepalive ping timeout).".to_string(), false));
    let fails: Vec<String> = said.logs().into_iter().filter(|l| l.contains("(attempt")).collect();
    assert_eq!(fails[0], "Soniox: ConnectionClosedError: keepalive ping timeout (attempt 1); connecting again.");
    assert!(said.ready().is_empty());
    s.close();
    // nothing listening there at all: refused at once, reported the same way
    let (s, said) = start_with(SonioxSettings { url: common::dead_url(), ..SonioxSettings::default() }, "good-key", &TERMS);
    assert!(wait(&s, 10.0, || !said.trouble().is_empty()), "{:?}", said.logs());
    let (m, permanent) = said.trouble()[0].clone();
    assert!(!permanent && m.starts_with("Soniox is not answering (ConnectionRefusedError: "), "{m}");
    s.close();
}

#[test]
fn no_key_yet() {
    let ctx = LiveContext { emit: Arc::new(|_| {}), ready: Arc::new(|_| {}), trouble: Arc::new(|_, _| {}) };
    let o = LiveOptions { language: "auto".into(), sensitivity: 0.5, pause: 0.5, key: String::new(), keyterms: vec![] };
    let e = SonioxLive::start(o, ctx, SonioxSettings { url: common::dead_url(), ..SonioxSettings::default() }).err().expect("refused");
    assert!(e.permanent && e.message.contains("Settings"), "{}", e.message);
}

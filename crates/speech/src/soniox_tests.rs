//! The pieces of SonioxLive checked against the old class on the same inputs (tests/py/dump_soniox.py ran live.py's
//! SonioxLive with its connecting thread replaced: tests/data/soniox_expected.json): the settings message byte for byte,
//! pick_terms, the Cutter, pcm16, the server's errors, the tokens that come back, the doze's messages.
use super::*;
use serde_json::Value;

fn expected() -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("data").join("soniox_expected.json");
    serde_json::from_str(&std::fs::read_to_string(p).expect("soniox_expected.json")).expect("json")
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().expect("list").iter().map(|x| x.as_str().expect("string").to_string()).collect()
}

fn ctx() -> LiveContext {
    LiveContext { emit: Arc::new(|_| {}), ready: Arc::new(|_| {}), trouble: Arc::new(|_, _| {}) }
}

fn inner(language: &str, terms: &[String]) -> Inner {
    let o = LiveOptions { language: language.into(), sensitivity: 0.5, pause: 0.5, key: "k".into(), keyterms: terms.to_vec() };
    Inner::new(o, ctx(), SonioxSettings::default()).expect("inner")
}

fn logs(acts: &[Act]) -> Vec<String> {
    acts.iter().filter_map(|a| if let Act::Log(s) = a { Some(s.clone()) } else { None }).collect()
}

#[test]
fn the_settings_message_byte_for_byte() {
    let e = expected();
    let configs = e["configs"].as_array().expect("configs");
    assert_eq!(configs.len(), 96);
    for c in configs {
        let i = inner(c["language"].as_str().expect("language"), &strings(&c["terms"]));
        let mut st = lock(&i.st);
        st.strict = c["strict"].as_bool().expect("strict");
        st.use_terms = c["use_terms"].as_bool().expect("use_terms");
        assert_eq!(py_dumps(&i.config(&st, c["endpoints"].as_bool())), c["text"].as_str().expect("text"), "{c}");
    }
    // a spoken command: no sentence ends of Soniox's own, and the one language when one is chosen
    let terms = strings(&configs[0]["terms"]);
    for c in e["commands"].as_array().expect("commands") {
        let i = inner("auto", &terms);
        let mut cfg = i.config(&lock(&i.st), Some(false));
        let mode = c["mode"].as_str().expect("mode");
        if mode == "ar" || mode == "en" {
            cfg["language_hints"] = json!([mode]);
        }
        assert_eq!(py_dumps(&cfg), c["text"].as_str().expect("text"));
    }
    assert_eq!(FINALIZE, e["finalize"].as_str().expect("finalize"));
    assert_eq!(KEEPALIVE, e["keepalive"].as_str().expect("keepalive"));
}

#[test]
fn pick_terms_as_the_python() {
    for c in expected()["picks"].as_array().expect("picks") {
        assert_eq!(pick_terms(&strings(&c["in"])), strings(&c["out"]), "{}", c["in"]);
    }
}

#[test]
fn the_cutter_as_the_python() {
    for c in expected()["cuts"].as_array().expect("cuts") {
        let (s, p) = (c["sensitivity"].as_f64().expect("s"), c["pause"].as_f64().expect("p"));
        let mut cut = if c["kind"] == "soniox" { Cutter::new(4.0, p, 12.0, 0.15, 20.0, s) } else { Cutter::new(4.0, p, 15.0, 0.15, 18.0, s) };
        let (mut got, mut paused) = (vec![], vec![]);
        for (i, prob) in c["probs"].as_array().expect("probs").iter().enumerate() {
            if cut.feed(prob.as_f64().expect("prob")) {
                got.push(json!(i));
            }
            if cut.paused() {
                paused.push(json!(i));
            }
        }
        assert_eq!(&Value::from(got), &c["cuts"], "{} {s} {p}", c["kind"]);
        assert_eq!(&Value::from(paused), &c["paused"], "{} {s} {p}", c["kind"]);
    }
}

#[test]
fn pcm16_as_the_python() {
    let e = expected();
    let x: Vec<f32> = e["pcm16"]["in"].as_array().expect("in").iter().map(|v| v.as_f64().expect("f") as f32).collect();
    let hex: String = pcm16(&x).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, e["pcm16"]["out"].as_str().expect("out"));
}

/// One server error on a service in the state given; -> (kind, text) as the dump has them.
fn error_on(i: &Inner, m: &Value, fails: i32) -> (String, String, Vec<String>) {
    let mut st = lock(&i.st);
    st.fails = fails;
    let mut acts = vec![];
    let (kind, text) = match i.server_error(&mut st, m, &mut acts) {
        Stop::Permanent(t) => ("permanent".to_string(), t),
        Stop::Failed(t) => ("connection".to_string(), t.strip_prefix("ConnectionError: ").expect("ConnectionError").to_string()),
    };
    (kind, text, logs(&acts))
}

fn check_error(i: &Inner, x: &Value) {
    let (kind, text, log) = error_on(i, &x["msg"], x["fails_before"].as_i64().expect("fails") as i32);
    let st = lock(&i.st);
    assert_eq!((kind.as_str(), text.as_str()), (x["kind"].as_str().expect("kind"), x["text"].as_str().expect("text")), "{}", x["msg"]);
    assert_eq!((st.use_terms, st.strict, st.fails as i64), (x["use_terms"] == true, x["strict"] == true, x["fails"].as_i64().expect("fails")), "{}", x["msg"]);
    assert_eq!(log, strings(&x["log"]), "{}", x["msg"]);
}

#[test]
fn the_servers_errors_as_the_python() {
    let e = expected();
    let terms = vec!["حبقوق".to_string()];
    for x in e["errors"]["one"].as_array().expect("one") {
        check_error(&inner("auto", &terms), x);
    }
    // refused three times: without the hints, then without the language restriction, then given up
    let i = inner("auto", &terms);
    for x in e["errors"]["refused"].as_array().expect("refused") {
        check_error(&i, x);
    }
    let i = inner("auto", &[]);
    for x in e["errors"]["refused_no_terms"].as_array().expect("refused_no_terms") {
        check_error(&i, x);
    }
}

#[test]
fn the_tokens_that_come_back_as_the_python() {
    for sc in expected()["tokens"].as_array().expect("tokens") {
        let i = inner("auto", &["حبقوق".to_string()]);
        {
            let mut st = lock(&i.st);
            st.t0 = sc["t0"].as_f64().expect("t0");
            st.asked_at = 5.0;
            st.fails = 2;
            for k in 0..12 {
                st.kept.push_back((k as f64 * 96.0, vec![0; 3072]));
            }
            st.sent_ms = 12.0 * 96.0;
        }
        for step in sc["steps"].as_array().expect("steps") {
            let mut st = lock(&i.st);
            let mut acts = vec![];
            let r = i.handle(&mut st, &step["msg"], &mut acts);
            let finals: Vec<Value> = acts
                .iter()
                .filter_map(|a| if let Act::Final { text, ms, start } = a { Some(json!([text, ms.is_some(), start])) } else { None })
                .collect();
            let partials: Vec<String> = acts.iter().filter_map(|a| if let Act::Partial(t) = a { Some(t.clone()) } else { None }).collect();
            let m = &step["msg"];
            assert_eq!(&Value::from(finals), &step["finals"], "{m}");
            assert_eq!(partials, strings(&step["partials"]), "{m}");
            assert_eq!(st.words, strings(&step["words"]), "{m}");
            assert_eq!(st.first_ms, step["first_ms"].as_f64(), "{m}");
            assert_eq!(st.last_ms, step["last_ms"].as_f64().expect("last_ms"), "{m}");
            assert_eq!(st.guess, step["guess"].as_str().expect("guess"), "{m}");
            assert_eq!(st.kept.len() as u64, step["kept"].as_u64().expect("kept"), "{m}");
            assert_eq!(st.asked_at, step["asked_at"].as_f64().expect("asked_at"), "{m}");
            assert_eq!(st.finished, step["finished"] == true, "{m}");
            assert_eq!(st.fails as i64, step["fails"].as_i64().expect("fails"), "{m}");
            assert_eq!(r.err().map(Stop::text), step["error"].as_str().map(String::from), "{m}");
        }
    }
}

#[test]
fn the_doze_and_the_messages_as_the_python() {
    let e = expected();
    let i = inner("auto", &[]);
    let (mut dozed, mut woke, mut acts) = (vec![], vec![], vec![]);
    {
        let mut st = lock(&i.st);
        st.listening = true;
        st.doze_reset();
        let t = st.alive_at;
        let frame = vec![0.0f32; 512];
        for k in 0..6 {
            dozed.push(i.doze_feed(&mut st, &frame, 0.0, t + 121.0 + k as f64 * 0.032, &mut acts));
        }
        for k in 0..4 {
            woke.push(i.doze_feed(&mut st, &frame, 0.9, t + 122.0 + k as f64 * 0.032, &mut acts));
        }
        let out: Vec<Value> = st.out.iter().map(|o| if let Out::Audio(d) = o { json!(["audio", d.len()]) } else { json!(["cut", 0]) }).collect();
        assert_eq!(&Value::from(out), &e["doze"]["out"]);
    }
    let d = &e["doze"];
    assert_eq!(&json!(dozed), &d["dozed"]);
    // (on purpose: the frame that wakes it is in the 2 s sent first, so it is not sent again; the old code sent it twice)
    let mut old: Vec<bool> = d["woke"].as_array().expect("woke").iter().map(|b| b == true).collect();
    assert_eq!(old, [true, true, false, false]);
    old[2] = true;
    assert_eq!(woke, old);
    assert_eq!(logs(&acts), strings(&d["log"]));
    let ready: Vec<String> = acts.iter().filter_map(|a| if let Act::Ready(m) = a { Some(m.clone()) } else { None }).collect();
    assert_eq!(ready, strings(&d["ready"]));
    assert_eq!(i.ready_msg, e["ready_msg"].as_str().expect("ready_msg"));
    assert_eq!((KEY_REFUSED, NO_CREDIT), (e["key_refused"].as_str().expect("k"), e["no_credit"].as_str().expect("n")));
    let o = LiveOptions { language: "auto".into(), sensitivity: 0.5, pause: 0.5, key: String::new(), keyterms: vec![] };
    let err = Inner::new(o, ctx(), SonioxSettings::default()).err().expect("no key: refused");
    assert_eq!((err.message.as_str(), err.permanent), (e["no_key"][0].as_str().expect("no_key"), e["no_key"][1] == true));
}

#[test]
fn tls_is_ready_for_the_real_service() {
    // (made only: nothing connects) rustls with ring, this computer's roots and Mozilla's
    assert!(tls_config().is_ok());
    let s = SonioxSettings::default();
    assert_eq!((s.url.as_str(), s.endpoints, s.doze_after), (URL, true, 120.0));
}

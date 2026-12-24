//! V8's Math.exp and Math.log (tests/data/math.json, written by node from V8): bit for bit.
mod common;
use aca_songs::util::{js_exp, js_log, to_fixed_str};

#[test]
fn exp_and_log_as_v8() {
    let d = common::load("math.json");
    let mut bad = 0;
    for e in d.as_array().expect("list") {
        let x = e[0].as_f64().expect("x");
        if js_exp(x).to_bits() != e[1].as_f64().expect("exp").to_bits() {
            bad += 1;
        }
        if let Some(l) = e[2].as_f64() {
            if js_log(x).to_bits() != l.to_bits() {
                bad += 1;
            }
        }
    }
    assert_eq!(bad, 0);
}
#[test]
fn to_fixed_as_js() {
    for (x, d, want) in [(0.25, 1, "0.3"), (1.005, 2, "1.00"), (2.5, 0, "3"), (-0.25, 1, "-0.3"), (0.04, 1, "0.0"), (-0.04, 1, "-0.0"), (-0.0, 1, "0.0"), (0.5, 0, "1"), (-0.5, 0, "-1"), (9.96, 1, "10.0"), (123.456, 2, "123.46")] {
        assert_eq!(to_fixed_str(x, d), want, "{x}.toFixed({d})");
    }
}

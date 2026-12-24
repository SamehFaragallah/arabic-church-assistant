//! The pure functions against the old JavaScript itself: tests/js/lift.js takes cleanSettings, migrate, cleanKey,
//! repairSettingsText, rememberSong, versePieces and phraseList out of the old server.js (nothing is started) and runs
//! them on seeded random cases; the same cases here must give the same answers. Skipped when node or the old app's
//! folder is not there.
use aca_server::{js, phrases, settings};
use serde_json::Value;
use std::path::Path;

#[test]
fn same_as_the_old_server_js() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let old = root.join("..").join("Arabic Church Tool 3").join("server.js");
    if !old.exists() {
        eprintln!("skipped: {} is not there", old.display());
        return;
    }
    let (lift, engine, bible) = (Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/js/lift.js"), root.join("web-dev/engine.js"), root.join("data/ar_vandyke.json"));
    let Ok(out) = std::process::Command::new("node").arg(&lift).arg(&old).arg(&engine).arg(&bible).output() else {
        eprintln!("skipped: no node");
        return;
    };
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let s = |v: &Value| js::stringify(v);
    let mut n = 0;
    for c in v["settings"].as_array().unwrap() {
        assert_eq!(s(&Value::Object(settings::clean(&c["input"]))), s(&c["clean"]), "clean {}", c["input"]);
        let m = settings::migrate(c["input"].as_object().cloned().unwrap_or_default());
        assert_eq!(s(&Value::Object(settings::clean(&Value::Object(m)))), s(&c["migrated"]), "migrate {}", c["input"]);
        n += 2;
    }
    for c in v["keys"].as_array().unwrap() {
        assert_eq!(settings::clean_key(Some(&c["input"])), c["out"].as_str().unwrap(), "{}", c["input"]);
        n += 1;
    }
    for c in v["repair"].as_array().unwrap() {
        let r = settings::repair_text(c["input"].as_str().unwrap()).map_or(Value::Null, Value::Object);
        assert_eq!(s(&r), s(&c["out"]), "{}", c["input"]);
        n += 1;
    }
    let txt = std::fs::read_to_string(&bible).unwrap();
    let bible = aca_text::Bible::from_json(txt.strip_prefix('\u{FEFF}').unwrap_or(&txt)).unwrap();
    for steps in v["phrases"].as_array().unwrap() {
        let mut songs = indexmap::IndexMap::new();
        let mut shown = None;
        let mut screen = serde_json::json!({ "type": "clear" });
        for st in steps.as_array().unwrap() {
            let now = st["now"].as_u64().unwrap();
            match st["op"].as_str().unwrap() {
                "remember" => phrases::remember_song(&mut songs, st.get("id"), st.get("lines"), now),
                "screen" => screen = st["screen"].clone(),
                _ => {
                    let p = phrases::phrase_list(now, &screen, &mut shown, &songs, st["lang"].as_str().unwrap(), Some(&bible));
                    let o = &st["out"];
                    assert_eq!(p.verses, o["verses"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect::<Vec<_>>(), "{st}");
                    assert_eq!(p.songs, o["songs"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect::<Vec<_>>(), "{st}");
                    assert_eq!(p.n_songs as u64, o["nSongs"].as_u64().unwrap());
                    n += 1;
                }
            }
        }
    }
    eprintln!("{n} answers, the same as the JavaScript");
}

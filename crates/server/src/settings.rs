//! Settings (saved to settings.json: a plain text file a person can open in Notepad). server.js 220-441: the same keys,
//! defaults, clean-up rules and keys of paid services, written the same way.
use crate::js;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::path::Path;
use std::sync::LazyLock;

pub fn defaults() -> Map<String, Value> {
    let v = json!({
        // listening (speech engine on this PC)
        "listenLang": "ar",           // 'ar' | 'auto' (Arabic + English, decided per sentence) | 'en'. Arabic by default since 7 Dec 2026
        "inputKind": "mic",           // 'mic' | 'loopback' (everything this PC plays: a video, Zoom …)
        "micName": "",                // '' = Windows default microphone
        "speakerName": "",            // for 'loopback': '' = Windows default speakers
        "micBefore": "",              // the microphone chosen before, not plugged in when the app looked: it goes back to it when it is
        "speakerBefore": "",          // the same, for 'loopback'
        "pause": 0.5,                 // seconds of quiet that end a sentence
        "sensitivity": 0.5,           // voice detection: higher hears quieter speech, lower ignores more noise
        "autoGain": true,             // a quiet microphone made louder for the speech service and the recording
        "micRaw": true,               // a microphone's sound past its driver's noise removal, which can cut words (Windows, 4.0.0)
        "speechProvider": "auto",     // 'auto' | 'local' (the model on this computer) | 'soniox' (paid); 'google' is read
                                      // from old settings, and listens with the model on this computer (no Chrome)
        "localModel": "nano",         // the model "On this PC" uses: only 'nano', Sameh's AI Speech Model since 3.4.30
        "nanoAsked": false,           // a PC listening with Google was moved to Automatic once
        "macModelAsked": false,       // a Mac listening with Google was moved to Automatic once
        "nanoSlow": 0,                // the model's 3-second test on this computer, in seconds, when it was too slow (0: not)
        "speechHints": true,          // the cloud services that take hints are told the Bible book names and hymn titles to expect
        "testFiles": [],              // the recordings tested with last, newest first (their paths): in the list of what to listen to
        "speechPhrases": true,        // the model on this computer listens out for the words on the screen (phraseList; since 3.4.30)
        "speechBoost": 1.5,           // … how strongly (the user, 21 Dec 2026: on, at 1.5)
        // detection
        "autoShow": true,             // a reference said goes on screen without clicking Show
        "autoShowQuotes": false,      // verses recognized from a quote (no reference said) go on screen by themselves too
        "quoteLive": true,            // … while they are still being said, once the quote is clear
        "quoteMatch": 3,              // … how much of the verse that takes: 1 (a few of its words) to 5 (every word of it)
        "navFollow": true,            // "next verse" / "العدد اللي بعده" moves the screen when a verse is showing
        "readAlong": true,            // the pastor reads on into the next verse: the screen follows
        "readEnd": true,              // … and in a reading, the next verse goes up as the last words of the one on screen are said
        "readLead": 1,                // … this many seconds before its end (0: at its last word)
        "songFollow": false,          // a song's words on the screen: the slide being sung goes up (off: the slides move by hand)
        "songEarly": 1,               // … the next slide this many seconds before its first words are sung (below 0: after them)
        "remoteTunnel": false,        // the phone remote from any network (a trycloudflare.com address), started with the app
        "picturesSeen": "since",      // what people see on the page that adds pictures: 'since' (what phones added since its code was
                                      // shown) | 'today' | 'all' | 'none' (they only add)
        "catchQuotes": true,
        "cardOnly": [],               // verses ("book:chapter:verse") that quoted words never put on screen by themselves
        // the record of each service
        "recordService": true,        // keep a sound recording of what the app listens to (for checking it afterwards)
        "recordKeepWeeks": 8,         // … for this many weeks
        "sendReports": true,          // each recording, when it ends, goes to the developer with the day's log and history
        "autoUpdate": true,           // a new version from GitHub is downloaded and goes in when the app next opens
        // display
        "font": "naskh",
        "tashkeel": true,
        "layout": "full",
        "background": "dark",
        "showEnglish": true,          // the English translation under the Arabic
        "textSize": 1,
        "lineSpacing": 1,             // the space between the lines of a verse on the display, times the font's own (0.7 – 1.3)
        "slideLook": "own",           // how slides look: 'own' | 'tasbe7na' (as the Tasbe7na app shows them)
        "textBold": 0,                // how bold the Arabic words are: 0 as the font is, 1 its bold, 2 as much heavier again
        "showSongName": true,         // the song's name and «القرار» small under a song's words (off: larger words)
        "transition": "none",         // instant: no animation
        "transitionMs": 450,
        "showReference": true,        // the reference (يوحنا ٣: ١٦) after the verse's last word
        "deckAcross": 0,              // PowerPoint: slides side by side in the console's list (0: by the window's width)
        "displayId": "",              // which monitor the display opens on ('' = the projector / second screen)
        "consoleDisplayId": "",       // which monitor the console (the controls) opens on ('' = the main screen)
        "displayAutoOpen": true,      // open the display when the app starts
        // English
        "englishVersion": "apibible", // kjv | bsb | web | asv (built in) | esv | apibible (online, needs a key; the app has one)
        "apiBibleId": "63097d2a0a2f7db3-01",   // the NKJV (without internet the KJV is shown instead)
        "apiBibleAbbr": "NKJV",
        "englishForEnglish": true,    // verses found from English speech are shown with the English underneath
        // YouTube
        "videoDetect": true,
        "videoAutoPlay": true,        // a clearly announced hymn starts on the display by itself
        "videoPlayOnce": true,        // … once: mentioned again later in the service, it only shows its card
        "playlists": [],
        // phone remote
        "remotePin": "",
        // the app's own words: '' until it is chosen in the welcome at the first start, then 'en' or 'ar'
        "uiLang": "",
        "welcomeSeen": false,         // the welcome (what the app does, where to ask for help) was read to the end
        "settingsVersion": 5
    });
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

fn allowed(k: &str) -> Option<&'static [&'static str]> {
    Some(match k {
        "listenLang" => &["ar", "en", "auto"],
        "inputKind" => &["mic", "loopback"],
        "uiLang" => &["", "en", "ar"],
        "picturesSeen" => &["since", "today", "all", "none"],
        "speechProvider" => &["auto", "local", "google", "soniox"],
        "localModel" => &["nano"],
        "englishVersion" => &["kjv", "bsb", "web", "asv", "esv", "apibible"],
        "font" => &["naskh", "cairo", "tajawal", "kufi", "readex", "amiri", "scheherazade", "jomhuria"],
        "layout" => &["full", "lower"],
        "slideLook" => &["own", "tasbe7na"],
        "transition" => &["rise", "fade", "slideup", "slide", "zoom", "none"],
        "background" => &["dark", "black", "light", "transparent", "green"],
        _ => return None,
    })
}
fn range(k: &str) -> Option<(f64, f64, f64)> {
    Some(match k {
        "textSize" => (0.5, 2.0, 1.0),
        "lineSpacing" => (0.7, 1.3, 1.0),
        "textBold" => (0.0, 2.0, 0.0),
        "deckAcross" => (0.0, 8.0, 0.0),
        "transitionMs" => (0.0, 3000.0, 450.0),
        "pause" => (0.25, 1.5, 0.5),
        "sensitivity" => (0.1, 0.9, 0.5),
        "recordKeepWeeks" => (1.0, 52.0, 8.0),
        "readLead" => (0.0, 3.0, 1.0),
        "quoteMatch" => (1.0, 5.0, 3.0),
        "speechBoost" => (0.25, 3.0, 1.5),
        _ => return None,
    })
}

/// `cleanSettings(input)`: only known keys, each of its kind and in its range, in the defaults' order.
pub fn clean(input: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    let Value::Object(input) = input else { return out };
    for (k, def) in defaults() {
        let Some(v) = input.get(&k) else { continue };
        if let Some(list) = allowed(&k) {
            if !v.as_str().is_some_and(|s| list.contains(&s)) {
                continue;
            }
        }
        let v = if let Some((lo, hi, d)) = range(&k) {
            let f = js::parse_float(Some(v));
            let mut f = hi.min(lo.max(if f.is_finite() { f } else { d }));
            if k == "transitionMs" || k == "recordKeepWeeks" {
                f = js::round(f);
            }
            js::num(f)
        } else {
            match def {
                Value::Bool(_) => Value::Bool(js::truthy(Some(v))),
                Value::Number(_) => {
                    let f = js::parse_float(Some(v));
                    if !f.is_finite() {
                        continue;
                    }
                    js::num(f)
                }
                Value::Array(_) => {
                    let Value::Array(a) = v else { continue };
                    let max = if k == "cardOnly" { 300 } else { 30 };
                    Value::Array(a.iter().map(|x| js::slice(js::trim(&js::string(Some(x))), 300)).filter(|s| !s.is_empty())
                        .take(max).map(Value::String).collect())
                }
                Value::String(_) => Value::String(js::slice(&js::str_nn(Some(v)), 300)),
                _ => continue,
            }
        };
        out.insert(k, v);
    }
    out
}

/// Settings saved by version 2 (Chrome speech / Whisper) and 3.0 carry over.
pub fn migrate(raw: Map<String, Value>) -> Map<String, Value> {
    let ver = js::number(raw.get("settingsVersion"));
    if ver >= 5.0 {
        return raw;
    }
    let mut m = raw.clone();
    if !(ver >= 4.0) {
        if !(ver >= 3.0) {
            static USB: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(&format!(r"(?i){S}*\([0-9a-f]{{4}}:[0-9a-f]{{4}}\){S}*$", S = js::S)).expect("regex"));
            let usb = |s: Option<&Value>| js::trim(&USB.replace(&js::str_or(s, ""), "")).to_string();
            if !js::truthy(m.get("micName")) {
                let a = usb(raw.get("offlineDeviceName"));
                m.insert("micName".into(), Value::String(if a.is_empty() { usb(raw.get("micLabel")) } else { a }));
            }
        }
        // 3.0 always said 'local' (there was nothing else free): now the PC decides
        if !js::truthy(m.get("speechProvider")) || m.get("speechProvider").and_then(Value::as_str) == Some("local") {
            m.insert("speechProvider".into(), json!("auto"));
        }
    }
    // 3.3: every service is recorded unless that is turned off (it was off unless turned on). On once; Settings ->
    // Listening turns it off again.
    m.insert("recordService".into(), json!(true));
    m.insert("settingsVersion".into(), json!(5));
    m
}

/// A key pasted with what surrounds it ("Authorization: Token …", quotes, spaces) is the key alone.
pub fn clean_key(v: Option<&Value>) -> String {
    static AUTH: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?i)^{S}*authorization{S}*:{S}*", S = js::S)).expect("regex"));
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?i)^{S}*(token|bearer){S}+", S = js::S)).expect("regex"));
    let s = js::str_nn(v);
    let s = AUTH.replace(&s, "");
    let s = TOKEN.replace(&s, "");
    let s: String = s.chars().filter(|&c| c != '"' && c != '\'' && !js::is_space(c)).collect();
    js::slice(&s, 200)
}

/// A settings.json someone changed by hand with a small mistake in it (a missing or extra comma, curly quotes): what
/// can be read of it.
pub fn repair_text(txt: &str) -> Option<Map<String, Value>> {
    static TRAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r",({S}*[}}\]])", S = js::S)).expect("regex"));
    static MISSING: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r#"("|[0-9]|true|false|null|\]|\}})([ \t]*\r?\n{S}*")"#, S = js::S)).expect("regex"));
    static PAIR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r#""([A-Za-z]+)"{S}*:{S}*("(?:[^"\\\r\n]|\\[^\n\r\x{{2028}}\x{{2029}}])*"|-?[0-9]+(?:\.[0-9]+)?|true|false|null)"#, S = js::S))
            .expect("regex")
    });
    let t = txt.strip_prefix('\u{FEFF}').unwrap_or(txt).replace(['\u{201C}', '\u{201D}'], "\"");
    let t = TRAIL.replace_all(&t, "$1");
    let t = MISSING.replace_all(&t, "$1,$2");
    if let Ok(Value::Object(o)) = serde_json::from_str::<Value>(&t) {
        return Some(o);
    }
    let mut out = Map::new();
    for c in PAIR.captures_iter(txt) {
        if let Ok(v) = serde_json::from_str::<Value>(&c[2]) {
            out.insert(c[1].to_string(), v);
        }
    }
    (!out.is_empty()).then_some(out)
}

pub const SECRET_KEYS: [&str; 3] = ["esvKey", "apiBibleKey", "sonioxKey"];

/// The settings and the keys of paid services, as they are kept.
#[derive(Clone, Debug)]
pub struct Settings {
    pub s: Map<String, Value>,
    /// esvKey, apiBibleKey, sonioxKey (never sent to a page)
    pub secrets: Map<String, Value>,
}

impl Settings {
    pub fn get(&self, k: &str) -> Option<&Value> {
        self.s.get(k)
    }
    pub fn str(&self, k: &str) -> &str {
        self.s.get(k).and_then(Value::as_str).unwrap_or("")
    }
    pub fn on(&self, k: &str) -> bool {
        js::truthy(self.s.get(k))
    }
    /// `settings.x !== false`
    pub fn not_false(&self, k: &str) -> bool {
        self.s.get(k) != Some(&Value::Bool(false))
    }
    pub fn f64(&self, k: &str) -> f64 {
        js::number(self.s.get(k))
    }
    pub fn secret(&self, k: &str) -> &str {
        self.secrets.get(k).and_then(Value::as_str).unwrap_or("")
    }
    /// `Object.assign({}, settings, patch)`
    pub fn with(&self, patch: &Map<String, Value>) -> Settings {
        Settings { s: js::assign(&self.s, patch), secrets: self.secrets.clone() }
    }
    /// What settings.json holds: the settings, then the keys.
    pub fn file_text(&self) -> String {
        js::pretty(&Value::Object(js::assign(&self.s, &self.secrets)), 2) + "\n"
    }
}

pub fn new_pin() -> String {
    // (crypto.randomInt(1000, 10000))
    use ring::rand::SecureRandom;
    let mut b = [0u8; 4];
    let n = if ring::rand::SystemRandom::new().fill(&mut b).is_ok() {
        u32::from_le_bytes(b)
    } else {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos())
    };
    (1000 + n % 9000).to_string()
}

fn pin_ok(p: &str) -> bool {
    (4..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit())
}

/// What loading said (for the log).
pub enum Loaded {
    Fresh,
    Read,
    Repaired,
    Unreadable,
}

/// `loadSettings()`: the file read, repaired when it has a small mistake in it (the original kept as
/// settings.broken.json), cleaned and filled in with the defaults.
pub fn load(file: &Path) -> (Settings, Loaded) {
    let mut secrets = Map::new();
    for k in SECRET_KEYS {
        secrets.insert(k.into(), json!(""));
    }
    let txt = match std::fs::read(file) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(_) => {
            // a new install
            let mut s = defaults();
            s.insert("remotePin".into(), Value::String(new_pin()));
            return (Settings { s, secrets }, Loaded::Fresh);
        }
    };
    let mut how = Loaded::Read;
    let raw = match serde_json::from_str::<Value>(txt.strip_prefix('\u{FEFF}').unwrap_or(&txt)) {
        Ok(v) => Some(v),
        Err(_) => {
            if js::trim(&txt).is_empty() {
                None
            } else {
                let r = repair_text(&txt);
                if let Some(dir) = file.parent() {
                    let _ = std::fs::write(dir.join("settings.broken.json"), &txt);
                }
                how = if r.is_some() { Loaded::Repaired } else { Loaded::Unreadable };
                r.map(Value::Object)
            }
        }
    };
    let raw = match raw {
        Some(Value::Object(o)) => o,
        _ => Map::new(),
    };
    for k in SECRET_KEYS {
        let v = match raw.get(k) {
            Some(Value::String(_)) => clean_key(raw.get(k)),
            _ => String::new(),
        };
        secrets.insert(k.into(), Value::String(v));
    }
    // (until 4.0.4 one switch hid the reference after a verse and the name under a song's words)
    let both_off = raw.get("showReference") == Some(&Value::Bool(false)) && !raw.contains_key("showSongName");
    let mut s = js::assign(&defaults(), &clean(&Value::Object(migrate(raw))));
    if both_off {
        s.insert("showSongName".into(), json!(false));
    }
    if !s.get("remotePin").and_then(Value::as_str).is_some_and(pin_ok) {
        s.insert("remotePin".into(), Value::String(new_pin()));
    }
    (Settings { s, secrets }, how)
}

/// `saveSettings(s)`: whole into a file beside it, then put in its place (never half a file); where that cannot be
/// done, written directly.
pub fn save(file: &Path, st: &Settings) -> std::io::Result<()> {
    let txt = st.file_text();
    let tmp = file.with_extension("json.tmp");
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::write(&tmp, &txt).and_then(|_| std::fs::rename(&tmp, file)).is_err() {
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(file, &txt)?;
    }
    Ok(())
}

/// The keys that come with the app (bible-keys.json in the app's folder), so the ESV and API.Bible work at once. A
/// church's own key in Settings is used instead when there is one. Keys of paid speech services are never in it.
pub fn built_in_keys(root: &Path) -> Map<String, Value> {
    let mut out = Map::new();
    let j = std::fs::read_to_string(root.join("bible-keys.json")).ok()
        .and_then(|t| serde_json::from_str::<Value>(t.strip_prefix('\u{FEFF}').unwrap_or(&t)).ok());
    for k in ["esvKey", "apiBibleKey"] {
        out.insert(k.into(), Value::String(j.as_ref().map(|j| clean_key(j.get(k))).unwrap_or_default()));
    }
    out
}

/// `publicSettings()`: what pages may see. Whether each key is there and its last 4 characters, never the key; never
/// the phone remote's PIN (displays on other PCs must not learn it).
pub fn public(st: &Settings, built_in: &Map<String, Value>) -> Value {
    let hint = |k: &str| {
        let v = st.secret(k);
        Value::String(if js::len16(v) > 8 { js::slice_end(v, 4) } else { String::new() })
    };
    let bi = |k: &str| built_in.get(k).and_then(Value::as_str).unwrap_or("");
    let set = |k: &str| !st.secret(k).is_empty() || !bi(k).is_empty();
    let mut s = st.s.clone();
    s.insert("esvKeySet".into(), json!(set("esvKey")));
    s.insert("apiBibleKeySet".into(), json!(set("apiBibleKey")));
    s.insert("esvKeyHint".into(), hint("esvKey"));
    s.insert("apiBibleKeyHint".into(), hint("apiBibleKey"));
    s.insert("esvKeyBuiltIn".into(), json!(st.secret("esvKey").is_empty() && !bi("esvKey").is_empty()));
    s.insert("apiBibleKeyBuiltIn".into(), json!(st.secret("apiBibleKey").is_empty() && !bi("apiBibleKey").is_empty()));
    s.insert("sonioxKeySet".into(), json!(!st.secret("sonioxKey").is_empty()));
    s.insert("sonioxKeyHint".into(), hint("sonioxKey"));
    s.shift_remove("remotePin");
    Value::Object(s)
}

/// The switches of what goes on the screen by itself, as the log names them: written when the app starts and whenever
/// one is turned.
pub const AUTO_SWITCHES: [(&str, &str); 9] = [("autoShow", "References"), ("autoShowQuotes", "Clear quotes"), ("catchQuotes", "Look for quotes"),
    ("quoteLive", "Quotes while still being said"), ("readAlong", "Follow the reading"), ("navFollow", "Spoken next verse"),
    ("songFollow", "Follow the song"), ("videoAutoPlay", "Announced hymns"), ("videoDetect", "Hymn titles noticed")];

pub fn auto_switches_line(st: &Settings) -> String {
    AUTO_SWITCHES.iter().map(|(k, n)| format!("{n} {}", if st.on(k) { "on" } else { "off" })).collect::<Vec<_>>().join(", ")
}

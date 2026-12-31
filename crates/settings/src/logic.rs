//! The page script's rules that decide what a control shows, as plain functions (settings.html's render() and its
//! helpers): every one is the old line's logic, with JS's truthiness and number formatting.
use serde_json::{Map, Value};

pub type Obj = Map<String, Value>;

/// The switches the page wired by one list (TOGGLES), in its order; and `micRaw` (22 Dec 2026: Windows only).
pub const TOGGLES: [&str; 24] = [
    "autoShow", "autoShowQuotes", "quoteLive", "catchQuotes", "speechHints", "speechPhrases", "showEnglish", "tashkeel",
    "videoDetect", "videoAutoPlay", "videoPlayOnce", "englishForEnglish", "navFollow", "readAlong", "readEnd", "songFollow",
    "recordService", "autoGain", "micRaw", "sendReports", "autoUpdate", "displayAutoOpen", "showReference",
    "showSongName",
];
/// …and the ones shown on while the setting is missing (DEFAULT_ON).
pub const DEFAULT_ON: [&str; 17] = [
    "catchQuotes", "quoteLive", "speechHints", "speechPhrases", "videoDetect", "videoPlayOnce", "englishForEnglish",
    "navFollow", "readAlong", "readEnd", "displayAutoOpen", "showReference", "tashkeel", "sendReports", "autoUpdate", "micRaw",
    "showSongName",
];

/// JS `!!v`
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// JS `+v` (NaN for what is not a number)
pub fn num_of(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() { 0.0 } else { t.parse::<f64>().unwrap_or(f64::NAN) }
        }
        Some(_) => f64::NAN,
    }
}

/// JS `String(v)` for a string or a number; "" for null / missing.
pub fn str_of(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => js_num(n.as_f64().unwrap_or(f64::NAN)),
        Some(Value::Bool(b)) => b.to_string(),
        Some(v) => v.to_string(),
    }
}

/// `s[k] || dflt` for a string setting
pub fn str_or(s: &Obj, k: &str, dflt: &str) -> String {
    if truthy(s.get(k)) { str_of(s.get(k)) } else { dflt.to_string() }
}

/// A switch: `s[k] == null ? DEFAULT_ON.has(k) : !!s[k]`
pub fn is_on(s: &Obj, k: &str) -> bool {
    match s.get(k) {
        None | Some(Value::Null) => DEFAULT_ON.contains(&k),
        v => truthy(v),
    }
}

/// A slider: `s[k] != null ? s[k] : dflt`
pub fn num(s: &Obj, k: &str, dflt: f64) -> f64 {
    match s.get(k) {
        None | Some(Value::Null) => dflt,
        v => num_of(v),
    }
}

/// JS `String(n)` for the numbers these settings hold.
pub fn js_num(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else if n == 0.0 {
        "0".into()
    } else {
        format!("{n}")
    }
}

/// JS `Math.round` (halves go up)
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// The value an `<input type=range>` gives: on its step from its min, as the browser's string read back with
/// parseFloat (0.55, not 0.5500000000000002).
pub fn on_step(v: f64, min: f64, max: f64, step: f64) -> f64 {
    let n = ((v - min) / step).round();
    let x = (min + n * step).clamp(min, max);
    (x * 1e9).round() / 1e9
}

pub fn lead_text(v: f64) -> String {
    if v != 0.0 && !v.is_nan() { format!("{} s before the end", js_num(v)) } else { "at the last word".into() }
}
pub fn early_text(v: f64) -> String {
    if v > 1.0 {
        format!("{} s before its words", js_num(v - 1.0))
    } else if v < 1.0 {
        format!("{} s after its words", js_num(1.0 - v))
    } else {
        "as its words begin".into()
    }
}
/// how exact a quote must be to go up by itself (the same words as in the console's Automatic menu)
pub fn match_text(v: f64) -> &'static str {
    ["Loose", "Fairly loose", "Normal", "Fairly exact", "Exact"][(v.round() as usize).clamp(1, 5) - 1]
}
pub fn pause_text(v: f64) -> String {
    format!("{v:.2} s")
}
pub fn percent_text(v: f64) -> String {
    format!("{}%", js_num(js_round(v * 100.0)))
}
pub fn ms_text(ms: f64) -> String {
    let t = format!("{:.2}", ms / 1000.0);
    let t = t.strip_suffix('0').map(str::to_string).unwrap_or(t);
    format!("{t} s")
}

/// The page's sliders: (setting, min, max, step, the value while the setting is missing).
pub const RANGES: [(&str, f64, f64, f64, f64); 11] = [
    ("speechBoost", 0.5, 2.5, 0.25, 1.5),
    ("pause", 0.3, 1.2, 0.05, 0.5),
    ("sensitivity", 0.2, 0.8, 0.05, 0.5),
    ("readLead", 0.0, 3.0, 0.25, 1.0),
    ("songEarly", -2.0, 4.0, 0.5, 1.0),
    ("quoteMatch", 1.0, 5.0, 1.0, 3.0),
    ("textSize", 0.6, 1.6, 0.05, f64::NAN),
    ("lineSpacing", 0.7, 1.3, 0.05, 1.0),
    ("textBold", 0.0, 2.0, 0.1, 0.0),
    ("transitionMs", 100.0, 2000.0, 50.0, 450.0),
    ("recordKeepWeeks", 1.0, 52.0, 1.0, 8.0),
];
pub fn range_of(k: &str) -> (f64, f64, f64, f64) {
    RANGES.iter().find(|r| r.0 == k).map_or((0.0, 1.0, 0.1, 0.0), |r| (r.1, r.2, r.3, r.4))
}

/// What a slider shows now: its value (as render() set it) and the words beside it.
pub fn range_value(s: &Obj, k: &str) -> (f64, String) {
    let (lo, hi, _, d) = range_of(k);
    let raw = match k {
        // `$('#textSize').value = s.textSize`, `s.lineSpacing || 1`
        "textSize" => num_of(s.get(k)),
        "lineSpacing" => if truthy(s.get(k)) { num_of(s.get(k)) } else { 1.0 },
        _ => num(s, k, d),
    };
    // an input[type=range] holds only a value inside its limits (NaN: its middle)
    let v = if raw.is_nan() { lo + (hi - lo) / 2.0 } else { raw.clamp(lo, hi) };
    let words = match k {
        "speechBoost" => js_num(v),
        "pause" => pause_text(v),
        "sensitivity" => percent_text(v),
        "readLead" => lead_text(v),
        "songEarly" => early_text(v),
        "quoteMatch" => match_text(v).into(),
        "textSize" => percent_text(raw),
        "lineSpacing" => percent_text(raw),
        "textBold" => percent_text(v),
        "transitionMs" => ms_text(num(s, k, 450.0)),
        _ => js_num(v),
    };
    (v, words)
}

/// `s.recordKeepWeeks || 8`, and its unit
pub fn weeks(s: &Obj) -> i64 {
    let w = num_of(s.get("recordKeepWeeks"));
    if w.is_nan() || w == 0.0 { 8 } else { w as i64 }
}
pub fn weeks_unit(w: i64) -> &'static str {
    if w == 1 { "week" } else { "weeks" }
}
/// `Math.min(52, Math.max(1, parseInt(v, 10) || 8))`
pub fn weeks_typed(v: &str) -> i64 {
    let digits: String = {
        let t = v.trim_start();
        let (sign, rest) = match t.strip_prefix('-') {
            Some(r) => ("-", r),
            None => ("", t.strip_prefix('+').unwrap_or(t)),
        };
        let d: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if d.is_empty() { String::new() } else { format!("{sign}{d}") }
    };
    let n = digits.parse::<i64>().unwrap_or(0);
    (if n == 0 { 8 } else { n }).clamp(1, 52)
}

// ---- the speech engine ----

pub fn engine_words(state: &str) -> String {
    match state {
        "not-installed" => "Not installed",
        "stopped" => "Stopped",
        "starting" => "Starting…",
        "loading" => "Loading the model…",
        "ready" => "Ready",
        "listening" => "Listening",
        "error" => "Problem",
        "no-model" => "No speech model",
        "" => "…",
        s => return s.to_string(),
    }
    .to_string()
}
/// The dot's kind: "ok", "busy", "bad" or "".
pub fn engine_dot(state: &str) -> &'static str {
    match state {
        "listening" | "ready" => "ok",
        "starting" | "loading" => "busy",
        "error" | "not-installed" | "no-model" => "bad",
        _ => "",
    }
}
pub fn engine_detail(st: &Value) -> String {
    let mut bits = Vec::new();
    if truthy(st.get("where")) {
        bits.push(str_of(st.get("where")));
    }
    if let Some(inp) = st.get("inputState").filter(|i| truthy(i.get("name"))) {
        let icon = match inp.get("kind").and_then(Value::as_str) {
            Some("loopback") => "🔊 ",
            Some("file") => "📁 ",
            _ => "🎤 ",
        };
        bits.push(format!("{icon}{}", str_of(inp.get("name"))));
    }
    if truthy(st.get("speed")) {
        let sp = num_of(st.get("speed"));
        bits.push(format!("{}× faster than real time", js_num(js_round(1.0 / sp.max(0.001)))));
    }
    bits.join(" · ")
}
pub fn engine_message(st: &Value) -> String {
    let state = st.get("state").and_then(Value::as_str).unwrap_or("");
    if matches!(state, "error" | "loading" | "no-model" | "not-installed") { str_of(st.get("message")) } else { String::new() }
}

/// renderHardware(): what Automatic picks on this computer, and why. None: the card keeps its own words.
pub fn hardware_note(h: &Value, model: Option<&Value>) -> Option<String> {
    if !truthy(h.get("checked")) {
        return None;
    }
    let mac = h.get("platform").and_then(Value::as_str) == Some("darwin");
    let n = h.get("nano").filter(|n| truthy(Some(n)))?;
    let slow_v = model.and_then(|m| m.get("nano")).and_then(|n| n.get("slow"));
    let slow = truthy(slow_v);
    let fits = truthy(n.get("fits"));
    let first = if slow {
        format!("Sameh's AI Speech Model was too slow on it (3 seconds of sound took {} s)", str_of(slow_v))
    } else if !fits {
        format!("Sameh's AI Speech Model is not for it: {}", str_of(n.get("why")))
    } else if truthy(h.get("localReady")) {
        "Sameh's AI Speech Model runs here".to_string()
    } else {
        "Sameh's AI Speech Model can run here".to_string()
    };
    let auto_local = h.get("auto").and_then(Value::as_str) == Some("local");
    let then = if auto_local {
        if mac { "the model on this Mac" } else { "the model on this PC" }
    } else if fits && !slow {
        "the model on this computer"
    } else {
        "the model on this computer"
    };
    let chrome = if !auto_local && !truthy(h.get("chrome")) { "" } else { "" };
    Some(format!("{}{first} → {then}{chrome}", if mac { "This Mac: " } else { "This PC: " }))
}

/// placeModel(): the model on this computer listens (On this PC, or Automatic where the model runs).
pub fn on_pc(s: &Obj, model: Option<&Value>) -> bool {
    let p = s.get("speechProvider").and_then(Value::as_str).unwrap_or("");
    p == "local" || (p == "auto" && model.and_then(|m| m.get("nano")).is_some_and(|n| truthy(n.get("auto"))))
}

/// `This month: Soniox 1.2 h — about $0.15.`
pub fn usage_text(u: &Value) -> Option<String> {
    let hours = u.get("hours")?.as_object()?;
    if hours.is_empty() {
        return None;
    }
    let parts: Vec<String> = hours.iter().map(|(k, h)| format!("{k} {:.1} h", num_of(Some(h)))).collect();
    Some(format!("This month: {} — about ${:.2}.", parts.join(", "), num_of(u.get("cost"))))
}

// ---- updates ----

/// showUpdate(): None hides the Updates group (`u.state === 'off'`); else the state's words, whether "Restart now"
/// shows (and its words) and the download page.
pub struct UpdateView {
    pub text: String,
    pub restart: Option<&'static str>,
    pub page: Option<String>,
}
pub fn update_view(u: &Value) -> Option<UpdateView> {
    let state = u.get("state").and_then(Value::as_str).unwrap_or("");
    if state == "off" {
        return None;
    }
    let v = if truthy(u.get("latest")) { str_of(u.get("latest")) } else { str_of(u.get("ready")) };
    let text = match state {
        "checking" => "Looking for a new version…".to_string(),
        "current" => "This is the newest version.".to_string(),
        "waiting" => format!("Version {v} is out. It downloads when listening stops."),
        "downloading" => format!(
            "Downloading version {v}…{}",
            match u.get("progress") {
                None | Some(Value::Null) => String::new(),
                p => format!(" {}%", str_of(p)),
            }
        ),
        "verifying" => format!("Checking version {v}…"),
        "ready" => format!("Version {} is ready. It goes in the next time the app opens.", str_of(u.get("ready"))),
        "manual" => format!("Version {v} is out{}.", if truthy(u.get("why")) { format!(" ({})", str_of(u.get("why"))) } else { String::new() }),
        "error" => format!("Could not update: {}.", str_of(u.get("error"))),
        _ => String::new(),
    };
    let restart = (state == "ready").then(|| if truthy(u.get("mac")) { "Update now" } else { "Restart now" });
    let page = (state == "manual" && truthy(u.get("page"))).then(|| str_of(u.get("page")));
    Some(UpdateView { text, restart, page })
}
/// loadUpdate() asks again in 3 s while it is on its way.
pub fn update_busy(u: &Value) -> bool {
    matches!(u.get("state").and_then(Value::as_str), Some("checking" | "downloading" | "waiting" | "verifying"))
}

// ---- English ----

pub fn en_norm(t: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in t.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}
/// enChosen(it)
pub fn en_chosen(s: &Obj, it: &Value) -> bool {
    let v = it.get("v").and_then(Value::as_str).unwrap_or("");
    if v == "apibible" {
        s.get("englishVersion").and_then(Value::as_str) == Some("apibible") && s.get("apiBibleId") == it.get("id")
    } else {
        str_or(s, "englishVersion", "kjv") == v
    }
}
/// The initials of the one chosen (on its tab too) and the words in the box.
pub fn en_current(s: &Obj, list: Option<&Value>) -> (String, String) {
    let cur = list.and_then(|l| l.get("items")).and_then(Value::as_array).and_then(|items| items.iter().find(|it| en_chosen(s, it)));
    let abbr = match cur {
        Some(c) => str_of(c.get("abbr")),
        None if s.get("englishVersion").and_then(Value::as_str) == Some("apibible") => str_or(s, "apiBibleAbbr", "API.Bible"),
        None => str_or(s, "englishVersion", "kjv").to_uppercase(),
    };
    let text = match cur {
        Some(c) => format!("{} · {}", str_of(c.get("abbr")), str_of(c.get("name"))),
        None => abbr.clone(),
    };
    (abbr, text)
}
/// One row of the list as renderEnglishList() drew it.
#[derive(Debug, Clone, PartialEq)]
pub struct EnRow {
    pub index: usize,
    pub on: bool,
    pub abbr: String,
    pub name: String,
    pub where_: String,
    pub need: bool,
}
pub fn en_rows(s: &Obj, list: &Value, search: &str) -> Vec<EnRow> {
    let items: &[Value] = list.get("items").and_then(Value::as_array).map_or(&[], |v| v.as_slice());
    let esv_key = truthy(list.get("esvKey"));
    let words: Vec<String> = en_norm(search).split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect();
    let mut out = Vec::new();
    for (i, it) in items.iter().enumerate() {
        let abbr = str_of(it.get("abbr"));
        let nm = str_of(it.get("name"));
        let twins = items.iter().filter(|x| str_of(x.get("abbr")) == abbr && str_of(x.get("name")) == nm).count() > 1;
        let name = if twins && truthy(it.get("desc")) { format!("{nm} · {}", str_of(it.get("desc"))) } else { nm };
        let hay = en_norm(&format!("{abbr} {name}"));
        if !words.is_empty() && !words.iter().all(|w| hay.contains(w.as_str())) {
            continue;
        }
        let wh = it.get("where").and_then(Value::as_str).unwrap_or("");
        let need = wh == "esv" && !esv_key;
        let where_ = match wh {
            "pc" if it.get("ready") == Some(&Value::Bool(false)) => "On this PC · still downloading",
            "pc" => "On this PC · free · offline",
            "esv" if need => "Online · needs a free ESV key",
            "esv" => "Online · ESV",
            _ => "Online · API.Bible",
        };
        out.push(EnRow { index: i, on: en_chosen(s, it), abbr, name, where_: where_.into(), need });
    }
    out
}
/// The words under the list (with "Check again" when there is an API.Bible key) and the error part.
pub struct EnNote {
    pub text: String,
    pub error: Option<String>,
    pub again: bool,
}
pub fn en_note(list: &Value) -> EnNote {
    let items: &[Value] = list.get("items").and_then(Value::as_array).map_or(&[], |v| v.as_slice());
    let wh = |w: &str| items.iter().filter(|x| x.get("where").and_then(Value::as_str) == Some(w)).count();
    let key = truthy(list.get("apiBibleKey"));
    let when = if truthy(list.get("apiBibleCheckedAt")) { local_date(list.get("apiBibleCheckedAt")) } else { String::new() };
    let mut text = format!("{} translations: {} on this PC, the ESV", items.len(), wh("pc"));
    if key {
        text += &format!(", {} from API.Bible{}.", wh("apibible"), if when.is_empty() { String::new() } else { format!(" (list of {when})") });
    } else {
        text += ". A free API.Bible key adds NIV, NKJV, NLT and more.";
    }
    let error = truthy(list.get("apiBibleError")).then(|| format!("Could not ask API.Bible just now: {}", str_of(list.get("apiBibleError"))));
    EnNote { text, error, again: key }
}
/// After a key is saved or changed, the list is asked for again.
pub fn en_list_stale(s: &Obj, list: &Value) -> bool {
    truthy(list.get("apiBibleKey")) != truthy(s.get("apiBibleKeySet")) || truthy(list.get("esvKey")) != truthy(s.get("esvKeySet"))
}
/// pickEnglish(): what is saved for a translation of the list.
pub fn en_pick(it: &Value) -> Obj {
    let mut m = Obj::new();
    if it.get("v").and_then(Value::as_str) == Some("apibible") {
        m.insert("englishVersion".into(), Value::from("apibible"));
        m.insert("apiBibleId".into(), it.get("id").cloned().unwrap_or(Value::Null));
        m.insert("apiBibleAbbr".into(), it.get("abbr").cloned().unwrap_or(Value::Null));
    } else {
        m.insert("englishVersion".into(), it.get("v").cloned().unwrap_or(Value::Null));
    }
    m
}

/// `new Date(x).toLocaleDateString()` (en-US: 12/21/2026), on this computer's clock.
pub fn local_date(v: Option<&Value>) -> String {
    use chrono::{Local, TimeZone};
    let dt = match v {
        Some(Value::Number(n)) => n.as_f64().and_then(|ms| Local.timestamp_millis_opt(ms as i64).single()),
        Some(Value::String(s)) => chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Local)).or_else(|| {
            chrono::NaiveDate::parse_from_str(s.get(..10).unwrap_or(s), "%Y-%m-%d").ok().and_then(|d| {
                d.and_hms_opt(0, 0, 0).and_then(|n| Local.from_local_datetime(&n).single())
            })
        }),
        _ => None,
    };
    match dt {
        Some(d) => d.format("%-m/%-d/%Y").to_string(),
        None => "Invalid Date".into(),
    }
}

// ---- the tabs' words, the search ----

pub fn provider_name(p: &str) -> &'static str {
    match p {
        "google" => "Automatic",
        "local" => "On this PC",
        "auto" => "Automatic",
        "soniox" => "Soniox",
        _ => "",
    }
}
pub fn background_name(b: &str) -> &'static str {
    match b {
        "dark" => "Dark",
        "black" => "Black",
        "light" => "Light",
        "transparent" => "Transparent",
        "green" => "Green screen",
        _ => "",
    }
}

/// wordsOf(): lower case, split at whatever is not a letter or a digit
pub fn words_of(t: &str) -> Vec<String> {
    t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}
/// Every word asked for begins a word of the text («line» is not in «online»).
pub fn matches(words: &[String], text: &str) -> bool {
    let hay = words_of(text);
    words.iter().all(|w| hay.iter().any(|h| h.starts_with(w.as_str())))
}
/// noFind's words
pub fn found_text(q: &str, found: usize, side: bool) -> String {
    if found == 1 {
        format!("1 setting matches “{q}”.")
    } else if found > 0 {
        format!("{found} settings match “{q}”.")
    } else if side {
        format!("“{q}” is on the right.")
    } else {
        format!("Nothing matches “{q}”. Try another word.")
    }
}

/// `/^[^\s@]+@[^\s@]+\.[^\s@]+$/`
pub fn email_ok(e: &str) -> bool {
    let bad = |c: char| c.is_whitespace() || c == '@';
    let Some((user, host)) = e.split_once('@') else { return false };
    if user.is_empty() || user.chars().any(bad) || host.chars().any(bad) {
        return false;
    }
    // some dot with something before and after it
    host.char_indices().any(|(i, c)| c == '.' && i > 0 && i + 1 < host.len())
}

/// The verses set to "Card only" on their cards, by name (refLabel in English).
pub fn card_only_names(s: &Obj) -> Vec<String> {
    let Some(only) = s.get("cardOnly").and_then(Value::as_array) else { return Vec::new() };
    only.iter()
        .map(|k| {
            let k = str_of(Some(k));
            let n: Vec<f64> = k.split(':').map(|p| p.trim().parse::<f64>().unwrap_or(f64::NAN)).collect();
            let get = |i: usize| n.get(i).copied().unwrap_or(f64::NAN);
            let (b, c, v) = (get(0), get(1), get(2));
            let label = if b.is_finite() && b >= 1.0 && b <= 66.0 {
                aca_text::ref_label(
                    &aca_text::Passage { book: b as u8, chapter: c.is_finite().then_some(c as i64), verse: v.is_finite().then_some(v as i64), verse_end: None },
                    true,
                    true,
                )
            } else {
                String::new()
            };
            if label.is_empty() { k } else { label }
        })
        .collect()
}

pub fn cast_wireless(mac: bool) -> &'static str {
    if mac {
        "On a Mac: Control Centre → Screen Mirroring → the Apple TV or AirPlay TV, then Use As Separate Display. Then pick it under Show the display on."
    } else {
        "On Windows: press Windows + K and pick the TV, then press Windows + P and choose Extend. Then pick it under Show the display on."
    }
}

/// The phone remote's addresses (https first) and the viewer's on this network, from /api/status.
/// A page on this network ("": there is none): the plain address, which a phone opens without a warning. (The https one is for
/// the remote's microphone; the page says so where it is needed.)
fn lan_page(st: &Value, page: &str) -> String {
    match st.get("addresses").and_then(Value::as_array).and_then(|a| a.first()) {
        Some(a) if truthy(Some(a)) => format!("{}/{page}", str_of(Some(a))),
        _ => String::new(),
    }
}
/// A long link as it is shown: its beginning and its end, which is what a new one has different (cut off at the end, every new link
/// looked like the old one)
pub fn short_link(url: &str) -> String {
    let c: Vec<char> = url.chars().collect();
    if c.len() <= 27 { url.into() } else { format!("{}…{}", c[..17].iter().collect::<String>(), c[c.len() - 9..].iter().collect::<String>()) }
}
pub fn lan_remote(st: &Value) -> String {
    lan_page(st, "remote")
}
pub fn lan_viewer(st: &Value) -> String {
    lan_page(st, "viewer")
}

/// tunnelPaint(st)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TunnelView {
    pub disabled: bool,
    pub checked: bool,
    pub note: String,
    pub url: Option<String>,
    pub web_viewer: String,
}
pub fn tunnel_view(st: &Value) -> TunnelView {
    let state = st.get("state").and_then(Value::as_str).unwrap_or("");
    let url = str_of(st.get("url"));
    let web_viewer = if !truthy(st.get("error")) && state == "on" && !url.is_empty() {
        origin(&url).map(|o| format!("{o}/viewer")).unwrap_or_default()
    } else {
        String::new()
    };
    if st.is_null() || truthy(st.get("error")) {
        return TunnelView { disabled: true, checked: false, note: "Only on the PC the app runs on.".into(), url: None, web_viewer };
    }
    let note = match state {
        "starting" => if truthy(st.get("message")) { str_of(st.get("message")) } else { "Starting…".into() },
        "error" => format!("It could not start: {}", str_of(st.get("message"))),
        "on" => "On. The link changes when the app restarts (scan again then).".into(),
        _ => String::new(),
    };
    let show = state == "on" && !url.is_empty();
    TunnelView { disabled: false, checked: state == "on" || state == "starting", note, url: show.then_some(url), web_viewer }
}
/// `new URL(u).origin`
pub fn origin(u: &str) -> Option<String> {
    let (scheme, rest) = u.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || scheme.is_empty() {
        return None;
    }
    Some(format!("{}://{}", scheme.to_lowercase(), host.to_lowercase()))
}

/// A playlist's line: "12 videos (newest 15 only) · updated 12/21/2026"
pub fn playlist_line(p: &Value) -> String {
    let n = p.get("videos").and_then(Value::as_array).map_or(0, Vec::len);
    let mut t = format!("{n} videos");
    if truthy(p.get("partial")) {
        t += " (newest 15 only)";
    }
    if truthy(p.get("fetchedAt")) {
        t += &format!(" · updated {}", local_date(p.get("fetchedAt")));
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    /// The remote on this network: the first address (the one phones can reach), the plain one
    #[test]
    fn the_remote_on_this_network() {
        let st = json!({ "addresses": ["http://192.168.1.183:5050", "http://172.23.144.1:5050"], "secureAddresses": ["https://192.168.1.183:5443"] });
        assert_eq!((lan_remote(&st), lan_viewer(&st)), ("http://192.168.1.183:5050/remote".to_string(), "http://192.168.1.183:5050/viewer".to_string()));
        assert_eq!((lan_remote(&json!({ "addresses": [] })), lan_remote(&Value::Null)), (String::new(), String::new()));
        assert_eq!(short_link("https://quiet-river-by-the-hill.trycloudflare.com/remote#t=AbCdEfGhIjKlMnOpQrStUvWxYz012345"), "https://quiet-riv…xYz012345");
        assert_eq!(short_link("http://192.168.1.20:5050/r"), "http://192.168.1.20:5050/r");
    }
    #[test]
    fn words_beside_the_sliders() {
        assert_eq!(lead_text(1.0), "1 s before the end");
        assert_eq!(lead_text(0.25), "0.25 s before the end");
        assert_eq!(lead_text(0.0), "at the last word");
        assert_eq!(early_text(4.0), "3 s before its words");
        assert_eq!(early_text(-2.0), "3 s after its words");
        assert_eq!(early_text(0.5), "0.5 s after its words");
        assert_eq!(early_text(1.0), "as its words begin");
        assert_eq!(pause_text(0.5), "0.50 s");
        assert_eq!(percent_text(0.55), "55%");
        assert_eq!(ms_text(450.0), "0.45 s");
        assert_eq!(ms_text(500.0), "0.5 s");
        assert_eq!(ms_text(1000.0), "1.0 s");
        assert_eq!(on_step(0.5500000000000002, 0.3, 1.2, 0.05), 0.55);
        assert_eq!(weeks_typed("abc"), 8);
        assert_eq!(weeks_typed("70"), 52);
        assert_eq!(weeks_typed("-3"), 1);
        assert_eq!(weeks_typed(" 12x"), 12);
    }
    #[test]
    fn switches_and_their_defaults() {
        let s: Obj = serde_json::from_value(json!({ "autoShow": false, "tashkeel": 0, "readAlong": "yes" })).unwrap();
        assert!(!is_on(&s, "autoShow"));
        assert!(!is_on(&s, "tashkeel"));
        assert!(is_on(&s, "readAlong"));
        assert!(is_on(&s, "catchQuotes"));
        assert!(!is_on(&s, "autoGain"));
    }
    #[test]
    fn small_rules() {
        assert!(email_ok("a@b.co"));
        assert!(!email_ok("a@b"));
        assert!(!email_ok("a b@c.d"));
        assert!(!email_ok("@c.d"));
        assert_eq!(origin("https://Abc-Def.trycloudflare.com/r/123?x"), Some("https://abc-def.trycloudflare.com".into()));
        assert_eq!(matches(&words_of("line"), "Online · ESV"), false);
        assert!(matches(&words_of("spee"), "Listening Speech recognition"));
        assert_eq!(en_norm("New  King-James (NKJV)"), "new king james nkjv");
        let s: Obj = serde_json::from_value(json!({ "cardOnly": ["43:3:16", "x"] })).unwrap();
        assert_eq!(card_only_names(&s), vec!["John 3:16".to_string(), "x".to_string()]);
    }
}

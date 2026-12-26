//! The settings as the server keeps them (saved, changed, watched for a change by hand) and the speech engine's wiring:
//! its settings, its events into the pages, the history and the log (server.js 395-441, 688-1153, 2065-2150).
//!
//! Dropped with Google listening and the Python engine: Chrome, the model's download and its 3-second test (the model
//! ships in the app's folder, and without Google there is nothing else to listen with), the processor check.
use crate::settings::{self, AUTO_SWITCHES, SECRET_KEYS, Settings};
use crate::{AppEvent, Fx, Server, State, disk, js, lk};
use aca_speech_api::SpeechEvent;
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

/// USD an hour. Soniox real-time (stt-rt-v6): about $0.12, charged for as long as a stream is open (it is open only
/// while listening).
const PRICES: [(&str, f64); 2] = [("soniox", 0.12), ("google", 0.0)];
const PAID: [&str; 1] = ["soniox"];
const MODEL_LABEL: &str = "Sameh's AI Speech Model";
const IS_MAC: bool = cfg!(target_os = "macos");

fn mtime(p: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(p).ok()?.modified().ok()
}
fn here() -> &'static str {
    if IS_MAC { "Mac" } else { "PC" }
}

impl Server {
    pub(crate) fn save_settings(&self, st: &mut State) -> std::io::Result<()> {
        settings::save(self.settings_file(), &st.settings)?;
        st.settings_mtime = mtime(self.settings_file());
        Ok(())
    }

    /// `settingsChanged(before)`: every page told, the speech engine set, the other parts told
    pub(crate) fn settings_changed_in(&self, st: &mut State, fx: &mut Vec<Fx>, before: &Settings) {
        self.broadcast("settings", &self.public_settings_of(st));
        self.apply_speech_settings(st);
        fx.push(Fx::SettingChanged(Value::Object(before.s.clone()), Value::Object(st.settings.s.clone())));
        if before.get("speechProvider") != st.settings.get("speechProvider") {
            self.broadcast("model", &self.model_info_of(st));
        }
        if before.get("font") != st.settings.get("font") {
            fx.push(Fx::Font(st.settings.str("font").to_string()));
        }
        self.emit(AppEvent::Settings { before: Value::Object(before.s.clone()), after: Value::Object(st.settings.s.clone()) });
    }

    /// `POST /api/settings`: cleaned, saved, and every console told. The settings as pages see them, or why they could
    /// not be saved.
    pub fn post_settings(&self, body: &Value) -> Result<Value, String> {
        let r = self.post_settings_in(body);
        if body.get("picturesSeen").is_some() {
            self.link_again(); // (what is said beside the code on the screen)
        }
        r
    }
    fn post_settings_in(&self, body: &Value) -> Result<Value, String> {
        self.locked(|st, fx| {
            let before = st.settings.clone();
            let mut next = settings::clean(body);
            // Soniox chosen: it hears Arabic and English at once, so it listens for both (7 Dec 2026, the user), unless a
            // language comes in the same change. It can still be set to Arabic only after.
            if next.get("speechProvider").and_then(Value::as_str) == Some("soniox") && before.str("speechProvider") != "soniox"
                && !next.contains_key("listenLang")
            {
                next.insert("listenLang".into(), json!("auto"));
            }
            st.settings = st.settings.with(&next);
            self.save_settings(st).map_err(|e| format!("Could not write settings.json: {e}"))?;
            // what goes on the screen by itself, as it was switched (so a service can be gone through again; never a key)
            let turned: Vec<String> = AUTO_SWITCHES.iter().filter(|(k, _)| before.on(k) != st.settings.on(k))
                .map(|(k, n)| format!("{n} {}", if st.settings.on(k) { "on" } else { "off" })).collect();
            if !turned.is_empty() {
                self.log_line("settings", &turned.join(", "));
            }
            self.settings_changed_in(st, fx, &before);
            Ok(self.public_settings_of(st))
        })
    }

    /// `POST /api/english/keys` (this PC only): the keys of the Bible services and of Soniox, kept in settings.json and
    /// never sent to a page.
    pub fn post_keys(&self, b: &Value) -> Result<Value, String> {
        self.locked(|st, fx| {
            for k in SECRET_KEYS {
                if let Some(Value::String(_)) = b.get(k) {
                    st.settings.secrets.insert(k.into(), Value::String(settings::clean_key(b.get(k))));
                }
            }
            fx.push(Fx::KeysChanged);
            let key = Self::cloud_key(st);
            if key != st.cloud_key {
                st.cloud_key = key.clone();
                self.speech_engine().set_cloud_key(&key);
            }
            self.save_settings(st).map_err(|e| format!("Could not write settings.json: {e}"))?;
            let p = self.public_settings_of(st);
            self.broadcast("settings", &p);
            Ok(p)
        })
    }

    /// settings.json changed by hand (a look every 1.5 s, as fs.watchFile): read again and used.
    pub(crate) fn watch_settings(&self) {
        let me = self.me.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(1500));
                let Some(s) = me.upgrade() else { return };
                if s.stopping() {
                    return;
                }
                let file = s.settings_file().to_path_buf();
                let Some(m) = mtime(&file) else { continue };
                if Some(m) == lk(&s.st).settings_mtime {
                    continue;
                }
                std::thread::sleep(Duration::from_millis(300));
                let Some(m) = mtime(&file) else { continue };
                s.locked(|st, fx| {
                    if Some(m) == st.settings_mtime {
                        return;
                    }
                    st.settings_mtime = Some(m);
                    let before = st.settings.clone();
                    let keys = |st: &State| format!("{}|{}", s.bible_key(st, "esvKey"), s.bible_key(st, "apiBibleKey"));
                    let keys_before = keys(st);
                    let (fresh, loaded) = settings::load(&file);
                    match loaded {
                        settings::Loaded::Repaired => s.log("  settings.json had a small mistake in it. Repaired it (the original is kept as settings.broken.json)."),
                        settings::Loaded::Unreadable => s.log("  settings.json could not be read, so the default settings are used (the original is kept as settings.broken.json)."),
                        _ => {}
                    }
                    st.settings = fresh;
                    if keys(st) != keys_before {
                        fx.push(Fx::KeysChanged);
                    }
                    s.log("settings.json was changed by hand. Using the new settings.");
                    s.settings_changed_in(st, fx, &before);
                });
            }
        });
    }

    // ---- the speech engine's settings

    /// The speech service that listens: the model on this computer, or Soniox (paid). ('auto' and 'google', of old
    /// settings, are the model on this computer: there is no Google listening in this version.)
    pub(crate) fn provider(st: &State) -> &'static str {
        if st.settings.str("speechProvider") == "soniox" { "soniox" } else { "local" }
    }
    fn cloud_key(st: &State) -> String {
        let p = Self::provider(st);
        if PAID.contains(&p) { st.settings.secret(&format!("{p}Key")).to_string() } else { String::new() }
    }
    pub(crate) fn live_input(st: &State) -> Value {
        if st.phone_in {
            json!({ "kind": "phone", "name": "" }) // (mic.rs: for as long as a phone is the microphone)
        } else if st.settings.str("inputKind") == "loopback" {
            json!({ "kind": "loopback", "name": st.settings.str("speakerName") })
        } else {
            json!({ "kind": "mic", "name": st.settings.str("micName") })
        }
    }
    fn model_dir(&self) -> PathBuf {
        let name = std::fs::read_to_string(self.root_dir().join("engine").join("church-model.json")).ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|j| j.get("name").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| "sameh-speech-model-v3".into());
        self.root_dir().join("engine").join("models").join(name)
    }
    fn speech_config(&self, st: &State) -> Map<String, Value> {
        let s = &st.settings;
        let record = if s.on("recordService") { self.data_dir().join("recordings").to_string_lossy().into_owned() } else { String::new() };
        let boost = s.f64("speechBoost");
        let mut c = Map::new();
        c.insert("language".into(), json!(s.str("listenLang")));
        c.insert("pause".into(), s.get("pause").cloned().unwrap_or(json!(0.5)));
        c.insert("sensitivity".into(), s.get("sensitivity").cloned().unwrap_or(json!(0.5)));
        c.insert("provider".into(), json!(Self::provider(st)));
        c.insert("modelDir".into(), json!(self.model_dir().to_string_lossy()));
        c.insert("record".into(), json!(record));
        c.insert("autoGain".into(), json!(s.not_false("autoGain")));
        c.insert("rawMic".into(), json!(s.not_false("micRaw")));
        c.insert("boost".into(), js::num(if boost.is_nan() || boost == 0.0 { 1.5 } else { boost }));
        c
    }
    /// `applySpeechSettings()`, its part that needs the state: the lines on the screen, then the rest once the state is
    /// let go (the hymn titles for the hints come from another part).
    pub(crate) fn apply_speech_settings(&self, st: &mut State) {
        self.apply_speech_now(st);
    }
    fn apply_speech_now(&self, st: &mut State) {
        let sp = self.speech_engine();
        let mut cfg = self.speech_config(st);
        let provider = Self::provider(st);
        let was = sp.config().get("provider").and_then(Value::as_str).unwrap_or("").to_string();
        let hints = PAID.contains(&provider) && st.settings.not_false("speechHints");
        cfg.insert("keyterms".into(), Value::Array(if hints { st.keyterms.iter().map(|t| json!(t)).collect() } else { Vec::new() }));
        // (a key pasted into settings.json in Notepad, too)
        let key = Self::cloud_key(st);
        let key_changed = key != st.cloud_key;
        st.cloud_key = key.clone();
        sp.set_config(Value::Object(cfg));
        if key_changed {
            sp.set_cloud_key(&key);
        } else if was != provider && js::truthy(sp.status().get("running")) {
            sp.restart();
        }
        self.send_phrases(st);
        if sp.input().get("kind").and_then(Value::as_str) != Some("file") {
            let want = Self::live_input(st);
            let have = sp.input();
            if want.get("kind") != have.get("kind") || want.get("name") != have.get("name") {
                sp.set_input(want);
            }
        }
    }
    /// The words to listen out for (cloud services that take a hint list): the words that name a hymn, the books of the
    /// Bible and the hymn titles. (Without «ترنيمة» in the list Soniox wrote it «تقريباً» every time in a family's test
    /// on 26 Nov; with it, every time right.)
    fn keyterms(&self) -> Vec<String> {
        let mut out: Vec<String> = ["ترنيمة", "ترانيم", "نرنم"].iter().map(|s| s.to_string()).collect();
        out.extend(aca_text::BOOK_DEFS.iter().map(|b| crate::phrases::strip_marks(b.ar, false)));
        for t in self.parts().videos.hymn_titles() {
            let t = js::trim(&t).to_string();
            if !t.is_empty() && js::len16(&t) <= 40 {
                out.push(t);
            }
        }
        let mut seen = std::collections::HashSet::new();
        out.retain(|t| seen.insert(t.clone()));
        out.truncate(100);
        out
    }
    /// The hymn titles changed (or the app started): the hints of a paid speech service again.
    pub fn refresh_keyterms(&self) {
        let k = self.keyterms();
        let mut st = lk(&self.st);
        if k != st.keyterms {
            st.keyterms = k;
            self.apply_speech_now(&mut st);
        }
    }

    /// `modelInfo()`: the model on this computer comes with the app (nothing to download)
    fn model_info_of(&self, st: &State) -> Value {
        json!({ "state": "idle", "step": "", "error": "", "startedAt": 0, "ready": true, "modelMB": 0, "which": "nano", "label": MODEL_LABEL,
            "expectMB": 290, "auto": false, "nano": { "fits": true, "why": "", "slow": st.settings.get("nanoSlow").cloned().unwrap_or(json!(0)), "auto": true },
            "provider": st.settings.str("speechProvider"), "mac": IS_MAC })
    }
    pub fn model_info(&self) -> Value {
        self.model_info_of(&lk(&self.st))
    }
    /// `hardwareInfo()`
    fn hardware_info(&self, st: &State) -> Value {
        json!({ "checked": true, "chrome": false, "localReady": true, "auto": "local", "provider": Self::provider(st),
            "platform": if IS_MAC { "darwin" } else if cfg!(windows) { "win32" } else { "linux" }, "nano": { "fits": true, "why": "" }, "model": MODEL_LABEL })
    }
    /// `usageNow()`: what the cloud service has cost this month (data\usage.json: seconds per month and service)
    pub fn usage_now(&self) -> Value {
        let st = lk(&self.st);
        let month = disk::today()[..7].to_string();
        let m = st.usage.get(&month).and_then(Value::as_object).cloned().unwrap_or_default();
        let mut hours = Map::new();
        let mut cost = 0.0;
        for (k, s) in &m {
            let h = js::number(Some(s)) / 3600.0;
            cost += h * PRICES.iter().find(|(p, _)| p == k).map_or(0.0, |(_, c)| *c);
            hours.insert(k.clone(), js::num(h));
        }
        json!({ "month": month, "hours": hours, "cost": js::num(js::round(cost * 100.0) / 100.0) })
    }
    /// `GET /api/speech`
    pub fn speech_info(&self) -> Value {
        let sp = self.speech_engine();
        let mut o = crate::plan::obj(sp.status());
        let log = sp.log();
        let from = log.len().saturating_sub(200);
        o.insert("log".into(), json!(log[from..]));
        o.insert("devices".into(), sp.devices());
        o.insert("usage".into(), self.usage_now());
        o.insert("hardware".into(), self.hardware_info(&lk(&self.st)));
        Value::Object(o)
    }

    /// Listening on or off (the console, the phone, the desktop program)
    pub fn set_listening(&self, on: bool, by: &str) {
        if on && by != "phone" {
            self.clear_sleep_notice();
        }
        self.speech_engine().set_listening(on);
        let mut h = Map::new();
        if by == "phone" {
            h.insert("by".into(), json!("phone"));
        }
        self.history(if on { "listen-on" } else { "listen-off" }, h);
        self.log_line("speech", &format!("Listening {} ({by})", if on { "on" } else { "off" }));
        if by != "phone" {
            self.emit(AppEvent::Listening(on));
        }
    }
    /// `listenOffForSleep(message)`: the PC going to sleep (the desktop program tells): listening stops, as with Stop,
    /// and does not start again by itself when the PC wakes: a paid speech service would go on counting with nobody
    /// there (29 Nov). The consoles say so until listening is turned on again, and a console that comes back after the
    /// sleep is told too.
    pub fn listen_off_for_sleep(&self, message: Option<&str>) -> bool {
        let sp = self.speech_engine();
        if !sp.listening() {
            return false;
        }
        sp.set_listening(false);
        let mut h = Map::new();
        h.insert("by".into(), json!("sleep"));
        self.history("listen-off", h);
        self.log_line("speech", "Listening off (the PC went to sleep)");
        self.emit(AppEvent::Listening(false));
        let n = json!({ "key": "sleep", "message": message.unwrap_or("Listening stopped when the PC went to sleep. Press Listen to start again.") });
        lk(&self.st).sleep_notice = Some(n.clone());
        self.broadcast("notice", &n);
        true
    }
    pub(crate) fn clear_sleep_notice(&self) {
        if lk(&self.st).sleep_notice.take().is_some() {
            self.broadcast("notice", &json!({ "key": "sleep", "clear": true }));
        }
    }

    /// `POST /api/speech/input`: a microphone, this PC's sound, or a test recording
    pub fn speech_input(&self, b: &Value) -> Result<Value, String> {
        let sp = self.speech_engine().clone();
        if b.get("kind").and_then(Value::as_str) == Some("file") {
            let p = js::str_or(b.get("path"), "");
            if p.is_empty() || !std::path::Path::new(&p).exists() {
                return Err("That file could not be found.".into());
            }
            let t = js::number(b.get("t"));
            sp.set_input(json!({ "kind": "file", "path": p, "play": b.get("play") != Some(&json!(false)), "realtime": true, "t": if t.is_finite() { js::num(t.max(0.0)) } else { json!(0) } }));
            if !sp.listening() {
                sp.set_listening(true);
            }
        } else {
            let mut patch = Map::new();
            if b.get("kind").and_then(Value::as_str) == Some("loopback") {
                patch.insert("inputKind".into(), json!("loopback"));
                patch.insert("speakerName".into(), json!(js::str_or(b.get("name"), "")));
            } else {
                patch.insert("inputKind".into(), json!("mic"));
                patch.insert("micName".into(), json!(js::str_or(b.get("name"), "")));
            }
            let devices = sp.devices();
            self.locked(|st, fx| {
                let before = st.settings.clone();
                // chosen now: a device not plugged in at the last look is not gone back to
                let mut p = settings::clean(&Value::Object(patch));
                p.insert("micBefore".into(), json!(""));
                p.insert("speakerBefore".into(), json!(""));
                st.settings = st.settings.with(&p);
                let _ = self.save_settings(st);
                self.clear_notice_in(st, "inputGone");
                self.mic_let_go(st);
                if sp.input().get("kind").and_then(Value::as_str) == Some("file") {
                    sp.file_control("stop", None);
                }
                self.input_there(st, fx, &devices); // (one that is not plugged in: the Windows default until it is)
                sp.set_input(Self::live_input(st));
                self.settings_changed_in(st, fx, &before);
            });
        }
        Ok(sp.status())
    }
    /// the notice's button: the Windows default from now on, not the device that was not plugged in
    pub fn keep_default_input(&self) {
        self.locked(|st, fx| {
            let before = st.settings.clone();
            let mut p = Map::new();
            p.insert("micBefore".into(), json!(""));
            p.insert("speakerBefore".into(), json!(""));
            st.settings = st.settings.with(&p);
            let _ = self.save_settings(st);
            self.clear_notice_in(st, "inputGone");
            self.settings_changed_in(st, fx, &before);
        });
    }

    /// `inputThere(d)`: the microphone (or the speakers, for this PC's sound) chosen in the settings is looked for in
    /// Windows' list each time the engine sends it: when the app starts and whenever a device is plugged in or out. Not
    /// in the list: the app listens to the Windows default, which is there, and keeps the name, to go back to it when it
    /// is plugged in again. (5 Dec: an audio interface plugged in one evening and unplugged with the app closed was still
    /// the choice when the app started again; the console said "(not connected)", and until 3.4.17 the engine tried it
    /// again every 15 seconds.)
    pub(crate) fn input_there(&self, st: &mut State, fx: &mut Vec<Fx>, d: &Value) {
        let lp = st.settings.str("inputKind") == "loopback";
        let all: Vec<&Value> = d.get(if lp { "speakers" } else { "mics" }).and_then(Value::as_array)
            .map(|a| a.iter().filter(|m| js::truthy(m.get("name"))).collect()).unwrap_or_default();
        if all.is_empty() {
            return; // (no list, or one that could not be read: it says nothing)
        }
        let list: Vec<String> = all.iter().map(|m| js::string(m.get("name"))).collect();
        let def = all.iter().find(|m| js::truthy(m.get("default"))).map(|m| js::string(m.get("name")));
        let (name_key, before_key) = if lp { ("speakerName", "speakerBefore") } else { ("micName", "micBefore") };
        let name = st.settings.str(name_key).to_string();
        let gone = st.settings.str(before_key).to_string();
        let find = |n: &str| list.iter().find(|x| *x == n).or_else(|| list.iter().find(|x| same_device(x, n))).cloned();
        let what = format!("{}{}", if lp { "this PC’s sound on the Windows default speakers" } else { "the Windows default microphone" },
            def.map(|d| format!(" ({d})")).unwrap_or_default());
        let say_gone = |s: &Server, st: &mut State, n: &str| {
            s.notice_in(st, "inputGone", &format!("“{n}” is not plugged in, so the app listens to {what}. When it is plugged in again, the app goes back to it."),
                Some(json!({ "label": "Keep the default", "post": "/api/speech/keep-default" })), 0);
        };
        let mut patch = Map::new();
        if !name.is_empty() {
            if list.contains(&name) {
                return;
            }
            // (the same device, numbered again by Windows: «Microphone (2- UMC204HD 192k)»)
            match find(&name) {
                Some(same) => {
                    patch.insert(name_key.into(), json!(same));
                }
                None => {
                    patch.insert(name_key.into(), json!(""));
                    patch.insert(before_key.into(), json!(name));
                }
            }
        } else if !gone.is_empty() {
            let Some(back) = find(&gone) else {
                // (said once each time the app starts)
                if !Self::notice_live(st, "inputGone") {
                    say_gone(self, st, &gone);
                }
                return;
            };
            patch.insert(name_key.into(), json!(back));
            patch.insert(before_key.into(), json!(""));
        } else {
            return;
        }
        let was = st.settings.clone();
        st.settings = st.settings.with(&patch);
        let _ = self.save_settings(st); // (kept until the app closes)
        if js::truthy(patch.get(before_key)) {
            self.log_line("speech", &format!("“{name}” is not in Windows’ list of devices: listening to {what} until it is plugged in"));
            say_gone(self, st, &name);
        } else if !gone.is_empty() {
            self.log_line("speech", &format!("“{gone}” is plugged in again: listening to it"));
            let back = js::string(patch.get(name_key));
            self.notice_in(st, "inputGone", &format!("“{back}” is plugged in again: the app listens to it."), None, 10000);
        } else {
            self.log_line("speech", &format!("“{name}” is listed as “{}” now: the same device", js::string(patch.get(name_key))));
        }
        self.settings_changed_in(st, fx, &was);
    }

    // ---- the engine's events

    /// The engine set as the settings say, its events followed, and started.
    pub(crate) fn start_speech(&self) {
        let sp = self.speech_engine().clone();
        let rx = sp.subscribe();
        let me = self.me.clone();
        std::thread::spawn(move || {
            while let Ok(ev) = rx.recv() {
                let Some(s) = me.upgrade() else { return };
                if s.stopping() {
                    return;
                }
                s.on_speech(ev);
            }
        });
        let k = self.keyterms();
        {
            let mut st = lk(&self.st);
            st.keyterms = k;
            // (the input is given last, by apply_speech_now and only when it is not the engine's already, as the old
            // applySpeechSettings did: set_input starts an engine that is not running, and one started before its
            // config had no model folder, so the config restarted it and the model was loaded twice at every start)
            let mut cfg = self.speech_config(&st);
            cfg.insert("maxLen".into(), json!(15));
            sp.set_config(Value::Object(cfg));
            st.cloud_key = Self::cloud_key(&st);
            sp.set_cloud_key(&st.cloud_key);
            // The model the default where it runs: a computer listening with Google goes to Automatic once (Google is
            // not in this version: Automatic is the model on this computer).
            let asked = if IS_MAC { "macModelAsked" } else { "nanoAsked" };
            if !st.settings.on(asked) {
                let mv = st.settings.str("speechProvider") == "google";
                let mut p = Map::new();
                p.insert(asked.into(), json!(true));
                if mv {
                    p.insert("speechProvider".into(), json!("auto"));
                }
                st.settings = st.settings.with(&p);
                let _ = self.save_settings(&mut st); // (asked again next time)
                if mv {
                    sp.add_log(&format!("Speech recognition: Google → Automatic, which listens with {MODEL_LABEL} on this {}.", here()));
                    self.broadcast("settings", &self.public_settings_of(&st));
                }
            }
            self.broadcast("model", &self.model_info_of(&st));
            if st.settings.str("speechProvider") == "auto" {
                sp.add_log(&format!("Speech recognition: Automatic → {MODEL_LABEL} on this {}.", here()));
            }
            self.apply_speech_now(&mut st);
        }
        sp.start();
    }

    fn on_speech(&self, ev: SpeechEvent) {
        match ev {
            SpeechEvent::Status(st) => self.on_status(st),
            SpeechEvent::Devices(d) => {
                self.locked(|st, fx| self.input_there(st, fx, &d));
                self.broadcast("devices", &d);
            }
            SpeechEvent::Level(l) => self.broadcast("level", &l),
            SpeechEvent::Music(m) => {
                self.broadcast("music", &m);
                // the music meter in the log as well, when it says music for 3 s and when it stops for 5 s (since 3.4.25:
                // the 10 Dec review could not tell whether the band was heard, and the console looks for songs in more
                // ways while it is)
                let now = disk::now_ms();
                let mut st = lk(&self.st);
                let (on, since, off) = &mut st.music;
                if js::number(m.get("music")) >= 0.5 {
                    *off = 0;
                    if *since == 0 {
                        *since = now;
                    }
                    if !*on && now - *since >= 3000 {
                        *on = true;
                        self.log_line("music", "heard: songs are looked for in more ways (the music meter)");
                    }
                } else {
                    *since = 0;
                    if *on {
                        if *off == 0 {
                            *off = now;
                        }
                        if now - *off >= 5000 {
                            *on = false;
                            self.log_line("music", "stopped");
                        }
                    }
                }
            }
            SpeechEvent::File(f) => {
                self.broadcast("file", &f);
                lk(&self.st).speech_file = Some(f.clone());
                // a test recording is over: back to the input in the settings (they may have changed while it played)
                let sp = self.speech_engine();
                if matches!(f.get("state").and_then(Value::as_str), Some("ended" | "stopped" | "error"))
                    && sp.input().get("kind").and_then(Value::as_str) != Some("file")
                {
                    let want = Self::live_input(&lk(&self.st));
                    let have = sp.input();
                    if want.get("kind") != have.get("kind") || want.get("name") != have.get("name") {
                        sp.set_input(want);
                    }
                }
            }
            SpeechEvent::Warn(m) => self.broadcast("speech-warn", &json!({ "message": m })),
            SpeechEvent::Transcript(t) => self.on_transcript(t),
            SpeechEvent::Billed(b) => {
                let month = disk::today()[..7].to_string();
                let turn = {
                    let mut st = lk(&self.st);
                    let m = st.usage.entry(month).or_insert_with(|| json!({}));
                    if let Value::Object(m) = m {
                        let k = js::string(b.get("provider"));
                        let was = js::number(m.get(&k));
                        let add = js::number(b.get("seconds"));
                        m.insert(k, js::num((if was.is_nan() { 0.0 } else { was }) + if add.is_nan() { 0.0 } else { add }));
                    }
                    st.usage_timer += 1;
                    st.usage_timer
                };
                self.after(2000, move |s| {
                    let st = lk(&s.st);
                    if st.usage_timer == turn {
                        let _ = std::fs::write(s.data_dir().join("usage.json"), js::stringify(&Value::Object(st.usage.clone())));
                    }
                });
            }
            SpeechEvent::Recording(r) => {
                let mut h = Map::new();
                h.insert("file".into(), r.get("file").cloned().unwrap_or(Value::Null));
                if js::truthy(r.get("on")) {
                    self.log_line("record", &format!("started {}", js::string(r.get("file"))));
                    js::put(&mut h, "began", r.get("began").cloned());
                    self.history("record-on", h);
                } else {
                    self.log_line("record", &format!("stopped {} ({} s)", js::string(r.get("file")), js::string(r.get("seconds"))));
                    js::put(&mut h, "seconds", r.get("seconds").cloned());
                    self.history("record-off", h);
                    self.run(vec![Fx::RecordingEnded(r)]);
                }
            }
            SpeechEvent::Log(line) => {
                self.log_line("engine", &line);
                let first = {
                    let mut st = lk(&self.st);
                    st.log_queue.push(line);
                    st.log_queue.len() == 1
                };
                if first {
                    self.after(400, |s| {
                        let q = std::mem::take(&mut lk(&s.st).log_queue);
                        s.broadcast("speech-log", &json!(q));
                    });
                }
            }
        }
    }

    fn on_status(&self, stv: Value) {
        if js::truthy(stv.get("listening")) {
            self.clear_sleep_notice(); // (listening again, however it was turned on)
        }
        let listening = js::truthy(stv.get("listening"));
        self.locked(|st, fx| {
            if listening != st.was_listening {
                if listening {
                    st.listen_since = disk::now_ms();
                } else {
                    fx.push(Fx::ListeningEnded(st.listen_since, disk::now_ms()));
                }
                st.was_listening = listening;
            }
            self.broadcast("speech", &stv);
            let is = |k: &str| stv.get("inputState").and_then(|i| i.get(k));
            let input = if js::truthy(is("name")) {
                format!("  [{}: {}{}]", js::string(is("kind")), js::string(is("name")), if is("ok") == Some(&json!(false)) { " NOT OPEN" } else { "" })
            } else {
                String::new()
            };
            let line = format!("{}{}{input}", js::string(stv.get("state")),
                if js::truthy(stv.get("message")) { format!(": {}", js::string(stv.get("message"))) } else { String::new() });
            if line != st.last_speech_line {
                self.log_line("speech", &line);
                st.last_speech_line = line;
            }
        });
        self.emit(AppEvent::Speech(stv));
    }

    fn on_transcript(&self, t: Value) {
        self.broadcast("transcript", &t);
        let text = js::str_or(t.get("text"), "");
        if text.is_empty() {
            return;
        }
        let fin = js::truthy(t.get("final"));
        self.mic_heard(&text);
        self.locked(|st, fx| self.live_heard(st, fx, &t, &text, fin));
        let seg = match t.get("seg") {
            None | Some(Value::Null) => "-".to_string(),
            v => js::string(v),
        };
        // The log keeps every sentence and the words as they arrived (what the screen rules saw, and when), so a service
        // can be gone through again afterwards. A sentence also says where it is in the recording.
        if !fin {
            self.log_line("words", &format!("#{seg} {text}"));
            return;
        }
        let where_ = if js::truthy(t.get("rec")) { format!("; {} at {} s", js::string(t.get("rec")), js::string(t.get("at"))) } else { String::new() };
        // (sure: how sure the model on this PC was of the sentence: 0 is certain, below about -0.3 it was guessing)
        let sure = t.get("score").and_then(Value::as_f64).map(|s| format!("; sure {s:.2}")).unwrap_or_default();
        let opt = |k: &str, unit: &str| match t.get(k) {
            None | Some(Value::Null) => "?".to_string(),
            v => format!("{}{unit}", js::string(v)),
        };
        self.log_line("heard", &format!("#{seg} {text}  [{}; {}{sure}{where_}{}]", opt("dur", " s"), opt("ms", " ms"),
            if js::truthy(t.get("late")) { "; late" } else { "" }));
        // heard: when the sentence started (clock time, s), how long it was, how long its text took (ms), and the recording
        let mut h = Map::new();
        for k in ["text", "lang", "start", "dur", "ms", "late", "rec", "at"] {
            js::put(&mut h, k, t.get(k).cloned());
        }
        self.history("heard", h);
    }
}

/// The same device under another number Windows gave it («Microphone (2- UMC204HD 192k)»)
fn device_key(n: &str) -> String {
    static NUM: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(^|[(\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}])[0-9]{1,2}- +").expect("regex")
    });
    let low = n.to_lowercase();
    let k = NUM.replace_all(&low, "$1");
    js::words(&k).join(" ")
}
fn same_device(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let (a, b) = (device_key(a), device_key(b));
    a == b || a.contains(&b) || b.contains(&a)
}

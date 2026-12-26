//! aca-net joined into the program (the old server.js's createTranslator, createReporter, createTunnel and
//! createUpdater, and the restart of electron/main.js): the phones' translation, reports to the developer, the phone
//! remote from any network, updates from GitHub. Every outside address is in [`NetServices`] (stand-ins on 127.0.0.1 in
//! tests); `--offline`: none of them is contacted, and no program that would reach out (the reports' sender,
//! cloudflared) is started.
use aca_host::{Host, Module, Request, Response};
use aca_net::{Reporter, ReporterOptions, Translator, TranslatorOptions, Tunnel, TunnelOptions, Updater, UpdaterOptions};
use aca_server::Server;
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Weak};

/// Where net reaches the internet, as `aca_media::Services` does for media.
#[derive(Clone, Debug)]
pub struct NetServices {
    /// Google's free web translator (the phones' translation)
    pub translate: String,
    /// the developer's server (reports, ideas and problems): `ACA_REPORTS_URL` replaces it, as before
    pub reports: String,
    /// GitHub's API for the app's repository (updates): `ACA_UPDATE_API` replaces it, as before
    pub releases: String,
    /// where cloudflared is downloaded from (Cloudflare's releases; the file's name is added)
    pub cloudflared_download: String,
    /// the program run as cloudflared (`None`: the one that comes with the app, data\tools, one installed on this PC, else
    /// downloaded); tests: a stand-in
    pub cloudflared: Option<PathBuf>,
    /// a cloudflared installed on this PC may be used (Program Files, the PATH)
    pub cloudflared_installed: bool,
    /// the tunnel opens by itself after the start and stays open (not in tests; not with `--offline`, nor with
    /// `--host 127.0.0.1`: main.rs)
    pub tunnel_at_start: bool,
    /// the program started to send the reports (`None`: this program, with `--send-reports`)
    pub sender: Option<PathBuf>,
    /// `--offline`: nothing is asked of them, no checks by the clock, no sender, no cloudflared
    pub offline: bool,
}

impl Default for NetServices {
    fn default() -> Self {
        NetServices {
            translate: aca_net::translate::GOOGLE.into(),
            reports: aca_net::reports::default_base(),
            releases: aca_net::updater::default_api(),
            cloudflared_download: aca_net::tunnel::RELEASES.into(),
            cloudflared: None,
            cloudflared_installed: true,
            tunnel_at_start: true,
            sender: None,
            offline: false,
        }
    }
}

impl NetServices {
    /// Every service at one address (a stand-in on this computer), each at its own path there.
    pub fn all_at(base: &str) -> Self {
        let b = base.trim_end_matches('/');
        NetServices {
            translate: format!("{b}/translate_a/single"),
            reports: format!("{b}/aca"),
            releases: format!("{b}/repos/{}", aca_net::updater::REPO),
            cloudflared_download: format!("{b}/cloudflared/"),
            cloudflared: None,
            cloudflared_installed: false,
            tunnel_at_start: false,
            sender: None,
            offline: false,
        }
    }
    /// `--offline`: every address at one where nothing answers, and nothing started that would reach out.
    pub fn offline(nowhere: &str) -> Self {
        NetServices { offline: true, ..NetServices::all_at(nowhere) }
    }
}

const NOT_OFFLINE: &str = "Not opened: Arabic Church Assistant was started with --offline.";

/// The four helpers, made with the server, and the seven routes they answer.
pub struct Net {
    pub translator: Translator,
    pub reporter: Reporter,
    pub tunnel: Tunnel,
    pub updater: Updater,
    offline: bool,
}

impl Net {
    /// `desktop`: run by the desktop program; `updates`: this program may put updates in (`Folders::updatable`);
    /// `restart`: the app closes and opens again (an update is ready).
    pub fn new(server: &Arc<Server>, s: &NetServices, desktop: bool, updates: bool, restart: Arc<dyn Fn() + Send + Sync>) -> Net {
        let host: Arc<dyn Host> = server.clone();
        let w: Weak<Server> = Arc::downgrade(server);
        let translator = Translator::new(host.clone(), TranslatorOptions { url: s.translate.clone(), ..Default::default() });
        let (wp, wi) = (w.clone(), w.clone());
        let reporter = Reporter::new(host.clone(), ReporterOptions {
            port: Arc::new(move || wp.upgrade().map_or(0, |s| s.http_port())),
            info: Arc::new(move || wi.upgrade().map_or_else(|| json!({}), |s| report_info(&s))),
            settings_file: Some(server.settings_file().to_path_buf()),
            base: Some(s.reports.clone()),
            sender_exe: s.sender.clone(),
            desktop,
            ..Default::default()
        });
        let (wp, wc) = (w.clone(), w.clone());
        let tunnel = Tunnel::new(host.clone(), TunnelOptions {
            port: Some(Arc::new(move || wp.upgrade().and_then(|s| s.tunnel_port()))),
            on_change: Some(Arc::new(move |st: &Value| {
                if let Some(s) = wc.upgrade() {
                    s.tunnel_changed(st);
                }
            })),
            releases: s.cloudflared_download.clone(),
            // (a stand-in's address is known to no name server, and it needs no internet)
            names: TunnelOptions::default().names.filter(|_| s.cloudflared.is_none()),
            answers: TunnelOptions::default().answers.filter(|_| s.cloudflared.is_none()),
            reach: s.cloudflared.is_some().then(|| Arc::new(|| true) as aca_net::tunnel::ReachFn),
            system: s.cloudflared_installed,
            program: s.cloudflared.clone(),
            at_start: s.tunnel_at_start,
            ..Default::default()
        });
        let updater = Updater::new(host, UpdaterOptions {
            // (only the desktop program from the app's own folder puts updates in; otherwise a new version is only said)
            desktop: desktop && updates,
            restart: Some(restart),
            notice: Some(Arc::new(move |key: &str, message: &str, action: Option<Value>, ms: u64| {
                if let Some(s) = w.upgrade() {
                    s.notice_with(key, message, action, ms);
                }
            })),
            api: s.releases.clone(),
            ..Default::default()
        });
        Net { translator, reporter, tunnel, updater, offline: s.offline }
    }

    /// As the app closes, first: one more sender, which waits for this program to end (its recording finished), then
    /// sends what was not sent (the old `reporter.closing(speech.child.pid)`).
    pub fn closing(&self) {
        if !self.offline {
            self.reporter.closing(Some(std::process::id()));
        }
    }

    /// The parts the server calls: translation, reports, the tunnel.
    pub fn parts(&self) -> (Arc<dyn aca_server::Translator>, Arc<dyn aca_server::Reports>, Arc<dyn aca_server::Tunnel>) {
        (Arc::new(NetTranslator(self.translator.clone())), Arc::new(NetReports { r: self.reporter.clone(), offline: self.offline }),
            Arc::new(NetTunnel { t: self.tunnel.clone(), offline: self.offline }))
    }
}

impl Module for Net {
    fn name(&self) -> &'static str {
        "net"
    }
    /// `GET /api/update`, `POST /api/update/check`, `POST /api/update/restart`, `GET /api/reports`, `POST /api/feedback`,
    /// `GET` and `POST /api/tunnel`.
    fn handle(&self, req: &Request) -> Option<Response> {
        if self.offline && req.method == "POST" && req.path == "/api/tunnel" {
            let a = req.json().get("action").and_then(Value::as_str).unwrap_or("").to_string();
            if a == "start" || a == "renew" {
                return Some(Response::ok(&json!({ "state": "error", "message": NOT_OFFLINE, "url": null })));
            }
        }
        self.updater.handle(req).or_else(|| self.reporter.handle(req)).or_else(|| Module::handle(&self.tunnel, req))
    }
    /// Once listening has begun (as server.js's `start`): what was not sent is looked for half a minute later, GitHub
    /// asked 8 s later and then every two hours, the tunnel opened 5 s later.
    fn start(&self) {
        if self.offline {
            return;
        }
        self.reporter.start();
        self.updater.start();
        Module::start(&self.tunnel);
    }
    /// (from `Server::stop`) The tunnel closed (cloudflared stopped), no more checks by the clock.
    fn stop(&self) {
        self.tunnel.close();
        self.updater.stop();
    }
}

/// translate.js for the server (`parts::Translator`): each answer `{ text, en, roman }`, or `error` and `retryIn`.
pub struct NetTranslator(pub Translator);
impl aca_server::Translator for NetTranslator {
    fn available(&self) -> bool {
        true
    }
    fn together(&self, texts: &[String], lang: &str, before: &[String]) -> Result<Vec<Value>, String> {
        Ok(self.0.together(texts, lang, before).iter().map(|l| serde_json::to_value(l).unwrap_or_default()).collect())
    }
    fn kept(&self, texts: &[String], lang: &str) -> Option<Vec<Value>> {
        Some(self.0.kept(texts, lang)?.iter().map(|l| serde_json::to_value(l).unwrap_or_default()).collect())
    }
    fn lines(&self, texts: &[String], lang: &str) -> Result<Vec<Value>, String> {
        Ok(self.0.lines(texts, lang).iter().map(|l| serde_json::to_value(l).unwrap_or_default()).collect())
    }
}

/// reports.js for the server (`parts::Reports`). Offline, nothing is queued (each would start the sender): what was
/// recorded is found by the next sender's look at the recordings.
pub struct NetReports {
    r: Reporter,
    offline: bool,
}
impl aca_server::Reports for NetReports {
    fn setting_changed(&self, before: &Value, after: &Value) {
        self.r.setting_changed(before, after);
    }
    fn listening_ended(&self, since: u64, now: u64) {
        if !self.offline {
            self.r.listening_ended(since, now);
        }
    }
    fn recording_ended(&self, r: &Value) {
        if !self.offline {
            self.r.recording_ended(r);
        }
    }
}

/// tunnel.js for the server (`parts::Tunnel`).
pub struct NetTunnel {
    t: Tunnel,
    offline: bool,
}
impl aca_server::Tunnel for NetTunnel {
    fn status(&self) -> Value {
        self.t.status()
    }
    fn is_token(&self, code: &str) -> bool {
        self.t.is_token(code)
    }
    fn pictures(&self) -> Value {
        if self.offline { json!({ "state": "error", "message": NOT_OFFLINE, "url": null }) } else { self.t.pictures() }
    }
    fn open_pictures(&self) {
        if !self.offline {
            self.t.open_pictures();
        }
    }
    fn is_pictures_code(&self, code: &str) -> bool {
        self.t.is_pictures_code(code)
    }
    fn mic(&self) -> Value {
        if self.offline { json!({ "state": "error", "message": NOT_OFFLINE, "url": null }) } else { self.t.mic() }
    }
    fn open_mic(&self) {
        if !self.offline {
            self.t.open_mic();
        }
    }
    fn is_mic_code(&self, code: &str) -> bool {
        self.t.is_mic_code(code)
    }
}

/// The old reporter's `info()`: what the app knows of its speech and settings, kept with each report (never a key, never
/// the phone remote's PIN; `keys` says only whether there is one, a Bible key that comes with the app counting).
fn report_info(s: &Server) -> Value {
    let mut settings = s.settings();
    if let Some(o) = settings.as_object_mut() {
        o.remove("remotePin");
        // (where somebody's recordings are, with the Windows user's name in it)
        o.remove("testFiles");
    }
    let set = |k: &str| settings.get(k).cloned().unwrap_or(Value::Null);
    let sp = Host::speech(s);
    let kind = set("inputKind").as_str().unwrap_or("mic").to_string();
    let name = if kind == "loopback" { set("speakerName") } else { set("micName") };
    let provider = if set("speechProvider").as_str() == Some("soniox") { "soniox" } else { "local" };
    let mut keys = Map::new();
    for k in ["esvKey", "apiBibleKey", "elevenlabsKey", "deepgramKey", "sonioxKey", "hfToken"] {
        let short = k.trim_end_matches("Key").trim_end_matches("Token");
        keys.insert(short.into(), json!(!Host::secret(s, k).is_empty()));
    }
    let devices = sp.devices();
    let mics: Vec<Value> = devices.get("mics").and_then(Value::as_array).into_iter().flatten().take(20)
        .map(|m| m.get("name").cloned().unwrap_or_else(|| json!(m.as_str().map_or_else(|| m.to_string(), str::to_string)))).collect();
    let speech = json!({
        "provider": provider, "setting": set("speechProvider"), "language": set("listenLang"),
        "input": { "kind": kind, "name": name }, "chrome": false, "localReady": true, "model": s.model_info().get("label").cloned(),
        "hints": set("speechHints") != json!(false), "engine": sp.status(), "keys": keys, "mics": mics,
    });
    json!({ "speech": speech, "settings": settings, "paid": s.usage_now() })
}

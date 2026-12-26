//! The four network helpers of the old app: translation for the phones (translate.js), reports to the developer
//! (reports.js), the phone remote from anywhere (tunnel.js) and updates from GitHub (updater.js). Each is a struct made
//! with the running app (`aca_host::Host`) and the options the JS factory took; the operations are plain functions the
//! server and the desktop program call, and `Module::handle` answers the routes that were mostly a call into them.
//! Every outside address and every program started can be replaced (tests use stand-ins on 127.0.0.1).
pub mod js;
pub mod names;
pub mod reports;
pub mod translate;
pub mod tunnel;
pub mod updater;

pub use reports::{Reporter, ReporterOptions};
pub use translate::{TrLine, Translator, TranslatorOptions};
pub use tunnel::{Tunnel, TunnelOptions};
pub use updater::{Updater, UpdaterOptions};

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// A lock that a panic elsewhere does not poison for good.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// An HTTP(S) client (rustls on ring) whose answers of any status come back as answers, not errors.
pub fn http_agent(timeout: Option<Duration>) -> ureq::Agent {
    http_settings(timeout).into()
}
#[allow(deprecated)] // (ring's provider has no post-quantum key exchange; the speech crate uses it too)
fn http_settings(timeout: Option<Duration>) -> ureq::config::Config {
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder().tls_config(tls).timeout_global(timeout).http_status_as_error(false).build()
}

//! `--offline` points Soniox at nothing as well (21 Dec 2026: it pointed only media and net at nothing, so a test copy
//! with Soniox chosen and a key reached the real, paid service), unless VF_SONIOX_URL was set by hand. The engine reads
//! the address at each start (`SonioxSettings::from_env`). One test in this file: the environment is this process's alone.
use aca_speech::soniox::SonioxSettings;

#[test]
fn offline_points_soniox_at_nothing() {
    // SAFETY: the only test of this process
    unsafe { std::env::remove_var("VF_SONIOX_URL") };
    assert!(SonioxSettings::from_env().url.contains("soniox.com"), "the real address by default");
    assert!(aca_app::soniox_offline());
    assert_eq!(std::env::var("VF_SONIOX_URL").as_deref(), Ok(aca_app::OFFLINE_SONIOX));
    assert_eq!(SonioxSettings::from_env().url, aca_app::OFFLINE_SONIOX);
    assert!(aca_app::OFFLINE_SONIOX.starts_with("ws://127.0.0.1:9/"));
    // set by hand (a stand-in): kept
    unsafe { std::env::set_var("VF_SONIOX_URL", "ws://127.0.0.1:1/stand-in") };
    assert!(!aca_app::soniox_offline());
    assert_eq!(SonioxSettings::from_env().url, "ws://127.0.0.1:1/stand-in");
}

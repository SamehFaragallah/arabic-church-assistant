//! The windows against a running server: `cargo run --profile fast -p aca-shell --example shell -- <base> [--data <folder>]
//! [--root <folder>] [--window-test <folder>] [--no-display]`. Opens real windows (do not run it while someone works at
//! this computer without telling them). The base is the app's own server, e.g. http://127.0.0.1:5254 (a headless
//! `arabic-church-assistant --headless` gives one).
use aca_shell::{Options, run};
use std::path::PathBuf;

fn arg(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
}

fn main() {
    // the windows' graphics path, first, before any thread (as `main` of the app does)
    aca_shell::graphics::choose(&aca_shell::graphics::Ask::default());
    let args: Vec<String> = std::env::args().collect();
    let Some(base) = args.get(1).filter(|a| a.starts_with("http")) else {
        eprintln!("shell <http://127.0.0.1:port> [--data <folder>] [--root <folder>] [--window-test <folder>] [--no-display]");
        std::process::exit(2);
    };
    let root = arg(&args, "--root").map(PathBuf::from).unwrap_or_else(aca_ui::fonts::root);
    let data = arg(&args, "--data").map(PathBuf::from).unwrap_or_else(|| root.join("data"));
    let mut o = Options::new(base, root, data, Box::new(aca_console::NoBrain));
    o.version = env!("CARGO_PKG_VERSION").to_string();
    o.window_test = arg(&args, "--window-test").map(PathBuf::from);
    o.no_display = args.iter().any(|a| a == "--no-display");
    o.on_quit = Some(Box::new(|| eprintln!("The windows have closed.")));
    if let Err(e) = run(o) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

//! The reports' sender on its own, as the program starts it with `--send-reports <data folder> …` (the tests start this
//! one in its place: the program's `main` does the same first thing).
fn main() {
    let args: Vec<String> = std::env::args().collect();
    std::process::exit(aca_net::reports::run_sender(&args));
}

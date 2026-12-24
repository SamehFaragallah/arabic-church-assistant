//! Whether the church's recording the tests were made with is here (it is not in the repository: a church's own): the tests
//! that need it are left out without it.
fn main() {
    let f = "../speech/tests/data/church_cut.wav";
    println!("cargo:rerun-if-changed={f}");
    // (its folder too: the file put back with its old date is seen)
    println!("cargo:rerun-if-changed=../speech/tests/data");
    println!("cargo:rustc-check-cfg=cfg(church_recording)");
    if std::path::Path::new(f).is_file() {
        println!("cargo:rustc-cfg=church_recording");
    }
}

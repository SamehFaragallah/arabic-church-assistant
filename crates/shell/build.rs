//! The shell links aca-video, whose Windows code (wry, its size hook) and the shell's own display hook take
//! SetWindowSubclass and its kin from comctl32.dll by name, which only Common Controls 6 exports by name: a program
//! without it in its manifest does not start (STATUS_ENTRYPOINT_NOT_FOUND, 0xC0000139; crates/video/NOTES.md). The
//! app's program has it (crates/app/build.rs); the shell's own tests and examples get it here.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        for kind in ["tests", "examples"] {
            println!("cargo:rustc-link-arg-{kind}=/MANIFEST:EMBED");
            println!(
                "cargo:rustc-link-arg-{kind}=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' \
                 version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
            );
        }
    }
}

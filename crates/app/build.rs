//! The program's icon and version information on Windows (what Explorer, a shortcut and the file's Properties show).
//!
//! The old app's Setup stamped its Electron program with the app's icon (electron\icon.ico) and these details. Here the
//! build writes them as a compiled resource file (`.res`: the app's icon, `assets/icon.ico`, as icon group 1, and a
//! VERSIONINFO with the crate's version) and hands it to the linker for the program only; link.exe takes a `.res` as it
//! is, so no resource compiler (rc.exe) and no extra crate is needed. Other systems: nothing (a Mac gets its icon from
//! the `.app`, tools/build-mac.sh).
use std::path::PathBuf;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
/// English (United States), as rc.exe writes it by default
const LANG: u16 = 0x0409;

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ico = manifest.join("..").join("..").join("assets").join("icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", ico.display());
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os != "windows" || env != "msvc" {
        return;
    }
    let icon = std::fs::read(&ico).unwrap_or_else(|e| panic!("the app's icon {}: {e}", ico.display()));
    let mut res = Vec::new();
    // a .res file starts with an empty entry (it marks the 32-bit format)
    entry(&mut res, 0, 0, 0, 0, &[]);
    let images = icon_images(&icon);
    let mut group = Vec::new();
    group.extend_from_slice(&[0, 0, 1, 0]);
    group.extend_from_slice(&(images.len() as u16).to_le_bytes());
    for (i, (dir, data)) in images.iter().enumerate() {
        let id = i as u16 + 1;
        entry(&mut res, RT_ICON, id, 0x1010, LANG, data);
        // GRPICONDIRENTRY: the ICONDIRENTRY's first 12 bytes, then the RT_ICON's id in place of the file offset
        group.extend_from_slice(&dir[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    entry(&mut res, RT_GROUP_ICON, 1, 0x1030, LANG, &group);
    entry(&mut res, RT_VERSION, 1, 0x0030, LANG, &version_info());
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("arabic-church-assistant.res");
    std::fs::write(&out, &res).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
    println!("cargo:rustc-link-arg-bins={}", out.display());
    // every program of this package (the app, its unit and integration tests, examples) gets a manifest with Common
    // Controls 6: the shell's video view (wry) takes functions from comctl32.dll that only version 6 gives, and without
    // it Windows refuses to start the program (0xC0000139, crates/video's NOTES); the system's boxes (the quit
    // question, the error box) are then drawn in the current style too, as the old Electron program's were.
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'");
}

/// The images of a .ico file: each one's 16-byte directory entry and its bytes (PNG or BMP, as they are in the file).
fn icon_images(ico: &[u8]) -> Vec<([u8; 16], Vec<u8>)> {
    let word = |o: usize| u16::from_le_bytes([ico[o], ico[o + 1]]) as usize;
    let dword = |o: usize| u32::from_le_bytes([ico[o], ico[o + 1], ico[o + 2], ico[o + 3]]) as usize;
    assert!(ico.len() >= 6 && word(0) == 0 && word(2) == 1, "assets/icon.ico is not an icon file");
    let mut out = Vec::new();
    for i in 0..word(4) {
        let e = 6 + 16 * i;
        assert!(e + 16 <= ico.len(), "assets/icon.ico: entry {i} is cut short");
        let (len, off) = (dword(e + 8), dword(e + 12));
        assert!(off + len <= ico.len(), "assets/icon.ico: image {i} is cut short");
        let mut dir = [0u8; 16];
        dir.copy_from_slice(&ico[e..e + 16]);
        out.push((dir, ico[off..off + len].to_vec()));
    }
    assert!(!out.is_empty(), "assets/icon.ico has no image");
    out
}

/// One resource: its header (type and name as numbers) and its data, padded to 4 bytes.
fn entry(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, lang: u16, data: &[u8]) {
    res.extend_from_slice(&(data.len() as u32).to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    for v in [0xFFFF, kind, 0xFFFF, name] {
        res.extend_from_slice(&u16::to_le_bytes(v));
    }
    res.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    res.extend_from_slice(&flags.to_le_bytes());
    res.extend_from_slice(&lang.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes()); // Version
    res.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    res.extend_from_slice(data);
    pad(res);
}

fn pad(v: &mut Vec<u8>) {
    while v.len() % 4 != 0 {
        v.push(0);
    }
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

enum Value<'a> {
    None,
    Binary(&'a [u8]),
    Text(&'a str),
}

/// A VERSIONINFO block: wLength, wValueLength, wType, the key, the value, the children (each 4-byte aligned).
fn block(key: &str, value: Value, children: &[Vec<u8>]) -> Vec<u8> {
    let (value_len, kind, bytes) = match value {
        Value::None => (0, 1, Vec::new()),
        Value::Binary(b) => (b.len(), 0, b.to_vec()),
        // a text value's length is in characters, with the closing zero
        Value::Text(t) => (t.encode_utf16().count() + 1, 1, utf16z(t)),
    };
    let mut b = vec![0, 0];
    b.extend_from_slice(&(value_len as u16).to_le_bytes());
    b.extend_from_slice(&(kind as u16).to_le_bytes());
    b.extend_from_slice(&utf16z(key));
    if !bytes.is_empty() {
        pad(&mut b);
        b.extend_from_slice(&bytes);
    }
    for c in children {
        pad(&mut b);
        b.extend_from_slice(c);
    }
    let len = b.len() as u16;
    b[..2].copy_from_slice(&len.to_le_bytes());
    b
}

fn version_info() -> Vec<u8> {
    let v = |k: &str| std::env::var(k).ok().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let (major, minor, patch) = (v("CARGO_PKG_VERSION_MAJOR"), v("CARGO_PKG_VERSION_MINOR"), v("CARGO_PKG_VERSION_PATCH"));
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut fixed = Vec::new();
    for d in [
        0xFEEF_04BD,           // signature
        0x0001_0000,           // structure version
        (major << 16) | minor, // file version
        patch << 16,
        (major << 16) | minor, // product version
        patch << 16,
        0x3F,        // flags mask
        0,           // flags
        0x0004_0004, // VOS_NT_WINDOWS32
        1,           // VFT_APP
        0,
        0,
        0,
    ] {
        fixed.extend_from_slice(&u32::to_le_bytes(d));
    }
    // the same details the old app's program carried (Setup stamped them), with this version
    let strings: Vec<Vec<u8>> = [
        ("CompanyName", "Sameh Welson Faragallah"),
        ("FileDescription", "Arabic Church Assistant"),
        ("FileVersion", version.as_str()),
        ("InternalName", "arabic-church-assistant"),
        ("LegalCopyright", "Made by Sameh Welson Faragallah"),
        ("OriginalFilename", "Arabic Church Assistant.exe"),
        ("ProductName", "Arabic Church Assistant"),
        ("ProductVersion", version.as_str()),
    ]
    .iter()
    .map(|(k, t)| block(k, Value::Text(t), &[]))
    .collect();
    // 040904b0: English (United States), Unicode
    let table = block("040904b0", Value::None, &strings);
    let string_info = block("StringFileInfo", Value::None, &[table]);
    let translation = [0x09, 0x04, 0xB0, 0x04];
    let var = block("Translation", Value::Binary(&translation), &[]);
    let var_info = block("VarFileInfo", Value::None, &[var]);
    block("VS_VERSION_INFO", Value::Binary(&fixed), &[string_info, var_info])
}

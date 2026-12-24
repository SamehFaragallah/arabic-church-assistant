//! For tools/package.ps1: `aca-pack <file> <file.gz>` writes the file packed with gzip at its highest level (no name and
//! no time in the header, so the same bytes every time), reads it back, and writes it only if it unpacks to exactly the
//! same bytes. Exit code 0 when it did. (The program ships the six Bibles packed: 28.3 MB -> 7.4 MB.)
use std::io::{Read, Write};

fn fail(what: &str) -> ! {
    eprintln!("aca-pack: {what}");
    std::process::exit(1);
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() != 2 {
        eprintln!("Use: aca-pack <file> <file.gz>");
        std::process::exit(2);
    }
    let plain = std::fs::read(&a[0]).unwrap_or_else(|e| fail(&format!("{}: {e}", a[0])));
    let mut gz = flate2::GzBuilder::new().mtime(0).write(Vec::new(), flate2::Compression::best());
    let packed = gz.write_all(&plain).and_then(|_| gz.finish()).unwrap_or_else(|e| fail(&format!("packing {}: {e}", a[0])));
    let mut back = Vec::with_capacity(plain.len());
    flate2::read::GzDecoder::new(&packed[..]).read_to_end(&mut back).unwrap_or_else(|e| fail(&format!("unpacking: {e}")));
    if back != plain {
        fail("the packed file does not unpack to the same bytes");
    }
    // (a file of its own first, then in place: never half a file)
    let part = format!("{}.part", a[1]);
    std::fs::write(&part, &packed).and_then(|_| std::fs::rename(&part, &a[1])).unwrap_or_else(|e| fail(&format!("{}: {e}", a[1])));
    println!("{} -> {}: {} -> {} bytes", a[0], a[1], plain.len(), packed.len());
}

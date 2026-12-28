//! What is written is read again, by us and as others wrote it; what is damaged is not taken for whole.
use aca_zip::{Source, Writer, Zip, sum_of};
use std::io::{Cursor, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const WHEN: [u32; 6] = [2026, 12, 28, 21, 5, 9];
fn made(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = Writer::new(Cursor::new(vec![]), WHEN);
    for (n, b) in parts {
        w.add(n, &mut &b[..]).expect("added");
    }
    w.finish().expect("whole").into_inner()
}
fn open(b: Vec<u8>) -> Option<Zip> {
    Zip::open(Source::Whole(Arc::new(b)))
}
fn copy(z: &Zip, i: usize) -> Result<Vec<u8>, ErrorKind> {
    let mut out = vec![];
    z.copy(i, &mut out).map(|_| out).map_err(|e| e.kind())
}

#[test]
fn what_is_written_is_read() {
    let long: Vec<u8> = (0..300_000u32).flat_map(|i| (i.wrapping_mul(2_654_435_761)).to_le_bytes()).collect();
    let parts: [(&str, &[u8]); 4] = [("جرس الكنيسة (2).mp3", &long), ("empty.wav", b""), ("Bell.mp3", b"ding"), ("sounds.json", b"{}")];
    let b = made(&parts);
    let z = open(b.clone()).expect("a zip file");
    assert_eq!(z.len(), 4);
    for (i, (n, b)) in parts.iter().enumerate() {
        assert_eq!((z.name(i), z.size(i), z.find(n)), (*n, b.len() as u64, Some(i)));
        assert!(z.read(i).as_deref() == Some(*b) && copy(&z, i).as_deref() == Ok(*b), "{n}");
    }
    // read piece by piece from a file, as a long one is; its size and sum are those of the part's own file
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let (p, own) = (d.join("round.zip"), d.join("round.mp3"));
    std::fs::write(&p, &b).expect("written");
    std::fs::write(&own, &long).expect("written");
    let f = std::fs::File::open(&p).expect("open");
    let z = Zip::open(Source::Open(Arc::new(f), b.len() as u64)).expect("a zip file");
    assert!(copy(&z, 0).as_ref() == Ok(&long));
    assert_eq!(sum_of(&own).expect("read"), (z.size(0), z.sum(0)));
    // nothing in it is a zip file too
    assert_eq!(open(made(&[])).map(|z| z.len()), Some(0));
}

#[test]
fn what_others_packed() {
    let z = Zip::open(Source::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/other.zip")).expect("open")).expect("a zip file");
    let i = z.find("Sounds/جرس.txt").expect("there");
    assert_eq!((copy(&z, i), z.size(i)), (Ok(b"ring ".repeat(4000)), 20_000));
}

#[test]
fn what_is_damaged() {
    let long = vec![7u8; 200_000];
    let b = made(&[("a.mp3", &long), ("b.mp3", b"whole")]);
    // a byte that is another by now: that part is refused, the other one is there
    let mut x = b.clone();
    x[100_000] ^= 1;
    let z = open(x).expect("a zip file");
    assert_eq!((copy(&z, 0), copy(&z, 1)), (Err(ErrorKind::InvalidData), Ok(b"whole".to_vec())));
    // half of it (a stick pulled out), nothing, words: no zip file
    assert!(open(b[..b.len() / 2].to_vec()).is_none() && open(vec![]).is_none() && open(b"words ".repeat(5000)).is_none());
    // (its list says the part goes on past the end of the file)
    let mut x = b.clone();
    let list = x.windows(4).position(|w| w == b"PK\x01\x02").expect("the list");
    x[list + 20..list + 28].copy_from_slice(&[0xF0; 8]);
    assert!(copy(&open(x).expect("a zip file"), 0).is_err());
}

//! A missing or damaged file, a network that uses an operator or a setting this crate does not have, inputs of the
//! wrong shape: each is refused with a plain message when the network is loaded (never run wrongly, never a panic).
use std::path::PathBuf;

use aca_detect::Net;

fn engine(f: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("engine").join(f)
}

fn bytes(f: &str) -> Vec<u8> {
    std::fs::read(engine(f)).expect("the network's file")
}

const VAD: [&[usize]; 3] = [&[1, 576], &[1, 1, 128], &[1, 1, 128]];
const KIND: [&[usize]; 1] = [&[1, 200, 64]];

/// Every `from` in the file's bytes made `to` (the same length: names and operators alike, so the graph still joins).
fn patched(b: &[u8], from: &str, to: &str) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let (f, t) = (from.as_bytes(), to.as_bytes());
    let mut out = b.to_vec();
    let mut n = 0;
    let mut i = 0;
    while i + f.len() <= out.len() {
        if &out[i..i + f.len()] == f {
            out[i..i + f.len()].copy_from_slice(t);
            n += 1;
            i += f.len();
        } else {
            i += 1;
        }
    }
    assert!(n > 0, "{from} is not in the file");
    out
}

#[test]
fn both_networks_load_and_say_their_shapes() {
    let v = Net::load(&engine("silero_vad.onnx"), &VAD).expect("silero_vad.onnx");
    println!("silero_vad.onnx: in {:?}, out {:?}, {:?}", v.inputs(), v.outputs(), v.isa());
    assert_eq!(v.outputs().iter().map(|o| o.1.to_vec()).collect::<Vec<_>>(), vec![vec![1], vec![1, 1, 128], vec![1, 1, 128]]);
    let k = Net::load(&engine("sound_kind.onnx"), &KIND).expect("sound_kind.onnx");
    println!("sound_kind.onnx: in {:?}, out {:?}", k.inputs(), k.outputs());
    assert_eq!(k.outputs()[0].1, &[1, 4]);
}

#[test]
fn a_missing_file() {
    let e = Net::load(&engine("not_there.onnx"), &VAD).err().expect("refused");
    println!("{e}");
    assert_eq!(e, "the file is missing");
}

#[test]
fn a_damaged_file() {
    let b = bytes("silero_vad.onnx");
    let mut seed = 7u64;
    let noise: Vec<u8> = (0..5000)
        .map(|_| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 56) as u8
        })
        .collect();
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty", vec![]),
        ("cut in half", b[..b.len() / 2].to_vec()),
        ("the first 100 bytes", b[..100].to_vec()),
        ("the last byte gone", b[..b.len() - 1].to_vec()),
        ("text", b"this is not a network".to_vec()),
        ("zeros", vec![0; 1000]),
        ("noise", noise),
    ];
    for (what, d) in cases {
        let e = Net::from_bytes(&d, &VAD).err().unwrap_or_else(|| panic!("{what}: loaded"));
        println!("{what}: {e}");
        assert!(e.contains("damaged"), "{what}: {e}");
    }
}

#[test]
fn an_operator_it_does_not_have() {
    let e = Net::from_bytes(&patched(&bytes("sound_kind.onnx"), "MaxPool", "AvgPool"), &KIND).err().expect("refused");
    println!("{e}");
    assert_eq!(e, "the network uses the operator AvgPool, which this program cannot run");
    let e = Net::from_bytes(&patched(&bytes("silero_vad.onnx"), "Sigmoid", "Softmax"), &VAD).err().expect("refused");
    println!("{e}");
    assert!(e.contains("operator Softmax"), "{e}");
    let e = Net::from_bytes(&patched(&bytes("silero_vad.onnx"), "LSTM", "GRU_"), &VAD).err().expect("refused");
    println!("{e}");
    assert!(e.contains("operator GRU_"), "{e}");
}

#[test]
fn a_setting_it_does_not_have() {
    let e = Net::from_bytes(&patched(&bytes("silero_vad.onnx"), "reflect", "REFLECT"), &VAD).err().expect("refused");
    println!("{e}");
    assert!(e.starts_with("Pad (") && e.contains("\"REFLECT\""), "{e}");
    // (a setting's name made one it does not know)
    let e = Net::from_bytes(&patched(&bytes("silero_vad.onnx"), "hidden_size", "hidden_sizz"), &VAD).err().expect("refused");
    println!("{e}");
    assert!(e.starts_with("LSTM (") && e.contains("hidden_sizz"), "{e}");
}

#[test]
fn inputs_of_the_wrong_shape() {
    let b = bytes("silero_vad.onnx");
    let e = Net::from_bytes(&b, &[&[1, 576]]).err().expect("refused");
    println!("{e}");
    assert_eq!(e, "the network has 3 inputs, not 1");
    let e = Net::from_bytes(&b, &[&[1, 576], &[1, 1, 64], &[1, 1, 128]]).err().expect("refused");
    println!("{e}");
    assert!(e.contains("\"h\""), "{e}");
    let e = Net::from_bytes(&bytes("sound_kind.onnx"), &[&[1, 100, 64]]).err().expect("refused");
    println!("{e}");
    let v = Net::from_bytes(&b, &VAD).expect("loads");
    let e = v.run(&[&[0.0; 512], &[0.0; 128], &[0.0; 128]]).err().expect("refused");
    println!("{e}");
    assert!(e.contains("576"), "{e}");
}

//! Each operator with settings the two networks do not use (other strides, pads, dilations, modes, axes, broadcasting,
//! several steps and a batch for the LSTM, ...), in small networks written here, against tract on random numbers: a
//! network retrained or exported again with other settings is run right or refused, never run wrongly.
use aca_detect::{Isa, Net};
use tract_onnx::prelude::*;

// ------------------------------------------------------------------------------- a small .onnx writer (protobuf)
fn varint(o: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            o.push(b);
            return;
        }
        o.push(b | 0x80);
    }
}

fn field(o: &mut Vec<u8>, f: u64, data: &[u8]) {
    varint(o, f << 3 | 2);
    varint(o, data.len() as u64);
    o.extend_from_slice(data);
}

fn int(o: &mut Vec<u8>, f: u64, v: i64) {
    varint(o, f << 3);
    varint(o, v as u64);
}

fn packed(vs: &[i64]) -> Vec<u8> {
    let mut o = vec![];
    for &v in vs {
        varint(&mut o, v as u64);
    }
    o
}

fn tensor(name: &str, dims: &[i64], data: &[f32]) -> Vec<u8> {
    let mut o = vec![];
    field(&mut o, 1, &packed(dims));
    int(&mut o, 2, 1);
    field(&mut o, 8, name.as_bytes());
    field(&mut o, 9, &data.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
    o
}

fn tensor_i64(name: &str, data: &[i64]) -> Vec<u8> {
    let mut o = vec![];
    field(&mut o, 1, &packed(&[data.len() as i64]));
    int(&mut o, 2, 7);
    field(&mut o, 8, name.as_bytes());
    field(&mut o, 9, &data.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
    o
}

enum A {
    I(i64),
    Is(Vec<i64>),
    F(f32),
    S(&'static str),
    Ss(Vec<&'static str>),
}

fn attr(name: &str, a: &A) -> Vec<u8> {
    let mut o = vec![];
    field(&mut o, 1, name.as_bytes());
    match a {
        A::I(v) => {
            int(&mut o, 20, 2);
            int(&mut o, 3, *v);
        }
        A::Is(v) => {
            int(&mut o, 20, 7);
            field(&mut o, 8, &packed(v));
        }
        A::F(v) => {
            int(&mut o, 20, 1);
            varint(&mut o, 2 << 3 | 5);
            o.extend_from_slice(&v.to_le_bytes());
        }
        A::S(s) => {
            int(&mut o, 20, 3);
            field(&mut o, 4, s.as_bytes());
        }
        A::Ss(v) => {
            int(&mut o, 20, 8);
            for s in v {
                field(&mut o, 9, s.as_bytes());
            }
        }
    }
    o
}

fn node(op: &str, ins: &[&str], outs: &[&str], attrs: &[(&str, A)]) -> Vec<u8> {
    let mut o = vec![];
    for i in ins {
        field(&mut o, 1, i.as_bytes());
    }
    for x in outs {
        field(&mut o, 2, x.as_bytes());
    }
    field(&mut o, 4, op.as_bytes());
    for (n, a) in attrs {
        field(&mut o, 5, &attr(n, a));
    }
    o
}

fn value_info(name: &str, dims: Option<&[usize]>) -> Vec<u8> {
    let mut shape = vec![];
    for &d in dims.unwrap_or(&[]) {
        let mut dim = vec![];
        int(&mut dim, 1, d as i64);
        field(&mut shape, 1, &dim);
    }
    let mut tt = vec![];
    int(&mut tt, 1, 1);
    if dims.is_some() {
        field(&mut tt, 2, &shape);
    }
    let mut ty = vec![];
    field(&mut ty, 1, &tt);
    let mut o = vec![];
    field(&mut o, 1, name.as_bytes());
    field(&mut o, 2, &ty);
    o
}

/// A network: its steps, stored values, inputs (name, shape) and outputs, for an operator set.
fn model(opset: i64, nodes: &[Vec<u8>], inits: &[Vec<u8>], inputs: &[(&str, &[usize])], outputs: &[&str]) -> Vec<u8> {
    let mut g = vec![];
    for n in nodes {
        field(&mut g, 1, n);
    }
    field(&mut g, 2, b"test");
    for t in inits {
        field(&mut g, 5, t);
    }
    for (n, s) in inputs {
        field(&mut g, 11, &value_info(n, Some(s)));
    }
    for n in outputs {
        field(&mut g, 12, &value_info(n, None));
    }
    let mut ops = vec![];
    field(&mut ops, 1, b"");
    int(&mut ops, 2, opset);
    let mut m = vec![];
    int(&mut m, 1, 8);
    field(&mut m, 8, &ops);
    field(&mut m, 7, &g);
    m
}

// ------------------------------------------------------------------------------------------------ the comparison
fn random(n: usize, seed: &mut u64) -> Vec<f32> {
    (0..n)
        .map(|_| {
            *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((*seed >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
        })
        .collect()
}

fn w(name: &str, dims: &[usize], seed: &mut u64) -> Vec<u8> {
    let d: Vec<i64> = dims.iter().map(|&x| x as i64).collect();
    tensor(name, &d, &random(dims.iter().product(), seed))
}

/// Ours (every set of loops this processor has) and tract on the same random inputs: the largest difference of every
/// output, relative to the output's size (at least 1).
fn same(what: &str, bytes: &[u8], inputs: &[(&str, &[usize])], seed: &mut u64) {
    let data: Vec<Vec<f32>> = inputs.iter().map(|(_, s)| random(s.iter().product(), seed)).collect();
    let mut m = tract_onnx::onnx().model_for_read(&mut std::io::Cursor::new(bytes)).unwrap_or_else(|e| panic!("{what}: tract: {e:?}"));
    for (i, (_, s)) in inputs.iter().enumerate() {
        m = m.with_input_fact(i, f32::fact(s.to_vec()).into()).expect("fact");
    }
    let plan = m.into_optimized().and_then(|m| m.into_runnable()).unwrap_or_else(|e| panic!("{what}: tract: {e:?}"));
    let tin: TVec<TValue> = inputs.iter().zip(&data).map(|((_, s), d)| Tensor::from_shape(s, d).expect("tensor").into()).collect();
    let want: Vec<(Vec<usize>, Vec<f32>)> =
        plan.run(tin).expect("tract: run").iter().map(|t| (t.shape().to_vec(), t.to_plain_array_view::<f32>().expect("f32").iter().copied().collect())).collect();
    let shapes: Vec<&[usize]> = inputs.iter().map(|(_, s)| *s).collect();
    for isa in Isa::all() {
        let net = Net::with_isa(bytes, &shapes, isa).unwrap_or_else(|e| panic!("{what} ({isa:?}): {e}"));
        let refs: Vec<&[f32]> = data.iter().map(|d| d.as_slice()).collect();
        let got = net.run(&refs).unwrap_or_else(|e| panic!("{what} ({isa:?}): {e}"));
        assert_eq!(got.len(), want.len(), "{what}: outputs");
        let mut worst = 0f32;
        for (k, (g, (ws, wv))) in got.iter().zip(&want).enumerate() {
            assert_eq!(net.outputs()[k].1, ws.as_slice(), "{what} ({isa:?}): output {k}'s shape");
            assert_eq!(g.len(), wv.len(), "{what}: output {k}");
            for (a, b) in g.iter().zip(wv) {
                worst = worst.max((a - b).abs() / b.abs().max(1.0));
            }
        }
        if isa == Isa::best() {
            println!("{what}: {:?}, largest difference {worst:.1e}", want.iter().map(|o| o.0.clone()).collect::<Vec<_>>());
        }
        assert!(worst < 1e-5, "{what} ({isa:?}): {worst}");
    }
}

#[test]
fn convolutions() {
    let s = &mut 1u64;
    // 2-D, many positions: strides, uneven pads, dilation, bias
    let attrs = [("strides", A::Is(vec![2, 1])), ("pads", A::Is(vec![1, 0, 2, 1])), ("dilations", A::Is(vec![1, 2])), ("kernel_shape", A::Is(vec![3, 2]))];
    let m = model(13, &[node("Conv", &["x", "w", "b"], &["y"], &attrs)], &[w("w", &[5, 3, 3, 2], s), w("b", &[5], s)], &[("x", &[1, 3, 17, 11])], &["y"]);
    same("Conv 2-D, strides 2x1, pads, dilation 1x2", &m, &[("x", &[1, 3, 17, 11])], s);
    // 2-D, few positions, a batch of 2, no bias
    let m = model(13, &[node("Conv", &["x", "w"], &["y"], &[("strides", A::Is(vec![2, 2]))])], &[w("w", &[4, 3, 3, 3], s)], &[("x", &[2, 3, 6, 5])], &["y"]);
    same("Conv 2-D, few positions, batch 2, no bias", &m, &[("x", &[2, 3, 6, 5])], s);
    // 1-D, both ways, with the ReLU after it taken in
    for len in [20, 300] {
        let nodes = [node("Conv", &["x", "w", "b"], &["c"], &[("strides", A::Is(vec![3])), ("pads", A::Is(vec![2, 1]))]), node("Relu", &["c"], &["y"], &[])];
        let m = model(13, &nodes, &[w("w", &[6, 4, 5], s), w("b", &[6], s)], &[("x", &[2, 4, len])], &["y"]);
        same(&format!("Conv 1-D ({len} long) + Relu"), &m, &[("x", &[2, 4, len])], s);
    }
    // a ReLU that is not the only reader stays a step of its own
    let nodes = [node("Conv", &["x", "w"], &["c"], &[("auto_pad", A::S("VALID"))]), node("Relu", &["c"], &["r"], &[]), node("Add", &["c", "r"], &["y"], &[])];
    let m = model(13, &nodes, &[w("w", &[3, 2, 3, 3], s)], &[("x", &[1, 2, 12, 10])], &["y"]);
    same("Conv VALID, its output read twice", &m, &[("x", &[1, 2, 12, 10])], s);
}

#[test]
fn pools_and_reductions() {
    let s = &mut 2u64;
    let m = model(13, &[node("MaxPool", &["x"], &["y"], &[("kernel_shape", A::Is(vec![3, 2])), ("strides", A::Is(vec![2, 3])), ("pads", A::Is(vec![1, 0, 1, 1]))])], &[], &[("x", &[1, 2, 9, 10])], &["y"]);
    same("MaxPool 3x2, strides, pads", &m, &[("x", &[1, 2, 9, 10])], s);
    let m = model(13, &[node("MaxPool", &["x"], &["y"], &[("kernel_shape", A::Is(vec![2, 2])), ("strides", A::Is(vec![2, 2]))])], &[], &[("x", &[2, 3, 9, 7])], &["y"]);
    same("MaxPool 2x2 (odd sizes)", &m, &[("x", &[2, 3, 9, 7])], s);
    let m = model(13, &[node("MaxPool", &["x"], &["y"], &[("kernel_shape", A::Is(vec![3])), ("strides", A::Is(vec![2]))])], &[], &[("x", &[1, 3, 10])], &["y"]);
    same("MaxPool 1-D", &m, &[("x", &[1, 3, 10])], s);
    let nodes = [
        node("ReduceMean", &["x"], &["a"], &[("axes", A::Is(vec![1])), ("keepdims", A::I(1))]),
        node("ReduceMax", &["x"], &["b"], &[("axes", A::Is(vec![0, -1])), ("keepdims", A::I(0))]),
        node("ReduceMean", &["x"], &["c"], &[]),
    ];
    let m = model(13, &nodes, &[], &[("x", &[3, 4, 5])], &["a", "b", "c"]);
    same("ReduceMean / ReduceMax, axes as settings", &m, &[("x", &[3, 4, 5])], s);
    let nodes = [node("ReduceMean", &["x", "ax"], &["a"], &[("keepdims", A::I(0))]), node("ReduceMax", &["x", "ax"], &["b"], &[])];
    let m = model(18, &nodes, &[tensor_i64("ax", &[2, 0])], &[("x", &[3, 4, 5])], &["a", "b"]);
    same("ReduceMean / ReduceMax, axes as an input (opset 18)", &m, &[("x", &[3, 4, 5])], s);
}

#[test]
fn shapes_and_elementwise() {
    let s = &mut 3u64;
    let nodes = [node("Pad", &["x", "p"], &["a"], &[("mode", A::S("reflect"))]), node("Pad", &["x", "p"], &["b"], &[("mode", A::S("edge"))]), node("Pad", &["x", "p", "v"], &["c"], &[])];
    let m = model(13, &nodes, &[tensor_i64("p", &[0, 1, 2, 0, 2, 1]), tensor("v", &[], &[1.5])], &[("x", &[2, 3, 5])], &["a", "b", "c"]);
    same("Pad reflect, edge, constant 1.5", &m, &[("x", &[2, 3, 5])], s);
    let nodes = [node("Slice", &["x", "st", "en", "ax", "sp"], &["a"], &[]), node("Slice", &["x", "st2", "en2"], &["b"], &[])];
    let inits = [tensor_i64("st", &[1, -4]), tensor_i64("en", &[i64::MAX, 5]), tensor_i64("ax", &[0, -1]), tensor_i64("sp", &[2, 1]), tensor_i64("st2", &[0, 1]), tensor_i64("en2", &[-1, 100])];
    let m = model(13, &nodes, &inits, &[("x", &[5, 6, 7])], &["a", "b"]);
    same("Slice: negative starts and axes, steps, ends past the end", &m, &[("x", &[5, 6, 7])], s);
    let nodes = [
        node("Transpose", &["x"], &["a"], &[("perm", A::Is(vec![2, 0, 1]))]),
        node("Transpose", &["x"], &["b"], &[]),
        node("Reshape", &["x", "sh"], &["c"], &[]),
        node("Unsqueeze", &["x", "ua"], &["d"], &[]),
        node("Squeeze", &["d", "sa"], &["e"], &[]),
        node("Concat", &["x", "x"], &["f"], &[("axis", A::I(-1))]),
        node("Concat", &["x", "c2"], &["g"], &[("axis", A::I(0))]),
    ];
    let inits = [tensor_i64("sh", &[0, -1]), tensor_i64("ua", &[0, 3]), tensor_i64("sa", &[0]), w("c2", &[1, 3, 4], s)];
    let m = model(13, &nodes, &inits, &[("x", &[2, 3, 4])], &["a", "b", "c", "d", "e", "f", "g"]);
    same("Transpose, Reshape (0, -1), Unsqueeze, Squeeze, Concat", &m, &[("x", &[2, 3, 4])], s);
    let nodes = [
        node("Add", &["x", "b"], &["a"], &[]),
        node("Div", &["x", "d"], &["q"], &[]),
        node("Pow", &["x", "two"], &["sq"], &[]),
        node("Add", &["sq", "one"], &["pos"], &[]),
        node("Pow", &["pos", "e"], &["pw"], &[]),
        node("Sqrt", &["pos"], &["rt"], &[]),
        node("Sigmoid", &["x"], &["sg"], &[]),
        node("Relu", &["x"], &["rl"], &[]),
    ];
    let inits = [w("b", &[3, 1], s), tensor("d", &[4], &[0.5, -2.0, 3.0, 1.25]), tensor("two", &[], &[2.0]), tensor("one", &[], &[1.0]), tensor("e", &[], &[1.7])];
    let m = model(13, &nodes, &inits, &[("x", &[2, 3, 4])], &["a", "q", "pw", "rt", "sg", "rl"]);
    same("Add / Div broadcast, Pow, Sqrt, Sigmoid, Relu", &m, &[("x", &[2, 3, 4])], s);
}

#[test]
fn gemm_and_lstm() {
    let s = &mut 4u64;
    let nodes = [
        node("Gemm", &["a", "b", "c"], &["y"], &[("transB", A::I(1)), ("alpha", A::F(0.5)), ("beta", A::F(2.0))]),
        node("Gemm", &["at", "b2", "c2"], &["z"], &[("transA", A::I(1))]),
    ];
    let inits = [w("b", &[4, 5], s), w("c", &[4], s), w("b2", &[5, 4], s), w("c2", &[3, 1], s)];
    let m = model(13, &nodes, &inits, &[("a", &[3, 5]), ("at", &[5, 3])], &["y", "z"]);
    same("Gemm: transA, transB, alpha, beta, C broadcast", &m, &[("a", &[3, 5]), ("at", &[5, 3])], s);
    // 3 steps, a batch of 2, given states; then none given and only the last state asked for
    let lstm = node("LSTM", &["x", "w", "r", "b", "", "h", "c"], &["y", "yh", "yc"], &[("hidden_size", A::I(5))]);
    let inits = [w("w", &[1, 20, 6], s), w("r", &[1, 20, 5], s), w("b", &[1, 40], s)];
    let m = model(13, &[lstm], &inits, &[("x", &[3, 2, 6]), ("h", &[1, 2, 5]), ("c", &[1, 2, 5])], &["y", "yh", "yc"]);
    same("LSTM: 3 steps, batch 2, states given", &m, &[("x", &[3, 2, 6]), ("h", &[1, 2, 5]), ("c", &[1, 2, 5])], s);
    let lstm = node("LSTM", &["x", "w", "r"], &["", "yh"], &[("hidden_size", A::I(5)), ("activations", A::Ss(vec!["Sigmoid", "Tanh", "Tanh"]))]);
    let m = model(13, &[lstm], &[w("w", &[1, 20, 6], s), w("r", &[1, 20, 5], s)], &[("x", &[4, 1, 6])], &["yh"]);
    same("LSTM: no bias, no states, only Y_h", &m, &[("x", &[4, 1, 6])], s);
}

#[test]
fn settings_it_does_not_have_are_refused() {
    let s = &mut 5u64;
    let cases: Vec<(&str, Vec<u8>, Vec<usize>)> = vec![
        ("grouped Conv", model(13, &[node("Conv", &["x", "w"], &["y"], &[("group", A::I(2))])], &[w("w", &[4, 1, 3, 3], s)], &[("x", &[1, 2, 5, 5])], &["y"]), vec![1, 2, 5, 5]),
        ("3-D Conv", model(13, &[node("Conv", &["x", "w"], &["y"], &[])], &[w("w", &[2, 1, 2, 2, 2], s)], &[("x", &[1, 1, 4, 4, 4])], &["y"]), vec![1, 1, 4, 4, 4]),
        ("SAME padding", model(13, &[node("Conv", &["x", "w"], &["y"], &[("auto_pad", A::S("SAME_UPPER"))])], &[w("w", &[2, 1, 3, 3], s)], &[("x", &[1, 1, 5, 5])], &["y"]), vec![1, 1, 5, 5]),
        ("MaxPool ceil_mode", model(13, &[node("MaxPool", &["x"], &["y"], &[("kernel_shape", A::Is(vec![2, 2])), ("ceil_mode", A::I(1))])], &[], &[("x", &[1, 1, 5, 5])], &["y"]), vec![1, 1, 5, 5]),
        ("Pad wrap", model(19, &[node("Pad", &["x", "p"], &["y"], &[("mode", A::S("wrap"))])], &[tensor_i64("p", &[1, 1, 1, 1])], &[("x", &[3, 3])], &["y"]), vec![3, 3]),
        ("LSTM backwards", model(13, &[node("LSTM", &["x", "w", "r"], &["y"], &[("hidden_size", A::I(2)), ("direction", A::S("reverse"))])], &[w("w", &[1, 8, 3], s), w("r", &[1, 8, 2], s)], &[("x", &[2, 1, 3])], &["y"]), vec![2, 1, 3]),
        ("LSTM clip", model(13, &[node("LSTM", &["x", "w", "r"], &["y"], &[("hidden_size", A::I(2)), ("clip", A::F(3.0))])], &[w("w", &[1, 8, 3], s), w("r", &[1, 8, 2], s)], &[("x", &[2, 1, 3])], &["y"]), vec![2, 1, 3]),
        ("Slice backwards", model(13, &[node("Slice", &["x", "a", "b", "c", "d"], &["y"], &[])], &[tensor_i64("a", &[3]), tensor_i64("b", &[0]), tensor_i64("c", &[0]), tensor_i64("d", &[-1])], &[("x", &[4])], &["y"]), vec![4]),
        ("If", model(13, &[node("If", &["x"], &["y"], &[])], &[], &[("x", &[1])], &["y"]), vec![1]),
        ("weights worked out while running", model(13, &[node("Relu", &["v"], &["w"], &[]), node("Conv", &["x", "w"], &["y"], &[])], &[w("v", &[1, 1, 2, 2], s)], &[("x", &[1, 1, 3, 3])], &["y"]), vec![1, 1, 3, 3]),
    ];
    for (what, bytes, shape) in cases {
        let e = Net::from_bytes(&bytes, &[&shape]).err().unwrap_or_else(|| panic!("{what}: loaded"));
        println!("{what}: {e}");
    }
}

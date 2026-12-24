//! The operators, each as ONNX defines it, for float32 numbers. Settings an operator takes from the file (its
//! attributes, its stored weights, pads, axes, shapes) are read and checked once, when the network is loaded
//! (`plan`); `run` then only computes. Anything these two networks do not use is refused by name at load.

use crate::kernels::{gemm_nn, gemm_nt, Isa, NN_PAD};
use crate::onnx::{Attr, Node};

/// A value while the network runs: a shape and its float32 numbers, row-major.
#[derive(Clone, Debug, Default)]
pub struct Tensor {
    pub shape: Vec<usize>,
    pub data: Vec<f32>,
}

impl Tensor {
    pub fn new(shape: Vec<usize>, data: Vec<f32>) -> Tensor {
        Tensor { shape, data }
    }
}

/// A stored value as the planner sees it: float32 numbers, or int64 settings (pads, axes, shapes).
#[derive(Clone, Debug)]
pub enum Const {
    F32(Tensor),
    I64(Vec<i64>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unary {
    Relu,
    Sigmoid,
    Sqrt,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Binary {
    Add,
    Div,
    Pow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PadMode {
    Constant,
    Reflect,
    Edge,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reduce {
    Mean,
    Max,
}

/// A 1-D or 2-D window (Conv, MaxPool), as 2-D: a 1-D one has height 1.
#[derive(Clone, Debug)]
pub struct Window {
    pub one_d: bool,
    pub kh: usize,
    pub kw: usize,
    pub sh: usize,
    pub sw: usize,
    pub dh: usize,
    pub dw: usize,
    /// (top, left, bottom, right)
    pub pads: [usize; 4],
}

impl Window {
    fn out(&self, ih: usize, iw: usize) -> Result<(usize, usize), String> {
        let o = |i: usize, p0: usize, p1: usize, k: usize, s: usize, d: usize| -> Option<usize> {
            let span = d.checked_mul(k.checked_sub(1)?)?.checked_add(1)?;
            let full = i.checked_add(p0)?.checked_add(p1)?;
            Some(full.checked_sub(span)? / s + 1)
        };
        match (o(ih, self.pads[0], self.pads[2], self.kh, self.sh, self.dh), o(iw, self.pads[1], self.pads[3], self.kw, self.sw, self.dw)) {
            (Some(h), Some(w)) => Ok((h, w)),
            _ => Err(format!("the input ({ih}x{iw}) is smaller than the window")),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Conv {
    pub win: Window,
    pub cin: usize,
    pub cout: usize,
    /// cin·kh·kw, and that rounded up to 16: the length of the weights' rows (zero-padded)
    pub k: usize,
    pub kp: usize,
    /// [cout][kp]
    pub w: Vec<f32>,
    pub bias: Option<Vec<f32>>,
    /// the Relu that came next in the graph, done as the output is written (set when the network is loaded)
    pub relu: bool,
}

#[derive(Clone, Debug)]
pub struct Gemm {
    pub alpha: f32,
    pub beta: f32,
    pub trans_a: bool,
    /// a stored B, as [n][k]
    pub b: Option<(usize, usize, Vec<f32>)>,
    pub trans_b: bool,
}

#[derive(Clone, Debug)]
pub struct Lstm {
    pub hidden: usize,
    pub input: usize,
    /// [4·hidden][input], [4·hidden][hidden], gates in ONNX's order i, o, f, c
    pub w: Vec<f32>,
    pub r: Vec<f32>,
    /// the input's and the recurrence's biases added together (4·hidden)
    pub bias: Vec<f32>,
}

#[derive(Clone, Debug)]
pub enum Op {
    Unary(Unary),
    Binary(Binary),
    /// pads for every axis, or for `axes` only (opset 18)
    Pad { pads: Vec<i64>, axes: Option<Vec<i64>>, mode: PadMode, value: f32 },
    Unsqueeze { axes: Vec<i64> },
    Squeeze { axes: Option<Vec<i64>> },
    Reshape { shape: Vec<i64>, allowzero: bool },
    Transpose { perm: Option<Vec<i64>> },
    Slice { starts: Vec<i64>, ends: Vec<i64>, axes: Option<Vec<i64>>, steps: Option<Vec<i64>> },
    Concat { axis: i64 },
    Conv(Box<Conv>),
    MaxPool(Window),
    Reduce { kind: Reduce, axes: Option<Vec<i64>>, keepdims: bool, noop: bool },
    Gemm(Box<Gemm>),
    Lstm(Box<Lstm>),
}

/// What the planner needs from the graph: the stored value behind an input name, if any.
pub trait Consts {
    fn get(&self, name: &str) -> Option<&Const>;
}

fn only(node: &Node, allowed: &[&str]) -> Result<(), String> {
    for (n, _) in &node.attrs {
        if !allowed.contains(&n.as_str()) {
            return Err(format!("its setting {n:?} is not supported"));
        }
    }
    Ok(())
}

/// A setting given as something no operator here takes (a graph, a sparse tensor, a type).
fn odd(a: &Attr, name: &str) -> String {
    match a {
        Attr::Other(what) => format!("its setting {name:?} is {what}, which is not supported"),
        _ => String::new(),
    }
}

fn attr_int(node: &Node, name: &str) -> Result<Option<i64>, String> {
    match node.attr(name) {
        None => Ok(None),
        Some(a @ Attr::Other(_)) => Err(odd(a, name)),
        Some(Attr::Int(i)) => Ok(Some(*i)),
        Some(_) => Err(format!("its setting {name:?} is not a whole number")),
    }
}

fn attr_float(node: &Node, name: &str) -> Result<Option<f32>, String> {
    match node.attr(name) {
        None => Ok(None),
        Some(a @ Attr::Other(_)) => Err(odd(a, name)),
        Some(Attr::Float(f)) => Ok(Some(*f)),
        Some(Attr::Int(i)) => Ok(Some(*i as f32)),
        Some(_) => Err(format!("its setting {name:?} is not a number")),
    }
}

fn attr_ints(node: &Node, name: &str) -> Result<Option<Vec<i64>>, String> {
    match node.attr(name) {
        None => Ok(None),
        Some(a @ Attr::Other(_)) => Err(odd(a, name)),
        Some(Attr::Ints(v)) => Ok(Some(v.clone())),
        Some(Attr::Int(i)) => Ok(Some(vec![*i])),
        Some(_) => Err(format!("its setting {name:?} is not a list of whole numbers")),
    }
}

fn attr_str(node: &Node, name: &str) -> Result<Option<String>, String> {
    match node.attr(name) {
        None => Ok(None),
        Some(a @ Attr::Other(_)) => Err(odd(a, name)),
        Some(Attr::Str(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("its setting {name:?} is not text")),
    }
}

/// Input `i` of the node, if it is there (not left out with "").
fn input<'a>(node: &'a Node, i: usize) -> Option<&'a str> {
    node.inputs.get(i).map(|s| s.as_str()).filter(|s| !s.is_empty())
}

/// An int64 setting stored in the file (pads, axes, a shape, ...).
fn const_ints(node: &Node, i: usize, what: &str, c: &dyn Consts) -> Result<Option<Vec<i64>>, String> {
    let Some(name) = input(node, i) else { return Ok(None) };
    match c.get(name) {
        Some(Const::I64(v)) => Ok(Some(v.clone())),
        Some(Const::F32(_)) => Err(format!("its {what} are not whole numbers")),
        None => Err(format!("its {what} are worked out while it runs, which is not supported (they must be stored in the file)")),
    }
}

/// A float32 tensor stored in the file (weights).
fn const_f32<'a>(node: &Node, i: usize, what: &str, c: &'a dyn Consts) -> Result<Option<&'a Tensor>, String> {
    let Some(name) = input(node, i) else { return Ok(None) };
    match c.get(name) {
        Some(Const::F32(t)) => Ok(Some(t)),
        Some(Const::I64(_)) => Err(format!("its {what} are not float numbers")),
        None => Err(format!("its {what} are worked out while it runs, which is not supported (they must be stored in the file)")),
    }
}

fn window(node: &Node, spatial: &[usize], pool: bool) -> Result<Window, String> {
    let rank = spatial.len();
    if rank != 1 && rank != 2 {
        return Err(format!("a {rank}-D window is not supported (1-D and 2-D are)"));
    }
    if let Some(k) = attr_ints(node, "kernel_shape")? {
        if k.len() != rank || k.iter().zip(spatial).any(|(a, b)| *a < 1 || *a as usize != *b) {
            return Err(format!("its kernel_shape {k:?} does not match {spatial:?}"));
        }
    }
    let list = |name: &str, n: usize, dflt: i64| -> Result<Vec<usize>, String> {
        let v = attr_ints(node, name)?.unwrap_or_else(|| vec![dflt; n]);
        if v.len() != n || v.iter().any(|&x| x < 0 || (x == 0 && name != "pads")) {
            return Err(format!("its {name} {v:?} are not supported"));
        }
        Ok(v.iter().map(|&x| x as usize).collect())
    };
    let strides = list("strides", rank, 1)?;
    let dil = list("dilations", rank, 1)?;
    let auto = attr_str(node, "auto_pad")?.unwrap_or_else(|| "NOTSET".into());
    let pads = match auto.as_str() {
        "NOTSET" => list("pads", 2 * rank, 0)?,
        "VALID" => vec![0; 2 * rank],
        other => return Err(format!("its auto_pad {other:?} is not supported")),
    };
    if pool {
        if attr_int(node, "ceil_mode")?.unwrap_or(0) != 0 {
            return Err("its ceil_mode 1 is not supported".into());
        }
        if node.outputs.get(1).is_some_and(|s| !s.is_empty()) {
            return Err("its second output (the indices) is not supported".into());
        }
    }
    Ok(if rank == 1 {
        Window { one_d: true, kh: 1, kw: spatial[0], sh: 1, sw: strides[0], dh: 1, dw: dil[0], pads: [0, pads[0], 0, pads[1]] }
    } else {
        Window { one_d: false, kh: spatial[0], kw: spatial[1], sh: strides[0], sw: strides[1], dh: dil[0], dw: dil[1], pads: [pads[0], pads[1], pads[2], pads[3]] }
    })
}

/// A node, read: a step to run, or (a Constant) its value.
pub enum Planned {
    Step(Op),
    Value(Const),
}

/// Read and check one node's settings.
pub fn plan(node: &Node, opset: i64, c: &dyn Consts) -> Result<Planned, String> {
    let op = match node.op.as_str() {
        "Constant" => {
            only(node, &["value", "value_float", "value_floats", "value_int", "value_ints"])?;
            let v = match node.attrs.first() {
                Some((_, Attr::Tensor(t))) => match &t.data {
                    crate::onnx::Data::F32(d) => Const::F32(Tensor::new(t.dims.clone(), d.clone())),
                    crate::onnx::Data::I64(d) => Const::I64(d.clone()),
                },
                Some((_, Attr::Float(f))) => Const::F32(Tensor::new(vec![], vec![*f])),
                Some((_, Attr::Floats(f))) => Const::F32(Tensor::new(vec![f.len()], f.clone())),
                Some((_, Attr::Int(i))) => Const::I64(vec![*i]),
                Some((_, Attr::Ints(i))) => Const::I64(i.clone()),
                _ => return Err("it has no value".into()),
            };
            return Ok(Planned::Value(v));
        }
        "Relu" => {
            only(node, &[])?;
            Op::Unary(Unary::Relu)
        }
        "Sigmoid" => {
            only(node, &[])?;
            Op::Unary(Unary::Sigmoid)
        }
        "Sqrt" => {
            only(node, &[])?;
            Op::Unary(Unary::Sqrt)
        }
        "Add" | "Div" | "Pow" => {
            only(node, &[])?;
            if node.inputs.len() != 2 {
                return Err("it does not have two inputs".into());
            }
            Op::Binary(match node.op.as_str() {
                "Add" => Binary::Add,
                "Div" => Binary::Div,
                _ => Binary::Pow,
            })
        }
        "Pad" => {
            only(node, &["mode", "pads", "value"])?;
            let mode = match attr_str(node, "mode")?.as_deref() {
                None | Some("constant") => PadMode::Constant,
                Some("reflect") => PadMode::Reflect,
                Some("edge") => PadMode::Edge,
                Some(m) => return Err(format!("its mode {m:?} is not supported")),
            };
            let (pads, value, axes) = if opset < 11 {
                (attr_ints(node, "pads")?.ok_or("it has no pads")?, attr_float(node, "value")?.unwrap_or(0.0), None)
            } else {
                let pads = const_ints(node, 1, "pads", c)?.ok_or("it has no pads")?;
                let value = match const_f32(node, 2, "padding value", c)? {
                    Some(t) if t.data.len() == 1 => t.data[0],
                    Some(_) => return Err("its padding value is not one number".into()),
                    None => 0.0,
                };
                (pads, value, const_ints(node, 3, "axes", c)?)
            };
            if pads.iter().any(|&p| p < 0) {
                return Err(format!("its pads {pads:?} cut the input, which is not supported"));
            }
            Op::Pad { pads, axes, mode, value }
        }
        "Unsqueeze" | "Squeeze" => {
            only(node, &["axes"])?;
            let axes = match attr_ints(node, "axes")? {
                Some(a) => Some(a),
                None => const_ints(node, 1, "axes", c)?,
            };
            if node.op == "Unsqueeze" {
                Op::Unsqueeze { axes: axes.ok_or("it has no axes")? }
            } else {
                Op::Squeeze { axes }
            }
        }
        "Reshape" => {
            only(node, &["allowzero"])?;
            let shape = const_ints(node, 1, "shape", c)?.ok_or("it has no shape")?;
            Op::Reshape { shape, allowzero: attr_int(node, "allowzero")?.unwrap_or(0) != 0 }
        }
        "Transpose" => {
            only(node, &["perm"])?;
            Op::Transpose { perm: attr_ints(node, "perm")? }
        }
        "Slice" => {
            if opset < 10 {
                only(node, &["starts", "ends", "axes"])?;
                Op::Slice {
                    starts: attr_ints(node, "starts")?.ok_or("it has no starts")?,
                    ends: attr_ints(node, "ends")?.ok_or("it has no ends")?,
                    axes: attr_ints(node, "axes")?,
                    steps: None,
                }
            } else {
                only(node, &[])?;
                let steps = const_ints(node, 4, "steps", c)?;
                if steps.as_ref().is_some_and(|s| s.iter().any(|&x| x < 1)) {
                    return Err(format!("its steps {:?} are not supported (only forward steps are)", steps.unwrap_or_default()));
                }
                Op::Slice {
                    starts: const_ints(node, 1, "starts", c)?.ok_or("it has no starts")?,
                    ends: const_ints(node, 2, "ends", c)?.ok_or("it has no ends")?,
                    axes: const_ints(node, 3, "axes", c)?,
                    steps,
                }
            }
        }
        "Concat" => {
            only(node, &["axis"])?;
            Op::Concat { axis: attr_int(node, "axis")?.ok_or("it has no axis")? }
        }
        "Conv" => {
            only(node, &["auto_pad", "dilations", "group", "kernel_shape", "pads", "strides"])?;
            if attr_int(node, "group")?.unwrap_or(1) != 1 {
                return Err("grouped convolutions are not supported".into());
            }
            let w = const_f32(node, 1, "weights", c)?.ok_or("it has no weights")?;
            if w.shape.len() < 3 {
                return Err(format!("its weights' shape {:?} is not supported", w.shape));
            }
            let (cout, cin) = (w.shape[0], w.shape[1]);
            let win = window(node, &w.shape[2..], false)?;
            let k = cin * win.kh * win.kw;
            let kp = k.div_ceil(16) * 16;
            let mut wp = vec![0f32; cout * kp];
            for o in 0..cout {
                wp[o * kp..o * kp + k].copy_from_slice(&w.data[o * k..o * k + k]);
            }
            let bias = match const_f32(node, 2, "bias", c)? {
                Some(b) if b.data.len() == cout => Some(b.data.clone()),
                Some(_) => return Err("its bias does not have one number per output channel".into()),
                None => None,
            };
            Op::Conv(Box::new(Conv { win, cin, cout, k, kp, w: wp, bias, relu: false }))
        }
        "MaxPool" => {
            only(node, &["auto_pad", "ceil_mode", "dilations", "kernel_shape", "pads", "storage_order", "strides"])?;
            let k = attr_ints(node, "kernel_shape")?.ok_or("it has no kernel_shape")?;
            if k.iter().any(|&x| x < 1) {
                return Err(format!("its kernel_shape {k:?} is not supported"));
            }
            let k: Vec<usize> = k.iter().map(|&x| x as usize).collect();
            Op::MaxPool(window(node, &k, true)?)
        }
        "ReduceMean" | "ReduceMax" => {
            only(node, &["axes", "keepdims", "noop_with_empty_axes"])?;
            let axes = match attr_ints(node, "axes")? {
                Some(a) => Some(a),
                None => const_ints(node, 1, "axes", c)?,
            };
            Op::Reduce {
                kind: if node.op == "ReduceMean" { Reduce::Mean } else { Reduce::Max },
                axes,
                keepdims: attr_int(node, "keepdims")?.unwrap_or(1) != 0,
                noop: attr_int(node, "noop_with_empty_axes")?.unwrap_or(0) != 0,
            }
        }
        "Gemm" => {
            only(node, &["alpha", "beta", "transA", "transB"])?;
            let trans_b = attr_int(node, "transB")?.unwrap_or(0) != 0;
            let b = match input(node, 1).and_then(|n| c.get(n)) {
                Some(Const::F32(t)) if t.shape.len() == 2 => {
                    let (r, cc) = (t.shape[0], t.shape[1]);
                    Some(if trans_b { (r, cc, t.data.clone()) } else { (cc, r, transpose2(&t.data, r, cc)) })
                }
                Some(_) => return Err("its B is not a 2-D float matrix".into()),
                None => None,
            };
            Op::Gemm(Box::new(Gemm {
                alpha: attr_float(node, "alpha")?.unwrap_or(1.0),
                beta: attr_float(node, "beta")?.unwrap_or(1.0),
                trans_a: attr_int(node, "transA")?.unwrap_or(0) != 0,
                b,
                trans_b,
            }))
        }
        "LSTM" => {
            only(node, &["activations", "direction", "hidden_size", "input_forget", "layout"])?;
            if let Some(a) = node.attr("activations") {
                match a {
                    Attr::Strs(v) if v.iter().map(|s| s.as_str()).eq(["Sigmoid", "Tanh", "Tanh"]) => {}
                    _ => return Err(format!("its activations {a:?} are not supported (Sigmoid, Tanh, Tanh are)")),
                }
            }
            match attr_str(node, "direction")?.as_deref() {
                None | Some("forward") => {}
                Some(d) => return Err(format!("its direction {d:?} is not supported (forward is)")),
            }
            if attr_int(node, "input_forget")?.unwrap_or(0) != 0 || attr_int(node, "layout")?.unwrap_or(0) != 0 {
                return Err("its input_forget or layout setting is not supported".into());
            }
            if input(node, 4).is_some() || input(node, 7).is_some() {
                return Err("sequence lengths and peepholes are not supported".into());
            }
            let hidden = attr_int(node, "hidden_size")?.ok_or("it has no hidden_size")?;
            let hidden = usize::try_from(hidden).map_err(|_| "its hidden_size is not supported")?;
            let w = const_f32(node, 1, "weights", c)?.ok_or("it has no weights")?;
            let r = const_f32(node, 2, "recurrence weights", c)?.ok_or("it has no recurrence weights")?;
            if w.shape.len() != 3 || w.shape[0] != 1 || w.shape[1] != 4 * hidden {
                return Err(format!("its weights' shape {:?} is not supported (one direction, 4 x {hidden} rows)", w.shape));
            }
            let input_size = w.shape[2];
            if r.shape != [1, 4 * hidden, hidden] {
                return Err(format!("its recurrence weights' shape {:?} is not [1, {}, {hidden}]", r.shape, 4 * hidden));
            }
            let mut bias = vec![0f32; 4 * hidden];
            if let Some(b) = const_f32(node, 3, "bias", c)? {
                if b.shape != [1, 8 * hidden] {
                    return Err(format!("its bias' shape {:?} is not [1, {}]", b.shape, 8 * hidden));
                }
                for g in 0..4 * hidden {
                    bias[g] = b.data[g] + b.data[4 * hidden + g];
                }
            }
            Op::Lstm(Box::new(Lstm { hidden, input: input_size, w: w.data.clone(), r: r.data.clone(), bias }))
        }
        other => {
            let dom = if node.domain.is_empty() || node.domain == "ai.onnx" { String::new() } else { format!(" (from the set {:?})", node.domain) };
            return Err(format!("the network uses the operator {other}{dom}, which this program cannot run"));
        }
    };
    Ok(Planned::Step(op))
}

fn transpose2(d: &[f32], r: usize, c: usize) -> Vec<f32> {
    let mut o = vec![0f32; d.len()];
    for i in 0..r {
        for j in 0..c {
            o[j * r + i] = d[i * c + j];
        }
    }
    o
}

fn axis(a: i64, rank: usize) -> Result<usize, String> {
    let r = rank as i64;
    let x = if a < 0 { a + r } else { a };
    if x < 0 || x >= r {
        return Err(format!("the axis {a} is outside a {rank}-D value"));
    }
    Ok(x as usize)
}

fn strides(shape: &[usize]) -> Vec<usize> {
    let mut s = vec![1usize; shape.len()];
    for i in (0..shape.len().saturating_sub(1)).rev() {
        s[i] = s[i + 1] * shape[i + 1];
    }
    s
}

fn count(shape: &[usize]) -> usize {
    shape.iter().product()
}

/// Calls `f(out_index, coords)` for every element of `shape`, in order.
fn each(shape: &[usize], mut f: impl FnMut(usize, &[usize])) {
    let n = count(shape);
    let mut c = vec![0usize; shape.len()];
    for i in 0..n {
        f(i, &c);
        for d in (0..shape.len()).rev() {
            c[d] += 1;
            if c[d] < shape[d] {
                break;
            }
            c[d] = 0;
        }
    }
}

fn one(inputs: &[Option<&Tensor>], i: usize) -> Result<Tensor, String> {
    inputs.get(i).copied().flatten().cloned().ok_or_else(|| format!("its input {} is missing", i + 1))
}

fn get<'a>(inputs: &[Option<&'a Tensor>], i: usize) -> Result<&'a Tensor, String> {
    inputs.get(i).copied().flatten().ok_or_else(|| format!("its input {} is missing", i + 1))
}

/// Run one step. `inputs` in the node's order (None: left out); the outputs in the node's order.
pub fn run(op: &Op, inputs: &[Option<&Tensor>], n_out: usize, isa: Isa) -> Result<Vec<Tensor>, String> {
    Ok(match op {
        Op::Unary(u) => {
            let mut t = one(inputs, 0)?;
            match u {
                Unary::Relu => t.data.iter_mut().for_each(|x| *x = x.max(0.0)),
                Unary::Sigmoid => t.data.iter_mut().for_each(|x| *x = sigmoid(*x)),
                Unary::Sqrt => t.data.iter_mut().for_each(|x| *x = x.sqrt()),
            }
            vec![t]
        }
        Op::Binary(b) => vec![binary(*b, get(inputs, 0)?, get(inputs, 1)?)?],
        Op::Pad { pads, axes, mode, value } => vec![pad(get(inputs, 0)?, pads, axes.as_deref(), *mode, *value)?],
        Op::Unsqueeze { axes } => {
            let mut t = one(inputs, 0)?;
            let rank = t.shape.len() + axes.len();
            let mut ax: Vec<usize> = axes.iter().map(|&a| axis(a, rank)).collect::<Result<_, _>>()?;
            ax.sort_unstable();
            if ax.windows(2).any(|w| w[0] == w[1]) {
                return Err("an axis is named twice".into());
            }
            for a in ax {
                t.shape.insert(a, 1);
            }
            vec![t]
        }
        Op::Squeeze { axes } => {
            let mut t = one(inputs, 0)?;
            let rank = t.shape.len();
            let drop: Vec<usize> = match axes {
                Some(a) => a.iter().map(|&a| axis(a, rank)).collect::<Result<_, _>>()?,
                None => (0..rank).filter(|&d| t.shape[d] == 1).collect(),
            };
            if drop.iter().any(|&d| t.shape[d] != 1) {
                return Err(format!("an axis it removes is not of size 1 ({:?})", t.shape));
            }
            t.shape = t.shape.iter().enumerate().filter(|(d, _)| !drop.contains(d)).map(|(_, &s)| s).collect();
            vec![t]
        }
        Op::Reshape { shape, allowzero } => {
            let mut t = one(inputs, 0)?;
            let n = t.data.len();
            let mut out = Vec::with_capacity(shape.len());
            let mut infer = None;
            for (i, &s) in shape.iter().enumerate() {
                out.push(match s {
                    -1 if infer.is_none() => {
                        infer = Some(i);
                        1
                    }
                    0 if !allowzero => *t.shape.get(i).ok_or("its shape has a 0 past the input's axes")?,
                    s if s >= 0 => s as usize,
                    _ => return Err(format!("its shape {shape:?} is not supported")),
                });
            }
            if let Some(i) = infer {
                let rest: usize = out.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, &s)| s).product();
                if rest == 0 || n % rest != 0 {
                    return Err(format!("{n} numbers do not fit the shape {shape:?}"));
                }
                out[i] = n / rest;
            }
            if count(&out) != n {
                return Err(format!("{n} numbers do not fit the shape {shape:?}"));
            }
            t.shape = out;
            vec![t]
        }
        Op::Transpose { perm } => vec![transpose(get(inputs, 0)?, perm.as_deref())?],
        Op::Slice { starts, ends, axes, steps } => vec![slice(get(inputs, 0)?, starts, ends, axes.as_deref(), steps.as_deref())?],
        Op::Concat { axis: a } => {
            let ts: Vec<&Tensor> = inputs.iter().map(|t| t.ok_or("an input is missing")).collect::<Result<_, _>>()?;
            vec![concat(&ts, *a)?]
        }
        Op::Conv(c) => vec![conv(c, get(inputs, 0)?, isa)?],
        Op::MaxPool(w) => vec![maxpool(w, get(inputs, 0)?)?],
        Op::Reduce { kind, axes, keepdims, noop } => vec![reduce(get(inputs, 0)?, *kind, axes.as_deref(), *keepdims, *noop)?],
        Op::Gemm(g) => vec![gemm(g, get(inputs, 0)?, inputs.get(1).copied().flatten(), inputs.get(2).copied().flatten(), isa)?],
        Op::Lstm(l) => lstm(l, get(inputs, 0)?, inputs.get(5).copied().flatten(), inputs.get(6).copied().flatten(), n_out, isa)?,
    })
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

fn binary(op: Binary, a: &Tensor, b: &Tensor) -> Result<Tensor, String> {
    let f = |x: f32, y: f32| match op {
        Binary::Add => x + y,
        Binary::Div => x / y,
        Binary::Pow => {
            if y == 2.0 {
                x * x
            } else if y == 1.0 {
                x
            } else if y == 0.5 {
                x.sqrt()
            } else {
                x.powf(y)
            }
        }
    };
    if a.shape == b.shape {
        return Ok(Tensor::new(a.shape.clone(), a.data.iter().zip(&b.data).map(|(&x, &y)| f(x, y)).collect()));
    }
    // multidirectional broadcasting, as numpy
    let rank = a.shape.len().max(b.shape.len());
    let pad = |s: &[usize]| -> Vec<usize> { std::iter::repeat_n(1, rank - s.len()).chain(s.iter().copied()).collect() };
    let (sa, sb) = (pad(&a.shape), pad(&b.shape));
    let mut out = vec![0usize; rank];
    for d in 0..rank {
        out[d] = match (sa[d], sb[d]) {
            (x, y) if x == y => x,
            (1, y) => y,
            (x, 1) => x,
            _ => return Err(format!("the shapes {:?} and {:?} do not broadcast", a.shape, b.shape)),
        };
    }
    if b.data.len() == 1 && count(&out) == a.data.len() {
        let y = b.data[0];
        return Ok(Tensor::new(out, a.data.iter().map(|&x| f(x, y)).collect()));
    }
    if a.data.len() == 1 && count(&out) == b.data.len() {
        let x = a.data[0];
        return Ok(Tensor::new(out, b.data.iter().map(|&y| f(x, y)).collect()));
    }
    let (ta, tb) = (strides(&sa), strides(&sb));
    let mut data = vec![0f32; count(&out)];
    each(&out, |i, c| {
        let (mut ia, mut ib) = (0, 0);
        for d in 0..rank {
            if sa[d] != 1 {
                ia += c[d] * ta[d];
            }
            if sb[d] != 1 {
                ib += c[d] * tb[d];
            }
        }
        data[i] = f(a.data[ia], b.data[ib]);
    });
    Ok(Tensor::new(out, data))
}

fn pad(t: &Tensor, pads: &[i64], axes: Option<&[i64]>, mode: PadMode, value: f32) -> Result<Tensor, String> {
    let rank = t.shape.len();
    let full: Vec<i64> = match axes {
        Some(axes) => {
            let n = axes.len();
            if pads.len() != 2 * n {
                return Err("its pads do not match its axes".into());
            }
            let mut f = vec![0i64; 2 * rank];
            for (i, &a) in axes.iter().enumerate() {
                let a = axis(a, rank)?;
                f[a] = pads[i];
                f[rank + a] = pads[n + i];
            }
            f
        }
        None => pads.to_vec(),
    };
    if full.len() != 2 * rank {
        return Err(format!("its pads {full:?} do not fit a {rank}-D input"));
    }
    let begin: Vec<usize> = full[..rank].iter().map(|&x| x as usize).collect();
    let end: Vec<usize> = full[rank..].iter().map(|&x| x as usize).collect();
    for d in 0..rank {
        let n = t.shape[d];
        if (begin[d] > 0 || end[d] > 0) && n == 0 {
            return Err("it pads an empty axis".into());
        }
        if mode == PadMode::Reflect && (begin[d] >= n || end[d] >= n) && (begin[d] > 0 || end[d] > 0) {
            return Err(format!("reflecting {} and {} numbers needs more than {n}", begin[d], end[d]));
        }
    }
    let out: Vec<usize> = (0..rank).map(|d| t.shape[d] + begin[d] + end[d]).collect();
    let st = strides(&t.shape);
    let mut data = vec![0f32; count(&out)];
    each(&out, |i, c| {
        let mut src = 0usize;
        for d in 0..rank {
            let n = t.shape[d] as isize;
            let mut x = c[d] as isize - begin[d] as isize;
            if x < 0 || x >= n {
                match mode {
                    PadMode::Constant => {
                        data[i] = value;
                        return;
                    }
                    PadMode::Reflect => x = if x < 0 { -x } else { 2 * (n - 1) - x },
                    PadMode::Edge => x = x.clamp(0, n - 1),
                }
            }
            src += x as usize * st[d];
        }
        data[i] = t.data[src];
    });
    Ok(Tensor::new(out, data))
}

fn transpose(t: &Tensor, perm: Option<&[i64]>) -> Result<Tensor, String> {
    let rank = t.shape.len();
    let p: Vec<usize> = match perm {
        Some(p) => p.iter().map(|&a| axis(a, rank)).collect::<Result<_, _>>()?,
        None => (0..rank).rev().collect(),
    };
    let mut seen = vec![false; rank];
    if p.len() != rank || p.iter().any(|&a| std::mem::replace(&mut seen[a], true)) {
        return Err(format!("its perm {perm:?} does not fit a {rank}-D input"));
    }
    let out: Vec<usize> = p.iter().map(|&a| t.shape[a]).collect();
    let st = strides(&t.shape);
    let mut data = vec![0f32; t.data.len()];
    each(&out, |i, c| {
        let src: usize = (0..rank).map(|d| c[d] * st[p[d]]).sum();
        data[i] = t.data[src];
    });
    Ok(Tensor::new(out, data))
}

fn slice(t: &Tensor, starts: &[i64], ends: &[i64], axes: Option<&[i64]>, steps: Option<&[i64]>) -> Result<Tensor, String> {
    let rank = t.shape.len();
    let ax: Vec<usize> = match axes {
        Some(a) => a.iter().map(|&a| axis(a, rank)).collect::<Result<_, _>>()?,
        None => (0..starts.len()).collect(),
    };
    if starts.len() != ax.len() || ends.len() != ax.len() || steps.is_some_and(|s| s.len() != ax.len()) || ax.iter().any(|&a| a >= rank) {
        return Err("its starts, ends, axes and steps do not match".into());
    }
    let mut first = vec![0usize; rank];
    let mut step = vec![1usize; rank];
    let mut out = t.shape.clone();
    for (i, &a) in ax.iter().enumerate() {
        let n = t.shape[a] as i64;
        let s = steps.map(|s| s[i]).unwrap_or(1);
        if s < 1 {
            return Err("only forward steps are supported".into());
        }
        let clamp = |v: i64| (if v < 0 { v.saturating_add(n) } else { v }).clamp(0, n);
        let (b, e) = (clamp(starts[i]), clamp(ends[i]));
        first[a] = b as usize;
        step[a] = s as usize;
        out[a] = if e > b { ((e - b + s - 1) / s) as usize } else { 0 };
    }
    let st = strides(&t.shape);
    let mut data = vec![0f32; count(&out)];
    each(&out, |i, c| {
        let src: usize = (0..rank).map(|d| (first[d] + c[d] * step[d]) * st[d]).sum();
        data[i] = t.data[src];
    });
    Ok(Tensor::new(out, data))
}

fn concat(ts: &[&Tensor], a: i64) -> Result<Tensor, String> {
    let first = ts.first().ok_or("it has no inputs")?;
    let rank = first.shape.len();
    let a = axis(a, rank)?;
    for t in ts {
        if t.shape.len() != rank || (0..rank).any(|d| d != a && t.shape[d] != first.shape[d]) {
            return Err(format!("its inputs' shapes do not match ({:?}, {:?})", first.shape, t.shape));
        }
    }
    let outer = count(&first.shape[..a]);
    let mut out = first.shape.clone();
    out[a] = ts.iter().map(|t| t.shape[a]).sum();
    let mut data = Vec::with_capacity(count(&out));
    for o in 0..outer {
        for t in ts {
            let inner = count(&t.shape[a..]);
            data.extend_from_slice(&t.data[o * inner..(o + 1) * inner]);
        }
    }
    Ok(Tensor::new(out, data))
}

/// (n, c, h, w) of a 1-D ([n, c, w]) or 2-D input
fn nchw(t: &Tensor, one_d: bool) -> Result<(usize, usize, usize, usize), String> {
    match (one_d, t.shape.as_slice()) {
        (true, &[n, c, w]) => Ok((n, c, 1, w)),
        (false, &[n, c, h, w]) => Ok((n, c, h, w)),
        _ => Err(format!("its input's shape {:?} does not fit its window", t.shape)),
    }
}

fn conv(cv: &Conv, x: &Tensor, isa: Isa) -> Result<Tensor, String> {
    let w = &cv.win;
    let (n, c, ih, iw) = nchw(x, w.one_d)?;
    if c != cv.cin {
        return Err(format!("its input has {c} channels, its weights {}", cv.cin));
    }
    let (oh, ow) = w.out(ih, iw)?;
    let npos = oh * ow;
    let mut y = vec![0f32; n * cv.cout * npos];
    for b in 0..n {
        let xb = &x.data[b * c * ih * iw..(b + 1) * c * ih * iw];
        let yb = &mut y[b * cv.cout * npos..(b + 1) * cv.cout * npos];
        if npos >= 32 {
            conv_many(cv, xb, (ih, iw), (oh, ow), yb, isa)?;
        } else {
            conv_few(cv, xb, (ih, iw), (oh, ow), yb, isa)?;
        }
    }
    let shape = if w.one_d { vec![n, cv.cout, ow] } else { vec![n, cv.cout, oh, ow] };
    Ok(Tensor::new(shape, y))
}

/// Many output positions (the singing detector's layers): for a block of positions at a time, the inputs under each
/// weight gathered into a row (`b` of gemm_nn: for a stride of 1, pieces of the input's rows copied whole), then the
/// weights times those rows, with the bias and the ReLU as they are written out.
fn conv_many(cv: &Conv, xb: &[f32], (ih, iw): (usize, usize), (_, ow): (usize, usize), yb: &mut [f32], isa: Isa) -> Result<(), String> {
    let w = &cv.win;
    let npos = yb.len() / cv.cout;
    // positions a block, a multiple of NN_PAD; the gathered rows at most 256 kB
    let nbp = ((65536 / cv.k).max(NN_PAD) / NN_PAD * NN_PAD).min(npos.div_ceil(NN_PAD) * NN_PAD);
    // (on a 64-byte boundary, so the loads of b do not straddle cache lines: rows are a multiple of 192 bytes)
    let mut buf = vec![0f32; cv.k * nbp + 16];
    let at = buf.as_ptr().align_offset(64).min(16);
    let col = &mut buf[at..at + cv.k * nbp];
    let mut p0 = 0;
    while p0 < npos {
        let cnt = nbp.min(npos - p0);
        for ci in 0..cv.cin {
            for ky in 0..w.kh {
                for kx in 0..w.kw {
                    let kr = (ci * w.kh + ky) * w.kw + kx;
                    let dst = &mut col[kr * nbp..(kr + 1) * nbp];
                    let mut j = 0;
                    while j < cnt {
                        let (oy, ox) = ((p0 + j) / ow, (p0 + j) % ow);
                        let run = (ow - ox).min(cnt - j);
                        let seg = &mut dst[j..j + run];
                        j += run;
                        let iy = (oy * w.sh + ky * w.dh) as isize - w.pads[0] as isize;
                        if iy < 0 || iy >= ih as isize {
                            seg.fill(0.0);
                            continue;
                        }
                        let src = &xb[(ci * ih + iy as usize) * iw..(ci * ih + iy as usize + 1) * iw];
                        let x0 = (ox * w.sw + kx * w.dw) as isize - w.pads[1] as isize;
                        if w.sw == 1 {
                            // positions t of the run read src[x0 + t]: zeros where that is outside the row
                            let lo = (-x0).clamp(0, run as isize) as usize;
                            let hi = (iw as isize - x0).clamp(lo as isize, run as isize) as usize;
                            seg[..lo].fill(0.0);
                            seg[lo..hi].copy_from_slice(&src[(x0 + lo as isize) as usize..(x0 + hi as isize) as usize]);
                            seg[hi..].fill(0.0);
                        } else {
                            for (t, v) in seg.iter_mut().enumerate() {
                                let ix = x0 + (t * w.sw) as isize;
                                *v = if ix >= 0 && (ix as usize) < iw { src[ix as usize] } else { 0.0 };
                            }
                        }
                    }
                    dst[cnt..].fill(0.0);
                }
            }
        }
        gemm_nn(isa, cv.cout, cnt, cv.k, &cv.w, cv.kp, col, nbp, cv.bias.as_deref(), cv.relu, &mut yb[p0..], npos)?;
        p0 += cnt;
    }
    Ok(())
}

/// Few output positions (the voice detector's layers: 1 to 5): one row of kp numbers gathered for each position,
/// then each weights' row against each of those (gemm_nt).
fn conv_few(cv: &Conv, xb: &[f32], (ih, iw): (usize, usize), (_, ow): (usize, usize), yb: &mut [f32], isa: Isa) -> Result<(), String> {
    let w = &cv.win;
    let npos = yb.len() / cv.cout;
    let kp = cv.kp;
    let mut col = vec![0f32; npos * kp];
    for (p, row) in col.chunks_exact_mut(kp).enumerate() {
        let (oy, ox) = (p / ow, p % ow);
        let mut q = 0;
        for ci in 0..cv.cin {
            for ky in 0..w.kh {
                let iy = (oy * w.sh + ky * w.dh) as isize - w.pads[0] as isize;
                if iy < 0 || iy >= ih as isize {
                    row[q..q + w.kw].fill(0.0);
                    q += w.kw;
                    continue;
                }
                let src = &xb[(ci * ih + iy as usize) * iw..(ci * ih + iy as usize + 1) * iw];
                let x0 = (ox * w.sw) as isize - w.pads[1] as isize;
                if w.dw == 1 && x0 >= 0 && x0 as usize + w.kw <= iw {
                    row[q..q + w.kw].copy_from_slice(&src[x0 as usize..x0 as usize + w.kw]);
                    q += w.kw;
                } else {
                    for kx in 0..w.kw {
                        let ix = x0 + (kx * w.dw) as isize;
                        row[q] = if ix >= 0 && (ix as usize) < iw { src[ix as usize] } else { 0.0 };
                        q += 1;
                    }
                }
            }
        }
        row[q..].fill(0.0);
    }
    gemm_nt(isa, cv.cout, npos, kp, &cv.w, kp, &col, kp, yb, npos)?;
    for (o, out) in yb.chunks_exact_mut(npos).enumerate() {
        let bv = cv.bias.as_ref().map_or(0.0, |b| b[o]);
        for v in out.iter_mut() {
            *v += bv;
            if cv.relu {
                *v = v.max(0.0);
            }
        }
    }
    Ok(())
}

fn maxpool(w: &Window, x: &Tensor) -> Result<Tensor, String> {
    let (n, c, ih, iw) = nchw(x, w.one_d)?;
    let (oh, ow) = w.out(ih, iw)?;
    let mut y = vec![0f32; n * c * oh * ow];
    let shape = if w.one_d { vec![n, c, ow] } else { vec![n, c, oh, ow] };
    if w.pads == [0; 4] && (w.kh, w.kw, w.sh, w.sw, w.dh, w.dw) == (2, 2, 2, 2, 1, 1) {
        // (2 x 2, two apart, no padding: the singing detector's)
        for (src, dst) in x.data.chunks_exact(ih * iw).zip(y.chunks_exact_mut(oh * ow)) {
            for (oy, out) in dst.chunks_exact_mut(ow).enumerate() {
                let r0 = &src[2 * oy * iw..2 * oy * iw + 2 * ow];
                let r1 = &src[(2 * oy + 1) * iw..(2 * oy + 1) * iw + 2 * ow];
                for ((m, a), b) in out.iter_mut().zip(r0.chunks_exact(2)).zip(r1.chunks_exact(2)) {
                    *m = a[0].max(a[1]).max(b[0].max(b[1]));
                }
            }
        }
        return Ok(Tensor::new(shape, y));
    }
    if w.pads == [0; 4] && w.dh == 1 && w.dw == 1 {
        // (no padding: every window is inside the input; the singing detector's 2 x 2)
        for (src, dst) in x.data.chunks_exact(ih * iw).zip(y.chunks_exact_mut(oh * ow)) {
            for (oy, out) in dst.chunks_exact_mut(ow).enumerate() {
                out.fill(f32::NEG_INFINITY);
                for ky in 0..w.kh {
                    let row = &src[(oy * w.sh + ky) * iw..(oy * w.sh + ky + 1) * iw];
                    for (ox, m) in out.iter_mut().enumerate() {
                        for &v in &row[ox * w.sw..ox * w.sw + w.kw] {
                            if v > *m || v.is_nan() {
                                *m = v;
                            }
                        }
                    }
                }
            }
        }
        return Ok(Tensor::new(shape, y));
    }
    for p in 0..n * c {
        let src = &x.data[p * ih * iw..(p + 1) * ih * iw];
        for oy in 0..oh {
            for ox in 0..ow {
                let mut m = f32::NEG_INFINITY;
                for ky in 0..w.kh {
                    let iy = (oy * w.sh + ky * w.dh) as isize - w.pads[0] as isize;
                    if iy < 0 || iy >= ih as isize {
                        continue;
                    }
                    for kx in 0..w.kw {
                        let ix = (ox * w.sw + kx * w.dw) as isize - w.pads[1] as isize;
                        if ix < 0 || ix >= iw as isize {
                            continue;
                        }
                        let v = src[iy as usize * iw + ix as usize];
                        if v > m || v.is_nan() {
                            m = v;
                        }
                    }
                }
                y[(p * oh + oy) * ow + ox] = m;
            }
        }
    }
    Ok(Tensor::new(shape, y))
}

fn reduce(x: &Tensor, kind: Reduce, axes: Option<&[i64]>, keepdims: bool, noop: bool) -> Result<Tensor, String> {
    let rank = x.shape.len();
    let ax: Vec<usize> = match axes {
        Some(a) if !a.is_empty() => a.iter().map(|&a| axis(a, rank)).collect::<Result<_, _>>()?,
        _ if noop => return Ok(x.clone()),
        _ => (0..rank).collect(),
    };
    let kept: Vec<usize> = (0..rank).map(|d| if ax.contains(&d) { 1 } else { x.shape[d] }).collect();
    let ks = strides(&kept);
    let n_red: usize = ax.iter().map(|&d| x.shape[d]).product();
    if n_red == 0 {
        return Err("it reduces an empty axis".into());
    }
    let mut acc = vec![if kind == Reduce::Max { f32::NEG_INFINITY } else { 0.0 }; count(&kept)];
    each(&x.shape, |i, c| {
        let o: usize = (0..rank).filter(|d| !ax.contains(d)).map(|d| c[d] * ks[d]).sum();
        let v = x.data[i];
        match kind {
            Reduce::Mean => acc[o] += v,
            Reduce::Max => {
                if v > acc[o] || v.is_nan() {
                    acc[o] = v
                }
            }
        }
    });
    if kind == Reduce::Mean {
        acc.iter_mut().for_each(|v| *v /= n_red as f32);
    }
    let shape = if keepdims { kept } else { (0..rank).filter(|d| !ax.contains(d)).map(|d| x.shape[d]).collect() };
    Ok(Tensor::new(shape, acc))
}

fn gemm(g: &Gemm, a: &Tensor, b: Option<&Tensor>, c: Option<&Tensor>, isa: Isa) -> Result<Tensor, String> {
    let [ar, ac] = a.shape[..] else { return Err(format!("its A's shape {:?} is not 2-D", a.shape)) };
    let (m, k) = if g.trans_a { (ac, ar) } else { (ar, ac) };
    let at;
    let a_rows: &[f32] = if g.trans_a {
        at = transpose2(&a.data, ar, ac);
        &at
    } else {
        &a.data
    };
    let bt;
    let (n, bk, b_rows): (usize, usize, &[f32]) = match &g.b {
        Some((n, bk, d)) => (*n, *bk, d.as_slice()),
        None => {
            let b = b.ok_or("its B is missing")?;
            let [br, bc] = b.shape[..] else { return Err(format!("its B's shape {:?} is not 2-D", b.shape)) };
            if g.trans_b {
                (br, bc, b.data.as_slice())
            } else {
                bt = transpose2(&b.data, br, bc);
                (bc, br, bt.as_slice())
            }
        }
    };
    if bk != k {
        return Err(format!("its A ({m}x{k}) and B ({bk}x{n}) do not fit"));
    }
    let mut y = vec![0f32; m * n];
    gemm_nt(isa, m, n, k, a_rows, k, b_rows, k, &mut y, n)?;
    if g.alpha != 1.0 {
        y.iter_mut().for_each(|v| *v *= g.alpha);
    }
    if let Some(c) = c {
        if g.beta != 0.0 {
            let cb = binary(Binary::Add, &Tensor::new(vec![m, n], vec![0.0; m * n]), c)?;
            if cb.shape != [m, n] {
                return Err(format!("its C's shape {:?} does not fit {m}x{n}", c.shape));
            }
            for (v, cv) in y.iter_mut().zip(&cb.data) {
                *v += g.beta * cv;
            }
        }
    }
    Ok(Tensor::new(vec![m, n], y))
}

fn lstm(l: &Lstm, x: &Tensor, h0: Option<&Tensor>, c0: Option<&Tensor>, n_out: usize, isa: Isa) -> Result<Vec<Tensor>, String> {
    let [seq, batch, inp] = x.shape[..] else { return Err(format!("its input's shape {:?} is not 3-D", x.shape)) };
    if inp != l.input {
        return Err(format!("its input has {inp} numbers a step, its weights {}", l.input));
    }
    let hd = l.hidden;
    let state = |t: Option<&Tensor>, what: &str| -> Result<Vec<f32>, String> {
        match t {
            None => Ok(vec![0.0; batch * hd]),
            Some(t) if t.shape == [1, batch, hd] => Ok(t.data.clone()),
            Some(t) => Err(format!("its initial {what}'s shape {:?} is not [1, {batch}, {hd}]", t.shape)),
        }
    };
    let (mut h, mut c) = (state(h0, "h")?, state(c0, "c")?);
    let mut y = Vec::with_capacity(seq * batch * hd);
    let (mut gx, mut gh) = (vec![0f32; 4 * hd * batch], vec![0f32; 4 * hd * batch]);
    for t in 0..seq {
        let xt = &x.data[t * batch * inp..(t + 1) * batch * inp];
        gemm_nt(isa, 4 * hd, batch, inp, &l.w, inp, xt, inp, &mut gx, batch)?;
        gemm_nt(isa, 4 * hd, batch, hd, &l.r, hd, &h, hd, &mut gh, batch)?;
        for b in 0..batch {
            let g = |q: usize, j: usize| gx[(q * hd + j) * batch + b] + gh[(q * hd + j) * batch + b] + l.bias[q * hd + j];
            for j in 0..hd {
                let i = sigmoid(g(0, j));
                let o = sigmoid(g(1, j));
                let f = sigmoid(g(2, j));
                let cand = g(3, j).tanh();
                let cn = f * c[b * hd + j] + i * cand;
                c[b * hd + j] = cn;
                h[b * hd + j] = o * cn.tanh();
            }
        }
        y.extend_from_slice(&h);
    }
    let mut out = vec![Tensor::new(vec![seq, 1, batch, hd], y), Tensor::new(vec![1, batch, hd], h), Tensor::new(vec![1, batch, hd], c)];
    out.truncate(n_out.max(1));
    Ok(out)
}

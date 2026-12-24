//! The two small networks the speech engine runs on the processor (the voice detector `silero_vad.onnx` and the
//! singing detector `sound_kind.onnx`), run straight from their .onnx files by a few hundred lines of our own: the
//! file's graph is read (`onnx`), each step is checked and prepared once (`ops::plan`), and running is plain loops
//! (`ops`, with the one heavy loop in `kernels`). Only the operators these two networks use are here; a network that
//! uses any other is refused when it is loaded, naming the operator, never run wrongly.
//!
//! (21 Dec 2026: this replaced the tract library, about 20 MB of the program, for the same numbers.)

mod kernels;
mod onnx;
mod ops;

use std::collections::HashMap;
use std::path::Path;

pub use kernels::Isa;
use ops::{Const, Op, Planned, Tensor, Unary};

/// A network read from an .onnx file, ready to run.
pub struct Net {
    isa: Isa,
    steps: Vec<Step>,
    /// stored values (weights, settings) by value number
    consts: Vec<Option<Tensor>>,
    n_values: usize,
    inputs: Vec<Port>,
    outputs: Vec<Port>,
}

struct Port {
    name: String,
    id: usize,
    shape: Vec<usize>,
}

struct Step {
    label: String,
    op: Op,
    ins: Vec<Option<usize>>,
    outs: Vec<Option<usize>>,
    /// values not needed after this step
    free: Vec<usize>,
}

struct Stored<'a>(&'a HashMap<String, Const>);

impl ops::Consts for Stored<'_> {
    fn get(&self, name: &str) -> Option<&Const> {
        self.0.get(name)
    }
}

impl Net {
    /// Read `path` and prepare it for inputs of these shapes (one per input of the graph, in its order). The network
    /// is run once on zeros here, so a network that cannot run is refused now, not later.
    pub fn load(path: &Path, shapes: &[&[usize]]) -> Result<Net, String> {
        let bytes = std::fs::read(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "the file is missing".to_string(),
            _ => format!("could not read the file ({e})"),
        })?;
        Net::from_bytes(&bytes, shapes)
    }

    /// As `load`, from the file's bytes.
    pub fn from_bytes(bytes: &[u8], shapes: &[&[usize]]) -> Result<Net, String> {
        Net::with_isa(bytes, shapes, Isa::best())
    }

    /// As `from_bytes`, with the loops of `isa` (for tests and timing; one this processor lacks is refused).
    pub fn with_isa(bytes: &[u8], shapes: &[&[usize]], isa: Isa) -> Result<Net, String> {
        if !isa.available() {
            return Err(format!("this processor cannot run {isa:?}"));
        }
        let m = onnx::Model::parse(bytes)?;
        let opset = m.opset();
        let mut ids: HashMap<String, usize> = HashMap::new();
        let id_of = |name: &str, ids: &mut HashMap<String, usize>| -> usize {
            let n = ids.len();
            *ids.entry(name.to_string()).or_insert(n)
        };
        let mut stored: HashMap<String, Const> = HashMap::new();
        for t in &m.initializers {
            stored.insert(
                t.name.clone(),
                match &t.data {
                    onnx::Data::F32(d) => Const::F32(Tensor::new(t.dims.clone(), d.clone())),
                    onnx::Data::I64(d) => Const::I64(d.clone()),
                },
            );
        }
        // the inputs that are not stored values, with the shapes asked for
        let real: Vec<&onnx::ValueInfo> = m.inputs.iter().filter(|v| !stored.contains_key(&v.name)).collect();
        if real.len() != shapes.len() {
            return Err(format!("the network has {} inputs, not {}", real.len(), shapes.len()));
        }
        let mut inputs = vec![];
        for (v, &shape) in real.iter().zip(shapes) {
            if v.elem != onnx::FLOAT && v.elem != 0 {
                return Err(format!("its input {:?} is not float numbers", v.name));
            }
            let fits = v.dims.len() == shape.len() && v.dims.iter().zip(shape).all(|(d, s)| d.is_none_or(|d| d == *s));
            if !fits {
                let dims: Vec<String> = v.dims.iter().map(|d| d.map_or("?".to_string(), |d| d.to_string())).collect();
                return Err(format!("its input {:?} has the shape [{}], which {shape:?} does not fit", v.name, dims.join(", ")));
            }
            inputs.push(Port { name: v.name.clone(), id: id_of(&v.name, &mut ids), shape: shape.to_vec() });
        }
        let mut known: std::collections::HashSet<String> = real.iter().map(|v| v.name.clone()).collect();
        known.extend(stored.keys().cloned());
        let mut steps = vec![];
        for (i, node) in m.nodes.iter().enumerate() {
            let label = if node.name.is_empty() { format!("{} (step {})", node.op, i + 1) } else { format!("{} ({})", node.op, node.name) };
            if !(node.domain.is_empty() || node.domain == "ai.onnx") {
                return Err(format!("the network uses the operator {} from the set {:?}, which this program cannot run", node.op, node.domain));
            }
            for name in node.inputs.iter().filter(|s| !s.is_empty()) {
                if !known.contains(name) {
                    return Err(format!("{label}: its input {name:?} is made nowhere before it (the file is damaged)"));
                }
            }
            let planned = ops::plan(node, opset, &Stored(&stored)).map_err(|e| if e.starts_with("the network uses") { e } else { format!("{label}: {e}") })?;
            match planned {
                Planned::Value(v) => {
                    let name = node.outputs.first().cloned().unwrap_or_default();
                    known.insert(name.clone());
                    stored.insert(name, v);
                }
                Planned::Step(op) => {
                    let ins = node.inputs.iter().map(|s| (!s.is_empty()).then(|| id_of(s, &mut ids))).collect();
                    let outs = node.outputs.iter().map(|s| (!s.is_empty()).then(|| id_of(s, &mut ids))).collect();
                    known.extend(node.outputs.iter().filter(|s| !s.is_empty()).cloned());
                    steps.push(Step { label, op, ins, outs, free: vec![] });
                }
            }
        }
        let mut outputs = vec![];
        for v in &m.outputs {
            if !known.contains(&v.name) {
                return Err(format!("its output {:?} is made nowhere (the file is damaged)", v.name));
            }
            outputs.push(Port { name: v.name.clone(), id: id_of(&v.name, &mut ids), shape: vec![] });
        }
        // a Conv whose output only the Relu right after it reads does that ReLU as it writes its output (a pass less)
        let mut i = 0;
        while i + 1 < steps.len() {
            let out = steps[i].outs.first().copied().flatten();
            let fuse = matches!(steps[i].op, Op::Conv(_))
                && matches!(steps[i + 1].op, Op::Unary(Unary::Relu))
                && out.is_some()
                && steps[i].outs.len() == 1
                && steps[i + 1].ins.first().copied().flatten() == out
                && steps.iter().map(|s| s.ins.iter().filter(|x| **x == out).count()).sum::<usize>() == 1
                && !outputs.iter().any(|o| Some(o.id) == out);
            if fuse {
                let relu = steps.remove(i + 1);
                if let Op::Conv(c) = &mut steps[i].op {
                    c.relu = true;
                }
                steps[i].outs = relu.outs;
                steps[i].label = format!("{} with {}", steps[i].label, relu.label);
            }
            i += 1;
        }
        // the stored values the steps read while running (weights and settings taken into the steps when they were
        // planned are not kept twice); whole numbers cannot be read as data
        let name_of: HashMap<usize, &String> = ids.iter().map(|(n, &id)| (id, n)).collect();
        let mut consts: Vec<Option<Tensor>> = vec![None; ids.len()];
        for s in &steps {
            for (pos, id) in s.ins.iter().enumerate() {
                let Some(id) = *id else { continue };
                if !reads(&s.op, pos) {
                    continue;
                }
                match name_of.get(&id).and_then(|n| stored.get(*n)) {
                    Some(Const::F32(t)) => consts[id] = Some(t.clone()),
                    Some(Const::I64(_)) => return Err(format!("{}: its input {} is whole numbers, which it cannot take", s.label, pos + 1)),
                    None => {}
                }
            }
        }
        for o in &outputs {
            match name_of.get(&o.id).and_then(|n| stored.get(*n)) {
                Some(Const::F32(t)) => consts[o.id] = Some(t.clone()),
                Some(Const::I64(_)) => return Err(format!("its output {:?} is whole numbers, which is not supported", o.name)),
                None => {}
            }
        }
        // each value is let go after the last step that reads it
        let mut last: HashMap<usize, usize> = HashMap::new();
        for (si, s) in steps.iter().enumerate() {
            for id in s.ins.iter().flatten() {
                last.insert(*id, si);
            }
        }
        for (id, si) in last {
            if consts[id].is_none() && !outputs.iter().any(|o| o.id == id) {
                steps[si].free.push(id);
            }
        }
        let mut net = Net { isa, steps, consts, n_values: ids.len(), inputs, outputs };
        // one run on zeros: a network that cannot run is refused here; it gives the outputs' shapes
        let zeros: Vec<Vec<f32>> = net.inputs.iter().map(|p| vec![0f32; p.shape.iter().product()]).collect();
        let refs: Vec<&[f32]> = zeros.iter().map(|z| z.as_slice()).collect();
        let shapes = net.run_shaped(&refs)?.into_iter().map(|t| t.shape).collect::<Vec<_>>();
        for (o, s) in net.outputs.iter_mut().zip(shapes) {
            o.shape = s;
        }
        Ok(net)
    }

    /// Run the network: one slice of numbers per input (row-major, the shapes given at load). -> each output's
    /// numbers, in the graph's order.
    pub fn run(&self, inputs: &[&[f32]]) -> Result<Vec<Vec<f32>>, String> {
        Ok(self.run_shaped(inputs)?.into_iter().map(|t| t.data).collect())
    }

    fn run_shaped(&self, inputs: &[&[f32]]) -> Result<Vec<Tensor>, String> {
        if inputs.len() != self.inputs.len() {
            return Err(format!("the network takes {} inputs, not {}", self.inputs.len(), inputs.len()));
        }
        let mut vals: Vec<Option<Tensor>> = vec![None; self.n_values];
        for (p, x) in self.inputs.iter().zip(inputs) {
            let n: usize = p.shape.iter().product();
            if x.len() != n {
                return Err(format!("its input {:?} takes {n} numbers, not {}", p.name, x.len()));
            }
            vals[p.id] = Some(Tensor::new(p.shape.clone(), x.to_vec()));
        }
        for s in &self.steps {
            let outs = {
                let ins: Vec<Option<&Tensor>> = s.ins.iter().map(|id| id.and_then(|id| self.consts[id].as_ref().or(vals[id].as_ref()))).collect();
                ops::run(&s.op, &ins, s.outs.len(), self.isa).map_err(|e| format!("{}: {e}", s.label))?
            };
            for (slot, t) in s.outs.iter().zip(outs) {
                if let Some(id) = slot {
                    vals[*id] = Some(t);
                }
            }
            for id in &s.free {
                vals[*id] = None;
            }
        }
        self.outputs
            .iter()
            .map(|o| self.consts[o.id].clone().or_else(|| vals[o.id].take()).ok_or_else(|| format!("its output {:?} was not made", o.name)))
            .collect()
    }

    /// The inputs' names and shapes.
    pub fn inputs(&self) -> Vec<(&str, &[usize])> {
        self.inputs.iter().map(|p| (p.name.as_str(), p.shape.as_slice())).collect()
    }

    /// The outputs' names and shapes.
    pub fn outputs(&self) -> Vec<(&str, &[usize])> {
        self.outputs.iter().map(|p| (p.name.as_str(), p.shape.as_slice())).collect()
    }

    /// The loops it runs with.
    pub fn isa(&self) -> Isa {
        self.isa
    }
}

/// Whether the step reads its input `pos` while running (the rest were taken in when it was planned: weights, pads,
/// axes, shapes).
fn reads(op: &Op, pos: usize) -> bool {
    match op {
        Op::Binary(_) => pos < 2,
        Op::Concat { .. } => true,
        Op::Gemm(g) => pos == 0 || (pos == 1 && g.b.is_none()) || pos == 2,
        Op::Lstm(_) => matches!(pos, 0 | 5 | 6),
        _ => pos == 0,
    }
}

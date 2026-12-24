//! Reading an .onnx file: it is a protobuf message (ModelProto). Only what running the graph needs is kept: the
//! operator sets, the graph's inputs and outputs, its nodes with their attributes, and the stored tensors (names,
//! shapes, numbers). Everything is read with bounds checks: a damaged file is an error, never a panic.

/// One protobuf field as it was on the wire.
enum Wire<'a> {
    Varint(u64),
    Fixed64(u64),
    Bytes(&'a [u8]),
    Fixed32(u32),
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

const DAMAGED: &str = "the file is damaged (it is not a whole ONNX network)";

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Reader<'a> {
        Reader { buf, pos: 0 }
    }

    fn varint(&mut self) -> Result<u64, String> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let Some(&b) = self.buf.get(self.pos) else { return Err(DAMAGED.into()) };
            self.pos += 1;
            v |= ((b & 0x7f) as u64) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(DAMAGED.into())
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.pos.checked_add(n).ok_or(DAMAGED)?;
        let s = self.buf.get(self.pos..end).ok_or(DAMAGED)?;
        self.pos = end;
        Ok(s)
    }

    /// The next field: (number, value), or None at the end.
    fn next(&mut self) -> Result<Option<(u64, Wire<'a>)>, String> {
        if self.pos >= self.buf.len() {
            return Ok(None);
        }
        let key = self.varint()?;
        let field = key >> 3;
        let w = match key & 7 {
            0 => Wire::Varint(self.varint()?),
            1 => Wire::Fixed64(u64::from_le_bytes(self.take(8)?.try_into().map_err(|_| DAMAGED)?)),
            2 => {
                let n = usize::try_from(self.varint()?).map_err(|_| DAMAGED)?;
                Wire::Bytes(self.take(n)?)
            }
            5 => Wire::Fixed32(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| DAMAGED)?)),
            _ => return Err(DAMAGED.into()), // (3 and 4: groups, which ONNX never writes)
        };
        if field == 0 {
            return Err(DAMAGED.into());
        }
        Ok(Some((field, w)))
    }
}

fn text(w: &Wire) -> Result<String, String> {
    match w {
        Wire::Bytes(b) => Ok(String::from_utf8_lossy(b).into_owned()),
        _ => Err(DAMAGED.into()),
    }
}

fn int(w: &Wire) -> Result<i64, String> {
    match w {
        Wire::Varint(v) => Ok(*v as i64),
        _ => Err(DAMAGED.into()),
    }
}

/// A repeated int64 / int32 field: packed (one length-delimited run of varints) or one value per field.
fn push_ints(w: &Wire, out: &mut Vec<i64>) -> Result<(), String> {
    match w {
        Wire::Varint(v) => out.push(*v as i64),
        Wire::Bytes(b) => {
            let mut r = Reader::new(b);
            while r.pos < b.len() {
                out.push(r.varint()? as i64);
            }
        }
        _ => return Err(DAMAGED.into()),
    }
    Ok(())
}

/// A repeated float field: packed or one value per field.
fn push_floats(w: &Wire, out: &mut Vec<f32>) -> Result<(), String> {
    match w {
        Wire::Fixed32(v) => out.push(f32::from_bits(*v)),
        Wire::Bytes(b) => {
            if b.len() % 4 != 0 {
                return Err(DAMAGED.into());
            }
            out.extend(b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])));
        }
        _ => return Err(DAMAGED.into()),
    }
    Ok(())
}

/// A repeated double field: packed or one value per field.
fn push_doubles(w: &Wire, out: &mut Vec<f64>) -> Result<(), String> {
    match w {
        Wire::Fixed64(v) => out.push(f64::from_bits(*v)),
        Wire::Bytes(b) => {
            if b.len() % 8 != 0 {
                return Err(DAMAGED.into());
            }
            out.extend(b.chunks_exact(8).map(|c| f64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]])));
        }
        _ => return Err(DAMAGED.into()),
    }
    Ok(())
}

/// TensorProto's element types that a network here may hold.
pub const FLOAT: i64 = 1;
pub const INT32: i64 = 6;
pub const INT64: i64 = 7;
pub const DOUBLE: i64 = 11;

/// The numbers of a stored tensor.
#[derive(Clone, Debug)]
pub enum Data {
    F32(Vec<f32>),
    I64(Vec<i64>),
}

/// A stored tensor (an initializer, or a Constant's value).
#[derive(Clone, Debug)]
pub struct TensorProto {
    pub name: String,
    pub dims: Vec<usize>,
    pub data: Data,
}

impl TensorProto {
    fn parse(buf: &[u8]) -> Result<TensorProto, String> {
        let mut r = Reader::new(buf);
        let (mut name, mut dims, mut dtype) = (String::new(), Vec::<i64>::new(), 0i64);
        let (mut raw, mut floats, mut ints, mut doubles, mut ints32) = (None, vec![], vec![], vec![], vec![]);
        let mut external = false;
        while let Some((f, w)) = r.next()? {
            match f {
                1 => push_ints(&w, &mut dims)?,
                2 => dtype = int(&w)?,
                4 => push_floats(&w, &mut floats)?,
                5 => push_ints(&w, &mut ints32)?,
                7 => push_ints(&w, &mut ints)?,
                8 => name = text(&w)?,
                9 => {
                    if let Wire::Bytes(b) = w {
                        raw = Some(b);
                    } else {
                        return Err(DAMAGED.into());
                    }
                }
                10 => push_doubles(&w, &mut doubles)?,
                13 => external = true,
                14 => external |= int(&w)? == 1,
                3 => return Err(format!("the stored tensor {name:?} is split in segments, which is not supported")),
                _ => {}
            }
        }
        if external {
            return Err(format!("the numbers of {name:?} are kept outside the file, which is not supported"));
        }
        let dims: Vec<usize> = dims.iter().map(|&d| usize::try_from(d).map_err(|_| DAMAGED.to_string())).collect::<Result<_, _>>()?;
        let n = dims.iter().try_fold(1usize, |a, &d| a.checked_mul(d)).ok_or(DAMAGED)?;
        let data = match dtype {
            FLOAT => {
                let v = match raw {
                    Some(b) => {
                        if b.len() % 4 != 0 {
                            return Err(DAMAGED.into());
                        }
                        b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
                    }
                    None => floats,
                };
                Data::F32(v)
            }
            DOUBLE => {
                let v: Vec<f64> = match raw {
                    Some(b) => {
                        if b.len() % 8 != 0 {
                            return Err(DAMAGED.into());
                        }
                        b.chunks_exact(8).map(|c| f64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]])).collect()
                    }
                    None => doubles,
                };
                Data::F32(v.iter().map(|&x| x as f32).collect())
            }
            INT64 => {
                let v = match raw {
                    Some(b) => {
                        if b.len() % 8 != 0 {
                            return Err(DAMAGED.into());
                        }
                        b.chunks_exact(8).map(|c| i64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]])).collect()
                    }
                    None => ints,
                };
                Data::I64(v)
            }
            INT32 => {
                let v = match raw {
                    Some(b) => {
                        if b.len() % 4 != 0 {
                            return Err(DAMAGED.into());
                        }
                        b.chunks_exact(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]) as i64).collect()
                    }
                    None => ints32.iter().map(|&x| x as i32 as i64).collect(),
                };
                Data::I64(v)
            }
            t => return Err(format!("the stored tensor {name:?} holds numbers of type {t} (ONNX's numbering), which is not supported")),
        };
        let len = match &data {
            Data::F32(v) => v.len(),
            Data::I64(v) => v.len(),
        };
        if len != n {
            return Err(format!("{DAMAGED}: the stored tensor {name:?} has {len} numbers for the shape {dims:?}"));
        }
        Ok(TensorProto { name, dims, data })
    }
}

/// An attribute's value.
#[derive(Clone, Debug)]
pub enum Attr {
    Float(f32),
    Int(i64),
    Str(String),
    Tensor(TensorProto),
    Floats(Vec<f32>),
    Ints(Vec<i64>),
    Strs(Vec<String>),
    /// a graph, a sparse tensor, a type, or a list of those: kept only to name it in an error
    Other(&'static str),
}

fn parse_attr(buf: &[u8]) -> Result<(String, Attr), String> {
    let mut r = Reader::new(buf);
    let mut name = String::new();
    let mut ty = 0i64;
    let (mut f, mut i, mut s, mut t, mut fs, mut is, mut ss) = (None, None, None, None, vec![], vec![], vec![]);
    let mut other = None;
    while let Some((field, w)) = r.next()? {
        match field {
            1 => name = text(&w)?,
            20 => ty = int(&w)?,
            2 => match w {
                Wire::Fixed32(v) => f = Some(f32::from_bits(v)),
                _ => return Err(DAMAGED.into()),
            },
            3 => i = Some(int(&w)?),
            4 => s = Some(text(&w)?),
            5 => match w {
                Wire::Bytes(b) => t = Some(TensorProto::parse(b)?),
                _ => return Err(DAMAGED.into()),
            },
            6 => other = Some("a graph"),
            7 => push_floats(&w, &mut fs)?,
            8 => push_ints(&w, &mut is)?,
            9 => ss.push(text(&w)?),
            10 => other = Some("a list of tensors"),
            11 => other = Some("a list of graphs"),
            14 | 15 => other = Some("a type"),
            21 => other = Some("a reference to a function's attribute"),
            22 | 23 => other = Some("a sparse tensor"),
            _ => {}
        }
    }
    // (the type field says which value is meant; files that leave it out are read by the field that is there)
    let a = match ty {
        1 => Attr::Float(f.unwrap_or(0.0)),
        2 => Attr::Int(i.unwrap_or(0)),
        3 => Attr::Str(s.unwrap_or_default()),
        4 => Attr::Tensor(t.ok_or(DAMAGED)?),
        6 => Attr::Floats(fs),
        7 => Attr::Ints(is),
        8 => Attr::Strs(ss),
        5 => Attr::Other("a graph"),
        9 => Attr::Other("a list of tensors"),
        10 => Attr::Other("a list of graphs"),
        11 | 12 => Attr::Other("a sparse tensor"),
        13 | 14 => Attr::Other("a type"),
        _ => {
            if let Some(o) = other {
                Attr::Other(o)
            } else if let Some(t) = t {
                Attr::Tensor(t)
            } else if let Some(f) = f {
                Attr::Float(f)
            } else if let Some(i) = i {
                Attr::Int(i)
            } else if let Some(s) = s {
                Attr::Str(s)
            } else if !fs.is_empty() {
                Attr::Floats(fs)
            } else if !ss.is_empty() {
                Attr::Strs(ss)
            } else {
                Attr::Ints(is)
            }
        }
    };
    Ok((name, a))
}

/// One step of the graph.
#[derive(Clone, Debug)]
pub struct Node {
    pub op: String,
    pub domain: String,
    pub name: String,
    /// value names; "" for an optional input or output left out
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub attrs: Vec<(String, Attr)>,
}

impl Node {
    fn parse(buf: &[u8]) -> Result<Node, String> {
        let mut r = Reader::new(buf);
        let mut n = Node { op: String::new(), domain: String::new(), name: String::new(), inputs: vec![], outputs: vec![], attrs: vec![] };
        while let Some((f, w)) = r.next()? {
            match f {
                1 => n.inputs.push(text(&w)?),
                2 => n.outputs.push(text(&w)?),
                3 => n.name = text(&w)?,
                4 => n.op = text(&w)?,
                7 => n.domain = text(&w)?,
                5 => match w {
                    Wire::Bytes(b) => n.attrs.push(parse_attr(b)?),
                    _ => return Err(DAMAGED.into()),
                },
                _ => {}
            }
        }
        if n.op.is_empty() {
            return Err(format!("{DAMAGED}: a step without an operator"));
        }
        Ok(n)
    }

    pub fn attr(&self, name: &str) -> Option<&Attr> {
        self.attrs.iter().find(|(n, _)| n == name).map(|(_, a)| a)
    }
}

/// A graph input or output: its name, element type and shape (None for a dimension without a number).
#[derive(Clone, Debug)]
pub struct ValueInfo {
    pub name: String,
    pub elem: i64,
    pub dims: Vec<Option<usize>>,
}

fn parse_value_info(buf: &[u8]) -> Result<ValueInfo, String> {
    let mut v = ValueInfo { name: String::new(), elem: 0, dims: vec![] };
    let mut r = Reader::new(buf);
    while let Some((f, w)) = r.next()? {
        match (f, w) {
            (1, w) => v.name = text(&w)?,
            (2, Wire::Bytes(tp)) => {
                // TypeProto: 1 = tensor_type { 1 = elem_type, 2 = shape { 1 = dim { 1 = dim_value, 2 = dim_param } } }
                let mut r2 = Reader::new(tp);
                while let Some((f2, w2)) = r2.next()? {
                    if let (1, Wire::Bytes(tt)) = (f2, w2) {
                        let mut r3 = Reader::new(tt);
                        while let Some((f3, w3)) = r3.next()? {
                            match (f3, w3) {
                                (1, w3) => v.elem = int(&w3)?,
                                (2, Wire::Bytes(sh)) => {
                                    let mut r4 = Reader::new(sh);
                                    while let Some((f4, w4)) = r4.next()? {
                                        if let (1, Wire::Bytes(dim)) = (f4, w4) {
                                            let mut r5 = Reader::new(dim);
                                            let mut d = None;
                                            while let Some((f5, w5)) = r5.next()? {
                                                if f5 == 1 {
                                                    d = usize::try_from(int(&w5)?).ok();
                                                }
                                            }
                                            v.dims.push(d);
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(v)
}

/// The network: its graph and the operator sets it was written for.
#[derive(Clone, Debug)]
pub struct Model {
    /// (domain, version); "" is the standard ONNX set
    pub opsets: Vec<(String, i64)>,
    pub nodes: Vec<Node>,
    pub initializers: Vec<TensorProto>,
    pub inputs: Vec<ValueInfo>,
    pub outputs: Vec<ValueInfo>,
}

impl Model {
    pub fn parse(buf: &[u8]) -> Result<Model, String> {
        let mut r = Reader::new(buf);
        let mut opsets = vec![];
        let mut graph = None;
        while let Some((f, w)) = r.next()? {
            match (f, w) {
                (7, Wire::Bytes(g)) => graph = Some(g),
                (8, Wire::Bytes(o)) => {
                    let mut r2 = Reader::new(o);
                    let (mut d, mut v) = (String::new(), 0);
                    while let Some((f2, w2)) = r2.next()? {
                        match f2 {
                            1 => d = text(&w2)?,
                            2 => v = int(&w2)?,
                            _ => {}
                        }
                    }
                    opsets.push((d, v));
                }
                (7 | 8, _) => return Err(DAMAGED.into()),
                _ => {}
            }
        }
        let g = graph.ok_or_else(|| format!("{DAMAGED}: no graph"))?;
        let mut m = Model { opsets, nodes: vec![], initializers: vec![], inputs: vec![], outputs: vec![] };
        let mut r = Reader::new(g);
        while let Some((f, w)) = r.next()? {
            let Wire::Bytes(b) = w else {
                if matches!(f, 1 | 5 | 11 | 12 | 15) {
                    return Err(DAMAGED.into());
                }
                continue;
            };
            match f {
                1 => m.nodes.push(Node::parse(b)?),
                5 => m.initializers.push(TensorProto::parse(b)?),
                11 => m.inputs.push(parse_value_info(b)?),
                12 => m.outputs.push(parse_value_info(b)?),
                15 => return Err("the network holds sparse tensors, which are not supported".into()),
                _ => {}
            }
        }
        if m.nodes.is_empty() || m.outputs.is_empty() {
            return Err(format!("{DAMAGED}: the graph is empty"));
        }
        Ok(m)
    }

    /// The standard operator set's version (1 when the file does not say).
    pub fn opset(&self) -> i64 {
        self.opsets.iter().find(|(d, _)| d.is_empty() || d == "ai.onnx").map(|(_, v)| *v).unwrap_or(1)
    }
}

//! GGUF files (version 2 and 3), read in place through a memory map: no weight is copied into the program's own
//! memory, the operating system pages in what a pass touches and can drop it again under pressure.

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use memmap2::Mmap;

use crate::quant::DType;

#[derive(Debug, Clone)]
pub enum Value {
    U8(u8),
    I8(i8),
    U16(u16),
    I16(i16),
    U32(u32),
    I32(i32),
    F32(f32),
    Bool(bool),
    Str(String),
    U64(u64),
    I64(i64),
    F64(f64),
    Arr(Vec<Value>),
}

impl Value {
    pub fn as_i64(&self) -> Option<i64> {
        Some(match *self {
            Value::U8(v) => v as i64,
            Value::I8(v) => v as i64,
            Value::U16(v) => v as i64,
            Value::I16(v) => v as i64,
            Value::U32(v) => v as i64,
            Value::I32(v) => v as i64,
            Value::U64(v) => v as i64,
            Value::I64(v) => v,
            Value::Bool(v) => v as i64,
            Value::F32(v) => v as i64,
            Value::F64(v) => v as i64,
            _ => return None,
        })
    }
    pub fn as_f64(&self) -> Option<f64> {
        Some(match *self {
            Value::F32(v) => v as f64,
            Value::F64(v) => v,
            _ => return self.as_i64().map(|v| v as f64),
        })
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
}

/// One tensor of the file: where its bytes are and what they hold. `dims` are in GGUF order (dims[0] is the
/// innermost, the length of a row).
#[derive(Debug, Clone)]
pub struct TensorInfo {
    pub name: String,
    pub dtype: DType,
    pub dims: Vec<usize>,
    pub offset: usize, // from the start of the file
    pub nbytes: usize,
}

impl TensorInfo {
    pub fn numel(&self) -> usize {
        self.dims.iter().product()
    }
}

pub struct Gguf {
    pub path: PathBuf,
    pub map: Arc<Mmap>,
    pub meta: HashMap<String, Value>,
    pub tensors: Vec<TensorInfo>,
    pub index: HashMap<String, usize>,
    pub version: u32,
}

struct Reader<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Reader<'a> {
    fn need(&self, n: usize) -> Result<(), String> {
        if self.p + n > self.b.len() { Err("GGUF file ends too early".into()) } else { Ok(()) }
    }
    fn u8(&mut self) -> Result<u8, String> {
        self.need(1)?;
        let v = self.b[self.p];
        self.p += 1;
        Ok(v)
    }
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], String> {
        self.need(N)?;
        let mut a = [0u8; N];
        a.copy_from_slice(&self.b[self.p..self.p + N]);
        self.p += N;
        Ok(a)
    }
    fn u16(&mut self) -> Result<u16, String> { Ok(u16::from_le_bytes(self.bytes()?)) }
    fn u32(&mut self) -> Result<u32, String> { Ok(u32::from_le_bytes(self.bytes()?)) }
    fn u64(&mut self) -> Result<u64, String> { Ok(u64::from_le_bytes(self.bytes()?)) }
    fn str(&mut self, v1: bool) -> Result<String, String> {
        let n = if v1 { self.u32()? as usize } else { self.u64()? as usize };
        self.need(n)?;
        let s = String::from_utf8_lossy(&self.b[self.p..self.p + n]).into_owned();
        self.p += n;
        Ok(s)
    }
    fn value(&mut self, t: u32, v1: bool) -> Result<Value, String> {
        Ok(match t {
            0 => Value::U8(self.u8()?),
            1 => Value::I8(self.u8()? as i8),
            2 => Value::U16(self.u16()?),
            3 => Value::I16(self.u16()? as i16),
            4 => Value::U32(self.u32()?),
            5 => Value::I32(self.u32()? as i32),
            6 => Value::F32(f32::from_bits(self.u32()?)),
            7 => Value::Bool(self.u8()? != 0),
            8 => Value::Str(self.str(v1)?),
            9 => {
                let et = self.u32()?;
                let n = if v1 { self.u32()? as usize } else { self.u64()? as usize };
                let mut v = Vec::with_capacity(n.min(1 << 20));
                for _ in 0..n {
                    v.push(self.value(et, v1)?);
                }
                Value::Arr(v)
            }
            10 => Value::U64(self.u64()?),
            11 => Value::I64(self.u64()? as i64),
            12 => Value::F64(f64::from_bits(self.u64()?)),
            _ => return Err(format!("unknown GGUF value type {t}")),
        })
    }
}

impl Gguf {
    pub fn open(path: &Path) -> Result<Arc<Gguf>, String> {
        let f = File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        let map = unsafe { Mmap::map(&f) }.map_err(|e| format!("cannot map {}: {e}", path.display()))?;
        let b: &[u8] = &map;
        let mut r = Reader { b, p: 0 };
        if r.bytes::<4>()? != *b"GGUF" {
            return Err(format!("{} is not a GGUF file", path.display()));
        }
        let version = r.u32()?;
        if !(1..=3).contains(&version) {
            return Err(format!("GGUF version {version} is not supported"));
        }
        let v1 = version == 1;
        let n_tensors = if v1 { r.u32()? as usize } else { r.u64()? as usize };
        let n_kv = if v1 { r.u32()? as usize } else { r.u64()? as usize };
        let mut meta = HashMap::new();
        for _ in 0..n_kv {
            let k = r.str(v1)?;
            let t = r.u32()?;
            let v = r.value(t, v1)?;
            meta.insert(k, v);
        }
        let mut infos = Vec::with_capacity(n_tensors);
        for _ in 0..n_tensors {
            let name = r.str(v1)?;
            let nd = r.u32()? as usize;
            let mut dims = Vec::with_capacity(nd);
            for _ in 0..nd {
                dims.push(if v1 { r.u32()? as usize } else { r.u64()? as usize });
            }
            let t = r.u32()?;
            let off = r.u64()? as usize;
            infos.push((name, dims, t, off));
        }
        let align = meta.get("general.alignment").and_then(|v| v.as_i64()).unwrap_or(32) as usize;
        let data_start = r.p.div_ceil(align) * align;
        let mut tensors = Vec::with_capacity(n_tensors);
        let mut index = HashMap::new();
        for (name, dims, t, off) in infos {
            let dtype = DType::from_ggml(t).ok_or_else(|| format!("tensor {name}: unsupported type {t}"))?;
            let numel: usize = dims.iter().product();
            let nbytes = dtype.row_bytes(numel);
            let offset = data_start + off;
            if offset + nbytes > b.len() {
                return Err(format!("tensor {name} runs past the end of the file"));
            }
            index.insert(name.clone(), tensors.len());
            tensors.push(TensorInfo { name, dtype, dims, offset, nbytes });
        }
        Ok(Arc::new(Gguf { path: path.to_path_buf(), map: Arc::new(map), meta, tensors, index, version }))
    }

    pub fn arch(&self) -> &str {
        self.meta.get("general.architecture").and_then(|v| v.as_str()).unwrap_or("")
    }
    pub fn get(&self, k: &str) -> Option<&Value> {
        self.meta.get(k)
    }
    pub fn u(&self, k: &str) -> Option<usize> {
        self.get(k).and_then(|v| v.as_i64()).map(|v| v as usize)
    }
    pub fn u_or(&self, k: &str, d: usize) -> usize {
        self.u(k).unwrap_or(d)
    }
    pub fn f(&self, k: &str) -> Option<f64> {
        self.get(k).and_then(|v| v.as_f64())
    }
    pub fn f_or(&self, k: &str, d: f64) -> f64 {
        self.f(k).unwrap_or(d)
    }
    pub fn b_or(&self, k: &str, d: bool) -> bool {
        match self.get(k) {
            Some(Value::Bool(b)) => *b,
            Some(v) => v.as_i64().map(|x| x != 0).unwrap_or(d),
            None => d,
        }
    }
    pub fn s(&self, k: &str) -> Option<&str> {
        self.get(k).and_then(|v| v.as_str())
    }
    pub fn strs(&self, k: &str) -> Vec<String> {
        match self.get(k) {
            Some(Value::Arr(a)) => a.iter().map(|v| v.as_str().unwrap_or("").to_string()).collect(),
            _ => vec![],
        }
    }
    pub fn ints(&self, k: &str) -> Vec<i64> {
        match self.get(k) {
            Some(Value::Arr(a)) => a.iter().filter_map(|v| v.as_i64()).collect(),
            _ => vec![],
        }
    }
    pub fn floats(&self, k: &str) -> Vec<f64> {
        match self.get(k) {
            Some(Value::Arr(a)) => a.iter().filter_map(|v| v.as_f64()).collect(),
            _ => vec![],
        }
    }
    pub fn info(&self, name: &str) -> Option<&TensorInfo> {
        self.index.get(name).map(|&i| &self.tensors[i])
    }
    pub fn has(&self, name: &str) -> bool {
        self.index.contains_key(name)
    }
    pub fn bytes(&self, t: &TensorInfo) -> &[u8] {
        &self.map[t.offset..t.offset + t.nbytes]
    }
    /// A tensor as a 2-D weight: rows = product of the outer dims, cols = dims[0].
    pub fn weight(self: &Arc<Self>, name: &str) -> Result<crate::tensor::Weight, String> {
        let t = self.info(name).ok_or_else(|| format!("{}: tensor {name} is missing", self.path.display()))?;
        // (a 1x1 convolution may keep its kernel size of 1 as the innermost dimension: skipped)
        let cols = t.dims.iter().copied().find(|&d| d > 1).unwrap_or(1);
        let rows = t.numel() / cols.max(1);
        Ok(crate::tensor::Weight::mapped(self.clone(), t.offset, t.nbytes, t.dtype, rows, cols, name))
    }
    /// A tensor seen as rows x cols (e.g. a 1x1 convolution [cout, cin, 1, 1] as cout x cin).
    pub fn weight_as(self: &Arc<Self>, name: &str, rows: usize, cols: usize) -> Result<crate::tensor::Weight, String> {
        let t = self.info(name).ok_or_else(|| format!("{}: tensor {name} is missing", self.path.display()))?;
        if t.numel() != rows * cols || (t.dtype.is_quantized() && cols % t.dtype.block().0 != 0) {
            return Err(format!("{name}: {:?} cannot be seen as {rows} x {cols}", t.dims));
        }
        Ok(crate::tensor::Weight::mapped(self.clone(), t.offset, t.nbytes, t.dtype, rows, cols, name))
    }
    pub fn weight_opt(self: &Arc<Self>, name: &str) -> Option<crate::tensor::Weight> {
        if self.has(name) { self.weight(name).ok() } else { None }
    }
    /// The tensor's values as f32 (any type), for small tensors such as norms and biases.
    pub fn f32s(&self, name: &str) -> Result<Vec<f32>, String> {
        let t = self.info(name).ok_or_else(|| format!("{}: tensor {name} is missing", self.path.display()))?;
        let mut out = vec![0f32; t.numel()];
        crate::quant::dequantize(t.dtype, self.bytes(t), &mut out);
        Ok(out)
    }
    pub fn f32s_opt(&self, name: &str) -> Option<Vec<f32>> {
        if self.has(name) { self.f32s(name).ok() } else { None }
    }
}

//! Writing GGUF files: requantizing a model (any family) with a type per tensor, chosen by name patterns.
//!
//!   SamehASR quantize -i model-f16.gguf -o model-q4.gguf --type q4_k [--rule 'encoder.pre.*=q8_0' ...]
//!
//! A tensor keeps its type when its rows do not divide into the new type's blocks, when it is 1-D, or when a rule
//! says "keep". The built-in mix "nemotron-q4" keeps the parts the 4-bit file of CrispASR loses accuracy on.

use std::io::{BufWriter, Write};
use std::path::Path;

use crate::gguf::{Gguf, Value};
use crate::quant::{self, DType};

fn w_str(w: &mut impl Write, s: &str) -> std::io::Result<()> {
    w.write_all(&(s.len() as u64).to_le_bytes())?;
    w.write_all(s.as_bytes())
}

fn vtype(v: &Value) -> u32 {
    match v {
        Value::U8(_) => 0,
        Value::I8(_) => 1,
        Value::U16(_) => 2,
        Value::I16(_) => 3,
        Value::U32(_) => 4,
        Value::I32(_) => 5,
        Value::F32(_) => 6,
        Value::Bool(_) => 7,
        Value::Str(_) => 8,
        Value::Arr(_) => 9,
        Value::U64(_) => 10,
        Value::I64(_) => 11,
        Value::F64(_) => 12,
    }
}

fn w_val(w: &mut impl Write, v: &Value) -> std::io::Result<()> {
    match v {
        Value::U8(x) => w.write_all(&[*x]),
        Value::I8(x) => w.write_all(&[*x as u8]),
        Value::U16(x) => w.write_all(&x.to_le_bytes()),
        Value::I16(x) => w.write_all(&x.to_le_bytes()),
        Value::U32(x) => w.write_all(&x.to_le_bytes()),
        Value::I32(x) => w.write_all(&x.to_le_bytes()),
        Value::F32(x) => w.write_all(&x.to_le_bytes()),
        Value::Bool(x) => w.write_all(&[*x as u8]),
        Value::Str(s) => w_str(w, s),
        Value::U64(x) => w.write_all(&x.to_le_bytes()),
        Value::I64(x) => w.write_all(&x.to_le_bytes()),
        Value::F64(x) => w.write_all(&x.to_le_bytes()),
        Value::Arr(a) => {
            let et = a.first().map(vtype).unwrap_or(4);
            w.write_all(&et.to_le_bytes())?;
            w.write_all(&(a.len() as u64).to_le_bytes())?;
            for x in a {
                w_val(w, x)?;
            }
            Ok(())
        }
    }
}

/// glob with '*' only
pub fn glob(pat: &str, s: &str) -> bool {
    let parts: Vec<&str> = pat.split('*').collect();
    if parts.len() == 1 {
        return pat == s;
    }
    let mut pos = 0;
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty() {
            continue;
        }
        if i == 0 {
            if !s.starts_with(p) {
                return false;
            }
            pos = p.len();
        } else if i == parts.len() - 1 {
            return s.len() >= pos + p.len() && s.ends_with(p);
        } else {
            match s[pos..].find(p) {
                Some(f) => pos += f + p.len(),
                None => return false,
            }
        }
    }
    true
}

/// (pattern, type or None for keep)
pub type Rules = Vec<(String, Option<DType>)>;

pub fn builtin_mix(name: &str) -> Option<(DType, Rules)> {
    match name {
        // Nemotron / FastConformer streaming: 4-bit for the big encoder matrices; the pre-encode (CrispASR's 4-bit
        // file diverges there first), the convolution's pointwise layers and the position matrices in 8-bit;
        // the decoder, joint, prompt network and embeddings as they are
        "nemotron-q4" => Some((DType::Q4_K, vec![
            ("encoder.pre.*".into(), Some(DType::Q8_0)),
            ("*.conv.pw1.weight".into(), Some(DType::Q8_0)),
            ("*.conv.pw2.weight".into(), Some(DType::Q8_0)),
            ("*.attn.pos.weight".into(), Some(DType::Q8_0)),
            ("decoder.*".into(), None),
            ("joint.*".into(), None),
            ("prompt_kernel.*".into(), None),
            ("preprocessor.*".into(), None),
            ("*.conv.dw.*".into(), None),
        ])),
        "nemotron-q8" => Some((DType::Q8_0, vec![
            ("decoder.*".into(), None),
            ("joint.*".into(), None),
            ("prompt_kernel.*".into(), None),
            ("preprocessor.*".into(), None),
            ("*.conv.dw.*".into(), None),
        ])),
        _ => None,
    }
}

pub fn quantize_file(src: &Path, dst: &Path, default: DType, rules: &Rules, log: impl Fn(&str)) -> Result<(), String> {
    let g = Gguf::open(src)?;
    // decide types
    let mut plan = vec![];
    for t in &g.tensors {
        let rule = rules.iter().find(|(p, _)| glob(p, &t.name));
        let cols = t.dims.iter().copied().find(|&d| d > 1).unwrap_or(1);
        let numel = t.numel();
        let is_matrix = numel / cols.max(1) > 1 && t.dims.iter().filter(|&&d| d > 1).count() >= 2;
        let want = match rule {
            Some((_, Some(ty))) => *ty,
            Some((_, None)) => t.dtype,
            None if is_matrix && t.dtype != DType::F32 || (is_matrix && numel >= 65536) => default,
            None => t.dtype,
        };
        // rows run along the first dimension longer than 1 (leading 1s are dropped when the type changes)
        let ok = !want.is_quantized() || cols % want.block().0 == 0;
        plan.push(if ok { want } else { t.dtype });
    }
    let align = 32usize;
    let f = std::fs::File::create(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    let mut w = BufWriter::with_capacity(1 << 20, f);
    let io = |e: std::io::Error| e.to_string();
    w.write_all(b"GGUF").map_err(io)?;
    w.write_all(&3u32.to_le_bytes()).map_err(io)?;
    w.write_all(&(g.tensors.len() as u64).to_le_bytes()).map_err(io)?;
    let mut keys: Vec<&String> = g.meta.keys().collect();
    keys.sort();
    w.write_all(&(keys.len() as u64).to_le_bytes()).map_err(io)?;
    for k in &keys {
        let v = &g.meta[*k];
        w_str(&mut w, k).map_err(io)?;
        w.write_all(&vtype(v).to_le_bytes()).map_err(io)?;
        w_val(&mut w, v).map_err(io)?;
    }
    // tensor infos
    let mut off = 0usize;
    let mut offs = vec![];
    for (t, ty) in g.tensors.iter().zip(&plan) {
        w_str(&mut w, &t.name).map_err(io)?;
        let mut dims: Vec<usize> = t.dims.clone();
        if *ty != t.dtype {
            while dims.len() > 1 && dims[0] == 1 {
                dims.remove(0);
            }
        }
        w.write_all(&(dims.len() as u32).to_le_bytes()).map_err(io)?;
        for d in &dims {
            w.write_all(&(*d as u64).to_le_bytes()).map_err(io)?;
        }
        w.write_all(&ty.ggml_id().to_le_bytes()).map_err(io)?;
        w.write_all(&(off as u64).to_le_bytes()).map_err(io)?;
        offs.push(off);
        off += ty.row_bytes(t.numel()).div_ceil(align) * align;
    }
    w.flush().map_err(io)?;
    let pos = w.get_ref().metadata().map(|m| m.len()).unwrap_or(0) as usize;
    let pad = pos.div_ceil(align) * align - pos;
    w.write_all(&vec![0u8; pad]).map_err(io)?;
    let mut changed = 0usize;
    let (mut before, mut after) = (0usize, 0usize);
    for (t, ty) in g.tensors.iter().zip(&plan) {
        let bytes = if *ty == t.dtype {
            g.bytes(t).to_vec()
        } else {
            let mut x = vec![0f32; t.numel()];
            quant::dequantize(t.dtype, g.bytes(t), &mut x);
            let row = t.dims.iter().copied().find(|&d| d > 1).unwrap_or(1);
            let mut out = Vec::with_capacity(ty.row_bytes(t.numel()));
            for r in x.chunks(row) {
                out.extend_from_slice(&quant::quantize(*ty, r));
            }
            changed += 1;
            out
        };
        before += t.nbytes;
        after += bytes.len();
        w.write_all(&bytes).map_err(io)?;
        let padn = bytes.len().div_ceil(align) * align - bytes.len();
        w.write_all(&vec![0u8; padn]).map_err(io)?;
    }
    w.flush().map_err(io)?;
    log(&format!("{} tensors, {} changed; weights {:.1} MB -> {:.1} MB", g.tensors.len(), changed, before as f64 / 1e6, after as f64 / 1e6));
    Ok(())
}

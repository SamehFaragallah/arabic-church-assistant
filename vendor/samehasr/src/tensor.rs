//! A weight matrix: rows x cols (cols = the input length, the innermost GGUF dimension), in any GGUF type,
//! either read in place from a mapped file or held in memory (weights made at load time, such as folded ones).

use std::sync::Arc;

use crate::gguf::Gguf;
use crate::quant::{self, DType};

pub enum Src {
    Mapped(Arc<Gguf>, usize, usize),
    Owned(Vec<u8>),
}

pub struct Weight {
    pub src: Src,
    pub dtype: DType,
    pub rows: usize,
    pub cols: usize,
    pub name: String,
    #[cfg(feature = "gpu")]
    pub gpu: std::sync::OnceLock<crate::gpu::GpuWeight>,
}

impl Weight {
    pub fn mapped(g: Arc<Gguf>, offset: usize, len: usize, dtype: DType, rows: usize, cols: usize, name: &str) -> Weight {
        Weight {
            src: Src::Mapped(g, offset, len),
            dtype,
            rows,
            cols,
            name: name.to_string(),
            #[cfg(feature = "gpu")]
            gpu: Default::default(),
        }
    }
    pub fn owned(bytes: Vec<u8>, dtype: DType, rows: usize, cols: usize, name: &str) -> Weight {
        assert_eq!(bytes.len(), dtype.row_bytes(cols) * rows, "{name}: wrong size");
        Weight {
            src: Src::Owned(bytes),
            dtype,
            rows,
            cols,
            name: name.to_string(),
            #[cfg(feature = "gpu")]
            gpu: Default::default(),
        }
    }
    /// An f32 weight made at load time (rows x cols), kept in memory in `dtype`.
    pub fn from_f32(x: &[f32], rows: usize, cols: usize, dtype: DType, name: &str) -> Weight {
        assert_eq!(x.len(), rows * cols);
        let dtype = if dtype.is_quantized() && cols % dtype.block().0 != 0 { DType::F16 } else { dtype };
        let mut b = Vec::with_capacity(dtype.row_bytes(cols) * rows);
        for r in 0..rows {
            b.extend_from_slice(&quant::quantize(dtype, &x[r * cols..(r + 1) * cols]));
        }
        Weight::owned(b, dtype, rows, cols, name)
    }
    #[inline]
    pub fn bytes(&self) -> &[u8] {
        match &self.src {
            Src::Mapped(g, o, l) => &g.map[*o..*o + *l],
            Src::Owned(v) => v,
        }
    }
    #[inline]
    pub fn row_bytes(&self) -> usize {
        self.dtype.row_bytes(self.cols)
    }
    #[inline]
    pub fn row(&self, r: usize) -> &[u8] {
        let rb = self.row_bytes();
        &self.bytes()[r * rb..(r + 1) * rb]
    }
    pub fn row_f32(&self, r: usize, out: &mut [f32]) {
        quant::dequantize(self.dtype, self.row(r), &mut out[..self.cols]);
    }
    pub fn to_f32(&self) -> Vec<f32> {
        let mut v = vec![0f32; self.rows * self.cols];
        for r in 0..self.rows {
            self.row_f32(r, &mut v[r * self.cols..(r + 1) * self.cols]);
        }
        v
    }
    pub fn nbytes(&self) -> usize {
        self.row_bytes() * self.rows
    }
    /// Lets the system take back this weight's pages (when it is read from the mapped file).
    pub fn drop_pages(&self) {
        if let Some((p, l)) = self.mapped_range() {
            crate::mem::drop_pages(p, l);
        }
    }

    /// The byte range in the mapped file, when mapped (for dropping its pages after use).
    pub fn mapped_range(&self) -> Option<(*const u8, usize)> {
        match &self.src {
            Src::Mapped(g, o, l) => Some((g.map[*o..].as_ptr(), *l)),
            Src::Owned(_) => None,
        }
    }
}

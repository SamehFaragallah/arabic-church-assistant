//! The graphics card through wgpu: Vulkan or DirectX 12 on Windows (NVIDIA, AMD, Intel), Metal on Macs.
//! Weights are uploaded once (8-bit repacked, 4-bit as they are, f16 as it is); a `Pass` records the steps of one
//! encoder run and submits them together; results are read back when the run ends.

pub mod probe;
mod shaders;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use wgpu::util::DeviceExt;

use crate::quant::{self, DType};
use crate::tensor::Weight;

pub struct GpuWeight {
    pub fmt: &'static str,
    pub w: Arc<wgpu::Buffer>,
    pub ws: Option<Arc<wgpu::Buffer>>,
    pub rows: usize,
    pub cols: usize,
}

struct Pipe {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
}

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub name: String,
    pub kind: String,
    pub backend: String,
    pub vram_mb: u64,
    pipes: Mutex<HashMap<String, Arc<Pipe>>>,
    dummy: Arc<wgpu::Buffer>,
    free: Mutex<HashMap<u64, Vec<Arc<wgpu::Buffer>>>>,
    free_uniform: Mutex<HashMap<u64, Vec<wgpu::Buffer>>>,
    free_read: Mutex<HashMap<u64, Vec<wgpu::Buffer>>>,
}

/// An f32 tensor on the card.
#[derive(Clone)]
pub struct GT {
    pub buf: Arc<wgpu::Buffer>,
    pub len: usize,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Params {
    u: [u32; 12],
    f: [f32; 4],
}

impl Params {
    fn new(u: &[u32], f: &[f32]) -> Params {
        let mut p = Params::default();
        p.u[..u.len()].copy_from_slice(u);
        p.f[..f.len()].copy_from_slice(f);
        p
    }
}

enum Cmd {
    Dispatch { pipe: Arc<Pipe>, slot: u32, bufs: Vec<Arc<wgpu::Buffer>>, wg: (u32, u32, u32) },
    Copy { src: Arc<wgpu::Buffer>, so: u64, dst: Arc<wgpu::Buffer>, dof: u64, size: u64 },
}

const SLOT: u64 = 256;

impl Gpu {
    /// The best graphics adapter: a discrete card first, then integrated graphics (when `allow_integrated`).
    pub fn new(allow_integrated: bool) -> Option<Arc<Gpu>> {
        let inst = wgpu::Instance::new({
            let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
            d.backends = wgpu::Backends::PRIMARY;
            d
        });
        let mut ads = pollster::block_on(inst.enumerate_adapters(wgpu::Backends::PRIMARY));
        ads.retain(|a| {
            let i = a.get_info();
            let t = i.device_type;
            // Apple's own graphics share the fast memory of its chips: always worth it; other integrated graphics only
            // when asked for (--device gpu)
            let apple = cfg!(target_os = "macos") && i.name.contains("Apple");
            t == wgpu::DeviceType::DiscreteGpu || (t == wgpu::DeviceType::IntegratedGpu && (allow_integrated || apple))
        });
        // a discrete card first; Vulkan before DirectX 12 (Metal is the only one on a Mac)
        ads.sort_by_key(|a| {
            let i = a.get_info();
            (if i.device_type == wgpu::DeviceType::DiscreteGpu { 0 } else { 1 }, if i.backend == wgpu::Backend::Vulkan { 0 } else { 1 })
        });
        let ad = ads.into_iter().next()?;
        let info = ad.get_info();
        let al = ad.limits();
        let mut limits = wgpu::Limits::default();
        limits.max_storage_buffer_binding_size = al.max_storage_buffer_binding_size;
        limits.max_buffer_size = al.max_buffer_size;
        limits.max_storage_buffers_per_shader_stage = al.max_storage_buffers_per_shader_stage.min(10);
        limits.max_compute_workgroup_storage_size = al.max_compute_workgroup_storage_size.min(16384);
        let desc = wgpu::DeviceDescriptor {
            label: Some("SamehASR"),
            required_features: wgpu::Features::empty(),
            required_limits: limits,
            default_queue: Default::default(),
            experimental_features: Default::default(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: Default::default(),
        };
        let (device, queue) = pollster::block_on(ad.request_device(&desc)).ok()?;
        let dummy = Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dummy"),
            size: 256,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        }));
        Some(Arc::new(Gpu {
            device,
            queue,
            name: info.name.clone(),
            kind: format!("{:?}", info.device_type),
            backend: format!("{:?}", info.backend),
            vram_mb: al.max_buffer_size >> 20,
            pipes: Mutex::new(HashMap::new()),
            dummy,
            free: Mutex::new(HashMap::new()),
            free_uniform: Mutex::new(HashMap::new()),
            free_read: Mutex::new(HashMap::new()),
        }))
    }

    pub fn describe(&self) -> String {
        format!("{} ({}, {})", self.name, self.backend, self.kind)
    }

    fn pipe(&self, name: &str, ro: &[bool]) -> Arc<Pipe> {
        let mut ps = self.pipes.lock().unwrap();
        if let Some(p) = ps.get(name) {
            return p.clone();
        }
        let (kind, fmt) = name.split_once(':').unwrap_or((name, ""));
        let body = match kind {
            "mm_small" => {
                let (f, m) = fmt.split_once('/').unwrap();
                shaders::mm_small(m.parse().unwrap()).replace("WLOAD", shaders::wload(f))
            }
            "mm_tile" => shaders::MM_TILE.replace("WLOAD", shaders::wload(fmt)),
            "gather" => shaders::GATHER.replace("WLOAD", shaders::wload(fmt)),
            "norm" => shaders::NORM.into(),
            "elem" => shaders::ELEM.into(),
            "glu" => shaders::GLU.into(),
            "rope" => shaders::ROPE.into(),
            "attn" => shaders::ATTN.into(),
            "relattn" => shaders::RELATTN.into(),
            "dwconv" => shaders::DWCONV.into(),
            "conv2d" => shaders::CONV2D.into(),
            "flatten" => shaders::FLATTEN.into(),
            "onehot" => shaders::ONEHOT.into(),
            "argmax" => shaders::ARGMAX.into(),
            _ => panic!("no shader {name}"),
        };
        let src = format!("{}{}", shaders::HEADER, body);
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(name), source: wgpu::ShaderSource::Wgsl(src.into()) });
        let mut entries = vec![wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        }];
        for (i, &r) in ro.iter().enumerate() {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: i as u32 + 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: r }, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            });
        }
        let layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(name), entries: &entries });
        let pl = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(name), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(name),
            layout: Some(&pl),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let p = Arc::new(Pipe { pipeline, layout });
        ps.insert(name.to_string(), p.clone());
        p
    }

    /// A buffer of at least `bytes` (reused from earlier runs when one is free).
    fn alloc(&self, bytes: u64) -> Arc<wgpu::Buffer> {
        let size = bytes.max(256).next_power_of_two();
        if let Some(b) = self.free.lock().unwrap().get_mut(&size).and_then(|v| v.pop()) {
            return b;
        }
        Arc::new(self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }))
    }

    fn release(&self, b: Arc<wgpu::Buffer>) {
        if Arc::strong_count(&b) == 1 {
            self.free.lock().unwrap().entry(b.size()).or_default().push(b);
        }
    }

    pub fn tensor(&self, len: usize) -> GT {
        GT { buf: self.alloc((len * 4) as u64), len }
    }

    /// A tensor kept for the model's life (weights' small parts, constants).
    pub fn constant(&self, data: &[f32]) -> GT {
        let b = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &data.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>(),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
        });
        GT { buf: Arc::new(b), len: data.len() }
    }

    pub fn write(&self, t: &GT, data: &[f32]) {
        self.queue.write_buffer(&t.buf, 0, &data.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
    }

    pub fn weight<'w>(&self, w: &'w Weight) -> &'w GpuWeight {
        w.gpu.get_or_init(|| self.upload(w))
    }

    fn upload(&self, w: &Weight) -> GpuWeight {
        let mk = |bytes: Vec<u8>| -> Arc<wgpu::Buffer> {
            let mut bytes = bytes;
            while bytes.len() % 4 != 0 {
                bytes.push(0);
            }
            Arc::new(self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(&w.name), contents: &bytes, usage: wgpu::BufferUsages::STORAGE }))
        };
        match w.dtype {
            DType::F32 => GpuWeight { fmt: "f32", w: mk(w.bytes().to_vec()), ws: None, rows: w.rows, cols: w.cols },
            DType::F16 => GpuWeight { fmt: "f16", w: mk(w.bytes().to_vec()), ws: None, rows: w.rows, cols: w.cols },
            DType::Q4_K => GpuWeight { fmt: "q4k", w: mk(w.bytes().to_vec()), ws: None, rows: w.rows, cols: w.cols },
            DType::Q8_0 => {
                let b = w.bytes();
                let nb = b.len() / 34;
                let mut q = Vec::with_capacity(nb * 32);
                let mut s = Vec::with_capacity(nb * 4);
                for i in 0..nb {
                    s.extend_from_slice(&quant::h2f(b, i * 34).to_le_bytes());
                    q.extend_from_slice(&b[i * 34 + 2..i * 34 + 34]);
                }
                GpuWeight { fmt: "q8", w: mk(q), ws: Some(mk(s)), rows: w.rows, cols: w.cols }
            }
            _ => {
                // other formats go up as f16
                let f = w.to_f32();
                GpuWeight { fmt: "f16", w: mk(quant::quantize(DType::F16, &f)), ws: None, rows: w.rows, cols: w.cols }
            }
        }
    }

    pub fn pass(self: &Arc<Self>) -> Pass {
        Pass { g: self.clone(), params: vec![], cmds: vec![], temps: vec![] }
    }
}

pub struct Pass {
    g: Arc<Gpu>,
    params: Vec<Params>,
    cmds: Vec<Cmd>,
    temps: Vec<Arc<wgpu::Buffer>>,
}

fn groups(n: usize, per: usize) -> (u32, u32, u32) {
    let g = n.div_ceil(per);
    if g <= 65535 { (g as u32, 1, 1) } else { (65535, g.div_ceil(65535) as u32, 1) }
}

impl Pass {
    pub fn gpu(&self) -> &Arc<Gpu> {
        &self.g
    }

    /// A tensor that lives until this pass ends.
    pub fn tmp(&mut self, len: usize) -> GT {
        let t = self.g.tensor(len);
        self.temps.push(t.buf.clone());
        t
    }

    fn dispatch(&mut self, name: &str, ro: &[bool], p: Params, bufs: Vec<Arc<wgpu::Buffer>>, wg: (u32, u32, u32)) {
        let pipe = self.g.pipe(name, ro);
        let slot = self.params.len() as u32;
        self.params.push(p);
        self.cmds.push(Cmd::Dispatch { pipe, slot, bufs, wg });
    }

    pub fn copy(&mut self, src: &GT, so: usize, dst: &GT, dof: usize, n: usize) {
        if n == 0 {
            return;
        }
        self.cmds.push(Cmd::Copy { src: src.buf.clone(), so: (so * 4) as u64, dst: dst.buf.clone(), dof: (dof * 4) as u64, size: (n * 4) as u64 });
    }

    /// y = x * W^T (+ bias): x [m x k] -> [m x n]
    pub fn matmul(&mut self, x: &GT, m: usize, w: &Weight, bias: Option<&GT>) -> GT {
        let gw = self.g.weight(w);
        let (n, k) = (gw.rows, gw.cols);
        let y = self.tmp(m * n);
        let ws = gw.ws.clone().unwrap_or_else(|| self.g.dummy.clone());
        let b = bias.map(|b| b.buf.clone()).unwrap_or_else(|| self.g.dummy.clone());
        let p = Params::new(&[m as u32, n as u32, k as u32, bias.is_some() as u32, 0, 0], &[]);
        let ro = [true, true, true, true, false];
        let bufs = vec![x.buf.clone(), gw.w.clone(), ws, b, y.buf.clone()];
        if m <= 8 {
            let g8 = n.div_ceil(8);
            let wg = if g8 <= 4096 { (g8 as u32, 1, 1) } else { (4096, g8.div_ceil(4096) as u32, 1) };
            self.dispatch(&format!("mm_small:{}/{}", gw.fmt, m), &ro, p, bufs, wg);
        } else {
            self.dispatch(&format!("mm_tile:{}", gw.fmt), &ro, p, bufs, (n.div_ceil(64) as u32, m.div_ceil(64) as u32, 1));
        }
        y
    }

    /// layer norm (rms = false) or RMS norm over rows of `cols`; weight / bias optional.
    #[allow(clippy::too_many_arguments)]
    pub fn norm(&mut self, x: &GT, rows: usize, cols: usize, w: Option<&GT>, b: Option<&GT>, eps: f32, rms: bool) -> GT {
        let y = self.tmp(rows * cols);
        self.norm_into(x, &y, rows, cols, w, b, eps, rms);
        y
    }

    #[allow(clippy::too_many_arguments)]
    pub fn norm_into(&mut self, x: &GT, y: &GT, rows: usize, cols: usize, w: Option<&GT>, b: Option<&GT>, eps: f32, rms: bool) {
        let d = self.g.dummy.clone();
        let p = Params::new(&[rows as u32, cols as u32, w.is_some() as u32, b.is_some() as u32, rms as u32, 0, 0], &[eps]);
        let bufs = vec![x.buf.clone(), w.map(|t| t.buf.clone()).unwrap_or(d.clone()), b.map(|t| t.buf.clone()).unwrap_or(d), y.buf.clone()];
        let wg = if rows <= 32768 { (rows as u32, 1, 1) } else { (32768, rows.div_ceil(32768) as u32, 1) };
        self.dispatch("norm", &[true, true, true, false], p, bufs, wg);
    }

    fn elem(&mut self, op: u32, y: &GT, x: Option<&GT>, n: usize, a: f32) {
        let p = Params::new(&[op, n as u32, 0, 0], &[a]);
        let xb = x.map(|t| t.buf.clone()).unwrap_or_else(|| self.g.dummy.clone());
        self.dispatch("elem", &[true, false], p, vec![xb, y.buf.clone()], groups(n, 256));
    }
    pub fn add_scaled(&mut self, y: &GT, x: &GT, a: f32) {
        self.elem(0, y, Some(x), y.len.min(x.len), a);
    }
    pub fn silu(&mut self, y: &GT) {
        self.elem(1, y, None, y.len, 0.0);
    }
    pub fn relu(&mut self, y: &GT) {
        self.elem(2, y, None, y.len, 0.0);
    }
    pub fn swiglu(&mut self, g: &GT, u: &GT) {
        self.elem(3, g, Some(u), g.len, 0.0);
    }

    pub fn glu(&mut self, x: &GT, rows: usize, c: usize) -> GT {
        let y = self.tmp(rows * c);
        self.dispatch("glu", &[true, false], Params::new(&[rows as u32, c as u32], &[]), vec![x.buf.clone(), y.buf.clone()], groups(rows * c, 256));
        y
    }

    pub fn rope(&mut self, x: &GT, rows: usize, heads: usize, d: usize, pos0: usize, theta: f32) {
        let n = rows * heads * d / 2;
        self.dispatch("rope", &[false], Params::new(&[rows as u32, heads as u32, d as u32, pos0 as u32], &[theta]), vec![x.buf.clone()],
                      (n.div_ceil(64) as u32, 1, 1));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn attention(&mut self, q: &GT, tq: usize, k: &GT, v: &GT, tk: usize, hq: usize, hk: usize, d: usize, scale: f32,
                     causal: Option<usize>) -> GT {
        let y = self.tmp(tq * hq * d);
        let p = Params::new(&[tq as u32, tk as u32, hq as u32, hk as u32, d as u32, causal.is_some() as u32, causal.unwrap_or(0) as u32],
                            &[scale]);
        let n = tq * hq;
        let wg = if n <= 32768 { (n as u32, 1, 1) } else { (32768, n.div_ceil(32768) as u32, 1) };
        self.dispatch("attn", &[true, true, true, false], p, vec![q.buf.clone(), k.buf.clone(), v.buf.clone(), y.buf.clone()], wg);
        y
    }

    #[allow(clippy::too_many_arguments)]
    pub fn relattn(&mut self, q: &GT, t: usize, k: &GT, v: &GT, tk: usize, rel: &GT, bu: &GT, bv: &GT, h: usize, d: usize, chunk: usize,
                   left: usize, off: usize) -> GT {
        let y = self.tmp(t * h * d);
        let p = Params::new(&[t as u32, tk as u32, h as u32, d as u32, chunk as u32, left as u32, off as u32], &[1.0 / (d as f32).sqrt()]);
        self.dispatch("relattn", &[true, true, true, true, true, true, false], p,
                      vec![q.buf.clone(), k.buf.clone(), v.buf.clone(), rel.buf.clone(), bu.buf.clone(), bv.buf.clone(), y.buf.clone()],
                      ((t * h) as u32, 1, 1));
        y
    }

    #[allow(clippy::too_many_arguments)]
    pub fn dwconv(&mut self, x: &GT, t: usize, c: usize, w: &GT, k: usize, b: Option<&GT>, left: &GT, lp: usize, right: usize) -> GT {
        let y = self.tmp(t * c);
        let p = Params::new(&[t as u32, c as u32, k as u32, lp as u32, right as u32, b.is_some() as u32], &[]);
        let bb = b.map(|b| b.buf.clone()).unwrap_or_else(|| self.g.dummy.clone());
        self.dispatch("dwconv", &[true, true, true, true, false], p, vec![x.buf.clone(), left.buf.clone(), w.buf.clone(), bb, y.buf.clone()],
                      groups(t * c, 256));
        y
    }

    /// k x k conv, stride s, channels last; returns (y, to, fo)
    #[allow(clippy::too_many_arguments)]
    pub fn conv2d(&mut self, x: &GT, t: usize, f: usize, cin: usize, w: &GT, b: &GT, cout: usize, k: usize, s: usize, depthwise: bool,
                  pt0: usize, pt1: usize, pf0: usize, pf1: usize) -> (GT, usize, usize) {
        let to = (t + pt0 + pt1 - k) / s + 1;
        let fo = (f + pf0 + pf1 - k) / s + 1;
        let y = self.tmp(to * fo * cout);
        let p = Params::new(&[t as u32, f as u32, cin as u32, cout as u32, k as u32, s as u32, pt0 as u32, pf0 as u32, to as u32, fo as u32,
                              depthwise as u32], &[]);
        self.dispatch("conv2d", &[true, true, true, false], p, vec![x.buf.clone(), w.buf.clone(), b.buf.clone(), y.buf.clone()],
                      groups(to * fo * cout, 256));
        (y, to, fo)
    }

    pub fn flatten(&mut self, x: &GT, t: usize, f: usize, c: usize) -> GT {
        let y = self.tmp(t * f * c);
        self.dispatch("flatten", &[true, false], Params::new(&[t as u32, f as u32, c as u32], &[]), vec![x.buf.clone(), y.buf.clone()],
                      groups(t * f * c, 256));
        y
    }

    pub fn onehot(&mut self, x: &GT, t: usize, d: usize, pid: usize, np: usize) -> GT {
        let y = self.tmp(t * (d + np));
        self.dispatch("onehot", &[true, false], Params::new(&[t as u32, d as u32, pid as u32, np as u32], &[]), vec![x.buf.clone(), y.buf.clone()],
                      groups(t * (d + np), 256));
        y
    }

    /// Rows of an embedding table: ids [n] (u32 values) -> [n x cols]
    pub fn gather(&mut self, w: &Weight, ids: &GT, n: usize) -> GT {
        let gw = self.g.weight(w);
        let y = self.tmp(n * gw.cols);
        let ws = gw.ws.clone().unwrap_or_else(|| self.g.dummy.clone());
        let p = Params::new(&[n as u32, gw.rows as u32, gw.cols as u32], &[]);
        self.dispatch(&format!("gather:{}", gw.fmt), &[true, true, true, false], p, vec![ids.buf.clone(), gw.w.clone(), ws, y.buf.clone()],
                      groups(n * gw.cols, 256));
        y
    }

    /// [index (as bits), probability] of the largest of x[0..n]
    pub fn argmax(&mut self, x: &GT, n: usize) -> GT {
        let y = self.tmp(2);
        self.dispatch("argmax", &[true, false], Params::new(&[n as u32, 0], &[]), vec![x.buf.clone(), y.buf.clone()], (1, 1, 1));
        y
    }

    /// Runs everything recorded; returns the values of `outs`.
    pub fn run(self, outs: &[&GT]) -> Vec<Vec<f32>> {
        let t0 = std::time::Instant::now();
        let n_cmds = self.cmds.len();
        let g = self.g.clone();
        let dev = &g.device;
        let pbuf = (!self.params.is_empty()).then(|| {
            let mut bytes = vec![0u8; self.params.len() * SLOT as usize];
            for (i, p) in self.params.iter().enumerate() {
                let o = i * SLOT as usize;
                for (j, v) in p.u.iter().enumerate() {
                    bytes[o + 4 * j..o + 4 * j + 4].copy_from_slice(&v.to_le_bytes());
                }
                for (j, v) in p.f.iter().enumerate() {
                    bytes[o + 48 + 4 * j..o + 52 + 4 * j].copy_from_slice(&v.to_le_bytes());
                }
            }
            // (uniform buffers reused between runs, by size)
            let size = (bytes.len() as u64).next_power_of_two().max(SLOT);
            let b = g.free_uniform.lock().unwrap().get_mut(&size).and_then(|v| v.pop()).unwrap_or_else(|| {
                dev.create_buffer(&wgpu::BufferDescriptor { label: Some("params"), size, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
            });
            g.queue.write_buffer(&b, 0, &bytes);
            b
        });
        let mut enc = dev.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let mut i = 0;
        while i < self.cmds.len() {
            match &self.cmds[i] {
                Cmd::Copy { src, so, dst, dof, size } => {
                    enc.copy_buffer_to_buffer(src, *so, dst, *dof, Some(*size));
                    i += 1;
                }
                Cmd::Dispatch { .. } => {
                    // bind groups for the run of dispatches, then one compute pass for them
                    let mut bgs = vec![];
                    let mut j = i;
                    while j < self.cmds.len() {
                        let Cmd::Dispatch { pipe, slot, bufs, .. } = &self.cmds[j] else { break };
                        let mut entries = vec![wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: pbuf.as_ref().unwrap(),
                                offset: *slot as u64 * SLOT,
                                size: wgpu::BufferSize::new(64),
                            }),
                        }];
                        for (bi, b) in bufs.iter().enumerate() {
                            entries.push(wgpu::BindGroupEntry { binding: bi as u32 + 1, resource: b.as_entire_binding() });
                        }
                        bgs.push(dev.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &pipe.layout, entries: &entries }));
                        j += 1;
                    }
                    {
                        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: None });
                        for (n, c) in self.cmds[i..j].iter().enumerate() {
                            let Cmd::Dispatch { pipe, wg, .. } = c else { unreachable!() };
                            cp.set_pipeline(&pipe.pipeline);
                            cp.set_bind_group(0, &bgs[n], &[]);
                            cp.dispatch_workgroups(wg.0, wg.1, wg.2);
                        }
                    }
                    i = j;
                }
            }
        }
        // read back
        let mut stages = vec![];
        for o in outs {
            let size = (o.len * 4) as u64;
            let cls = size.max(256).next_power_of_two();
            let st = g.free_read.lock().unwrap().get_mut(&cls).and_then(|v| v.pop()).unwrap_or_else(|| {
                dev.create_buffer(&wgpu::BufferDescriptor { label: None, size: cls, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
            });
            enc.copy_buffer_to_buffer(&o.buf, 0, &st, 0, Some(size));
            stages.push((st, o.len));
        }
        let t1 = std::time::Instant::now();
        g.queue.submit([enc.finish()]);
        let mut res = vec![];
        for (st, _) in &stages {
            st.map_async(wgpu::MapMode::Read, .., |_| {});
        }
        let _ = dev.poll(wgpu::PollType::wait_indefinitely());
        for (st, n) in stages {
            let v = st.get_mapped_range(..).expect("map");
            let f: Vec<f32> = v.chunks_exact(4).take(n).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            drop(v);
            st.unmap();
            res.push(f);
            g.free_read.lock().unwrap().entry(st.size()).or_default().push(st);
        }
        if let Some(b) = pbuf {
            g.free_uniform.lock().unwrap().entry(b.size()).or_default().push(b);
        }
        for b in self.temps {
            g.release(b);
        }
        if std::env::var("SAMEHASR_GPU_TIMES").is_ok() {
            eprintln!("gpu pass: {} commands, recording {:.2} ms, running {:.2} ms", n_cmds, (t1 - t0).as_secs_f64() * 1e3, t1.elapsed().as_secs_f64() * 1e3);
        }
        res
    }
}

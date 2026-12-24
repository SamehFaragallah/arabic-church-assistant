//! WGSL compute shaders. Each starts from a common header with the parameter block; the matrix-product shaders
//! are made per weight format from one template (the `wload` function decodes one weight).

pub const HEADER: &str = r#"
struct P {
  a: u32, b: u32, c: u32, d: u32, e: u32, f: u32, g: u32, h: u32,
  i: u32, j: u32, k: u32, l: u32,
  fa: f32, fb: f32, fc: f32, fd: f32,
};
@group(0) @binding(0) var<uniform> p: P;
"#;

/// Weight decoders. Formats on the card: f32; f16 (pairs in u32); q8 (int8 x4 in u32, scales apart, 32 per scale);
/// q4k (ggml's 144-byte blocks as they are).
pub fn wload(fmt: &str) -> &'static str {
    match fmt {
        "f32" => r#"
fn wload(n: u32, k: u32) -> f32 { return bitcast<f32>(w[n * p.c + k]); }

fn wload4(n: u32, k: u32) -> vec4<f32> {
  let i = n * p.c + k;
  return vec4<f32>(bitcast<f32>(w[i]), bitcast<f32>(w[i + 1u]), bitcast<f32>(w[i + 2u]), bitcast<f32>(w[i + 3u]));
}
"#,
        "f16" => r#"
fn wload(n: u32, k: u32) -> f32 {
  let idx = n * p.c + k;
  let v = unpack2x16float(w[idx >> 1u]);
  return select(v.x, v.y, (idx & 1u) == 1u);
}

fn wload4(n: u32, k: u32) -> vec4<f32> {
  let i = (n * p.c + k) >> 1u;
  let a = unpack2x16float(w[i]);
  let b = unpack2x16float(w[i + 1u]);
  return vec4<f32>(a.x, a.y, b.x, b.y);
}
"#,
        "q8" => r#"
fn wload(n: u32, k: u32) -> f32 {
  let idx = n * p.c + k;
  let word = w[idx >> 2u];
  let sh = (idx & 3u) * 8u;
  let q = bitcast<i32>(word << (24u - sh)) >> 24u;
  return f32(q) * ws[idx >> 5u];
}

fn wload4(n: u32, k: u32) -> vec4<f32> {
  let idx = n * p.c + k;
  let word = w[idx >> 2u];
  let q = vec4<f32>(f32(bitcast<i32>(word << 24u) >> 24u), f32(bitcast<i32>(word << 16u) >> 24u),
                    f32(bitcast<i32>(word << 8u) >> 24u), f32(bitcast<i32>(word) >> 24u));
  return q * ws[idx >> 5u];
}
"#,
        "q4k" => r#"
fn sbyte(base: u32, i: u32) -> u32 { return (w[base + 1u + (i >> 2u)] >> ((i & 3u) * 8u)) & 255u; }
fn scale_min(j: u32, base: u32) -> vec2<f32> {
  if (j < 4u) { return vec2<f32>(f32(sbyte(base, j) & 63u), f32(sbyte(base, j + 4u) & 63u)); }
  let a = sbyte(base, j + 4u);
  return vec2<f32>(f32((a & 15u) | ((sbyte(base, j - 4u) >> 6u) << 4u)), f32((a >> 4u) | ((sbyte(base, j) >> 6u) << 4u)));
}
fn wload(n: u32, k: u32) -> f32 {
  let nb = p.c / 256u;
  let blk = n * nb + (k >> 8u);
  let base = blk * 36u;
  let dd = unpack2x16float(w[base]);
  let e = k & 255u;
  let sub = e >> 5u;           // 8 groups of 32
  let pair = sub >> 1u;        // 4 groups of 64 share 32 bytes
  let l = e & 31u;
  let byte = pair * 32u + l;   // byte inside the 128 quant bytes
  let word = w[base + 4u + (byte >> 2u)];
  var q = (word >> ((byte & 3u) * 8u)) & 255u;
  if ((sub & 1u) == 1u) { q = q >> 4u; } else { q = q & 15u; }
  let sm = scale_min(sub, base);
  return dd.x * sm.x * f32(q) - dd.y * sm.y;
}

fn wload4(n: u32, k: u32) -> vec4<f32> {
  let nb = p.c / 256u;
  let base = (n * nb + (k >> 8u)) * 36u;
  let dd = unpack2x16float(w[base]);
  let e = k & 255u;
  let sub = e >> 5u;
  let byte = (sub >> 1u) * 32u + (e & 31u);
  var word = w[base + 4u + (byte >> 2u)];
  if ((sub & 1u) == 1u) { word = word >> 4u; }
  let q = vec4<f32>(f32(word & 15u), f32((word >> 8u) & 15u), f32((word >> 16u) & 15u), f32((word >> 24u) & 15u));
  let sm = scale_min(sub, base);
  return q * (dd.x * sm.x) - vec4<f32>(dd.y * sm.y);
}
"#,
        _ => unreachable!(),
    }
}

/// y[m x n] = x[m x k] * W^T (+ bias); p.a = m, p.b = n, p.c = k, p.d = has bias.
/// Small m (MM rows, set when the shader is made): 8 weight rows per workgroup, 32 threads on each, 4 values a load.
pub const MM_SMALL: &str = r#"
@group(0) @binding(1) var<storage, read> x: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> w: array<u32>;
@group(0) @binding(3) var<storage, read> ws: array<f32>;
@group(0) @binding(4) var<storage, read> bias: array<f32>;
@group(0) @binding(5) var<storage, read_write> y: array<f32>;
var<workgroup> red: array<f32, RED>;
WLOAD
@compute @workgroup_size(256)
fn main(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) t: u32) {
  let row = t >> 5u;
  let lane = t & 31u;
  let n = (wg.x + wg.y * 4096u) * 8u + row;
  let k4 = p.c >> 2u;
  ACC_DECL
  if (n < p.b) {
    for (var q = lane; q < k4; q += 32u) {
      let wv = wload4(n, q * 4u);
      ACC_STEP
    }
  }
  ACC_STORE
  workgroupBarrier();
  if (lane < MMU && n < p.b) {
    var v = 0.0;
    for (var i = 0u; i < 32u; i++) { v += red[(row * MMU + lane) * 32u + i]; }
    if (p.d == 1u) { v += bias[n]; }
    y[lane * p.b + n] = v;
  }
}
"#;

/// Tiled: 64 x 64 output tiles, 256 threads, 4 x 4 each, k in steps of 16; tiles kept k-major in shared memory.
pub const MM_TILE: &str = r#"
@group(0) @binding(1) var<storage, read> x: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> w: array<u32>;
@group(0) @binding(3) var<storage, read> ws: array<f32>;
@group(0) @binding(4) var<storage, read> bias: array<f32>;
@group(0) @binding(5) var<storage, read_write> y: array<f32>;
// (single numbers, not vec4s: each is written by a thread of its own, and a write to one component of a vector may
// write all of it (WGSL's memory model). Apple's graphics do, and lost three numbers in four: 24 Dec 2026)
var<workgroup> xs: array<f32, 1024>;  // [16 k][64 m]
var<workgroup> wt: array<f32, 1024>;  // [16 k][64 n]
WLOAD
@compute @workgroup_size(16, 16)
fn main(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>) {
  let m0 = wg.y * 64u;
  let n0 = wg.x * 64u;
  let tx = lid.x;
  let ty = lid.y;
  let tid = ty * 16u + tx;
  // loading: each thread takes one row (0..63) and 4 consecutive k (0, 4, 8, 12)
  let lr = tid >> 2u;
  let lk = (tid & 3u) * 4u;
  var c0 = vec4<f32>(0.0);
  var c1 = vec4<f32>(0.0);
  var c2 = vec4<f32>(0.0);
  var c3 = vec4<f32>(0.0);
  let k4 = p.c >> 2u;
  for (var k0 = 0u; k0 < p.c; k0 += 16u) {
    let mm = m0 + lr;
    var xv = vec4<f32>(0.0);
    if (mm < p.a && k0 + lk < p.c) { xv = x[mm * k4 + ((k0 + lk) >> 2u)]; }
    let nn = n0 + lr;
    var wv = vec4<f32>(0.0);
    if (nn < p.b && k0 + lk < p.c) { wv = wload4(nn, k0 + lk); }
    // scatter to k-major: element (row lr, k lk+e) -> [k][row]
    for (var e = 0u; e < 4u; e++) {
      xs[(lk + e) * 64u + lr] = xv[e];
      wt[(lk + e) * 64u + lr] = wv[e];
    }
    workgroupBarrier();
    for (var kk = 0u; kk < 16u; kk++) {
      let ai = kk * 64u + ty * 4u;
      let bi = kk * 64u + tx * 4u;
      let a = vec4<f32>(xs[ai], xs[ai + 1u], xs[ai + 2u], xs[ai + 3u]);
      let b = vec4<f32>(wt[bi], wt[bi + 1u], wt[bi + 2u], wt[bi + 3u]);
      c0 += a.x * b;
      c1 += a.y * b;
      c2 += a.z * b;
      c3 += a.w * b;
    }
    workgroupBarrier();
  }
  var bb = vec4<f32>(0.0);
  let nb = n0 + tx * 4u;
  if (p.d == 1u) {
    for (var j = 0u; j < 4u; j++) { if (nb + j < p.b) { bb[j] = bias[nb + j]; } }
  }
  let rows = array<vec4<f32>, 4>(c0 + bb, c1 + bb, c2 + bb, c3 + bb);
  for (var i = 0u; i < 4u; i++) {
    let mm = m0 + ty * 4u + i;
    if (mm >= p.a) { continue; }
    let r = rows[i];
    for (var j = 0u; j < 4u; j++) {
      if (nb + j < p.b) { y[mm * p.b + nb + j] = r[j]; }
    }
  }
}
"#;

/// The small-m shader for MM rows (1..8): accumulators as named variables (no indexed private arrays).
pub fn mm_small(mm: usize) -> String {
    let decl: String = (0..mm).map(|i| format!("  var a{i} = 0.0;\n")).collect();
    let step: String = (0..mm).map(|i| format!("      a{i} += dot(wv, x[{i}u * k4 + q]);\n")).collect();
    let store: String = (0..mm).map(|i| format!("  red[(row * MMU + {i}u) * 32u + lane] = a{i};\n")).collect();
    MM_SMALL.replace("ACC_DECL", &decl).replace("ACC_STEP", &step).replace("ACC_STORE", &store)
        .replace("MMU", &format!("{mm}u")).replace("RED", &format!("{}", 8 * mm * 32))
}

/// Layer norm / RMS norm per row: p.a rows, p.b cols, p.c = has weight, p.d = has bias, p.e = rms (1) or layer (0),
/// p.f = input offset, p.g = output offset, p.fa = eps. One workgroup per row.
pub const NORM: &str = r#"
@group(0) @binding(1) var<storage, read> x: array<f32>;
@group(0) @binding(2) var<storage, read> nw: array<f32>;
@group(0) @binding(3) var<storage, read> nb: array<f32>;
@group(0) @binding(4) var<storage, read_write> y: array<f32>;
var<workgroup> red: array<f32, 256>;
@compute @workgroup_size(256)
fn main(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) t: u32) {
  let r = wg.x + wg.y * 32768u;
  if (r >= p.a) { return; }
  let cols = p.b;
  let xo = p.f + r * cols;
  var s = 0.0;
  if (p.e == 0u) {
    for (var i = t; i < cols; i += 256u) { s += x[xo + i]; }
  }
  red[t] = s;
  workgroupBarrier();
  for (var st = 128u; st > 0u; st >>= 1u) {
    if (t < st) { red[t] += red[t + st]; }
    workgroupBarrier();
  }
  let mean = red[0] / f32(cols);
  workgroupBarrier();
  var v = 0.0;
  for (var i = t; i < cols; i += 256u) { let d = x[xo + i] - mean; v += d * d; }
  red[t] = v;
  workgroupBarrier();
  for (var st = 128u; st > 0u; st >>= 1u) {
    if (t < st) { red[t] += red[t + st]; }
    workgroupBarrier();
  }
  let inv = 1.0 / sqrt(red[0] / f32(cols) + p.fa);
  for (var i = t; i < cols; i += 256u) {
    var o = (x[xo + i] - mean) * inv;
    if (p.c == 1u) { o *= nw[i]; }
    if (p.d == 1u) { o += nb[i]; }
    y[p.g + r * cols + i] = o;
  }
}
"#;

/// Element-wise: p.a = op, p.b = count, p.fa = scale.
/// op 0: y += fa * x; 1: y = silu(y); 2: y = relu(y); 3: y = silu(y) * x (swiglu); 4: y = x (copy); 5: y *= fa
pub const ELEM: &str = r#"
@group(0) @binding(1) var<storage, read> x: array<f32>;
@group(0) @binding(2) var<storage, read_write> y: array<f32>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let i = gid.x + gid.y * 65535u * 256u;
  if (i >= p.b) { return; }
  let o = p.c + i;
  let xi = p.d + i;
  switch p.a {
    case 0u: { y[o] += p.fa * x[xi]; }
    case 1u: { let v = y[o]; y[o] = v / (1.0 + exp(-v)); }
    case 2u: { y[o] = max(y[o], 0.0); }
    case 3u: { let v = y[o]; y[o] = v / (1.0 + exp(-v)) * x[xi]; }
    case 4u: { y[o] = x[xi]; }
    case 5u: { y[o] *= p.fa; }
    default: {}
  }
}
"#;

/// GLU: x [rows x 2c] -> y [rows x c]; p.a = rows, p.b = c.
pub const GLU: &str = r#"
@group(0) @binding(1) var<storage, read> x: array<f32>;
@group(0) @binding(2) var<storage, read_write> y: array<f32>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let i = gid.x + gid.y * 65535u * 256u;
  if (i >= p.a * p.b) { return; }
  let r = i / p.b;
  let c = i % p.b;
  let a = x[r * 2u * p.b + c];
  let b = x[r * 2u * p.b + p.b + c];
  y[i] = a / (1.0 + exp(-b));
}
"#;

/// Rotary embedding (rotate half) in place on [rows x heads*d]: p.a rows, p.b heads, p.c d, p.d pos0, p.fa theta.
pub const ROPE: &str = r#"
@group(0) @binding(1) var<storage, read_write> x: array<f32>;
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let half = p.c / 2u;
  let i = gid.x;
  if (i >= p.a * p.b * half) { return; }
  let r = i / (p.b * half);
  let rem = i % (p.b * half);
  let h = rem / half;
  let e = rem % half;
  let inv = 1.0 / pow(p.fa, 2.0 * f32(e) / f32(p.c));
  let ang = f32(p.d + r) * inv;
  let cs = cos(ang);
  let sn = sin(ang);
  let base = (r * p.b + h) * p.c;
  let x1 = x[base + e];
  let x2 = x[base + e + half];
  x[base + e] = x1 * cs - x2 * sn;
  x[base + e + half] = x2 * cs + x1 * sn;
}
"#;

/// Attention: q [tq x hq*d], k, v [tk x hk*d]; p.a tq, p.b tk, p.c hq, p.d hk, p.e d, p.f causal (1) with offset
/// p.g, p.fa scale. One workgroup per (query, head); up to 2048 keys.
pub const ATTN: &str = r#"
@group(0) @binding(1) var<storage, read> q: array<f32>;
@group(0) @binding(2) var<storage, read> k: array<f32>;
@group(0) @binding(3) var<storage, read> v: array<f32>;
@group(0) @binding(4) var<storage, read_write> y: array<f32>;
var<workgroup> sc: array<f32, 2048>;
var<workgroup> red: array<f32, 64>;
@compute @workgroup_size(64)
fn main(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) t: u32) {
  let idx = wg.x + wg.y * 32768u;
  if (idx >= p.a * p.c) { return; }
  let i = idx / p.c;
  let h = idx % p.c;
  let kh = h / (p.c / p.d);
  let d = p.e;
  var n = p.b;
  if (p.f == 1u) { n = min(p.g + i + 1u, p.b); }
  let qo = (i * p.c + h) * d;
  var mx = -3.0e38;
  for (var j = t; j < n; j += 64u) {
    let ko = (j * p.d + kh) * d;
    var s = 0.0;
    for (var e = 0u; e < d; e++) { s += q[qo + e] * k[ko + e]; }
    s *= p.fa;
    sc[j] = s;
    mx = max(mx, s);
  }
  red[t] = mx;
  workgroupBarrier();
  for (var st = 32u; st > 0u; st >>= 1u) {
    if (t < st) { red[t] = max(red[t], red[t + st]); }
    workgroupBarrier();
  }
  let m = red[0];
  workgroupBarrier();
  var sum = 0.0;
  for (var j = t; j < n; j += 64u) { let e = exp(sc[j] - m); sc[j] = e; sum += e; }
  red[t] = sum;
  workgroupBarrier();
  for (var st = 32u; st > 0u; st >>= 1u) {
    if (t < st) { red[t] += red[t + st]; }
    workgroupBarrier();
  }
  let inv = 1.0 / red[0];
  for (var e = t; e < d; e += 64u) {
    var o = 0.0;
    for (var j = 0u; j < n; j++) { o += sc[j] * v[(j * p.d + kh) * d + e]; }
    y[qo + e] = o * inv;
  }
}
"#;

/// Transformer-XL attention with the chunked mask (Nemotron): q [t x h*d], k/v [tk x h*d] (cache + chunk),
/// rel [rows x h*d] (position keys from distance -off), bu/bv [h*d]; p.a t, p.b tk, p.c h, p.d d, p.e chunk frames,
/// p.f left frames, p.g off, p.fa scale.
pub const RELATTN: &str = r#"
@group(0) @binding(1) var<storage, read> q: array<f32>;
@group(0) @binding(2) var<storage, read> k: array<f32>;
@group(0) @binding(3) var<storage, read> v: array<f32>;
@group(0) @binding(4) var<storage, read> rel: array<f32>;
@group(0) @binding(5) var<storage, read> bu: array<f32>;
@group(0) @binding(6) var<storage, read> bv: array<f32>;
@group(0) @binding(7) var<storage, read_write> y: array<f32>;
var<workgroup> sc: array<f32, 1024>;
var<workgroup> red: array<f32, 64>;
@compute @workgroup_size(64)
fn main(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) t: u32) {
  let idx = wg.x;
  if (idx >= p.a * p.c) { return; }
  let i = idx / p.c;
  let h = idx % p.c;
  let d = p.d;
  let hd = p.c * d;
  let cache = p.b - p.a;
  let ch = i / p.e;
  let hi = min(cache + (ch + 1u) * p.e, p.b);
  var lo = 0u;
  if (cache + ch * p.e > p.f) { lo = cache + ch * p.e - p.f; }
  let pos = cache + i;
  let qo = i * hd + h * d;
  var mx = -3.0e38;
  for (var j = lo + t; j < hi; j += 64u) {
    let r = u32(i32(pos) - i32(j) + i32(p.g));
    var s = 0.0;
    for (var e = 0u; e < d; e++) {
      let qe = q[qo + e];
      s += (qe + bu[h * d + e]) * k[j * hd + h * d + e] + (qe + bv[h * d + e]) * rel[r * hd + h * d + e];
    }
    s *= p.fa;
    sc[j - lo] = s;
    mx = max(mx, s);
  }
  red[t] = mx;
  workgroupBarrier();
  for (var st = 32u; st > 0u; st >>= 1u) {
    if (t < st) { red[t] = max(red[t], red[t + st]); }
    workgroupBarrier();
  }
  let m = red[0];
  workgroupBarrier();
  var sum = 0.0;
  for (var j = lo + t; j < hi; j += 64u) { let e = exp(sc[j - lo] - m); sc[j - lo] = e; sum += e; }
  red[t] = sum;
  workgroupBarrier();
  for (var st = 32u; st > 0u; st >>= 1u) {
    if (t < st) { red[t] += red[t + st]; }
    workgroupBarrier();
  }
  let inv = 1.0 / red[0];
  for (var e = t; e < d; e += 64u) {
    var o = 0.0;
    for (var j = lo; j < hi; j++) { o += sc[j - lo] * v[j * hd + h * d + e]; }
    y[qo + e] = o * inv;
  }
}
"#;

/// Depthwise conv over time: x [t x c] with `left` [lp x c] before it, w [c x k] (+ bias), right = zero frames after.
/// p.a t, p.b c, p.c k, p.d lp, p.e right, p.f has bias.
pub const DWCONV: &str = r#"
@group(0) @binding(1) var<storage, read> x: array<f32>;
@group(0) @binding(2) var<storage, read> left: array<f32>;
@group(0) @binding(3) var<storage, read> w: array<f32>;
@group(0) @binding(4) var<storage, read> b: array<f32>;
@group(0) @binding(5) var<storage, read_write> y: array<f32>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let id = gid.x + gid.y * 65535u * 256u;
  if (id >= p.a * p.b) { return; }
  let i = id / p.b;
  let c = id % p.b;
  let start = i32(p.d) - (i32(p.c) - 1 - i32(p.e));
  var acc = 0.0;
  if (p.f == 1u) { acc = b[c]; }
  for (var j = 0u; j < p.c; j++) {
    let pp = i32(i) + start + i32(j);
    if (pp < 0) { continue; }
    let pu = u32(pp);
    var v = 0.0;
    if (pu < p.d) { v = left[pu * p.b + c]; } else if (pu < p.d + p.a) { v = x[(pu - p.d) * p.b + c]; } else { continue; }
    acc += w[c * p.c + j] * v;
  }
  y[id] = acc;
}
"#;

/// k x k convolution, stride s, channels last: x [t x f x cin] -> y [to x fo x cout]; w [cout x cin/g x k x k];
/// groups 1 (cin = 1) or depthwise. p.a t, p.b f, p.c cin, p.d cout, p.e k, p.f stride, p.g pt0, p.h pf0,
/// p.i to, p.j fo, p.k depthwise.
pub const CONV2D: &str = r#"
@group(0) @binding(1) var<storage, read> x: array<f32>;
@group(0) @binding(2) var<storage, read> w: array<f32>;
@group(0) @binding(3) var<storage, read> b: array<f32>;
@group(0) @binding(4) var<storage, read_write> y: array<f32>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let id = gid.x + gid.y * 65535u * 256u;
  if (id >= p.i * p.j * p.d) { return; }
  let co = id % p.d;
  let of = (id / p.d) % p.j;
  let ot = id / (p.d * p.j);
  var acc = b[co];
  for (var kt = 0u; kt < p.e; kt++) {
    let it = i32(ot * p.f + kt) - i32(p.g);
    if (it < 0 || it >= i32(p.a)) { continue; }
    for (var kf = 0u; kf < p.e; kf++) {
      let iff = i32(of * p.f + kf) - i32(p.h);
      if (iff < 0 || iff >= i32(p.b)) { continue; }
      let base = (u32(it) * p.b + u32(iff)) * p.c;
      if (p.k == 1u) {
        acc += w[(co * p.e + kt) * p.e + kf] * x[base + co];
      } else {
        for (var ci = 0u; ci < p.c; ci++) {
          acc += w[((co * p.c + ci) * p.e + kt) * p.e + kf] * x[base + ci];
        }
      }
    }
  }
  y[id] = acc;
}
"#;

/// [t x f x c] -> [t x (c*f)] (feature = c*f + f), p.a t, p.b f, p.c c.
pub const FLATTEN: &str = r#"
@group(0) @binding(1) var<storage, read> x: array<f32>;
@group(0) @binding(2) var<storage, read_write> y: array<f32>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let id = gid.x + gid.y * 65535u * 256u;
  if (id >= p.a * p.b * p.c) { return; }
  let c = id % p.c;
  let f = (id / p.c) % p.b;
  let t = id / (p.c * p.b);
  y[t * p.c * p.b + c * p.b + f] = x[id];
}
"#;

/// Rows of x [t x d] copied into y [t x (d + np)] with a one-hot at column d + p.c: p.a t, p.b d, p.c pid, p.d np.
pub const ONEHOT: &str = r#"
@group(0) @binding(1) var<storage, read> x: array<f32>;
@group(0) @binding(2) var<storage, read_write> y: array<f32>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let w = p.b + p.d;
  let id = gid.x + gid.y * 65535u * 256u;
  if (id >= p.a * w) { return; }
  let t = id / w;
  let c = id % w;
  if (c < p.b) { y[id] = x[t * p.b + c]; } else { y[id] = select(0.0, 1.0, c - p.b == p.c); }
}
"#;

/// Gathers embedding rows: ids [n] -> y [n x d] (f16 or q4k or q8 via wload); p.c = d (row length), p.a = n.
pub const GATHER: &str = r#"
@group(0) @binding(1) var<storage, read> ids: array<u32>;
@group(0) @binding(2) var<storage, read> w: array<u32>;
@group(0) @binding(3) var<storage, read> ws: array<f32>;
@group(0) @binding(4) var<storage, read_write> y: array<f32>;
WLOAD
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let id = gid.x;
  if (id >= p.a * p.c) { return; }
  let r = id / p.c;
  let k = id % p.c;
  y[id] = wload(ids[r], k);
}
"#;

/// argmax and probability of a row of logits (one workgroup): out[0] = index (as f32 bits), out[1] = p.
pub const ARGMAX: &str = r#"
@group(0) @binding(1) var<storage, read> x: array<f32>;
@group(0) @binding(2) var<storage, read_write> y: array<f32>;
var<workgroup> rv: array<f32, 256>;
var<workgroup> ri: array<u32, 256>;
@compute @workgroup_size(256)
fn main(@builtin(local_invocation_index) t: u32) {
  let n = p.a;
  var bv = -3.0e38;
  var bi = 0u;
  for (var i = t; i < n; i += 256u) { let v = x[p.b + i]; if (v > bv) { bv = v; bi = i; } }
  rv[t] = bv;
  ri[t] = bi;
  workgroupBarrier();
  for (var st = 128u; st > 0u; st >>= 1u) {
    if (t < st) {
      if (rv[t + st] > rv[t] || (rv[t + st] == rv[t] && ri[t + st] < ri[t])) { rv[t] = rv[t + st]; ri[t] = ri[t + st]; }
    }
    workgroupBarrier();
  }
  let m = rv[0];
  let mi = ri[0];
  workgroupBarrier();
  var s = 0.0;
  for (var i = t; i < n; i += 256u) { s += exp(x[p.b + i] - m); }
  rv[t] = s;
  workgroupBarrier();
  for (var st = 128u; st > 0u; st >>= 1u) {
    if (t < st) { rv[t] += rv[t + st]; }
    workgroupBarrier();
  }
  if (t == 0u) {
    y[0] = bitcast<f32>(mi);
    y[1] = 1.0 / rv[0];
  }
}
"#;

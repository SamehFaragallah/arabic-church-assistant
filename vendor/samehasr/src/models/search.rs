//! Small pieces both beam searches use.

/// In place: logits to log-probabilities.
pub fn log_softmax(row: &mut [f32]) {
    let mx = row.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    if !mx.is_finite() {
        return;
    }
    let s: f32 = row.iter().map(|v| (v - mx).exp()).sum();
    let l = mx + s.ln();
    for v in row.iter_mut() {
        *v -= l;
    }
}

/// log(sum(exp(row))), with the vector exponent (`tmp` is scratch).
pub fn log_sum_exp(row: &[f32], tmp: &mut Vec<f32>) -> f32 {
    let mx = row.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    if !mx.is_finite() {
        return mx;
    }
    tmp.clear();
    tmp.extend(row.iter().map(|v| v - mx));
    crate::cpu::simd::exp_inplace(tmp);
    mx + tmp.iter().sum::<f32>().ln()
}

/// The k largest entries (index, value), largest first, leaving out `skip`.
pub fn top_k(row: &[f32], k: usize, skip: Option<usize>) -> Vec<(u32, f32)> {
    let mut best: Vec<(u32, f32)> = Vec::with_capacity(k + 1);
    let mut floor = f32::NEG_INFINITY;
    for (i, &v) in row.iter().enumerate() {
        if v <= floor || Some(i) == skip {
            continue;
        }
        let pos = best.iter().position(|b| v > b.1).unwrap_or(best.len());
        best.insert(pos, (i as u32, v));
        if best.len() > k {
            best.pop();
        }
        if best.len() == k {
            floor = best[k - 1].1;
        }
    }
    best
}

/// log(exp(a) + exp(b))
pub fn log_add(a: f32, b: f32) -> f32 {
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    if lo == f32::NEG_INFINITY {
        return hi;
    }
    hi + (lo - hi).exp().ln_1p()
}

/// A rolling fingerprint of a token sequence.
pub fn hash_push(h: u64, t: u32) -> u64 {
    (h ^ (t as u64 + 1)).wrapping_mul(0x100000001b3).rotate_left(5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top() {
        let r = [0.1, 3.0, -1.0, 2.0, 5.0];
        assert_eq!(top_k(&r, 2, None), vec![(4, 5.0), (1, 3.0)]);
        assert_eq!(top_k(&r, 2, Some(4)), vec![(1, 3.0), (3, 2.0)]);
        assert!((log_add(0.0, 0.0) - 2f32.ln()).abs() < 1e-6);
    }
}

struct Globals {
    transform: mat4x4<f32>,
    scale: f32,
}

@group(0) @binding(0) var<uniform> globals: Globals;

// (our change) A line's thickness in whole points of the screen, as a browser draws it: rounded down, never under one. Left
// as it was, a line of 1 px at 125, 150 or 175 % was 1.25, 1.5 or 1.75 points: soft, and heavier than the old page's.
fn whole(w: f32) -> f32 {
    return select(0.0, max(1.0, floor(w + 0.01)), w > 0.0);
}
// (our change) What a box of `scale` points at `pos` is moved and made larger by to lie on whole points; one of 1 px or less
// is a line: always as thick as `whole` says, never one point here and two there.
fn snapped(pos: vec2<f32>, scale: vec2<f32>, unit: vec2<f32>) -> vec4<f32> {
    let at = round(pos + vec2(0.001, 0.001));
    let size = round(pos + scale + vec2(0.001, 0.001)) - at;
    let line = vec2(whole(scale.x), whole(scale.y));
    let thin = unit <= vec2(1.001, 1.001);
    return vec4(at - pos, select(size, line, thin) - scale);
}

fn rounded_box_sdf(p: vec2<f32>, size: vec2<f32>, corners: vec4<f32>) -> f32 {
    var box_half = select(corners.yz, corners.xw, p.x > 0.0);
    var corner = select(box_half.y, box_half.x, p.y > 0.0);
    var q = abs(p) - size + corner;
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2(0.0))) - corner;
}

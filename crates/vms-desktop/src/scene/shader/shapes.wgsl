// Outlines and lines, softened over a pixel of the size `px`.

fn box2(p: vec2<f32>, h: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - h + r;
    return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
}
fn cover(d: f32, px: f32) -> f32 { return clamp(d / px + 0.5, 0.0, 1.0); }
fn line(d: f32, half: f32, px: f32) -> f32 { return clamp((half - abs(d)) / px + 0.5, 0.0, 1.0) * min(1.0, 2.0 * half / px + 0.25); }

fn stripe(x: f32, center: f32, half: f32, px: f32) -> f32 {
    return clamp((half - abs(x - center)) / px + 0.5, 0.0, 1.0) * min(1.0, 2.0 * half / px);
}
/// Coverage of marks of width 2*half repeated every `period`.
fn repeated(x: f32, period: f32, half: f32, px: f32) -> f32 {
    let d = abs(fract(x / period + 0.5) - 0.5) * period;
    return mix(clamp((half - d) / px + 0.5, 0.0, 1.0), 2.0 * half / period, clamp(px / period * 1.5 - 0.3, 0.0, 1.0)) * min(1.0, 2.0 * half / px);
}

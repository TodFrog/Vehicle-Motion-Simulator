// ---------------------------------------------------------------- noise

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}
fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}
fn fbm(p: vec2<f32>) -> f32 {
    var q = p;
    var sum = 0.0;
    var a = 0.5;
    for (var k = 0; k < 5; k++) {
        sum += a * noise(q);
        q = mat2x2(1.6, 1.2, -1.2, 1.6) * q + 7.3;
        a *= 0.5;
    }
    return sum;
}

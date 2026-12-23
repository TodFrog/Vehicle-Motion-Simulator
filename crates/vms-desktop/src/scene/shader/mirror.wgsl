// Vehicles mirrored in a wet or icy road.

/// Turns a direction of the world into the frame of a vehicle with this heading (cosine, sine).
fn turned(d: vec2<f32>, heading: vec2<f32>) -> vec2<f32> {
    return vec2(d.x * heading.x + d.y * heading.y, -d.x * heading.y + d.y * heading.x);
}
/// Place on the ground in the frame of a vehicle, which is given like `Globals.car`.
fn beside_vehicle(q: vec2<f32>, vehicle: vec4<f32>) -> vec2<f32> { return turned(q - vehicle.xy, vehicle.zw); }

/// Soft hit of a ray with a box in the frame of a vehicle standing on the road.
fn box_hit(p: vec3<f32>, r: vec3<f32>, low: vec3<f32>, high: vec3<f32>) -> f32 {
    let i = 1.0 / (r + vec3(1e-5));
    let a = (low - p) * i;
    let b = (high - p) * i;
    let near = max(max(min(a.x, b.x), min(a.y, b.y)), min(a.z, b.z));
    let far = min(min(max(a.x, b.x), max(a.y, b.y)), max(a.z, b.z));
    if far <= max(near, 0.0) { return 0.0; }
    // Rounded in plan, like a body
    let m = p + r * 0.5 * (max(near, 0.0) + far) - 0.5 * (low + high);
    let inside = -box2(m.xy, 0.5 * (high - low).xy, 0.7);
    return smoothstep(0.0, 0.35, inside) * exp(-max(near, 0.0) * 0.25);
}

/// Darkens the mirrored sky where a vehicle stands in the way.
fn mirrored(c: vec3<f32>, s: Surface, p: vec3<f32>, n: vec3<f32>, v: vec3<f32>) -> vec3<f32> {
    if s.coat <= 0.02 { return c; }
    let r = reflect(-v, n);
    if r.z <= 0.0 { return c; }
    let q = vec3(beside_vehicle(p.xy, g.car), max(p.z, 0.0));
    let t = vec3(turned(r.xy, g.car.zw), r.z);
    let a = g.lower;
    let b = g.upper;
    var hit = max(box_hit(q, t, vec3(a.x, -a.z, 0.22), vec3(a.y, a.z, a.w)), box_hit(q, t, vec3(b.x, -b.z, 0.5), vec3(b.y, b.z, b.w)));
    for (var k = 0; k < 4; k++) {
        let e = g.extent[k];
        if e.x <= 0.0 { continue; }
        let o = g.other[k];
        let u = vec3(beside_vehicle(p.xy, o), 0.0);
        let m = vec3(turned(r.xy, o.zw), r.z);
        hit = max(hit, box_hit(u, m, vec3(-e.x, -e.y, 0.22), vec3(e.x, e.y, 0.62 * e.z)));
    }
    let f = (0.045 + 0.955 * pow(1.0 - clamp(dot(n, v), 0.0, 1.0), 5.0)) * s.coat;
    return mix(c, c * (1.0 - f) * 0.62 + g.paint.rgb * 0.22 * f, hit * mix(1.0, 0.45, s.rough));
}

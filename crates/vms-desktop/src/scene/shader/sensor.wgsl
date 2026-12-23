// ---------------------------------------------------------------- sensor

struct Beam { @builtin(position) clip: vec4<f32>, @location(0) at: vec3<f32> }
const FAN = 64u;

/// Area in front of the sensor on the ground, then a dot at its origin.
@vertex fn vs_sensor(@builtin(vertex_index) index: u32) -> Beam {
    let o = g.sensor;
    var b: Beam;
    if index < FAN * 3u {
        let k = index % 3u;
        let part = (f32(index / 3u) + f32(k == 2u)) / f32(FAN) * 2.0 - 1.0;
        let r = select(o.w, 0.0, k == 0u);
        let a = g.sweep.x + part * g.sweep.y;
        b.at = vec3(r, part, 0.0);
        b.clip = g.view_proj * vec4(o.xy + vec2(cos(a), sin(a)) * r, g.sweep.z, 1.0);
        return b;
    }
    var corner = array<vec2<f32>, 6>(vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
    let c = corner[index - FAN * 3u];
    let size = 0.007 * distance(o.xyz, g.eye.xyz) * length(g.up.xyz) / 0.24;
    b.at = vec3(c, 1.0);
    b.clip = g.view_proj * vec4(o.xyz + (normalize(g.right.xyz) * c.x + normalize(g.up.xyz) * c.y) * size, 1.0);
    // In front of the body that surrounds the sensor
    b.clip.z = b.clip.w * 0.999;
    return b;
}
@fragment fn fs_sensor(b: Beam) -> Output {
    let r = b.at.x;
    let part = b.at.y;
    let pr = max(fwidth(r), 1e-4);
    let pa = max(fwidth(part), 1e-5);
    if b.at.z > 0.5 {
        let d = length(b.at.xy);
        let a = smoothstep(1.0, 0.8, d);
        return Output(vec4(mix(vec3(0.0, 0.75, 0.62), vec3(1.0), smoothstep(0.55, 0.40, d)) * a, a));
    }
    let limit = max(smoothstep(2.0 * pr, pr, g.sensor.w - r), smoothstep(2.5 * pa, pa, 1.0 - abs(part)) * f32(g.sweep.y < 3.14));
    let ring = repeated(r, 10.0, 0.04, pr) * step(5.0, r);
    let a = clamp(max(0.15, max(0.85 * limit, 0.45 * ring)), 0.0, 1.0);
    return Output(vec4(vec3(0.0, 0.72, 0.60) * a, a));
}

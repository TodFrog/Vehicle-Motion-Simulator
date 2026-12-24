// Sky with clouds and hills, and the light that comes from it.

const SNOW = vec3(0.77, 0.82, 0.89);
/// Snow on the surroundings: only where both sides of the road have it.
fn snowy() -> f32 { return min(g.weather.cover[0].y, g.weather.cover[1].y); }

fn sky_color(d: vec3<f32>) -> vec3<f32> {
    let h = max(d.z, 0.0);
    var c = mix(vec3(0.60, 0.76, 0.93), vec3(0.13, 0.31, 0.66), 1.0 - exp(-h * 3.6));
    c = mix(c, vec3(0.80, 0.87, 0.93), exp(-h * 16.0) * 0.75);
    c = mix(c, mix(vec3(0.70, 0.73, 0.76), vec3(0.47, 0.51, 0.56), smoothstep(0.0, 0.8, h)), g.weather.overcast);
    return c + (1.0 - g.weather.overcast) * vec3(1.0, 0.86, 0.62) * pow(max(dot(d, g.sun.xyz), 0.0), 24.0) * 0.16;
}

fn sky(d: vec3<f32>) -> vec3<f32> {
    var c = sky_color(d);
    if d.z > 0.0 {
        let q = d.xy / (d.z + 0.10);
        let cover = fbm(q * vec2(0.75, 1.25) + 3.7);
        let body = smoothstep(0.50, 0.78, cover);
        let lit = fbm(q * vec2(0.75, 1.25) + 3.7 + g.sun.xy * 0.12);
        let tone = mix(vec3(1.0, 0.99, 0.97), vec3(0.70, 0.76, 0.84), clamp((lit - 0.45) * 1.8, 0.0, 1.0));
        c = mix(c, tone * mix(1.0, 0.72, g.weather.overcast), body * mix(0.85, 0.5, g.weather.overcast) * smoothstep(0.02, 0.14, d.z));
    }
    // Two wooded ridges, sampled on the unit circle so they close seamlessly.
    let a = normalize(d.xy + vec2(1e-5, 0.0));
    let e = d.z / max(length(d.xy), 1e-4);
    let px = fwidth(e) + 1e-5;
    let far = 0.052 + 0.115 * fbm(a * 3.1 + 11.0) + 0.012 * fbm(a * 21.0);
    let near = 0.018 + 0.085 * fbm(a * 4.6 + 27.0) + 0.012 * fbm(a * 46.0);
    if e > max(far, near) + px { return c; }
    // Two side projections blended by heading keep the slopes free of streaks and seams.
    let tex = mix(fbm(vec2(a.y, e) * 90.0), fbm(vec2(a.x, e) * 90.0 + 5.0), smoothstep(0.35, 0.65, a.y * a.y));
    let hills = mix(vec3(0.27, 0.40, 0.50), vec3(0.34, 0.47, 0.55), tex);
    c = mix(c, mix(hills, vec3(0.44, 0.49, 0.53), 0.8 * g.weather.overcast), clamp((far - e) / px + 0.5, 0.0, 1.0));
    var wood = mix(vec3(0.085, 0.150, 0.105), vec3(0.19, 0.27, 0.165), tex);
    wood = mix(wood, vec3(0.62, 0.68, 0.75), 0.75 * smoothstep(0.35, 0.6, tex) * snowy());
    c = mix(c, mix(vec3(0.36, 0.46, 0.50), wood, smoothstep(-0.03, 0.075, e) * 0.55 + 0.35), clamp((near - e) / px + 0.5, 0.0, 1.0));
    return c;
}

/// Low-detail surroundings seen in reflections. `rough` widens every transition.
fn reflected(d: vec3<f32>, rough: f32) -> vec3<f32> {
    let w = 0.012 + rough * 0.9;
    var c = sky_color(vec3(d.xy, max(d.z, 0.0)));
    let q = d.xy / (max(d.z, 0.0) + 0.35);
    c = mix(c, vec3(1.05, 1.06, 1.08), (1.0 - g.weather.overcast) * smoothstep(0.40, 0.75, noise(q * 1.7 + 5.0)) * 0.55 * smoothstep(0.05, 0.4, d.z));
    let a = normalize(d.xy + vec2(1e-5, 0.0));
    let line = 0.075 + 0.05 * noise(a * 9.0);
    c = mix(vec3(0.10, 0.135, 0.10), c, smoothstep(line - w, line + w, d.z));
    let road = mix(vec3(0.20, 0.205, 0.21), vec3(0.115, 0.118, 0.122), smoothstep(0.0, 0.7, -d.z));
    return mix(road, c, smoothstep(-w, w, d.z + 0.01));
}

fn ambient(n: vec3<f32>) -> vec3<f32> {
    let sky_part = mix(vec3(0.42, 0.46, 0.51), vec3(0.47, 0.57, 0.72), clamp(n.z, 0.0, 1.0));
    let clear = mix(vec3(0.135, 0.13, 0.12), sky_part, smoothstep(-0.7, 0.75, n.z)) * 0.68;
    // Clouds spread the light and snow sends it back up.
    let cloudy = mix(vec3(0.16) + 0.30 * snowy(), vec3(0.62, 0.65, 0.69), smoothstep(-0.7, 0.75, n.z));
    return mix(clear, cloudy, g.weather.overcast);
}

struct SkyVarying { @builtin(position) clip: vec4<f32>, @location(0) ndc: vec2<f32> }

@vertex fn vs_sky(@builtin(vertex_index) k: u32) -> SkyVarying {
    let p = vec2(f32((k << 1u) & 2u), f32(k & 2u)) * 2.0 - 1.0;
    return SkyVarying(vec4(p, 0.0, 1.0), p);
}
@fragment fn fs_sky(i: SkyVarying) -> Output {
    let d = normalize(g.forward.xyz + g.right.xyz * i.ndc.x + g.up.xyz * i.ndc.y);
    return Output(vec4(finish(sky(d)), 1.0));
}

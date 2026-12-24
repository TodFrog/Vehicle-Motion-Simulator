// Shadows, the sun, mirrored surroundings and haze.

fn cascade(p: vec3<f32>, layer: i32, texel: f32, turn: f32) -> f32 {
    let q = g.light[layer] * vec4(p, 1.0);
    let uv = q.xy * vec2(0.5, -0.5) + 0.5;
    var sum = 0.0;
    for (var k = 0; k < 12; k++) {
        let r = sqrt((f32(k) + 0.5) / 12.0) * texel;
        let a = f32(k) * 2.39996 + turn;
        sum += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + vec2(cos(a), sin(a)) * r, layer, q.z);
    }
    return sum / 12.0;
}

fn sunlight(p: vec3<f32>, n: vec3<f32>, pixel: vec2<f32>) -> f32 {
    let turn = hash(floor(pixel)) * 6.283;
    let q = abs((g.light[0] * vec4(p, 1.0)).xy);
    if max(q.x, q.y) < 0.97 { return cascade(p + n * 0.014, 0, 2.6 / 2048.0, turn); }
    let f = abs((g.light[1] * vec4(p, 1.0)).xy);
    let edge = max(f.x, f.y);
    if edge > 0.98 { return 1.0; }
    return mix(cascade(p + n * 0.08, 1, 1.6 / 2048.0, turn), 1.0, smoothstep(0.85, 0.98, edge));
}

/// Blur of the mirror image in water and ice. Paint keeps a sharp one.
var<private> dull: f32;

struct Surface { color: vec3<f32>, rough: f32, metal: f32, coat: f32, ao: f32, glow: vec3<f32> }

fn sun() -> vec3<f32> { return vec3(3.7, 3.35, 2.85) * (1.0 - 0.80 * g.weather.overcast); }

fn lobe(n: vec3<f32>, v: vec3<f32>, rough: f32) -> f32 {
    let h = normalize(v + g.sun.xyz);
    let nh = max(dot(n, h), 0.0);
    let a = max(rough * rough, 0.0025);
    let d = nh * nh * (a * a - 1.0) + 1.0;
    let nv = max(dot(n, v), 0.05);
    let nl = max(dot(n, g.sun.xyz), 0.0);
    let k = a * 0.5;
    return a * a / (PI * d * d) * nl * 0.25 / ((nv * (1.0 - k) + k) * (nl * (1.0 - k) + k));
}

fn shade(s: Surface, n: vec3<f32>, v: vec3<f32>, lit: f32) -> vec3<f32> {
    let nv = clamp(dot(n, v), 0.0, 1.0);
    let nl = max(dot(n, g.sun.xyz), 0.0);
    let f0 = mix(vec3(0.04), s.color, s.metal);
    let grazing = pow(1.0 - nv, 5.0);
    let f = f0 + (max(vec3(1.0 - s.rough), f0) - f0) * grazing;
    let r = reflect(-v, n);
    // Reflections below the horizon see the car's own shaded surroundings.
    let block = mix(1.0, s.ao, 0.7);
    var c = s.color * (1.0 - s.metal) * (sun() * nl * lit / PI + ambient(n) * s.ao);
    c += f * reflected(r, s.rough * s.rough) * block * mix(1.0, 0.45, s.rough);
    c += f0 * min(lobe(n, v, s.rough), 24.0) * sun() * lit;
    if s.coat > 0.0 {
        let fc = (0.045 + 0.955 * grazing) * s.coat;
        c = c * (1.0 - fc) + fc * reflected(r, dull) * block * 1.15;
        c += s.coat * 0.05 * min(lobe(n, v, 0.09), 90.0) * sun() * lit;
    }
    return c + s.glow;
}

fn finish(c: vec3<f32>) -> vec3<f32> {
    let x = c * 0.92;
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3(0.0), vec3(1.0));
}

fn haze(c: vec3<f32>, p: vec3<f32>) -> vec3<f32> {
    // Haze lies along the ground, so a map stays clear from high above.
    let d = length((p - g.eye.xyz) * vec3(1.0, 1.0, select(1.0, 0.15, g.road.w > 0.5)));
    let far = mix(420.0, 190.0, max(g.weather.rain, g.weather.snowfall));
    return mix(c, mix(vec3(0.55, 0.66, 0.75), vec3(0.64, 0.68, 0.72), g.weather.overcast), (1.0 - exp(-max(d - 15.0, 0.0) / far)) * 0.75);
}

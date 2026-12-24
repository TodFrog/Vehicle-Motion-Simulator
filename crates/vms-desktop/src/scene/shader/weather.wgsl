// What the weather does to the light, the air and the ground.

/// As in `weather.rs`.
struct Weather {
    overcast: f32,
    rain: f32,
    snowfall: f32,
    time: f32,
    cover: array<vec4<f32>, 2>,  // left, right: Cover
}
/// Weights of what covers the road, in the order of `COVERINGS`. The rest is dry.
alias Cover = vec3<f32>;
const C_WATER = 0; const C_SNOW = 1; const C_ICE = 2;

const SNOW = vec3(0.77, 0.82, 0.89);
/// Snow on the surroundings: only where both sides of the road have it.
fn snowy() -> f32 { return min(g.weather.cover[0][C_SNOW], g.weather.cover[1][C_SNOW]); }

fn ambient(n: vec3<f32>) -> vec3<f32> {
    let sky_part = mix(vec3(0.42, 0.46, 0.51), vec3(0.47, 0.57, 0.72), clamp(n.z, 0.0, 1.0));
    let clear = mix(vec3(0.135, 0.13, 0.12), sky_part, smoothstep(-0.7, 0.75, n.z)) * 0.68;
    // Clouds spread the light and snow sends it back up.
    let cloudy = mix(vec3(0.16) + 0.30 * snowy(), vec3(0.62, 0.65, 0.69), smoothstep(-0.7, 0.75, n.z));
    return mix(clear, cloudy, g.weather.overcast);
}

fn sun() -> vec3<f32> { return vec3(3.7, 3.35, 2.85) * (1.0 - 0.80 * g.weather.overcast); }

fn haze(c: vec3<f32>, p: vec3<f32>) -> vec3<f32> {
    // Haze lies along the ground, so a map stays clear from high above.
    let d = length((p - g.eye.xyz) * vec3(1.0, 1.0, select(1.0, 0.15, g.road.w > 0.5)));
    let far = mix(420.0, 190.0, max(g.weather.rain, g.weather.snowfall));
    return mix(c, mix(vec3(0.55, 0.66, 0.75), vec3(0.64, 0.68, 0.72), g.weather.overcast), (1.0 - exp(-max(d - 15.0, 0.0) / far)) * 0.75);
}

// Water, snow and ice on the ground

/// Slope that the road condition adds to the surface. Only the lighting sees it, never a height.
var<private> tilt: vec2<f32>;

fn beside(q: vec2<f32>) -> f32 {
    if g.divide.z > 1.5 { return beside_vehicle(q, g.car).y; }
    let t = clamp((q.x - g.divide.x) / g.divide.y, 0.0, 255.0);
    let k = min(u32(t), 254u);
    let a = g.middle[k / 4u][k % 4u];
    let b = g.middle[(k + 1u) / 4u][(k + 1u) % 4u];
    return q.y - mix(a, b, t - f32(k));
}

/// Weights at a point. A partial weight becomes patches that grow together.
fn condition(q: vec2<f32>) -> Cover {
    var w: Cover = g.weather.cover[0].xyz;
    if g.divide.z > 0.5 {
        w = mix(g.weather.cover[1].xyz, w, smoothstep(-0.10, 0.10, beside(q) + (noise(q * 5.0) - 0.5) * 0.10));
    }
    return patchy(w, q);
}
fn patchy(w: Cover, q: vec2<f32>) -> Cover {
    if most(w) <= 0.0 { return Cover(0.0); }
    if most(w) >= 1.0 { return w; }
    let n = clamp((fbm(q * 0.55 + 4.0) - 0.25) * 2.0, 0.0, 1.0);
    return clamp((w - n) * 4.0 + w, Cover(0.0), Cover(1.0));
}
fn most(w: Cover) -> f32 { return max(w.x, max(w.y, w.z)); }

/// Rings of raindrops in standing water.
fn ripples(q: vec2<f32>) -> vec2<f32> {
    var sum = vec2(0.0);
    for (var k = 0; k < 2; k++) {
        let u = q * 5.0 + f32(k) * 17.3;
        let cell = floor(u);
        let t = g.weather.time * 1.7 + hash(cell + 3.0);
        let turn = floor(t);
        let at = fract(u) - 0.5 - (vec2(hash(cell + turn), hash(cell - turn + 41.0)) - 0.5) * 0.5;
        let r = length(at);
        let age = fract(t);
        let ring = r - age * 0.42;
        sum += at / max(r, 0.02) * sin(ring * 60.0) * exp(-ring * ring * 500.0) * (1.0 - age) * smoothstep(0.5, 0.4, r);
    }
    return sum;
}

/// Puts water, snow and ice over a dry surface. `press` is how much a tyre has just cleared.
fn covered(base: Surface, q: vec2<f32>, wx: vec2<f32>, c: Cover, press: f32) -> Surface {
    var s = base;
    if most(c) <= 0.0 { return s; }
    let blur = max(max(wx.x, wx.y), 1e-4);
    let fine = 1.0 - smoothstep(0.010, 0.060, blur);
    let paved = 1.0 - smoothstep(0.88, 0.98, base.rough);
    if c[C_WATER] > 0.0 {
        dull = max(dull, 0.30 * c[C_WATER]);
        let pool = smoothstep(0.42, 0.72, fbm(q * vec2(0.28, 0.75) + 21.0)) * (1.0 - press) * paved;
        let film = c[C_WATER] * (1.0 - 0.6 * press);
        s.color *= mix(1.0, mix(0.70, 0.46, paved), film);
        s.rough = mix(s.rough, mix(0.36, 0.08, pool), film * mix(0.2, 1.0, paved));
        s.coat = max(s.coat, film * mix(0.55, 0.95, pool) * paved);
        tilt += (vec2(noise(q * 45.0), noise(q * 45.0 + 9.0)) - 0.5) * 0.10 * fine * film * (1.0 - pool);
        if g.weather.rain > 0.0 && blur < 0.05 { tilt += ripples(q) * 0.16 * pool * film * g.weather.rain * fine; }
    }
    if c[C_ICE] > 0.0 {
        dull = max(dull, 0.16 * c[C_ICE]);
        let frost = smoothstep(0.40, 0.75, fbm(q * 0.8 + 13.0));
        let vein = 1.0 - smoothstep(0.0, 0.004 + blur * 0.5, abs(fbm(q * 0.45 + 40.0) - 0.5));
        var ice = mix(vec3(0.095, 0.165, 0.235), vec3(0.36, 0.46, 0.55), 0.55 * frost);
        ice = mix(ice, vec3(0.55, 0.67, 0.76), 0.30 * vein * (1.0 - smoothstep(0.03, 0.12, blur)));
        ice = mix(ice, vec3(0.60, 0.69, 0.76), 0.60 * press);
        // Grass only gets hoarfrost, so the icy road stands out from its surroundings.
        ice = mix(mix(s.color, vec3(0.62, 0.69, 0.74), 0.45 + 0.3 * frost), ice, paved);
        s.color = mix(s.color, ice, mix(0.9, 0.80, paved) * c[C_ICE]);
        s.rough = mix(s.rough, mix(0.07, 0.40, max(frost, press)), c[C_ICE] * paved);
        s.coat = max(s.coat, c[C_ICE] * paved * mix(1.0, 0.45, max(frost, press)));
        tilt += (vec2(noise(q * 2.3), noise(q * 2.3 + 9.0)) - 0.5) * 0.022 * c[C_ICE] * paved * (1.0 - smoothstep(0.05, 0.3, blur));
    }
    if c[C_SNOW] > 0.0 {
        let drift = fbm(q * vec2(0.5, 0.9) + 2.0);
        // Earlier traffic wore two shallow lines into the lane of the straight road.
        let old = exp(-pow((abs(q.y) - 0.8) / 0.20, 2.0)) * (1.0 - g.bump.w) * (0.45 + 0.55 * noise(vec2(q.x * 0.5, q.y * 5.0)));
        // Thin enough on the road that lane lines and distances stay readable.
        // On a map the road is the only thing to follow, so traffic has worn it even thinner there.
        let thin = mix(0.86 - 0.24 * smoothstep(0.50, 0.70, drift), 0.52 - 0.22 * smoothstep(0.45, 0.70, drift), g.road.w);
        let deep = c[C_SNOW] * clamp(mix(0.98, thin, paved) - 0.20 * old, 0.0, 1.0);
        let grain = (noise(q * 90.0) - 0.5) * fine;
        var snow = SNOW * mix(0.80, 1.0, g.weather.overcast) * (0.90 + 0.16 * drift + 0.10 * grain) * (1.0 - 0.14 * old);
        snow = mix(snow, vec3(0.40, 0.445, 0.51), press);
        s.color = mix(s.color, snow, deep);
        s.rough = mix(s.rough, mix(0.92, 0.55, press), c[C_SNOW]);
        s.coat *= 1.0 - c[C_SNOW];
        tilt += (vec2(noise(q * 7.0), noise(q * 7.0 + 5.0)) - 0.5) * 0.22 * c[C_SNOW] * (1.0 - smoothstep(0.03, 0.15, blur)) * (1.0 - press);
        tilt += vec2(grain, noise(q * 90.0 + 7.0) * fine - 0.5 * fine) * 0.30 * c[C_SNOW];
    }
    return s;
}

/// How much of a wheel track is left at this age, s. Water runs back, scratches on ice are faint and
/// snow keeps the track.
fn track_left(c: Cover, age: f32) -> f32 {
    return c[C_WATER] * exp(-age / 2.5) * 0.85 + c[C_ICE] * 0.40 + c[C_SNOW];
}

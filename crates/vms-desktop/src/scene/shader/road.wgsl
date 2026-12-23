// ---------------------------------------------------------------- road

fn stripe(x: f32, center: f32, half: f32, px: f32) -> f32 {
    return clamp((half - abs(x - center)) / px + 0.5, 0.0, 1.0) * min(1.0, 2.0 * half / px);
}
/// Coverage of marks of width 2*half repeated every `period`.
fn repeated(x: f32, period: f32, half: f32, px: f32) -> f32 {
    let d = abs(fract(x / period + 0.5) - 0.5) * period;
    return mix(clamp((half - d) / px + 0.5, 0.0, 1.0), 2.0 * half / period, clamp(px / period * 1.5 - 0.3, 0.0, 1.0)) * min(1.0, 2.0 * half / px);
}

fn turf(q: vec2<f32>, blur: f32) -> vec3<f32> {
    let blades = noise(q * vec2(28.0, 34.0)) * (1.0 - smoothstep(0.01, 0.08, blur)) + 0.5 * smoothstep(0.01, 0.08, blur);
    let patch_tone = fbm(q * 0.22 + 9.0);
    return mix(vec3(0.080, 0.125, 0.040), vec3(0.150, 0.175, 0.068), patch_tone) * (0.72 + 0.56 * blades);
}

fn road(q: vec2<f32>, wx: vec2<f32>) -> Surface {
    let px = max(wx.x, 1e-4);
    let py = max(wx.y, 1e-4);
    let blur = max(px, py);
    let broad = fbm(q * vec2(0.16, 0.42));
    let grain = noise(q * 62.0) * 0.6 + noise(q * 170.0) * 0.4;
    let stones = noise(q * 74.0 + 31.0);
    var tone = 0.074 + 0.034 * (broad - 0.5);
    tone += (grain - 0.5) * 0.070 * (1.0 - smoothstep(0.004, 0.030, blur));
    tone += smoothstep(0.80, 0.95, stones) * 0.085 * (1.0 - smoothstep(0.003, 0.018, blur));
    tone += (noise(q * 18.0) - 0.5) * 0.018 * (1.0 - smoothstep(0.02, 0.09, blur));
    // Worn wheel tracks and longitudinal paving joints
    let track = exp(-pow((abs(q.y) - 0.8) / 0.24, 2.0));
    tone *= 1.0 - 0.15 * track * (0.6 + 0.8 * noise(vec2(q.x * 0.35, q.y * 7.0)));
    tone *= 1.0 - 0.35 * max(stripe(q.y, 3.95, 0.010, py), stripe(q.y, -3.95, 0.010, py));
    var s = Surface(vec3(tone) * vec3(1.01, 1.0, 0.985), 0.86, 0.0, 0.0, 1.0, vec3(0.0));

    // Lane edges, distance scale and neighbouring lanes
    var mark = max(stripe(q.y, 2.35, 0.065, py), stripe(q.y, -2.35, 0.065, py));
    let scale_y = clamp((min(q.y + 2.95, -2.35 - q.y)) / py + 0.5, 0.0, 1.0);
    let short_y = clamp((min(q.y + 2.66, -2.35 - q.y)) / py + 0.5, 0.0, 1.0);
    mark = max(mark, repeated(q.x, 1.0, 0.025, px) * short_y);
    mark = max(mark, repeated(q.x, 5.0, 0.055, px) * scale_y);
    let across = clamp((2.35 - abs(q.y)) / py + 0.5, 0.0, 1.0);
    mark = max(mark, repeated(q.x, 10.0, 0.045, px) * across * 0.55);
    let dash = repeated(q.x + 1.5, 6.0, 1.5, px);
    mark = max(mark, max(stripe(q.y, 6.6, 0.06, py), stripe(q.y, -6.9, 0.06, py)) * dash);
    mark = max(mark, max(stripe(q.y, 10.4, 0.075, py), stripe(q.y, -10.4, 0.075, py)));
    let worn = smoothstep(0.20, 0.52, fbm(q * vec2(7.0, 9.0)) + 0.18);
    s.color = mix(s.color, vec3(0.66, 0.67, 0.67) * (0.9 + 0.2 * (grain - 0.5)), mark * mix(0.72, 0.96, worn));
    s.rough = mix(s.rough, 0.62, mark);

    // Verge
    let edge = 11.3 + 0.10 * (fbm(vec2(q.x * 1.7, 4.0)) - 0.5);
    let off = clamp((abs(q.y) - edge) / max(py, 0.02) + 0.5, 0.0, 1.0);
    let grass = mix(vec3(0.19, 0.165, 0.12), turf(q, blur), smoothstep(0.0, 0.7, abs(q.y) - edge));
    s.color = mix(s.color, grass, off);
    s.rough = mix(s.rough, 1.0, off);
    return s;
}

/// Seven-segment digit in a 0.5 by 1 box around the origin.
fn digit(p: vec2<f32>, n: u32, px: f32) -> f32 {
    var masks = array<u32, 10>(0x3fu, 0x06u, 0x5bu, 0x4fu, 0x66u, 0x6du, 0x7du, 0x07u, 0x7fu, 0x6fu);
    let m = masks[n % 10u];
    let bar = vec2(0.23, 0.065);
    let post = vec2(0.065, 0.24);
    var d = 9.0;
    if (m & 1u) != 0u { d = min(d, box2(p - vec2(0.0, 0.435), bar, 0.01)); }
    if (m & 2u) != 0u { d = min(d, box2(p - vec2(0.185, 0.22), post, 0.01)); }
    if (m & 4u) != 0u { d = min(d, box2(p - vec2(0.185, -0.22), post, 0.01)); }
    if (m & 8u) != 0u { d = min(d, box2(p - vec2(0.0, -0.435), bar, 0.01)); }
    if (m & 16u) != 0u { d = min(d, box2(p - vec2(-0.185, -0.22), post, 0.01)); }
    if (m & 32u) != 0u { d = min(d, box2(p - vec2(-0.185, 0.22), post, 0.01)); }
    if (m & 64u) != 0u { d = min(d, box2(p, bar, 0.01)); }
    return cover(d * -1.0, px);
}

/// Wide asphalt pad without obstacles: a painted grid of 5 m and 20 m, 1 m ticks on the 20 m
/// lines, and the forward distance in metres at every crossing.
fn pad(q: vec2<f32>, wx: vec2<f32>) -> Surface {
    let px = max(wx.x, 1e-4);
    let py = max(wx.y, 1e-4);
    let blur = max(px, py);
    let grain = noise(q * 62.0) * 0.6 + noise(q * 170.0) * 0.4;
    let stones = noise(q * 74.0 + 31.0);
    // Large soft patches keep the surface readable at a distance and at speed.
    var tone = 0.078 + 0.036 * (fbm(q * 0.11 + 3.0) - 0.5) + 0.020 * (fbm(q * vec2(0.5, 0.7)) - 0.5);
    tone += (grain - 0.5) * 0.070 * (1.0 - smoothstep(0.004, 0.030, blur));
    tone += smoothstep(0.80, 0.95, stones) * 0.085 * (1.0 - smoothstep(0.003, 0.018, blur));
    tone += (noise(q * 18.0) - 0.5) * 0.018 * (1.0 - smoothstep(0.02, 0.09, blur));
    // Paving lanes: each strip was laid with a slightly different mix.
    let lane = floor((q.y + 2.5) / 5.0 + 0.5);
    tone *= 0.96 + 0.08 * hash(vec2(lane, 7.0)) * (1.0 - smoothstep(0.5, 3.0, py));
    tone *= 1.0 - 0.35 * repeated(q.y + 2.5, 5.0, 0.010, py);
    // Old tyre arcs from earlier tests
    let tile = floor(q / 46.0);
    let at = q - (tile + 0.5) * 46.0 - (vec2(hash(tile), hash(tile + 19.0)) - 0.5) * 8.0;
    let r = length(at) - 10.0 - 7.0 * hash(tile + 5.0);
    let along = smoothstep(0.42, 0.62, fbm(normalize(at + vec2(1e-3, 0.0)) * 1.6 + tile * 3.1));
    let arcs = max(stripe(r, -0.8, 0.10, blur), stripe(r, 0.8, 0.10, blur));
    tone *= 1.0 - 0.30 * arcs * along;
    var s = Surface(vec3(tone) * vec3(1.01, 1.0, 0.985), 0.86, 0.0, 0.0, 1.0, vec3(0.0));

    let minor = max(repeated(q.x, 5.0, 0.030, px), repeated(q.y, 5.0, 0.030, py));
    let major = max(repeated(q.x, 20.0, 0.080, px), repeated(q.y, 20.0, 0.080, py));
    let near = abs(q - round(q / 20.0) * 20.0);
    let ticks = max(
        repeated(q.x, 1.0, 0.022, px) * clamp((0.26 - near.y) / py + 0.5, 0.0, 1.0),
        repeated(q.y, 1.0, 0.022, py) * clamp((0.26 - near.x) / px + 0.5, 0.0, 1.0));
    var mark = max(major, max(0.55 * minor, 0.8 * ticks));

    // Numbers face a driver heading along x and sit to the left of the crossing.
    let cell = round((q - vec2(1.35, 1.9)) / 20.0);
    let c = q - cell * 20.0 - vec2(1.35, 1.9);
    let size = 1.5;
    if abs(c.x) < 0.9 && abs(c.y) < 2.0 && blur < 0.35 {
        let value = u32(abs(cell.x) * 20.0 + 0.5);
        let count = select(select(select(1, 2, value > 9u), 3, value > 99u), 4, value > 999u);
        let p = vec2(-c.y, c.x) / size;
        var rest = value;
        var ink = 0.0;
        for (var k = 0; k < count; k++) {
            let x = (f32(count - 1) * 0.5 - f32(k)) * 0.68;
            ink = max(ink, digit(p - vec2(x, 0.0), rest, blur / size));
            rest /= 10u;
        }
        if cell.x < -0.5 {
            ink = max(ink, cover(-box2(p + vec2(f32(count) * 0.34 + 0.20, 0.0), vec2(0.14, 0.065), 0.01), blur / size));
        }
        mark = max(mark, ink * (1.0 - smoothstep(0.12, 0.35, blur)));
    }
    let worn = smoothstep(0.20, 0.52, fbm(q * vec2(7.0, 9.0)) + 0.18);
    s.color = mix(s.color, vec3(0.66, 0.67, 0.67) * (0.9 + 0.2 * (grain - 0.5)), mark * mix(0.68, 0.92, worn));
    s.rough = mix(s.rough, 0.62, mark);
    return s;
}

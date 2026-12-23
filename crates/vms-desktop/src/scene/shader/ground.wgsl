// The ground below everything: which road it shows, its bump and the shade under the vehicles.

/// Roads of the map on grass. The passes below have already sorted out which road is on top.
fn terrain(q: vec2<f32>, wx: vec2<f32>) -> Surface {
    let blur = max(max(wx.x, wx.y), 1e-4);
    let c = g.view_proj * vec4(q, 0.0, 1.0);
    let size = vec2<f32>(textureDimensions(layer));
    let at = (c.xy / max(c.w, 1e-3) * vec2(0.5, -0.5) + 0.5) * size;
    let m = textureLoad(layer, vec2<i32>(clamp(at, vec2(0.0), size - 1.0)), 0);
    let grain = fine_grain(q);
    let asphalt = asphalt_color(speckled(patches(q), q, grain, blur));
    let gravel = vec3(0.205, 0.185, 0.150) * (0.80 + 0.40 * mix(grain, 0.5, smoothstep(0.01, 0.05, blur)));
    let left = mix(0.72, 0.94, kept(q));
    let white = mix(asphalt, paint_color(WHITE, grain), left);
    let yellow = mix(asphalt, paint_color(YELLOW, grain), left);
    let rest = max(m.a - m.r - m.g - m.b, 0.0);
    var s = Surface(vec3(0.0), 1.0, 0.0, 0.0, 1.0, vec3(0.0));
    s.color = turf(q, blur) * (1.0 - m.a) + gravel * rest + asphalt * m.r + white * m.g + yellow * m.b;
    s.rough = (1.0 - m.a) + 0.95 * rest + 0.86 * m.r + 0.62 * (m.g + m.b);
    return s;
}

fn plain(q: vec2<f32>, wx: vec2<f32>) -> Surface {
    if g.road.w > 0.5 { return terrain(q, wx); }
    if g.bump.w > 0.5 { return pad(q, wx); }
    return road(q, wx);
}

fn ground(p: vec3<f32>, wx: vec2<f32>) -> Surface {
    let q = p.xy;
    return contact(covered(plain(q, wx), q, wx, condition(q), 0.0), q);
}

/// Darkens the ground close to the vehicles.
fn contact(base: Surface, q: vec2<f32>) -> Surface {
    var s = base;

    // Contact shading below the car
    let c = beside_vehicle(q, g.car);
    let mid = vec2((g.fit.x + g.fit.y) * 0.5, 0.0);
    let gap = box2(c - mid, vec2((g.fit.x - g.fit.y) * 0.5 + 0.72, 0.84), 0.35);
    s.ao = mix(0.16, 1.0, smoothstep(-0.42, 0.50, gap));
    for (var k = 0; k < 4; k++) {
        let t = vec2(select(g.fit.y, g.fit.x, k < 2), (f32(k & 1) - 0.5) * g.bump_y.z);
        let near = length((c - t) / vec2(0.21, 0.155));
        s.ao *= mix(0.25, 1.0, smoothstep(0.55, 1.45, near));
    }
    for (var k = 0; k < 4; k++) {
        let e = g.extent[k];
        if e.x <= 0.0 { continue; }
        let u = beside_vehicle(q, g.other[k]);
        s.ao *= mix(0.16, 1.0, smoothstep(-0.42, 0.50, box2(u, e.xy - vec2(0.12, 0.08), 0.35)));
    }
    return s;
}

fn hump(p: vec3<f32>, wx: vec2<f32>) -> Surface {
    var s = Surface(vec3(0.0), 0.6, 0.0, 0.0, 1.0, vec3(0.0));
    let px = wx.x + wx.y;
    let q = p.xy - vec2(g.bump.x, 0.0);
    let period = 0.80;
    let u = q.y + q.x * 0.42;
    let band = clamp((period * 0.25 - abs(fract(u / period) - 0.5) * period) / px + 0.5, 0.0, 1.0);
    let grain = noise(p.xy * 120.0);
    let scuff = smoothstep(0.35, 0.75, fbm(p.xy * vec2(5.0, 11.0)));
    s.color = mix(vec3(0.030, 0.031, 0.034) * (0.8 + 0.5 * grain), vec3(0.74, 0.74, 0.72) * mix(1.0, 0.80, scuff), band);
    s.rough = 0.60;
    return s;
}

/// True-scale heights are small, so fine cross lines and a faint tint make them readable:
/// lower than the flat ground is cooler and darker, higher is lighter.
fn uneven(p: vec3<f32>, wx: vec2<f32>) -> Surface {
    var s = ground(p, wx);
    let line = repeated(p.x, 0.5, 0.008, max(wx.x, 1e-4)) * (1.0 - smoothstep(0.03, 0.15, wx.x));
    let level = smoothstep(0.0, 0.3, min(p.y - g.area.z - g.road.z, g.area.w - g.road.z - p.y));
    s.color = mix(s.color, vec3(0.42, 0.44, 0.45), 0.45 * line * level);
    let h = clamp(p.z / 0.06, -1.0, 1.0);
    s.color *= mix(vec3(1.0), select(vec3(0.52, 0.64, 0.86), vec3(1.42, 1.36, 1.22), h > 0.0), abs(h));
    return s;
}

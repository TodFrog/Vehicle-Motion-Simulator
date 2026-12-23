// ---------------------------------------------------------------- car body

/// Signed distance to the wheel openings; negative inside.
fn arch(p: vec3<f32>) -> f32 {
    if abs(p.y) < 0.5 { return 1.0; }
    let a = g.style[S_AXLE];
    return min(length(p.xz - a.xz), length(p.xz - a.yz)) - a.w;
}
/// Signed distance to every hole in the shell: the wheel openings and the cargo bed.
fn opening(p: vec3<f32>) -> f32 {
    let b = g.style[S_BED];
    let bed = max(max(b.x - p.x, p.x - b.y), max(abs(p.y) - b.z, 1.0 - p.z));
    return min(arch(p), bed);
}

fn box2(p: vec2<f32>, h: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - h + r;
    return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
}
fn cover(d: f32, px: f32) -> f32 { return clamp(d / px + 0.5, 0.0, 1.0); }
fn line(d: f32, half: f32, px: f32) -> f32 { return clamp((half - abs(d)) / px + 0.5, 0.0, 1.0) * min(1.0, 2.0 * half / px + 0.25); }

struct Shell { surface: Surface, glass: f32, tint: f32 }

fn shell(i: Varying, px: f32, gx: f32, gv: f32) -> Shell {
    let p = i.local;
    let y = abs(p.y);
    let sx = i.data.z;
    let v = i.data.w;
    // Metres per unit of the two surface parameters.
    let mx = px / max(gx, 1e-6);
    let mv = px / max(gv, 1e-6);
    let paint = i.color.rgb;
    var s = Surface(paint, i.color.a, i.data.y, 1.0, 1.0, vec3(0.0));
    var out: Shell;

    // Glasshouse
    let win = g.style[S_SIDE];
    let glazing = g.style[S_SCREEN];
    let post = g.style[S_PILLAR];
    let door = g.style[S_DOOR];
    let ends = g.style[S_ENDS];
    let trim = g.style[S_TRIM];
    let rise = p.z - trim.x;
    let front_slope = p.x + rise * win.y;
    let side_rear = p.x - win.z - rise * win.w;
    let side = min(min((v - 11.45) * mv, (14.02 - v) * mv), min(win.x - front_slope, side_rear));
    let screen = min((v - 14.95) * mv, min((glazing.y - sx) * mx, (sx - glazing.x) * mx));
    let back = min((v - 14.95) * mv, min((sx - glazing.z) * mx, (glazing.w - sx) * mx));
    let top = min((v - 14.6) * mv, min((sx - ends.z) * mx, (ends.w - sx) * mx));
    let pillar = 0.034 - abs(p.x - post.x + rise * post.y);
    let quarter = g.style[S_HANDLE].w - abs(p.x - post.z + rise * post.w);
    let rim = 0.020;
    let black = max(max(side + rim * 0.6, top), max(screen, back));
    let gloss = cover(black, px);
    s.color = mix(s.color, vec3(0.006, 0.007, 0.009), gloss);
    s.metal = mix(s.metal, 0.0, gloss);
    s.rough = mix(s.rough, 0.12, gloss);
    // Satin window surround
    let bright = line(side + rim * 0.6, 0.005, px);
    s.color = mix(s.color, vec3(0.30, 0.31, 0.33), bright);
    s.metal = mix(s.metal, 1.0, bright);
    let side_glass = min(side - rim * 0.4, min(-pillar, -quarter));
    out.glass = cover(max(side_glass, max(screen, back) - 0.028), px);
    out.tint = select(0.42, 0.74, max(screen, side_glass) == side_glass && p.x < post.x);
    if back > 0.0 { out.tint = 0.74; }

    // Shut lines
    let low = p.z - door.w;
    let flank = select(0.0, 1.0, y > 0.6 && v < 11.5);
    let front_door = p.x - door.x + 0.10 * (p.z - 0.6);
    let mid_door = p.x - door.y + post.y * rise;
    let hub = g.style[S_AXLE];
    let wheel_gap = length(p.xz - hub.yz) - hub.w - 0.079;
    // A door next to the wheel follows the opening below the hub's shoulder height.
    let around = door.z - hub.y < 0.45 && p.z < hub.z + 0.34 && p.x > hub.y;
    let rear_door = select(p.x - door.z - (p.z - hub.z - 0.34) * 0.25, wheel_gap, around);
    var seam = 0.0;
    if low > 0.0 { seam = max(line(front_door, 0.0022, px), max(line(mid_door, 0.0022, px), line(rear_door, 0.0022, px))) * flank; }
    if p.x < door.x + 0.04 && p.x > door.z + select(0.0, 0.118, door.z - hub.y < 0.45) { seam = max(seam, line(low, 0.0022, px) * flank); }
    let bonnet = g.style[S_LAMP].w;
    if sx > glazing.y + 0.015 && sx < bonnet { seam = max(seam, line((v - 11.2) * mv, 0.0022, px)); }
    if v > 11.2 { seam = max(seam, line((sx - bonnet) * mx, 0.0022, px)); }
    seam = max(seam, line(p.x - g.style[S_BED].w, 0.006, px));
    if p.x < ends.y + 0.44 {
        seam = max(seam, line(p.z - g.style[S_TAIL].w, 0.0022, px));
        seam = max(seam, line(box2(vec2(y, p.z - trim.w), vec2(0.27, 0.058), 0.02), 0.003, px));
    }
    s.color *= 1.0 - 0.92 * seam;
    s.coat *= 1.0 - seam;
    s.metal *= 1.0 - seam;

    // Flush handles
    let grips = g.style[S_HANDLE];
    let grip = min(box2(p.xz - grips.xz, vec2(0.095, 0.0135), 0.013), box2(p.xz - vec2(grips.y, grips.z + 0.01), vec2(0.095, 0.0135), 0.013));
    if y > 0.6 {
        s.color *= 1.0 - 0.85 * line(grip, 0.0025, px);
        s.color = mix(s.color, paint * 1.25, cover(-grip - 0.003, px));
    }

    // Black sill and bumper inserts
    let sill = trim.y - p.z - 0.02 * smoothstep(0.6, 1.1, p.x);
    let dull = cover(sill, px);
    var plastic = dull;
    if trim.z > 0.0 && y > 0.6 { plastic = max(plastic, cover(trim.z - arch(p), px)); }
    let nose = p.x > ends.x - 0.58;
    let tail = p.x < ends.y + 0.54;
    if nose {
        let m = g.style[S_GRILLE];
        let mouth = box2(vec2(y, p.z - m.x), vec2(m.z - (p.z - m.x) * 0.9 * min(1.0, 0.062 / m.y), m.y), 0.4 * m.y);
        let duct = box2(vec2(y - 0.755 + (p.z - m.x - 0.085) * 0.25, p.z - m.x - 0.08), vec2(0.030, 0.095), 0.02);
        let open = cover(-min(mouth, select(1.0, duct, m.w > 0.5)), px);
        plastic = max(plastic, open);
        // Horizontal vanes, faded before they alias.
        let vane = smoothstep(0.35, 0.65, abs(fract(p.z / 0.026) - 0.5) * 2.0);
        s.glow += vec3(0.022) * open * mix(vane, 0.4, clamp(px / 0.010, 0.0, 1.0)) * smoothstep(m.x - m.y, m.x + 0.045, p.z);
    }
    if tail {
        let diffuser = box2(vec2(y, p.z - trim.y - 0.055), vec2(0.66, 0.095), 0.04);
        plastic = max(plastic, cover(-diffuser, px));
    }
    s.color = mix(s.color, vec3(0.010, 0.0105, 0.0115), plastic);
    s.metal *= 1.0 - plastic;
    s.coat *= 1.0 - plastic;
    s.rough = mix(s.rough, 0.55, plastic);

    // Lamps. The angle around the nose keeps the outline steady across the corner.
    if nose {
        let along = y + max(0.0, ends.x - 0.22 - p.x) * 0.55;
        let l = g.style[S_LAMP];
        let t = clamp((along - l.z) / 0.50, 0.0, 1.0);
        let mid = l.x + 0.060 * t;
        let height = mix(0.33, 1.0, smoothstep(0.0, 0.75, t)) * l.y;
        let d = max(abs(p.z - mid) - height, max(l.z - along, along - 0.94));
        let lamp = cover(-d, px);
        let strip = cover(-max(abs(p.z - mid - height + 0.0085) - 0.0050, max(l.z + 0.015 - along, along - 0.93)), px);
        let cell = abs(fract((along - 0.62) / 0.075) - 0.5) * 0.075;
        let lens = cover(-max(max(cell - 0.024, abs(p.z - mid + 0.008) - 0.013), max(0.62 - along, along - 0.845)), px);
        s.color = mix(s.color, vec3(0.012, 0.013, 0.015), lamp);
        s.metal *= 1.0 - lamp;
        s.rough = mix(s.rough, 0.08, lamp);
        s.coat = mix(s.coat, 1.0, lamp);
        s.glow = mix(s.glow, vec3(0.0), lamp) + vec3(2.3, 2.5, 2.8) * strip + vec3(0.42, 0.47, 0.54) * lens * lamp * f32(g.style[S_GRILLE].w > -0.5);
    }
    if tail {
        let along = y + max(0.0, p.x - ends.y - 0.22) * 0.8;
        let l = g.style[S_TAIL];
        // Either a full-width light bar or an upright lamp at each corner.
        let height = mix(0.37, 1.0, smoothstep(0.55, 0.85, along)) * l.y * (1.0 - 0.75 * smoothstep(0.86, 0.98, along));
        let bar = max(abs(p.z - l.x) - height, along - 0.98);
        let bar_strip = max(abs(p.z - l.x) - 0.006, along - 0.95);
        let post_lamp = box2(vec2(along - 0.89, p.z - l.x), vec2(0.085, l.y), 0.02);
        let post_strip = box2(vec2(along - 0.875, p.z - l.x), vec2(0.014, l.y - 0.03), 0.008);
        let lamp = cover(-select(bar, post_lamp, l.z > 0.5), px);
        let strip = cover(-select(bar_strip, post_strip, l.z > 0.5), px);
        s.color = mix(s.color, vec3(0.10, 0.004, 0.006), lamp);
        s.metal *= 1.0 - lamp;
        s.rough = mix(s.rough, 0.1, lamp);
        s.glow = s.glow * (1.0 - lamp) + vec3(0.10, 0.002, 0.003) * lamp + vec3(1.7, 0.045, 0.03) * strip;
    }
    // Ground proximity darkens the lower body.
    s.ao = mix(0.42, 1.0, smoothstep(0.12, 0.62, p.z));
    out.surface = s;
    return out;
}

// World space is metres: x along the lane, y to the left, z up. Lighting is linear.
struct Globals {
    view_proj: mat4x4<f32>,
    light: array<mat4x4<f32>, 2>,
    eye: vec4<f32>,
    right: vec4<f32>,   // scaled by the tangent of the horizontal half angle
    up: vec4<f32>,      // scaled by the tangent of the vertical half angle
    forward: vec4<f32>,
    sun: vec4<f32>,
    bump: vec4<f32>,    // start, length, height, 1 on the open proving ground
    bump_y: vec4<f32>,  // right edge, left edge, vehicle track
    car: vec4<f32>,     // x, y, cos yaw, sin yaw
    fit: vec4<f32>,     // front axle, rear axle, track ratio, lift
    model: array<mat4x4<f32>, 14>,
    style: array<vec4<f32>, 12>,  // S_* below, from body.rs
    area: vec4<f32>,    // uneven road: first x, last x, right edge, left edge
    road: vec4<f32>,    // half width between its sides (0 without one), skirt, lip
}
@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var shadow_map: texture_depth_2d_array;
@group(1) @binding(1) var shadow_sampler: sampler_comparison;

const K_SOLID = 0u; const K_BODY = 1u; const K_GROUND = 2u; const K_LEAF = 3u; const K_BUMP = 4u;
const K_BUILDING = 5u; const K_CABIN = 6u; const K_WHEEL = 7u; const K_PAINT = 8u; const K_ROAD = 9u;
const PI = 3.14159265;
const S_AXLE = 0;    // front, rear, wheel centre height, opening radius
const S_SIDE = 1;    // side window: front x, slope, rear x, slope
const S_SCREEN = 2;  // windscreen start, end, rear window start, end
const S_PILLAR = 3;  // centre pillar x, slope, rear pillar x, slope
const S_DOOR = 4;    // front, middle and rear shut lines, lower edge height
const S_LAMP = 5;    // height, half height, inner edge, bonnet end
const S_TAIL = 6;    // height, half height, 1 when upright, tailgate seam height
const S_GRILLE = 7;  // height, half height, half width, 1 with corner ducts
const S_BED = 8;     // cargo bed start, end, half width, cab gap
const S_HANDLE = 9;  // front x, rear x, height, rear pillar half width
const S_ENDS = 10;   // nose, tail, dark roof start, end
const S_TRIM = 11;   // window line height, sill height, arch cladding, plate height

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) data: vec4<f32>,
    @location(4) instance: u32,  // model slot,
}
struct Varying {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) data: vec4<f32>,   // kind, metalness, surface parameters
    @location(4) local: vec3<f32>,
}

fn bump_height(p: vec2<f32>) -> vec2<f32> {
    let e = (p.x - g.bump.x) / g.bump.y;
    if e <= 0.0 || e >= 1.0 || p.y < g.bump_y.x || p.y > g.bump_y.y { return vec2(0.0); }
    return vec2(0.5 * (1.0 - cos(2.0 * PI * e)), PI / g.bump.y * sin(2.0 * PI * e)) * g.bump.z;
}

fn place(v: VertexIn) -> Varying {
    var o: Varying;
    var p = v.pos;
    var n = v.normal;
    let kind = u32(v.data.x + 0.5);
    if v.instance == 1u {
        // Fit the body to the wheelbase and track without scaling the wheel arches.
        let axle = g.style[S_AXLE].xy;
        if p.x > axle.x { p.x += g.fit.x - axle.x; }
        else if p.x < axle.y { p.x += g.fit.y - axle.y; }
        else { p.x = mix(g.fit.y, g.fit.x, (p.x - axle.y) / (axle.x - axle.y)); }
        p.y *= g.fit.z;
        p.z += g.fit.w;
    }
    var w: vec3<f32>;
    if kind == K_GROUND {
        w = vec3(g.eye.xy + p.xy * 900.0, 0.0);
    } else if kind == K_BUMP {
        w = vec3(g.bump.x + p.x * g.bump.y, mix(g.bump_y.x, g.bump_y.y, p.y), 0.0);
        let h = bump_height(clamp(w.xy, vec2(-1e6, g.bump_y.x + 1e-3), vec2(1e6, g.bump_y.y - 1e-3)));
        // The outer 2 % of the strip closes the sides; the wheels never reach it.
        let side = smoothstep(0.0, 0.02, min(p.y, 1.0 - p.y));
        w.z = h.x * side + 0.0015;
        n = normalize(vec3(-h.y * side, 0.0, 1.0));
    } else {
        w = (g.model[v.instance] * vec4(p, 1.0)).xyz;
        n = (g.model[v.instance] * vec4(n, 0.0)).xyz;
    }
    o.world = w;
    o.normal = n;
    o.color = v.color;
    o.data = v.data;
    o.local = v.pos;
    return o;
}

/// One piece of the uneven road between two rows: x, left height and slope, right height, then
/// right slope and the y between the sides. `Road::height` in road.rs is the same rule.
@vertex fn vs_road(
    @builtin(vertex_index) index: u32,
    @location(0) a: vec4<f32>, @location(1) a2: vec2<f32>,
    @location(2) b: vec4<f32>, @location(3) b2: vec2<f32>,
) -> Varying {
    var corner = array<vec2<u32>, 6>(vec2(0u, 0u), vec2(1u, 0u), vec2(1u, 1u), vec2(0u, 0u), vec2(1u, 1u), vec2(0u, 1u));
    let c = corner[index % 6u];
    let k = index / 6u + c.y;
    let r = select(a, b, c.x == 1u);
    let r2 = select(a2, b2, c.x == 1u);
    let blend = g.road.x;
    let skirt = g.road.y;
    let lip = g.road.z;
    var y: f32;
    if k == 0u { y = g.area.z; }
    else if k < 6u { y = g.area.z + lip + skirt * f32(k - 1u) * 0.25; }
    else if k < 12u { y = r2.y + blend * (f32(k - 6u) * 0.4 - 1.0); }
    else if k < 17u { y = g.area.w - lip - skirt * f32(16u - k) * 0.25; }
    else { y = g.area.w; }
    let t = clamp((y - r2.y + blend) / (2.0 * blend), 0.0, 1.0);
    let part = t * t * (3.0 - 2.0 * t);
    let edge = min(y - g.area.z, g.area.w - y);
    let e = clamp((edge - lip) / skirt, 0.0, 1.0);
    let level = e * e * (3.0 - 2.0 * e);
    let height = mix(r.w, r.y, part);
    let along = mix(r2.x, r.z, part) * level;
    let turn = select(-1.0, 1.0, y < 0.5 * (g.area.z + g.area.w));
    let across = (r.y - r.w) * 6.0 * t * (1.0 - t) / (2.0 * blend) * level + height * 6.0 * e * (1.0 - e) / skirt * turn;
    var o: Varying;
    // The lip lies just above the flat ground it overlaps.
    o.world = vec3(r.x, y, height * level + 0.001 * (1.0 - level));
    o.normal = normalize(vec3(-along, -across, 1.0));
    o.color = vec4(0.1, 0.1, 0.1, 0.9);
    o.data = vec4(f32(K_ROAD), 0.0, 0.0, 0.0);
    o.local = o.world;
    o.clip = g.view_proj * vec4(o.world, 1.0);
    return o;
}

@vertex fn vs_main(v: VertexIn) -> Varying {
    var o = place(v);
    o.clip = g.view_proj * vec4(o.world, 1.0);
    return o;
}
@vertex fn vs_shadow_near(v: VertexIn) -> Varying {
    var o = place(v);
    o.clip = g.light[0] * vec4(o.world, 1.0);
    return o;
}
@vertex fn vs_shadow_far(v: VertexIn) -> Varying {
    var o = place(v);
    o.clip = g.light[1] * vec4(o.world, 1.0);
    return o;
}
@fragment fn fs_shadow(i: Varying) {
    if u32(i.data.x + 0.5) == K_BODY && opening(i.local) < 0.0 { discard; }
}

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

// ---------------------------------------------------------------- sky

fn sky_color(d: vec3<f32>) -> vec3<f32> {
    let h = max(d.z, 0.0);
    var c = mix(vec3(0.60, 0.76, 0.93), vec3(0.13, 0.31, 0.66), 1.0 - exp(-h * 3.6));
    c = mix(c, vec3(0.80, 0.87, 0.93), exp(-h * 16.0) * 0.75);
    return c + vec3(1.0, 0.86, 0.62) * pow(max(dot(d, g.sun.xyz), 0.0), 24.0) * 0.16;
}

fn sky(d: vec3<f32>) -> vec3<f32> {
    var c = sky_color(d);
    if d.z > 0.0 {
        let q = d.xy / (d.z + 0.10);
        let cover = fbm(q * vec2(0.75, 1.25) + 3.7);
        let body = smoothstep(0.50, 0.78, cover);
        let lit = fbm(q * vec2(0.75, 1.25) + 3.7 + g.sun.xy * 0.12);
        let tone = mix(vec3(1.0, 0.99, 0.97), vec3(0.70, 0.76, 0.84), clamp((lit - 0.45) * 1.8, 0.0, 1.0));
        c = mix(c, tone, body * 0.85 * smoothstep(0.02, 0.14, d.z));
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
    c = mix(c, mix(vec3(0.27, 0.40, 0.50), vec3(0.34, 0.47, 0.55), tex), clamp((far - e) / px + 0.5, 0.0, 1.0));
    let wood = mix(vec3(0.085, 0.150, 0.105), vec3(0.19, 0.27, 0.165), tex);
    c = mix(c, mix(vec3(0.36, 0.46, 0.50), wood, smoothstep(-0.03, 0.075, e) * 0.55 + 0.35), clamp((near - e) / px + 0.5, 0.0, 1.0));
    return c;
}

/// Low-detail surroundings seen in reflections. `rough` widens every transition.
fn reflected(d: vec3<f32>, rough: f32) -> vec3<f32> {
    let w = 0.012 + rough * 0.9;
    var c = sky_color(vec3(d.xy, max(d.z, 0.0)));
    let q = d.xy / (max(d.z, 0.0) + 0.35);
    c = mix(c, vec3(1.05, 1.06, 1.08), smoothstep(0.40, 0.75, noise(q * 1.7 + 5.0)) * 0.55 * smoothstep(0.05, 0.4, d.z));
    let a = normalize(d.xy + vec2(1e-5, 0.0));
    let line = 0.075 + 0.05 * noise(a * 9.0);
    c = mix(vec3(0.10, 0.135, 0.10), c, smoothstep(line - w, line + w, d.z));
    let road = mix(vec3(0.20, 0.205, 0.21), vec3(0.115, 0.118, 0.122), smoothstep(0.0, 0.7, -d.z));
    return mix(road, c, smoothstep(-w, w, d.z + 0.01));
}

fn ambient(n: vec3<f32>) -> vec3<f32> {
    let sky_part = mix(vec3(0.42, 0.46, 0.51), vec3(0.47, 0.57, 0.72), clamp(n.z, 0.0, 1.0));
    return mix(vec3(0.135, 0.13, 0.12), sky_part, smoothstep(-0.7, 0.75, n.z)) * 0.68;
}

// ---------------------------------------------------------------- lighting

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

struct Surface { color: vec3<f32>, rough: f32, metal: f32, coat: f32, ao: f32, glow: vec3<f32> }

const SUN = vec3<f32>(3.7, 3.35, 2.85);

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
    var c = s.color * (1.0 - s.metal) * (SUN * nl * lit / PI + ambient(n) * s.ao);
    c += f * reflected(r, s.rough * s.rough) * block * mix(1.0, 0.45, s.rough);
    c += f0 * min(lobe(n, v, s.rough), 24.0) * SUN * lit;
    if s.coat > 0.0 {
        let fc = (0.045 + 0.955 * grazing) * s.coat;
        c = c * (1.0 - fc) + fc * reflected(r, 0.0) * block * 1.15;
        c += s.coat * 0.05 * min(lobe(n, v, 0.09), 90.0) * SUN * lit;
    }
    return c + s.glow;
}

fn finish(c: vec3<f32>) -> vec3<f32> {
    let x = c * 0.92;
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3(0.0), vec3(1.0));
}

fn haze(c: vec3<f32>, p: vec3<f32>) -> vec3<f32> {
    let d = distance(p, g.eye.xyz);
    return mix(c, vec3(0.55, 0.66, 0.75), (1.0 - exp(-max(d - 15.0, 0.0) / 420.0)) * 0.75);
}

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
        s.glow = mix(s.glow, vec3(0.0), lamp) + vec3(2.3, 2.5, 2.8) * strip + vec3(0.42, 0.47, 0.54) * lens * lamp;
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

// ---------------------------------------------------------------- road

fn stripe(x: f32, center: f32, half: f32, px: f32) -> f32 {
    return clamp((half - abs(x - center)) / px + 0.5, 0.0, 1.0) * min(1.0, 2.0 * half / px);
}
/// Coverage of marks of width 2*half repeated every `period`.
fn repeated(x: f32, period: f32, half: f32, px: f32) -> f32 {
    let d = abs(fract(x / period + 0.5) - 0.5) * period;
    return mix(clamp((half - d) / px + 0.5, 0.0, 1.0), 2.0 * half / period, clamp(px / period * 1.5 - 0.3, 0.0, 1.0)) * min(1.0, 2.0 * half / px);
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
    let blades = noise(q * vec2(28.0, 34.0)) * (1.0 - smoothstep(0.01, 0.08, blur)) + 0.5 * smoothstep(0.01, 0.08, blur);
    let patch_tone = fbm(q * 0.22 + 9.0);
    var grass = mix(vec3(0.080, 0.125, 0.040), vec3(0.150, 0.175, 0.068), patch_tone);
    grass *= 0.72 + 0.56 * blades;
    grass = mix(vec3(0.19, 0.165, 0.12), grass, smoothstep(0.0, 0.7, abs(q.y) - edge));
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

fn ground(p: vec3<f32>, wx: vec2<f32>) -> Surface {
    let q = p.xy;
    var s: Surface;
    if g.bump.w > 0.5 { s = pad(q, wx); } else { s = road(q, wx); }

    // Contact shading below the car
    let d = q - g.car.xy;
    let c = vec2(d.x * g.car.z + d.y * g.car.w, -d.x * g.car.w + d.y * g.car.z);
    let mid = vec2((g.fit.x + g.fit.y) * 0.5, 0.0);
    let gap = box2(c - mid, vec2((g.fit.x - g.fit.y) * 0.5 + 0.72, 0.84), 0.35);
    s.ao = mix(0.16, 1.0, smoothstep(-0.42, 0.50, gap));
    for (var k = 0; k < 4; k++) {
        let t = vec2(select(g.fit.y, g.fit.x, k < 2), (f32(k & 1) - 0.5) * g.bump_y.z);
        let near = length((c - t) / vec2(0.21, 0.155));
        s.ao *= mix(0.25, 1.0, smoothstep(0.55, 1.45, near));
    }
    return s;
}

fn hump(p: vec3<f32>, wx: vec2<f32>, base: Surface) -> Surface {
    var s = base;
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

// ---------------------------------------------------------------- entry points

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

struct Output { @location(0) color: vec4<f32> }

@fragment fn fs_main(i: Varying, @builtin(front_facing) front: bool) -> Output {
    let kind = u32(i.data.x + 0.5);
    let px = max(0.5 * (length(dpdx(i.local)) + length(dpdy(i.local))), 1e-5);
    let gx = fwidth(i.data.z);
    let gv = fwidth(i.data.w);
    let wx = fwidth(i.world.xy);
    let v = normalize(g.eye.xyz - i.world);
    var n = normalize(i.normal);
    var alpha = 1.0;
    var s = Surface(i.color.rgb, i.color.a, i.data.y, 0.0, 1.0, vec3(0.0));

    switch kind {
        case K_BODY: {
            let body = shell(i, px, gx, gv);
            alpha = min(1.0 - body.glass, cover(opening(i.local), px));
            if alpha < 0.02 { discard; }
            if front { s = body.surface; }
            else {
                n = -n;
                s = Surface(vec3(0.045, 0.047, 0.052), 0.8, 0.0, 0.0, 0.45, vec3(0.0));
            }
        }
        case K_PAINT: {
            s.coat = 1.0;
            s.ao = mix(0.5, 1.0, smoothstep(0.2, 0.9, i.local.z));
            if dot(n, v) < 0.0 { n = -n; }
        }
        case K_GROUND: {
            // Cut out below the uneven road, so holes stay open.
            let q = i.world.xy;
            let inside = min(min(q.x - g.area.x, g.area.y - q.x), min(q.y - g.area.z, g.area.w - q.y));
            if g.road.x > 0.0 && inside > 0.5 * g.road.z { discard; }
            s = ground(i.world, wx);
        }
        case K_ROAD: { s = uneven(i.world, wx); }
        case K_BUMP: {
            s = hump(i.world, wx, ground(i.world, wx));
        }
        case K_LEAF: {
            let q = i.local * 6.0;
            let clump = noise(q.xz + q.y * 1.3 + i.data.z) * 0.45 + mix(noise(q.yz * 2.3 + q.x), 0.5, smoothstep(0.03, 0.10, px)) * 0.35 + mix(noise(q.xz * 4.1 - q.y), 0.5, smoothstep(0.012, 0.05, px)) * 0.20;
            let facing = abs(dot(n, v));
            alpha = clamp((facing + (clump - 0.5) * 1.7 - 0.22) * 6.0, 0.0, 1.0);
            if alpha < 0.05 { discard; }
            n = normalize(n + (vec3(clump, noise(q.xy * 1.9), noise(q.zy * 2.3)) - 0.5) * 1.1);
            s.color *= 0.25 + 1.5 * clump * clump + 0.35 * clump;
            s.ao = mix(0.55, 1.0, clamp(n.z * 0.5 + 0.5, 0.0, 1.0));
            // Light passing through the crown
            s.glow = s.color * vec3(0.28, 0.32, 0.12);
        }
        case K_BUILDING: {
            let along = select(i.local.x, i.local.y, abs(n.x) > 0.5);
            let bay = abs(fract(along / 2.4) - 0.5) * 2.4;
            let band = min(1.05 - bay, 0.62 - abs(i.local.z - 2.5));
            let glass = select(clamp(band / px + 0.5, 0.0, 1.0), 0.0, abs(n.z) > 0.5);
            s.color = mix(s.color * (0.94 + 0.06 * step(0.02, abs(fract(i.local.z / 1.2) - 0.5))), vec3(0.03, 0.045, 0.055), glass);
            s.rough = mix(s.rough, 0.1, glass);
            s.coat = glass;
        }
        case K_CABIN: { s.ao = 0.75; if dot(n, v) < 0.0 { n = -n; } }
        case K_WHEEL: {
            // Recessed parts receive less skylight.
            s.ao = mix(0.22, 0.95, smoothstep(-0.02, 0.10, abs(i.local.y))) ;
            if dot(n, v) < 0.0 { n = -n; }
        }
        default: { if dot(n, v) < 0.0 { n = -n; } }
    }
    let lit = sunlight(i.world, n, i.clip.xy);
    let c = haze(shade(s, n, v, lit), i.world);
    return Output(vec4(finish(c), alpha));
}

@fragment fn fs_glass(i: Varying, @builtin(front_facing) front: bool) -> Output {
    let px = max(0.5 * (length(dpdx(i.local)) + length(dpdy(i.local))), 1e-5);
    let gx = fwidth(i.data.z);
    let gv = fwidth(i.data.w);
    let body = shell(i, px, gx, gv);
    if body.glass < 0.02 || !front { discard; }
    let n = normalize(i.normal);
    let v = normalize(g.eye.xyz - i.world);
    let nv = clamp(dot(n, v), 0.0, 1.0);
    let f = 0.055 + 0.945 * pow(1.0 - nv, 5.0);
    let r = reflect(-v, n);
    var c = f * reflected(r, 0.0) + vec3(0.004, 0.006, 0.007);
    c += 0.05 * min(lobe(n, v, 0.06), 90.0) * SUN * sunlight(i.world, n, i.clip.xy);
    let alpha = clamp(body.tint + f, 0.0, 1.0);
    return Output(vec4(finish(c), alpha) * body.glass);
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

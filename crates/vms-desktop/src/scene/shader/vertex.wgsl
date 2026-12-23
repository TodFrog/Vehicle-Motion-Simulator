// Places for the meshes, the uneven road and the standing cars.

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
        let m = g.model[v.instance];
        if g.sweep.w > 0.5 {
            // Dividing by the squared scales keeps normals upright under unequal ones.
            n /= vec3(dot(m[0].xyz, m[0].xyz), dot(m[1].xyz, m[1].xyz), dot(m[2].xyz, m[2].xyz));
            n = normalize((m * vec4(n, 0.0)).xyz);
        } else {
            n = (m * vec4(n, 0.0)).xyz;
        }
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
/// Standing car of a map. The body is fitted to its wheelbase and box like in other.rs, and every
/// wheel is drawn about its own hub.
struct Standing {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) data: vec4<f32>,
    @location(4) at: vec4<f32>,     // x, y, cos yaw, sin yaw
    @location(5) scale: vec4<f32>,  // along, across, up, middle of the body
    @location(6) wheels: vec4<f32>, // front axle, rear axle, scale, tyre scale
    @location(7) paint: vec4<f32>,  // colour, half track
}
fn stand(v: Standing) -> Varying {
    var p = v.pos;
    var n = v.normal;
    let kind = u32(v.data.x + 0.5);
    if kind == K_WHEEL {
        let k = u32(v.data.z + 0.5) - 1u;
        let side = select(-1.0, 1.0, k % 2u == 0u);
        let size = vec3(v.wheels.z, v.wheels.w, v.wheels.z);
        let hub = v.scale.x * (select(v.wheels.y, v.wheels.x, k < 2u) - v.scale.w);
        n = normalize(n / size) * vec3(1.0, side, 1.0);
        p = vec3(hub, side * v.paint.w, g.style[S_AXLE].z * v.wheels.z) + p * size * vec3(1.0, side, 1.0);
    } else {
        let axle = g.style[S_AXLE].xy;
        if p.x > axle.x { p.x += v.wheels.x - axle.x; }
        else if p.x < axle.y { p.x += v.wheels.y - axle.y; }
        else { p.x = mix(v.wheels.y, v.wheels.x, (p.x - axle.y) / (axle.x - axle.y)); }
        p.x -= v.scale.w;
        p *= v.scale.xyz;
        n = normalize(n / v.scale.xyz);
    }
    let c = v.at.z;
    let s = v.at.w;
    var o: Varying;
    o.world = vec3(v.at.xy + vec2(p.x * c - p.y * s, p.x * s + p.y * c), p.z);
    o.normal = vec3(n.x * c - n.y * s, n.x * s + n.y * c, n.z);
    o.color = select(v.color, vec4(v.paint.rgb, v.color.a), kind == K_BODY || kind == K_PAINT);
    o.data = v.data;
    o.local = v.pos;
    return o;
}
@vertex fn vs_standing(v: Standing) -> Varying {
    var o = stand(v);
    o.clip = g.view_proj * vec4(o.world, 1.0);
    return o;
}
@vertex fn vs_standing_near(v: Standing) -> Varying {
    var o = stand(v);
    o.clip = g.light[0] * vec4(o.world, 1.0);
    return o;
}
@vertex fn vs_standing_far(v: Standing) -> Varying {
    var o = stand(v);
    o.clip = g.light[1] * vec4(o.world, 1.0);
    return o;
}
@fragment fn fs_shadow(i: Varying) {
    if u32(i.data.x + 0.5) == K_BODY && opening(i.local) < 0.0 { discard; }
}

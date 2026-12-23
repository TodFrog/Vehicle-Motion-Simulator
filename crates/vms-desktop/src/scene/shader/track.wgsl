// ---------------------------------------------------------------- wheel tracks

/// One piece of a wheel track between two rows: position and distance, then the direction to the
/// left, half width and time, then contact and the side of the vehicle.
@vertex fn vs_track(
    @builtin(vertex_index) index: u32,
    @location(0) a: vec4<f32>, @location(1) a2: vec4<f32>, @location(2) a3: vec2<f32>,
    @location(3) b: vec4<f32>, @location(4) b2: vec4<f32>, @location(5) b3: vec2<f32>,
) -> Varying {
    var corner = array<vec2<f32>, 6>(vec2(0.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(0.0, -1.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
    let c = corner[index];
    let r = mix(a, b, c.x);
    let r2 = mix(a2, b2, c.x);
    // Room beside the tyre for the snow it pushes out.
    let u = c.y * 1.45;
    var o: Varying;
    o.world = vec3(r.xy + r2.xy * r2.z * u, r.z + 0.005);
    o.normal = vec3(0.0, 0.0, 1.0);
    o.color = vec4(r2.xy, 0.0, 1.0);
    o.data = vec4(f32(K_TRACK), min(a3.x, b3.x), a3.y, r2.w);
    o.local = vec3(u, r.w, r2.z);
    o.clip = g.view_proj * vec4(o.world, 1.0);
    return o;
}

@fragment fn fs_track(i: Varying) -> Output {
    let wx = fwidth(i.world.xy);
    let q = i.world.xy;
    let u = i.local.x;
    let pu = fwidth(u);
    let ps = fwidth(i.local.y);
    let c = patchy(g.cover[select(1, 0, i.data.z > 0.0)].xyz, q);
    let age = max(g.weather.w - i.data.w, 0.0);
    // Water runs back, scratches on ice are faint and snow keeps the track.
    let keep = c.x * exp(-age / 2.5) * 0.85 + c.z * 0.40 + c.y;
    let inside = clamp((1.0 - abs(u)) / max(pu, 0.08) + 0.5, 0.0, 1.0);
    let berm = c.y * smoothstep(0.92, 1.10, abs(u)) * smoothstep(1.45, 1.20, abs(u));
    let alpha = clamp(max(inside * keep, berm * 0.8), 0.0, 1.0) * i.data.y;
    if alpha < 0.01 { discard; }
    var s: Surface;
    if g.bump.z > 0.0 && bump_height(q).x > 0.0 { s = hump(i.world, wx); } else { s = plain(q, wx); }
    // Blocks of the tread, averaged before they alias
    let slant = i.local.y / 0.055 + abs(u) * 0.9;
    let block = mix(smoothstep(0.30, 0.42, abs(fract(slant) - 0.5) * 2.0), 0.7, clamp(ps / 0.03, 0.0, 1.0));
    let rib = mix(smoothstep(0.10, 0.22, abs(fract(u * 2.0 + 0.25) - 0.5) * 2.0), 0.8, clamp(pu / 0.3, 0.0, 1.0));
    let press = inside * mix(0.55, 1.0, block * rib);
    s = contact(covered(s, q, wx, c, press), q);
    // The walls of the track catch the light.
    let wall = c.y * (smoothstep(0.70, 0.95, abs(u)) - 1.6 * smoothstep(1.02, 1.25, abs(u))) * sign(u) * 0.75;
    let n = normalize(vec3(0.0, 0.0, 1.0) - vec3(i.color.xy * wall + tilt, 0.0));
    let v = normalize(g.eye.xyz - i.world);
    s.ao *= 1.0 - 0.22 * inside * c.y;
    var color = shade(s, n, v, sunlight(i.world, n, i.clip.xy));
    color = haze(mirrored(color, s, i.world, n, v), i.world);
    return Output(vec4(finish(color), 1.0) * alpha);
}

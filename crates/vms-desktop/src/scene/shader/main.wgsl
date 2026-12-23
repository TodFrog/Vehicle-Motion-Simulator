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
            var body = shell(i, px, gx, gv);
            if g.sweep.w > 1.5 {
                // Standing cars have no cabin, so their windows are dark and closed.
                body.surface.color = mix(body.surface.color, vec3(0.012, 0.015, 0.018), body.glass);
                body.surface.metal *= 1.0 - body.glass;
                body.surface.rough = mix(body.surface.rough, 0.06, body.glass);
                body.surface.coat = mix(body.surface.coat, 1.0, body.glass);
                body.glass = 0.0;
            }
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
            s = contact(covered(hump(i.world, wx), i.world.xy, wx, condition(i.world.xy), 0.0), i.world.xy);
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
            let white = snowy() * smoothstep(0.0, 0.7, n.z + 0.4 * (clump - 0.5));
            s.color = mix(s.color, vec3(0.74, 0.79, 0.86), 0.85 * white);
            // Light passing through the crown
            s.glow = s.color * vec3(0.28, 0.32, 0.12) * (1.0 - white);
        }
        case K_BUILDING: {
            let along = select(i.local.x, i.local.y, abs(n.x) > 0.5);
            let bay = abs(fract(along / 2.4) - 0.5) * 2.4;
            let band = min(1.05 - bay, 0.62 - abs(i.local.z - 2.5));
            let glass = select(clamp(band / px + 0.5, 0.0, 1.0), 0.0, abs(n.z) > 0.5);
            s.color = mix(s.color * (0.94 + 0.06 * step(0.02, abs(fract(i.local.z / 1.2) - 0.5))), vec3(0.03, 0.045, 0.055), glass);
            s.rough = mix(s.rough, 0.1, glass);
            s.coat = glass;
            s.color = mix(s.color, vec3(0.77, 0.82, 0.89), snowy() * smoothstep(0.5, 0.9, n.z));
        }
        case K_CABIN: { s.ao = 0.75; if dot(n, v) < 0.0 { n = -n; } }
        case K_WHEEL: {
            // Recessed parts receive less skylight.
            s.ao = mix(0.22, 0.95, smoothstep(-0.02, 0.10, abs(i.local.y))) ;
            if dot(n, v) < 0.0 { n = -n; }
        }
        case K_FITTING: { if dot(n, v) < 0.0 { n = -n; } }
        default: {
            if dot(n, v) < 0.0 { n = -n; }
            s.color = mix(s.color, vec3(0.77, 0.82, 0.89), 0.9 * snowy() * smoothstep(0.5, 0.9, n.z));
        }
    }
    n = normalize(n - vec3(tilt, 0.0));
    let lit = sunlight(i.world, n, i.clip.xy);
    var c = shade(s, n, v, lit);
    if kind == K_GROUND || kind == K_ROAD || kind == K_BUMP { c = mirrored(c, s, i.world, n, v); }
    c = haze(c, i.world);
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
    c += 0.05 * min(lobe(n, v, 0.06), 90.0) * sun() * sunlight(i.world, n, i.clip.xy);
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

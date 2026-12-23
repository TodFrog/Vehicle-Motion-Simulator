// ---------------------------------------------------------------- falling rain and snow

/// A function of the simulation time only, so a paused or repeated moment looks the same.
@fragment fn fs_fall(i: SkyVarying) -> Output {
    let aspect = length(g.right.xyz) / length(g.up.xyz);
    let p = vec2(i.ndc.x * aspect, i.ndc.y);
    let px = fwidth(p.y);
    let t = g.weather.w;
    // Looking straight down, drops come towards the camera instead of crossing the view.
    let level = 1.0 - smoothstep(0.75, 0.98, abs(g.forward.z));
    var sum = 0.0;
    if g.weather.y > 0.0 {
        for (var k = 0; k < 3; k++) {
            let f = f32(k);
            let size = 9.0 + 8.0 * f;
            let u = vec2(p.x + p.y * 0.07, p.y) * size + vec2(f * 13.7, 0.0);
            let column = floor(u.x * 2.0);
            let y = u.y * 0.16 + t * (3.1 + 0.6 * hash(vec2(column, f))) + hash(vec2(column, f + 5.0)) * 9.0;
            let drop = hash(vec2(column, floor(y) + f * 31.0));
            let x = fract(u.x * 2.0) - 0.2 - 0.6 * hash(vec2(column + 7.0, floor(y)));
            let wide = max(0.018, 0.9 * px * size * 2.0);
            let part = fract(y);
            sum += step(0.45, drop) * smoothstep(wide, 0.0, abs(x)) * smoothstep(0.05, 0.35, part) * smoothstep(0.60, 0.50, part) * (0.26 - 0.05 * f);
        }
        sum *= g.weather.y * mix(0.25, 1.0, level);
    }
    if g.weather.z > 0.0 {
        var flakes = 0.0;
        for (var k = 0; k < 4; k++) {
            let f = f32(k);
            let size = 3.5 + 3.2 * f;
            let fall = t * (1.25 + 0.2 * f) * mix(0.25, 1.0, level);
            let u = vec2(p.x + 0.10 * sin(t * 0.9 + f * 2.0 + p.y), p.y) * size + vec2(f * 9.1 + t * 0.35, fall);
            let cell = floor(u);
            let at = fract(u) - 0.25 - 0.5 * vec2(hash(cell + f * 17.0), hash(cell + f * 29.0 + 3.0));
            let r = max(0.045 + 0.045 * hash(cell + 11.0), 1.2 * px * size);
            flakes += step(0.35, hash(cell + f * 7.0 + 23.0)) * smoothstep(r, r * 0.35, length(at)) * (0.75 - 0.12 * f);
        }
        sum = max(sum, flakes * g.weather.z);
    }
    let alpha = clamp(sum, 0.0, 0.85);
    return Output(vec4(vec3(0.90, 0.93, 0.96) * alpha, alpha));
}

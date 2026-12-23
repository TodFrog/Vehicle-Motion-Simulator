// ---------------------------------------------------------------- roads of a map
//
// Drawn flat into `layer` before the scene, one kind of area after the other for all roads, so
// crossing and touching roads join up and nothing depends on their order.

struct Lane {
    @builtin(position) clip: vec4<f32>,
    @location(0) at: vec2<f32>,  // along the piece and to its left
    @location(1) @interpolate(flat) form: vec4<f32>,
    @location(2) @interpolate(flat) cut: vec4<f32>,
    @location(3) @interpolate(flat) half: f32,
}

/// Corner of the rectangle around a piece, without its parts far from the camera.
fn lane(index: u32, line: vec4<f32>, low: f32, high: f32, side: f32) -> Lane {
    var corner = array<vec2<f32>, 6>(vec2(0.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(0.0, -1.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
    let c = corner[index % 6u];
    let u = normalize(line.zw - line.xy);
    let near = dot(g.eye.xy - line.xy, u);
    let along = clamp(select(low, high, c.x > 0.5), near - 1200.0, near + 1200.0);
    var o: Lane;
    o.at = vec2(along, c.y * side);
    o.clip = g.view_proj * vec4(line.xy + u * along + vec2(-u.y, u.x) * o.at.y, 0.0, 1.0);
    return o;
}

@vertex fn vs_lane(@builtin(vertex_index) index: u32, @location(0) line: vec4<f32>, @location(1) form: vec4<f32>) -> Lane {
    let room = form.x + 0.6;
    let long = distance(line.xy, line.zw);
    var o = lane(index, line, -room, long + room, room);
    o.form = vec4(long, form.yz, 0.0);
    o.half = form.x;
    return o;
}

/// Part of a pixel covered by the piece, wider by `grow` on every side.
fn paved(i: Lane, grow: f32) -> f32 {
    let w = max(fwidth(i.at), vec2(1e-5));
    let beyond = max(-i.at.x, i.at.x - i.form.x);
    let square = select(i.form.z, i.form.y, i.at.x < 0.5 * i.form.x) > 0.5;
    let half = i.half + grow;
    var d: f32;
    var px: f32;
    if square || beyond <= 0.0 {
        let side = abs(i.at.y) - half;
        d = side;
        px = w.y;
        // A free end is cut straight.
        if square && beyond - grow > side { d = beyond - grow; px = w.x; }
    } else {
        let r = max(length(vec2(beyond, i.at.y)), 1e-4);
        d = r - half;
        px = (w.x * beyond + w.y * abs(i.at.y)) / r;
    }
    return clamp(0.5 - d / px, 0.0, 1.0) * min(1.0, 2.0 * half / w.y);
}
@fragment fn fs_shoulder(i: Lane) -> @location(0) vec4<f32> { return vec4(0.0, 0.0, 0.0, 1.0) * paved(i, 0.35); }
@fragment fn fs_edge(i: Lane) -> @location(0) vec4<f32> { return vec4(0.0, 1.0, 0.0, 1.0) * paved(i, 0.0); }
@fragment fn fs_paved(i: Lane) -> @location(0) vec4<f32> { return vec4(1.0, 0.0, 0.0, 1.0) * paved(i, -min(0.12, 0.2 * i.half)); }

@vertex fn vs_mark(
    @builtin(vertex_index) index: u32,
    @location(0) line: vec4<f32>, @location(1) cut: vec4<f32>, @location(2) form: vec4<f32>, @location(3) wide: vec4<f32>,
) -> Lane {
    let half = wide.x;
    var o = lane(index, line, cut.x - abs(cut.z) * half, cut.y + abs(cut.w) * half, half);
    o.form = form;
    o.cut = cut;
    o.half = half;
    return o;
}

/// Lane lines and arrows for right-hand traffic. Forward lanes are on the right.
@fragment fn fs_mark(i: Lane) -> @location(0) vec4<f32> {
    let w = max(fwidth(i.at), vec2(1e-5));
    let t = i.at.y;
    // Pieces of one road meet on the bisector of their bend.
    if i.at.x < i.cut.x + i.cut.z * t || i.at.x > i.cut.y - i.cut.w * t { discard; }
    let one_way = i.form.w < 0.0;
    let count = abs(i.form.w);
    let forward = select(ceil(count * 0.5), count, one_way);
    let wide = 2.0 * i.half / count;
    let s = i.form.x + i.at.x;
    let from_right = (t + i.half) / wide;
    let k = round(from_right);
    var white = 0.0;
    var yellow = 0.0;
    if k > 0.5 && k < count - 0.5 {
        let d = (from_right - k) * wide;
        if k == forward {
            if count > 3.5 { yellow = max(stripe(d, 0.13, 0.055, w.y), stripe(d, -0.13, 0.055, w.y)); }
            else { yellow = stripe(d, 0.0, 0.07, w.y); }
        } else {
            // Only whole dashes, 3 m of every 8 m
            let dash = (floor(s / 8.0) + 0.5) * 8.0;
            if dash - 1.5 > i.form.y && dash + 1.5 < i.form.z {
                white = stripe(d, 0.0, 0.065, w.y) * repeated(s - 4.0, 8.0, 1.5, w.x);
            }
        }
    }
    // One arrow in the middle of a short stretch, otherwise one every 48 m
    let clear = i.form.z - i.form.y;
    let middle = select((floor(s / 48.0) + 0.5) * 48.0, 0.5 * (i.form.y + i.form.z), clear < 60.0);
    if middle - i.form.y > 4.0 && i.form.z - middle > 4.0 {
        let j = clamp(floor(from_right), 0.0, count - 1.0);
        let size = min(1.0, wide / 3.0);
        let x = (from_right - j - 0.5) * wide / size;
        let y = (s - middle) * select(-1.0, 1.0, j < forward) / size;
        let p = w / size;
        let shaft = clamp((0.08 - abs(x)) / p.y + 0.5, 0.0, 1.0) * min(1.0, 0.16 / p.y) * clamp((min(y + 2.2, 0.75 - y)) / p.x + 0.5, 0.0, 1.0);
        let head = clamp((0.46 * (2.2 - y) / 1.5 - abs(x)) / (p.y + 0.31 * p.x) + 0.5, 0.0, 1.0) * clamp((y - 0.7) / p.x + 0.5, 0.0, 1.0);
        white = max(white, max(shaft, head) * (1.0 - smoothstep(0.5, 1.6, max(p.x * 0.4, p.y))));
    }
    return vec4(0.0, white * (1.0 - yellow), yellow, white + yellow - white * yellow);
}

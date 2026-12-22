// f32 quarter-car RK4. One invocation advances one trajectory by one interval.
// Equations and sampling follow vms-engine and quarter.rs.

struct Packet {
    // Mass-normalised: ks/ms, cs/ms, ks/mu, cs/mu.
    suspension: vec4<f32>,
    // kt [N/m], 1/mu [1/kg], static load [N], bump height [m].
    tire: vec4<f32>,
    // Bump start in half ticks is start_whole + start_part.
    start_whole: u32,
    start_part: f32,
    // Bump fraction per half tick.
    rate: f32,
    pad: u32,
}

struct Record {
    state: vec4<f32>,
    // |az|, |heave|, |compression|, min Fz.
    metrics: vec4<f32>,
    completed: u32,
    failed: u32,
    pad: vec2<u32>,
}

struct Interval {
    count: u32,
    start: u32,
    end: u32,
    dt: f32,
    half_dt: f32,
    sixth_dt: f32,
    pad: vec2<u32>,
}

@group(0) @binding(0) var<storage, read> packets: array<Packet>;
@group(0) @binding(1) var<storage, read_write> records: array<Record>;
@group(0) @binding(2) var<uniform> interval: Interval;

// h sin^2(pi p). The polynomial avoids the driver-dependent accuracy of sin()
// and the cancellation in 1 - cos(). Series error is below 6e-8 on [0, pi/2].
fn road(p: Packet, half_tick: u32) -> f32 {
    let position = (f32(i32(half_tick) - i32(p.start_whole)) - p.start_part) * p.rate;
    if !(position > 0.0 && position < 1.0) {
        return 0.0;
    }
    let x = 3.14159265 * min(position, 1.0 - position);
    let y = x * x;
    let s = x * (1.0 + y * (-1.0 / 6.0 + y * (1.0 / 120.0 + y * (-1.0 / 5040.0
        + y * (1.0 / 362880.0 - y / 39916800.0)))));
    return p.tire.w * s * s;
}

// Tire load change from static, limited to loss of contact. Working with the
// change avoids subtracting two large loads.
fn load_change(p: Packet, wheel_z: f32, z: f32) -> f32 {
    let elastic = p.tire.x * (z - wheel_z);
    return select(elastic, -p.tire.z, elastic <= -p.tire.z);
}

// State and rate order: body z, body vz, wheel z, wheel vz.
fn derivative(p: Packet, s: vec4<f32>, load: f32) -> vec4<f32> {
    let d = s.z - s.x;
    let v = s.w - s.y;
    return vec4(
        s.y,
        p.suspension.x * d + p.suspension.y * v,
        s.w,
        load * p.tire.y - (p.suspension.z * d + p.suspension.w * v),
    );
}

// Exponent test in integers: compilers may assume floats are finite.
fn bad(v: vec4<f32>) -> bool {
    return any((bitcast<vec4<u32>>(v) & vec4(0x7f800000u)) == vec4(0x7f800000u));
}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    if index >= interval.count {
        return;
    }
    let p = packets[index];
    var s = vec4(0.0);
    var m = vec4(0.0, 0.0, 0.0, p.tire.z);
    if interval.start > 0u {
        if records[index].failed != 0u {
            return;
        }
        s = records[index].state;
        m = records[index].metrics;
    }

    var tick = interval.start;
    var failed = 0u;
    var z0 = road(p, 2u * tick);
    loop {
        let load = load_change(p, s.z, z0);
        let k1 = derivative(p, s, load);
        let seen = vec4(k1.y, s.x, s.z - s.x, p.tire.z + load);
        if bad(s) || bad(seen) {
            failed = 1u;
            break;
        }
        // At an interval boundary this repeats the same observation harmlessly.
        m = vec4(max(m.xyz, abs(seen.xyz)), min(m.w, seen.w));
        if tick >= interval.end {
            break;
        }
        let z1 = road(p, 2u * tick + 1u);
        let z2 = road(p, 2u * tick + 2u);
        let s2 = s + interval.half_dt * k1;
        let k2 = derivative(p, s2, load_change(p, s2.z, z1));
        let s3 = s + interval.half_dt * k2;
        let k3 = derivative(p, s3, load_change(p, s3.z, z1));
        let s4 = s + interval.dt * k3;
        let k4 = derivative(p, s4, load_change(p, s4.z, z2));
        s += interval.sixth_dt * (k1 + 2.0 * (k2 + k3) + k4);
        z0 = z2;
        tick += 1u;
    }
    records[index].state = s;
    records[index].metrics = m;
    records[index].completed = tick;
    records[index].failed = failed;
}

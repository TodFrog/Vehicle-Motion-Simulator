// One lane per vehicle. vec4 wheel order is FL, FR, RL, RR.
// Each vec3 occupies a full 16-byte slot in storage (see Record in lib.rs).
struct State {
    pos: vec3f,
    attitude: vec3f,
    z: vec4f,
    angle: vec4f,
    v: vec3f,
    rate: vec3f,
    vz: vec4f,
    spin: vec4f,
}

struct Record {
    state: State,
    peaks: vec4f,
    min_fz: f32,
    compression: f32,
    completed: u32,
    failed: u32,
    fractional_motion: vec4f,
    fractional_angle: vec4f,
}

struct Interval {
    count: u32,
    start: u32,
    ticks: u32,
    step_us: u32,
}

struct Sample {
    d: State,
    spin_slope: vec4f,
    fz: vec4f,
    compression: vec4f,
}

@group(0) @binding(0) var<storage,read> cases: array<Packet>;
@group(0) @binding(1) var<storage,read_write> records: array<Record>;
@group(0) @binding(2) var<uniform> cfg: Interval;

fn advance(s: State, d: State, h: f32) -> State {
    return State(
        s.pos + h*d.pos, s.attitude + h*d.attitude,
        s.z + h*d.z, s.angle + h*d.angle,
        s.v + h*d.v, s.rate + h*d.rate,
        s.vz + h*d.vz, s.spin + h*d.spin
    );
}

fn max4(x: vec4f) -> f32 {
    return max(max(x.x, x.y), max(x.z, x.w));
}

fn min4(x: vec4f) -> f32 {
    return min(min(x.x, x.y), min(x.z, x.w));
}

fn valid(s: State) -> bool {
    let limit = vec4f(1e12);
    return all(abs(s.pos) < limit.xyz) && all(abs(s.attitude) < limit.xyz) &&
        all(abs(s.z) < limit) && all(abs(s.angle) < limit) &&
        all(abs(s.v) < limit.xyz) && all(abs(s.rate) < limit.xyz) &&
        all(abs(s.vz) < limit) && all(abs(s.spin) < limit);
}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3u) {
    let id = gid.x;
    if id >= cfg.count { return; }
    let c = cases[id];
    var out: Record;
    if cfg.start == 0u {
        out.state = initial(c);
        let speed = out.state.v.x;
        out.fractional_motion.z = speed - round(speed*32.)/32.;
        out.min_fz = 1e30;
    } else {
        out = records[id];
        if out.failed != 0u || out.completed != cfg.start { return; }
    }

    let h = f32(cfg.step_us)*1e-6;
    let end = cfg.start + cfg.ticks;
    // Reuse each tick's observation as k1. At chunk boundaries the same
    // observation is repeated; the reductions below are idempotent.
    for (var i = cfg.start; ; i++) {
        let s = out.state;
        let t = f32(i)*h;
        let sample0 = evaluate(c, s, t);
        var k1 = sample0.d;
        if !valid(s) || !valid(k1) || !in_range(s) || !all(abs(sample0.fz) < vec4f(1e12)) ||
            !all(abs(sample0.compression) < vec4f(1e12)) {
            out.failed = 1u;
            break;
        }
        out.peaks = max(out.peaks, abs(vec4f(s.pos.z, s.attitude.xy, k1.v.z)));
        out.min_fz = min(out.min_fz, min4(sample0.fz));
        out.compression = max(out.compression, max4(abs(sample0.compression)));
        if i == end { break; }
        // Two-stage W-method. Only wheel spins have non-unit scaling.
        let scale = 1.0 / (1.0 - c.constants.y*h*sample0.spin_slope);
        k1.spin *= scale;
        let second = evaluate(c, advance(s, k1, h), t+h).d;
        var k2 = advance(second, k1, -2.0);
        k2.spin *= scale;
        let twice = advance(k2, k1, 3.0);
        out.state = advance(s, twice, h*0.5);

        // Sum small increments against a bounded remainder, not a large
        // absolute position, speed or spin angle. Recover the coarse part
        // by rounding to the same binary grid used for the previous carry.
        let motion = vec4f(s.pos.xy, s.v.xy);
        let coarse = round((motion - out.fractional_motion)*32.)/32.;
        let small = out.fractional_motion + vec4f(twice.pos.xy, twice.v.xy)*(h*0.5);
        let carry = round(small*32.)/32.;
        out.fractional_motion = small - carry;
        let updated = (coarse + carry) + out.fractional_motion;
        out.state.pos = vec3f(updated.xy, out.state.pos.z);
        out.state.v = vec3f(updated.zw, out.state.v.z);

        let whole = round((s.angle - out.fractional_angle)*8.)/8.;
        let angle = out.fractional_angle + twice.angle*(h*0.5);
        let turns = round(angle*8.)/8.;
        out.fractional_angle = angle - turns;
        out.state.angle = (whole + turns) + out.fractional_angle;
        out.completed = i+1u;
    }
    records[id] = out;
}

// Matched to Packet in model.rs and vms-vehicle/MODEL.md.
struct Packet {
    geometry: vec4f, // a, b, half track, CG height above wheel centre
    wheel: vec4f, // sprung mass, single unsprung mass, radius, spin inertia
    inertia: vec4f, // roll, pitch, yaw, slip speed regularizer
    suspension: vec4f, // spring, damper, tire stiffness, friction
    stiffness: vec4f, // longitudinal, front and rear cornering, initial speed
    road: vec4f, // distance, length, left and right amplitude
    controls: vec4f, // start, duration, front and rear steer
    torque: vec4f, // front, rear, brake, brake spin regularizer
    constants: vec4f, // gravity, gamma, road wavenumber, spare
}

fn initial(c: Packet) -> State {
    var s: State;
    s.v.x = c.stiffness.w;
    s.spin = vec4f(s.v.x / c.wheel.z);
    return s;
}

fn in_range(s: State) -> bool {
    return abs(s.pos.z) <= 0.5 && all(abs(s.attitude.xy) <= vec2f(0.2)) &&
        all(abs(s.z) <= vec4f(0.5)) && all(abs(s.v) <= vec3f(100.,100.,10.)) &&
        all(abs(s.rate) <= vec3f(10.)) && all(abs(s.vz) <= vec4f(20.)) &&
        all(abs(s.spin) <= vec4f(1000.));
}

fn sum4(x: vec4f) -> f32 {
    return x.x + x.y + x.z + x.w;
}

fn evaluate(c: Packet, s: State, time: f32) -> Sample {
    let a = c.geometry.x;
    let b = c.geometry.y;
    let y0 = c.geometry.z;
    let lever = c.geometry.w;
    let x = vec4f(a,a,-b,-b);
    let y = vec4f(y0,-y0,y0,-y0);
    let ms = c.wheel.x;
    let mw = c.wheel.y;
    let radius = c.wheel.z;
    let gravity = c.constants.x;
    let mu = c.suspension.w;
    let vx = s.v.x;
    let vy = s.v.y;
    let p = s.rate.x;
    let q = s.rate.y;
    let r = s.rate.z;
    let sy = sin(s.attitude.z);
    let cy = cos(s.attitude.z);

    let phase = clamp((time - c.controls.x) / c.controls.y, 0., 1.);
    let ramp = phase*phase*(3. - 2.*phase);
    let steer = ramp*c.controls.zw;
    let sn = sin(steer).xxyy;
    let cs = cos(steer).xxyy;

    // Bump under each wheel, referenced to front axle at t=0.
    let e = s.pos.x + x*cy - y*sy - a - c.road.x;
    let amp = select(vec4f(0.), c.road.zwzw, (e > vec4f(0.)) & (e < vec4f(c.road.y)));
    let wave = c.constants.z;
    let arg = wave*clamp(e,vec4f(0.),vec4f(c.road.y));
    let road = amp*(1. - cos(arg));
    let slope = amp*wave*sin(arg);
    let fs0 = 0.5*ms*gravity*vec4f(b,b,a,a)/(a+b);
    let fz0 = fs0 + mw*gravity;
    let compression = s.z - (s.pos.z + y*s.attitude.x - x*s.attitude.y);
    let speed = s.vz - (s.v.z + y*p - x*q);
    let dfs = c.suspension.x*compression + c.suspension.y*speed;
    let dfz = max(c.suspension.z*(road - s.z), -fz0);
    let fz = fz0 + dfz;

    // Wheel-frame brush forces and brake torque relative to body motion.
    let ux = vx - y*r - lever*q;
    let uy = vy + x*r + lever*p;
    let along = ux*cs + uy*sn;
    let across = -ux*sn + uy*cs + radius*(p*cs + q*sn);
    let speed_ref = sqrt(along*along + c.inertia.w*c.inertia.w);
    let nx = c.stiffness.x*((s.spin*radius - along)/speed_ref)/mu;
    let ny = c.stiffness.yyzz*(-across/speed_ref)/mu;
    let demand = sqrt(nx*nx + ny*ny);
    let secant = select(1./max(demand,vec4f(3.)), 1. - demand/3. + demand*demand/27., demand < vec4f(3.));
    let grip = mu*fz*secant;
    let fl = grip*nx;
    let ft = grip*ny;
    let relative = s.spin - (q*cs - p*sn);
    let brake = ramp*c.torque.z/sqrt(relative*relative + c.torque.w*c.torque.w);
    let torque = ramp*c.torque.xxyy - brake*relative;
    let hx = fl*cs - ft*sn - fz*slope*cy;
    let hy = fl*sn + ft*cs + fz*slope*sy;
    let fs = sum4(fs0 + dfs);
    let roll = sum4(y*dfs + lever*hy + radius*ft*cs + torque*sn)
        + s.attitude.x*(lever*fs + radius*sum4(fz));
    let pitch = sum4(-x*dfs - lever*hx + radius*ft*sn - torque*cs)
        + s.attitude.y*lever*fs;
    let yaw = sum4(x*hy - y*hx);

    // Coupled body accelerations, eliminating lateral acceleration last.
    let m4 = 4.*mw;
    let mass = ms + m4;
    let offset = 2.*mw*(a-b);
    let px = m4*(vx - lever*q);
    let py = m4*(vy + lever*p) + offset*r;
    let couple = m4*lever;
    let bx = sum4(hx) + r*(ms*vy + py);
    let bq = pitch - lever*r*py;
    let inertia = c.inertia.y + couple*lever;
    let det2 = mass*inertia - couple*couple;
    let dvx = (inertia*bx + couple*bq)/det2;
    let dq = (couple*bx + mass*bq)/det2;
    let by = sum4(hy) - r*(ms*vx + px);
    let bp = roll - lever*r*px;
    let br = yaw - offset*r*(vx - lever*q);
    let m22 = c.inertia.x + couple*lever - couple*couple/mass;
    let m23 = offset*lever - couple*offset/mass;
    let m33 = c.inertia.z + 2.*mw*(a*a + b*b + 2.*y0*y0) - offset*offset/mass;
    let cp = bp - couple*by/mass;
    let cr = br - offset*by/mass;
    let det3 = m22*m33 - m23*m23;
    let dp = (m33*cp - m23*cr)/det3;
    let dr = (m22*cr - m23*cp)/det3;
    let dvy = (by - couple*dp - offset*dr)/mass;
    let dvz = sum4(dfs)/ms;

    let d = State(
        vec3f(vx*cy - vy*sy, vx*sy + vy*cy, s.v.z),
        s.rate, s.vz, s.spin,
        vec3f(dvx,dvy,dvz), vec3f(dp,dq,dr),
        (dfz - dfs)/mw, (torque - radius*fl)/c.wheel.w
    );
    let spin_slope = -(fz*secant*c.stiffness.x*radius*radius/speed_ref + brake)/c.wheel.w;
    return Sample(d,spin_slope,fz,compression);
}

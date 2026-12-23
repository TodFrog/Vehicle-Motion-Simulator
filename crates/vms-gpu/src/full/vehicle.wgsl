// One lane per vehicle. vec4 wheel order is FL, FR, RL, RR.
// Each vec3 occupies a full 16-byte slot in storage (see Record in lib.rs).
override ADVANCED: bool = false;
override PROGRAMMED: bool = false;
override SPIN_FLOOR: f32;
override TORQUE_CAP: f32;
// Model range, see `bound` in vms-vehicle.
override MAX_HEAVE: f32;
override MAX_TILT: f32;
override MAX_WHEEL_HEAVE: f32;
override MAX_SPEED: f32;
override MAX_HEAVE_SPEED: f32;
override MAX_RATE: f32;
override MAX_WHEEL_HEAVE_SPEED: f32;
override MAX_SPIN: f32;
override MAX_TIRE: f32;
override STOP_DEPTH: f32;
override SMALL_SLIP: f32;
// When a tick is split, see `split` in vms-vehicle.
override SPLIT_STIFF: f32;
override SPLIT_CHANGE: f32;
override SPLIT_COUPLING: f32;
override SPLIT_SLOPE: f32;

struct State {
    pos: vec3f,
    attitude: vec3f,
    z: vec4f,
    angle: vec4f,
    v: vec3f,
    rate: vec3f,
    vz: vec4f,
    spin: vec4f,
    tire_x: vec4f,
    tire_y: vec4f,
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
    intervals_at_limit: u32,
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
    spin_deflection: vec4f,
    deflection_spin: vec4f,
    decay_x: vec4f,
    decay_y: vec4f,
    fz: vec4f,
    compression: vec4f,
    step_error: u32,
}

@group(0) @binding(0) var<storage,read> cases: array<Packet>;
@group(0) @binding(1) var<storage,read_write> records: array<Record>;
@group(0) @binding(2) var<uniform> cfg: Interval;

@group(0) @binding(3) var<storage,read> nodes: array<vec4f>;
@group(0) @binding(4) var<storage,read> programs: array<Program>;

// One lane of the two-track road, returning (elevation, dz/dX).
fn hermite(distance: f32, dx: f32, lane: u32) -> vec2f {
    if distance < 0. { return vec2f(0.); }
    let last = arrayLength(&nodes) - 1u;
    let cell = distance / dx;
    if cell >= f32(last) { return vec2f(nodes[last][lane], 0.); }
    let i = min(u32(cell), last - 1u);
    let t = cell - f32(i);
    let left = nodes[i];
    let right = nodes[i+1u];
    let dz = right[lane] - left[lane];
    let m0 = left[lane+1u] * dx;
    let m1 = right[lane+1u] * dx;
    let c2 = 3.*dz - 2.*m0 - m1;
    let c3 = m0 + m1 - 2.*dz;
    return vec2f(left[lane] + t*(m0 + t*(c2 + t*c3)),
        (m0 + t*(2.*c2 + t*3.*c3))/dx);
}

fn advance(s: State, d: State, h: f32) -> State {
    return State(
        s.pos + h*d.pos, s.attitude + h*d.attitude,
        s.z + h*d.z, s.angle + h*d.angle,
        s.v + h*d.v, s.rate + h*d.rate,
        s.vz + h*d.vz, s.spin + h*d.spin,
        s.tire_x + h*d.tire_x, s.tire_y + h*d.tire_y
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
        all(abs(s.vz) < limit) && all(abs(s.spin) < limit) &&
        all(abs(s.tire_x) < limit) && all(abs(s.tire_y) < limit);
}

fn solve(c: Packet, sample0: Sample, rhs: State, g: f32) -> State {
    var k = rhs;
    let m11 = 1. - g*sample0.spin_slope;
    if ADVANCED && c.enabled.x > 0. {
        let m12 = -g*sample0.spin_deflection;
        let m21 = -g*sample0.deflection_spin;
        let m22 = 1. + g*sample0.decay_x;
        let det = m11*m22 - m12*m21;
        k.spin = (m22*rhs.spin - m12*rhs.tire_x)/det;
        k.tire_x = (m11*rhs.tire_x - m21*rhs.spin)/det;
        k.tire_y = rhs.tire_y/(1. + g*sample0.decay_y);
    } else {
        k.spin *= 1. / m11;
    }
    return k;
}

// Match integrate in ros2w.rs: inspect the uncommitted predictor only. Each
// rejection halves the span on the fixed dyadic grid.
override SUBDIVISIONS: u32 = 64u;

fn needs_split(a: Sample, b: Sample, h: f32) -> bool {
    let mx = max(a.decay_x,b.decay_x);
    let my = max(a.decay_y,b.decay_y);
    let stiff_x = h*mx > vec4f(SPLIT_STIFF);
    let stiff_y = h*my > vec4f(SPLIT_STIFF);
    let change_x = abs(a.decay_x-b.decay_x) > SPLIT_CHANGE*mx;
    let change_y = abs(a.decay_y-b.decay_y) > SPLIT_CHANGE*my;
    let load = abs(a.fz-b.fz) > SPLIT_CHANGE*max(a.fz,b.fz);
    let arm = abs(a.deflection_spin-b.deflection_spin) > vec4f(SPLIT_COUPLING);
    let spin = h*abs(a.spin_slope-b.spin_slope) > vec4f(SPLIT_SLOPE);
    return any((stiff_x & change_x) | (stiff_y & change_y)
        | ((stiff_x | stiff_y) & (load | arm)) | spin);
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

    let dt = f32(cfg.step_us)*1e-6;
    let adaptive = ADVANCED && c.enabled.x > 0.;
    let slice = dt/f32(SUBDIVISIONS);
    var at = 0u;
    var limited = false;
    var span = SUBDIVISIONS;
    let end = cfg.start + cfg.ticks;
    // Reuse each tick's observation as k1. At chunk boundaries the same
    // observation is repeated; the reductions below are idempotent.
    for (var i = cfg.start; ; ) {
        let s = out.state;
        let t = f32(i)*dt + f32(at)*slice;
        let h = f32(span)*slice;
        let sample0 = evaluate(c, s, t, id);
        var k1 = sample0.d;
        if !valid(s) || !valid(k1) || !in_range(s) || !all(abs(sample0.fz) < vec4f(1e12)) ||
            !all(abs(sample0.compression) < vec4f(1e12)) {
            out.failed = 1u;
            break;
        }
        if sample0.step_error != 0u {
            out.failed = sample0.step_error;
            break;
        }
        // Internal substeps affect the state but do not add samples to
        // the user's time grid. Rejected trials do not touch either carry.
        if at == 0u {
            out.peaks = max(out.peaks, abs(vec4f(s.pos.z, s.attitude.xy, k1.v.z)));
            out.min_fz = min(out.min_fz, min4(sample0.fz));
            out.compression = max(out.compression, max4(abs(sample0.compression)));
            if i == end { break; }
        }
        // Both W-method stages use the first stage's approximate Jacobian.
        let g = c.constants.y*h;
        k1 = solve(c,sample0,k1,g);
        let second = evaluate(c, advance(s, k1, h), t+h, id);
        if adaptive && needs_split(sample0,second,h) {
            if span > 1u {
                span /= 2u;
                continue;
            }
            // Count once per external interval, even if several internal
            // predictors still need refinement at the minimum span.
            limited = true;
        }
        var k2 = advance(second.d, k1, -2.0);
        k2 = solve(c,sample0,k2,g);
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
        if adaptive {
            at += span;
            if at < SUBDIVISIONS {
                if (at & (2u*span-1u)) == 0u { span *= 2u; }
                continue;
            }
            if limited {
                out.intervals_at_limit++;
                limited = false;
            }
            at = 0u;
            span = SUBDIVISIONS;
        }
        i++;
        out.completed = i;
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
    constants: vec4f, // gravity, gamma, road wavenumber, profile spacing
    // xxyy expands the first coefficient, zzww the second, to wheel order.
    nominal: vec4f,
    peak: vec4f,
    peak_load: vec4f,
    stiffness_xy: vec4f,
    stiffness_load: vec4f,
    shape: vec4f,
    curvature: vec4f,
    carcass: vec4f,
    damping: vec4f,
    rolling: vec4f,
    quartic: vec4f,
    spring: vec4f,
    low: vec4f,
    high: vec4f,
    knee: vec4f,
    gap: vec4f,
    stop: vec4f,
    blend: vec4f,
    enabled: vec4f, // transient tire, nonlinear suspension, program, drag coefficient (kg/m)
    relaxation: vec4f,
}

fn initial(c: Packet) -> State {
    var s: State;
    s.v.x = c.stiffness.w;
    s.spin = vec4f(s.v.x / c.wheel.z);
    return s;
}

fn in_range(s: State) -> bool {
    return abs(s.pos.z) <= MAX_HEAVE && all(abs(s.attitude.xy) <= vec2f(MAX_TILT)) &&
        all(abs(s.z) <= vec4f(MAX_WHEEL_HEAVE)) &&
        all(abs(s.v) <= vec3f(MAX_SPEED,MAX_SPEED,MAX_HEAVE_SPEED)) &&
        all(abs(s.rate) <= vec3f(MAX_RATE)) && all(abs(s.vz) <= vec4f(MAX_WHEEL_HEAVE_SPEED)) &&
        all(abs(s.spin) <= vec4f(MAX_SPIN)) &&
        all(abs(s.tire_x) <= vec4f(MAX_TIRE)) && all(abs(s.tire_y) <= vec4f(MAX_TIRE));
}

fn sum4(x: vec4f) -> f32 {
    return x.x + x.y + x.z + x.w;
}

fn stop_force(c: Packet, k: vec4f, depth: vec4f, closing: vec4f) -> vec4f {
    let x = max(depth,vec4f(0.));
    return k*x*x/(x+c.blend.xxyy)*max(1.+c.blend.zzww*closing,vec4f(0.));
}

fn suspension_force(c: Packet, d: vec4f, v: vec4f) -> vec4f {
    let jounce = v >= vec4f(0.);
    let low = select(c.low.zzww, c.low.xxyy, jounce);
    let high = select(c.high.zzww, c.high.xxyy, jounce);
    let ratio = v/select(c.knee.zzww, c.knee.xxyy, jounce);
    let damper = v*(high + (low-high)/sqrt(1.+ratio*ratio));
    return c.spring.xxyy*d + damper
        + stop_force(c,c.stop.xxyy,d-c.gap.xxyy,v)
        - stop_force(c,c.stop.zzww,-d-c.gap.zzww,-v)
        + c.spring.zzww*(d-d.yxwz);
}

fn fall(k: vec4f, ratio: vec4f) -> vec4f {
    return (1.+k)/(1.+k*ratio);
}

fn characteristic(n: vec4f, shape: vec4f, curvature: vec4f) -> vec4f {
    let x = n / shape;
    // Avoid cancellation of the atan term near curvature = 1 at high slip.
    return sin(shape*atan((1.-curvature)*x + curvature*atan(x)));
}

// The shape code and fields are emitted by Wave::packed().
struct Wave {
    head: vec4f,
    tail: vec4f,
}
struct Program {
    steer: Wave,
    drive: Wave,
    brake: Wave,
    grip: vec4f, // left, right, final left, final right
    settings: vec4f, // transition start and rise, rear brake ratio, pedal
    sources: vec4f, // engine torque and power, motor torque and power
    limits: vec4f, // total power, fade start and end, front share
}

fn rise(t: f32, duration: f32) -> f32 {
    let x = clamp(t/duration,0.,1.);
    return x*x*(3.-2.*x);
}

const TAU = 6.283185307179586;

fn cycle(turns: f32, count: f32) -> f32 {
    if turns <= 0. || turns >= count { return 0.; }
    return sin(TAU*turns);
}

fn wave(w: Wave, time: f32) -> f32 {
    let t = time - w.head.y;
    if t <= 0. { return 0.; }
    let a = w.head.z;
    let b = w.head.w;
    switch u32(w.head.x) {
        case 1u: { return rise(t,a); }
        case 2u: {
            let top = a+b;
            if t <= top { return rise(t,a); }
            return 1.-rise(t-top,w.tail.x);
        }
        case 3u: { return cycle(a*t,b); }
        case 4u: { return cycle(a*t,1.)-cycle(a*(t-1./a-b),1.); }
        case 5u: {
            let peak = 0.75/a;
            if t <= peak { return cycle(a*t,1.); }
            if t <= peak+b { return -1.; }
            return cycle(a*(t-b),1.);
        }
        case 6u: {
            let length_s = w.tail.x;
            if t >= length_s { return 0.; }
            let turns = t*(a+0.5*(b-a)*t/length_s);
            return sin(TAU*turns)*rise(t,w.tail.y)*rise(length_s-t,w.tail.y);
        }
        default: { return 0.; }
    }
}

// One open differential per axle, matching Powertrain::wheel_torque_nm.
fn wheel_drive(u: Program, spin: vec4f, pedal: f32) -> vec4f {
    let w = max(abs(0.5*(spin.xz+spin.yw)),vec2f(SPIN_FLOOR));
    let engine = min(u.sources.xx,u.sources.yy/w);
    let motor = min(u.sources.zz,u.sources.ww/w);
    let fade = clamp((u.limits.zz-w)/(u.limits.z-u.limits.y),vec2f(0.),vec2f(1.));
    let total = min(engine+motor,u.limits.xx/w)*fade;
    let share = vec2f(u.limits.w,1.-u.limits.w);
    return clamp(pedal,0.,1.)*min(0.5*share*total,vec2f(TORQUE_CAP)).xxyy;
}

fn evaluate(c: Packet, s: State, time: f32, id: u32) -> Sample {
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
    var mu = c.suspension.wwww;
    let vx = s.v.x;
    let vy = s.v.y;
    let p = s.rate.x;
    let q = s.rate.y;
    let r = s.rate.z;
    let sy = sin(s.attitude.z);
    let cy = cos(s.attitude.z);

    var steer: vec2f;
    var drive: vec4f;
    var brakes: vec4f;
    if PROGRAMMED && c.enabled.z > 0. {
        let u = programs[id];
        let part = rise(time-u.settings.x,u.settings.y);
        mu *= (u.grip.xy+(u.grip.zw-u.grip.xy)*part).xyxy;
        steer = wave(u.steer,time)*c.controls.zw;
        let request = wave(u.drive,time);
        if u.settings.w > 0. {
            drive = wheel_drive(u,s.spin,u.settings.w*request);
        } else {
            drive = request*c.torque.xxyy;
        }
        let front = wave(u.brake,time)*c.torque.z;
        brakes = vec2f(front,front*u.settings.z).xxyy;
    } else {
        let ramp = rise(time-c.controls.x,c.controls.y);
        steer = ramp*c.controls.zw;
        drive = ramp*c.torque.xxyy;
        brakes = ramp*c.torque.zzzz;
    }
    let sn = sin(steer).xxyy;
    let cs = cos(steer).xxyy;

    // Bump under each wheel, referenced to front axle at t=0.
    let distance = s.pos.x + x*cy - y*sy - a;
    var road: vec4f;
    var slope: vec4f;
    let dx = c.constants.w;
    var step_error = 0u;
    // Allow a small f32 rounding margin at an exactly resolved cell.
    // The CPU audit retains the tighter f64 threshold.
    let tolerance = 1.000001;
    if dx > 0. {
        let station_speed = (vx-r*y)*cy - (vy+r*x)*sy;
        if max4(abs(station_speed))*(f32(cfg.step_us)*1e-6) > dx*tolerance {
            step_error = 2u;
        }
        let fl = hermite(distance.x, dx, 0u);
        let fr = hermite(distance.y, dx, 2u);
        let rl = hermite(distance.z, dx, 0u);
        let rr = hermite(distance.w, dx, 2u);
        road = vec4f(fl.x, fr.x, rl.x, rr.x);
        slope = vec4f(fl.y, fr.y, rl.y, rr.y);
    } else {
        let e = distance - c.road.x;
        let amp = select(vec4f(0.), c.road.zwzw, (e > vec4f(0.)) & (e < vec4f(c.road.y)));
        let wave = c.constants.z;
        let arg = wave*clamp(e,vec4f(0.),vec4f(c.road.y));
        road = amp*(1. - cos(arg));
        slope = amp*wave*sin(arg);
    }
    let fs0 = 0.5*ms*gravity*vec4f(b,b,a,a)/(a+b);
    let fz0 = fs0 + mw*gravity;
    let compression = s.z - (s.pos.z + y*s.attitude.x - x*s.attitude.y);
    let speed = s.vz - (s.v.z + y*p - x*q);
    var dfs = c.suspension.x*compression + c.suspension.y*speed;
    if ADVANCED && c.enabled.y > 0. {
        let bump = (c.stop.xxyy > vec4f(0.)) & (compression > (c.gap.xxyy+STOP_DEPTH)*tolerance);
        let rebound = (c.stop.zzww > vec4f(0.)) & (-compression > (c.gap.zzww+STOP_DEPTH)*tolerance);
        if any((c.blend.zzww > vec4f(0.)) & (bump | rebound)) {
            step_error = 3u;
        }
        dfs = suspension_force(c, compression, speed);
    }
    let dfz = max(c.suspension.z*(road - s.z), -fz0);
    let fz = fz0 + dfz;

    // Wheel-frame brush forces and brake torque relative to body motion.
    let ux = vx - y*r - lever*q;
    let uy = vy + x*r + lever*p;
    let along = ux*cs + uy*sn;
    let across = -ux*sn + uy*cs + radius*(p*cs + q*sn);
    let relative = s.spin - (q*cs - p*sn);
    let brake = brakes/sqrt(relative*relative + c.torque.w*c.torque.w);
    let torque = drive - brake*relative;
    var fl: vec4f;
    var ft: vec4f;
    var dx_rate: vec4f;
    var dy_rate: vec4f;
    var rolling: vec4f;
    var spin_slope: vec4f;
    var spin_deflection: vec4f;
    var deflection_spin: vec4f;
    var decay_x: vec4f;
    var decay_y: vec4f;
    if ADVANCED && c.enabled.x > 0. {
        let load = max(fz,c.quartic.w*c.nominal.xxyy);
        let ratio = load/c.nominal.xxyy;
        let kx = load*c.stiffness_xy.xxyy*fall(c.stiffness_load.xxyy,ratio);
        let ky = load*c.stiffness_xy.zzww*fall(c.stiffness_load.zzww,ratio);
        let px = mu*load*c.peak.xxyy*fall(c.peak_load.xxyy,ratio);
        let py = mu*load*c.peak.zzww*fall(c.peak_load.zzww,ratio);
        let v = sqrt(along*along+c.nominal.zzww*c.nominal.zzww);
        let slip_x = s.spin*radius - along;
        let nx = kx*slip_x/(px*v);
        let ny = ky*(-across)/(py*v);
        let n = sqrt(nx*nx+ny*ny);
        let safe_n = max(n,vec4f(SMALL_SLIP));
        let wx = nx/safe_n;
        let wy = ny/safe_n;
        let shape_x = characteristic(n,c.shape.xxyy,c.curvature.xxyy);
        let shape_y = characteristic(n,c.shape.zzww,c.curvature.zzww);
        let gain = select((wx*wx*shape_x + wy*wy*shape_y)/safe_n,vec4f(1.),n<vec4f(SMALL_SLIP));
        decay_x = c.carcass.xxyy*v/(kx*gain);
        let chi = 1./sqrt(1.+c.relaxation.xxyy*min(abs(along),c.relaxation.zzww));
        let chi2 = chi*chi;
        decay_y = c.carcass.zzww*v/(ky*gain)*chi2;
        let damp_x = c.damping.xxyy/(1.+c.damping.xxyy*decay_x/c.carcass.xxyy);
        let damp_y = c.damping.zzww/(1.+c.damping.zzww*decay_y/c.carcass.zzww);
        let elastic_x = (c.carcass.xxyy-damp_x*decay_x)*s.tire_x;
        let elastic_y = (c.carcass.zzww-damp_y*decay_y)*s.tire_y*chi;
        let viscous_x = damp_x*slip_x;
        let viscous_y = damp_y*(-across)*chi2;
        // Actual load, including complete lift. Provide positive denominators
        // for the zero-load lanes before forcing their friction to zero.
        let loaded = fz > vec4f(0.);
        let actual = fz/c.nominal.xxyy;
        let base = select(vec4f(1.),mu*fz,loaded);
        let peak_x = base*c.peak.xxyy*fall(c.peak_load.xxyy,actual);
        let peak_y = base*c.peak.zzww*fall(c.peak_load.zzww,actual);
        let ex = elastic_x/peak_x;
        let ey = elastic_y/peak_y;
        // Bound both the elastic vector P and total P + Q. Their
        // interpolation P + limit*Q then respects the friction ellipse.
        let whole_x = (elastic_x+viscous_x)/peak_x;
        let whole_y = (elastic_y+viscous_y)/peak_y;
        let size = sqrt(max(ex*ex+ey*ey, whole_x*whole_x+whole_y*whole_y));
        let limit = select(vec4f(0.),1./max(vec4f(1.),size),loaded);
        fl = limit*(elastic_x+limit*viscous_x);
        ft = limit*(elastic_y+limit*viscous_y);
        dx_rate = limit*slip_x - decay_x*s.tire_x;
        dy_rate = -limit*chi*across - decay_y*s.tire_y;
        let v2 = along*along;
        let coeff = c.rolling.xxyy+c.rolling.zzww*abs(along)+c.quartic.xxyy*v2*v2;
        let rolling_slope = fz*radius*coeff/sqrt(s.spin*s.spin+c.quartic.z*c.quartic.z);
        rolling = -rolling_slope*s.spin;
        deflection_spin = limit*radius;
        spin_slope = -(deflection_spin*deflection_spin*damp_x + brake + rolling_slope)/c.wheel.w;
        spin_deflection = -limit*radius*(c.carcass.xxyy - damp_x*decay_x)/c.wheel.w;
    } else {
        let speed_ref = sqrt(along*along + c.inertia.w*c.inertia.w);
        let nx = c.stiffness.x*((s.spin*radius - along)/speed_ref)/mu;
        let ny = c.stiffness.yyzz*(-across/speed_ref)/mu;
        let demand = sqrt(nx*nx + ny*ny);
        let secant = select(1./max(demand,vec4f(3.)), 1. - demand/3. + demand*demand/27., demand < vec4f(3.));
        let grip = mu*fz*secant;
        fl = grip*nx;
        ft = grip*ny;
        spin_slope = -(fz*secant*c.stiffness.x*radius*radius/speed_ref + brake)/c.wheel.w;
    }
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
    // Still air, drag at the sprung CG. Reverse motion produces positive Fx.
    let bx = (sum4(hx) - c.enabled.w*vx*abs(vx)) + r*(ms*vy + py);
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
        (dfz - dfs)/mw, (torque + rolling - radius*fl)/c.wheel.w, dx_rate, dy_rate
    );
    return Sample(d,spin_slope,spin_deflection,deflection_spin,decay_x,decay_y,fz,compression,step_error);
}

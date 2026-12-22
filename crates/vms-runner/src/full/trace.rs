use super::*;
use vms_vehicle::{Observations, State, idx};

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub time_s: f64,
    pub state: State,
    pub obs: Observations,
}

pub fn columns() -> Vec<String> {
    let mut names = [
        "time_s",
        "x_m",
        "y_m",
        "heave_m",
        "roll_rad",
        "pitch_rad",
        "yaw_rad",
    ]
    .map(String::from)
    .to_vec();
    let corners = |name: &str| ["fl", "fr", "rl", "rr"].map(|corner| format!("{corner}_{name}"));
    names.extend(corners("wheel_z_m"));
    names.extend(corners("wheel_angle_rad"));
    names.extend(
        [
            "vx_mps",
            "vy_mps",
            "vz_mps",
            "roll_rate_rad_s",
            "pitch_rate_rad_s",
            "yaw_rate_rad_s",
        ]
        .map(String::from),
    );
    names.extend(corners("wheel_vz_mps"));
    names.extend(corners("spin_rad_s"));
    names.extend(["body_ax_mps2", "body_ay_mps2", "body_az_mps2"].map(String::from));
    for name in [
        "road_m",
        "tire_fz_n",
        "tire_fx_n",
        "tire_fy_n",
        "slip_ratio",
        "slip_angle_rad",
        "compression_m",
        "suspension_n",
        "wheel_torque_nm",
        "steer_rad",
    ] {
        names.extend(corners(name));
    }
    names
}

impl Sample {
    fn row(&self) -> [f64; 72] {
        let mut row = [0.; 72];
        row[0] = self.time_s;
        row[1..29].copy_from_slice(&self.state);
        let o = &self.obs;
        row[29..32].copy_from_slice(&[o.body_ax_mps2, o.body_ay_mps2, o.body_az_mps2]);
        for (dst, src) in row[32..].as_chunks_mut::<4>().0.iter_mut().zip([
            o.road_m,
            o.tire_fz_n,
            o.tire_fx_n,
            o.tire_fy_n,
            o.slip_ratio,
            o.slip_angle_rad,
            o.compression_m,
            o.suspension_n,
            o.wheel_torque_nm,
            o.steer_rad,
        ]) {
            dst.copy_from_slice(&src);
        }
        row
    }
    fn from_row(row: [f64; 72]) -> Self {
        let wheels = |i: usize| std::array::from_fn(|j| row[i + j]);
        Self {
            time_s: row[0],
            state: std::array::from_fn(|i| row[i + 1]),
            obs: Observations {
                body_ax_mps2: row[29],
                body_ay_mps2: row[30],
                body_az_mps2: row[31],
                road_m: wheels(32),
                tire_fz_n: wheels(36),
                tire_fx_n: wheels(40),
                tire_fy_n: wheels(44),
                slip_ratio: wheels(48),
                slip_angle_rad: wheels(52),
                compression_m: wheels(56),
                suspension_n: wheels(60),
                wheel_torque_nm: wheels(64),
                steer_rad: wheels(68),
            },
        }
    }
}

pub fn preview(case: &Case) -> Result<Vec<Sample>> {
    case.validate()?;
    let (p, u) = (&case.params, &case.input);
    let dt = f64::from(case.step_us) * 1e-6;
    let mut state = vms_vehicle::initial(p, u);
    let mut samples = Vec::with_capacity(case.ticks() as usize + 1);
    for tick in 0..=case.ticks() {
        let time_s = f64::from(tick) * dt;
        let failure = |detail: String| {
            Error::new(
                5,
                "MODEL_RANGE",
                "simulate",
                format!("tick {tick}, t={time_s} s: {detail}"),
            )
        };
        vms_vehicle::check_state(&state).map_err(failure)?;
        let sample = Sample {
            time_s,
            state,
            obs: vms_vehicle::observe(p, u, time_s, &state),
        };
        if sample.row()[29..].iter().any(|x| !x.is_finite()) {
            return Err(failure("nonfinite observation".into()));
        }
        samples.push(sample);
        if tick < case.ticks() {
            if case.method == "rk4" {
                vms_vehicle::step_rk4(p, u, time_s, dt, &mut state);
            } else {
                vms_vehicle::step(p, u, time_s, dt, &mut state);
            }
        }
    }
    Ok(samples)
}

pub(super) fn encode(samples: &[Sample]) -> Result<(Vec<u8>, Value)> {
    let mut csv = csv::WriterBuilder::new()
        .has_headers(false)
        .from_writer(Vec::new());
    csv.write_record(columns()).map_err(Error::io)?;
    let mut peak = &samples[0];
    let mut min_fz = f64::INFINITY;
    let mut max_compression = 0.0_f64;
    for s in samples {
        csv.serialize(s.row().as_slice()).map_err(Error::io)?;
        if s.obs.body_az_mps2.abs() > peak.obs.body_az_mps2.abs() {
            peak = s;
        }
        min_fz = s.obs.tire_fz_n.into_iter().fold(min_fz, f64::min);
        max_compression = s
            .obs
            .compression_m
            .into_iter()
            // Match CPU and GPU sweeps. The CSV retains signed suspension travel.
            .map(f64::abs)
            .fold(max_compression, f64::max);
    }
    let max_abs = |i: usize| samples.iter().fold(0f64, |x, s| x.max(s.state[i].abs()));
    let summary = json!({
        "peak_az_mps2":peak.obs.body_az_mps2.abs(),
        "peak_az_time_s":peak.time_s,
        "tire_fz_n_at_peak":peak.obs.tire_fz_n,
        "wheel_order":["FL","FR","RL","RR"],
        "peak_heave_m":max_abs(idx::Z),"peak_roll_rad":max_abs(idx::ROLL),"peak_pitch_rad":max_abs(idx::PITCH),
        "min_fz_n":min_fz,"max_compression_m":max_compression
    });
    Ok((csv.into_inner().map_err(Error::io)?, summary))
}

pub fn load_trace(root: &Path, id: &str) -> Result<(Case, Vec<Sample>)> {
    let (plan, bytes) = store::full_data(root, id)?;
    let case = parse(plan["input"].to_string().as_bytes()).map_err(Error::integrity)?;
    if plan["plan_hash"] != case.hash() || plan["ticks"] != case.ticks() {
        return Err(Error::integrity(
            "inconsistent full-car plan or solver version",
        ));
    }
    let mut csv = csv::Reader::from_reader(bytes.as_slice());
    if csv.headers().map_err(Error::integrity)? != &csv::StringRecord::from(columns()) {
        return Err(Error::integrity("unexpected full-car columns"));
    }
    let dt = f64::from(case.step_us) * 1e-6;
    let n = case.ticks() as usize + 1;
    let mut samples = Vec::with_capacity(n);
    for item in csv.deserialize::<Vec<f64>>() {
        let row: [f64; 72] = item
            .map_err(Error::integrity)?
            .try_into()
            .map_err(|_| Error::integrity("wrong column count"))?;
        if samples.len() >= n
            || row[0] != samples.len() as f64 * dt
            || row.iter().any(|x| !x.is_finite())
        {
            return Err(Error::integrity("invalid full-car grid or value"));
        }
        let s = Sample::from_row(row);
        vms_vehicle::check_state(&s.state).map_err(Error::integrity)?;
        samples.push(s);
    }
    if samples.len() != n {
        return Err(Error::integrity("incomplete full-car trace"));
    }
    Ok((case, samples))
}

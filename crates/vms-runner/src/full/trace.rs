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

/// Keep all original signal positions stable. Eight additional internal
/// deformation states are last in traces of the extended model.
pub fn extended_columns() -> Vec<String> {
    let mut names = columns();
    for name in ["tire_ux_m", "tire_uy_m"] {
        names.extend(["fl", "fr", "rl", "rr"].map(|corner| format!("{corner}_{name}")));
    }
    names
}
fn columns_for(case: &Case) -> Vec<String> {
    if case.model() != MODEL {
        extended_columns()
    } else {
        columns()
    }
}

impl Sample {
    fn row(&self) -> [f64; 80] {
        let mut row = [0.; 80];
        row[0] = self.time_s;
        row[1..29].copy_from_slice(&self.state[..28]);
        row[29..72].copy_from_slice(&self.obs.channels());
        row[72..].copy_from_slice(&self.state[28..]);
        row
    }
    fn from_row(row: &[f64]) -> Self {
        let mut state: State = [0.; 36];
        state[..28].copy_from_slice(&row[1..29]);
        if row.len() == 80 {
            state[28..].copy_from_slice(&row[72..]);
        }
        let wheels = |i: usize| std::array::from_fn(|j| row[i + j]);
        Self {
            time_s: row[0],
            state,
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
    preview_with_warning(case).map(|(samples, _)| samples)
}

/// Return true when at least one tick needed finer resolution than allowed.
pub fn preview_with_warning(case: &Case) -> Result<(Vec<Sample>, bool)> {
    simulate(case).map(|(samples, r)| (samples, r.intervals_at_limit > 0))
}

#[derive(Default, serde::Serialize)]
pub(super) struct Refinements {
    accepted_internal_steps: u64,
    split_intervals: u32,
    max_substeps_per_interval: u32,
    finest_divisor: u32,
    intervals_at_limit: u32,
}

pub(super) fn simulate(case: &Case) -> Result<(Vec<Sample>, Refinements)> {
    case.validate()?;
    let (p, u) = (&case.params, &case.input);
    let dt = f64::from(case.step_us) * 1e-6;
    let env = case.environment();
    let internal_dt = dt / f64::from(case.substeps());
    let mut state = vms_vehicle::initial(p, u);
    let mut samples = Vec::with_capacity(case.ticks() as usize + 1);
    let mut counters = Refinements::default();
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
        env.check_step(p, &state, internal_dt).map_err(failure)?;
        let sample = Sample {
            time_s,
            state,
            obs: vms_vehicle::observe_with(p, u, time_s, &state, env),
        };
        if sample.row()[29..].iter().any(|x| !x.is_finite()) {
            return Err(failure("nonfinite observation".into()));
        }
        samples.push(sample);
        if tick < case.ticks() {
            if case.method == "rk4" {
                vms_vehicle::try_step_rk4_with(p, u, time_s, dt, &mut state, env)
                    .map_err(|e| failure(format!("within interval: {e}")))?;
            } else {
                let report = vms_vehicle::try_step_with(p, u, time_s, dt, &mut state, env)
                    .map_err(|e| failure(format!("within interval: {e}")))?;
                counters.accepted_internal_steps += u64::from(report.accepted);
                counters.split_intervals += u32::from(report.accepted > 1);
                counters.max_substeps_per_interval =
                    counters.max_substeps_per_interval.max(report.accepted);
                counters.finest_divisor = counters.finest_divisor.max(report.finest_divisor);
                counters.intervals_at_limit += u32::from(report.limit_reached);
            }
        }
    }
    Ok((samples, counters))
}

pub(super) fn encode(
    case: &Case,
    samples: &[Sample],
    refinements: Refinements,
) -> Result<(Vec<u8>, Value)> {
    let mut csv = csv::WriterBuilder::new()
        .has_headers(false)
        .from_writer(Vec::new());
    let names = columns_for(case);
    csv.write_record(&names).map_err(Error::io)?;
    let mut peak = &samples[0];
    let mut min_fz = f64::INFINITY;
    let mut max_compression = 0.0_f64;
    for s in samples {
        csv.serialize(&s.row()[..names.len()]).map_err(Error::io)?;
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
    let mut summary = json!({
        "peak_az_mps2":peak.obs.body_az_mps2.abs(),
        "peak_az_time_s":peak.time_s,
        "tire_fz_n_at_peak":peak.obs.tire_fz_n,
        "wheel_order":["FL","FR","RL","RR"],
        "peak_heave_m":max_abs(idx::Z),"peak_roll_rad":max_abs(idx::ROLL),"peak_pitch_rad":max_abs(idx::PITCH),
        "min_fz_n":min_fz,"max_compression_m":max_compression
    });
    if case.params.tire.is_some() && case.method == "ros2w" {
        if refinements.intervals_at_limit > 0 {
            summary["warning"] = json!(
                "integration refinement hit its limit. Compare a smaller step before interpreting contact loads"
            );
        }
        summary["integration"] = json!(refinements);
    }
    if let Some(profile) = case.profile() {
        let mut last = 0_f64;
        for s in samples {
            let (sn, cs) = s.state[idx::YAW].sin_cos();
            // Furthest advanced contact, including turn and yaw.
            let span = [case.params.a_m, -case.params.b_m]
                .into_iter()
                .map(|x| x * cs)
                .fold(f64::NEG_INFINITY, f64::max);
            last = last.max(
                s.state[idx::X] + span + 0.5 * case.params.track_m * sn.abs() - case.params.a_m,
            );
        }
        summary["profile_max_station_m"] = json!(last);
        summary["profile_end_exceeded"] = json!(last > profile.length_m());
    }
    Ok((csv.into_inner().map_err(Error::io)?, summary))
}

pub fn load_trace(root: &Path, id: &str) -> Result<(Case, Vec<Sample>)> {
    load_trace_with_warning(root, id).map(|(case, samples, _)| (case, samples))
}

/// Retain the refinement warning alongside previously recorded traces.
pub fn load_trace_with_warning(root: &Path, id: &str) -> Result<(Case, Vec<Sample>, bool)> {
    let store::FullData {
        refinement_limited,
        plan,
        signals: bytes,
        profile,
        version,
    } = store::full_data(root, id)?;
    let case = parse_inner(plan["input"].to_string().as_bytes(), profile.as_deref())
        .map_err(Error::integrity)?;
    let previous = (version == "0.2.0" && case.model() == MODEL)
        || (version == "0.3.0" && matches!(case.model(), MODEL | EXTENDED))
        || (version == "0.4.0" && matches!(case.model(), MODEL | EXTENDED | DRIVING))
        || (version == "0.5.0" && matches!(case.model(), MODEL | EXTENDED | DRIVING | AERO));
    if !(previous || version == APP_VERSION)
        || plan["model"] != case.model()
        || plan["plan_hash"] != case.hash_for(&version)
        || plan["ticks"] != case.ticks()
        || case.aero_description().as_ref() != plan.get("aero")
        || case.terrain.as_ref().map(|t| t.describe()).as_ref() != plan.get("profile")
    {
        return Err(Error::integrity(
            "inconsistent full-car plan or solver version",
        ));
    }
    let mut csv = csv::Reader::from_reader(bytes.as_slice());
    let names = columns_for(&case);
    let width = names.len();
    if csv.headers().map_err(Error::integrity)? != &csv::StringRecord::from(names) {
        return Err(Error::integrity("unexpected full-car columns"));
    }
    let dt = f64::from(case.step_us) * 1e-6;
    let n = case.ticks() as usize + 1;
    let mut samples = Vec::with_capacity(n);
    for item in csv.deserialize::<Vec<f64>>() {
        let row = item.map_err(Error::integrity)?;
        if samples.len() >= n
            || row.len() != width
            || row[0] != samples.len() as f64 * dt
            || row.iter().any(|x| !x.is_finite())
        {
            return Err(Error::integrity("invalid full-car grid or value"));
        }
        let s = Sample::from_row(&row);
        vms_vehicle::check_state(&s.state).map_err(Error::integrity)?;
        case.environment()
            .check_step(&case.params, &s.state, dt / f64::from(case.substeps()))
            .map_err(Error::integrity)?;
        samples.push(s);
    }
    if samples.len() != n {
        return Err(Error::integrity("incomplete full-car trace"));
    }
    Ok((case, samples, refinement_limited))
}

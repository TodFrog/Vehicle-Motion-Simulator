//! Component bench for the production `Tire` and `Suspension`.
//!
//! `bench` checks the core against synthetic cases, `bench --example` prints an
//! editable request, `bench FILE` or `bench -` (stdin) runs a request. The
//! report is JSON; the exit code is 1 when a check fails, 2 for a bad request.
//! `docs/components.md` describes the quantities.

use serde::{Deserialize, Serialize};
use std::io::Read;
use vms_vehicle::{
    Input, Params, Suspension, Tire, tire::Contact, tire::LOAD_FLOOR, tire::Response, validate,
};

/// Allowed difference of settled and direct steady force, per peak force.
const SETTLED: f64 = 1e-6;
const SLOPE_LIMIT: f64 = 1e5;
const KNEE_LIMITS: (f64, f64) = (0.005, 5.0);
/// RMSE increase that defines the reported knee sensitivity range.
const KNEE_RMSE: f64 = 1.05;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Request {
    tire: Tire,
    suspension: Suspension,
    #[serde(skip_serializing_if = "Option::is_none")]
    tire_grid: Option<TireGrid>,
    /// Positive in compression.
    damper_rates_mps: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    damper_fit: Option<FitRequest>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TireGrid {
    speed_mps: f64,
    friction: f64,
    loads_n: Vec<f64>,
    slip_ratios: Vec<f64>,
    slip_angles_rad: Vec<f64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FitRequest {
    calibration: Vec<Sample>,
    validation: Vec<Sample>,
}

/// Damper measurement; both values are positive in compression.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    rate_mps: f64,
    force_n: f64,
}

#[derive(Serialize)]
struct Report {
    passed: bool,
    checks: Vec<Check>,
    tire: Vec<TirePoint>,
    relaxation: Vec<Relaxation>,
    damper: Vec<Sample>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fit: Option<Fit>,
}

#[derive(Serialize)]
struct Check {
    name: &'static str,
    value: f64,
    limit: f64,
    passed: bool,
}

#[derive(Serialize)]
struct TirePoint {
    load_n: f64,
    slip_ratio: f64,
    slip_angle_rad: f64,
    steady_force_n: [f64; 2],
    settled_force_n: [f64; 2],
    /// Largest difference of the two, per peak force.
    difference: f64,
    /// Settled force relative to the friction ellipse.
    utilization: f64,
}

#[derive(Serialize)]
struct Relaxation {
    load_n: f64,
    expected_m: f64,
    /// Rolling distance to 1 - 1/e of the lateral deflection.
    simulated_m: f64,
}

#[derive(Serialize)]
struct Fit {
    compression: SideFit,
    rebound: SideFit,
}

#[derive(Serialize)]
struct SideFit {
    low_n_s_per_m: f64,
    high_n_s_per_m: f64,
    knee_mps: f64,
    /// Knees whose best RMSE is within 5 % of the optimum. Not a confidence
    /// interval.
    knee_range_mps: [f64; 2],
    calibration: Metrics,
    validation: Option<Metrics>,
    /// One constant slope fitted to the same calibration samples.
    linear_n_s_per_m: f64,
    linear_calibration: Metrics,
    linear_validation: Option<Metrics>,
}

#[derive(Serialize)]
struct Metrics {
    samples: usize,
    rmse_n: f64,
    max_abs_n: f64,
    /// Mean of model minus measured force magnitude.
    bias_n: f64,
}

#[derive(Default)]
struct Checks(Vec<Check>);

impl Checks {
    /// Passes when `value` is at most `limit`; NaN fails.
    fn at_most(&mut self, name: &'static str, value: f64, limit: f64) {
        self.0.push(Check {
            name,
            value,
            limit,
            passed: value <= limit,
        });
    }
}

fn main() {
    let argument = std::env::args().nth(1);
    let outcome = match argument.as_deref() {
        Some("--example") => {
            println!(
                "{}",
                serde_json::to_string_pretty(&synthetic()).expect("plain data")
            );
            return;
        }
        None => run(&synthetic(), true),
        Some(path) => read(path).and_then(|request| run(&request, false)),
    };
    match outcome {
        Ok(report) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&report).expect("plain data")
            );
            if !report.passed {
                std::process::exit(1);
            }
        }
        Err(why) => {
            eprintln!("error: {why}");
            std::process::exit(2);
        }
    }
}

fn read(path: &str) -> Result<Request, String> {
    let mut text = String::new();
    if path == "-" {
        std::io::stdin().read_to_string(&mut text)
    } else {
        std::fs::File::open(path).and_then(|mut file| file.read_to_string(&mut text))
    }
    .map_err(|e| format!("cannot read the request: {e}"))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("invalid request: {e}"))
}

/// Default coefficients and noise-free samples of the default damper.
fn synthetic() -> Request {
    let suspension = Suspension::default();
    let sample = |rate_mps: f64| Sample {
        rate_mps,
        force_n: suspension.damper_n(rate_mps),
    };
    let both = |speeds: &[f64]| speeds.iter().flat_map(|&v| [v, -v]).map(sample).collect();
    Request {
        tire: Tire::default(),
        suspension,
        tire_grid: Some(TireGrid {
            speed_mps: 20.0,
            friction: 1.0,
            loads_n: vec![1_000.0, 2_000.0, 4_000.0, 6_000.0, 8_000.0],
            slip_ratios: vec![-0.3, -0.1, -0.02, 0.0, 0.02, 0.1, 0.3],
            slip_angles_rad: vec![-0.2, -0.05, -0.01, 0.0, 0.01, 0.05, 0.2],
        }),
        damper_rates_mps: vec![-1.0, -0.5, -0.15, -0.05, 0.0, 0.05, 0.15, 0.5, 1.0],
        damper_fit: Some(FitRequest {
            calibration: both(&[0.05, 0.1, 0.2, 0.4, 0.8]),
            validation: both(&[0.075, 0.3, 0.6]),
        }),
    }
}

fn run(request: &Request, known: bool) -> Result<Report, String> {
    // The core's own limits, inside its default car and at its shortest step.
    let car = Params {
        tire: Some([request.tire; 2]),
        suspension: Some([request.suspension; 2]),
        ..Params::default()
    };
    validate(&car, &Input::default(), 1)?;

    let mut checks = Checks::default();
    let (tire, relaxation) = match &request.tire_grid {
        Some(grid) => tire_bench(&request.tire, grid, &mut checks)?,
        None => Default::default(),
    };
    let damper = damper_bench(&request.suspension, &request.damper_rates_mps, &mut checks)?;
    let fit = request.damper_fit.as_ref().map(fit_damper).transpose()?;

    if let (true, Some(fit)) = (known, &fit) {
        let s = &request.suspension;
        let error = [
            (fit.compression.low_n_s_per_m, s.compression_low_n_s_per_m),
            (fit.compression.high_n_s_per_m, s.compression_high_n_s_per_m),
            (fit.compression.knee_mps, s.compression_knee_mps),
            (fit.rebound.low_n_s_per_m, s.rebound_low_n_s_per_m),
            (fit.rebound.high_n_s_per_m, s.rebound_high_n_s_per_m),
            (fit.rebound.knee_mps, s.rebound_knee_mps),
        ]
        .into_iter()
        .map(|(found, truth)| (found / truth - 1.0).abs())
        .fold(0.0, f64::max);
        checks.at_most("known damper recovered, relative error", error, 1e-4);
    }
    Ok(Report {
        passed: checks.0.iter().all(|c| c.passed),
        checks: checks.0,
        tire,
        relaxation,
        damper,
        fit,
    })
}

fn finite(name: &str, values: &[f64], low: f64, high: f64) -> Result<(), String> {
    match values.iter().find(|v| !(low..=high).contains(*v)) {
        Some(v) => Err(format!("{name} must be between {low} and {high}, got {v}")),
        None => Ok(()),
    }
}

fn tire_bench(
    tire: &Tire,
    grid: &TireGrid,
    checks: &mut Checks,
) -> Result<(Vec<TirePoint>, Vec<Relaxation>), String> {
    // Below the floor the transient tire deliberately departs from the
    // steady curve, so the comparison would not test anything.
    let floor = LOAD_FLOOR * tire.nominal_load_n;
    finite("loads_n", &grid.loads_n, floor, 1e6)?;
    finite("friction", &[grid.friction], 0.05, 2.0)?;
    finite("speed_mps", &[grid.speed_mps], 1.0, 100.0)?;
    finite("slip_ratios", &grid.slip_ratios, -1.0, 2.0)?;
    finite("slip_angles_rad", &grid.slip_angles_rad, -1.0, 1.0)?;
    if grid.loads_n.is_empty() || grid.slip_ratios.is_empty() || grid.slip_angles_rad.is_empty() {
        return Err("tire_grid needs at least one load, slip ratio and slip angle".into());
    }

    let mut points = Vec::new();
    let mut relaxation = Vec::new();
    for &load_n in &grid.loads_n {
        for &slip_ratio in &grid.slip_ratios {
            for &slip_angle_rad in &grid.slip_angles_rad {
                let slip = [slip_ratio, slip_angle_rad.tan()];
                let settled = settle(tire, &contact(tire, grid, load_n, slip))?;
                // The transient tire divides by a slightly larger speed.
                let shrink = grid.speed_mps / grid.speed_mps.hypot(tire.low_speed_mps);
                let steady = tire.steady_force_n(load_n, grid.friction, slip.map(|s| s * shrink));
                let peak = settled.peak_n;
                let part = |i: usize| (settled.force_n[i] - steady[i]).abs() / peak[i];
                points.push(TirePoint {
                    load_n,
                    slip_ratio,
                    slip_angle_rad,
                    steady_force_n: steady,
                    settled_force_n: settled.force_n,
                    difference: part(0).max(part(1)),
                    utilization: (settled.force_n[0] / peak[0]).hypot(settled.force_n[1] / peak[1]),
                });
            }
        }
        relaxation.push(Relaxation {
            load_n,
            expected_m: tire.relaxation_at_m(load_n, grid.speed_mps)[1],
            simulated_m: relaxation_distance(tire, grid, load_n),
        });
    }
    let worst = |of: fn(&TirePoint) -> f64| points.iter().map(of).fold(0.0, f64::max);
    checks.at_most(
        "settled minus steady tire force, per peak",
        worst(|p| p.difference),
        SETTLED,
    );
    checks.at_most(
        "tire force per friction ellipse",
        worst(|p| p.utilization),
        1.0 + 1e-12,
    );
    checks.at_most(
        "lateral relaxation length, relative error",
        relaxation
            .iter()
            .map(|r| (r.simulated_m / r.expected_m - 1.0).abs())
            .fold(0.0, f64::max),
        1e-3,
    );
    Ok((points, relaxation))
}

/// A wheel rolling forward at constant slip ratio and tan(slip angle).
fn contact(tire: &Tire, grid: &TireGrid, load_n: f64, slip: [f64; 2]) -> Contact {
    let radius_m = Params::default().wheel_radius_m;
    debug_assert!(tire.low_speed_mps < grid.speed_mps);
    Contact {
        load_n,
        friction: grid.friction,
        radius_m,
        spin_rad_s: grid.speed_mps * (1.0 + slip[0]) / radius_m,
        along_mps: grid.speed_mps,
        across_mps: -grid.speed_mps * slip[1],
        deflection_m: [0.0; 2],
    }
}

/// One classical Runge-Kutta step of the deflections.
fn advance(tire: &Tire, at: &mut Contact, h: f64) {
    let start = at.deflection_m;
    let rate = |u: [f64; 2]| {
        let at = Contact {
            deflection_m: u,
            ..*at
        };
        tire.respond(&at).deflection_rate_mps
    };
    let ahead = |k: [f64; 2], h: f64| [start[0] + h * k[0], start[1] + h * k[1]];
    let k1 = rate(start);
    let k2 = rate(ahead(k1, 0.5 * h));
    let k3 = rate(ahead(k2, 0.5 * h));
    let k4 = rate(ahead(k3, h));
    at.deflection_m =
        std::array::from_fn(|i| start[i] + h / 6.0 * (k1[i] + 2.0 * (k2[i] + k3[i]) + k4[i]));
}

fn settle(tire: &Tire, start: &Contact) -> Result<Response, String> {
    let mut at = *start;
    let [x, y] = tire.respond(&at).decay_per_s;
    // Thirty time constants of the slower axis.
    let steps = 60.0 * x.max(y) / x.min(y);
    if steps.is_nan() || steps > 1e6 {
        return Err("the two tire deflections are too different in speed to settle".into());
    }
    for _ in 0..steps.ceil() as usize {
        advance(tire, &mut at, 0.5 / x.max(y));
    }
    Ok(tire.respond(&at))
}

fn relaxation_distance(tire: &Tire, grid: &TireGrid, load_n: f64) -> f64 {
    let mut at = contact(tire, grid, load_n, [0.0, 1e-4]);
    let first = tire.respond(&at);
    let decay = first.decay_per_s[1];
    let target = (1.0 - (-1.0_f64).exp()) * first.deflection_rate_mps[1] / decay;
    let h = 0.02 / first.decay_per_s[0].max(decay);
    let mut time = 0.0;
    loop {
        let before = at.deflection_m[1];
        advance(tire, &mut at, h);
        let after = at.deflection_m[1];
        if after >= target {
            return grid.speed_mps * (time + h * (target - before) / (after - before));
        }
        if after <= before {
            return f64::NAN;
        }
        time += h;
    }
}

fn damper_bench(
    suspension: &Suspension,
    rates: &[f64],
    checks: &mut Checks,
) -> Result<Vec<Sample>, String> {
    finite("damper_rates_mps", rates, -10.0, 10.0)?;
    let points: Vec<_> = rates
        .iter()
        .map(|&rate_mps| Sample {
            rate_mps,
            force_n: suspension.damper_n(rate_mps),
        })
        .collect();
    let returned = points.iter().map(|p| -p.rate_mps * p.force_n);
    checks.at_most(
        "power returned by the damper, W",
        returned.fold(0.0, f64::max),
        0.0,
    );
    Ok(points)
}

fn fit_damper(request: &FitRequest) -> Result<Fit, String> {
    for s in request.calibration.iter().chain(&request.validation) {
        if !(s.rate_mps.abs() <= 10.0 && s.force_n.abs() <= 1e6 && s.rate_mps * s.force_n > 0.0) {
            return Err(format!(
                "damper samples need a nonzero rate and force of equal sign, got {} m/s and {} N",
                s.rate_mps, s.force_n
            ));
        }
    }
    Ok(Fit {
        compression: fit_side(request, 1.0)?,
        rebound: fit_side(request, -1.0)?,
    })
}

/// Production damper with the same coefficients in both directions.
fn damper(low: f64, high: f64, knee: f64) -> Suspension {
    Suspension {
        compression_low_n_s_per_m: low,
        compression_high_n_s_per_m: high,
        compression_knee_mps: knee,
        rebound_low_n_s_per_m: low,
        rebound_high_n_s_per_m: high,
        rebound_knee_mps: knee,
        ..Suspension::default()
    }
}

/// Fits one direction; `side` is 1 for compression and -1 for rebound.
fn fit_side(request: &FitRequest, side: f64) -> Result<SideFit, String> {
    let pick = |all: &[Sample]| -> Vec<Sample> {
        all.iter()
            .copied()
            .filter(|s| s.rate_mps * side > 0.0)
            .collect()
    };
    let calibration = pick(&request.calibration);
    let validation = pick(&request.validation);
    let mut speeds: Vec<_> = calibration.iter().map(|s| s.rate_mps.abs()).collect();
    speeds.sort_by(f64::total_cmp);
    speeds.dedup();
    if speeds.len() < 4 {
        return Err(
            "each damper direction needs calibration samples at four or more speeds".into(),
        );
    }

    // Best knee on a logarithmic grid, then golden-section refinement.
    let (first, last) = (KNEE_LIMITS.0.ln(), KNEE_LIMITS.1.ln());
    const CELLS: usize = 2_000;
    let place = |i: usize| first + (last - first) * i as f64 / CELLS as f64;
    let knee_at = |x: f64| x.exp().clamp(KNEE_LIMITS.0, KNEE_LIMITS.1);
    let cost = |x: f64| slopes(&calibration, knee_at(x)).2;
    let costs: Vec<_> = (0..=CELLS).map(|i| cost(place(i))).collect();
    let best = (0..=CELLS)
        .min_by(|&a, &b| costs[a].total_cmp(&costs[b]))
        .expect("the grid is not empty");
    let (mut a, mut b) = (place(best.saturating_sub(1)), place((best + 1).min(CELLS)));
    let golden = 0.5 * (5.0_f64.sqrt() - 1.0);
    for _ in 0..60 {
        let (c, d) = (b - golden * (b - a), a + golden * (b - a));
        if cost(c) < cost(d) {
            b = d;
        } else {
            a = c;
        }
    }
    let knee_mps = knee_at(0.5 * (a + b));
    let (low, high, least) = slopes(&calibration, knee_mps);
    let near: Vec<_> = (0..=CELLS)
        .filter(|&i| costs[i] <= least * KNEE_RMSE * KNEE_RMSE)
        .map(|i| knee_at(place(i)))
        .collect();

    let fitted = damper(low, high, knee_mps);
    let unit = damper(1.0, 1.0, 1.0);
    let (top, bottom) = calibration.iter().fold((0.0, 0.0), |(top, bottom), s| {
        let u = unit.damper_n(s.rate_mps);
        (top + u * s.force_n, bottom + u * u)
    });
    let slope = top / bottom;
    let linear = damper(slope, slope, 1.0);
    let held = |model: &Suspension| (!validation.is_empty()).then(|| metrics(model, &validation));
    Ok(SideFit {
        low_n_s_per_m: low,
        high_n_s_per_m: high,
        knee_mps,
        knee_range_mps: [
            near.first().map_or(knee_mps, |k| k.min(knee_mps)),
            near.last().map_or(knee_mps, |k| k.max(knee_mps)),
        ],
        calibration: metrics(&fitted, &calibration),
        validation: held(&fitted),
        linear_n_s_per_m: slope,
        linear_calibration: metrics(&linear, &calibration),
        linear_validation: held(&linear),
    })
}

/// Least-squares low and high slopes inside the core's limits for one knee,
/// and the squared error. `damper_n` is linear in both slopes.
fn slopes(samples: &[Sample], knee: f64) -> (f64, f64, f64) {
    let (for_low, for_high) = (damper(1.0, 0.0, knee), damper(0.0, 1.0, knee));
    let rows: Vec<_> = samples
        .iter()
        .map(|s| {
            (
                for_low.damper_n(s.rate_mps),
                for_high.damper_n(s.rate_mps),
                s.force_n,
            )
        })
        .collect();
    let sum = |of: fn(&(f64, f64, f64)) -> f64| rows.iter().map(of).sum::<f64>();
    let (aa, ab, bb) = (sum(|r| r.0 * r.0), sum(|r| r.0 * r.1), sum(|r| r.1 * r.1));
    let (af, bf) = (sum(|r| r.0 * r.2), sum(|r| r.1 * r.2));
    let error = |low: f64, high: f64| {
        rows.iter()
            .map(|r| (low * r.0 + high * r.1 - r.2).powi(2))
            .sum::<f64>()
    };
    // The free optimum, or else the best point on the edges of the box.
    let det = aa * bb - ab * ab;
    let mut choices = Vec::with_capacity(5);
    if det > 1e-12 * aa * bb {
        let (low, high) = ((af * bb - bf * ab) / det, (bf * aa - af * ab) / det);
        if (0.0..=SLOPE_LIMIT).contains(&low) && (0.0..=SLOPE_LIMIT).contains(&high) {
            choices.push((low, high));
        }
    }
    if choices.is_empty() {
        for edge in [0.0, SLOPE_LIMIT] {
            choices.push((edge, ((bf - ab * edge) / bb).clamp(0.0, SLOPE_LIMIT)));
            choices.push((((af - ab * edge) / aa).clamp(0.0, SLOPE_LIMIT), edge));
        }
    }
    choices
        .into_iter()
        .map(|(low, high)| (low, high, error(low, high)))
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .expect("at least one choice")
}

fn metrics(model: &Suspension, samples: &[Sample]) -> Metrics {
    let errors: Vec<_> = samples
        .iter()
        .map(|s| (model.damper_n(s.rate_mps) - s.force_n) * s.rate_mps.signum())
        .collect();
    let n = errors.len() as f64;
    Metrics {
        samples: errors.len(),
        rmse_n: (errors.iter().map(|e| e * e).sum::<f64>() / n).sqrt(),
        max_abs_n: errors.iter().fold(0.0, |m, e| m.max(e.abs())),
        bias_n: errors.iter().sum::<f64>() / n,
    }
}

//! Single-contact 1 Hz sine test. See docs/lateral.md for the JSON contract.
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
use std::io::Read;
use vms_vehicle::{Tire, tire::Contact};

const A: f64 = 2.0_f64.to_radians();

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    stiffness_y: f64,
    stiffness_load_y: f64,
    carcass_y_n_per_m: f64,
    #[serde(default)]
    relaxation_speed_y_s_per_m: f64,
    loads_n: Vec<u32>,
    steps_per_period: usize,
    periods: usize,
}

#[derive(Serialize)]
struct ResultRow {
    normal_load_n: u32,
    speed_kmh: u32,
    real_n_per_rad: f64,
    imag_n_per_rad: f64,
    cornering_stiffness_n_per_rad: f64,
    relaxation_length_m: f64,
}

fn harmonic(
    tire: &Tire,
    load: u32,
    speed: u32,
    n: usize,
    periods: usize,
) -> Result<ResultRow, String> {
    let v = f64::from(speed) / 3.6;
    let dt = 1.0 / n as f64;
    let point = Contact {
        load_n: f64::from(load),
        friction: 1.,
        radius_m: 0.32,
        spin_rad_s: v / 0.32,
        along_mps: v,
        across_mps: 0.,
        deflection_m: [0.; 2],
    };
    // Maintain pure lateral slip. Only the transverse deflection is dynamic.
    let eval = |q: f64, sine: f64| {
        tire.respond(&Contact {
            across_mps: -v * (A * sine).tan(),
            deflection_m: [0., q],
            ..point
        })
    };
    let mut q = 0.;
    let (mut re, mut im) = (0., 0.);
    for j in 0..periods * n {
        let phase = TAU * (j % n) as f64 * dt;
        let (s, c) = phase.sin_cos();
        let mid = (phase + 0.5 * TAU * dt).sin();
        let now = eval(q, s);
        if j >= (periods - 1) * n {
            re += now.force_n[1] * s;
            im += now.force_n[1] * c;
        }
        let k1 = now.deflection_rate_mps[1];
        let k2 = eval(q + 0.5 * dt * k1, mid).deflection_rate_mps[1];
        let k3 = eval(q + 0.5 * dt * k2, mid).deflection_rate_mps[1];
        let k4 = eval(q + dt * k3, (phase + TAU * dt).sin()).deflection_rate_mps[1];
        q += dt * (k1 + 2. * k2 + 2. * k3 + k4) / 6.;
    }
    re *= 2. * dt / A;
    im *= 2. * dt / A;
    let gain = (re * re + im * im) / re;
    let length = -v * im / (TAU * re);
    if !(re > 0. && gain.is_finite() && length.is_finite() && length > 0.) {
        return Err(format!(
            "invalid first-order response at {load} N and {speed} km/h"
        ));
    }
    Ok(ResultRow {
        normal_load_n: load,
        speed_kmh: speed,
        real_n_per_rad: re,
        imag_n_per_rad: im,
        cornering_stiffness_n_per_rad: gain,
        relaxation_length_m: length,
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let req: Request = serde_json::from_reader(std::io::stdin().lock().take(16384))?;
    if !(5.0..=40.).contains(&req.stiffness_y)
        || !(0.0..=5.).contains(&req.stiffness_load_y)
        || !(40000.0..=400000.).contains(&req.carcass_y_n_per_m)
        || !(0.0..=1.).contains(&req.relaxation_speed_y_s_per_m)
        || !(1..=5).contains(&req.loads_n.len())
        || !req
            .loads_n
            .iter()
            .all(|l| [2000, 3000, 4000, 5000, 6000].contains(l))
        || !matches!(req.steps_per_period, 2000 | 4000)
        || !(4..=8).contains(&req.periods)
    {
        return Err("outside lateral test domain".into());
    }
    let tire = Tire {
        stiffness_y: req.stiffness_y,
        stiffness_load_y: req.stiffness_load_y,
        carcass_y_n_per_m: req.carcass_y_n_per_m,
        relaxation_speed_y_s_per_m: req.relaxation_speed_y_s_per_m,
        relaxation_cap_mps: 20.,
        ..Tire::default()
    };
    let mut rows = Vec::new();
    for load in req.loads_n {
        for speed in [30, 40, 50, 60, 70] {
            rows.push(harmonic(
                &tire,
                load,
                speed,
                req.steps_per_period,
                req.periods,
            )?);
        }
    }
    serde_json::to_writer(std::io::stdout().lock(), &rows)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vms_vehicle::{GRAVITY, Input, Params, validate};

    #[test]
    fn exploratory_fit_meets_sedan_parameter_bounds() {
        let tire = Tire {
            stiffness_y: 11.613732344576587,
            stiffness_load_y: 1.6353249545552342,
            carcass_y_n_per_m: 146098.71339894217,
            relaxation_speed_y_s_per_m: 0.10763262147982891,
            relaxation_cap_mps: 20.,
            ..Tire::default()
        };
        let example: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/full/advanced.json")).unwrap();
        let mut vehicle = example["vehicle"].clone();
        vehicle.as_object_mut().unwrap().remove("preset");
        let mut p: Params = serde_json::from_value(vehicle).unwrap();
        p.tire = Some([tire; 2]);
        let u = Input {
            speed_kmh: example["speed_kmh"].as_f64().unwrap(),
            controls: serde_json::from_value(example["controls"].clone()).unwrap(),
            road: vms_vehicle::Road {
                height_m: 0.,
                ..Default::default()
            },
        };
        let load = 3.
            * GRAVITY
            * (0.5 * p.sprung_mass_kg * p.a_m.max(p.b_m) / (p.a_m + p.b_m) + p.unsprung_mass_kg);
        for mu in [p.mu, 1.] {
            p.mu = mu;
            validate(
                &p,
                &u,
                example["solver"]["step_us"].as_u64().unwrap() as u32,
            )
            .unwrap();
            let peak = tire.peak_n(load, mu);
            let factor = (1. + tire.relaxation_speed_y_s_per_m * tire.relaxation_cap_mps).sqrt();
            let stretch =
                (peak[0] / tire.carcass_x_n_per_m).max(peak[1] * factor / tire.carcass_y_n_per_m);
            println!("mu={mu} load={load} N max deflection bound={stretch} m");
            assert!(stretch <= 0.25);
        }
    }
    #[test]
    fn positive_gain_lag_and_convergence() {
        let t = Tire::default();
        let a = harmonic(&t, 4000, 30, 2000, 4).unwrap();
        let b = harmonic(&t, 4000, 30, 4000, 8).unwrap();
        assert!(a.real_n_per_rad > 0. && a.imag_n_per_rad < 0.);
        assert!((a.relaxation_length_m / b.relaxation_length_m - 1.).abs() < 1e-7);
        assert!(
            (a.cornering_stiffness_n_per_rad / b.cornering_stiffness_n_per_rad - 1.).abs() < 1e-7
        );
    }
}

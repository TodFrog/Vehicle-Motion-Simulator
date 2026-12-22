//! Force laws of the transient tire and the nonlinear suspension on their own.
mod common;
use common::*;
use vms_vehicle::{Params, Suspension, Tire, tire::Contact};

fn at(load_n: f64, slip: [f64; 2], along_mps: f64, deflection_m: [f64; 2]) -> Contact {
    Contact {
        load_n,
        friction: 1.0,
        radius_m: 0.32,
        spin_rad_s: (along_mps + slip[0]) / 0.32,
        along_mps,
        across_mps: -slip[1],
        deflection_m,
    }
}

/// Deterministic uniform numbers in 0..1.
fn uniform() -> impl FnMut() -> f64 {
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1_u64 << 53) as f64
    }
}

fn random_tire(next: &mut impl FnMut() -> f64) -> Tire {
    let mut between = |low: f64, high: f64| low + (high - low) * next();
    Tire {
        peak_x: between(0.5, 1.6),
        peak_y: between(0.5, 1.6),
        peak_load_x: between(0.0, 1.0),
        peak_load_y: between(0.0, 1.0),
        stiffness_x: between(5.0, 40.0),
        stiffness_y: between(5.0, 40.0),
        stiffness_load_x: between(0.0, 2.0),
        stiffness_load_y: between(0.0, 2.0),
        shape_x: between(1.0, 1.9),
        shape_y: between(1.0, 1.9),
        curvature_x: between(-5.0, 1.0),
        curvature_y: between(-5.0, 1.0),
        carcass_x_n_per_m: between(5e4, 1e6),
        carcass_y_n_per_m: between(5e4, 1e6),
        damping_x_n_s_per_m: between(0.0, 5e3),
        damping_y_n_s_per_m: between(0.0, 5e3),
        ..Tire::default()
    }
}

#[test]
fn optional_models_are_absent_from_old_files_and_strict_in_new_ones() {
    let text = serde_json::to_string(&Params::default()).unwrap();
    assert!(!text.contains("\"tire\"") && !text.contains("suspension"));
    let both = Params {
        tire: Some([Tire::default(); 2]),
        suspension: Some([Suspension::default(); 2]),
        ..Params::default()
    };
    let text = serde_json::to_string(&both).unwrap();
    assert_eq!(serde_json::from_str::<Params>(&text).unwrap(), both);
    let partial: Params = serde_json::from_str(r#"{"tire":[{"peak_x":1.3},{}]}"#).unwrap();
    assert_eq!(partial.tire.unwrap()[0].peak_x, 1.3);
    assert_eq!(partial.tire.unwrap()[1], Tire::default());
    for bad in [
        r#"{"tire":[{}]}"#,
        r#"{"tire":[{"grip":1},{}]}"#,
        r#"{"suspension":[{},{"stop":1}]}"#,
    ] {
        assert!(serde_json::from_str::<Params>(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_wheel_without_load_has_no_force_but_keeps_finite_rates() {
    let tire = Tire::default();
    for along in [-20.0, 0.0, 1e-6, 60.0] {
        for slip in [[0.0, 0.0], [5.0, -3.0], [-60.0, 20.0]] {
            let r = tire.respond(&at(0.0, slip, along, [0.01, -0.02]));
            assert_eq!(r.force_n, [0.0; 2]);
            assert_eq!(r.rolling_nm, 0.0);
            assert!(
                r.deflection_rate_mps
                    .iter()
                    .chain(&r.decay_per_s)
                    .all(|x| x.is_finite())
            );
        }
    }
    assert_eq!(tire.steady_force_n(0.0, 1.0, [0.1, 0.1]), [0.0; 2]);
}

#[test]
fn force_direction_is_right_at_standstill_and_in_reverse() {
    let tire = Tire::default();
    for along in [0.0, 0.005, 5.0, -0.005, -5.0] {
        for (slip, sign) in [([0.2, 0.0], [1.0, 0.0]), ([0.0, 0.2], [0.0, 1.0])] {
            for direction in [1.0, -1.0] {
                let slip = slip.map(|s| s * direction);
                // Settle the deflection, then look at the force.
                let decay = tire.respond(&at(4000.0, slip, along, [0.0; 2])).decay_per_s;
                let u = [slip[0] / decay[0], slip[1] / decay[1]];
                let force = tire.respond(&at(4000.0, slip, along, u)).force_n;
                for i in 0..2 {
                    if sign[i] == 0.0 {
                        close("no cross force", force[i], 0.0, 1e-9);
                    } else {
                        assert!(force[i] * direction > 100.0, "{along} {slip:?} {force:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn settled_transient_force_equals_the_steady_characteristic() {
    let tire = Tire::default();
    for load in [800.0, 4000.0, 9000.0] {
        for slip in [[0.002, 0.0], [0.05, 0.03], [-0.1, 0.1], [-1.0, 0.5]] {
            let v = 20.0;
            let speeds = slip.map(|s| s * v);
            let decay = tire.respond(&at(load, speeds, v, [0.0; 2])).decay_per_s;
            let u = [speeds[0] / decay[0], speeds[1] / decay[1]];
            let actual = tire.respond(&at(load, speeds, v, u)).force_n;
            let expected = tire.steady_force_n(load, 1.0, slip);
            for i in 0..2 {
                close("steady", actual[i], expected[i], 1e-5 * load);
            }
        }
    }
}

#[test]
fn force_peaks_at_the_coefficient_and_falls_when_sliding() {
    let tire = Tire::default();
    for load in [1000.0, 4000.0, 8000.0] {
        let peak = tire.peak_n(load, 0.8);
        for axis in 0..2 {
            let force = |slip: f64| {
                let mut s = [0.0; 2];
                s[axis] = slip;
                tire.steady_force_n(load, 0.8, s)[axis]
            };
            let curve: Vec<f64> = (1..5000).map(|i| force(f64::from(i) * 2e-4)).collect();
            let top = curve.iter().copied().fold(0.0, f64::max);
            close("peak", top, peak[axis], 1e-4 * peak[axis]);
            let place = curve.iter().position(|f| *f == top).unwrap() as f64 * 2e-4;
            assert!((0.05..0.3).contains(&place), "peak at slip {place}");
            assert!(force(5.0) < 0.95 * top && force(5.0) > 0.5 * top);
            // Initial slope is the slip stiffness, independent of friction.
            let slope = force(1e-6) / 1e-6;
            let expected = tire.slip_stiffness_n(load)[axis];
            close("slope", slope, expected, 1e-4 * expected);
        }
    }
    // Coefficients fall with load while the forces keep growing.
    let (light, heavy) = (tire.peak_n(2000.0, 1.0), tire.peak_n(8000.0, 1.0));
    let (soft, stiff) = (tire.slip_stiffness_n(2000.0), tire.slip_stiffness_n(8000.0));
    for i in 0..2 {
        assert!(heavy[i] > light[i] && heavy[i] < 4.0 * light[i]);
        assert!(stiff[i] > soft[i] && stiff[i] < 4.0 * soft[i]);
    }
    let nominal = tire.peak_n(4000.0, 1.0);
    close("nominal x", nominal[0], 4400.0, 1e-9);
    close("nominal y", nominal[1], 4200.0, 1e-9);
}

#[test]
fn lateral_force_builds_up_over_the_relaxation_length() {
    let tire = Tire::default();
    let (load, v, slip) = (4000.0, 10.0, 0.001);
    let length = tire.relaxation_m(load)[1];
    let steady = tire.steady_force_n(load, 1.0, [0.0, slip])[1];
    let (dt, mut u) = (1e-5, 0.0);
    let steps = (length / v / dt).round() as u32;
    for _ in 0..steps {
        u += dt
            * tire
                .respond(&at(load, [0.0, slip * v], v, [0.0, u]))
                .deflection_rate_mps[1];
    }
    let share = tire.carcass_y_n_per_m * u / steady;
    close("after one length", share, 1.0 - (-1.0_f64).exp(), 2e-3);
}

#[test]
fn tire_never_creates_energy_and_stays_in_the_friction_ellipse() {
    let mut next = uniform();
    let (mut limited, mut worst) = (0, f64::INFINITY);
    for i in 0..200_000 {
        let mut tire = random_tire(&mut next);
        if i % 2 == 1 {
            tire.relaxation_speed_y_s_per_m = next();
            tire.relaxation_cap_mps = 1.0 + 99.0 * next();
        }
        let load = 12_000.0 * next().powi(3);
        let peak = tire.peak_n(load, 1.0);
        // Up to twice the peak deflection, as after a sudden loss of load.
        let u = [
            (4.0 * next() - 2.0) * peak[0] / tire.carcass_x_n_per_m,
            (4.0 * next() - 2.0) * peak[1] / tire.carcass_y_n_per_m,
        ];
        let size = 10.0_f64.powf(6.0 * next() - 4.5);
        let slip = [size * (2.0 * next() - 1.0), size * (2.0 * next() - 1.0)];
        let along = 10.0_f64.powf(6.0 * next() - 4.0) * (next() - 0.5).signum();
        let r = tire.respond(&at(load, slip, along, u));
        let ellipse = (r.force_n[0] / peak[0]).hypot(r.force_n[1] / peak[1]);
        assert!(ellipse <= 1.0 + 1e-12, "{ellipse}");
        let supplied = r.force_n[0] * slip[0] + r.force_n[1] * slip[1];
        let stored = tire.carcass_x_n_per_m * u[0] * r.deflection_rate_mps[0]
            + tire.carcass_y_n_per_m * u[1] * r.deflection_rate_mps[1];
        let scale = 1e-9 + supplied.abs() + stored.abs();
        let loss = (supplied - stored) / scale;
        worst = worst.min(loss);
        limited += u32::from(r.limit < 1.0);
        assert!(
            loss > -1e-9,
            "{loss} {supplied} {stored} {r:?} {tire:?} {slip:?} {along}"
        );
    }
    println!("{limited} of 200000 cases at the limit, smallest relative loss {worst:e}");
    assert!(limited > 10_000);
}

#[test]
fn speed_dependent_lateral_relaxation_preserves_settled_combined_forces() {
    let tire = Tire {
        relaxation_speed_y_s_per_m: 0.125,
        relaxation_cap_mps: 20.,
        ..Default::default()
    };
    for load in [2000., 4000., 6000.] {
        for v in [-35.0_f64, -8., 5., 15., 20., 45.] {
            let length = tire.relaxation_at_m(load, v);
            let factor = 1. + 0.125 * v.abs().min(20.);
            close(
                "nominal lateral length",
                length[1],
                tire.relaxation_m(load)[1] * factor,
                1e-12,
            );
            assert_eq!(length[0], tire.relaxation_m(load)[0]);
            for ratio in [[0., 1e-5], [0.1, -0.045], [-0.4, 0.5]] {
                let speed = v.hypot(tire.low_speed_mps);
                let slip = ratio.map(|r| r * speed);
                let mut c = at(load, slip, v, [0.; 2]);
                let initial = tire.respond(&c);
                let target = tire.steady_force_n(load, 1., ratio);
                // Integrate independently rather than substituting u in F.
                let dt = 0.08 / initial.decay_per_s[0].max(initial.decay_per_s[1]);
                let mut elapsed = 0.;
                let mut reached = None;
                for _ in 0..60_000 {
                    let r = tire.respond(&c);
                    for j in 0..2 {
                        c.deflection_m[j] += dt * r.deflection_rate_mps[j];
                    }
                    elapsed += dt;
                    if ratio[1] == 1e-5
                        && reached.is_none()
                        && c.deflection_m[1]
                            >= (1. - (-1.0_f64).exp()) * initial.deflection_rate_mps[1]
                                / initial.decay_per_s[1]
                    {
                        reached = Some(elapsed * speed);
                    }
                    if elapsed * initial.decay_per_s[0].min(initial.decay_per_s[1]) > 35. {
                        break;
                    }
                }
                if ratio[1] == 1e-5 {
                    close(
                        "lateral 1-e^-1 distance",
                        reached.unwrap(),
                        length[1],
                        length[1] * 0.045,
                    );
                }
                let settled = tire.respond(&c);
                for (actual, expected) in settled.force_n.into_iter().zip(target) {
                    close("settled force", actual, expected, 1e-6);
                }
            }
        }
    }
}

#[test]
fn rolling_resistance_opposes_spin_and_grows_with_speed() {
    let tire = Tire::default();
    let moment = |v: f64| tire.respond(&at(4000.0, [0.0; 2], v, [0.0; 2])).rolling_nm;
    assert_eq!(moment(0.0), 0.0);
    close("slow", moment(10.0), -4000.0 * 0.32 * 0.01, 0.05);
    close("reverse", moment(-10.0), -moment(10.0), 1e-12);
    assert!(moment(50.0) < 1.5 * moment(10.0));
}

#[test]
fn suspension_reduces_to_the_linear_model() {
    let axle = Suspension {
        spring_n_per_m: 25_000.0,
        compression_low_n_s_per_m: 1500.0,
        compression_high_n_s_per_m: 1500.0,
        rebound_low_n_s_per_m: 1500.0,
        rebound_high_n_s_per_m: 1500.0,
        bump_stop_n_per_m: 0.0,
        rebound_stop_n_per_m: 0.0,
        ..Suspension::default()
    };
    for (c, v) in [(0.1, 0.3), (-0.2, -2.0), (0.0, 1.0)] {
        close(
            "linear",
            axle.force_n(c, v),
            25_000.0 * c + 1500.0 * v,
            1e-9,
        );
    }
}

#[test]
fn damper_is_asymmetric_digressive_and_dissipative() {
    let axle = Suspension::default();
    let slope = |v: f64| (axle.damper_n(v + 1e-7) - axle.damper_n(v - 1e-7)) / 2e-7;
    close("compression, slow", slope(1e-3), 2200.0, 2.0);
    close("compression, fast", slope(5.0), 900.0, 1.0);
    close("rebound, slow", slope(-1e-3), 3600.0, 2.0);
    close("rebound, fast", slope(-5.0), 1800.0, 1.0);
    for i in -300..300 {
        let v = f64::from(i) * 0.01;
        assert!(axle.damper_n(v) * v >= 0.0);
        assert!((890.0..3610.0).contains(&slope(v + 0.005)));
    }
}

#[test]
fn stops_only_push_and_the_suspension_never_creates_energy() {
    let axle = Suspension::default();
    let free = Suspension {
        bump_stop_n_per_m: 0.0,
        rebound_stop_n_per_m: 0.0,
        ..axle
    };
    for i in -200..=200 {
        let c = f64::from(i) * 1e-3;
        for v in [-8.0, -1.0, -0.01, 0.0, 0.01, 1.0, 8.0] {
            let stop = axle.force_n(c, v) - free.force_n(c, v);
            if c > axle.bump_gap_m {
                assert!(stop >= -1e-9);
            } else if c < -axle.rebound_gap_m {
                assert!(stop <= 1e-9);
            } else {
                assert_eq!(stop, 0.0);
            }
            let h = 1e-6;
            let elastic = (axle.energy_j(c + h) - axle.energy_j(c - h)) / (2.0 * h);
            close("energy slope", axle.force_n(c, 0.0), elastic, 0.2);
            assert!((axle.force_n(c, v) - axle.force_n(c, 0.0)) * v >= -1e-9);
        }
        let stiffness = (axle.force_n(c + 1e-6, 0.0) - axle.force_n(c - 1e-6, 0.0)) / 2e-6;
        assert!((29_999.0..230_001.0).contains(&stiffness), "{stiffness}");
    }
    assert!(axle.force_n(0.12, 0.0) > 30_000.0 * 0.12 + 5_000.0);
}

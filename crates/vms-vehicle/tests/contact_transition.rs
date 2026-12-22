//! Wheels that gain or lose load within one step, and the bound that guards
//! the explicit reference path. The conditions follow from the equations, not
//! from a particular integrator.
mod common;
use common::*;
use vms_vehicle::{idx::*, tire::Contact, *};

fn car() -> Params {
    Params {
        tire: Some([Tire::default(); 2]),
        ..Params::default()
    }
}

/// Car at rest height with every wheel moved vertically to carry `load_n`.
fn on_load(v: &Params, load_n: f64, wheel_vz: f64, vx: f64, spin: f64) -> State {
    let input = flat(0.0);
    let mut s = initial(v, &input);
    let rest = observe(v, &input, 0.0, &s).tire_fz_n;
    s[VX] = vx;
    for i in 0..4 {
        s[WHEEL_Z + i] = (rest[i] - load_n) / v.tire_n_per_m;
        s[WHEEL_VZ + i] = wheel_vz;
        s[SPIN + i] = spin;
    }
    s
}

/// Puts each longitudinal deflection at its steady value for `load_n`.
fn settle(v: &Params, s: &mut State, load_n: f64) {
    for i in 0..4 {
        let at = Contact {
            load_n,
            friction: v.mu,
            radius_m: v.wheel_radius_m,
            spin_rad_s: s[SPIN + i],
            along_mps: s[VX],
            across_mps: 0.0,
            deflection_m: [0.0; 2],
        };
        let r = v.tire.unwrap()[i / 2].respond(&at);
        s[TIRE_UX + i] = r.limit * (s[SPIN + i] * v.wheel_radius_m - s[VX]) / r.decay_per_s[0];
    }
}

fn advance(v: &Params, start: &State, step_us: u32, total_us: u32, rk4: bool) -> State {
    let (input, dt, mut s) = (flat(0.0), f64::from(step_us) * 1e-6, *start);
    for n in 0..total_us / step_us {
        let advance = if rk4 { step_rk4 } else { step };
        advance(v, &input, f64::from(n) * dt, dt, &mut s);
    }
    s
}

fn force(v: &Params, s: &State) -> f64 {
    observe(v, &flat(0.0), 0.0, s).tire_fx_n[0]
}

/// While a wheel slides one way and loses load, its deflection can only shrink
/// toward zero, and the friction force keeps opposing the slip.
#[test]
fn unloading_a_sliding_wheel_never_reverses_its_deflection() {
    let mut failures = Vec::new();
    let mut check = |v: &Params, vx: f64, from: f64, to: f64, slip: f64| {
        let vz = (from - to) / v.tire_n_per_m / 1e-3;
        let mut start = on_load(v, from, vz, vx, vx * (1.0 - slip) / v.wheel_radius_m);
        settle(v, &mut start, from);
        let exact = advance(v, &start, 1, 1000, true);
        let peak = v.tire.unwrap()[0].peak_n(from, v.mu)[0];
        for step_us in [1000, 500, 250] {
            let end = advance(v, &start, step_us, 1000, false);
            let (u, low) = (end[TIRE_UX], start[TIRE_UX]);
            let (f, g) = (force(v, &end), force(v, &exact));
            // The reference obeys the same condition, so this is physics.
            assert!(exact[TIRE_UX] <= 1e-9 && exact[TIRE_UX] >= low * 1.001);
            if u > 1e-6 || u < low * 1.001 || f > 1.0 || (f - g).abs() > 0.15 * peak {
                failures.push(format!(
                    "{vx} m/s, {from} to {to} N, slip {slip}, {step_us} us, d0 {}: \
                     u {u:.3e} from {low:.3e}, exact {:.3e}; force {f:.1}, exact {g:.1}",
                    v.tire.unwrap()[0].damping_x_n_s_per_m,
                    exact[TIRE_UX]
                ));
            }
        }
    };
    for damping in [1000.0, 0.0] {
        let mut v = car();
        for t in v.tire.as_mut().unwrap() {
            t.damping_x_n_s_per_m = damping;
        }
        check(&v, 40.0, 600.0, 200.0, 1.0);
        for vx in [5.0, 20.0, 60.0] {
            for (from, to) in [(600.0, 50.0), (1200.0, 200.0), (300.0, 0.0)] {
                for slip in [0.3, 1.0] {
                    check(&v, vx, from, to, slip);
                }
            }
        }
    }
    println!("{} of 114 runs fail", failures.len());
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// Touching down with a slow spin and no torque: friction and rolling
/// resistance can store or remove the spin energy but not add to it.
#[test]
fn touchdown_does_not_create_wheel_energy() {
    let mut failures = Vec::new();
    for (inertia, damping) in [
        (0.05, 10_000.0),
        (0.05, 1000.0),
        (0.3, 3000.0),
        (1.2, 1000.0),
    ] {
        let mut v = car();
        v.wheel_spin_inertia_kg_m2 = inertia;
        for t in v.tire.as_mut().unwrap() {
            t.damping_x_n_s_per_m = damping;
        }
        validate(&v, &flat(0.0), 1000).unwrap();
        let start = on_load(&v, 0.0, -2.0, 0.0, 0.1);
        let energy = |s: &State| {
            0.5 * inertia * s[SPIN].powi(2)
                + 0.5 * v.tire.unwrap()[0].carcass_x_n_per_m * s[TIRE_UX].powi(2)
        };
        for total_us in [1000, 2000, 5000] {
            let exact = advance(&v, &start, 1, total_us, true);
            assert!(energy(&exact) < energy(&start));
            for step_us in [1000, 500, 250] {
                let end = advance(&v, &start, step_us, total_us, false);
                let ratio = energy(&end) / energy(&start);
                if ratio > 1.02 || (end[SPIN] - exact[SPIN]).abs() > 0.05 {
                    failures.push(format!(
                        "Iw {inertia}, d0 {damping}, {step_us} us, after {total_us} us: \
                         spin {:.4}, exact {:.4}, energy ratio {ratio:.3}",
                        end[SPIN], exact[SPIN]
                    ));
                }
            }
        }
    }
    println!("{} of 36 runs fail", failures.len());
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// Whatever `validate_rk4` accepts must relax slowly enough for its internal
/// step, for a locked wheel at any load. RK4 is stable up to about 2.785.
#[test]
fn accepted_rk4_runs_stay_inside_the_stability_limit() {
    let mut failures = Vec::new();
    let h = 1e-3 / f64::from(rk4_substeps(1000));
    for shape in [1.0, 1.05, 1.2, 1.35, 1.6, 1.9] {
        for curvature in [-0.5, 0.0, 0.9, 0.99, 0.999, 1.0] {
            let mut v = car();
            for t in v.tire.as_mut().unwrap() {
                (t.shape_x, t.shape_y) = (shape, shape);
                (t.curvature_x, t.curvature_y) = (curvature, curvature);
            }
            // Fastest accepted speed.
            let (mut low, mut high) = (0.0, 250.0);
            for _ in 0..40 {
                let middle = 0.5 * (low + high);
                match validate_rk4(&v, &flat(middle), 1000) {
                    Ok(()) => low = middle,
                    Err(_) => high = middle,
                }
            }
            assert!(low > 1.0);
            let mut largest = 0.0_f64;
            for load_n in [0.0, 50.0, 200.0, 1000.0, 4000.0] {
                for part in [0.1, 0.5, 1.0] {
                    let at = Contact {
                        load_n,
                        friction: v.mu,
                        radius_m: v.wheel_radius_m,
                        spin_rad_s: 0.0,
                        along_mps: part * low / 3.6,
                        across_mps: 0.0,
                        deflection_m: [0.0; 2],
                    };
                    let decay = v.tire.unwrap()[0].respond(&at).decay_per_s;
                    largest = largest.max(h * decay[0].max(decay[1]));
                }
            }
            if largest > 2.7 {
                failures.push(format!(
                    "C {shape}, E {curvature}, {low:.1} km/h: rate times step {largest:.3}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

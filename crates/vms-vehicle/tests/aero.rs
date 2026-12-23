use serde_json::json;
use vms_vehicle::{
    Aero, Input, Params, VehicleKind,
    catalog::{Design, edited_fields, rebase},
    idx, initial, observe, step, step_rk4, validate, validate_rk4,
};

const DRAG: Aero = Aero {
    cd: 0.3,
    front_area_m2: 2.,
    density_kg_m3: 1.2,
};

#[test]
fn drag_opposes_motion_through_the_sprung_cg() {
    let p = Params {
        aero: Some(DRAG),
        ..Params::default()
    };
    let input = Input::default();
    let m4 = 4. * p.unsprung_mass_kg;
    let d = p.cg_height_m - p.wheel_radius_m;
    let inertia = p.pitch_inertia_kg_m2 + m4 * d * d;
    let effective_mass = p.sprung_mass_kg + m4 - (m4 * d).powi(2) / inertia;
    for (vx, expected) in [
        (-20., 144.),
        (-10., 36.),
        (0., 0.),
        (10., -36.),
        (20., -144.),
    ] {
        assert!((DRAG.drag_force_n(vx) - expected).abs() < 1e-12);
        assert!(vx * DRAG.drag_force_n(vx) <= 0.);
        let mut state = initial(&p, &input);
        state[idx::VX] = vx;
        state[idx::SPIN..idx::SPIN + 4].fill(vx / p.wheel_radius_m);
        // Global heading must not change body-frame drag.
        state[idx::YAW] = 1.7;
        let o = observe(&p, &input, 0., &state);
        assert!((o.body_ax_mps2 * effective_mass - expected).abs() < 1e-8);
        assert_eq!(o.body_ay_mps2, 0.);
        assert_eq!(o.wheel_torque_nm, [0.; 4]);
    }
}

#[test]
fn coasting_slows_on_both_integrators_and_zero_cd_preserves_legacy_motion() {
    let mut input = Input {
        speed_kmh: 108.,
        ..Input::default()
    };
    input.road.height_m = 0.;
    let legacy = Params::default();
    let drag = Params {
        aero: Some(DRAG),
        ..legacy
    };
    let zero = Params {
        aero: Some(Aero { cd: 0., ..DRAG }),
        ..legacy
    };
    let mut free = initial(&legacy, &input);
    let (mut a, mut b, mut c) = (free, free, free);
    for tick in 0..2_000 {
        let t = f64::from(tick) * 0.001;
        step(&legacy, &input, t, 0.001, &mut free);
        step(&zero, &input, t, 0.001, &mut c);
        step(&drag, &input, t, 0.001, &mut a);
        step_rk4(&drag, &input, t, 0.001, &mut b);
    }
    assert_eq!(free, c);
    assert!(a[idx::VX] < 29.7 && a[idx::VX] > 29.);
    // The second-order W-method should converge towards RK4 by about
    // a factor of four with each step halving, starting from 1 ms.
    for ticks in [4_000, 8_000] {
        let h = 2. / f64::from(ticks);
        let mut fine = initial(&drag, &input);
        for tick in 0..ticks {
            step(&drag, &input, f64::from(tick) * h, h, &mut fine);
        }
        for i in [idx::X, idx::VX] {
            assert!((fine[i] - b[i]).abs() < 0.30 * (a[i] - b[i]).abs());
        }
        a = fine;
    }
    assert!((a[idx::VX] - b[idx::VX]).abs() < 1e-5);
    assert!((a[idx::X] - b[idx::X]).abs() < 1e-5);
}

#[test]
fn strict_optional_contract_and_rebase_by_field() {
    for kind in VehicleKind::ALL {
        let p = Design::standard(kind).params();
        assert!(p.aero.is_none() && serde_json::to_value(p).unwrap().get("aero").is_none());
        let p = Params {
            aero: Some(kind.aero()),
            ..p
        };
        validate(&p, &Input::default(), 1000).unwrap();
        let decoded: Params = serde_json::from_value(serde_json::to_value(p).unwrap()).unwrap();
        assert_eq!(decoded, p);
    }
    for value in [
        json!(null),
        json!({"cd":0.25}),
        json!({"cd":0.25,"density_kg_m3":1.2,"front_area_m2":2.,"wind":0.}),
    ] {
        assert!(serde_json::from_value::<Params>(json!({"aero":value})).is_err());
    }
    let old = Params {
        aero: Some(VehicleKind::Sedan.aero()),
        ..Default::default()
    };
    let new = Params {
        aero: Some(VehicleKind::Suv.aero()),
        ..Default::default()
    };
    let off = Params::default();
    assert_eq!(edited_fields(&old, &off), ["aero"]);
    assert_eq!(rebase(&old, &off, &new), off);
    assert_eq!(rebase(&off, &old, &new), old);
    for (key, value) in [
        ("cd", 0.21),
        ("front_area_m2", 2.8),
        ("density_kg_m3", 1.05),
    ] {
        let mut j = serde_json::to_value(old).unwrap();
        j["aero"][key] = json!(value);
        let edits: Params = serde_json::from_value(j).unwrap();
        let moved = rebase(&old, &edits, &new);
        assert_eq!(edited_fields(&new, &moved), [format!("aero/{key}")]);
        assert_eq!(serde_json::to_value(moved).unwrap()["aero"][key], value);
    }
}

#[test]
fn both_solvers_reject_out_of_range_or_nonfinite_coefficients() {
    for (a, key) in [
        (Aero { cd: -0.1, ..DRAG }, "cd"),
        (Aero { cd: 2.01, ..DRAG }, "cd"),
        (
            Aero {
                front_area_m2: 0.,
                ..DRAG
            },
            "front_area_m2",
        ),
        (
            Aero {
                front_area_m2: 10.1,
                ..DRAG
            },
            "front_area_m2",
        ),
        (
            Aero {
                density_kg_m3: f64::NAN,
                ..DRAG
            },
            "density_kg_m3",
        ),
        (
            Aero {
                density_kg_m3: 0.09,
                ..DRAG
            },
            "density_kg_m3",
        ),
        (
            Aero {
                density_kg_m3: 2.01,
                ..DRAG
            },
            "density_kg_m3",
        ),
    ] {
        let p = Params {
            aero: Some(a),
            ..Default::default()
        };
        for check in [validate, validate_rk4] {
            assert!(
                check(&p, &Input::default(), 1000)
                    .unwrap_err()
                    .starts_with(&format!("aero/{key} "))
            );
        }
    }
}

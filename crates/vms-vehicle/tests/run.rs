//! The shared driver against the separate calls it replaces, bit for bit.
use vms_vehicle::{
    idx::*,
    ports::Commands,
    profile::{Component, Profile, ProfileSpec},
    *,
};

const METHODS: [(Method, &str, u32); 2] = [(Method::Ros2w, "ros2w", 1), (Method::Rk4, "rk4", 20)];

#[test]
fn methods_keep_their_names_and_substeps() {
    assert_eq!(Method::ALL, METHODS.map(|m| m.0));
    for (method, id, substeps) in METHODS {
        assert_eq!(method.id(), id);
        assert_eq!(Method::parse(id), Some(method));
        assert_eq!(method.substeps(1000), substeps);
    }
    for other in ["", "RK4", "ros2w ", "euler"] {
        assert_eq!(Method::parse(other), None);
    }
}

fn bits(values: &[f64]) -> Vec<u64> {
    values.iter().map(|x| x.to_bits()).collect()
}

/// Cars and environments that reach every branch of the step: bump and
/// profile, both tires, subdivision, lift-off and all external inputs.
fn runs(road: &Profile) -> Vec<(&'static str, Params, Input, Environment<'_>)> {
    let advanced = Params {
        tire: Some([Tire::default(); 2]),
        suspension: Some([Suspension::default(); 2]),
        aero: Some(Aero {
            cd: 0.3,
            front_area_m2: 2.2,
            density_kg_m3: 1.2,
        }),
        ..Default::default()
    };
    let bump = Input {
        speed_kmh: 8.0,
        road: Road {
            track: Track::Left,
            front_distance_m: 0.1,
            height_m: 0.07,
            length_m: 0.5,
        },
        ..Default::default()
    };
    let none = Environment::default();
    let profile = Environment {
        profile: Some(road),
        ..none
    };
    let external = Environment {
        commands: Some(Commands {
            steer_rad: [0.03, 0.02, -0.01, 0.0],
            drive_nm: [0.0, 0.0, 120.0, 90.0],
            brake_nm: [200.0, 0.0, 0.0, 0.0],
        }),
        road_m: Some([0.0, 0.01, -0.06, 0.0]),
        actuator_n: [300.0, 0.0, -200.0, 0.0],
        ..none
    };
    let flat = Input {
        road: Road {
            height_m: 0.0,
            ..bump.road
        },
        ..bump
    };
    vec![
        ("brush tire, bump", Params::default(), bump, none),
        ("transient tire, bump", advanced, bump, none),
        ("transient tire, profile", advanced, flat, profile),
        ("external inputs", advanced, flat, external),
    ]
}

#[test]
fn the_driver_repeats_the_separate_calls_bit_for_bit() {
    let road = ProfileSpec::Synthetic {
        spacing_m: 0.05,
        components: vec![Component::Sine {
            start_m: 0.0,
            length_m: 20.0,
            taper_m: 0.5,
            wavelength_m: 1.0,
            amplitudes_m: [0.02, 0.015],
            phases_deg: [0.0, 40.0],
        }],
    }
    .build(42)
    .unwrap();
    let mut divided = 0;
    for (name, p, u, env) in runs(&road) {
        for method in Method::ALL {
            let stepper = Stepper::new(&p, &u, method, 1000);
            stepper.validate(&env).unwrap();
            let mut state = initial(&p, &u);
            let (mut az, mut min_fz, mut limited) = (0.0_f64, f64::INFINITY, 0);
            for tick in 0..=300 {
                let t = f64::from(tick) * 1e-3;
                assert_eq!(stepper.time_s(tick).to_bits(), t.to_bits());
                stepper.check(&env, &state).unwrap();
                let stage = stepper.evaluate(env, t, &state);
                let seen = observe_with(&p, &u, t, &state, env);
                let at = format!("{name}, {}, tick {tick}", method.id());
                assert_eq!(
                    bits(&stage.observations().channels()),
                    bits(&seen.channels()),
                    "{at}"
                );
                az = az.max(seen.body_az_mps2.abs());
                min_fz = seen.tire_fz_n.into_iter().fold(min_fz, f64::min);
                if tick == 300 {
                    break;
                }
                let (next, report) = stage.advance().unwrap();
                match method {
                    Method::Ros2w => {
                        let old = try_step_with(&p, &u, t, 1e-3, &mut state, env).unwrap();
                        assert_eq!(report, old, "{at}");
                        divided += u32::from(old.accepted > 1);
                        limited += u32::from(old.limit_reached);
                    }
                    Method::Rk4 => {
                        try_step_rk4_with(&p, &u, t, 1e-3, &mut state, env).unwrap();
                        assert_eq!((report.accepted, report.limit_reached), (20, false));
                    }
                }
                assert_eq!(bits(&next), bits(&state), "{at}");
            }
            let out = stepper.run(env, 300).unwrap();
            assert_eq!(bits(&out.state), bits(&state), "{name}");
            assert_eq!(out.peak_az_mps2.to_bits(), az.to_bits(), "{name}");
            assert_eq!(out.min_fz_n.to_bits(), min_fz.to_bits(), "{name}");
            assert_eq!(out.intervals_at_limit, limited, "{name}");
        }
    }
    assert!(divided > 0);
}

#[test]
fn a_run_names_the_step_that_fails() {
    let p = Params::default();
    let u = Input::default();
    // The actuators pull the body down until it leaves the model range.
    let env = Environment {
        actuator_n: [-20_000.0; 4],
        ..Default::default()
    };
    for method in Method::ALL {
        let stepper = Stepper::new(&p, &u, method, 1000);
        let mut state = initial(&p, &u);
        let mut tick = 0;
        let error = loop {
            stepper.check(&env, &state).unwrap();
            match stepper
                .evaluate(env, stepper.time_s(tick), &state)
                .advance()
            {
                Ok((next, _)) => state = next,
                Err(e) => break e,
            }
            tick += 1;
        };
        assert!(error.contains("left the model range"), "{error}");
        assert!(state[Z].abs() <= 0.5 && tick > 10);
        assert_eq!(
            stepper.run(env, tick + 5).unwrap_err(),
            format!("step {}: {error}", tick + 1)
        );
        let out = stepper.run(env, tick).unwrap();
        assert_eq!(out.state, state);
    }
}

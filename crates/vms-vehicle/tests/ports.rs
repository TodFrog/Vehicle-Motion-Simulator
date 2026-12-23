//! Held four-corner commands, test plates and ideal suspension forces.
use vms_vehicle::{idx::*, ports::Commands, profile::Profile, *};

fn extended() -> Params {
    Params {
        tire: Some([Tire::default(); 2]),
        suspension: Some([Suspension::default(); 2]),
        ..Default::default()
    }
}

#[test]
fn unloaded_wheel_deflection_decays_and_stiff_rk4_is_rejected_atomically() {
    let p = extended();
    let u = Input {
        speed_kmh: 0.,
        ..Default::default()
    };
    let e = Environment {
        road_m: Some([-0.05, 0., 0., 0.]),
        ..Default::default()
    };
    e.validate(&p, &u, 1000, Method::Rk4).unwrap();
    let mut s = initial(&p, &u);
    s[SPIN] = 150.;
    s[TIRE_UX] = 1e-4;
    let rate = p.tire.unwrap()[0]
        .respond(&tire::Contact {
            load_n: 0.,
            friction: p.mu,
            radius_m: p.wheel_radius_m,
            spin_rad_s: 150.,
            along_mps: 0.,
            across_mps: 0.,
            deflection_m: [1e-4, 0.],
        })
        .decay_per_s[0];
    assert!(rate * 5e-5 > 2.78);
    check_state(&s).unwrap();
    let before = s;
    let err = try_step_rk4_with(&p, &u, 0., 0.001, &mut s, e).unwrap_err();
    assert!(err.contains("rk4"), "{err}");
    assert_eq!(s, before);
    let mut reference = s;
    e.validate(&p, &u, 1, Method::Rk4).unwrap();
    try_step_rk4_with(&p, &u, 0., 1e-6, &mut reference, e).unwrap();
    assert!((0.0..1e-4).contains(&reference[TIRE_UX]));
    try_step_with(&p, &u, 0., 5e-5, &mut s, e).unwrap();
    assert!(s[TIRE_UX].abs() < 1e-4);
}

#[test]
fn lifted_wheel_brakes_independently_until_the_plate_returns() {
    let p = extended();
    let u = Input {
        speed_kmh: 72.,
        ..Default::default()
    };
    let mut e = Environment {
        commands: Some(Commands {
            brake_nm: [0., 0., 0., 1800.],
            ..Default::default()
        }),
        road_m: Some([0., 0., 0., -0.1]),
        ..Default::default()
    };
    e.validate(&p, &u, 500, Method::Ros2w).unwrap();
    let mut s = initial(&p, &u);
    let start = s[SPIN + 3];
    for tick in 0..20 {
        let t = f64::from(tick) * 0.0005;
        let o = observe_with(&p, &u, t, &s, e);
        assert_eq!([o.tire_fz_n[3], o.tire_fx_n[3], o.tire_fy_n[3]], [0.; 3]);
        assert!(o.wheel_torque_nm[3] < -1790.);
        let spin = s[SPIN + 3];
        try_step_with(&p, &u, t, 0.0005, &mut s, e).unwrap();
        assert!(s[SPIN + 3] < spin);
    }
    // 1800 Nm / 1.2 kg m^2 over 10 ms. Brake regularization at this
    // speed introduces less than 0.001 rad/s difference.
    assert!((start - s[SPIN + 3] - 15.).abs() < 0.001);
    e.road_m = Some([0.; 4]);
    let o = observe_with(&p, &u, 0.01, &s, e);
    assert!(o.tire_fz_n[3] > 0. && o.tire_fx_n[3] < 0.);
}

#[test]
fn port_validation_covers_each_corner_and_the_worst_brake() {
    let p = Params::default();
    let u = Input::default();
    for i in 0..4 {
        for (name, value) in [
            ("steer_rad", std::f64::consts::FRAC_PI_4 + 1e-6),
            ("drive_nm", -10001.),
            ("brake_nm", -1.),
            ("road_m", 0.3001),
            ("actuator_n", 20001.),
        ] {
            for v in [value, f64::NAN, f64::NEG_INFINITY] {
                let mut c = Commands::default();
                let mut plates = [0.; 4];
                let mut forces = [0.; 4];
                match name {
                    "steer_rad" => c.steer_rad[i] = v,
                    "drive_nm" => c.drive_nm[i] = v,
                    "brake_nm" => c.brake_nm[i] = v,
                    "road_m" => plates[i] = v,
                    _ => forces[i] = v,
                }
                let e = Environment {
                    commands: Some(c),
                    road_m: Some(plates),
                    actuator_n: forces,
                    ..Default::default()
                };
                assert!(
                    e.validate(&p, &u, 500, Method::Ros2w)
                        .unwrap_err()
                        .contains(&format!("{name}[{i}]"))
                );
            }
        }
        let mut c = Commands::default();
        c.brake_nm[i] = 7000.;
        let e = Environment {
            commands: Some(c),
            ..Default::default()
        };
        // Legal torque, but too large a spin change over a 1 ms step.
        e.validate(&p, &u, 500, Method::Ros2w).unwrap();
        assert!(e.validate(&p, &u, 1000, Method::Ros2w).is_err());
    }
}

#[test]
fn four_corner_commands_override_the_ramp_and_occupy_distinct_channels() {
    let p = extended();
    let u = Input {
        controls: Controls {
            front_drive_nm: 900.,
            rear_steer_deg: 10.,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut s = initial(&p, &u);
    s[SPIN..SPIN + 4].copy_from_slice(&[12., -30., 0., 20.]);
    s[P] = 0.08;
    s[Q] = -0.4;
    let c = Commands {
        steer_rad: [0.10, -0.15, -0.05, 0.18],
        drive_nm: [100., -200., 50., 0.],
        brake_nm: [200., 500., 150., 950.],
    };
    let heights = [0.001, 0.002, -0.003, -0.04];
    let e = Environment {
        road_m: Some(heights),
        commands: Some(c),
        ..Default::default()
    };
    e.validate(&p, &u, 500, Method::Ros2w).unwrap();
    let o = observe_with(&p, &u, 0., &s, e);
    let channels = o.channels();
    assert_eq!(channels, observe_with(&p, &u, 1., &s, e).channels());
    assert_eq!(
        &channels[..3],
        &[o.body_ax_mps2, o.body_ay_mps2, o.body_az_mps2]
    );
    assert_eq!(&channels[3..7], &heights);
    assert_eq!(&channels[7..11], &o.tire_fz_n);
    assert_eq!(&channels[11..15], &o.tire_fx_n);
    assert_eq!(&channels[15..19], &o.tire_fy_n);
    assert_eq!(&channels[19..23], &o.slip_ratio);
    assert_eq!(&channels[23..27], &o.slip_angle_rad);
    assert_eq!(&channels[27..31], &o.compression_m);
    assert_eq!(&channels[31..35], &o.suspension_n);
    assert_eq!(&channels[39..], &c.steer_rad);
    for i in 0..4 {
        let (sin, cos) = c.steer_rad[i].sin_cos();
        let relative = s[SPIN + i] - s[Q] * cos + s[P] * sin;
        let expected = c.drive_nm[i] - c.brake_nm[i] * relative / relative.hypot(BRAKE_SPIN);
        assert!((channels[35 + i] - expected).abs() < 1e-10);
    }
    // A lifted wheel can still receive brake torque, but cannot transmit force.
    assert_eq!([o.tire_fz_n[3], o.tire_fx_n[3], o.tire_fy_n[3]], [0.; 3]);
    assert!(o.wheel_torque_nm[3] < 0.);
}

#[test]
fn static_balance_and_equal_opposite_actuator_reaction() {
    for p in [Params::default(), extended()] {
        let u = Input {
            speed_kmh: 0.,
            ..Default::default()
        };
        let mut s = initial(&p, &u);
        let mut e = Environment {
            road_m: Some([0.; 4]),
            commands: Some(Commands::default()),
            ..Default::default()
        };
        let o = observe_with(&p, &u, 0., &s, e);
        let weight = (p.sprung_mass_kg + 4. * p.unsprung_mass_kg) * GRAVITY;
        assert!((o.tire_fz_n.iter().sum::<f64>() - weight).abs() < 1e-9);
        try_step_with(&p, &u, 0., 0.001, &mut s, e).unwrap();
        assert_eq!(s, [0.; 36]);
        e.actuator_n[0] = 1000.;
        e.validate(&p, &u, 1, Method::Ros2w).unwrap();
        try_step_with(&p, &u, 0., 1e-6, &mut s, e).unwrap();
        // FL force raises the left side and the nose, pushing the wheel down.
        assert!(s[P] > 0. && s[Q] < 0. && s[VZ] > 0. && s[WHEEL_VZ] < 0.);
        let body = p.sprung_mass_kg * s[VZ];
        let wheels = p.unsprung_mass_kg * s[WHEEL_VZ..WHEEL_VZ + 4].iter().sum::<f64>();
        assert!((body + wheels).abs() < 1e-12);
    }
}

#[test]
fn profile_uses_wheel_station_and_side_and_excludes_test_plates() {
    let p = Params::default();
    let u = Input::default();
    let profile = Profile::from_nodes(
        1.,
        vec![
            [0.; 4],
            [0.01, 0., -0.01, 0.],
            [0.02, 0.02, 0., 0.],
            [0.04, 0., 0.01, 0.],
            [0.05, 0., 0.03, 0.],
        ],
    )
    .unwrap();
    let mut e = Environment {
        profile: Some(&profile),
        ..Default::default()
    };
    e.validate(&p, &u, 1000, Method::Ros2w).unwrap();
    let mut s = initial(&p, &u);
    s[X] = 2.;
    let o = observe_with(&p, &u, 0., &s, e);
    assert_eq!(o.road_m, [0.02, 0., 0., 0.]);
    assert!(o.body_ax_mps2 < 0.);
    e.road_m = Some(o.road_m);
    assert!(e.validate(&p, &u, 1000, Method::Ros2w).is_err());
    e.profile = None;
    let flat = observe_with(&p, &u, 0., &s, e);
    assert_eq!(o.tire_fz_n, flat.tire_fz_n);
    assert!(flat.body_ax_mps2.abs() < 1e-10);
    // At ninety degrees the two axles share stations but the two sides do not.
    s[YAW] = std::f64::consts::FRAC_PI_2;
    s[X] = p.a_m + 3.;
    let o = observe_with(
        &p,
        &u,
        0.,
        &s,
        Environment {
            profile: Some(&profile),
            ..Default::default()
        },
    );
    for (i, expected) in [profile.sample(2.2, true).0, profile.sample(3.8, false).0]
        .into_iter()
        .cycle()
        .take(4)
        .enumerate()
    {
        assert!((o.road_m[i] - expected).abs() < 1e-14);
    }
}

#[test]
fn rejected_step_preserves_the_callers_state() {
    let p = extended();
    let u = Input::default();
    let mut s = initial(&p, &u);
    s[WHEEL_Z] = 0.16999;
    s[WHEEL_VZ] = 2.;
    let e = Environment::default();
    e.validate(&p, &u, 500, Method::Ros2w).unwrap();
    e.check_step(&p, &s, 0.0005).unwrap();
    let before = s;
    let err = try_step_with(&p, &u, 0., 0.0005, &mut s, e).unwrap_err();
    assert!(err.contains("stop"), "{err}");
    assert_eq!(s, before);
}

#[test]
fn yaw_rate_alone_can_violate_the_right_wheel_spacing_limit() {
    let p = Params::default();
    let u = Input {
        speed_kmh: 36.,
        ..Default::default()
    };
    let profile = Profile::from_nodes(0.01, vec![[0.; 4]; 2]).unwrap();
    let e = Environment {
        profile: Some(&profile),
        ..Default::default()
    };
    let mut s = initial(&p, &u);
    e.validate(&p, &u, 1000, Method::Ros2w).unwrap();
    e.check_step(&p, &s, 0.001).unwrap();
    s[R] = 0.25;
    assert!(e.check_step(&p, &s, 0.001).unwrap_err().contains("wheel 1"));
    e.check_step(&p, &s, 0.0005).unwrap();
}

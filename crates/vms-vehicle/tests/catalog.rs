//! Synthetic checks of the catalog: every choice runs, choices change the
//! physics in the intended direction, and edits survive a new choice.
mod common;
use common::{close, flat, run_with};
use std::f64::consts::PI;
use vms_vehicle::catalog::*;
use vms_vehicle::ports::Commands;
use vms_vehicle::powertrain::{Powertrain, WHEEL_TORQUE_MAX_NM};
use vms_vehicle::*;

#[test]
fn reference_suv_uses_curb_mass_without_generic_payload_or_extra_ev_mass() {
    let p = ioniq5();
    let d = p.design.unwrap();
    assert_eq!(d.kind, VehicleKind::Suv);
    assert_eq!(d.power, Power::Electric);
    assert_eq!(d.driven, Driven::Rear);
    assert!(d.check().is_ok());
    close(
        "curb mass",
        p.sprung_mass_kg + 4. * p.unsprung_mass_kg,
        2015.,
        1e-9,
    );
    close("wheelbase", p.a_m + p.b_m, 3., 1e-10);
    close("track", p.track_m, 1.6425, 1e-10);
    close("nominal radius", p.wheel_radius_m, 0.37055, 1e-10);
    assert_eq!(p.vehicle_size(), d.size());
    assert_eq!(p.aero, Some(d.aero()));
    let drive = d.powertrain();
    let tq = drive.wheel_torque_nm(1., [0.; 4]);
    assert_eq!(&tq[0..2], &[0.; 2]);
    close("rear shaft torque", tq[2] + tq[3], 350. * 10.5 * 0.95, 1e-8);
    let tq = drive.wheel_torque_nm(1., [70.; 4]);
    close("power", 70. * (tq[2] + tq[3]), 168000. * 0.95, 1e-8);
    for bad in [
        Design {
            driven: Driven::Front,
            ..d
        },
        Design {
            kind: VehicleKind::Pickup,
            ..d
        },
        Design {
            power: Power::Diesel,
            ..d
        },
    ] {
        assert!(bad.check().is_err());
    }
}

#[test]
fn every_reference_car_is_valid_and_keeps_its_own_data() {
    for variant in Variant::ALL {
        let d = Design::reference(variant);
        assert_eq!(d.variant, Some(variant));
        d.check().unwrap();
        let p = d.params();
        validate(&p, &full_pedal(100.0), 1000).unwrap_or_else(|e| panic!("{variant:?}: {e}"));
        assert_eq!((p.design, p.aero), (Some(d), Some(d.aero())));
        let size = d.size();
        close("wheelbase", p.a_m + p.b_m, size.wheelbase_m, 1e-9);
        assert_eq!(
            (p.track_m, p.wheel_radius_m),
            (size.track_m, size.wheel_radius_m)
        );
        assert_ne!(size, d.kind.size());
        let text = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Params>(&text).unwrap(), p);
    }
}

fn designs() -> Vec<Design> {
    let mut all = Vec::new();
    for kind in VehicleKind::ALL {
        for front in Linkage::ALL {
            for rear in Linkage::ALL {
                for ride in Ride::ALL {
                    for power in Power::ALL {
                        for driven in Driven::ALL {
                            all.push(Design {
                                variant: None,
                                kind,
                                linkage: [front, rear],
                                ride,
                                power,
                                driven,
                            });
                        }
                    }
                }
            }
        }
    }
    all
}

fn sedan() -> Design {
    Design::standard(VehicleKind::Sedan)
}

/// Peak body acceleration and wheel travel over the default bump.
fn over_bump(p: &Params) -> [f64; 2] {
    let input = Input {
        speed_kmh: 40.0,
        ..Input::default()
    };
    let mut peak = [0.0_f64; 2];
    run_with(p, &input, 1000, 2.5, |t, s| {
        let o = observe(p, &input, t, s);
        peak[0] = peak[0].max(o.body_az_mps2.abs());
        peak[1] = o.compression_m.iter().fold(peak[1], |a, c| a.max(c.abs()));
    });
    peak
}

/// Yaw rate, lateral acceleration in g and roll in degrees of a settled turn.
fn turn(p: &Params, steer_deg: f64) -> [f64; 3] {
    let mut input = flat(80.0);
    input.controls.front_steer_deg = steer_deg;
    let s = run_with(p, &input, 1000, 5.0, |_, _| {});
    let o = observe(p, &input, 5.0, &s);
    [
        s[idx::R],
        o.body_ay_mps2 / GRAVITY,
        s[idx::ROLL].to_degrees().abs(),
    ]
}

/// Full pedal from rest; time to 60 km/h and peak total wheel power.
fn launch(p: &Params, train: &Powertrain) -> [f64; 2] {
    let input = flat(0.0);
    let mut s = initial(p, &input);
    let (mut n, mut power) = (0, 0.0_f64);
    while s[idx::VX] < 60.0 / 3.6 {
        assert!(n < 30_000, "too slow: {train:?}");
        let spin = std::array::from_fn(|i| s[idx::SPIN + i]);
        let drive_nm = train.wheel_torque_nm(1.0, spin);
        power = power.max((0..4).map(|i| drive_nm[i] * spin[i]).sum());
        let env = Environment {
            commands: Some(Commands {
                drive_nm,
                ..Commands::default()
            }),
            ..Environment::default()
        };
        env.validate(p, &input, 1000, Method::Ros2w).unwrap();
        try_step_with(p, &input, f64::from(n) * 1e-3, 1e-3, &mut s, env).unwrap();
        n += 1;
    }
    [f64::from(n) * 1e-3, power]
}

#[test]
fn every_buildable_choice_is_valid_and_consistent() {
    let mut input = flat(100.0);
    input.controls.brake_nm = 3_000.0;
    let mut built = 0;
    for d in designs() {
        if !d.linkage[0].steerable() {
            assert!(d.check().is_err());
            continue;
        }
        d.check().unwrap();
        built += 1;
        let p = d.params();
        validate(&p, &input, 1000).unwrap_or_else(|e| panic!("{d:?}: {e}"));
        assert_eq!(p, d.params());
        assert_eq!((p.design, p.vehicle_kind()), (Some(d), d.kind));
        let size = d.kind.size();
        close("wheelbase", p.a_m + p.b_m, size.wheelbase_m, 1e-9);
        assert_eq!(
            (p.track_m, p.wheel_radius_m),
            (size.track_m, size.wheel_radius_m)
        );
        // Both axles carry a realistic share of the load.
        let front = p.b_m / (p.a_m + p.b_m);
        assert!((0.42..0.65).contains(&front), "{d:?}: {front}");
        let t = d.powertrain();
        assert!(t.fade_end_rad_s > t.fade_start_rad_s);
        assert!(t.total_power_w > 0.0 && t.torque_nm.iter().sum::<f64>() > 0.0);
    }
    assert_eq!(built, 7 * 3 * 5 * 3 * 4 * 3);
    assert_eq!(Params::default().vehicle_kind(), VehicleKind::Sedan);
}

#[test]
fn identifiers_and_json_are_strict() {
    fn ids<T: serde::Serialize>(all: &[T], id: fn(&T) -> &'static str) {
        for x in all {
            assert_eq!(serde_json::to_value(x).unwrap(), id(x));
        }
    }
    ids(&VehicleKind::ALL, |x| x.id());
    ids(&Variant::ALL, |x| x.id());
    ids(&Linkage::ALL, |x| x.id());
    ids(&Ride::ALL, |x| x.id());
    ids(&Power::ALL, |x| x.id());
    ids(&Driven::ALL, |x| x.id());
    assert_eq!(Linkage::MacPherson.id(), "mac_pherson");
    assert_eq!(Linkage::MultiLink.id(), "multi_link");

    for kind in VehicleKind::ALL {
        let p = Design::standard(kind).params();
        let text = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Params>(&text).unwrap(), p);
    }
    let good = serde_json::to_value(sedan()).unwrap();
    for key in ["kind", "linkage", "ride", "power", "driven"] {
        let mut v = good.clone();
        v.as_object_mut().unwrap().remove(key);
        assert!(serde_json::from_value::<Design>(v).is_err(), "{key}");
    }
    let mut v = good;
    v["color"] = "red".into();
    assert!(serde_json::from_value::<Design>(v).is_err());
}

#[test]
fn rates_meet_the_ride_frequency_and_use_the_motion_ratio_once() {
    for kind in VehicleKind::ALL {
        let d = Design::standard(kind);
        let p = d.params();
        let s = p.suspension.unwrap();
        let corner = 0.5 * p.sprung_mass_kg * p.b_m / (p.a_m + p.b_m);
        let hz = (s[0].spring_n_per_m / corner).sqrt() / (2.0 * PI);
        assert!((1.2..1.65).contains(&hz), "{kind:?}: {hz}");
    }
    for link in Linkage::ALL {
        let seat = link.spring_rate_n_per_m(25_000.0);
        assert!(seat >= 25_000.0);
        close("round trip", link.wheel_rate_n_per_m(seat), 25_000.0, 1e-6);
    }
    // At equal corner mass, layout alone must not change the wheel rate.
    let mut other = sedan();
    other.linkage[0] = Linkage::DoubleWishbone;
    let rate = |d: Design| {
        let p = d.params();
        p.suspension.unwrap()[0].spring_n_per_m / p.sprung_mass_kg
    };
    close("rate per mass", rate(other) / rate(sedan()), 1.0, 0.01);
}

#[test]
fn ride_choice_orders_harshness_travel_and_roll() {
    for kind in VehicleKind::ALL {
        let [soft, balanced, firm] = Ride::ALL.map(|ride| {
            let p = Design {
                ride,
                ..Design::standard(kind)
            }
            .params();
            let ([az, travel], [_, ay, roll]) = (over_bump(&p), turn(&p, 1.5));
            println!(
                "{:9} {:8} az={az:.2} m/s2 travel={travel:.4} m roll={:.2} deg/g",
                kind.id(),
                ride.id(),
                roll / ay
            );
            [az, travel, roll / ay]
        });
        assert!(soft[0] < balanced[0] && balanced[0] < firm[0], "{kind:?}");
        assert!(soft[1] > balanced[1] && balanced[1] > firm[1], "{kind:?}");
        assert!(soft[2] > balanced[2] && balanced[2] > firm[2], "{kind:?}");
    }
}

#[test]
fn steady_roll_meets_its_target() {
    // A bar can only add stiffness, so the target is met unless it is zero.
    let targets: [f64; VehicleKind::ALL.len()] = [5.5, 6.5, 5.5, 3.8, 4.6, 6.5, 7.0];
    for (kind, target) in VehicleKind::ALL.into_iter().zip(targets) {
        let p = Design::standard(kind).params();
        let [_, ay, roll] = turn(&p, 1.0);
        close(kind.id(), roll / ay / target, 1.0, 0.06);
    }
}

/// The two sporty classes are different cars, not two names for one.
#[test]
fn the_coupe_sits_between_the_sedan_and_the_sports_car() {
    let [sedan, coupe, sport] = [VehicleKind::Sedan, VehicleKind::Coupe, VehicleKind::Sport]
        .map(|kind| (kind.size(), Design::standard(kind)));
    let height = |x: &(Size, _)| x.0.height_m;
    assert!(sport.0.length_m < sedan.0.length_m && sedan.0.length_m < coupe.0.length_m);
    assert!(height(&sport) < height(&coupe) && height(&coupe) < height(&sedan));
    assert_eq!(
        (coupe.1.driven, coupe.1.power),
        (Driven::Rear, Power::Gasoline)
    );
    let measure = |d: Design| {
        let p = d.params();
        let mass = p.sprung_mass_kg + 4.0 * p.unsprung_mass_kg;
        let [_, ay, roll] = turn(&p, 1.0);
        [
            -roll / ay,
            d.powertrain().total_power_w / mass,
            over_bump(&p)[0],
        ]
    };
    let [sedan, coupe, sport] = [sedan.1, coupe.1, sport.1].map(measure);
    println!("sedan {sedan:.2?}, coupe {coupe:.2?}, sport {sport:.2?}");
    // Less roll, more power for its mass and a firmer ride than the sedan, all short of the sports car.
    for i in 0..3 {
        assert!(sedan[i] < coupe[i] && coupe[i] < sport[i], "{i}");
    }
}

#[test]
fn every_class_stays_stable_in_a_hard_turn() {
    for kind in VehicleKind::ALL {
        for power in Power::ALL {
            for driven in Driven::ALL {
                let d = Design {
                    power,
                    driven,
                    ..Design::standard(kind)
                };
                let [r, ay, _] = turn(&d.params(), 3.0);
                // Neutral steer would give v / L * steer.
                let neutral = 80.0 / 3.6 / kind.size().wheelbase_m * 3.0_f64.to_radians();
                assert!(
                    r > 0.0 && r < 1.05 * neutral && ay > 0.4,
                    "{d:?}: r={r} neutral={neutral} ay={ay}"
                );
            }
        }
    }
}

#[test]
fn linkage_changes_mass_travel_and_response_without_double_counting() {
    let with = |rear| {
        let mut d = Design::standard(VehicleKind::Hatchback);
        d.linkage[1] = rear;
        d.params()
    };
    let runs = Linkage::ALL.map(|rear| {
        let p = with(rear);
        let s = p.suspension.unwrap()[1];
        let ([az, travel], [r, ..]) = (over_bump(&p), turn(&p, 3.0));
        println!(
            "{:16} mu={:.1} kg ks={} ka={} az={az:.3} travel={travel:.4} r={r:.4}",
            rear.id(),
            p.unsprung_mass_kg,
            s.spring_n_per_m,
            s.anti_roll_n_per_m
        );
        (p.unsprung_mass_kg, az)
    });
    for (i, a) in runs.iter().enumerate() {
        for b in &runs[i + 1..] {
            assert!((a.1 - b.1).abs() > 1e-4, "{a:?} {b:?}");
        }
    }
    // Total mass is the class mass whatever the layout.
    let total = |p: Params| p.sprung_mass_kg + 4.0 * p.unsprung_mass_kg;
    let [beam, link] = [Linkage::TorsionBeam, Linkage::MultiLink].map(|x| total(with(x)));
    close("total mass", beam, link, 10.0);
}

#[test]
fn power_and_drive_change_the_distribution_of_mass() {
    let of = |power, driven| {
        Design {
            power,
            driven,
            ..sedan()
        }
        .params()
    };
    let front = |p: &Params| p.b_m / (p.a_m + p.b_m);
    let base = of(Power::Gasoline, Driven::Front);
    let electric = of(Power::Electric, Driven::Front);
    assert!(electric.sprung_mass_kg > base.sprung_mass_kg + 200.0);
    assert!(electric.cg_height_m < base.cg_height_m);
    assert!(front(&electric) < front(&base));
    assert!(front(&of(Power::Diesel, Driven::Front)) > front(&base));
    let all = of(Power::Gasoline, Driven::All);
    assert!(all.sprung_mass_kg > base.sprung_mass_kg && front(&all) < front(&base));
}

#[test]
fn torque_envelope_is_bounded_continuous_and_split() {
    for d in designs().into_iter().filter(|d| d.check().is_ok()) {
        let t = d.powertrain();
        let mut last: Option<f64> = None;
        for n in 0..=4000 {
            let w = f64::from(n) * 0.1;
            let q = t.wheel_torque_nm(1.0, [w; 4]);
            assert!(q.iter().all(|x| (0.0..=WHEEL_TORQUE_MAX_NM).contains(x)));
            assert_eq!((q[0], q[2]), (q[1], q[3]));
            let sum: f64 = q.iter().sum();
            assert!(sum * w <= t.total_power_w * (1.0 + 1e-12), "{d:?} {w}");
            assert!(sum <= t.torque_nm.iter().sum::<f64>() * (1.0 + 1e-12));
            if let Some(before) = last {
                assert!(sum <= before + 1e-9 && before - sum < 100.0, "{d:?} {w}");
            }
            last = Some(sum);
        }
        assert_eq!(t.wheel_torque_nm(1.0, [t.fade_end_rad_s; 4]), [0.0; 4]);
        let q = t.wheel_torque_nm(1.0, [10.0; 4]);
        assert_eq!(q[0] == 0.0, d.driven == Driven::Rear);
        assert_eq!(q[2] == 0.0, d.driven == Driven::Front);
        assert_eq!(t.wheel_torque_nm(0.5, [10.0; 4]), q.map(|x| 0.5 * x));
        assert_eq!(t.wheel_torque_nm(-1.0, [10.0; 4]), [0.0; 4]);
        assert_eq!(t.wheel_torque_nm(9.0, [10.0; 4]), q);
        assert_eq!(t.wheel_torque_nm(1.0, [-10.0; 4]), q);
        assert!(t.wheel_torque_nm(f64::NAN, [10.0; 4])[0].is_nan());
    }
}

#[test]
fn packed_layout_reproduces_the_torque() {
    let t = Design::standard(VehicleKind::Minivan).powertrain();
    let [t0, p0, t1, p1, total, start, end, front] = t.packed();
    for (pedal, spin) in [(1.0, [3., 5., 9., 9.]), (0.4, [80., 90., 150., 161.])] {
        let axle = |l: f64, r: f64, share: f64| {
            let w = (0.5 * (l + r)).abs().max(1.0);
            let sum = t0.min(p0 / w) + t1.min(p1 / w);
            let fade = ((end - w) / (end - start)).clamp(0.0, 1.0);
            pedal * (0.5 * share * (sum.min(total / w) * fade)).min(10_000.0)
        };
        let got = t.wheel_torque_nm(pedal, spin);
        close("front", got[0], axle(spin[0], spin[1], front), 1e-9);
        close("rear", got[2], axle(spin[2], spin[3], 1.0 - front), 1e-9);
    }
}

#[test]
fn launches_respect_power_and_differ_by_source_and_drive() {
    let run = |power, driven| {
        let d = Design {
            power,
            driven,
            ..sedan()
        };
        let t = d.powertrain();
        let [time, peak] = launch(&d.params(), &t);
        println!("{:8} {:5} 0-60 km/h {time:.2} s", power.id(), driven.id());
        assert!(peak > 0.0 && peak <= t.total_power_w * (1.0 + 1e-9));
        time
    };
    let mut times = Vec::new();
    for power in Power::ALL {
        for driven in Driven::ALL {
            times.push(run(power, driven));
        }
    }
    let spread = |x: &[f64]| {
        x.iter().copied().fold(f64::MIN, f64::max) - x.iter().copied().fold(f64::MAX, f64::min)
    };
    // Same drive, different source; then same source, different drive.
    assert!(spread(&[times[0], times[3], times[6], times[9]]) > 0.1);
    assert!(spread(&times[6..9]) > 0.1);
    for kind in VehicleKind::ALL {
        let d = Design::standard(kind);
        launch(&d.params(), &d.powertrain());
    }
}

#[test]
fn edits_survive_a_round_trip_of_choices() {
    let a = sedan().params();
    let b = Design {
        ride: Ride::Firm,
        power: Power::Electric,
        ..Design::standard(VehicleKind::Suv)
    }
    .params();
    assert!(edited_fields(&a, &a).is_empty());
    assert_eq!(rebase(&a, &a, &b), b);

    let mut edited = a;
    edited.sprung_mass_kg += 77.0;
    edited.suspension.as_mut().unwrap()[1].spring_n_per_m = 31_234.5;
    edited.tire.as_mut().unwrap()[0].peak_y = 1.21;
    let names = [
        "sprung_mass_kg",
        "tire/0/peak_y",
        "suspension/1/spring_n_per_m",
    ];
    assert_eq!(edited_fields(&a, &edited), names);

    let moved = rebase(&a, &edited, &b);
    assert_eq!(edited_fields(&b, &moved), names);
    assert_eq!(moved.design, b.design);
    assert_eq!(moved.sprung_mass_kg, edited.sprung_mass_kg);
    assert_eq!(moved.track_m, b.track_m);
    assert_eq!(
        moved.suspension.unwrap()[0],
        b.suspension.unwrap()[0],
        "the untouched axle follows the new choice"
    );
    assert_eq!(rebase(&b, &moved, &a), edited);
}

#[test]
fn rebase_covers_every_number_and_whole_model_switches() {
    let (a, b) = (
        sedan().params(),
        Design::standard(VehicleKind::Pickup).params(),
    );
    // Edit each number in turn through its JSON path.
    let json = serde_json::to_value(a).unwrap();
    let mut paths = Vec::new();
    for (key, value) in json.as_object().unwrap() {
        match value {
            serde_json::Value::Number(_) => paths.push(format!("/{key}")),
            serde_json::Value::Array(axles) => {
                for (i, axle) in axles.iter().enumerate() {
                    let names = axle.as_object().unwrap().keys();
                    paths.extend(names.map(|name| format!("/{key}/{i}/{name}")));
                }
            }
            _ => assert_eq!(key, "design"),
        }
    }
    assert_eq!(paths.len(), 19 + 2 * 23 + 2 * 14);
    for path in paths {
        let mut v = json.clone();
        *v.pointer_mut(&path).unwrap() = 0.123_456.into();
        let edited: Params = serde_json::from_value(v).unwrap();
        assert_eq!(edited_fields(&a, &edited), [&path[1..]]);
        let moved = serde_json::to_value(rebase(&a, &edited, &b)).unwrap();
        assert_eq!(moved.pointer(&path).unwrap(), 0.123_456, "{path}");
    }

    let mut plain = a;
    plain.tire = None;
    assert_eq!(edited_fields(&a, &plain), ["tire"]);
    let moved = rebase(&a, &plain, &b);
    assert!(moved.tire.is_none() && moved.suspension == b.suspension);
    // Starting from a case without a design.
    let old = Params {
        mu: 0.5,
        ..Params::default()
    };
    let moved = rebase(&Params::default(), &old, &b);
    assert_eq!((moved.mu, moved.tire), (0.5, b.tire));
}

/// Counts allocations of the current thread, so parallel tests do not matter.
struct Counting;
thread_local!(static ALLOCATIONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
// SAFETY: forwards every request unchanged to the system allocator.
unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
        unsafe { std::alloc::System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: std::alloc::Layout) {
        unsafe { std::alloc::System.dealloc(at, layout) }
    }
}
#[global_allocator]
static COUNTING: Counting = Counting;

fn full_pedal(speed_kmh: f64) -> Input {
    let mut input = flat(speed_kmh);
    input.controls.program = Some(wave::Program {
        pedal: 1.0,
        ..wave::Program::default()
    });
    input
}

#[test]
fn resolving_a_design_and_a_pedal_step_do_not_allocate() {
    let input = full_pedal(50.0);
    let all = designs();
    let mut p = sedan().params();
    let mut s = initial(&p, &input);
    let before = ALLOCATIONS.get();
    for d in all.iter().filter(|d| d.linkage[0].steerable()) {
        p = std::hint::black_box(d).params();
        std::hint::black_box(d.powertrain());
        std::hint::black_box(rebase(&p, &p, &p));
    }
    for n in 0..100 {
        step(&p, &input, f64::from(n) * 1e-3, 1e-3, &mut s);
    }
    assert_eq!(ALLOCATIONS.get(), before);
    drop(std::hint::black_box(Box::new(1_u8)));
    assert!(ALLOCATIONS.get() > before, "the counter works");
}

#[test]
fn accepting_inputs_does_not_allocate() {
    use wave::{GripChange, Program, Wave};
    // Transient tire, nonlinear suspension, drag and every wave.
    let p = ioniq5();
    let mut input = full_pedal(50.0);
    input.controls.brake_nm = 100.0;
    let brake = Wave::Pulse {
        start_s: 1.0,
        rise_s: 0.2,
        hold_s: 0.5,
        fall_s: 0.2,
    };
    let program = Program {
        drive_wave: Some(Wave::Ramp {
            start_s: 0.0,
            rise_s: 0.5,
        }),
        brake_wave: Some(brake),
        grip_after: Some(GripChange {
            start_s: 1.0,
            rise_s: 0.5,
            grip: [0.5, 1.0],
        }),
        ..input.controls.program.unwrap()
    };
    let (start_s, frequency_hz) = (0.5, 0.5);
    let steers = [
        Wave::Sine {
            start_s,
            frequency_hz,
            cycles: 1.0,
        },
        Wave::PairedSine {
            start_s,
            frequency_hz,
            gap_s: 0.5,
        },
        Wave::SineDwell {
            start_s,
            frequency_hz,
            dwell_s: 0.5,
        },
        Wave::Chirp {
            start_s,
            from_hz: 0.2,
            to_hz: 2.0,
            length_s: 5.0,
            taper_s: 0.5,
        },
    ];
    let env = Environment {
        road_m: Some([0.01; 4]),
        actuator_n: [10.0; 4],
        ..Environment::default()
    };
    let before = ALLOCATIONS.get();
    for steer in steers {
        input.controls.program = Some(Program {
            steer_wave: Some(steer),
            ..program
        });
        for commands in [None, Some(Commands::default())] {
            let env = Environment { commands, ..env };
            for (step_us, method) in [(1000, Method::Ros2w), (20, Method::Rk4)] {
                let accepted = std::hint::black_box(&env).validate(&p, &input, step_us, method);
                assert_eq!(accepted, Ok(()));
            }
        }
    }
    assert_eq!(ALLOCATIONS.get(), before);
}

#[test]
fn every_choice_accepts_full_pedal() {
    let mut checked = 0;
    for d in designs().into_iter().filter(|d| d.check().is_ok()) {
        let p = d.params();
        for speed in [0.0, 60.0, 120.0, 200.0] {
            let input = full_pedal(speed);
            validate(&p, &input, 1000).unwrap_or_else(|e| panic!("{d:?} {speed}: {e}"));
            // Ride does not affect the drive; simulate one ride choice.
            if d.ride != Ride::Balanced || speed == 60.0 {
                continue;
            }
            let mut s = initial(&p, &input);
            for n in 0..800 {
                let time = f64::from(n) * 1e-3;
                try_step_with(&p, &input, time, 1e-3, &mut s, Environment::default())
                    .unwrap_or_else(|e| panic!("{d:?} {speed} km/h at {time}: {e}"));
            }
            assert!(s[idx::VX] >= speed / 3.6 - 0.5, "{d:?} {speed}");
        }
        checked += 1;
    }
    assert_eq!(checked, 3_780);
}

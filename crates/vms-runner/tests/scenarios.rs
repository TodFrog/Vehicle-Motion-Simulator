use std::collections::HashSet;
use vms_runner::full::{
    Case, Sample, parse, preview_with_warning,
    scenarios::{ALL, BASIC, Scenario, apply, find},
};
use vms_vehicle::{VehicleKind, catalog::Design, idx};

fn base(kind: VehicleKind) -> Case {
    Case {
        params: Design::standard(kind).params(),
        duration_us: 6_000_000,
        ..Case::default()
    }
}

#[test]
fn unchanged_roughness_reuses_the_table_after_a_vehicle_edit() {
    let scenario = find("rough-broken").unwrap();
    let mut case = apply(scenario, &base(VehicleKind::Sedan)).unwrap();
    case.params.sprung_mass_kg += 15.;
    let same = apply(scenario, &case).unwrap();
    assert!(std::ptr::eq(
        same.profile().unwrap(),
        case.profile().unwrap()
    ));
    case.reseed(813).unwrap();
    let changed = apply(scenario, &case).unwrap();
    assert_ne!(changed.profile(), same.profile());
    assert_eq!(
        parse(changed.to_json().to_string().as_bytes()).unwrap(),
        changed
    );
}

fn suggested(scenario: &Scenario, mut case: Case) -> Case {
    case.input.speed_kmh = scenario.speed_kmh;
    case.duration_us = scenario.duration_us;
    case
}

fn run(scenario: &Scenario, base: &Case) -> Result<(Case, Vec<Sample>, bool), String> {
    let case = apply(scenario, base).map_err(|e| format!("apply: {e:?}"))?;
    case.validate().map_err(|e| format!("validate: {e:?}"))?;
    let (samples, limited) = preview_with_warning(&case).map_err(|e| format!("run: {e:?}"))?;
    assert_eq!(samples.len(), case.ticks() as usize + 1);
    Ok((case, samples, limited))
}

/// Runs the named scenario with its suggested conditions on the catalog sedan.
fn sedan(id: &str) -> (Case, Vec<Sample>) {
    let scenario = find(id).unwrap();
    let base = suggested(scenario, base(VehicleKind::Sedan));
    let (case, samples, _) = run(scenario, &base).unwrap();
    (case, samples)
}

/// Runs every job on a few threads and reports all failures together.
fn all_pass(jobs: Vec<(String, &'static Scenario, Case)>) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failures = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((name, scenario, base)) = jobs.get(i) else {
                        break;
                    };
                    if let Err(e) = run(scenario, base) {
                        failures
                            .lock()
                            .unwrap()
                            .push(format!("{name} {}: {e}", scenario.id));
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn list_is_complete_and_distinct() {
    assert!((35..=50).contains(&ALL.len()));
    let distinct = |of: fn(&Scenario) -> &str| ALL.iter().map(of).collect::<HashSet<_>>().len();
    assert_eq!(distinct(|s| s.id), ALL.len());
    assert_eq!(distinct(|s| s.title), ALL.len());
    assert_eq!(distinct(|s| s.description), ALL.len());
    assert!((5..=7).contains(&distinct(|s| s.group)));
    for s in ALL {
        assert!(s.title.chars().count() <= 14, "{}", s.title);
        assert_eq!(find(s.id).unwrap().title, s.title);
        assert!(s.duration_us.is_multiple_of(1000));
    }
    assert!(find("none").is_none());
    // No two scenarios give the same inputs.
    let base = base(VehicleKind::Sedan);
    let inputs: HashSet<String> = ALL
        .iter()
        .map(|s| {
            let mut json = apply(s, &base).unwrap().to_json();
            json["case_id"] = "".into();
            json.to_string()
        })
        .collect();
    assert_eq!(inputs.len(), ALL.len());
}

#[test]
fn first_five_reproduce_the_original_presets() {
    let files: [&[u8]; BASIC] = [
        include_bytes!("../../../examples/full/bump.json"),
        include_bytes!("../../../examples/full/left.json"),
        include_bytes!("../../../examples/full/right.json"),
        include_bytes!("../../../examples/full/steer.json"),
        include_bytes!("../../../examples/full/brake.json"),
    ];
    for (scenario, file) in ALL.iter().zip(files) {
        let old = parse(file).unwrap();
        let new = apply(scenario, &old).unwrap();
        assert_eq!(new.input, old.input, "{}", scenario.id);
        assert_eq!(new.terrain, old.terrain);
    }
}

#[test]
fn only_road_controls_and_name_change() {
    let mut base = base(VehicleKind::Pickup);
    base.params.sprung_mass_kg += 123.0;
    base.input.speed_kmh = 47.0;
    base.duration_us = 3_300_000;
    base.step_us = 500;
    base.seed = 9;
    for scenario in ALL {
        let mut case = apply(scenario, &base).unwrap();
        case.validate().unwrap();
        assert_eq!(case.case_id, scenario.id);
        // The JSON file reproduces the case, including the road.
        assert_eq!(
            parse(case.to_json().to_string().as_bytes()).unwrap(),
            case,
            "{}",
            scenario.id
        );
        // A second application does not depend on the previous scenario.
        assert_eq!(apply(scenario, &case).unwrap(), case);
        case.case_id = base.case_id.clone();
        case.input.road = base.input.road;
        case.input.controls = base.input.controls;
        case.terrain = None;
        assert_eq!(case, base, "{}", scenario.id);
    }
}

#[test]
fn every_vehicle_completes_the_suggested_conditions() {
    let mut jobs = Vec::new();
    for s in ALL {
        for kind in VehicleKind::ALL {
            jobs.push((kind.id().into(), s, suggested(s, base(kind))));
        }
        jobs.push(("original".into(), s, suggested(s, Case::default())));
    }
    all_pass(jobs);
}

#[test]
fn default_and_boundary_conditions_complete() {
    let mut jobs = Vec::new();
    for s in ALL {
        for (name, start) in [
            ("sedan", base(VehicleKind::Sedan)),
            ("original", Case::default()),
        ] {
            for speed in [0.0, 10.0, 30.0, 80.0, 120.0] {
                let mut case = start.clone();
                case.duration_us = 6_000_000;
                case.input.speed_kmh = speed;
                jobs.push((format!("{name} {speed} km/h"), s, case));
            }
            // A slippery road at a high speed, and the shorter step.
            let mut case = suggested(s, start);
            case.params.mu = 0.3;
            jobs.push((format!("{name} mu 0.3"), s, case.clone()));
            case.params.mu = 0.95;
            case.input.speed_kmh = 160.0;
            case.duration_us = 5_000_000;
            case.step_us = 500;
            jobs.push((format!("{name} 160 km/h"), s, case));
        }
    }
    all_pass(jobs);
}

#[test]
fn extreme_inputs_still_validate() {
    for kind in VehicleKind::ALL {
        for (speed, mu, step_us, duration_us) in [
            (250.0, 0.95, 1000, 40_000_000),
            (250.0, 0.95, 100, 1_000_000),
            (0.0, 0.05, 1000, 1000),
            (60.0, 0.05, 1000, 6_000_000),
            (60.0, 2.0, 1000, 6_000_000),
        ] {
            let mut case = base(kind);
            case.input.speed_kmh = speed;
            case.params.mu = mu;
            case.step_us = step_us;
            case.duration_us = duration_us;
            for s in ALL {
                apply(s, &case)
                    .unwrap()
                    .validate()
                    .unwrap_or_else(|e| panic!("{} {speed} {mu}: {e:?}", s.id));
            }
        }
    }
}

fn peak(samples: &[Sample], of: impl Fn(&Sample) -> f64) -> f64 {
    samples.iter().map(|s| of(s).abs()).fold(0.0, f64::max)
}

#[test]
fn responses_match_the_stated_physics() {
    let last = |samples: &[Sample]| *samples.last().unwrap();

    // A circle of 40 m: yaw rate over speed.
    let (_, circle) = sedan("circle-steady");
    let end = last(&circle).state;
    let radius = end[idx::VX].hypot(end[idx::VY]) / end[idx::R];
    println!("circle radius {radius:.1} m");
    assert!((radius - 40.0).abs() < 8.0);

    let (_, corner) = sedan("turn-corner");
    let yaw = last(&corner).state[idx::YAW].to_degrees();
    println!("corner {yaw:.1} deg");
    assert!((yaw - 90.0).abs() < 20.0);

    let (_, lane) = sedan("lane-single");
    let end = last(&lane).state;
    println!(
        "lane {:.2} m, yaw {:.2} deg",
        end[idx::Y],
        end[idx::YAW].to_degrees()
    );
    assert!((2.0..5.0).contains(&end[idx::Y]) && end[idx::YAW].abs() < 0.05);
    let (_, double) = sedan("lane-double");
    println!(
        "double lane peak {:.2} m, end {:.2} m",
        peak(&double, |s| s.state[idx::Y]),
        last(&double).state[idx::Y]
    );
    assert!(last(&double).state[idx::Y].abs() < 1.0);

    // Same phase turns the body less for a comparable shift.
    let (_, same) = sedan("lane-in-phase");
    let ratio = |s: &[Sample]| peak(s, |x| x.state[idx::YAW]) / last(s).state[idx::Y].abs();
    assert!(ratio(&same) < ratio(&lane));

    // Rear steering first pushes the car away from the turn.
    let (_, rear) = sedan("steer-rear");
    assert!(rear.iter().any(|s| s.obs.body_ay_mps2 < -0.05));
    assert!(last(&rear).state[idx::YAW] > 0.1);

    // The high-friction right side turns the braking car to the right.
    let (_, split) = sedan("split-brake");
    let yaw = last(&split).state[idx::YAW];
    println!("split brake yaw {:.1} deg", yaw.to_degrees());
    assert!(yaw < -0.02);
    let (_, launch) = sedan("split-launch");
    assert!(peak(&launch, |s| s.obs.slip_ratio[1]) > 5.0 * peak(&launch, |s| s.obs.slip_ratio[0]));

    // Opposite phases roll the body, equal phases do not.
    let (_, roll) = sedan("wave-roll");
    let (_, heave) = sedan("wave-long");
    assert!(peak(&roll, |s| s.state[idx::ROLL]) > 0.01);
    assert!(peak(&heave, |s| s.state[idx::ROLL]) < 1e-6);
    let (_, flat) = sedan("cruise-flat");
    assert!(peak(&flat, |s| s.obs.body_az_mps2) < 0.05);

    // Ice lengthens braking.
    let (_, ice) = sedan("brake-to-ice");
    let ax = |t: usize| ice[t].obs.body_ax_mps2;
    println!("ax before and on ice {:.2} {:.2}", ax(1700), ax(2500));
    assert!(ax(1700) < -3.0 && ax(2500) > -2.5);
}

/// Table for `docs/scenarios.md`: `cargo test ... -- --ignored --nocapture`.
#[test]
#[ignore = "prints measured responses"]
fn print_measured_responses() {
    for s in ALL {
        let (case, x) = sedan(s.id);
        let c = &case.input.controls;
        println!(
            "{:<20} steer {:5.2}/{:5.2} brake {:5.0} pedal {:.2} | ax {:5.2} ay {:5.2} az {:5.2} roll {:4.1} pitch {:4.1} fz {:5.0} vEnd {:5.1} yaw {:6.1} y {:6.2}",
            s.id,
            c.front_steer_deg,
            c.rear_steer_deg,
            c.brake_nm,
            c.program.map_or(0.0, |p| p.pedal),
            peak(&x, |s| s.obs.body_ax_mps2),
            peak(&x, |s| s.obs.body_ay_mps2),
            peak(&x, |s| s.obs.body_az_mps2),
            peak(&x, |s| s.state[idx::ROLL].to_degrees()),
            peak(&x, |s| s.state[idx::PITCH].to_degrees()),
            x.iter()
                .flat_map(|s| s.obs.tire_fz_n)
                .fold(f64::INFINITY, f64::min),
            x.last().unwrap().state[idx::VX] * 3.6,
            x.last().unwrap().state[idx::YAW].to_degrees(),
            x.last().unwrap().state[idx::Y],
        );
    }
}

use super::*;
use tempfile::tempdir;
use vms_lab::{experiment::Ecu, world::Example};
use vms_vehicle::VehicleKind;

fn car() -> Case {
    let mut case = Case {
        duration_us: 120_000,
        ..Case::default()
    };
    case.params.aero = Some(VehicleKind::Sedan.aero());
    case
}

fn setup(case: &Case) -> Arc<Setup> {
    let mut s = Setup {
        vehicle_label: Some("세단 1".into()),
        ..Default::default()
    };
    s.lab.world = Example::Following.world(&case.params, case.input.speed_kmh, 1, true);
    s.lab.ecu = Some(Ecu::default());
    Arc::new(s)
}

#[test]
fn files_preserve_all_setups_and_use_plain_json_without_options() {
    let dir = tempdir().unwrap();
    let case = car();
    let mut seed = Setup::default();
    seed.lab.world.seed = 1;
    assert!(seed.active());
    let label = Setup {
        vehicle_label: Some("차량 1".into()),
        ..Default::default()
    };
    assert!(label.is_session() && !label.active());
    for (i, s) in [
        Arc::default(),
        Arc::new(seed),
        Arc::new(label),
        setup(&case),
    ]
    .into_iter()
    .enumerate()
    {
        let path = dir.path().join(format!("{i}.json"));
        save_input(&case, &s, &path).unwrap();
        assert!(save_input(&case, &s, &path).is_err());
        assert_eq!(read_input(&path).unwrap(), (case.clone(), s.clone()));
        assert_eq!(crate::testkit::read_case(&path).is_ok(), !s.is_session());
        let preview = Run::preview_with(case.clone(), s.clone()).unwrap();
        assert_eq!(preview.experiment.is_some(), s.is_session());
        assert!(preview.matches_setup(&s));
        assert!(preview.matches_setup(&Arc::new((*s).clone())));
        assert_eq!(preview.setup(), s);
        if s.is_session() {
            assert!(Arc::ptr_eq(&s, &preview.setup()));
            assert!(!preview.matches_setup(&Arc::default()));
        }
    }
}

#[test]
fn both_history_formats_restore_and_tampered_lab_is_not_replayed() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let c = car();
    for s in [Arc::default(), setup(&c)] {
        let Output::Simulation { run: saved, .. } = run(
            root.to_owned(),
            c.clone(),
            s.clone(),
            Request::Persist,
            &mut |_| Decision::Proceed,
        )
        .unwrap() else {
            panic!()
        };
        let id = saved.run_id.as_deref().unwrap();
        assert_eq!(id.starts_with("lab-"), s.active());
        assert!(
            History::read(root)
                .runs
                .iter()
                .any(|run| run.id == id && run.case_id == Some(c.case_id.clone()))
        );
        let loaded = Run::load(root, id).unwrap();
        assert_eq!(loaded.run_id, saved.run_id);
        assert_eq!(loaded.case, c);
        assert!(loaded.matches_setup(&s));
        assert_eq!(
            loaded.samples.last().unwrap().state,
            saved.samples.last().unwrap().state
        );
        if let Some(trace) = &saved.experiment {
            let replay = loaded.experiment.unwrap();
            assert_eq!(trace.frames, replay.frames);
            assert_eq!(trace.stats, replay.stats);
            assert_eq!(trace.warnings, replay.warnings);
            assert!(trace.timing.elapsed_s >= trace.timing.solver_s);
            std::fs::write(root.join(id).join("frames.jsonl"), b"corrupt").unwrap();
            assert!(matches!(Run::load(root,id),Err(e) if e.code=="INTEGRITY_ERROR"));
            std::fs::remove_file(root.join(id).join("manifest.sha256")).unwrap();
            assert!(History::read(root).runs.iter().all(|run| run.id != id));
        }
    }
    assert!(matches!(Run::load(root,"lab-1/../../other"),Err(e) if e.code=="INVALID_INPUT"));
}

#[test]
fn lab_replay_requires_matching_recorded_outputs_but_ignores_host_timing() {
    use vms_lab::{experiment, session};
    let dir = tempdir().unwrap();
    let case = car();
    let s = setup(&case);
    let input = session::Session {
        case,
        lab: s.lab.clone(),
        vehicle_label: s.vehicle_label.clone(),
    };
    let base = experiment::simulate(&input.case, &input.lab, || false).unwrap();
    for field in [
        "signals.csv",
        "frames.jsonl",
        "stats.json",
        "warnings",
        "refinement",
        "timing",
    ] {
        // Produce a self-consistent archive without editing any saved files.
        let mut recorded = base.clone();
        match field {
            "signals.csv" => recorded.samples[1].state[0] += 1.0,
            "frames.jsonl" => recorded.frames[1].computed = !recorded.frames[1].computed,
            "stats.json" => recorded.stats.detections += 1,
            "warnings" => recorded.warnings.push(experiment::Warning::NoCommand),
            "refinement" => recorded.refinement_limited = !recorded.refinement_limited,
            "timing" => recorded.timing.elapsed_s += 1.0,
            _ => unreachable!(),
        }
        let path = session::save_run(dir.path(), &input, &recorded).unwrap();
        let id = path.file_name().unwrap().to_str().unwrap();
        // The CLI --check path verifies the archive itself, without simulating.
        assert_eq!(session::load_run(&path).unwrap(), input);
        let replay = Run::load(dir.path(), id);
        if field == "timing" {
            assert_eq!(replay.unwrap().run_id.as_deref(), Some(id));
        } else {
            let error = replay.err().expect("mismatched replay must fail");
            assert_eq!(error.code, "INTEGRITY_ERROR");
            let file = if field.contains('.') {
                field
            } else {
                "stats.json"
            };
            assert!(error.message.contains(file), "{}", error.message);
        }
        assert_eq!(session::load_run(&path).unwrap(), input);
    }
}

/// The car ahead brakes to rest at a speed that early versions rounded wrongly.
#[test]
fn a_run_saved_under_earlier_rules_is_restored_as_it_was() {
    use vms_lab::world::{Brake, Rules, Traffic};
    use vms_lab::{experiment::simulate_by, session};
    let dir = tempdir().unwrap();
    let mut case = car();
    case.duration_us = 2_300_000;
    let brake = Brake {
        start_s: 0.,
        decel_mps2: 5.,
        final_speed_kmh: 0.,
    };
    let mut lab = setup(&case).lab.clone();
    lab.world.traffic = vec![Traffic::braking("lead", 30., 39., brake)];
    let input = session::Session {
        case,
        lab,
        vehicle_label: None,
    };
    let [early, current] = [Rules::Early, Rules::Current].map(|rules| {
        let saved = simulate_by(rules, &input.case, &input.lab, || false).unwrap();
        let path = session::save_run(dir.path(), &input, &saved).unwrap();
        let id = path.file_name().unwrap().to_str().unwrap();
        let restored = Run::load(dir.path(), id).unwrap().experiment.unwrap();
        assert_eq!(restored.frames, saved.frames, "{rules:?}");
        saved.frames
    });
    assert_ne!(early, current);
}

#[test]
fn export_requires_an_intact_record_and_a_new_destination() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let c = car();
    for s in [Arc::default(), setup(&c)] {
        let Output::Simulation { run: saved, .. } =
            run(root.to_owned(), c.clone(), s, Request::Persist, &mut |_| {
                Decision::Proceed
            })
            .unwrap()
        else {
            panic!()
        };
        let id = saved.run_id.unwrap();
        let out = root.join(format!("{id}.csv"));
        let raw = root.join(&id).join("signals.csv");
        export_signals(root, &id, &out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), std::fs::read(&raw).unwrap());
        std::fs::write(&out, b"existing").unwrap();
        assert_eq!(
            export_signals(root, &id, &out).unwrap_err().code,
            "ALREADY_EXISTS"
        );
        assert_eq!(std::fs::read(&out).unwrap(), b"existing");
        if id.starts_with("lab-") {
            let rejected = root.join("bad.csv");
            let altered = root.join(&id).join("stats.json");
            std::fs::write(altered, b"{}").unwrap();
            assert_eq!(
                export_signals(root, &id, &rejected).unwrap_err().code,
                "INTEGRITY_ERROR"
            );
            assert_eq!(
                export_signals(root, "lab-a/../lab-b", &rejected)
                    .unwrap_err()
                    .code,
                "INVALID_INPUT"
            );
            assert!(!rejected.exists());
        }
    }
}

#[test]
fn cancellation_prevents_persistence_and_active_sweeps_are_rejected() {
    let dir = tempdir().unwrap();
    let c = car();
    let s = setup(&c);
    for at in [0, 50, 121] {
        let mut notify = |p: Progress| {
            if p.done >= at {
                Decision::Cancel
            } else {
                Decision::Proceed
            }
        };
        let result = run(
            dir.path().to_owned(),
            c.clone(),
            s.clone(),
            Request::Persist,
            &mut notify,
        );
        assert!(matches!(result,Err(e) if e.code=="CANCELLED"));
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    let ctx = egui::Context::default();
    assert!(
        Job::start(
            &ctx,
            dir.path(),
            c,
            s,
            Request::Sweep(SweepConfig::default())
        )
        .is_err()
    );
}

#[test]
fn a_run_that_cannot_be_kept_leaves_no_run_folder() {
    let dir = tempdir().unwrap();
    let persist = |root: &Path, case: &Case, asked: &mut u64| {
        let mut notify = |_| {
            *asked += 1;
            Decision::Proceed
        };
        // The driver would brake before the car leaves the range of its model.
        let mut setup = (*setup(case)).clone();
        setup.lab.world.acc = None;
        run(
            root.to_owned(),
            case.clone(),
            Arc::new(setup),
            Request::Persist,
            &mut notify,
        )
        .err()
        .expect("nothing to keep")
        .code
    };
    let taken = dir.path().join("taken");
    std::fs::write(&taken, b"").unwrap();
    let mut asked = 0;
    assert_eq!(persist(&taken, &car(), &mut asked), "IO_ERROR");
    assert_eq!(asked, 0, "simulated before the folder was checked");

    let mut spinning = car();
    spinning.duration_us = 2_000_000;
    spinning.params.mu = 0.05;
    spinning.input.controls.rear_drive_nm = 3000.;
    spinning.input.controls.ramp_s = 0.01;
    let runs = dir.path().join("runs");
    assert_eq!(persist(&runs, &spinning, &mut asked), "EXPERIMENT_ERROR");
    assert!(asked > 0);
    assert_eq!(std::fs::read_dir(&runs).map_or(0, Iterator::count), 0);
    assert!(History::read(&runs).runs.is_empty());
}

#[test]
fn background_replay_uses_saved_setup_and_a_label_alone_allows_a_cpu_sweep() {
    let dir = tempdir().unwrap();
    let ctx = egui::Context::default();
    let c = car();
    let original = setup(&c);
    let finish = |setup, job| {
        let work = Job::start(&ctx, dir.path(), c.clone(), setup, job).unwrap();
        work.rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap()
    };
    let Output::Simulation { run: saved, .. } = finish(original.clone(), Request::Persist) else {
        panic!()
    };
    let id = saved.run_id.unwrap();
    let Output::Simulation { run: replayed, .. } = finish(Arc::default(), Request::Load(id)) else {
        panic!()
    };
    assert!(replayed.matches_setup(&original));
    let label = Arc::new(Setup {
        vehicle_label: Some("테스트".into()),
        ..Default::default()
    });
    let mut sweep = SweepConfig {
        samples: [2, 2],
        ..Default::default()
    };
    sweep.options.backend = vms_compute::Backend::Cpu;
    let Output::Search(rows) = finish(label, Request::Sweep(sweep)) else {
        panic!()
    };
    assert_eq!(rows.order.len(), 4);
}

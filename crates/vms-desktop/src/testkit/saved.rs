//! Files that 0.5 and 0.6 of the application wrote, in `fixtures/<version>`. Everything in them is
//! made up. A later version must open them without losing a value.
//!
//! For a new version, let that version write its own folder:
//! `VMS_FIXTURES_OUT=<new folder> cargo test --release -p vms-desktop write_fixtures -- --ignored`
use super::*;
use crate::{
    results::signals::Signal,
    work::{self, Request, Setup},
    workspace::preferences::{EQUIPMENT_PAGES, TEST_PAGES},
};
use std::{collections::BTreeMap, sync::Arc};
use vms_vehicle::catalog::Design;
use vms_wheel::{
    Axis, Calibration, DeviceKey, End, Pedal, Pedals, Recording, Settings, Shape, Steering,
};

pub const VERSIONS: [&str; 2] = ["0.5", "0.6"];

/// Copy of the files of a version, so that no test can change the originals.
pub fn copied(version: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(version);
    for (path, bytes) in files(&root) {
        let to = dir.path().join(path.strip_prefix(&root).unwrap());
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(to, bytes).unwrap();
    }
    dir
}

/// Every file below a folder with its content.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
        if entry.is_dir() {
            out.extend(files(&entry));
        } else {
            out.insert(entry.clone(), fs::read(entry).unwrap());
        }
    }
    out
}

fn json(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn example(name: &str) -> (vms_runner::full::Case, Setup) {
    let examples = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/lab/");
    let (case, setup) = work::read_input(&Path::new(examples).join(name)).unwrap();
    (case, Setup::clone(&setup))
}

fn calibration() -> Settings {
    let shape = Shape {
        deadzone: 0.04,
        sensitivity: 0.8,
    };
    let pedal = |axis, released, pressed| Pedal {
        axis,
        released,
        pressed,
        shape,
    };
    Settings {
        calibration: Some(Calibration {
            device: DeviceKey {
                vendor: 0x1234,
                product: 0x5678,
            },
            steering: Steering {
                axis: Axis::X,
                left: 0.02,
                center: 0.5,
                right: 0.97,
                shape,
            },
            pedals: Pedals::Separate {
                throttle: pedal(Axis::Y, 1., 0.1),
                brake: pedal(Axis::R, 0.95, 0.),
            },
        }),
    }
}

fn recording(end: End, synthetic: bool) -> Recording {
    let samples = (0..5).map(|k| vms_wheel::Sample {
        time_s: 0.01 * f64::from(k),
        steering: 0.002 * f64::from(k),
        throttle: 0.1,
        brake: 0.,
    });
    Recording {
        samples: samples.collect(),
        end,
        synthetic,
    }
}

/// A vehicle, equipment in use and equipment set aside, with the newest additions of this version.
fn newest() -> (Design, Setup, Setup) {
    (
        Design::ioniq5(),
        example("junction.json").1,
        example("follow.json").1,
    )
}

/// Uses a workspace the way a user would and leaves its files behind.
fn write(dir: &Path) {
    let mut app = App::with_files(&["VMS-Desktop"], tempfile::tempdir().unwrap());
    let ctx = app.window.ctx.clone();
    let work = &mut app.work;
    let (design, mut setup, paused) = newest();
    work.choose_design(design, false);
    work.draft.params.sprung_mass_kg += 120.;
    work.draft.input.speed_kmh = 43.;
    work.draft.seed = 2024;
    work.draft.input.road.height_m = 0.037;
    work.select_scenario(&ctx, 3);
    work.draft.input.controls.front_steer_deg = 1.75;
    work.draft.duration_us = 4_000_000;
    work.choices
        .open
        .set(TEST_PAGES, [true, false, false, true]);
    work.choices.channels = [Some(Signal::RollRate), None];
    work.choices.keep_edits = false;
    work.config.samples = [4, 6];
    work.config.scale = [0.6, 1.1];
    work.choices.open.set(EQUIPMENT_PAGES, [true, false, true]);
    work.equipment.wheel = crate::wheel::WheelPanel::new(calibration());

    setup.vehicle_label = Some("연습용 전기 SUV".into());
    work.replace_setup(Arc::new(setup.clone()));
    work.save_preferences();
    let root = app.dir.path().to_owned();
    let keep = |from: &str, to: &str| {
        let to = dir.join(to);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(root.join(from), to).unwrap();
    };
    for entry in fs::read_dir(root.join("user")).unwrap().map(|e| e.unwrap()) {
        let name = entry.file_name().into_string().unwrap();
        keep(&format!("user/{name}"), &format!("user/{name}"));
    }
    work.replace_setup(Arc::default());
    work.equipment.suspended = Some(paused.lab);
    work.save_preferences();
    for entry in fs::read_dir(root.join("user")).unwrap().map(|e| e.unwrap()) {
        let name = entry.file_name().into_string().unwrap();
        keep(&format!("user/{name}"), &format!("paused/{name}"));
    }

    crate::garage::write_examples(&dir.join("user/garage"));
    let shelf = &mut work.equipment.recordings;
    shelf.save_calibration(&calibration()).unwrap();
    shelf.set_auto(true).unwrap();
    for (end, synthetic) in [
        (End::Stopped, false),
        (End::SignalLost, false),
        (End::Stopped, true),
    ] {
        shelf.record(recording(end, synthetic), true).unwrap();
    }
    keep("user/wheel", "user/wheel");

    // Two short runs with the files of their inputs
    work.replace_setup(Arc::default());
    work.draft.duration_us = 30_000;
    work::save_input(&work.draft, work.setup(), &dir.join("case.json")).unwrap();
    app.work.start(&ctx, Request::Persist);
    app.finish();
    let work = &mut app.work;
    for sensor in &mut setup.lab.world.sensors {
        (sensor.period_us, sensor.delay_us) = (10_000, 10_000);
    }
    work.replace_setup(Arc::new(setup));
    work::save_input(&work.draft, work.setup(), &dir.join("session.json")).unwrap();
    app.work.start(&ctx, Request::Persist);
    app.finish();
    keep("runs", "runs");
}

/// What `now` holds beyond `old`. Every value of `old` has to be there unchanged.
fn added(old: &serde_json::Value, now: &serde_json::Value) -> Vec<String> {
    let (old, now) = (old.as_object().unwrap(), now.as_object().unwrap());
    for (key, value) in old {
        assert_eq!(now.get(key), Some(value), "{key}");
    }
    let new = now.keys().filter(|key| !old.contains_key(*key));
    new.cloned().collect()
}

#[test]
fn settings_of_earlier_versions_open_and_keep_every_value() {
    for version in VERSIONS {
        for paused in [false, true] {
            let dir = copied(version);
            let user = dir.path().join("user");
            if paused {
                fs::rename(&user, dir.path().join("used")).unwrap();
                fs::rename(dir.path().join("paused"), &user).unwrap();
            }
            let before = files(&user);
            let is_settings = |p: &&PathBuf| {
                p.file_name()
                    .unwrap()
                    .as_encoded_bytes()
                    .starts_with(b"workbench")
            };
            let old = json(before.keys().find(is_settings).unwrap());
            let mut app = App::with_files(&["VMS-Desktop"], dir);
            let work = &mut app.work;
            assert!(!work.choices.invalid && work.error.is_none(), "{version}");
            assert_eq!(work.selected_preset, Some(3));
            assert_eq!(work.draft.input.speed_kmh, 43.);
            assert_eq!(work.draft.input.controls.front_steer_deg, 1.75);
            assert_eq!(work.setup().active(), !paused);
            assert_eq!(work.equipment.suspended.is_some(), paused);
            work.save_preferences();
            let now = json(&user.join("workbench-v3.json"));
            let expected: &[&str] = match version {
                "0.5" => &["auto_preview"],
                _ => &[],
            };
            assert_eq!(added(&old, &now), expected, "{version}");
            // The file of the earlier version stays, and this version writes the same bytes again.
            for (path, bytes) in before {
                assert_eq!(fs::read(&path).unwrap(), bytes, "{}", path.display());
            }
        }
    }
}

#[test]
fn sessions_and_runs_of_earlier_versions_open() {
    for version in VERSIONS {
        let dir = copied(version);
        for name in ["case.json", "session.json"] {
            let old = dir.path().join(name);
            let (case, setup) = work::read_input(&old).unwrap();
            assert_eq!(setup.is_session(), name == "session.json");
            let new = dir.path().join("again.json");
            work::save_input(&case, &setup, &new).unwrap();
            assert_eq!(
                fs::read(&new).unwrap(),
                fs::read(&old).unwrap(),
                "{version}"
            );
            fs::remove_file(new).unwrap();
        }
        let mut app = App::with_files(&["VMS-Desktop"], dir);
        let runs: Vec<_> = app
            .work
            .history
            .runs
            .iter()
            .map(|run| run.id.clone())
            .collect();
        assert_eq!(runs.len(), 2);
        for id in runs {
            app.restart(&["VMS-Desktop", "--run-id", &id]);
            assert_eq!(app.work.error, None, "{version} {id}");
            assert_eq!(app.work.run.run_id, Some(id));
            assert_eq!(app.work.run.samples.len(), 31);
        }
    }
}

#[test]
#[ignore = "writes the files of this version, see the top of this file"]
fn write_fixtures() {
    let dir = std::env::var_os("VMS_FIXTURES_OUT").map(PathBuf::from);
    let dir = dir.expect("VMS_FIXTURES_OUT");
    assert!(!dir.exists(), "{} exists already", dir.display());
    write(&dir);
}

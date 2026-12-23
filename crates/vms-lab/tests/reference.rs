//! Whole experiments with fixed results, and restoring the runs of earlier
//! versions. The values come from the released 0.5.0 program, those of the map
//! from 0.6.0.
//!
//! The checksums of the results cover every written digit. They need the same
//! maths library, because sine and similar functions may differ in the last
//! bit on another machine. There, the final state is compared within a
//! tolerance instead. Everything else here holds on every machine.
use serde_json::{Value, json};
use std::fs;
use std::hint::black_box;
use tempfile::tempdir;
use vms_lab::{
    experiment::{Driver, Lab, Pedals, simulate, simulate_by},
    session::{self, Session},
    world::{Brake, Example, Motion, Rules, Traffic, Waypoint, default_sensors},
};
use vms_runner::digest;
use vms_vehicle::{Params, idx};

/// Checksum of the maths functions that the models use, over 10,000 arguments.
fn maths() -> String {
    let mut bytes = Vec::new();
    for i in 0..10_000 {
        let x = black_box(f64::from(i) * 0.001_371 - 6.8);
        let (sin, cos) = x.sin_cos();
        let positive = x.abs() + 0.01;
        for y in [
            sin,
            cos,
            x.sin(),
            x.cos(),
            x.tan(),
            x.atan(),
            sin.acos(),
            x.atan2(cos),
            x.hypot(sin),
            x.exp(),
            positive.ln(),
            positive.ln_1p(),
            positive.powf(1.7),
        ] {
            bytes.extend(y.to_le_bytes());
        }
    }
    digest(&bytes)
}
const RECORDED_WITH: &str = "557dc92c07572596f7ce29d49737ae1b0b4e525c43c25995e2ea313ffe6f423a";

fn example(name: &str, duration_us: u32) -> Session {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/lab");
    let mut session = Session::decode(&fs::read(format!("{root}/{name}.json")).unwrap()).unwrap();
    session.case.duration_us = duration_us;
    session
}

/// A car ahead that brakes to rest. Only its last speed is not exactly zero in
/// floating point.
fn stop() -> Session {
    let mut base = example("follow", 4_000_000);
    base.case.input.speed_kmh = 39.;
    let brake = Brake {
        start_s: 0.5,
        decel_mps2: 5.,
        final_speed_kmh: 0.,
    };
    base.lab.world = Example::Following.world(&base.case.params, 39., 1, true);
    base.lab.world.traffic = vec![Traffic::braking("lead", 20., 39., brake)];
    base
}

/// Two recorded cars. The second one appears after `first` tenths of a second.
fn recording(first: u32) -> Session {
    let base = example("follow", 1_200_000);
    let car = |id: &str, y_m: f64, first: u32| Traffic {
        motion: Motion::Trajectory {
            points: (first..=10)
                .map(|i| Waypoint {
                    time_s: f64::from(i) / 10.,
                    x_m: 12. + f64::from(i) * 1.25,
                    y_m: y_m - f64::from(i) * 0.125,
                    z_m: 0.,
                    yaw_rad: f64::from(i) * -0.0625,
                    velocity_mps: None,
                })
                .collect(),
        },
        ..Traffic::leading(id, 0., 0.)
    };
    let mut world = Example::Following.world(&base.case.params, 50., 12, true);
    world.traffic = vec![car("lead", 0.5, 0), car("next", 4., first)];
    Session {
        lab: Lab {
            world,
            ..Lab::default()
        },
        ..base
    }
}

fn driver() -> Session {
    let base = example("follow", 2_000_000);
    let samples = [
        (0., 0., 0.3, 0.),
        (0.5, 0.25, 0.3, 0.),
        (1.25, -0.5, 0., 0.4),
        (2., 0., 0., 0.),
    ];
    let samples = samples.map(|(time_s, steering, throttle, brake)| Pedals {
        time_s,
        steering,
        throttle,
        brake,
    });
    Session {
        lab: Lab {
            driver: Some(Driver {
                samples: samples.into(),
                ..Driver::default()
            }),
            ..Lab::default()
        },
        ..base
    }
}

struct Expected {
    /// Version of the program that gave these values.
    version: &'static str,
    input: &'static str,
    signals: &'static str,
    frames: &'static str,
    /// Final x, y, yaw and forward speed of the car.
    last: [f64; 4],
}

fn check(session: &Session, expected: Expected) {
    check_by(Rules::Current, session, expected);
}

fn check_by(rules: Rules, session: &Session, expected: Expected) {
    let outcome = simulate_by(rules, &session.case, &session.lab, || false).unwrap();
    let dir = tempdir().unwrap();
    let run = session::save_run(dir.path(), session, &outcome).unwrap();
    let path = run.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();

    let last = outcome.samples.last().unwrap().state;
    let last = [idx::X, idx::Y, idx::YAW, idx::VX].map(|i| last[i]);
    for (a, b) in last.iter().zip(expected.last) {
        assert!((a - b).abs() < 1e-6, "{last:?}");
    }
    if maths() == RECORDED_WITH {
        assert_eq!(manifest["signals_sha256"], expected.signals);
        assert_eq!(manifest["frames_sha256"], expected.frames);
    } else {
        eprintln!("another maths library: compared the final state only");
    }

    // The same run as that version stored it. It loads and can be replayed.
    manifest["app_version"] = json!(expected.version);
    manifest["plan_hash"] = json!(session.case.hash_for(expected.version));
    manifest["input_hash"] = json!(expected.input);
    let bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    fs::write(run.join("manifest.sha256"), digest(&bytes)).unwrap();
    fs::write(&path, bytes).unwrap();
    let (loaded, replay) = Session::load_for_replay(&run).unwrap();
    assert_eq!(&loaded, session);
    replay.verify(&outcome).unwrap();
}

#[test]
fn following_a_car_at_constant_speed() {
    check(
        &example("follow", 2_000_000),
        Expected {
            version: "0.5.0",
            input: "d261f30e19a262911271c5de506a5a09ed6ad2d71d545e06a2e652dde7117f2b",
            signals: "946ea312ea7603ef9731e69b314673803cb895b7217bab42c0903f95f3c5b87d",
            frames: "c5a4e0fe708d0fa4f76a654f553cc5087a723c363382fded5e02608251828c5d",
            last: [27.602387086434913, 0., 0., 13.74432270469859],
        },
    );
}

#[test]
fn the_car_ahead_brakes() {
    check(
        &example("acc-study/brake-dry", 5_000_000),
        Expected {
            version: "0.5.0",
            input: "1fb0e3461c4db06f46fdb18dbf6be8be0c52a6c3c93a73e3f92cbf6083da0515",
            signals: "f0cbf4d5324c701389048f3c9427c1f85c475dc044c79c2b1d89c208b4363e7f",
            frames: "69958ecc9df7d6999e0c93fe33a2400e7c42906e6f5a1a9d6e47d882af4b5858",
            last: [65.60019364158465, 0., 0., 9.192990830274747],
        },
    );
}

#[test]
fn a_slow_controller_reacts_later() {
    check(
        &example("acc-study/brake-slow-ecu", 5_000_000),
        Expected {
            version: "0.5.0",
            input: "fa61bfc66bbb1b2712e91fb0fc1509afe2ca2ca518bfe816d73f97414c3468ee",
            signals: "cb71b71c0584fde030b83b21fb9a5392754cc522ff2b304f40f01ddfb2926707",
            frames: "109b1733aefe5675b3795df66dcb679a3f7e950e92a9e708b8e3c3a786fabf40",
            last: [65.8711244041694, 0., 0., 9.331258882813842],
        },
    );
}

#[test]
fn a_car_changes_into_the_lane() {
    check(
        &example("acc-study/cut-in", 4_000_000),
        Expected {
            version: "0.5.0",
            input: "3a16cc0df7cfdc9b3dc0709210e5364e9f90c64fb3d8e3e03b771afcded60658",
            signals: "6a8843a8e8f7788d260dab38d873646f5ff747549012a1ec40459ea64405d4a0",
            frames: "677167c9446c1b2ecd0f21b628793a5f9a1da966569140c50c601bd466925ae7",
            last: [54.99847841575271, 0., 0., 13.102347425941401],
        },
    );
}

#[test]
fn recorded_traffic_around_twelve_sensors() {
    check(
        &recording(3),
        Expected {
            version: "0.5.0",
            input: "d3d99a7cfb3cef054b23ec815a5e8f39f9e8b2729619d55f0554b04095daacba",
            signals: "015810abb15e9361195cbd5359a932c2b636c521d617725d0a08ec5468fc0ead",
            frames: "f04e170c29cf3b4218f53d3f92eb441c5c84d75503d8255f6f85ce2a7865e96d",
            last: [15.043683605515177, 0., 0., 10.727411384169345],
        },
    );
}

/// Up to 0.6.0 the car ahead turned around when it stopped at this speed.
#[test]
fn a_car_that_stopped_wrongly_can_be_repeated() {
    check_by(
        Rules::Early,
        &stop(),
        Expected {
            version: "0.5.0",
            input: "2397c1d469b70f191a353e2a0690db98a111f5cba3d51882fed0411c5607056f",
            signals: "669c88390102f6e7143f4b2768a7d4026b1c5569e45ae95fcc05463955699051",
            frames: "f2fcb631da200f0b0ddc711f4e20386e9a9434a592116bcdd1cb24daf97d91d8",
            last: [27.620446722621008, 0., 0., 1.7864384518550867],
        },
    );
}

/// Up to 0.6.0 the second car appeared at 0.201 s instead of 0.2 s.
#[test]
fn a_recorded_car_that_appeared_late_can_be_repeated() {
    check_by(
        Rules::Early,
        &recording(2),
        Expected {
            version: "0.5.0",
            input: "da5163ab35e8c00ff5b644443dddbee113a65ca4e41d1cebd116066ff618eada",
            signals: "015810abb15e9361195cbd5359a932c2b636c521d617725d0a08ec5468fc0ead",
            frames: "57d3f13b0bb7f08e5818142c45de73433901d2c3e775b1185fe767378c026981",
            last: [15.043683605515177, 0., 0., 10.727411384169345],
        },
    );
}

#[test]
fn recorded_steering_and_pedals() {
    check(
        &driver(),
        Expected {
            version: "0.5.0",
            input: "d0af3b765aec60c02166077355d3812767027f6c81e8bba1a4dc5d5c41e9344e",
            signals: "8cdf2ef1c117514f55c6d0bcc6d688b04afebd9e126f5a2be460d042827623d9",
            frames: "f7ccfd3e6435181181349b766fecdf5b5f65e2e9e16db2e9e463c1979c4a8725",
            last: [
                27.932796504196588,
                3.6644209803171863,
                -0.1161605562052277,
                11.582650507949957,
            ],
        },
    );
}

#[test]
fn a_route_on_a_map_with_obstacles() {
    check(
        &example("junction", 13_000_000),
        Expected {
            version: "0.6.0",
            input: "688b64c6df9f17d5571ced3cd458c7f5595497cc426b7b39bc6c8f543f5e0189",
            signals: "b92cc2adde9c965b2ee5c88d88b83160adbce2babd6aa70940818e3c68c55b59",
            frames: "b51df079c304c83c26ce4f5564d6c666f851cfb4c18ae6aa9a974858525d7cf1",
            last: [
                120.12739495324547,
                1.5334269638790583,
                0.24369533098635332,
                8.480559973622341,
            ],
        },
    );
}

/// Versions before 0.6.0 had neither maps nor the IONIQ 5.
#[test]
fn a_map_cannot_come_from_an_older_version() {
    let session = example("junction", 10_000);
    let outcome = simulate(&session.case, &session.lab, || false).unwrap();
    let dir = tempdir().unwrap();
    let run = session::save_run(dir.path(), &session, &outcome).unwrap();
    session::load_run(&run).unwrap();
    let text = fs::read_to_string(run.join("manifest.json")).unwrap();
    let version = format!("\"app_version\": \"{}\"", vms_runner::APP_VERSION);
    let text = text.replace(&version, "\"app_version\": \"0.5.0\"");
    fs::write(run.join("manifest.sha256"), digest(text.as_bytes())).unwrap();
    fs::write(run.join("manifest.json"), text).unwrap();
    let error = session::load_run(&run).unwrap_err();
    assert_eq!(error, "inconsistent session model, input hash or grid");
}

/// Names and order of the fields in a frame, and the numbers of all suggested
/// sensors.
#[test]
fn stored_texts_keep_their_form() {
    let session = example("follow", 1_000);
    let outcome = simulate(&session.case, &session.lab, || false).unwrap();
    assert_eq!(
        serde_json::to_string(&outcome.frames[0]).unwrap(),
        concat!(
            r#"{"time_us":0,"targets":[{"pose":{"x_m":33.475,"y_m":0.0,"z_m":0.0,"yaw_rad":0.0,"#,
            r#""vx_mps":13.88888888888889,"vy_mps":0.0},"gap_m":29.0,"ahead":true,"lateral_m":0.0,"#,
            r#""relative_speed_mps":0.0,"in_path":true,"ttc_s":null,"overlap":false,"detected_by":0}],"#,
            r#""sensors":[{"captured_us":null,"fresh":false}],"#,
            r#""acc":{"accel_mps2":0.0,"gap_m":null,"relative_speed_mps":null,"age_us":null},"#,
            r#""commands":{"steer_rad":[0.0,0.0,0.0,0.0],"drive_nm":[0.0,0.0,0.0,0.0],"#,
            r#""brake_nm":[0.0,0.0,0.0,0.0]},"computed":true,"applied_from_us":null}"#,
        )
    );
    let sensors = serde_json::to_string(&default_sensors(12, &Params::default())).unwrap();
    let expected = "0bdc3d6a47210537745f8d8e0302d24c856524bee3700d84df667a0dcf01fdaf";
    assert_eq!(digest(sensors.as_bytes()), expected, "{sensors}");
}

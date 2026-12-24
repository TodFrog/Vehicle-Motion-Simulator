//! Records every bit the solvers produce, to compare two builds on one machine.
//!
//! ```text
//! cargo run --release -p vms-compute --example fingerprint -- save DIR [--gpu]
//! cargo run --release -p vms-compute --example fingerprint -- check DIR [--gpu]
//! ```
//!
//! `save` writes one file per scenario with all rows as little-endian `f64`
//! and `summary.txt` with sizes, hashes and error texts. `check` runs the same
//! scenarios again, names the first value that differs and exits with 1.
//! A row is one tick, so a difference that later disappears is found too.
//! With `--gpu`, only the GPU kernels run; keep that reference in its own DIR.
//!
//! Never commit the output. `sin`, `atan` and `hypot` come from the platform
//! library, and GPU results depend on the driver.

use rayon::prelude::*;
use std::{fmt::Write as _, fs, path::Path, process::ExitCode, sync::Arc};
use vms_compute::{Backend, Batch, Budget, Cases, Decision, Metrics, Options, execute, quarter};
use vms_vehicle::{
    Aero, Controls, Environment, Input, Method, Params, Road, Stepper, Suspension, Tire, Track,
    VehicleKind,
    catalog::{Design, Driven, Linkage, Power, Ride},
    initial,
    ports::Commands,
    profile::{Component, Profile, ProfileSpec},
    wave::{GripChange, Program, Wave},
};

/// State, observation channels, then the report of the step from this tick.
const FULL_COLUMNS: usize = 36 + 43 + 3;
/// State, then outputs.
const QUARTER_COLUMNS: usize = 4 + 4;
/// Metrics, refinement count, then the final state padded to the full car.
const BATCH_COLUMNS: usize = 7 + 36;

/// All rows of one scenario and the errors that ended its runs.
struct Record {
    name: String,
    columns: usize,
    values: Vec<f64>,
    notes: Vec<String>,
}

impl Record {
    fn new(name: impl Into<String>, columns: usize) -> Self {
        Self {
            name: name.into(),
            columns,
            values: Vec::new(),
            notes: Vec::new(),
        }
    }

    fn row<'a>(&mut self, parts: impl IntoIterator<Item = &'a [f64]>) {
        parts
            .into_iter()
            .for_each(|part| self.values.extend_from_slice(part));
        assert_eq!(self.values.len() % self.columns, 0, "{}", self.name);
    }

    fn bytes(&self) -> Vec<u8> {
        self.values.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    fn file(&self) -> String {
        self.name.replace('/', "_") + ".f64"
    }

    fn summary(&self) -> String {
        let rows = self.values.len() / self.columns;
        let mut out = format!(
            "{} {rows}x{} {:016x}\n",
            self.name,
            self.columns,
            hash(&self.bytes())
        );
        for note in &self.notes {
            writeln!(out, "  {note}").unwrap();
        }
        out
    }

    /// First difference from the stored bytes, or `None` when identical.
    fn difference(&self, stored: &[u8]) -> Option<String> {
        let old: Vec<u64> = stored
            .as_chunks()
            .0
            .iter()
            .map(|b| u64::from_le_bytes(*b))
            .collect();
        let new: Vec<u64> = self.values.iter().map(|x| x.to_bits()).collect();
        let changed = old.iter().zip(&new).filter(|(a, b)| a != b).count();
        if let Some(i) = old.iter().zip(&new).position(|(a, b)| a != b) {
            return Some(format!(
                "row {} column {}: {:e} became {:e}; {changed} of {} values differ",
                i / self.columns,
                i % self.columns,
                f64::from_bits(old[i]),
                self.values[i],
                new.len()
            ));
        }
        (old.len() != new.len()).then(|| format!("{} values became {}", old.len(), new.len()))
    }
}

/// FNV-1a.
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Reproducible numbers in 0..1.
struct Uniform(u64);

impl Uniform {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// Between a quarter and four times `value`.
    fn near(&mut self, value: f64) -> f64 {
        value * 4.0_f64.powf(2.0 * self.next() - 1.0)
    }
}

/// Which held external inputs replace the commands and the road.
#[derive(Clone, Copy)]
enum Ports {
    None,
    Commands,
    Everything,
}

#[derive(Clone)]
struct Run {
    name: String,
    params: Params,
    input: Input,
    road: Option<Arc<Profile>>,
    ports: Ports,
    step_us: u32,
    ticks: u32,
}

impl Run {
    fn environment(&self, tick: u32) -> Environment<'_> {
        let wave = |scale: f64, shift: f64| scale * (0.03 * f64::from(tick) + shift).sin();
        let commands = Commands {
            steer_rad: [0.04, 0.03, -0.01, 0.0].map(|x| wave(x, 0.0)),
            drive_nm: [150.0, -80.0, 200.0, 0.0].map(|x| wave(x, 0.5)),
            brake_nm: [0.0, 300.0, 100.0, 900.0].map(|x| wave(x, 1.0).max(0.0)),
        };
        let everything = matches!(self.ports, Ports::Everything);
        Environment {
            profile: self.road.as_deref().filter(|_| !everything),
            commands: (!matches!(self.ports, Ports::None)).then_some(commands),
            road_m: everything.then(|| [0.01, -0.02, 0.0, -0.06].map(|x| wave(x, 0.2))),
            actuator_n: if everything {
                [800.0, 0.0, -400.0, 200.0].map(|x| wave(x, 0.0))
            } else {
                [0.0; 4]
            },
        }
    }

    /// The loop every driver uses: check, observe, step.
    fn drive(&self, method: Method, out: &mut Record) -> Result<(), String> {
        let stepper = Stepper::new(&self.params, &self.input, method, self.step_us);
        let mut state = initial(&self.params, &self.input);
        for tick in 0..=self.ticks {
            let at = |e: String| format!("tick {tick}: {e}");
            let env = self.environment(tick);
            stepper.validate(&env).map_err(at)?;
            stepper.check(&env, &state).map_err(at)?;
            let stage = stepper.evaluate(env, stepper.time_s(tick), &state);
            let seen = stage.observations().channels();
            let mut report = [0.0; 3];
            let mut result = Ok(state);
            if tick < self.ticks {
                result = stage.advance().map(|(next, r)| {
                    // Fixed for the explicit method, so not recorded.
                    if method == Method::Ros2w {
                        report = [
                            f64::from(r.accepted),
                            f64::from(r.finest_divisor),
                            f64::from(u8::from(r.limit_reached)),
                        ];
                    }
                    next
                });
            }
            out.row([&state[..], &seen, &report]);
            state = result.map_err(|e| at(format!("within interval: {e}")))?;
        }
        Ok(())
    }

    /// RK4 accepts the transient tire only at low speed, so slow down until
    /// it does. The speed is part of the recorded state.
    fn slow_enough_for_rk4(&self) -> Self {
        let mut run = self.clone();
        while run.input.speed_kmh > 3.0
            && vms_vehicle::validate_rk4(&run.params, &run.input, run.step_us)
                .is_err_and(|e| e.contains("rk4"))
        {
            run.input.speed_kmh *= 0.7;
        }
        run
    }

    fn records(&self) -> Vec<Record> {
        Method::ALL
            .map(|method| {
                let run = match method {
                    Method::Ros2w => self.clone(),
                    Method::Rk4 => self.slow_enough_for_rk4(),
                };
                let mut out =
                    Record::new(format!("full/{}/{}", method.id(), self.name), FULL_COLUMNS);
                let end = run.drive(method, &mut out);
                out.notes.extend(end.err());
                out
            })
            .into()
    }
}

/// Brush or transient tire with linear or nonlinear suspension. The axles
/// differ, so swapped coefficients cannot cancel.
fn models() -> Vec<(&'static str, Params)> {
    let tire = [
        Tire {
            relaxation_speed_y_s_per_m: 0.05,
            rolling_linear_s_per_m: 0.0002,
            ..Tire::default()
        },
        Tire {
            peak_x: 0.99,
            shape_y: 1.48,
            stiffness_y: 15.0,
            curvature_x: 0.25,
            ..Tire::default()
        },
    ];
    let suspension = [
        Suspension::default(),
        Suspension {
            spring_n_per_m: 35_000.0,
            anti_roll_n_per_m: 6_000.0,
            bump_gap_m: 0.02,
            rebound_gap_m: 0.025,
            ..Suspension::default()
        },
    ];
    let aero = Some(Aero {
        cd: 0.3,
        front_area_m2: 2.2,
        density_kg_m3: 1.2,
    });
    let base = Params::default();
    vec![
        ("brush-linear", base),
        (
            "brush-nonlinear",
            Params {
                suspension: Some(suspension),
                aero,
                ..base
            },
        ),
        (
            "transient-linear",
            Params {
                tire: Some(tire),
                aero,
                ..base
            },
        ),
        (
            "transient-nonlinear",
            Params {
                tire: Some(tire),
                suspension: Some(suspension),
                ..base
            },
        ),
    ]
}

fn waves() -> [Wave; 6] {
    [
        Wave::Ramp {
            start_s: 0.05,
            rise_s: 0.2,
        },
        Wave::Pulse {
            start_s: 0.02,
            rise_s: 0.06,
            hold_s: 0.12,
            fall_s: 0.05,
        },
        Wave::Sine {
            start_s: 0.04,
            frequency_hz: 3.0,
            cycles: 1.5,
        },
        Wave::PairedSine {
            start_s: 0.02,
            frequency_hz: 4.0,
            gap_s: 0.03,
        },
        Wave::SineDwell {
            start_s: 0.02,
            frequency_hz: 3.0,
            dwell_s: 0.12,
        },
        Wave::Chirp {
            start_s: 0.02,
            from_hz: 1.0,
            to_hz: 8.0,
            length_s: 0.55,
            taper_s: 0.06,
        },
    ]
}

/// Every steering shape together with drive, brake and changing side grip.
fn program(steer: Wave) -> Program {
    Program {
        steer_wave: Some(steer),
        drive_wave: Some(waves()[1]),
        brake_wave: Some(Wave::Sine {
            start_s: 0.26,
            frequency_hz: 2.0,
            cycles: 0.5,
        }),
        rear_brake_ratio: 0.55,
        pedal: 0.0,
        grip: [1.0, 0.6],
        grip_after: Some(GripChange {
            start_s: 0.28,
            rise_s: 0.1,
            grip: [0.23, 1.0],
        }),
    }
}

fn maneuvers() -> Vec<(String, Input)> {
    let bump = |track, height_m, length_m| Road {
        track,
        front_distance_m: 1.0,
        height_m,
        length_m,
    };
    let steer = Controls {
        front_steer_deg: 2.0,
        rear_steer_deg: -0.5,
        front_drive_nm: 90.0,
        rear_drive_nm: 150.0,
        start_s: 0.05,
        ramp_s: 0.2,
        ..Controls::default()
    };
    let stop = Controls {
        front_steer_deg: 1.0,
        rear_steer_deg: -0.2,
        brake_nm: 1_800.0,
        ramp_s: 0.05,
        ..Controls::default()
    };
    let mut out: Vec<_> = [
        (
            "rest",
            0.0,
            bump(Track::Both, 0.0, 1.0),
            Controls::default(),
        ),
        ("launch", 0.0, bump(Track::Both, 0.0, 1.0), steer),
        ("bump", 36.0, bump(Track::Left, 0.05, 1.0), steer),
        (
            "dip",
            60.0,
            bump(Track::Right, -0.04, 1.5),
            Controls::default(),
        ),
        ("hop", 72.0, bump(Track::Both, 0.12, 1.6), stop),
        ("stop", 100.0, bump(Track::Both, 0.03, 2.0), stop),
        ("crawl", 5.0, bump(Track::Both, 0.02, 0.5), stop),
    ]
    .map(|(name, speed_kmh, road, controls)| {
        let input = Input {
            speed_kmh,
            road,
            controls,
        };
        (name.to_owned(), input)
    })
    .into();
    for (i, wave) in waves().into_iter().enumerate() {
        let input = Input {
            speed_kmh: 65.0,
            road: bump(Track::Both, 0.0, 1.0),
            controls: Controls {
                front_drive_nm: 120.0,
                rear_drive_nm: 60.0,
                brake_nm: 350.0,
                program: Some(program(wave)),
                ..steer
            },
        };
        out.push((format!("wave{}", i + 1), input));
    }
    out
}

fn roads() -> Vec<(&'static str, Arc<Profile>)> {
    let (start_m, length_m, taper_m) = (0.5, 12.0, 1.0);
    let synthetic = ProfileSpec::Synthetic {
        spacing_m: 0.05,
        components: vec![
            Component::Roughness {
                start_m,
                length_m,
                taper_m,
                psd_m3: 64e-6,
                coherence_cutoff_per_m: 0.3,
                reference_per_m: 0.1,
                waviness: 2.0,
                min_per_m: 0.1,
                max_per_m: 2.83,
            },
            Component::Sine {
                start_m,
                length_m,
                taper_m,
                wavelength_m: 3.0,
                amplitudes_m: [0.01, 0.005],
                phases_deg: [0.0, 90.0],
            },
            Component::Chirp {
                start_m,
                length_m,
                taper_m,
                start_wavelength_m: 4.0,
                end_wavelength_m: 1.0,
                amplitudes_m: [0.004, 0.006],
                phases_deg: [30.0, 0.0],
            },
            Component::SmoothStep {
                start_m: 4.0,
                length_m: 1.0,
                heights_m: [0.02, -0.01],
            },
            Component::Trapezoid {
                start_m: 6.0,
                rise_m: 0.5,
                plateau_m: 1.0,
                fall_m: 0.5,
                heights_m: [0.03, 0.0],
            },
        ],
    };
    let samples = ProfileSpec::samples(
        0.25,
        (0..40)
            .map(|i| {
                let x = f64::from(i % 8);
                [0.004 * x, 0.02 - 0.0025 * x].map(|z| if i == 0 { 0.0 } else { z })
            })
            .collect(),
    );
    let table = ProfileSpec::table(
        0.5,
        vec![
            [0.0; 4],
            [0.0; 4],
            [0.045, 0.12, -0.025, -0.05],
            [0.085, 0.0, -0.035, 0.0],
            [0.04, -0.12, -0.015, 0.05],
            [0.0; 4],
            [-0.01, 0.0, 0.03, 0.0],
            [0.005, 0.0, -0.005, 0.0],
        ],
    );
    [
        ("synthetic", synthetic),
        ("samples", samples),
        ("table", table),
    ]
    .map(|(name, spec)| (name, Arc::new(spec.build(42).expect(name))))
    .into()
}

fn vehicle_runs() -> Vec<Run> {
    let mut runs = Vec::new();
    for (model, params) in models() {
        let run = |name: String, input, step_us, ticks| Run {
            name: format!("{model}/{name}"),
            params,
            input,
            road: None,
            ports: Ports::None,
            step_us,
            ticks,
        };
        let maneuvers = maneuvers();
        for (name, input) in &maneuvers {
            runs.push(run(name.clone(), *input, 1000, 600));
        }
        // The step size selects the RK4 substeps and the refinement depth.
        for step_us in [25, 130, 500] {
            runs.push(run(
                format!("bump-{step_us}us"),
                maneuvers[2].1,
                step_us,
                400,
            ));
            runs.push(run(
                format!("hop-{step_us}us"),
                maneuvers[4].1,
                step_us,
                400,
            ));
        }
        for (road, profile) in roads() {
            for i in [2, 4, 7] {
                let (name, mut input) = maneuvers[i].clone();
                input.speed_kmh = 45.0;
                runs.push(Run {
                    road: Some(profile.clone()),
                    ..run(format!("{road}-{name}"), input, 1000, 600)
                });
            }
        }
        for (name, ports, road) in [
            ("commands", Ports::Commands, Some(roads()[0].1.clone())),
            ("everything", Ports::Everything, None),
        ] {
            runs.push(Run {
                road,
                ports,
                ..run(format!("ports-{name}"), maneuvers[7].1, 500, 600)
            });
        }
    }
    // Accepted inputs that leave the model range while running.
    let [brush, .., full] = &models()[..] else {
        unreachable!()
    };
    let mut spinning = maneuvers()[1].1;
    spinning.controls.front_drive_nm = 10_000.0;
    let mut racing = maneuvers()[1].1;
    racing.speed_kmh = 35.9;
    let fine = Profile::from_nodes(0.01, vec![[0.0; 4]; 1024]).unwrap();
    for (name, params, input, road) in [
        ("exit/spin", brush.1, spinning, None),
        ("exit/spacing", brush.1, racing, Some(Arc::new(fine))),
        ("exit/stiff", full.1, spinning, None),
    ] {
        runs.push(Run {
            name: name.into(),
            params,
            input,
            road,
            ports: Ports::None,
            step_us: 1000,
            ticks: 600,
        });
    }
    runs
}

/// The classes of the first references. Later ones come after them and in records of their own,
/// so that a new class changes no earlier record.
const FIRST: [VehicleKind; 6] = [
    VehicleKind::Sedan,
    VehicleKind::Suv,
    VehicleKind::Hatchback,
    VehicleKind::Sport,
    VehicleKind::Minivan,
    VehicleKind::Pickup,
];
fn later() -> Vec<VehicleKind> {
    let all = VehicleKind::ALL.into_iter();
    all.filter(|kind| !FIRST.contains(kind)).collect()
}

/// Every class, power and drive once, with varied equipment and pedal work.
fn catalog_runs() -> Vec<Run> {
    let mut designs = vec![Design::ioniq5()];
    for kind in FIRST.into_iter().chain(later()) {
        for power in Power::ALL {
            for driven in Driven::ALL {
                let i = designs.len();
                let mut design = Design::standard(kind);
                design.ride = Ride::ALL[i % 3];
                design.linkage[1] = Linkage::ALL[i % 5];
                (design.power, design.driven) = (power, driven);
                designs.push(design);
            }
        }
    }
    let waves = waves();
    designs
        .into_iter()
        .enumerate()
        .map(|(i, design)| {
            let mut program = program(waves[i % 6]);
            program.pedal = 0.4;
            Run {
                name: format!("catalog/{i:02}"),
                params: design.params(),
                input: Input {
                    // Constant torque, power-limited and top-speed regions.
                    speed_kmh: [0.0, 30.0, 85.0, 168.0, 190.0][i % 5],
                    road: maneuvers()[0].1.road,
                    controls: Controls {
                        front_steer_deg: 1.7,
                        rear_steer_deg: -0.4,
                        brake_nm: 350.0,
                        program: Some(program),
                        ..Controls::default()
                    },
                },
                road: None,
                ports: Ports::None,
                step_us: 1000,
                ticks: 300,
            }
        })
        .collect()
}

/// Accepted vehicles spread over the parameter range, all in one record per
/// model and method.
fn random_records() -> Vec<Record> {
    models()
        .into_par_iter()
        .enumerate()
        .flat_map_iter(|(index, (model, base))| {
            let mut uniform = Uniform(0x9E37_79B9_7F4A_7C15 + index as u64);
            let mut runs = Vec::new();
            while runs.len() < 60 {
                let mut near = |value: f64| uniform.near(value);
                let params = Params {
                    a_m: near(base.a_m),
                    b_m: near(base.b_m),
                    track_m: near(base.track_m),
                    cg_height_m: near(base.cg_height_m),
                    sprung_mass_kg: near(base.sprung_mass_kg),
                    unsprung_mass_kg: near(base.unsprung_mass_kg),
                    roll_inertia_kg_m2: near(base.roll_inertia_kg_m2),
                    pitch_inertia_kg_m2: near(base.pitch_inertia_kg_m2),
                    yaw_inertia_kg_m2: near(base.yaw_inertia_kg_m2),
                    wheel_spin_inertia_kg_m2: near(base.wheel_spin_inertia_kg_m2),
                    wheel_radius_m: near(base.wheel_radius_m),
                    spring_n_per_m: near(base.spring_n_per_m),
                    damper_n_s_per_m: near(base.damper_n_s_per_m),
                    tire_n_per_m: near(base.tire_n_per_m),
                    mu: near(base.mu),
                    slip_speed_mps: near(base.slip_speed_mps),
                    ..base
                };
                let input = Input {
                    speed_kmh: near(30.0),
                    road: Road {
                        track: Track::Left,
                        front_distance_m: 0.2,
                        ..Road::default()
                    },
                    controls: Controls {
                        front_steer_deg: near(3.0),
                        rear_drive_nm: near(100.0),
                        brake_nm: near(500.0),
                        ramp_s: 0.05,
                        ..Controls::default()
                    },
                };
                let run = Run {
                    name: format!("random/{model}"),
                    params,
                    input,
                    road: None,
                    ports: Ports::None,
                    step_us: 500,
                    ticks: 250,
                };
                if vms_vehicle::validate(&params, &input, run.step_us).is_ok() {
                    runs.push(run);
                }
            }
            let mut records = runs[0].records();
            for run in &runs[1..] {
                for (all, one) in records.iter_mut().zip(run.records()) {
                    all.values.extend(one.values);
                    all.notes.extend(one.notes);
                }
            }
            records
        })
        .collect()
}

/// Derived data of every design a user can choose, as one hash per row. The
/// debug text of an `f64` is exact.
fn catalog_record(name: &str, references: &[Design], classes: &[VehicleKind]) -> Record {
    let mut out = Record::new(name, 1);
    let mut add = |design: Design| {
        let text = format!(
            "{:?} {:?} {:?} {:?}",
            design.params(),
            design.powertrain(),
            design.size(),
            design.aero()
        );
        out.row([&[f64::from_bits(hash(text.as_bytes()))][..]]);
    };
    references.iter().copied().for_each(&mut add);
    for &kind in classes {
        for front in Linkage::ALL.into_iter().filter(|l| l.steerable()) {
            for rear in Linkage::ALL {
                for ride in Ride::ALL {
                    for power in Power::ALL {
                        for driven in Driven::ALL {
                            add(Design {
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
    out
}

fn quarter_cases() -> Vec<quarter::Case> {
    let mut uniform = Uniform(7);
    (0..40)
        .map(|i| quarter::Case {
            params: vms_engine::Params {
                sprung_mass_kg: 200.0 + 400.0 * uniform.next(),
                unsprung_mass_kg: 25.0 + 35.0 * uniform.next(),
                spring_n_m: 12_000.0 + 40_000.0 * uniform.next(),
                damper_n_s_m: 500.0 + 3_000.0 * uniform.next(),
                tire_n_m: 150_000.0 + 150_000.0 * uniform.next(),
            },
            speed_kmh: 10.0 + 90.0 * uniform.next(),
            front_distance_m: 2.0 * uniform.next(),
            height_m: if i == 0 { 0.0 } else { 0.1 * uniform.next() },
            length_m: 0.4 + 3.0 * uniform.next(),
        })
        .collect()
}

/// Trajectories of the quarter-car engine over a raised-cosine bump.
fn quarter_record(step_us: u32) -> Record {
    let mut out = Record::new(format!("quarter/rk4-{step_us}us"), QUARTER_COLUMNS);
    for case in quarter_cases() {
        let dt = f64::from(step_us) * 1e-6;
        let stepper = vms_engine::Stepper::new(&case.params, dt).unwrap();
        let road = |half_tick: u32| {
            let x = case.speed_kmh / 3.6 * 0.5 * dt * f64::from(half_tick) - case.front_distance_m;
            let phase = (x / case.length_m).clamp(0.0, 1.0) * std::f64::consts::TAU;
            0.5 * case.height_m * (1.0 - phase.cos())
        };
        let mut state = vms_engine::State::default();
        for tick in 0..=1000 {
            let z = [0, 1, 2].map(|i| road(2 * tick + i));
            let seen = stepper.observe(&state, z[0]).unwrap();
            out.row([&[
                state.body_z_m,
                state.body_vz_mps,
                state.wheel_z_m,
                state.wheel_vz_mps,
                seen.body_az_mps2,
                seen.wheel_az_mps2,
                seen.susp_compression_m,
                seen.tire_fz_n,
            ][..]]);
            state = stepper.step(&state, z).unwrap();
        }
    }
    out
}

fn batches() -> Vec<(&'static str, Batch)> {
    let full = || -> Vec<_> {
        models()
            .into_iter()
            .flat_map(|(_, p)| maneuvers().into_iter().map(move |(_, u)| (p, u)))
            .collect()
    };
    let (catalog, later): (Vec<_>, Vec<_>) = catalog_runs()
        .into_iter()
        .map(|r| (r.params, r.input))
        .partition(|(p, _)| FIRST.contains(&p.vehicle_kind()));
    let slow = full()
        .into_iter()
        .map(|(p, u)| {
            (
                p,
                Input {
                    speed_kmh: 45.0,
                    ..u
                },
            )
        })
        .collect();
    let mut failing = full();
    failing[3].1.controls.front_drive_nm = 10_000.0;
    failing[3].1.controls.ramp_s = 0.01;
    [
        ("full", Cases::Full(full())),
        ("catalog", Cases::Full(catalog)),
        ("profiled", Cases::Profiled(slow, roads()[0].1.clone())),
        ("failing", Cases::Full(failing)),
        ("quarter", Cases::Quarter(quarter_cases())),
        ("later", Cases::Full(later)),
    ]
    .map(|(name, cases)| {
        let batch = Batch {
            cases,
            step_us: 1000,
            steps: 0,
        };
        (name, batch)
    })
    .into()
}

/// The dispatcher's own results after several run lengths. On the GPU these
/// are the only visible points of a trajectory.
fn batch_records(backend: Backend, label: &str) -> Vec<Record> {
    let mut out = Vec::new();
    for (name, mut batch) in batches() {
        let mut record = Record::new(format!("{label}/{name}"), BATCH_COLUMNS);
        // A quarter-car run must reach the bump.
        let lengths: &[u32] = match batch.cases {
            Cases::Quarter(_) => &[800, 1500],
            _ => &[1, 2, 7, 64, 500],
        };
        for &steps in lengths {
            batch.steps = steps;
            let options = Options {
                backend,
                budget: Budget::Balanced,
            };
            match execute(&batch, options, &mut |_| Decision::Proceed) {
                Ok(report) => report.results.iter().for_each(|m| metrics(&mut record, m)),
                Err(e) => record
                    .notes
                    .push(format!("{steps} steps: {}: {}", e.code, e.message)),
            }
        }
        out.push(record);
    }
    out
}

fn metrics(out: &mut Record, m: &Metrics) {
    let mut last = [0.0; 36];
    last[..m.final_state.len()].copy_from_slice(&m.final_state);
    let peaks = [
        m.peak_az_mps2,
        m.peak_heave_m,
        m.min_fz_n,
        m.max_compression_m,
        m.peak_roll_rad.unwrap_or(-1.0),
        m.peak_pitch_rad.unwrap_or(-1.0),
        f64::from(m.intervals_at_limit),
    ];
    out.row([&peaks[..], &last]);
}

fn records(gpu: bool) -> Vec<Record> {
    if gpu {
        return batch_records(Backend::Gpu, "gpu");
    }
    let mut runs = vehicle_runs();
    runs.extend(catalog_runs());
    let mut out: Vec<Record> = runs.par_iter().flat_map_iter(Run::records).collect();
    out.extend(random_records());
    out.push(catalog_record(
        "catalog/designs",
        &[Design::ioniq5()],
        &FIRST,
    ));
    out.extend([1000, 250].map(quarter_record));
    out.extend(batch_records(Backend::Cpu, "batch"));
    out.push(catalog_record("catalog/later", &[], &later()));
    out
}

fn summary(records: &[Record]) -> String {
    records.iter().map(Record::summary).collect()
}

fn save(dir: &Path, records: &[Record]) -> Result<(), String> {
    let text = |e: std::io::Error| format!("{}: {e}", dir.display());
    // A reference is taken once. Overwriting one would hide a change.
    fs::create_dir(dir).map_err(text)?;
    for record in records {
        fs::write(dir.join(record.file()), record.bytes()).map_err(text)?;
    }
    fs::write(dir.join("summary.txt"), summary(records)).map_err(text)
}

fn check(dir: &Path, records: &[Record]) -> Result<(), String> {
    let read = |file: &str| {
        fs::read(dir.join(file)).map_err(|e| format!("{}: {e}", dir.join(file).display()))
    };
    let mut failed = 0;
    for record in records {
        let found = read(&record.file()).map(|stored| record.difference(&stored));
        if let Some(what) = found.unwrap_or_else(Some) {
            failed += 1;
            if failed <= 20 {
                println!("{}: {what}", record.name);
            }
        }
    }
    if failed > 0 {
        return Err(format!("{failed} of {} records differ", records.len()));
    }
    // The values agree. Compare the error texts and the list of scenarios.
    let (old, new) = (
        String::from_utf8_lossy(&read("summary.txt")?).into_owned(),
        summary(records),
    );
    match old.lines().zip(new.lines()).find(|(a, b)| a != b) {
        Some((a, b)) => Err(format!("summary line\n{a}\nbecame\n{b}")),
        None if old.len() != new.len() => Err("the list of scenarios has another length".into()),
        None => Ok(()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (action, dir, gpu) = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [action @ ("save" | "check"), dir] => (action, dir, false),
        [action @ ("save" | "check"), dir, "--gpu"] => (action, dir, true),
        _ => {
            eprintln!("usage: fingerprint save|check DIR [--gpu]");
            return ExitCode::from(2);
        }
    };
    let records = records(gpu);
    let values: usize = records.iter().map(|r| r.values.len()).sum();
    let result = if action == "save" {
        save(Path::new(dir), &records)
    } else {
        check(Path::new(dir), &records)
    };
    match result {
        Ok(()) => {
            println!("{action}: {} records, {values} values", records.len());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

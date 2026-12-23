//! `cargo test -p vms-compute quarter` covers the CPU parts. The GPU tests need
//! hardware: add `-- --ignored --nocapture`. They fail if no adapter exists.

use super::gpu::{Packet, Record, TILE, next_ticks};
use super::*;
use std::time::{Duration, Instant};

fn case() -> Case {
    Case {
        params: Params::default(),
        speed_kmh: 30.0,
        front_distance_m: 2.0,
        height_m: 0.05,
        length_m: 1.0,
    }
}

fn varied(count: usize) -> Vec<Case> {
    // Index 0 would give a flat road.
    (1..=count)
        .map(|i| {
            let f = |n: usize| (i * n % 101) as f64 / 100.0;
            Case {
                params: Params {
                    sprung_mass_kg: 200.0 + 400.0 * f(7),
                    unsprung_mass_kg: 25.0 + 35.0 * f(11),
                    spring_n_m: 12_000.0 + 40_000.0 * f(13),
                    damper_n_s_m: 500.0 + 3_000.0 * f(17),
                    tire_n_m: 150_000.0 + 150_000.0 * f(19),
                },
                speed_kmh: 10.0 + 90.0 * f(23),
                front_distance_m: 2.0 * f(29),
                height_m: 0.1 * f(31),
                length_m: 0.4 + 3.0 * f(37),
            }
        })
        .collect()
}

#[test]
fn flat_road_stays_at_rest() {
    let flat = Case {
        height_m: 0.0,
        ..case()
    };
    let out = cpu(&flat, 1000, 1000).unwrap();
    assert_eq!(out.state, [0.0; 4]);
    assert_eq!(
        (out.peak_az_mps2, out.peak_heave_m, out.max_compression_m),
        (0.0, 0.0, 0.0)
    );
    assert_eq!(out.min_fz_n, flat.params.static_tire_load_n());
}

/// Values from the CSV that the f64 `vms run` command writes for
/// `examples/quarter/bump.json`.
#[test]
fn cpu_matches_case_runner() {
    let example = Case {
        front_distance_m: 5.0,
        height_m: 0.02,
        length_m: 1.5,
        ..case()
    };
    let out = cpu(&example, 1000, 2400).unwrap();
    for (actual, expected) in [
        (out.peak_az_mps2, 2.540881963902491),
        (out.peak_heave_m, 0.01174931447347979),
        (out.min_fz_n, 2520.868629205264),
        (out.max_compression_m, 0.017337804656354778),
        (out.state[0], 0.0003319128777994941),
        (out.state[1], 0.0010046820724319125),
        (out.state[2], 0.0000378590664864448),
        (out.state[3], -0.0000670516524717136),
    ] {
        assert!((actual - expected).abs() <= 1e-12 * expected.abs().max(1.0));
    }
}

#[test]
fn road_shape_and_cpu_convergence() {
    let c = case();
    let at = |x: f64| c.road_m((c.front_distance_m + x) / c.speed_mps());
    assert_eq!(at(-0.1), 0.0);
    assert!((at(0.5) - 0.05).abs() < 1e-12);
    assert!((at(0.25) - 0.025).abs() < 1e-12);
    assert_eq!(at(1.1), 0.0);
    let (coarse, fine) = (cpu(&c, 1000, 1000).unwrap(), cpu(&c, 100, 10_000).unwrap());
    assert!(fine.peak_az_mps2 > 1.0);
    assert!((coarse.peak_az_mps2 - fine.peak_az_mps2).abs() < 0.01 * fine.peak_az_mps2);
}

#[test]
fn invalid_inputs_are_reported() {
    let c = case();
    for (step, steps) in [(0, 10), (10_001, 10), (1000, 0), (1000, MAX_STEPS + 1)] {
        assert!(cpu(&c, step, steps).is_err());
    }
    let heavy = Params {
        sprung_mass_kg: f64::NAN,
        ..c.params
    };
    for (bad, text) in [
        (Case { params: heavy, ..c }, "sprung_mass_kg"),
        (
            Case {
                speed_kmh: 0.0,
                ..c
            },
            "speed_kmh",
        ),
        (
            Case {
                length_m: f64::INFINITY,
                ..c
            },
            "length_m",
        ),
        (
            Case {
                height_m: -0.1,
                ..c
            },
            "height_m",
        ),
        (
            Case {
                front_distance_m: f64::NAN,
                ..c
            },
            "front_distance_m",
        ),
        (
            Case {
                front_distance_m: 1e3,
                ..c
            },
            "reach the bump",
        ),
        (
            Case {
                length_m: 0.01,
                ..c
            },
            "four steps",
        ),
    ] {
        let error = cpu(&bad, 1000, 1000).unwrap_err();
        assert!(error.contains(text), "{error}");
    }
    let mut stiff = c;
    stiff.params.tire_n_m = 4e6;
    assert!(cpu(&stiff, 10_000, 1000).unwrap_err().contains("stability"));
}

#[test]
fn packet_rejects_f32_overflow_and_underflow() {
    assert!(Packet::new(&case(), 1000).is_ok());
    for height_m in [1e39, 1e-40] {
        let error = Packet::new(&Case { height_m, ..case() }, 1000).unwrap_err();
        assert!(error.contains("height_m"), "{error}");
    }
}

#[test]
fn record_layout_and_failures() {
    assert_eq!((size_of::<Packet>(), size_of::<Record>()), (48, 48));
    let good = Record {
        state: [1.0, 2.0, 3.0, 4.0],
        metrics: [5.0, 6.0, 7.0, 8.0],
        completed: 9,
        failed: 0,
        pad: [0; 2],
    };
    let out = good.decode(9).unwrap();
    assert_eq!(out.state, [1.0, 2.0, 3.0, 4.0]);
    assert_eq!((out.max_compression_m, out.min_fz_n), (7.0, 8.0));
    assert!(good.decode(10).is_err());
    assert!(Record { failed: 1, ..good }.decode(9).is_err());
    let nan = [0.0, f32::NAN, 0.0, 0.0];
    assert!(Record { state: nan, ..good }.decode(9).is_err());
    assert!(
        Record {
            metrics: nan,
            ..good
        }
        .decode(9)
        .is_err()
    );
}

#[test]
fn command_length_adapts() {
    let ms = Duration::from_millis;
    assert_eq!(next_ticks(100, 1, Duration::ZERO), 200);
    assert_eq!(next_ticks(100, 1, ms(3)), 100);
    assert_eq!(next_ticks(100, 1, ms(30)), 10);
    assert_eq!(next_ticks(100, 64, ms(30)), 64);
}

fn go(_: u64, _: u64) -> bool {
    true
}

/// Largest difference in az, heave, Fz, compression, positions and velocities.
fn compare(gpu: &[Outcome], cases: &[Case], step_us: u32, steps: u32) {
    let mut worst = [0.0f64; 6];
    for (i, (a, c)) in gpu.iter().zip(cases).enumerate() {
        let b = cpu(c, step_us, steps).unwrap();
        let state = |k: usize| (a.state[k] - b.state[k]).abs();
        let difference = [
            (a.peak_az_mps2 - b.peak_az_mps2).abs(),
            (a.peak_heave_m - b.peak_heave_m).abs(),
            (a.min_fz_n - b.min_fz_n).abs(),
            (a.max_compression_m - b.max_compression_m).abs(),
            state(0).max(state(2)),
            state(1).max(state(3)),
        ];
        let limits = [2e-3 + 1e-4 * b.peak_az_mps2, 2e-6, 0.5, 2e-6, 2e-6, 5e-5];
        for (k, (d, limit)) in difference.into_iter().zip(limits).enumerate() {
            assert!(
                d <= limit,
                "case {i} metric {k}: {d} > {limit}\n{a:?}\n{b:?}"
            );
            worst[k] = worst[k].max(d);
        }
    }
    eprintln!(
        "{} cases, {step_us} us x {steps}: max |GPU-CPU| az {:.1e}, heave {:.1e}, Fz {:.1e}, compression {:.1e}, z {:.1e}, v {:.1e}",
        cases.len(),
        worst[0],
        worst[1],
        worst[2],
        worst[3],
        worst[4],
        worst[5]
    );
}

#[test]
#[ignore = "requires a hardware compute adapter"]
fn gpu_matches_cpu() {
    let mut gpu = Gpu::new().unwrap();
    eprintln!("{}", gpu.name());
    for (count, step_us, steps) in [
        (1, 1000, 2000),
        (67, 1000, 3000),
        (505, 500, 6001),
        (8, 50, 60_000),
    ] {
        let cases = varied(count);
        let out = gpu.run(&cases, step_us, steps, &mut go).unwrap();
        assert_eq!(out.len(), count);
        compare(&out, &cases, step_us, steps);
    }
    // The sample must include loss of tire contact.
    assert!(
        varied(505)
            .iter()
            .any(|c| cpu(c, 500, 6001).unwrap().min_fz_n == 0.0)
    );
}

#[test]
#[ignore = "requires a hardware compute adapter"]
fn gpu_tiles_progress_and_errors() {
    let mut gpu = Gpu::new().unwrap();
    let base = varied(101);
    let cases: Vec<_> = base.iter().copied().cycle().take(TILE + 3).collect();
    let (mut last, steps) = (0, 1200);
    let out = gpu
        .run(&cases, 1000, steps, &mut |done, total| {
            assert!(last <= done && done <= total);
            last = done;
            true
        })
        .unwrap();
    assert_eq!(last, cases.len() as u64 * u64::from(steps));
    // Different tiles and command lengths must not change a result.
    let small = gpu.run(&base, 1000, steps, &mut go).unwrap();
    for (i, o) in out.iter().enumerate() {
        assert_eq!(
            format!("{o:?}"),
            format!("{:?}", small[i % 101]),
            "case {i}"
        );
    }

    assert!(gpu.run(&[], 1000, 10, &mut go).is_err());
    assert!(gpu.run(&base, 1000, 0, &mut go).is_err());
    let mut bad = base.clone();
    bad[5].speed_kmh = f64::NAN;
    let error = gpu.run(&bad, 1000, steps, &mut go).unwrap_err().to_string();
    assert!(error.starts_with("case 5:"), "{error}");
    let cancelled = gpu.run(&cases, 1000, steps, &mut |done, _| done == 0);
    assert_eq!(cancelled.unwrap_err(), vms_gpu::Error::Cancelled);
    // Finite in f64 and representable as f32 input, but overflows on the way.
    bad[5] = Case {
        height_m: 1e35,
        ..case()
    };
    let error = gpu.run(&bad, 1000, steps, &mut go).unwrap_err().to_string();
    assert!(
        error.starts_with("case 5: GPU calculation failed at step"),
        "{error}"
    );
    assert!(gpu.run(&base, 1000, steps, &mut go).is_ok());
}

#[test]
#[ignore = "requires a hardware compute adapter; prints timings"]
fn gpu_command_timing() {
    let mut gpu = Gpu::new().unwrap();
    for (count, steps) in [(1, 20_000), (1024, 20_000), (TILE, 20_000)] {
        let cases = varied(count);
        let begin = Instant::now();
        let (mut previous, mut intervals) = (begin, Vec::new());
        gpu.run(&cases, 1000, steps, &mut |_, _| {
            intervals.push(previous.elapsed());
            previous = Instant::now();
            true
        })
        .unwrap();
        let elapsed = begin.elapsed();
        // Element 0 is packing; skip ten warm-up commands as well.
        let tail = &mut intervals[1..];
        let commands = tail.len();
        let tail = &mut tail[10.min(commands - 1)..];
        tail.sort();
        eprintln!(
            "{count} x {steps}: {elapsed:.1?}, {commands} commands, after warm-up median {:.2?} max {:.2?}, {:.2e} vehicle-steps/s",
            tail[tail.len() / 2],
            tail[tail.len() - 1],
            count as f64 * f64::from(steps) / elapsed.as_secs_f64()
        );
    }
}

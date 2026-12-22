//! Public behaviour of road profiles, checked without the synthesis code.
use serde_json::{Value, json};
use std::f64::consts::TAU;
use vms_vehicle::profile::{MAX_NODES, Profile, ProfileSpec};

const GUIDE: &str = include_str!("../ROAD.md");

fn examples() -> Vec<Value> {
    GUIDE
        .split("```json")
        .skip(1)
        .map(|part| serde_json::from_str(part.split("```").next().unwrap()).unwrap())
        .collect()
}

fn build(value: &Value) -> Result<Profile, String> {
    serde_json::from_value::<ProfileSpec>(value.clone())
        .map_err(|e| e.to_string())?
        .build(42)
}

fn synthetic(components: Value) -> Value {
    json!({"kind":"synthetic","spacing_m":0.05,"components":components})
}

fn roughness(length: f64) -> Value {
    json!({"kind":"roughness","start_m":0.0,"length_m":length,"taper_m":5.0,
        "psd_m3":64e-6,"coherence_cutoff_per_m":0.4})
}

#[test]
fn documented_examples_build_and_survive_storage() {
    let all = examples();
    assert_eq!(all.len(), 3);
    for value in all {
        let spec: ProfileSpec = serde_json::from_value(value).unwrap();
        let text = serde_json::to_string(&spec).unwrap();
        assert_eq!(serde_json::from_str::<ProfileSpec>(&text).unwrap(), spec);
        let road = spec.build(42).unwrap();
        let stored = serde_json::to_string(road.nodes()).unwrap();
        let nodes = serde_json::from_str(&stored).unwrap();
        assert_eq!(Profile::from_nodes(road.spacing_m(), nodes).unwrap(), road);
    }
}

#[test]
fn explicit_table_reproduces_every_bit() {
    for value in examples() {
        let road = build(&value).unwrap();
        let spec = ProfileSpec::table(road.spacing_m(), road.nodes().to_vec());
        let text = serde_json::to_string(&spec).unwrap();
        assert!(text.starts_with(r#"{"kind":"table","spacing_m":"#));
        let copy: ProfileSpec = serde_json::from_str(&text).unwrap();
        // The seed is irrelevant for a finished table.
        let copy = copy.build(7).unwrap();
        for (a, b) in road.nodes().iter().zip(copy.nodes()) {
            assert_eq!(a.map(f64::to_bits), b.map(f64::to_bits));
        }
        let bits = |v: (f64, f64)| (v.0.to_bits(), v.1.to_bits());
        for i in 0..5000 {
            let x = -1.0 + (road.length_m() + 2.0) * f64::from(i) / 5000.0;
            for left in [true, false] {
                assert_eq!(bits(road.sample(x, left)), bits(copy.sample(x, left)));
            }
        }
        for speed in [10.0, 49.9, 50.1] {
            assert_eq!(
                road.validate_step(speed, 1e-3),
                copy.validate_step(speed, 1e-3)
            );
        }
    }
    let bad = json!({"kind":"table","spacing_m":0.05,"nodes":[[0,0,0,0],[0,0.1,0,0]]});
    assert!(build(&bad).unwrap_err().contains("end with zero slope"));
    let extra = json!({"kind":"table","spacing_m":0.05,"nodes":[[0,0,0,0],[0,0,0,0]],"x":1});
    assert!(build(&extra).unwrap_err().contains("unknown field"));
}

#[test]
fn slope_is_the_continuous_derivative_of_height() {
    for value in examples() {
        let road = build(&value).unwrap();
        let h = road.spacing_m();
        for left in [true, false] {
            for i in 0..road.nodes().len() {
                let x = i as f64 * h;
                let e = 1e-9 * h;
                let (before, after) = (road.sample(x - e, left), road.sample(x + e, left));
                assert!((before.0 - after.0).abs() < 1e-9, "height jump at {x}");
                assert!((before.1 - after.1).abs() < 1e-7, "slope jump at {x}");
                // Simpson's rule is exact for the quadratic slope.
                let (a, m, b) = (x + 0.1 * h, x + 0.4 * h, x + 0.7 * h);
                let area = 0.1
                    * h
                    * (road.sample(a, left).1
                        + 4.0 * road.sample(m, left).1
                        + road.sample(b, left).1);
                let rise = road.sample(b, left).0 - road.sample(a, left).0;
                assert!((area - rise).abs() < 1e-13, "at {x}: {area} {rise}");
            }
        }
    }
}

#[test]
fn ends_are_level() {
    let road = build(&synthetic(json!([
        {"kind":"smooth_step","start_m":1.0,"length_m":2.0,"heights_m":[0.1,-0.05]}
    ])))
    .unwrap();
    assert_eq!(road.length_m(), 3.0);
    for x in [-1e6, -2.8, -0.0, 0.0] {
        assert_eq!(road.sample(x, true), (0.0, 0.0));
    }
    assert_eq!(road.sample(1e9, true), (0.1, 0.0));
    assert_eq!(road.sample(3.0, false), (-0.05, 0.0));
    // A cubic step on aligned nodes is reproduced exactly.
    for i in 0..500 {
        let u = i as f64 / 500.0;
        let (z, m) = road.sample(1.0 + 2.0 * u, true);
        assert!((z - 0.1 * u * u * (3.0 - 2.0 * u)).abs() < 1e-14);
        assert!((m - 0.3 * u * (1.0 - u)).abs() < 1e-13);
    }
}

#[test]
fn waves_match_formulas_and_components_add() {
    let sine = json!({"kind":"sine","start_m":2.0,"length_m":20.0,"taper_m":4.0,
        "wavelength_m":2.0,"amplitudes_m":[0.02,0.01],"phases_deg":[0,180]});
    let chirp = json!({"kind":"chirp","start_m":2.0,"length_m":20.0,"taper_m":4.0,
        "start_wavelength_m":10.0,"end_wavelength_m":2.0,
        "amplitudes_m":[0.01,0.0],"phases_deg":[30,0]});
    let hump = json!({"kind":"trapezoid","start_m":25.0,"rise_m":1.0,"plateau_m":2.0,
        "fall_m":0.5,"heights_m":[0.08,0.0]});
    let parts = [&sine, &chirp, &hump].map(|c| build(&synthetic(json!([c]))).unwrap());
    let sum = build(&synthetic(json!([sine, chirp, hump]))).unwrap();
    for i in 0..3000 {
        let x = 0.01 * i as f64;
        for left in [true, false] {
            let total = sum.sample(x, left);
            let each = parts.each_ref().map(|p| p.sample(x, left));
            assert!((total.0 - each.iter().map(|v| v.0).sum::<f64>()).abs() < 1e-14);
            assert!((total.1 - each.iter().map(|v| v.1).sum::<f64>()).abs() < 1e-13);
        }
        if (6.0..=18.0).contains(&x) {
            let s = x - 2.0;
            let z = 0.02 * (TAU * s / 2.0).sin();
            assert!((parts[0].sample(x, true).0 - z).abs() < 1e-6);
            assert!((parts[0].sample(x, false).0 + 0.5 * z).abs() < 1e-6);
            // 0.1 to 0.5 cycles per metre over 20 m.
            let phase = TAU * (0.1 * s + 0.01 * s * s) + 30_f64.to_radians();
            assert!((parts[1].sample(x, true).0 - 0.01 * phase.sin()).abs() < 1e-6);
        }
    }
    assert!((parts[2].sample(27.0, true).0 - 0.08).abs() < 1e-15);
    assert_eq!(parts[2].sample(1e3, true), (0.0, 0.0));
}

#[test]
fn interpolation_is_fourth_order_in_height_and_third_in_slope() {
    let errors = [0.1, 0.05, 0.025].map(|h| {
        let mut value = synthetic(json!([{"kind":"sine","start_m":0,"length_m":20,"taper_m":4,
            "wavelength_m":1,"amplitudes_m":[0.01,0],"phases_deg":[0,0]}]));
        value["spacing_m"] = json!(h);
        let road = build(&value).unwrap();
        (0..5000).fold((0.0_f64, 0.0_f64), |worst, i| {
            let x = 5.0 + 0.002 * i as f64;
            let (z, m) = road.sample(x, true);
            let (s, c) = (TAU * x).sin_cos();
            (
                worst.0.max((z - 0.01 * s).abs()),
                worst.1.max((m - 0.01 * TAU * c).abs()),
            )
        })
    });
    println!("errors at 0.1, 0.05, 0.025 m: {errors:?}");
    for pair in errors.windows(2) {
        assert!(pair[0].0 / pair[1].0 > 14.0);
        assert!(pair[0].1 / pair[1].1 > 7.0);
    }
}

#[test]
fn sampled_heights_are_met_without_overshoot() {
    let rows = [0.0, 0.0, 0.01, 0.04, 0.05, 0.05, 0.02, 0.03, 0.0, 0.0];
    let heights: Vec<[f64; 2]> = rows.iter().map(|z| [*z, -0.5 * *z]).collect();
    let road = ProfileSpec::samples(0.25, heights).build(0).unwrap();
    // Secants 0.04 and 0.12 have the harmonic mean 0.06.
    assert!((road.nodes()[2][1] - 0.06).abs() < 1e-15);
    for (i, pair) in rows.windows(2).enumerate() {
        assert_eq!(road.sample(0.25 * i as f64, true).0, pair[0]);
        let (low, high) = (pair[0].min(pair[1]), pair[0].max(pair[1]));
        for j in 0..=40 {
            let x = 0.25 * (i as f64 + j as f64 / 40.0);
            let z = road.sample(x, true).0;
            assert!(z >= low - 1e-15 && z <= high + 1e-15, "{z} at {x}");
            assert!((road.sample(x, false).0 + 0.5 * z).abs() < 1e-15);
        }
    }
}

#[test]
fn roughness_depends_only_on_the_seed() {
    let spec: ProfileSpec = serde_json::from_value(synthetic(json!([roughness(100.0)]))).unwrap();
    let road = spec.build(1).unwrap();
    assert_eq!(spec.build(1).unwrap(), road);
    assert_ne!(spec.build(2).unwrap(), road);
    // Neighbouring components and their order do not change the random part.
    let step = json!({"kind":"smooth_step","start_m":0,"length_m":1,"heights_m":[0,0]});
    let more = synthetic(json!([step, roughness(100.0)]));
    let more: ProfileSpec = serde_json::from_value(more).unwrap();
    assert_eq!(more.build(1).unwrap(), road);
    // A shifted start moves the same road.
    let mut moved = roughness(100.0);
    moved["start_m"] = json!(10.02);
    let moved: ProfileSpec = serde_json::from_value(synthetic(json!([moved]))).unwrap();
    let moved = moved.build(1).unwrap();
    for i in 0..1000 {
        let x = 0.1 * i as f64;
        assert!((moved.sample(x + 10.02, true).0 - road.sample(x, true).0).abs() < 2e-5);
    }
}

/// Averaged, Hann-weighted spectra of the finished road, as for a survey.
#[test]
fn finished_road_has_the_requested_spectra() {
    let road = build(&synthetic(json!([roughness(400.0)]))).unwrap();
    let (step, count) = (0.05, 2000); // 100 m records with half overlap
    let mut sums = vec![[0.0; 3]; 284];
    let mut records = 0.0;
    for r in 0..6 {
        let from = 10.0 + 50.0 * f64::from(r);
        let data: Vec<[f64; 2]> = (0..count)
            .map(|j| {
                let hann = 0.5 - 0.5 * (TAU * j as f64 / count as f64).cos();
                let x = from + j as f64 * step;
                [
                    road.sample(x, true).0 * hann,
                    road.sample(x, false).0 * hann,
                ]
            })
            .collect();
        records += 1.0;
        for (k, sum) in sums.iter_mut().enumerate().skip(4) {
            let mut c = [0.0; 4];
            for (j, v) in data.iter().enumerate() {
                let (sin, cos) = (TAU * ((j * k) % count) as f64 / count as f64).sin_cos();
                c[0] += v[0] * cos;
                c[1] -= v[0] * sin;
                c[2] += v[1] * cos;
                c[3] -= v[1] * sin;
            }
            sum[0] += c[0] * c[0] + c[1] * c[1];
            sum[1] += c[2] * c[2] + c[3] * c[3];
            sum[2] += c[0] * c[2] + c[1] * c[3];
        }
    }
    // One-sided density; the mean square of the Hann weights is 3/8.
    let scale = 2.0 * step / (count as f64 * 0.375 * records);
    for low in [8, 16, 32, 64, 128] {
        let band = low..(2 * low).min(280);
        let (mut left, mut right, mut cross, mut wanted) = (0.0, 0.0, 0.0, 0.0);
        let size = band.len() as f64;
        for k in band {
            let n = k as f64 / 100.0;
            // Dividing by the target gives every line the same weight.
            let target = 64e-6 * (n / 0.1_f64).powi(-2);
            left += sums[k][0] * scale / target / size;
            right += sums[k][1] * scale / target / size;
            cross += sums[k][2] * scale / target / size;
            wanted += (-n / 0.4_f64).exp() / size;
        }
        println!(
            "from {:.2} 1/m: {left:.3} {right:.3} {cross:.3} ({wanted:.3})",
            low as f64 / 100.0
        );
        assert!((left - 1.0).abs() < 0.25 && (right - 1.0).abs() < 0.25);
        assert!((cross - wanted).abs() < 0.25);
    }
}

#[test]
fn strict_input_and_limits() {
    let base = json!({"kind":"sine","start_m":0.0,"length_m":20.0,"taper_m":2.0,
        "wavelength_m":2.0,"amplitudes_m":[0.01,0.01],"phases_deg":[0.0,0.0]});
    assert!(build(&synthetic(json!([base]))).is_ok());
    for (key, bad) in [
        ("start_m", json!(-1.0)),
        ("length_m", json!(0.1)),
        ("taper_m", json!(10.1)),
        ("taper_m", json!(0.1)),
        ("wavelength_m", json!(0.2)),
        ("amplitudes_m", json!([0.01, 2.0])),
    ] {
        let mut value = base.clone();
        value[key] = bad;
        let error = build(&synthetic(json!([value]))).unwrap_err();
        assert!(error.starts_with(&format!("components/0/{key}")), "{error}");
    }
    let mut unknown = base.clone();
    unknown["wavelenght_m"] = json!(3.0);
    let mut extra = synthetic(json!([base]));
    extra["seed"] = json!(3);
    let mut steep = base.clone();
    steep["amplitudes_m"] = json!([0.2, 0.0]);
    let mut high = base.clone();
    high["wavelength_m"] = json!(20.0);
    high["amplitudes_m"] = json!([0.0, 0.5]);
    let mut short = roughness(50.0);
    short["max_per_m"] = json!(1.0);
    for (value, reason) in [
        (synthetic(json!([unknown])), "unknown field"),
        (extra, "unknown field"),
        (
            synthetic(json!([{"kind":"raised_cosine"}])),
            "unknown variant",
        ),
        (synthetic(json!([])), "components must"),
        (synthetic(json!([steep])), "left road is too steep"),
        (synthetic(json!([high])), "right road height"),
        (synthetic(json!([short])), "components/0/length_m"),
        (
            synthetic(json!([roughness(100.0), roughness(100.0)])),
            "at most one",
        ),
        (synthetic(json!([roughness(5000.0)])), "spacing_m gives"),
        (
            json!({"kind":"samples","spacing_m":0.1,"heights_m":[[0,0]]}),
            "heights_m must",
        ),
        (
            json!({"kind":"samples","spacing_m":0.1,"heights_m":[[0,0.01],[0,0]]}),
            "heights_m/0",
        ),
        (
            json!({"kind":"samples","spacing_m":0,"heights_m":[[0,0],[0,0]]}),
            "spacing_m must",
        ),
    ] {
        let error = build(&value).unwrap_err();
        assert!(error.contains(reason), "{reason}: {error}");
    }
    let nan = ProfileSpec::samples(0.1, vec![[0.0; 2], [f64::NAN, 0.0]]);
    assert!(nan.build(0).unwrap_err().starts_with("heights_m/1"));
}

#[test]
fn stored_nodes_are_checked_between_nodes_too() {
    let flat = [0.0; 4];
    let ok = |nodes: &[[f64; 4]]| Profile::from_nodes(1.0, nodes.to_vec());
    assert!(ok(&[flat, flat]).is_ok());
    assert!(ok(&[flat]).is_err());
    assert!(Profile::from_nodes(1.0, vec![flat; MAX_NODES + 1]).is_err());
    assert!(ok(&[[0.0, 0.1, 0.0, 0.0], flat]).is_err());
    assert!(ok(&[flat, [0.1, 0.1, 0.0, 0.0]]).is_err());
    assert!(ok(&[flat, [f64::INFINITY, 0.0, 0.0, 0.0], flat]).is_err());
    // Finite inputs can still overflow the coefficients in a cubic.
    let error = ok(&[flat, [0.0, 0.0, -f64::MAX, 0.0], flat]).unwrap_err();
    assert!(error.contains("right road height") && error.contains("node 1"));
    let error = ok(&[flat, [0.0, f64::MAX, 0.0, 0.0], flat]).unwrap_err();
    assert!(error.contains("left road is too steep") && error.contains("node 1"));
    // Each node is within limits, the curve between them is not.
    let up = [0.25, 0.45, 0.0, 0.0];
    let down = [0.25, -0.45, 0.0, 0.0];
    let error = ok(&[flat, up, down, flat]).unwrap_err();
    assert!(error.contains("height reaches 0.3625"), "{error}");
    let error = Profile::from_nodes(0.4, vec![flat, [0.0, 0.0, -0.2, 0.0]]).unwrap_err();
    assert!(error.contains("slope 0.7500"), "{error}");
}

#[test]
fn steps_must_resolve_the_table() {
    let road = ProfileSpec::samples(0.05, vec![[0.0; 2]; 3])
        .build(0)
        .unwrap();
    assert!(road.validate_step(0.0, 1e-3).is_ok());
    assert!(road.validate_step(50.0, 1e-3).is_ok());
    assert!(road.validate_step(-50.1, 1e-3).is_err());
    for (speed, dt) in [(f64::NAN, 1e-3), (1.0, f64::NAN), (1.0, 0.0)] {
        assert!(road.validate_step(speed, dt).is_err());
    }
}

/// Run in release mode with `--ignored --nocapture`.
#[test]
#[ignore = "timing probe"]
fn longest_roughness_build_time() {
    let spec: ProfileSpec = serde_json::from_value(synthetic(json!([roughness(3276.75)]))).unwrap();
    let start = std::time::Instant::now();
    let road = spec.build(42).unwrap();
    println!("{} nodes in {:?}", road.nodes().len(), start.elapsed());
    assert_eq!(road.nodes().len(), MAX_NODES);
}

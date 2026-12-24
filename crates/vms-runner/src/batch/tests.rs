//! The order of the cases and the axes that are refused.
use super::*;
const FULL: &[u8] = include_bytes!("../../../../examples/full/bump.json");
const Q: &[u8] = include_bytes!("../../../../examples/quarter/bump.json");
fn axes(rows: &[&str]) -> Vec<Axis> {
    rows.iter().map(|s| Axis::parse(s).unwrap()).collect()
}
#[test]
fn cartesian_grid_preserves_order() {
    let g = Grid::build(
        FULL,
        axes(&["/speed_kmh=20:40:3", "/vehicle/damper_n_s_per_m=1400,1800"]),
        6,
    )
    .unwrap();
    assert_eq!(g.batch.count(), 6);
    assert_eq!(g.input_at(2).unwrap()["speed_kmh"], 30.);
    assert_eq!(g.input_at(3).unwrap()["vehicle"]["damper_n_s_per_m"], 1800.);
    assert_eq!(g.input_at(5).unwrap()["speed_kmh"], 40.);
    assert!(g.input_at(6).is_err());
}
#[test]
fn quarter_cars_are_computed_with_the_values_of_their_axes() {
    let axes = axes(&["/road/speed_kmh=25,35", "/vehicle/damper_n_s_m=1400,1800"]);
    let grid = Grid::build(Q, axes, 4).unwrap();
    assert_eq!((grid.batch.step_us, grid.batch.steps), (1000, 2400));
    let Cases::Quarter(rows) = &grid.batch.cases else {
        panic!("quarter cars expected")
    };
    assert_eq!(rows.len(), 4);
    for (index, row) in rows.iter().enumerate() {
        let quarter::Case {
            params,
            speed_kmh,
            front_distance_m,
            height_m,
            length_m,
        } = *row;
        let expected = vms_engine::Params {
            sprung_mass_kg: 300.,
            unsprung_mass_kg: 40.,
            spring_n_m: 20_000.,
            damper_n_s_m: [1400., 1800.][index % 2],
            tire_n_m: 200_000.,
        };
        assert_eq!(params, expected, "case {index}");
        assert_eq!(speed_kmh, [25., 35.][index / 2], "case {index}");
        assert_eq!((front_distance_m, height_m, length_m), (5., 0.02, 1.5));
    }
}
#[test]
fn nonlinear_damping_scale_resolves_all_eight_slopes_and_no_other_fields() {
    let source = include_bytes!("../../../../examples/full/driving.json");
    let baseline = full::parse(source).unwrap();
    let grid = Grid::build(
        source,
        axes(&["/speed_kmh=24,32", "/vehicle/damping_scale=0.8,1,1.2"]),
        6,
    )
    .unwrap();
    let Cases::Full(rows) = &grid.batch.cases else {
        panic!("full cars expected")
    };
    for index in 0..6 {
        let value = grid.input_at(index).unwrap();
        assert!(value.pointer(DAMPING_SCALE).is_none());
        let scale = [0.8, 1., 1.2][index % 3];
        let mut expected = baseline.clone();
        expected.input.speed_kmh = [24., 32.][index / 3];
        for suspension in expected.params.suspension.as_mut().unwrap() {
            suspension.compression_low_n_s_per_m *= scale;
            suspension.compression_high_n_s_per_m *= scale;
            suspension.rebound_low_n_s_per_m *= scale;
            suspension.rebound_high_n_s_per_m *= scale;
        }
        assert_eq!(full::parse(value.to_string().as_bytes()).unwrap(), expected);
        // `input_at` starts from the input every time, the computed rows share one document.
        assert_eq!(rows[index], (expected.params, expected.input), "{index}");
    }
    let bad = "/vehicle/damping_scale=1,1.1";
    for bytes in [FULL, Q] {
        assert!(Grid::build(bytes, axes(&[bad]), 2).is_err());
    }
    assert!(
        Grid::build(
            source,
            axes(&[bad, "/vehicle/suspension/0/rebound_low_n_s_per_m=1,5"]),
            4
        )
        .is_err()
    );
    assert!(Grid::build(source, axes(&["/vehicle/damping_scale=-0.2,1"]), 2).is_err());
}
#[test]
fn a_measured_road_is_refused_by_its_kind() {
    let replay = include_bytes!("../../../../examples/quarter/replay.json");
    let damper = axes(&["/vehicle/damper_n_s_m=1000,1500"]);
    let error = Grid::build(replay, damper, 2).err().unwrap();
    assert_eq!(error.path.unwrap(), "/road");
    assert_eq!(error.message, "sweeps require raised_cosine");
}
#[test]
fn reject_malformed_stale_or_oversize_grid() {
    for a in [
        "/speed_kmh=NaN",
        "/speed_kmh=0:1:1",
        "/foo=1,",
        "/foo=0:1:70000",
        "bad",
    ] {
        assert!(Axis::parse(a).is_err(), "{a}");
    }
    for a in [
        "/model/id=1",
        "/solver/step_us=0",
        "/speed_kmh=5,900",
        "/vehicle/invalid=42",
    ] {
        assert!(Grid::build(FULL, axes(&[a]), 16).is_err(), "{a}");
    }
    assert!(Grid::build(FULL, axes(&["/speed_kmh=10", "/speed_kmh=15"]), 2).is_err());
    assert!(Grid::build(FULL, axes(&["/speed_kmh=10:20:3"]), 2).is_err());
}

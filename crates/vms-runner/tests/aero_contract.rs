use serde_json::{Value, json};
use vms_runner::full::{self, Case, parse};
use vms_vehicle::{catalog::VehicleKind, idx};

const INPUT: &[u8] = include_bytes!("../../../examples/full/aero.json");

fn decode(v: &Value) -> vms_runner::Result<Case> {
    parse(v.to_string().as_bytes())
}

#[test]
fn suv_with_drag_keeps_the_program_and_all_edited_values() {
    let case = parse(INPUT).unwrap();
    assert_eq!(case.model(), full::AERO);
    let aero = VehicleKind::Suv.aero();
    assert_eq!(case.params.aero, Some(aero));
    assert_eq!(
        case.describe()["aero"]["factor_kg_per_m"],
        aero.factor_kg_per_m()
    );
    assert_eq!(case.step_us, 1000);
    assert_eq!(case.ticks(), 5000);
    let mut base = case.clone();
    base.params.aero = None;
    assert_eq!(base.model(), full::DRIVING);
    assert!(base.describe().get("aero").is_none());
    assert!(base.to_json()["vehicle"].get("aero").is_none());
    let with_drag = full::preview(&case).unwrap();
    let reference = full::preview(&base).unwrap();
    assert_eq!(with_drag.len(), 5001);
    assert!(with_drag[5000].state[idx::VX] < reference[5000].state[idx::VX]);
    let mut edited = case.clone();
    edited.params.aero.as_mut().unwrap().cd = 0.0;
    assert_ne!(edited.hash(), case.hash());
    assert_ne!(edited.hash(), base.hash());
    assert_eq!(decode(&edited.to_json()).unwrap(), edited);
    assert_eq!(edited.model(), full::AERO);
    for (a, b) in full::preview(&edited).unwrap().iter().zip(reference) {
        assert_eq!(a.state, b.state);
    }
}

#[test]
fn aero_requires_named_fields_strict_ranges_and_exact_model() {
    let mut sparse = Case::default().to_json();
    sparse["model"]["version"] = json!("1.3.0");
    sparse["vehicle"] = json!({"preset":"sedan-demo@1.0.0"});
    assert!(decode(&sparse).is_err());
    let values = json!(VehicleKind::Sedan.aero());
    sparse["vehicle"]["aero"] = values.clone();
    assert_eq!(decode(&sparse).unwrap().model(), full::AERO);
    for base in [sparse, parse(INPUT).unwrap().to_json()] {
        for version in ["1.0.0", "1.1.0", "1.2.0", "1.3.1"] {
            let mut wrong = base.clone();
            wrong["model"]["version"] = json!(version);
            assert!(decode(&wrong).is_err());
        }
        for bad in [
            Value::Null,
            json!([0.3, 2.2, 1.225]),
            json!({}),
            json!({"cd":0.3,"front_area_m2":2.2,"density_kg_m3":1.225,"extra":1}),
        ] {
            let mut wrong = base.clone();
            wrong["vehicle"]["aero"] = bad;
            assert!(decode(&wrong).is_err());
        }
        for (key, lo, hi) in [
            ("cd", 0., 2.),
            ("front_area_m2", 0.1, 10.),
            ("density_kg_m3", 0.1, 2.),
        ] {
            let mut edited = base.clone();
            edited["vehicle"]["aero"]
                .as_object_mut()
                .unwrap()
                .remove(key)
                .unwrap();
            assert!(decode(&edited).is_err());
            for x in [lo, hi] {
                edited["vehicle"]["aero"][key] = json!(x);
                decode(&edited).unwrap();
            }
            for x in [lo - 0.01, hi + 0.01] {
                edited["vehicle"]["aero"][key] = json!(x);
                assert_eq!(
                    decode(&edited).unwrap_err().path.unwrap(),
                    format!("/vehicle/aero/{key}")
                );
            }
        }
    }
}

#[cfg(feature = "batch")]
#[test]
fn grid_uses_explicit_drag_parameters_without_inserting_defaults() {
    use vms_runner::batch::{Axis, Grid};
    let axis = Axis::parse("/vehicle/aero/cd=0,0.25,0.5").unwrap();
    let grid = Grid::build(INPUT, vec![axis.clone()], 3).unwrap();
    assert_eq!(grid.model, full::AERO);
    let vms_compute::Cases::Full(rows) = &grid.batch.cases else {
        panic!("full vehicle grid expected")
    };
    for (i, x) in axis.values.iter().enumerate() {
        let case = decode(&grid.input_at(i).unwrap()).unwrap();
        assert_eq!(case.params.aero.unwrap().cd, *x);
        assert_eq!(rows[i], (case.params, case.input));
    }
    assert!(
        Grid::build(
            INPUT,
            vec![Axis::parse("/vehicle/aero/cd=0,2.01").unwrap()],
            2
        )
        .is_err()
    );
    let legacy = include_bytes!("../../../examples/full/driving.json");
    assert!(Grid::build(legacy, vec![axis], 3).is_err());
}

//! An error names the field that has to be corrected, as a JSON Pointer.
use serde_json::{Value, json};
use vms_runner::full;

/// The error for an example from examples/full after one change.
fn error(name: &str, pointer: &str, value: Value) -> (String, String) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/full");
    let text = std::fs::read(format!("{root}/{name}.json")).unwrap();
    let mut case: Value = serde_json::from_slice(&text).unwrap();
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    match case.pointer_mut(parent).unwrap() {
        Value::Array(list) => list[key.parse::<usize>().unwrap()] = value,
        object => object[key] = value,
    }
    let error = full::parse(case.to_string().as_bytes()).unwrap_err();
    assert_eq!((error.code, error.exit), ("INVALID_INPUT", 2), "{pointer}");
    (error.path.unwrap(), error.message)
}

#[test]
fn a_value_outside_its_range() {
    let tire = "/vehicle/tire/0/stiffness_y";
    let spring = "/vehicle/suspension/1/spring_n_per_m";
    let carcass = "/vehicle/tire/1/carcass_y_n_per_m";
    for (name, field, value, path, message) in [
        ("bump", "/vehicle/mu", 9., "/vehicle/mu", "mu must be"),
        (
            "bump",
            "/speed_kmh",
            900.,
            "/speed_kmh",
            "speed_kmh must be",
        ),
        (
            "advanced",
            tire,
            500.,
            tire,
            "front tire stiffness_y must be",
        ),
        (
            "advanced",
            spring,
            1.,
            spring,
            "rear suspension spring_n_per_m must be",
        ),
        (
            "advanced",
            carcass,
            1.,
            carcass,
            "rear tire carcass_y_n_per_m must be",
        ),
        // No single field is wrong here.
        (
            "advanced",
            carcass,
            1e4,
            "/vehicle/tire/1",
            "rear tire carcass is too soft",
        ),
        ("bump", "/road/length_m", 0.2, "/", "the bump is too steep"),
    ] {
        let found = error(name, field, json!(value));
        assert_eq!(found.0, path, "{}", found.1);
        assert!(found.1.starts_with(message), "{}", found.1);
    }
}

#[test]
fn a_value_of_the_wrong_type_in_a_list() {
    let grip = "/controls/program/grip";
    let found = error("driving", grip, json!([1, "x"]));
    assert_eq!(found.0, "/controls/program/grip/1", "{}", found.1);
}

#[test]
fn a_name_with_a_dot_or_slash_stays_one_name() {
    let found = error("bump", "/controls", json!({"a.b/c~d": 1}));
    assert_eq!(found.0, "/controls/a.b~1c~0d", "{}", found.1);
}

#[test]
fn a_mistake_in_the_road() {
    for (name, field, value, path, message) in [
        (
            "bump",
            "/road/typo",
            json!(1),
            "/road",
            "unknown field `typo`",
        ),
        (
            "bump",
            "/road/track",
            json!("mid"),
            "/road",
            "unknown variant `mid`",
        ),
        (
            "bump",
            "/road",
            json!({"kind":"raised_cosine"}),
            "/road",
            "missing field",
        ),
        ("bump", "/road", json!({}), "/road", "missing field `kind`"),
        (
            "bump",
            "/road",
            json!(7),
            "/road",
            "invalid type: integer `7`",
        ),
        (
            "advanced",
            "/road/typo",
            json!(1),
            "/road",
            "unknown field `typo`",
        ),
        (
            "advanced",
            "/road/kind",
            json!("sine"),
            "/road/kind",
            "expected raised_cosine, synthetic, samples or table",
        ),
        (
            "advanced",
            "/road/kind",
            json!(7),
            "/road/kind",
            "invalid type: integer `7`",
        ),
    ] {
        let found = error(name, field, value);
        assert_eq!(found.0, path, "{}", found.1);
        assert!(found.1.starts_with(message), "{}", found.1);
    }
}

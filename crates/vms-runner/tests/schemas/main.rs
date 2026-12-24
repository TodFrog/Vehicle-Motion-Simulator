//! Files that have to follow the tables of the code: the schemas of the
//! requests, their examples and the list of shipped files.
mod inputs;
mod rules;

use rules::Schema;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::{fmt::Debug, fs, path::Path};
use vms_runner::full::{self, Case, models, scenarios};
use vms_vehicle::catalog::{Design, Variant};
use vms_vehicle::{Method, Params, Road, VehicleKind};

fn read(path: &str) -> String {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    fs::read_to_string(root.join(path)).unwrap()
}

/// Texts in double quotes.
fn quoted(text: &str) -> Vec<&str> {
    text.split('"').skip(1).step_by(2).collect()
}

/// Every version of the model needs a schema and an example, and the package
/// has a list of its own.
#[test]
fn every_version_ships_its_schema_and_an_example() {
    let script = read("tools/package_windows.py");
    let (_, list) = script.split_once("EXAMPLES = {").unwrap();
    let (_, list) = list.split_once("\"full\": (").unwrap();
    let shipped = quoted(list.split_once(')').unwrap().0);
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/full");
    let (mut schemas, mut versions) = (vec![], vec![]);
    for file in fs::read_dir(folder).unwrap() {
        let name = file.unwrap().file_name().into_string().unwrap();
        assert!(shipped.contains(&name.as_str()), "{name} is not shipped");
        let text = read(&format!("examples/full/{name}"));
        if name.ends_with(".schema.json") {
            schemas.push(text);
        } else if name.ends_with(".json") {
            let example: Value = serde_json::from_str(&text).unwrap();
            versions.push(example["model"]["version"].as_str().unwrap().to_owned());
        }
    }
    for model in &models::ALL {
        assert!(schemas.iter().any(|s| s == model.schema), "{}", model.name);
        let example = versions.iter().any(|v| v == model.version());
        assert!(example, "no example for {}", model.name);
    }
}

fn schema_of(case: &Value) -> Schema {
    let version = case["model"]["version"].as_str().unwrap();
    let mut models = models::ALL.iter();
    let model = models.find(|model| model.version() == version).unwrap();
    Schema(serde_json::from_str(model.schema).unwrap())
}

#[test]
fn the_schemas_accept_every_scenario() {
    let mut cars: Vec<_> = VehicleKind::ALL.map(Design::standard).into();
    cars.extend(Variant::ALL.map(Design::reference));
    for design in cars {
        let mut case = Case {
            params: design.params(),
            ..Case::default()
        };
        for scenario in scenarios::ALL {
            case.input.speed_kmh = scenario.speed_kmh;
            case.duration_us = scenario.duration_us;
            let case = scenarios::apply(scenario, &case).unwrap().to_json();
            assert!(schema_of(&case).accepts(&case), "{}: {case}", scenario.id);
        }
    }
}

/// `vms schema request` must describe what the program accepts: the fields,
/// which of them may be left out, the names and the ranges.
#[test]
fn the_schemas_say_the_same_as_the_code() {
    let mut all = Comparison::default();
    for case in inputs::cases() {
        all.check(&schema_of(&case), full_car, &case);
    }
    for (names, used) in &all.names {
        let missing = names.iter().filter(|name| !used.contains(*name));
        let missing = missing.map(|name| format!("no case uses {name} of {names:?}"));
        all.problems.extend(missing);
    }
    let problems: Vec<_> = all.problems.into_iter().collect();
    assert!(problems.is_empty(), "{}", problems.join("\n"));

    // What a schema cannot say, because it depends on a second value or on the
    // steps of the solver. Every line was compared with the code by hand.
    // The usual shortest wave needs a longer stretch of road than these have.
    let coupled = places(&["/road/components without min_per_m"]);
    assert_eq!(all.coupled, coupled);
    // Names of versions and presets, choices that depend on each other, and
    // the steps, which have a test of their own.
    let unnamed = places(&[
        "/case_id",
        "/compute/backend",
        "/compute/precision",
        "/model/id",
        "/model/version",
        "/road/heights_m",
        "/road/kind",
        "/road/nodes",
        "/schema_version",
        "/solver/duration_us",
        "/solver/step_us",
        "/vehicle/preset",
    ]);
    assert_eq!(all.unnamed, unnamed);
    // A pedal replaces the waves of the torques, and a taper fits into its wave.
    let narrower = places(&[
        "/controls/program/brake_wave/cycles with a pedal",
        "/controls/program/drive_wave/cycles with a pedal",
        "/controls/program/steer_wave/taper_s",
    ]);
    assert_eq!(all.narrower, narrower);
    // The length of a component limits its waves and ends.
    let wider = places(&["/road/components/min_per_m", "/road/components/taper_m"]);
    assert_eq!(all.wider, wider);
}

#[test]
fn the_steps_have_the_same_limits_in_schema_and_code() {
    let steps = [
        (1, 1, true),
        (1000, 40_000_000, true),
        (0, 1000, false),
        (1001, 1001, false),
        (1000, 0, false),
        (1000, 40_001_000, false),
    ];
    for (step_us, duration_us, valid) in steps {
        let mut case = Case::default().to_json();
        case["solver"]["step_us"] = json!(step_us);
        case["solver"]["duration_us"] = json!(duration_us);
        let limits = (schema_of(&case).accepts(&case), full_car(&case).is_ok());
        assert_eq!(limits, (valid, valid), "{step_us} {duration_us}");
    }
}

/// The quarter car checks its numbers by what they lead to, so its schema only
/// gives their signs.
#[test]
fn the_schema_of_the_quarter_car_says_the_same_as_the_code() {
    let schema = Schema(serde_json::from_str(vms_runner::SCHEMA).unwrap());
    let quarter = |case: &Value| vms_runner::plan(case.to_string().as_bytes(), None).map(drop);
    let mut case: Value = serde_json::from_str(&read("examples/quarter/bump.json")).unwrap();
    let mut all = Comparison::default();
    for (backend, precision) in [("cpu", "f64"), ("auto", "auto")] {
        case["compute"] = json!({ "backend": backend, "precision": precision });
        all.check(&schema, quarter, &case);
    }
    assert_eq!(all.problems, places(&[]));
    let coupled = places(&[
        "/road/front_distance_m too large",
        "/road/speed_kmh too large",
        "/vehicle/damper_n_s_m too large",
        "/vehicle/spring_n_m too large",
        "/vehicle/tire_n_m too large",
    ]);
    assert_eq!(all.coupled, coupled);
}

fn places(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|place| place.to_string()).collect()
}

fn full_car(case: &Value) -> vms_runner::Result<()> {
    full::parse(case.to_string().as_bytes()).map(drop)
}

type Read = fn(&Value) -> vms_runner::Result<()>;

/// Changes valid cases in every place and asks schema and code about them.
#[derive(Default)]
struct Comparison {
    problems: BTreeSet<String>,
    /// Places that were compared, with version and value.
    done: BTreeSet<[String; 3]>,
    /// The names of each kind of choice, and those that an accepted case uses.
    names: BTreeMap<Vec<String>, BTreeSet<String>>,
    /// Changes that only the code refuses.
    coupled: BTreeSet<String>,
    /// Texts and numbers that the code refuses without a list of names or a
    /// range.
    unnamed: BTreeSet<String>,
    /// Numbers with another range in the schema than in the code.
    narrower: BTreeSet<String>,
    wider: BTreeSet<String>,
}

impl Comparison {
    fn check(&mut self, schema: &Schema, read: Read, case: &Value) {
        read(case).unwrap();
        assert!(schema.accepts(case), "the schema refuses {case}");
        let mut all = vec![String::new()];
        find_places(case, "", &mut all);
        for at in &all {
            let value = case.pointer(at).unwrap();
            let version = case["model"]["version"].to_string();
            if !self.done.insert([version, at.clone(), value.to_string()]) {
                continue;
            }
            let mut agree = |value: Value, change: &str| {
                self.agree(schema, read, &with(case, at, value), &field(at), change);
            };
            agree(Value::Null, "as null");
            match value {
                Value::Object(fields) => {
                    let mut more = fields.clone();
                    more.insert("unknown".into(), json!(1));
                    let more = Value::from(more);
                    agree(more.clone(), "with an unknown field");
                    for name in fields.keys() {
                        let mut fewer = fields.clone();
                        fewer.remove(name);
                        agree(fewer.into(), &format!("without {name}"));
                    }
                    let used = fields.keys().cloned();
                    self.fields(read, &with(case, at, more), &field(at), used);
                }
                Value::Array(items) => agree(json!(items[1..]), "one shorter"),
                Value::String(text) => self.text(schema, read, case, at, text),
                Value::Number(_) => self.number(schema, read, case, at),
                _ => {}
            }
        }
    }

    fn agree(&mut self, schema: &Schema, read: Read, case: &Value, place: &str, change: &str) {
        match (schema.accepts(case), read(case)) {
            (true, Err(_)) => {
                self.coupled.insert(format!("{place} {change}"));
            }
            (false, Ok(())) => {
                let version = &case["model"]["version"];
                let problem = format!("the schema {version} refuses {place} {change}");
                self.problems.insert(problem);
            }
            _ => {}
        }
    }

    /// The error for an unknown field lists the known ones. All of them have to
    /// be in some case, also those that may be left out.
    fn fields(
        &mut self,
        read: Read,
        case: &Value,
        place: &str,
        used: impl Iterator<Item = String>,
    ) {
        let mut known = listed(&read(case).unwrap_err().message);
        if known.is_empty() {
            // The request keeps these next to a field of its own.
            known = match place {
                "/vehicle" => fields_of::<Params>(),
                "/road" => fields_of::<Road>(),
                _ => panic!("{place}: the error lists no fields"),
            };
        }
        self.names.entry(known).or_default().extend(used);
    }

    /// The error for a wrong name lists the right ones.
    fn text(&mut self, schema: &Schema, read: Read, case: &Value, at: &str, text: &str) {
        let next = with(case, at, json!("?"));
        let error = read(&next).unwrap_err();
        assert!(!schema.accepts(&next), "{at} is any text in the schema");
        let names = if at == "/solver/method" {
            Method::ALL.map(|method| method.id().into()).into()
        } else {
            listed(&error.message)
        };
        if names.is_empty() {
            self.unnamed.insert(field(at));
        }
        let used = self.names.entry(names.clone()).or_default();
        used.insert(text.into());
        for name in names {
            let next = with(case, at, json!(name));
            if read(&next).is_ok() {
                if !schema.accepts(&next) {
                    let problem = format!("the schema does not know {} {name}", field(at));
                    self.problems.insert(problem);
                }
                used.insert(name);
            }
        }
    }

    /// The error for a number that is far too large gives its range.
    fn number(&mut self, schema: &Schema, read: Read, case: &Value, at: &str) {
        let whole = !case.pointer(at).unwrap().is_f64();
        let next = |x: f64| with(case, at, if whole { json!(x as i64) } else { json!(x) });
        let Err(error) = read(&next(1e300)) else {
            assert!(schema.accepts(&next(1e300)), "{at} has a limit");
            return;
        };
        let mut place = field(at);
        let Some([low, high]) = range(&error.message, at) else {
            self.agree(schema, read, &next(1e300), &place, "too large");
            self.unnamed.insert(place);
            return;
        };
        if case["controls"]["program"]["pedal"].as_f64() > Some(0.) {
            place += " with a pedal";
        }
        for x in [low, high].map(next) {
            if !schema.accepts(&x) {
                if read(&x).is_ok() {
                    let problem = format!("{place}: the code takes {low} to {high}");
                    self.problems.insert(problem);
                }
                self.narrower.insert(place.clone());
            }
        }
        let margin = if whole {
            1.
        } else {
            1e-6 * (high - low).max(1.)
        };
        if schema.accepts(&next(low - margin)) || schema.accepts(&next(high + margin)) {
            self.wider.insert(place);
        }
    }
}

/// Every place in `value`, as a JSON Pointer.
fn find_places(value: &Value, at: &str, found: &mut Vec<String>) {
    let mut add = |name: &str, child: &Value| {
        let next = format!("{at}/{name}");
        find_places(child, &next, found);
        found.push(next);
    };
    match value {
        Value::Object(fields) => fields.iter().for_each(|(name, child)| add(name, child)),
        Value::Array(items) => {
            let items = items.iter().enumerate();
            items.for_each(|(i, child)| add(&i.to_string(), child));
        }
        _ => {}
    }
}

/// A place without the numbers of its list entries.
fn field(at: &str) -> String {
    let names = at.split('/').filter(|name| name.parse::<usize>().is_err());
    names.collect::<Vec<_>>().join("/")
}

fn with(case: &Value, at: &str, value: Value) -> Value {
    let mut case = case.clone();
    *case.pointer_mut(at).unwrap() = value;
    case
}

fn fields_of<T: DeserializeOwned + Debug>() -> Vec<String> {
    let error = serde_json::from_value::<T>(json!({ "unknown": 1 })).unwrap_err();
    listed(&error.to_string())
}

/// The names in a message "... expected one of `a`, `b`".
fn listed(message: &str) -> Vec<String> {
    let (_, names) = message.split_once("expected").unwrap_or_default();
    let names = names.split('`').skip(1).step_by(2);
    names.map(String::from).collect()
}

/// The range in a message "... name must be between low and high, got ...".
fn range(message: &str, at: &str) -> Option<[f64; 2]> {
    let (name, limits) = message.split_once(" must be between ")?;
    assert!(
        at.ends_with(name.split(' ').next_back()?),
        "{at}: {message}"
    );
    let (low, high) = limits.split_once(", got ")?.0.split_once(" and ")?;
    Some([low.parse().unwrap(), high.parse().unwrap()])
}

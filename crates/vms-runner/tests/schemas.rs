//! Files that have to follow the tables of the code.
use serde_json::Value;
use std::{fs, path::Path};
use vms_runner::full::models;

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

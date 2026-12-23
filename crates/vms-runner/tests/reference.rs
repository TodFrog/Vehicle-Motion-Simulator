//! Hashes and texts that must stay the same, or runs and requests stored by an
//! earlier version stop matching. The values come from the released 0.5.0
//! program, for the IONIQ 5 from 0.6.0.
//!
//! They depend on the JSON text only and hold on every machine. Resolved roads
//! use sine, whose last bit can differ between C libraries, so their checksum
//! is read from the case and not fixed here. `tools/compare_cli.py` compares
//! computed values of two builds on one machine.
use vms_runner::batch::{Axis, Grid};
use vms_runner::{APP_VERSION, digest, full, plan};

/// Name, model version, SHA-256 of the resolved input, plan hash if it has no
/// resolved road.
#[rustfmt::skip]
const CASES: [(&str, &str, &str, &str); 13] = [
    ("bump", "1.0.0", "c0b61912ab3d96271539907b70be8cb841026850e6fe8e1e641365ea471688bb", "00ead33043ae1f9aa0a80e98bc3c091753f016e1c14127f8977d17e98f078be0"),
    ("left", "1.0.0", "e18f787fba611dbb3a05d9b34469a24591ef73d95239a1b85140af499d9bce0b", "ad3a576fbf585c4486c01632d6f70b66f8a0764aca13545bd790ea866d10361a"),
    ("right", "1.0.0", "19e9e0b22d302b6e89e5969b978f01bd76c90e7f1d8b029e6df2d6e6b39163dd", "f39af7b64d9d352be2ce2dc245367d16e9e1f7851086fdc9d52c2f4d2c86adbd"),
    ("steer", "1.0.0", "4061f42107a0c2699770c0611d5a003c12c29a52074a5d720775e4b0a12f1ceb", "927b0ecf7e8fc19bc54f6435ff9ddc588a0ebaf3e855c9b6ce30e66aed2ae83d"),
    ("brake", "1.0.0", "80f0a4655b0d0938f157c22a94136e02b45166bff1200462dc2f6c32cc93587a", "1c853ba48db0facbf0a3aefe7ac0cb63e667b8529bead0d1ad165cf80f3a0785"),
    ("rig", "1.1.0", "2c53459d129e45ae6bac4d6c01a5ce176599a38d3bc254e75ebf3bc548b43cf0", "c0478f4f89cc8303bafa8559c7b5e711f17aa36d2553cc457368b8cb2d590d33"),
    ("advanced", "1.1.0", "f75f972f3797266a21d1716573395218f8b9a04a20ac66962224f7a163ac92c5", ""),
    ("lateral", "1.1.0", "2391c4c5d51c8762538b137f563d5c55f11b0e25e4d261c8d1ec2a37ec864e91", ""),
    ("contact", "1.1.0", "9c43feb3015c19e014eca83707242d3d134314d83dff7a291e04457a86ff2176", ""),
    ("rough", "1.1.0", "a7bc98ab78518625c4dbedfb2b3781d4a2ccb55e19236c321f4750afa6a21760", ""),
    ("slip", "1.1.0", "3400ba8d3da2590da41f8d81ad7fbdde2785c2af841e6c1755473fb7425b0404", ""),
    ("driving", "1.2.0", "93ef3b18a828aec55e9ee37da26e294564f7c694c820a58ab4f372ae7d34eb70", "98ed7dc0bece344c647798abf6b51d4abecc405c1e6794495b9e7c5442c076d7"),
    ("aero", "1.3.0", "670bc13306a3a210a40f761e6f1980cdc67e5311d5c070a8ebd9150fa6be5cc2", "1fafbea89fbe7923e0db7a9490a9b2be2241433b66cc840d22e58ad4d877c3b4"),
];
#[rustfmt::skip]
const IONIQ5: (&str, &str, &str, &str) =
    ("ioniq5", "1.4.0", "06db7ac3e01c104bf8b9ae92ba40606f0fbc638321e082edb184b9ca6339705b", "09ff742e3de4132d1353fa81c4dbe96f419b604e11365fa141a8934c32d1a435");

fn example(name: &str) -> Vec<u8> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    std::fs::read(format!("{root}/{name}.json")).unwrap()
}

#[test]
fn plan_hashes_of_released_versions_stay_the_same() {
    let released = CASES.map(|row| ("0.5.0", row));
    for (app, (name, version, input, hash)) in released.into_iter().chain([("0.6.0", IONIQ5)]) {
        let case = full::parse(&example(&format!("full/{name}"))).unwrap();
        let text = case.to_json().to_string();
        assert_eq!(digest(text.as_bytes()), input, "{name}: {text}");
        let model = format!("full-car-14@{version}");
        assert_eq!(case.model(), model, "{name}");
        let road = match case.describe().get("profile") {
            Some(road) => format!(r#","profile_sha256":{}"#, road["sha256"]),
            None => String::new(),
        };
        assert_eq!(hash.is_empty(), !road.is_empty(), "{name}");
        let payload =
            format!(r#"{{"app_version":"{app}","input":{text},"model":"{model}"{road}}}"#);
        assert_eq!(case.hash_for(app), digest(payload.as_bytes()), "{name}");
        if road.is_empty() {
            assert_eq!(case.hash_for(app), hash, "{name}");
        }
    }
}

/// The quarter car hashes its request in the order of the fields in the code.
#[test]
fn quarter_car_plan_hash_covers_this_text() {
    let input = concat!(
        r#"{"schema_version":"1.0","case_id":"quarter-bump","#,
        r#""model":{"id":"quarter-car-2","version":"0.1.0"},"#,
        r#""vehicle":{"sprung_mass_kg":300.0,"unsprung_mass_kg":40.0,"spring_n_m":20000.0,"#,
        r#""damper_n_s_m":1500.0,"tire_n_m":200000.0},"#,
        r#""road":{"kind":"raised_cosine","speed_kmh":30.0,"front_distance_m":5.0,"#,
        r#""length_m":1.5,"height_m":0.02},"#,
        r#""solver":{"method":"rk4","step_us":1000,"duration_us":2400000},"#,
        r#""compute":{"backend":"cpu","precision":"f64"}}"#,
    );
    let payload = format!(r#"["{APP_VERSION}","quarter-car-2@0.1.0",{input},null]"#);
    let plan = plan(&example("quarter/bump"), None).unwrap();
    assert_eq!(plan.hash(), digest(payload.as_bytes()));
}

#[test]
fn grid_hash_covers_this_text() {
    let axes = |list: &[&str]| list.iter().map(|s| Axis::parse(s).unwrap()).collect();
    let list = r#"[{"path":"/speed_kmh","values":[29.0,30.5]},{"path":"/vehicle/mu","values":[0.5,0.75,1.0]}]"#;
    for name in ["bump", "advanced"] {
        let bytes = example(&format!("full/{name}"));
        let case = full::parse(&bytes).unwrap();
        let axes = axes(&["/speed_kmh=29,30.5", "/vehicle/mu=0.5:1:3"]);
        let grid = Grid::build(&bytes, axes, 6).unwrap();
        let road = match case.describe().get("profile") {
            Some(road) => format!(",{}", road["sha256"]),
            None => String::new(),
        };
        let (model, input) = (case.model(), case.to_json());
        let payload = format!(r#"["{APP_VERSION}","{model}",{input},{list}{road}]"#);
        assert_eq!(grid.grid_hash, digest(payload.as_bytes()), "{name}");
    }
}

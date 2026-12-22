use serde_json::{Value, json};
use std::fmt::Write;
use vms_exchange::{MAX_SAMPLES, Sample, columns, normalize};

const SOURCE: &str = "Time [ms],Road [mm],Body [g],Fz [kN]\n0,0,1,-4\n1,20,-1,0\n";

fn mapping() -> Value {
    json!({
        "schema_version":1,"source_tool":"Synthetic","source_version":"1.0",
        "delimiter":"comma","skip_rows":0,"step_us":1000,
        "force_observation":"at_grid_time",
        "time":{"column":"Time [ms]","unit":"ms","reference":"simulation_start"},
        "road_z":{"column":"Road [mm]","unit":"mm","direction":"down","reference":"wheel_road_input"},
        "body_az":{"column":"Body [g]","unit":"g","direction":"up","reference":"sprung_mass_inertial"},
        "tire_fz":{"column":"Fz [kN]","unit":"kN","direction":"down","reference":"road_on_tire_total"}
    })
}

fn minimal() -> Value {
    let mut m = mapping();
    m.as_object_mut().unwrap().remove("body_az");
    m.as_object_mut().unwrap().remove("tire_fz");
    m.as_object_mut().unwrap().remove("force_observation");
    m["time"]["column"] = json!("t");
    m["road_z"]["column"] = json!("z");
    m
}

fn fail(source: &str, map: &Value, code: &str) -> String {
    let err = normalize(source.as_bytes(), map.to_string().as_bytes()).unwrap_err();
    assert_eq!(err.code(), code, "{err}");
    err.to_string()
}

#[test]
fn separators_bom_and_metadata() {
    for (delimiter, sep) in [
        ("comma", ","),
        ("tab", "\t"),
        ("semicolon", ";"),
        ("whitespace", "  \t "),
    ] {
        let mut m = mapping();
        m["skip_rows"] = json!(2);
        m["delimiter"] = json!(delimiter);
        let table = format!(
            "\u{feff}synthetic\r\n\r\n\"Time [ms]\"{sep}\"Road [mm]\"{sep}\"Body [g]\"{sep}\"Fz [kN]\"\r\n0{sep}0{sep}1{sep}-4\r\n1{sep}20{sep}-1{sep}0"
        );
        let trace = normalize(table.as_bytes(), format!("\u{feff}{m}").as_bytes()).unwrap();
        assert_eq!(trace.step_us, 1000);
        assert_eq!(trace.source_tool, "Synthetic");
        assert_eq!(trace.source_version, "1.0");
        assert_eq!(
            trace.samples,
            [
                Sample {
                    road_z_m: 0.,
                    body_az_mps2: Some(9.80665),
                    tire_fz_n: Some(4000.)
                },
                Sample {
                    road_z_m: -0.02,
                    body_az_mps2: Some(-9.80665),
                    tire_fz_n: Some(0.)
                },
            ]
        );
    }
}

#[test]
fn si_columns_any_order() {
    let mut m = mapping();
    for (field, name, unit) in [
        ("time", "a", "s"),
        ("road_z", "b", "m"),
        ("body_az", "c (m/s²)", "m/s^2"),
        ("tire_fz", "d", "N"),
    ] {
        m[field]["column"] = json!(name);
        m[field]["unit"] = json!(unit);
    }
    m["tire_fz"]["direction"] = json!("up");
    let trace = normalize(
        "b,d,c (m/s²),a\n0,500,0,0\n-0.1,250,1.2,1e-3".as_bytes(),
        m.to_string().as_bytes(),
    )
    .unwrap();
    assert_eq!(
        trace.samples[1],
        Sample {
            road_z_m: 0.1,
            body_az_mps2: Some(1.2),
            tire_fz_n: Some(250.)
        }
    );
}

#[test]
fn optional_channels_and_csv_escaping() {
    let mut m = minimal();
    m["road_z"]["column"] = json!("z, \"wheel\"");
    let trace = normalize(
        b"t,\"z, \"\"wheel\"\"\",unused\n0,0,x\n1,3,y",
        m.to_string().as_bytes(),
    )
    .unwrap();
    assert_eq!(
        trace.samples[1],
        Sample {
            road_z_m: -0.003,
            body_az_mps2: None,
            tire_fz_n: None
        }
    );
}

#[test]
fn strict_contract() {
    for (pointer, value, code) in [
        (
            "/time/reference",
            json!("first_sample"),
            "invalid_reference",
        ),
        ("/road_z/reference", json!("seat"), "invalid_reference"),
        (
            "/body_az/reference",
            json!("contact_patch"),
            "invalid_reference",
        ),
        (
            "/tire_fz/reference",
            json!("axle_total"),
            "invalid_reference",
        ),
        ("/road_z/direction", json!("negative"), "invalid_mapping"),
        ("/tire_fz/direction", json!("up"), "invalid_value"),
        ("/time/unit", json!("s"), "invalid_unit"),
        ("/road_z/unit", json!("km"), "invalid_unit"),
        ("/tire_fz/unit", json!(""), "invalid_unit"),
        ("/body_az/unit", json!("m/s"), "invalid_unit"),
        ("/body_az/column", json!("Time [ms]"), "invalid_mapping"),
        ("/time/column", json!("missing"), "invalid_header"),
        ("/schema_version", json!(2), "invalid_mapping"),
        ("/step_us", json!(0), "invalid_mapping"),
        ("/source_tool", json!("  "), "invalid_mapping"),
        ("/body_az", json!(null), "invalid_mapping"),
    ] {
        let mut m = mapping();
        *m.pointer_mut(pointer).unwrap() = value;
        fail(SOURCE, &m, code);
    }
    let mut m = mapping();
    m["time"]["offset"] = json!(0);
    fail(SOURCE, &m, "invalid_mapping");
    for key in ["direction", "unit", "reference"] {
        let mut m = mapping();
        m["road_z"].as_object_mut().unwrap().remove(key);
        assert!(fail(SOURCE, &m, "invalid_mapping").contains(key));
    }
}

#[test]
fn no_alignment_or_gap_repair() {
    for rows in [
        "",
        "0,0",
        "1,0\n2,1",
        "0,0\n0,0",
        "0,0\n-1,0",
        "0,0\n2,0",
        "0,0\n1.0000009,0\n2.0000018,0",
    ] {
        fail(&format!("t,z\n{rows}"), &minimal(), "invalid_time");
    }
    normalize(
        b"t,z\n0.0000009,0\n0.9999991,0",
        minimal().to_string().as_bytes(),
    )
    .unwrap();
}

#[test]
fn exact_nanosecond_boundaries() {
    for (unit, rows, late) in [
        ("ms", "0,0\n1.000001,0\n1.999999,0", "1.00000101"),
        ("s", "0,0\n0.001000001,0\n0.001999999,0", "0.00100000101"),
    ] {
        let mut m = minimal();
        m["time"]["unit"] = json!(unit);
        normalize(format!("t,z\n{rows}").as_bytes(), m.to_string().as_bytes()).unwrap();
        fail(&format!("t,z\n0,0\n{late},0"), &m, "invalid_time");
    }
}

#[test]
fn rejects_corrupt_text_headers_and_numbers() {
    let m = minimal();
    for source in [
        b"t,z\n0,\0".as_slice(),
        b"\xff\xfe",
        b"\xef\xbb\xbf\xef\xbb\xbf",
    ] {
        assert_eq!(
            normalize(source, m.to_string().as_bytes())
                .unwrap_err()
                .code(),
            "invalid_text"
        );
    }
    for header in ["t,z,z", "t,,z", "t, z ,z", "t"] {
        fail(header, &m, "invalid_header");
    }
    for row in ["1", "1,1,2", "\"1,1", "1,\"1\"x", "1,1\"", "\r\n"] {
        assert!(fail(&format!("t,z\n0,0\n{row}"), &m, "invalid_row").contains("row 3"));
    }
    for number in ["", "NaN", "Inf", "-inf", "1e999", "--2", "0x10"] {
        assert!(fail(&format!("t,z\n0,0\n1,{number}"), &m, "invalid_value").contains("row 3"));
    }
    fail(&SOURCE.replace("-4", "-1e308"), &mapping(), "invalid_value");
}

#[test]
fn require_force_observation_exactly_when_mapped() {
    for value in ["at_grid_time", "before_input_change"] {
        let mut m = mapping();
        m["force_observation"] = json!(value);
        let trace = normalize(SOURCE.as_bytes(), m.to_string().as_bytes()).unwrap();
        assert_eq!(trace.force_observation.as_deref(), Some(value));
    }
    let mut m = mapping();
    m.as_object_mut().unwrap().remove("force_observation");
    fail(SOURCE, &m, "invalid_mapping");
    for value in [json!("after_input_change"), json!(null), json!(0)] {
        m["force_observation"] = value;
        fail(SOURCE, &m, "invalid_mapping");
    }
    let mut m = minimal();
    let source = "t,z\n0,0\n1,0";
    assert!(
        normalize(source.as_bytes(), m.to_string().as_bytes())
            .unwrap()
            .force_observation
            .is_none()
    );
    for value in [json!("at_grid_time"), json!(null)] {
        m["force_observation"] = value;
        fail(source, &m, "invalid_mapping");
    }
}

#[test]
fn separate_units_and_header_only_discovery() {
    for (delimiter, sep) in [
        ("comma", ","),
        ("tab", "\t"),
        ("semicolon", ";"),
        ("whitespace", "  "),
    ] {
        let mut m = minimal();
        m["delimiter"] = json!(delimiter);
        m["skip_rows"] = json!(1);
        m["units_row"] = json!(true);
        let header = format!("\u{feff}note\r\nt{sep}z{sep}misc\r\n(ms){sep}[mm]{sep}\"\"\r\n");
        let discovery =
            columns(format!("{header}not a row").as_bytes(), delimiter, 1, true).unwrap();
        assert_eq!(
            discovery,
            vec![
                ("t".into(), Some("ms".into())),
                ("z".into(), Some("mm".into())),
                ("misc".into(), None)
            ]
        );
        let data = format!("{header}0{sep}1{sep}a\n1{sep}2{sep}b");
        let trace = normalize(data.as_bytes(), m.to_string().as_bytes()).unwrap();
        assert_eq!(trace.samples[1].road_z_m, -0.002);
        for bad in ["[m]", "[N]", "\"\""] {
            assert!(fail(&data.replace("[mm]", bad), &m, "invalid_unit").contains("row 3"));
        }
    }
    assert_eq!(
        columns(b"Time [s],z\n0,10\n", "comma", 0, false).unwrap(),
        vec![("Time [s]".to_owned(), None), ("z".to_owned(), None)]
    );
    assert!(columns(b"t,z", "auto", 0, false).is_err());
    for source in ["t,t\ns,m", "t,z", "t,z\ns", "t,z\ns,m,N", "t,z\ns,[mm)"] {
        assert!(columns(source.as_bytes(), "comma", 0, true).is_err());
    }
}

#[test]
fn unit_aliases_must_agree_with_both_header_and_mapping() {
    let mut m = mapping();
    m["units_row"] = json!(true);
    m["body_az"]["column"] = json!("a [m/s²]");
    m["body_az"]["unit"] = json!("m/s^2");
    let data = SOURCE
        .replace("Body [g]", "a [m/s²]")
        .replacen('\n', "\nms,mm,m/s2,kN\n", 1);
    normalize(data.as_bytes(), m.to_string().as_bytes()).unwrap();
    fail(&data.replace("m/s2", "g"), &m, "invalid_unit");
    fail(&data.replace(",kN", ",N"), &m, "invalid_unit");
    m["body_az"]["column"] = json!("a [g]");
    fail(&data.replace("a [m/s²]", "a [g]"), &m, "invalid_unit");
}

#[test]
fn metadata_and_grid_limits() {
    let mut m = minimal();
    let source = "t,z\n0,0\n10000.000001,0";
    m["step_us"] = json!(10_000_000);
    for key in ["source_version", "source_tool"] {
        m[key] = json!("한".repeat(85) + "a");
        normalize(source.as_bytes(), m.to_string().as_bytes()).unwrap();
        m[key] = json!("한".repeat(85) + "ab");
        fail(source, &m, "invalid_mapping");
        m[key] = json!("x");
    }
    m["step_us"] = json!(10_000_001);
    fail(source, &m, "invalid_mapping");
    m["step_us"] = json!(1);
    normalize(b"t,z\n0,0\n0.000999,0", m.to_string().as_bytes()).unwrap();
    fail("t,z\n0,0\n0.000998,0", &m, "invalid_time");
}

#[test]
fn bounds_are_inclusive() {
    let mut map = minimal();
    map["step_us"] = json!(10_000_000);
    let m = map.to_string();
    let mut source = String::from("t,z\n");
    for i in 0..MAX_SAMPLES - 1 {
        writeln!(source, "{},0", i * 10_000).unwrap();
    }
    let last = source.len();
    source.push_str("2000000000.000001,0\n");
    assert_eq!(
        normalize(source.as_bytes(), m.as_bytes())
            .unwrap()
            .samples
            .len(),
        MAX_SAMPLES
    );
    source.push_str("2000010000,0\n");
    fail(&source, &map, "too_many_samples");
    source.truncate(last);
    source.push_str("2000000000.000002,0\n");
    fail(&source, &map, "invalid_time");
    let m = minimal().to_string();
    let mut big = vec![b' '; 32 * 1024 * 1024 + 1];
    assert_eq!(
        normalize(&big, m.as_bytes()).unwrap_err().code(),
        "input_too_large"
    );
    assert_eq!(normalize(b"", &big).unwrap_err().code(), "input_too_large");
    big.pop();
    big[..12].copy_from_slice(b"t,z\n0,0\n1,0\n");
    big[11] = b' ';
    assert_eq!(normalize(&big, m.as_bytes()).unwrap().samples.len(), 2);
}

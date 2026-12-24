//! The shader repeats numbers and orders of this module by hand. These tests read it without a
//! graphics card and compare both.
use super::*;
use crate::scene::{
    map,
    mesh::{Kind, STRIDE},
    road::Row,
    shader::SCENE as SHADER,
    surface::Trail,
    things::Car as Standing,
};
use std::{array, cell::Cell};
use wgpu::naga::{
    Binding, Handle, Module, Type, TypeInner,
    front::wgsl,
    valid::{Capabilities, ValidationFlags, Validator},
};

fn shader() -> Module {
    let module = wgsl::parse_str(SHADER).unwrap();
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .unwrap();
    module
}

/// Another number in every place.
fn numbered() -> Frame {
    let last = Cell::new(0.0);
    let next = || {
        last.set(last.get() + 1.0);
        last.get()
    };
    let three = || Vec3::from_array(array::from_fn(|_| next()));
    let four = || Vec4::from_array(array::from_fn(|_| next()));
    let matrix = || Mat4::from_cols_array(&array::from_fn(|_| next()));
    Frame {
        view_proj: matrix(),
        light: array::from_fn(|_| matrix()),
        eye: three(),
        right: three(),
        up: three(),
        forward: three(),
        sun: three(),
        bump: four(),
        bump_y: four(),
        car: four(),
        fit: four(),
        model: array::from_fn(|_| matrix()),
        style: array::from_fn(|_| four().to_array()),
        area: four(),
        road: four(),
        weather: Weather {
            overcast: next(),
            rain: next(),
            snowfall: next(),
            time: next(),
            cover: array::from_fn(|_| array::from_fn(|_| next())),
        },
        divide: four(),
        middle: array::from_fn(|_| next()),
        paint: four(),
        lower: four(),
        upper: four(),
        other: array::from_fn(|_| four()),
        extent: array::from_fn(|_| four()),
        sensor: four(),
        sweep: four(),
    }
}

/// Names of the fields in the shader with their numbers, in the order of the shader.
fn fields(frame: &Frame) -> Vec<(&'static str, Vec<f32>)> {
    // Without `..`, so that a new field has to be added here too.
    let Frame {
        view_proj,
        light,
        eye,
        right,
        up,
        forward,
        sun,
        bump,
        bump_y,
        car,
        fit,
        model,
        style,
        area,
        road,
        weather,
        divide,
        middle,
        paint,
        lower,
        upper,
        other,
        extent,
        sensor,
        sweep,
    } = frame;
    let one = |v: &Vec4| v.to_array().to_vec();
    let many = |v: &[Vec4]| v.iter().flat_map(|v| v.to_array()).collect();
    let direction = |v: &Vec3| v.extend(0.0).to_array().to_vec();
    let matrices = |m: &[Mat4]| m.iter().flat_map(|m| m.to_cols_array()).collect();
    vec![
        ("view_proj", view_proj.to_cols_array().to_vec()),
        ("light", matrices(light)),
        ("eye", direction(eye)),
        ("right", direction(right)),
        ("up", direction(up)),
        ("forward", direction(forward)),
        ("sun", direction(sun)),
        ("bump", one(bump)),
        ("bump_y", one(bump_y)),
        ("car", one(car)),
        ("fit", one(fit)),
        ("model", matrices(model)),
        ("style", style.as_flattened().to_vec()),
        ("area", one(area)),
        ("road", one(road)),
        ("weather", weather.floats().to_vec()),
        ("divide", one(divide)),
        ("middle", middle.to_vec()),
        ("paint", one(paint)),
        ("lower", one(lower)),
        ("upper", one(upper)),
        ("other", many(other)),
        ("extent", many(extent)),
        ("sensor", one(sensor)),
        ("sweep", one(sweep)),
    ]
}

fn weather_fields(weather: &Weather) -> Vec<(&'static str, Vec<f32>)> {
    let Weather {
        overcast,
        rain,
        snowfall,
        time,
        cover,
    } = weather;
    let padded = cover.iter().flat_map(|c| [c[0], c[1], c[2], 0.0]);
    vec![
        ("overcast", vec![*overcast]),
        ("rain", vec![*rain]),
        ("snowfall", vec![*snowfall]),
        ("time", vec![*time]),
        ("cover", padded.collect()),
    ]
}

#[test]
fn every_uniform_lies_where_the_shader_reads_it() {
    let module = shader();
    let frame = numbered();
    let floats = frame.floats();
    assert_eq!(floats.len(), Frame::LEN);
    compare(&module, "Globals", &floats, fields(&frame));
    let weather = &frame.weather;
    compare(
        &module,
        "Weather",
        &weather.floats(),
        weather_fields(weather),
    );
}

/// The numbers fill this record of the shader, field by field.
fn compare(module: &Module, record: &str, floats: &[f32], fields: Vec<(&str, Vec<f32>)>) {
    let mut records = module.types.iter().map(|(_, t)| t);
    let found = records.find(|t| t.name.as_deref() == Some(record));
    let Some(TypeInner::Struct { members, span }) = found.map(|t| &t.inner) else {
        panic!("no struct {record}");
    };
    assert_eq!(floats.len() * 4, *span as usize);
    let names: Vec<_> = members.iter().map(|m| m.name.as_deref().unwrap()).collect();
    assert_eq!(names, fields.iter().map(|f| f.0).collect::<Vec<_>>());
    for (member, (name, values)) in members.iter().zip(fields) {
        let size = module.types[member.ty].inner.size(module.to_ctx()) as usize;
        assert_eq!(size, values.len() * 4, "size of {name}");
        let at = member.offset as usize / 4;
        assert_eq!(floats[at..at + values.len()], values, "{name}");
    }
}

/// Whole numbers that the shader names, such as `K_BODY`.
fn constants(prefix: &str) -> Vec<(&'static str, usize)> {
    let texts = SHADER.split("const ").skip(1);
    texts
        .filter(|text| text.starts_with(prefix))
        .map(|text| {
            let (name, rest) = text.split_once(" = ").unwrap();
            let (value, _) = rest.split_once(';').unwrap();
            (name, value.trim_end_matches('u').parse().unwrap())
        })
        .collect()
}

#[test]
fn kinds_styles_and_counts_are_those_of_the_shader() {
    // A new kind does not compile before it has a name here.
    let name = |kind| match kind {
        Kind::Solid => "K_SOLID",
        Kind::Body => "K_BODY",
        Kind::Ground => "K_GROUND",
        Kind::Leaf => "K_LEAF",
        Kind::Bump => "K_BUMP",
        Kind::Building => "K_BUILDING",
        Kind::Cabin => "K_CABIN",
        Kind::Wheel => "K_WHEEL",
        Kind::Paint => "K_PAINT",
        Kind::Fitting => "K_FITTING",
    };
    let all = [
        Kind::Solid,
        Kind::Body,
        Kind::Ground,
        Kind::Leaf,
        Kind::Bump,
        Kind::Building,
        Kind::Cabin,
        Kind::Wheel,
        Kind::Paint,
        Kind::Fitting,
    ];
    let mut kinds: Vec<_> = all.map(|k| (name(k), k as usize)).to_vec();
    // Made in the shader, so no mesh has them.
    kinds.extend([("K_ROAD", kinds.len()), ("K_TRACK", kinds.len() + 1)]);
    assert_eq!(constants("K_"), kinds);

    // In the order of `Look::rows`
    let rows: [_; Look::ROWS] = [
        "S_AXLE", "S_SIDE", "S_SCREEN", "S_PILLAR", "S_DOOR", "S_LAMP", "S_TAIL", "S_GRILLE",
        "S_BED", "S_HANDLE", "S_ENDS", "S_TRIM",
    ];
    let rows: Vec<_> = rows.into_iter().zip(0..).collect();
    assert_eq!(constants("S_"), rows);

    // In the order of `COVERINGS`
    let coverings = ["C_WATER", "C_SNOW", "C_ICE"];
    assert_eq!(coverings.len(), Weather::default().cover[0].len());
    let coverings: Vec<_> = coverings.into_iter().zip(0..).collect();
    assert_eq!(constants("C_"), coverings);

    let fan = constants("FAN")[0].1;
    assert_eq!(SENSOR_VERTICES as usize, fan * 3 + 6);
    // Numbers without a name in the shader
    let has = |text: String| assert!(SHADER.contains(&text), "{text}");
    has(format!("/ {SHADOW_SIZE}.0, turn)"));
    has(format!(
        "g.divide.y, 0.0, {}.0);\n    let k = min(u32(t), {}u);",
        Divide::LEN - 1,
        Divide::LEN - 2
    ));
    has(format!(
        "else if k < {}u {{ y = g.area.w -",
        ROAD_VERTICES / 6
    ));
}

/// Numbers that one vertex or one instance hands to this entry point.
fn inputs(module: &Module, entry: &str) -> usize {
    let entry = module.entry_points.iter().find(|e| e.name == entry);
    let size = |ty: Handle<Type>| module.types[ty].inner.size(module.to_ctx()) as usize / 4;
    let is_input = |b: &Option<Binding>| matches!(b, Some(Binding::Location { .. }));
    let arguments = &entry.unwrap().function.arguments;
    arguments
        .iter()
        .map(|a| match &module.types[a.ty].inner {
            TypeInner::Struct { members, .. } => {
                let members = members.iter().filter(|m| is_input(&m.binding));
                members.map(|m| size(m.ty)).sum()
            }
            _ if is_input(&a.binding) => size(a.ty),
            _ => 0,
        })
        .sum()
}

#[test]
fn buffers_have_as_many_numbers_as_the_shader_takes() {
    let module = shader();
    let floats = size_of::<f32>();
    for (entry, count) in [
        ("vs_main", STRIDE + 1),
        ("vs_shadow_near", STRIDE + 1),
        ("vs_shadow_far", STRIDE + 1),
        ("vs_standing", STRIDE + size_of::<Standing>() / floats),
        ("vs_standing_near", STRIDE + size_of::<Standing>() / floats),
        ("vs_standing_far", STRIDE + size_of::<Standing>() / floats),
        // Two neighbouring rows
        ("vs_road", 2 * Row::LEN),
        ("vs_track", 2 * Trail::LEN),
        ("vs_lane", size_of::<map::Piece>() / floats),
        ("vs_mark", size_of::<map::Mark>() / floats),
        ("vs_sky", 0),
        ("vs_sensor", 0),
    ] {
        assert_eq!(inputs(&module, entry), count, "{entry}");
    }
}

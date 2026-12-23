//! Everything the scene computes before the graphics card draws it, as one line per table.
use super::*;
use crate::testkit::dump::mark;
use mesh::{Car, Library, Mesh, STRIDE};
use std::{fmt::Write, fs, path::PathBuf};

fn floats(values: &[f32]) -> u64 {
    mark(values.iter().map(|v| v.to_bits()))
}

fn mesh_line(m: &Mesh) -> String {
    let (vertices, indices) = (floats(&m.vertices), mark(m.indices.iter().copied()));
    let count = m.vertices.len() / STRIDE;
    let triangles = m.indices.len() / 3;
    format!("{count} vertices {vertices:016x}, {triangles} triangles {indices:016x}")
}

fn geometry() -> String {
    let mut out = String::new();
    let mut add = |name: &str, text: String| writeln!(out, "{name}: {text}").unwrap();
    for (name, vehicle) in Vehicle::all() {
        let body = &vehicle.body;
        let car = Car::new(body, [0.3, 0.2, 0.1]);
        let look = floats(body.style().as_flattened());
        let text = mesh_line(&car.mesh);
        let split = car.shell.end / 3;
        add(name, format!("{text}, shell of {split}, look {look:016x}"));
    }
    add("parked", mesh_line(&things::parked()));
    let l = Library::new();
    add("library", mesh_line(&l.mesh));
    let parts = [&l.wheel, &l.caliper, &l.chunk, &l.ground, &l.bump];
    add("library parts", format!("{parts:?}"));

    let town = town();
    for (name, map) in [("town", &town), ("largest map", &map::tests::largest())] {
        let layout = map::Layout::new(map);
        let (pieces, marks) = (&layout.pieces, &layout.marks);
        let cells = layout.cells.iter().flat_map(|c| {
            let ends = [&c.pieces, &c.marks].map(|r| [r.start, r.end]);
            ends.concat().into_iter().chain(c.area.map(f32::to_bits))
        });
        let text = format!(
            "{} pieces {:016x}, {} marks {:016x}, {} cells {:016x}",
            pieces.len(),
            floats(pieces.as_flattened()),
            marks.len(),
            floats(marks.as_flattened()),
            layout.cells.len(),
            mark(cells)
        );
        add(name, text);
        let cars = things::cars(&map.obstacles);
        let solids = mesh_line(&things::solids(&map.obstacles));
        let text = format!("{} cars {:016x}", cars.len(), floats(cars.as_flattened()));
        add(&format!("{name}, obstacles"), format!("{text}, {solids}"));
    }

    let lane = scenario("slippery-lane", VehicleKind::Sedan);
    let split = scenario("split-brake", VehicleKind::Pickup);
    for (name, case) in [
        ("hole", uneven(HOLE, "{}")),
        ("left up", uneven(LEFT_UP, "{}")),
        ("lane", lane),
        ("split", split),
    ] {
        let (scene, samples) = ready(&case);
        let trail = &scene.trail.as_ref().unwrap().rows;
        let mut text = format!("{} trail values {:016x}", trail.len(), floats(trail));
        if let Some(road) = &scene.road {
            let rows: Vec<_> = road.rows.iter().flat_map(|r| r.floats()).collect();
            let coarse = mark(road.coarse.iter().copied());
            let (count, rows) = (road.rows.len(), floats(&rows));
            write!(text, ", {count} rows {rows:016x} {coarse:016x}").unwrap();
        }
        if let Some(d) = &scene.divide {
            write!(text, ", divide {:016x} exact {}", floats(&d.y), d.exact).unwrap();
        }
        // The numbers the shader gets for one moment of the run
        let sample = &samples[samples.len() / 3];
        let now = scene.moment(&case, sample, &scene.pose(&case, sample), 1.6);
        write!(text, ", uniforms {:016x}", floats(&now.frame.floats())).unwrap();
        add(name, text);
    }
    out
}

/// `VMS_SCENE_OUT` and `VMS_SCENE_BASE` as in `album.rs`. Needs no graphics card.
#[test]
#[ignore = "writes or compares the geometry"]
fn save_geometry() {
    let now = geometry();
    print!("{now}");
    let file = |name| std::env::var_os(name).map(|v| PathBuf::from(v).join("geometry.txt"));
    if let Some(path) = file("VMS_SCENE_OUT") {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, &now).unwrap();
    }
    if let Some(path) = file("VMS_SCENE_BASE") {
        let old = fs::read_to_string(path).unwrap();
        for (old, now) in old.lines().zip(now.lines()).filter(|(a, b)| a != b) {
            println!("- {old}\n+ {now}");
        }
        assert!(old == now, "the geometry differs");
    }
}

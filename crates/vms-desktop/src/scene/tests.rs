//! The scene without a window. The ignored tests in the parts below need a graphics card.
mod album;
mod bump;
mod camera;
mod cards;
mod click;
mod geometry;
mod look;
mod offscreen;
mod pictures;
mod prepare;
mod road;
mod size;
mod snow;
mod timing;
mod town;

use super::*;
use glam::vec3;
use vms_runner::full;
use vms_vehicle::{
    Track, VehicleKind,
    catalog::Design,
    wave::{GripChange, Program},
};

fn scenario(id: &str, kind: VehicleKind) -> Case {
    let one = full::scenarios::find(id).unwrap();
    let mut base = Case {
        params: Design::standard(kind).params(),
        ..Case::default()
    };
    base.input.speed_kmh = one.speed_kmh;
    base.duration_us = one.duration_us;
    full::scenarios::apply(one, &base).unwrap()
}

fn with_mu(mut case: Case, mu: f64) -> Case {
    case.params.mu = mu;
    case
}

/// The default case on a road with this share of its friction left and right, and later.
pub fn case_with_grip(grip: [f64; 2], after: Option<[f64; 2]>) -> Case {
    let mut case = Case::default();
    case.input.controls.program = Some(Program {
        grip,
        grip_after: after.map(|grip| GripChange {
            start_s: 0.2,
            rise_s: 0.2,
            grip,
        }),
        ..Default::default()
    });
    case
}

fn lead(case: &Case, sample: &Sample, kind: VehicleKind, gap: f64, left: f64) -> Actor {
    let s = &sample.state;
    let front = 0.5 * (case.params.a_m - case.params.b_m);
    let size = kind.size();
    Actor {
        kind,
        position_m: [s[idx::X] + front + gap, s[idx::Y] + left, 0.0],
        yaw_rad: 0.0,
        size_m: [size.length_m, size.width_m, size.height_m],
    }
}

/// Any valid frame, to place other vehicles in.
pub fn blank_frame() -> Frame {
    let case = Case::default();
    let (scene, samples) = ready(&case);
    pose::frame(&scene.pose(&case, &samples[0]), &scene.camera, 1.6)
}

/// Case with a road table made of the given components.
fn uneven(components: &str, controls: &str) -> Case {
    let text = include_str!("../../../../examples/full/contact.json");
    let mut json: serde_json::Value = serde_json::from_str(text).unwrap();
    json["road"]["components"] = serde_json::from_str(components).unwrap();
    json["controls"] = serde_json::from_str(controls).unwrap();
    full::parse(json.to_string().as_bytes()).unwrap()
}
const HOLE: &str = r#"[{"kind":"trapezoid","start_m":2,"rise_m":0.65,"plateau_m":1.2,"fall_m":0.65,"heights_m":[-0.12,-0.12]}]"#;
const LEFT_UP: &str = r#"[{"kind":"trapezoid","start_m":2,"rise_m":0.65,"plateau_m":0.6,"fall_m":0.65,"heights_m":[0.085,-0.035]}]"#;

/// Town with a junction, a bend, a one-way street and every kind of obstacle.
fn town() -> vms_lab::map::Map {
    use vms_lab::map::{Obstacle, ObstacleKind};
    let bend: Vec<_> = (0..=20)
        .map(|k| f64::from(k) * std::f64::consts::FRAC_PI_2 / 20.0)
        .map(|a| [90.0 + 30.0 * a.sin(), 30.0 - 30.0 * a.cos()])
        .chain([[120.0, 120.0]])
        .collect();
    let main: Vec<_> = [[-60.0, 0.0]].into_iter().chain(bend).collect();
    let mut town = map::tests::map(vec![
        map::tests::road("main", &main, 4, false),
        map::tests::road("cross", &[[35.0, -90.0], [35.0, 90.0]], 2, false),
        map::tests::road(
            "one",
            &[[-20.0, 0.0], [-20.0, 60.0], [120.0, 70.0]],
            1,
            true,
        ),
        map::tests::road("two", &[[35.0, -45.0], [140.0, -80.0]], 3, true),
    ]);
    town.obstacles = [
        (ObstacleKind::Box, [16.0, 6.0], 20.0),
        (ObstacleKind::Cone, [12.0, -3.4], 0.0),
        (ObstacleKind::Barrier, [22.0, -7.8], 0.0),
        (ObstacleKind::Car, [24.0, 1.9], 180.0),
        (ObstacleKind::Car, [33.0, 18.0], -90.0),
        (ObstacleKind::Pedestrian, [27.0, -5.0], 90.0),
    ]
    .into_iter()
    .enumerate()
    .map(|(k, (kind, at, yaw))| {
        let mut o = Obstacle::new(format!("o{k}"), kind, at);
        o.yaw_deg = yaw;
        o
    })
    .collect();
    town.validate().unwrap();
    town
}

fn ready(case: &Case) -> (Scene, Vec<Sample>) {
    let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
    let mut scene = Scene::new(&cc);
    let samples = full::preview(case).unwrap();
    scene.prepare(case, &samples);
    (scene, samples)
}

//! The scene without a window. The ignored tests in the parts below need a graphics card.
mod album;
mod camera;
mod geometry;
mod offscreen;
mod pictures;
mod snow;
mod timing;

use super::*;
use offscreen::{device, mean, picture};
use vms_runner::full;
use vms_vehicle::{Input, VehicleKind, catalog::Design};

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
pub fn blank_frame() -> gpu::Frame {
    let case = Case::default();
    let (scene, samples) = ready(&case);
    pose::frame(&scene.pose(&case, &samples[0]), &scene.camera, 1.6)
}

#[test]
fn pictures_follow_friction_side_time_and_other_vehicles() {
    let Some(gpu) = device() else {
        eprintln!("no graphics adapter: skipped");
        return;
    };
    let size = [320, 200];
    let mut renderer = gpu::Renderer::new(&gpu.0);
    let mut shoot = |scene: &Scene, case: &Case, sample: &Sample| {
        picture(&gpu, &mut renderer, scene, case, sample, size)
    };
    // Ground on both sides of the car, seen from behind
    let sides = |p: &[u8]| [[0.05, 0.25], [0.75, 0.95]].map(|x| mean(p, size, x, [0.70, 0.95]));
    let light = |c: [f32; 3]| c.iter().sum::<f32>() / 3.0;
    let mut looks = Vec::new();
    for mu in [0.95, 0.6, 0.3, 0.15] {
        let case = with_mu(Case::default(), mu);
        let (mut scene, samples) = ready(&case);
        scene.set_view(View::Chase);
        let sample = &samples[samples.len() / 2];
        let first = shoot(&scene, &case, sample);
        assert!(first == shoot(&scene, &case, sample), "not repeatable {mu}");
        looks.push(sides(&first)[0]);
    }
    let [dry, wet, snow, ice] = looks[..] else {
        unreachable!()
    };
    eprintln!("dry {dry:?} wet {wet:?} snow {snow:?} ice {ice:?}");
    assert!(light(snow) > light(dry) + 50.0);
    assert!(ice[2] - ice[0] > dry[2] - dry[0] + 15.0);
    let apart = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).abs()).sum::<f32>();
    assert!(apart(wet, dry) > 15.0);

    // Low friction on the left of the vehicle only
    let case = scenario("split-brake", VehicleKind::Sedan);
    let (mut scene, samples) = ready(&case);
    scene.set_view(View::Chase);
    let split = shoot(&scene, &case, &samples[0]);
    let [left, right] = sides(&split);
    assert!(light(left) > light(right) + 40.0, "{left:?} {right:?}");
    assert!(!scene.schematic_grip);
    scene.set_actors(&[lead(&case, &samples[0], VehicleKind::Suv, 14.0, 0.0)]);
    let followed = shoot(&scene, &case, &samples[0]);
    assert!(followed != split);
    scene.set_sensor(Some(Sensor {
        origin_m: [2.0, 0.0, 0.6],
        yaw_rad: 0.0,
        half_angle_rad: 0.3,
        range_m: 60.0,
    }));
    assert!(shoot(&scene, &case, &samples[0]) != followed);
    scene.set_sensor(None);
    scene.set_actors(&[]);
    assert!(shoot(&scene, &case, &samples[0]) == split);
}

#[test]
fn one_fixed_strip_matches_a_steered_one_wheel_trace() {
    let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
    let mut scene = Scene::new(&cc);
    let mut case = full::Case::default();
    case.input.controls.front_steer_deg = 3.;
    case.input.controls.rear_steer_deg = -0.5;
    for side in [Track::Left, Track::Right] {
        case.input.road.track = side;
        let samples = full::preview(&case).unwrap();
        scene.prepare(&case, &samples);
        assert!(!scene.schematic_road);
        let band = scene.band;
        let mut contacts = 0;
        for sample in &samples {
            let s = &sample.state;
            let p = &case.params;
            let v = vehicle(&case, sample, band);
            assert_eq!(v.bump[3..], [band.0, band.1]);
            let (sn, cs) = s[idx::YAW].sin_cos();
            for (i, axle) in [p.a_m, p.a_m, -p.b_m, -p.b_m].into_iter().enumerate() {
                let y = if i % 2 == 0 {
                    p.track_m * 0.5
                } else {
                    -p.track_m * 0.5
                };
                let x = s[idx::X] + axle * cs - y * sn - p.a_m - case.input.road.front_distance_m;
                if x > 0. && x < case.input.road.length_m {
                    let world_y = (s[idx::Y] + axle * sn + y * cs) as f32;
                    assert_eq!(
                        (band.0..=band.1).contains(&world_y),
                        sample.obs.road_m[i] > 0.
                    );
                    contacts += 1;
                }
            }
        }
        assert!(contacts > 300);
    }
}

#[test]
fn one_sided_bump_stays_under_the_wheels_the_model_lifts() {
    let params = Params::default();
    let mut input = Input::default();
    for (track, side) in [(Track::Left, 1.0_f64), (Track::Right, -1.0)] {
        input.road.track = track;
        let middle = params.a_m + input.road.front_distance_m + 0.5 * input.road.length_m;
        for (axle, yaw) in [
            (params.a_m, 0.0_f64),
            (params.a_m, 0.3),
            (-params.b_m, -0.3),
        ] {
            let mut state = [0.0; 36];
            state[idx::YAW] = yaw;
            state[idx::Y] = 3.0;
            // Put the wheel on this side at the crest.
            let y = side * 0.5 * params.track_m;
            state[idx::X] = middle - axle * yaw.cos() + y * yaw.sin();
            let wheel = |y: f64| (3.0 + axle * yaw.sin() + y * yaw.cos()) as f32;
            let (right, left) = strip(&params, &input.road, &state, true);
            assert!(right < wheel(y) && wheel(y) < left);
            assert!(!(right < wheel(-y) && wheel(-y) < left));
        }
    }
}

#[test]
fn turning_uses_the_open_ground_and_driving_straight_keeps_the_road() {
    let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
    let mut scene = Scene::new(&cc);
    let mut case = Case::default();
    scene.prepare(&case, &full::preview(&case).unwrap());
    assert!(!scene.open);
    assert_eq!(scene.band, (-2.2, 2.2));
    for steer in [4.0, -4.0] {
        case.input.controls.front_steer_deg = steer;
        let mut samples = full::preview(&case).unwrap();
        // A long turn ends far outside the straight road.
        samples.last_mut().unwrap().state[idx::Y] = 60.0 * steer.signum();
        scene.prepare(&case, &samples);
        assert!(scene.open);
        for s in &samples {
            let y = s.state[idx::Y] as f32;
            assert!(scene.band.0 < y - 3.5 && y + 3.5 < scene.band.1);
        }
    }
    // Pushed off the road without any steering.
    case.input.controls.front_steer_deg = 0.0;
    let mut samples = full::preview(&case).unwrap();
    samples.last_mut().unwrap().state[idx::Y] = -9.0;
    scene.prepare(&case, &samples);
    assert!(scene.open);
    samples.last_mut().unwrap().state[idx::Y] = 0.0;
    scene.prepare(&case, &samples);
    assert!(!scene.open);
}

/// Runs one frame with a button over the lower left corner of the scene.
fn click(scene: &mut Scene, ctx: &egui::Context, case: &Case, at: egui::Pos2) -> [bool; 2] {
    let sample = full::preview(case).unwrap()[0];
    let mut result = [false; 2];
    let time = ctx.input(|i| i.time) + 2.0;
    for (step, pressed) in [None, Some(true), Some(false)].into_iter().enumerate() {
        let mut events = vec![egui::Event::PointerMoved(at)];
        events.extend(pressed.map(|pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }));
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 500.0),
            )),
            time: Some(time + step as f64 * 0.05),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = ctx.screen_rect();
                result[0] |= scene.show(ui, rect, case, &sample);
                let button = egui::Rect::from_center_size(rect.center(), egui::vec2(40., 20.));
                let over = ui.interact(button, ui.id().with("over"), egui::Sense::click());
                result[1] |= over.clicked();
            });
        });
    }
    result
}

#[test]
fn only_a_click_on_the_visible_vehicle_selects_it() {
    let ctx = egui::Context::default();
    let mut scene = Scene::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    let case = Case::default();
    for view in [View::Orbit, View::Side, View::Top, View::Chase] {
        scene.set_view(view);
        let mut at = |x, y| click(&mut scene, &ctx, &case, egui::pos2(x, y));
        assert_eq!(at(400.0, 300.0), [true, false], "{view:?}");
        assert_eq!(at(400.0, 250.0), [false, true], "{view:?} button");
        assert_eq!(at(15.0, 15.0), [false, false], "{view:?} background");
    }
}

#[test]
fn every_kind_fits_the_presets_and_keeps_the_user_camera() {
    let ctx = egui::Context::default();
    let mut scene = Scene::new(&eframe::CreationContext::_new_kittest(ctx));
    scene.camera.orbit(120.0, 40.0);
    let angles = (scene.camera.azimuth, scene.camera.elevation);
    let start = scene.camera;
    for kind in VehicleKind::ALL {
        let params = vms_vehicle::catalog::Design::standard(kind).params();
        assert_eq!(params.vehicle_kind(), kind);
        scene.reframe(&params);
        assert_eq!((scene.camera.azimuth, scene.camera.elevation), angles);
        let (b, size) = (Body::of(kind), kind.size());
        for (drawn, listed, limit) in [
            (b.length(), size.length_m, 0.04),
            (b.height(), size.height_m, 0.04),
            (2.0 * b.half_width(), size.width_m, 0.06),
            (b.track, size.track_m, 1e-6),
            (b.wheel_radius, size.wheel_radius_m, 1e-6),
            (b.axle[0] - b.axle[1], size.wheelbase_m, 1e-6),
        ] {
            let error = (drawn / listed as f32 - 1.0).abs();
            assert!(error < limit, "{kind:?} {drawn} {listed}");
        }
    }
    scene.reframe(&Params::default());
    assert!((scene.camera.target - start.target).length() < 1e-4);
    assert!((scene.camera.distance - start.distance).abs() < 1e-4);
}

/// The body of the reference vehicle as drawn, without its mirrors.
#[test]
fn the_reference_vehicle_has_its_listed_size() {
    let params = vms_vehicle::ioniq5();
    let size = params.vehicle_size();
    let b = Body::for_params(&params);
    assert!(!std::ptr::eq(b, Body::of(params.vehicle_kind())));
    let car = mesh::Car::new(b, [0.4; 3]);
    let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for &k in &car.mesh.indices[car.shell.start as usize..car.shell.end as usize] {
        let v = &car.mesh.vertices[k as usize * mesh::STRIDE..];
        let p = vec3(
            b.fit(v[0], params.a_m as f32, -params.b_m as f32),
            v[1],
            v[2],
        );
        (low, high) = (low.min(p), high.max(p));
    }
    for (drawn, listed) in [
        (high.x - low.x, size.length_m),
        (high.y - low.y, size.width_m),
        (high.z, size.height_m),
        (b.axle[0] - b.axle[1], size.wheelbase_m),
        (b.track, size.track_m),
        (b.wheel_radius, size.wheel_radius_m),
    ] {
        eprintln!("{drawn:.4} m drawn, {listed:.4} m listed");
        assert!(
            (drawn / listed as f32 - 1.0).abs() < 0.01,
            "{drawn} {listed}"
        );
    }
    // Another vehicle returns to the shared body of its kind.
    let plain = Design::standard(params.vehicle_kind()).params();
    assert!(std::ptr::eq(
        Body::for_params(&plain),
        Body::of(plain.vehicle_kind())
    ));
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

/// Before a run there is one state at time zero, or none at all.
#[test]
fn a_single_state_is_enough_to_prepare() {
    let mut split = scenario("split-brake", VehicleKind::Sedan);
    split.input.road.track = Track::Left;
    let mut steered = Case::default();
    steered.input.controls.front_steer_deg = 3.0;
    steered.input.road.track = Track::Right;
    for case in [Case::default(), split, steered, uneven(LEFT_UP, "{}")] {
        for count in [1, 0] {
            let (mut scene, samples) = ready(&case);
            scene.prepare(&case, &samples[..count]);
            scene.set_map(Some(&town()));
            let v = scene.pose(&case, &samples[0]);
            let now = scene.moment(&case, &samples[0], &v, 1.6);
            assert!(now.frame.view_proj.is_finite());
            assert!(scene.band.0 < scene.band.1);
        }
    }
}

#[test]
fn a_map_opens_the_ground_and_a_broken_one_is_not_shown() {
    let case = Case::default();
    let (mut scene, samples) = ready(&case);
    let open = |scene: &Scene| scene.pose(&case, &samples[0]).open;
    assert!(!open(&scene));
    scene.set_map(Some(&town()));
    assert!(open(&scene) && scene.map.is_some());
    scene.camera.zoom(-1e5, scene.farthest());
    assert_eq!(scene.camera.distance, FARTHEST_ON_MAP);
    let mut broken = town();
    broken.obstacles[0].position_m[0] = f64::NAN;
    scene.set_map(Some(&broken));
    assert!(!open(&scene) && scene.map.is_none());
    assert_eq!(scene.camera.distance, FARTHEST);
}

#[test]
fn pictures_show_the_roads_and_obstacles_of_a_map() {
    let Some(gpu) = device() else {
        eprintln!("no graphics adapter: skipped");
        return;
    };
    let size = [400, 400];
    let mut renderer = gpu::Renderer::new(&gpu.0);
    let case = Case::default();
    let (mut scene, samples) = ready(&case);
    let before = picture(&gpu, &mut renderer, &scene, &case, &samples[0], size);
    // Straight down on the junction, 100 m wide
    scene.set_view(View::Top);
    scene.camera.target = vec3(35.0, 0.0, 0.0);
    scene.camera.distance = 50.0 / (0.5 * scene.camera.fov).tan();
    let mut shoot = |scene: &Scene| picture(&gpu, &mut renderer, scene, &case, &samples[0], size);
    let mut town = town();
    let obstacles = std::mem::take(&mut town.obstacles);
    scene.set_map(Some(&town));
    let roads = shoot(&scene);
    assert!(roads == shoot(&scene), "not repeatable");
    // Colour around a place in the world, from a square of 0.75 m
    let at = |p: &[u8], x: f32, y: f32| {
        let (c, r) = ((x - 35.0) / 100.0 + 0.5, 0.5 - y / 100.0);
        mean(p, size, [c - 0.004, c + 0.004], [r - 0.004, r + 0.004])
    };
    let green = |c: [f32; 3]| c[1] > c[0] + 8.0 && c[1] > c[2] + 20.0;
    let grey = |c: [f32; 3]| (c[1] - c[0]).abs() < 8.0 && (c[1] - c[2]).abs() < 12.0;
    for (x, y) in [
        (20.0, 2.0),
        (20.0, -5.0),
        (35.0, 0.0),
        (33.0, 30.0),
        (37.0, -30.0),
        (60.0, 1.7),
    ] {
        assert!(
            grey(at(&roads, x, y)),
            "road {x} {y} {:?}",
            at(&roads, x, y)
        );
    }
    for (x, y) in [(20.0, 12.0), (50.0, 20.0), (20.0, -20.0), (45.0, 40.0)] {
        assert!(
            green(at(&roads, x, y)),
            "grass {x} {y} {:?}",
            at(&roads, x, y)
        );
    }
    // Yellow between the directions, but not inside the junction
    let yellow = |c: [f32; 3]| c[0] > c[2] + 25.0;
    assert!(yellow(at(&roads, 60.0, 0.0)), "{:?}", at(&roads, 60.0, 0.0));
    assert!(!yellow(at(&roads, 35.0, 0.0)));

    town.obstacles = obstacles;
    scene.set_map(Some(&town));
    let full = shoot(&scene);
    let apart = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).abs()).sum::<f32>();
    for o in &town.obstacles {
        let [x, y] = o.position_m.map(|v| v as f32);
        let change = apart(at(&full, x, y), at(&roads, x, y));
        assert!(change > 12.0, "{:?} {change}", o.kind);
    }
    // The map leaves nothing behind.
    scene.set_map(None);
    scene.set_view(View::Orbit);
    assert!(shoot(&scene) == before);
}

fn ready(case: &Case) -> (Scene, Vec<Sample>) {
    let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
    let mut scene = Scene::new(&cc);
    let samples = full::preview(case).unwrap();
    scene.prepare(case, &samples);
    (scene, samples)
}

#[test]
fn uneven_road_has_the_heights_and_sides_of_the_model() {
    for (components, controls) in [
        (HOLE, "{}"),
        (LEFT_UP, "{}"),
        (LEFT_UP, r#"{"front_steer_deg":1,"start_s":0,"ramp_s":0.1}"#),
        (HOLE, r#"{"front_steer_deg":-6,"start_s":0,"ramp_s":0.1}"#),
    ] {
        let case = uneven(components, controls);
        let (scene, samples) = ready(&case);
        assert!(scene.can_show_profile(), "{components} {controls}");
        let road = scene.road.as_ref().unwrap();
        assert!(road.error < 5e-4, "{}", road.error);
        let table = case.profile().unwrap();
        let mut touched = 0;
        for sample in &samples {
            let v = vehicle(&case, sample, scene.band);
            let frame = pose::frame(&v, &scene.camera, 1.6);
            for i in 0..4 {
                // The drawn wheel stands on the drawn road by as much as the model presses it in.
                let hub = frame.model[2 + i].w_axis;
                let bottom = f64::from(hub.z) - case.params.wheel_radius_m;
                assert!((bottom - sample.state[idx::WHEEL_Z + i]).abs() < 1e-5);
                // Pitch and roll move the drawn hub a little, the model's contact point not.
                let drawn = road.height(f64::from(hub.x), f64::from(hub.y));
                assert!((drawn - sample.obs.road_m[i]).abs() < 0.012, "{drawn}");
                touched += usize::from(sample.obs.road_m[i].abs() > 0.03);
            }
        }
        assert!(touched > 50);
        // The sides are not mirrored, and nothing fills the hole.
        let x = case.params.a_m + 3.0;
        let middle = road.rows[road.rows.partition_point(|r| f64::from(r.x) < x)].middle;
        for (y, left) in [(0.8, true), (-0.8, false)] {
            let drawn = road.height(x, f64::from(middle) + y);
            assert!(
                (drawn - table.sample(3.0, left).0).abs() < 1e-3,
                "{y} {drawn}"
            );
        }
    }
}

#[test]
fn a_road_that_one_surface_cannot_show_is_refused() {
    // With different sides, a sharp turn or wheels on the other side's path cannot be shown.
    for change in [
        (|s: &mut Sample| s.state[idx::YAW] = 1.2) as fn(&mut Sample),
        |s| s.state[idx::Y] += 1.7,
    ] {
        let case = uneven(LEFT_UP, "{}");
        let (mut scene, mut samples) = ready(&case);
        assert!(scene.can_show_profile());
        let over = |s: &Sample| s.state[idx::X] > 2.6;
        samples.iter_mut().filter(|s| over(s)).for_each(change);
        scene.prepare(&case, &samples);
        assert!(!scene.can_show_profile());
    }
    // A run without any table
    assert!(!ready(&Case::default()).0.can_show_profile());
    // Heights that do not belong to this table
    let case = uneven(HOLE, "{}");
    let (mut scene, mut samples) = ready(&case);
    assert!(scene.can_show_profile());
    let k = samples.len() / 2;
    samples[k].obs.road_m[1] += 0.002;
    scene.prepare(&case, &samples);
    assert!(!scene.can_show_profile());
}

#[test]
fn detailed_and_distant_road_pieces_join_without_gaps() {
    let text = include_str!("../../../../examples/full/rough.json");
    let case = full::parse(text.as_bytes()).unwrap();
    let (scene, _) = ready(&case);
    let road = scene.road.as_ref().unwrap();
    for x in [-50.0, 0.0, 40.0, 100.0, 170.0, 900.0] {
        let [behind, near, ahead] = road.parts(x);
        assert_eq!(behind.start, 0);
        assert_eq!(road.coarse[behind.end as usize], near.start);
        assert_eq!(road.coarse[ahead.start as usize], near.end);
        assert_eq!(ahead.end as usize, road.coarse.len() - 1);
    }
}

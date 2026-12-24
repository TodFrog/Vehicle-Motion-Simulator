//! Pictures for review and for the comparison of two versions, see `album.rs`.
use super::{album::Album, offscreen::*, *};

/// Other vehicles with the box they must fill.
#[test]
#[ignore = "writes or compares pictures"]
fn save_sizes() {
    let mut album = Album::new("sizes");
    let gpu = device().unwrap();
    let mut renderer = gpu::Renderer::new(&gpu.0);
    let size = [960, 540];
    let case = Case::default();
    let (mut scene, samples) = ready(&case);
    let sample = &samples[0];
    for (name, kind, size_m) in [
        ("bus", VehicleKind::Minivan, [12.0, 2.55, 3.2]),
        ("low", VehicleKind::Sport, [4.4, 1.9, 1.05]),
        ("flat", VehicleKind::Sedan, [12.0, 2.5, 1.0]),
        ("tall", VehicleKind::Hatchback, [2.5, 1.5, 1.9]),
        ("truck", VehicleKind::Pickup, [12.0, 2.5, 3.0]),
        ("suv", VehicleKind::Suv, [4.8, 1.9, 1.7]),
        ("coupe", VehicleKind::Coupe, [5.0, 2.0, 1.25]),
    ] {
        let mut actor = lead(&case, sample, kind, 0.0, 5.0);
        actor.size_m = size_m;
        scene.set_actors(&[actor]);
        let long = size_m[0].max(4.5) as f32;
        for (view, tag) in [(View::Orbit, "orbit"), (View::Side, "side")] {
            scene.set_view(view);
            scene.camera.azimuth = if tag == "side" {
                std::f32::consts::FRAC_PI_2
            } else {
                0.8
            };
            scene.camera.elevation = if tag == "side" { 0.03 } else { 0.25 };
            scene.camera.target.y = 5.0;
            scene.camera.distance = long * if tag == "side" { 1.9 } else { 2.0 };
            let mut pixels = picture(&gpu, &mut renderer, &scene, &case, sample, size);
            let v = scene.pose(&case, sample);
            let frame = pose::frame(&v, &scene.camera, size[0] as f32 / size[1] as f32);
            trace_box(&mut pixels, size, &frame, &actor);
            album.add(&format!("{name}-{tag}"), size, &pixels);
        }
    }
    album.finish();
}

/// Every look of the road from several sides, then every kind with others around it.
#[test]
#[ignore = "writes or compares pictures"]
fn save_pictures() {
    let mut album = Album::new("roads");
    let gpu = device().unwrap();
    let mut renderer = gpu::Renderer::new(&gpu.0);
    let size = [1280, 720];
    let mut shoot = |name: &str, scene: &Scene, case: &Case, t: f64| {
        let samples = full::preview(case).unwrap();
        let k = samples
            .partition_point(|s| s.time_s < t)
            .min(samples.len() - 1);
        let start = std::time::Instant::now();
        let pixels = picture(&gpu, &mut renderer, scene, case, &samples[k], size);
        eprintln!("{name} {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
        album.add(name, size, &pixels);
    };
    let plain = |id| scenario(id, VehicleKind::Sedan);
    for (look, mu) in [("dry", 0.95), ("wet", 0.6), ("snow", 0.3), ("ice", 0.15)] {
        for (place, id) in [("road", "slippery-brake"), ("pad", "slippery-lane")] {
            let mut case = with_mu(plain(id), mu);
            if let Some(p) = &mut case.input.controls.program {
                p.grip = [1.0; 2];
            }
            let (mut scene, _) = ready(&case);
            for (view, tag) in [
                (View::Chase, "chase"),
                (View::Orbit, "orbit"),
                (View::Top, "top"),
            ] {
                scene.set_view(view);
                shoot(&format!("{look}-{place}-{tag}"), &scene, &case, 2.4);
            }
        }
        let case = with_mu(uneven(LEFT_UP, "{}"), mu);
        let (mut scene, _) = ready(&case);
        scene.set_view(View::Chase);
        shoot(&format!("{look}-uneven"), &scene, &case, 0.4);
    }
    let mut lane = plain("slippery-lane");
    lane.input.controls.program.as_mut().unwrap().grip = [0.3, 1.0];
    for (name, case) in [("split", plain("split-brake")), ("split-lane", lane)] {
        let (mut scene, _) = ready(&case);
        for (view, tag) in [(View::Chase, "chase"), (View::Top, "top")] {
            scene.set_view(view);
            shoot(&format!("{name}-{tag}"), &scene, &case, 2.4);
        }
    }
    let case = plain("brake-to-ice");
    let (mut scene, _) = ready(&case);
    scene.set_view(View::Chase);
    for t in [1.5, 1.9, 2.4] {
        shoot(&format!("change-{t}"), &scene, &case, t);
    }
    // New classes at the end, so that the pictures of the others stay the same.
    let kinds = [
        VehicleKind::Sedan,
        VehicleKind::Suv,
        VehicleKind::Hatchback,
        VehicleKind::Sport,
        VehicleKind::Minivan,
        VehicleKind::Pickup,
        VehicleKind::Coupe,
    ];
    assert_eq!(kinds.len(), VehicleKind::ALL.len());
    for (k, kind) in kinds.into_iter().enumerate() {
        let case = scenario("slippery-brake", kind);
        let (mut scene, samples) = ready(&case);
        scene.set_view(View::Chase);
        let at = &samples[samples.partition_point(|s| s.time_s < 2.0)];
        scene.set_actors(&[
            lead(&case, at, kinds[(k + 1) % 6], 16.0, 0.0),
            lead(&case, at, kinds[(k + 2) % 6], 30.0, 4.4),
        ]);
        scene.set_sensor((k % 2 == 0).then_some(Sensor {
            origin_m: [2.0, 0.0, 0.6],
            yaw_rad: 0.0,
            half_angle_rad: 0.35,
            range_m: 40.0,
        }));
        shoot(
            &format!("kind-{k}"),
            &scene,
            &with_mu(case, [0.95, 2.0][k % 2]),
            2.0,
        );
    }
    album.finish();
}

/// Pictures of a map and the reference vehicle.
#[test]
#[ignore = "writes or compares pictures"]
fn save_map() {
    let mut album = Album::new("map");
    let gpu = device().unwrap();
    let mut renderer = gpu::Renderer::new(&gpu.0);
    let size = [1280, 720];
    let reference = Case {
        params: vms_vehicle::ioniq5(),
        ..Case::default()
    };
    let mut shoot = |name: &str, scene: &Scene, case: &Case, sample: &Sample| {
        let pixels = picture(&gpu, &mut renderer, scene, case, sample, size);
        album.add(name, size, &pixels);
    };
    for (look, mu) in [("dry", 0.95), ("wet", 0.6), ("snow", 0.3), ("ice", 0.15)] {
        let case = with_mu(reference.clone(), mu);
        let (mut scene, samples) = ready(&case);
        scene.set_map(Some(&town()));
        scene.set_view(View::Chase);
        shoot(&format!("map-{look}-chase"), &scene, &case, &samples[0]);
        scene.camera.distance = 45.0;
        scene.camera.elevation = 0.55;
        scene.camera.target.x = 25.0;
        shoot(&format!("map-{look}-high"), &scene, &case, &samples[0]);
    }
    let (mut scene, samples) = ready(&reference);
    for (tag, azimuth, elevation, distance) in [
        ("front", 0.55, 0.12, 7.4),
        ("side", -std::f32::consts::FRAC_PI_2, 0.04, 11.0),
        ("rear", 2.5, 0.16, 7.4),
        ("nose", 0.0, 0.08, 8.0),
        ("tail", std::f32::consts::PI, 0.08, 8.0),
        ("above", 0.6, 0.7, 9.0),
    ] {
        scene.set_view(View::Orbit);
        scene.camera.azimuth = azimuth;
        scene.camera.elevation = elevation;
        scene.camera.distance = distance;
        shoot(&format!("cuv-{tag}"), &scene, &reference, &samples[0]);
    }
    scene.set_map(Some(&town()));
    scene.set_view(View::Top);
    scene.camera.distance = 200.0;
    scene.camera.target = vec3(35.0, 0.0, 0.0);
    shoot("map-top", &scene, &reference, &samples[0]);
    for (k, o) in town().obstacles.iter().enumerate() {
        scene.set_view(View::Orbit);
        let [x, y] = o.position_m.map(|v| v as f32);
        scene.camera.target = vec3(x, y, 0.45 * o.size_m[2] as f32);
        scene.camera.elevation = 0.25;
        scene.camera.distance = 5.0 + 1.2 * o.size_m[0] as f32;
        shoot(&format!("thing-{k}"), &scene, &reference, &samples[0]);
    }
    album.finish();
}

/// Every kind on the bump of the first scenario, from all presets.
#[test]
#[ignore = "writes or compares pictures"]
fn save_kinds() {
    let mut album = Album::new("kinds");
    let gpu = device().unwrap();
    let mut renderer = gpu::Renderer::new(&gpu.0);
    let size = [960, 540];
    for kind in VehicleKind::ALL {
        let mut case = Case {
            params: Design::standard(kind).params(),
            ..Case::default()
        };
        case.input.road.height_m = 0.08;
        let (mut scene, samples) = ready(&case);
        let sample = &samples[samples.partition_point(|s| s.time_s < 0.48)];
        for view in [View::Orbit, View::Side, View::Top, View::Chase] {
            scene.set_view(view);
            let pixels = picture(&gpu, &mut renderer, &scene, &case, sample, size);
            album.add(
                &format!("{}-{view:?}", kind.id()).to_lowercase(),
                size,
                &pixels,
            );
        }
    }
    album.finish();
}

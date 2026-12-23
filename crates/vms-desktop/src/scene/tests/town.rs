//! Roads and obstacles of a map.
use super::{offscreen::*, *};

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

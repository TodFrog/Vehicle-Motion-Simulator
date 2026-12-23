//! Where snow lies: on everything beside the road, never on a part of a vehicle.
use super::{offscreen::*, *};
use mesh::{Car, Kind, Mesh, Parked, STRIDE};
use vms_lab::map::{Map, Obstacle, ObstacleKind};

#[test]
fn no_part_of_a_vehicle_is_drawn_like_a_thing_beside_the_road() {
    let solid = |m: &Mesh| {
        let vertices = m.vertices.as_chunks::<STRIDE>().0;
        let count = vertices
            .iter()
            .filter(|v| v[10] == Kind::Solid as u8 as f32);
        count.count()
    };
    for (name, body) in Body::all() {
        assert_eq!(solid(&Car::new(body, [0.5; 3]).mesh), 0, "{name}");
    }
    assert_eq!(solid(&Parked::new(things::body()).mesh), 0);
    let boxes = [Obstacle::new("box".into(), ObstacleKind::Box, [0.; 2])];
    assert!(solid(&things::solids(&boxes)) > 0);
}

#[test]
fn snow_lies_on_an_obstacle_at_any_distance_from_the_car() {
    let Some(gpu) = device() else {
        eprintln!("no graphics adapter: skipped");
        return;
    };
    let size = [400, 400];
    let mut renderer = gpu::Renderer::new(&gpu.0);
    let places = [[0.0, 3.0], [0.0, 9.0]];
    let map = Map {
        obstacles: places
            .iter()
            .enumerate()
            .map(|(k, &at)| Obstacle::new(format!("box-{k}"), ObstacleKind::Box, at))
            .collect(),
        ..Map::default()
    };
    // Colour of the upper side of both boxes, seen from straight above
    let mut tops = |mu: f64| {
        let case = with_mu(Case::default(), mu);
        let (mut scene, samples) = ready(&case);
        scene.set_map(Some(&map));
        scene.set_view(View::Top);
        scene.camera.target = vec3(0.0, 6.0, 0.0);
        scene.camera.distance = 10.0 / (0.5 * scene.camera.fov).tan();
        let pixels = picture(&gpu, &mut renderer, &scene, &case, &samples[0], size);
        places.map(|[x, y]| {
            let (c, r) = (0.5 + x as f32 / 20.0, 0.5 - (y as f32 - 6.0) / 20.0);
            mean(&pixels, size, [c - 0.01, c + 0.01], [r - 0.01, r + 0.01])
        })
    };
    let apart = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).abs()).sum::<f32>();
    let ([near, far], [bare, _]) = (tops(0.3), tops(0.95));
    assert!(apart(far, bare) > 60.0, "{far:?} {bare:?}");
    assert!(apart(near, far) < 20.0, "{near:?} {far:?}");
}

//! Every vehicle is drawn in its listed size and fits the views.
use super::*;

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

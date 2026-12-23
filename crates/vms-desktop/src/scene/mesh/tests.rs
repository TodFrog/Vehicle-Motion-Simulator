use super::{
    skin::{body_point, curve, stations},
    *,
};
use crate::scene::body::Body;
use vms_vehicle::VehicleKind;

fn check(mesh: &Mesh) {
    let count = (mesh.vertices.len() / STRIDE) as u32;
    assert!(mesh.vertices.iter().all(|v| v.is_finite()));
    assert!(mesh.indices.iter().all(|&i| i < count));
    for v in mesh.vertices.as_chunks::<STRIDE>().0 {
        assert!((Vec3::new(v[3], v[4], v[5]).length() - 1.0).abs() < 1e-3);
    }
}

#[test]
fn geometry_is_finite_and_indexed() {
    check(&Library::new().mesh);
    check(&Parked::new(Body::of(VehicleKind::Sedan)).mesh);
    for (kind, b) in Body::all() {
        let car = Car::new(b, [0.4; 3]);
        check(&car.mesh);
        for v in car.mesh.vertices.as_chunks::<STRIDE>().0 {
            assert!(v[0] > b.tail - 0.2 && v[0] < b.nose + 0.2, "{kind:?} {v:?}");
            assert!(v[1].abs() < b.half_width() + 0.25, "{kind:?} {v:?}");
            assert!(v[2] > 0.08 && v[2] < b.height() + 0.08, "{kind:?} {v:?}");
            // Seats and dashboard stay below the skin; the cargo bed is open.
            let (x, y, z) = (v[0], v[1].abs(), v[2]);
            let belt = curve(b.belt, x) + 0.03;
            if v[10] == Kind::Cabin as u32 as f32 && z > belt && x > b.look[8][1].max(-4.0) {
                let edge = curve(b.top, x) - curve(b.crown, x);
                let (roof, base) = (curve(b.roof, x), curve(b.width, x) - curve(b.inset, x));
                let side = ((y - roof) / (base - roof)).clamp(0.0, 1.0);
                assert!(z < mix(edge, belt, side), "{kind:?} {x} {y} {z}");
            }
        }
    }
}

#[test]
fn shoulders_stay_below_the_roof_and_bonnet_edges() {
    for (kind, b) in Body::all() {
        // The nose curls under on purpose; everywhere else an overlap would fold the skin.
        for k in 0..=400 {
            let x = mix(b.ends[0], 1.5, k as f32 / 400.0);
            let gap = curve(b.top, x) - curve(b.crown, x) - curve(b.belt, x) - 0.03;
            assert!(gap > 0.0, "{kind:?} {x} {gap}");
        }
    }
}

#[test]
fn body_covers_the_tyres() {
    for (kind, b) in Body::all() {
        let rows = stations(b);
        let widest = |x: f32| {
            (0..rows.len() * 4 - 3)
                .flat_map(|u| (0..90).map(move |v| (u, v)))
                .map(|(u, v)| body_point(&rows, u as f32 / 4.0, v as f32 / 5.0).0)
                .filter(|p| (p.x - x).abs() < 0.05)
                .map(|p| p.y)
                .fold(0.0, f32::max)
        };
        let tyre = 0.5 * b.track + 0.1125 * Body::tyre(b.listed.wheel_width_m);
        for axle in b.axle {
            assert!(widest(axle) > tyre, "{kind:?}: {} {tyre}", widest(axle));
        }
        assert!(b.arch > b.wheel_radius + 0.04);
        assert_eq!(
            b.look[0],
            [b.axle[0], b.axle[1], b.wheel_radius, b.arch],
            "{kind:?}"
        );
        assert_eq!(b.look[10][..2], [b.nose, b.tail], "{kind:?}");
    }
}

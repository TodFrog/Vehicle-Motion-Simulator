//! The picture follows the friction, the sides, the time and the other vehicles.
use super::{offscreen::*, *};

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

//! The drawn bump lies where the model lifts the wheels.
use super::*;
use crate::scene::bump::edges;
use vms_vehicle::Input;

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
            let (right, left) = edges(&params, &input.road, &state, true);
            assert!(right < wheel(y) && wheel(y) < left);
            assert!(!(right < wheel(-y) && wheel(-y) < left));
        }
    }
}

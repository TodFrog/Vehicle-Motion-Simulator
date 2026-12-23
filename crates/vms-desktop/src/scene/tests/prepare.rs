//! What the scene derives from a whole run.
use super::*;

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

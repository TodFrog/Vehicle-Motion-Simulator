//! The surface of a road table.
use super::*;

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
    let text = include_str!("../../../../../examples/full/rough.json");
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

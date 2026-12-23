//! Where the camera may go.
use super::*;

#[test]
fn the_camera_stays_above_every_bump() {
    let mut case = Case::default();
    for height in [0.0, 0.15] {
        case.input.road.height_m = height;
        let (mut scene, samples) = ready(&case);
        scene.set_view(View::Top);
        scene.camera.orbit(0.0, -1e4);
        scene.camera.zoom(1e4, FARTHEST);
        let frame = pose::frame(&scene.pose(&case, &samples[0]), &scene.camera, 1.5);
        let above = frame.eye.z - height as f32;
        assert!(above > 0.11, "{above} m above {height} m");
    }
}

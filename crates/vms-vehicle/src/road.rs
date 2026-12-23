use crate::{Input, Params, Track};
use std::f64::consts::PI;

/// Height and slope along global x of the raised-cosine bump under wheel `i`.
pub(crate) fn bump(params: &Params, input: &Input, i: usize, x: f64) -> (f64, f64) {
    let bump = &input.road;
    let hit = match bump.track {
        Track::Both => true,
        Track::Left => matches!(i, 0 | 2),
        Track::Right => matches!(i, 1 | 3),
    };
    let along = x - params.a_m - bump.front_distance_m;
    if !hit || along <= 0.0 || along >= bump.length_m {
        return (0.0, 0.0);
    }
    let wave = 2.0 * PI / bump.length_m;
    let (sin, cos) = (wave * along).sin_cos();
    let amplitude = 0.5 * bump.height_m;
    (amplitude * (1.0 - cos), amplitude * wave * sin)
}

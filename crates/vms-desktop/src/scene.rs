//! Animated 3D view of the vehicle on the test road.
//! The scene is rendered offscreen with its own depth buffer and shown as an egui image.
mod gpu;
mod mesh;
mod pose;

use eframe::{egui, egui_wgpu::RenderState};
use glam::vec3;
use pose::{Camera, Pose};
use vms_vehicle::{Input, Params, State, Track, idx};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Orbit,
    Side,
    Top,
    Chase,
}

impl View {
    fn camera(self) -> Camera {
        use std::f32::consts::{FRAC_PI_2, PI};
        match self {
            View::Orbit => Camera {
                azimuth: -0.95,
                elevation: 0.145,
                distance: 7.4,
                fov: 0.47,
                target: vec3(0.50, 0.0, 0.76),
                follow_yaw: false,
            },
            View::Side => Camera {
                azimuth: -FRAC_PI_2,
                elevation: 0.055,
                distance: 11.0,
                fov: 0.35,
                target: vec3(0.3, 0.0, 0.62),
                follow_yaw: false,
            },
            View::Top => Camera {
                azimuth: -FRAC_PI_2,
                elevation: FRAC_PI_2,
                distance: 15.0,
                fov: 0.42,
                target: vec3(0.6, 0.0, 0.0),
                follow_yaw: false,
            },
            View::Chase => Camera {
                azimuth: PI,
                elevation: 0.20,
                distance: 7.6,
                fov: 0.62,
                target: vec3(0.9, 0.0, 0.75),
                follow_yaw: true,
            },
        }
    }
}

struct Gpu {
    state: RenderState,
    renderer: gpu::Renderer,
    texture: Option<egui::TextureId>,
    drawn: Option<gpu::Frame>,
}

pub struct Scene {
    gpu: Option<Gpu>,
    view: View,
    camera: Camera,
    band: (f32, f32),
    pub schematic_road: bool,
}

impl Scene {
    /// Without a wgpu render state the scene only fills its rectangle with a flat colour.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let gpu = cc.wgpu_render_state.clone().map(|state| Gpu {
            renderer: gpu::Renderer::new(&state.device),
            state,
            texture: None,
            drawn: None,
        });
        Self {
            gpu,
            view: View::Orbit,
            camera: View::Orbit.camera(),
            band: (-2.2, 2.2),
            schematic_road: false,
        }
    }

    /// Selects a preset and discards manual camera changes.
    pub fn set_view(&mut self, view: View) {
        self.view = view;
        self.camera = view.camera();
    }

    /// Resolve one static mesh from the *whole* trace, never from a playback
    /// frame. A one-sided track is assigned to wheels by the solver. If the
    /// paths overlap the same world coordinates, no static rectangle can
    /// represent the input exactly. Surface this explicitly in the viewport.
    pub fn prepare(&mut self, case: &vms_runner::full::Case, samples: &[vms_runner::full::Sample]) {
        let p = &case.params;
        let u = &case.input;
        self.schematic_road = false;
        self.band = strip(p, u, &samples[0].state);
        if u.road.track == Track::Both
            || u.road.height_m == 0.
            || (u.controls.front_steer_deg == 0. && u.controls.rear_steer_deg == 0.)
        {
            return;
        }
        let start = p.a_m + u.road.front_distance_m;
        let end = start + u.road.length_m;
        let mut near = [f64::INFINITY; 2];
        let mut far = [f64::NEG_INFINITY; 2];
        for sample in samples {
            let s = &sample.state;
            let (sn, cs) = s[idx::YAW].sin_cos();
            for axle in [p.a_m, -p.b_m] {
                for (i, side) in [0.5 * p.track_m, -0.5 * p.track_m].into_iter().enumerate() {
                    let x = s[idx::X] + axle * cs - side * sn;
                    if (start..=end).contains(&x) {
                        let y = s[idx::Y] + axle * sn + side * cs;
                        near[i] = near[i].min(y);
                        far[i] = far[i].max(y);
                    }
                }
            }
        }
        let id = usize::from(u.road.track == Track::Right);
        if !near[id].is_finite() {
            return;
        }
        let half = (0.5 * p.track_m + 0.4).max(2.2);
        let boundary = if far[1].is_finite() && near[0].is_finite() {
            self.schematic_road = near[0] - far[1] < 0.25;
            near[0].midpoint(far[1])
        } else if id == 0 {
            near[0] - 0.5 * p.track_m
        } else {
            far[1] + 0.5 * p.track_m
        };
        self.band = if id == 0 {
            (
                (boundary + 0.12).min(near[0] - 0.13) as f32,
                (boundary + half).max(far[0] + 0.2) as f32,
            )
        } else {
            (
                (boundary - half).min(near[1] - 0.2) as f32,
                (boundary - 0.12).max(far[1] + 0.13) as f32,
            )
        };
    }

    /// Drag orbits, secondary or middle drag pans, scroll zooms and a double click resets the preset.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        params: &Params,
        input: &Input,
        time_s: f64,
        state: &State,
    ) {
        if !ui.is_rect_visible(rect) || rect.width() < 1.0 || rect.height() < 1.0 {
            return;
        }
        self.interact(ui, rect);
        let Some(gpu) = &mut self.gpu else {
            ui.painter()
                .rect_filled(rect, 0.0, egui::Color32::from_rgb(24, 32, 42));
            return;
        };
        let limit = gpu.state.device.limits().max_texture_dimension_2d as f32;
        let scale = ui
            .ctx()
            .pixels_per_point()
            .min(limit / rect.width().max(rect.height()));
        let size = [rect.width(), rect.height()].map(|v| (v * scale).round().max(1.0) as u32);
        let v = vehicle(params, input, time_s, state, self.band);
        let frame = pose::frame(&v, &self.camera, size[0] as f32 / size[1] as f32);
        let resized = gpu.renderer.resize(&gpu.state.device, size);
        if resized || gpu.drawn.as_ref() != Some(&frame) {
            gpu.renderer
                .render(&gpu.state.device, &gpu.state.queue, &frame);
            gpu.drawn = Some(frame);
        }
        if let (true, Some((_, view))) = (resized, gpu.renderer.output()) {
            let mut shared = gpu.state.renderer.write();
            match gpu.texture {
                Some(id) => shared.update_egui_texture_from_wgpu_texture(
                    &gpu.state.device,
                    view,
                    wgpu::FilterMode::Linear,
                    id,
                ),
                None => {
                    gpu.texture = Some(shared.register_native_texture(
                        &gpu.state.device,
                        view,
                        wgpu::FilterMode::Linear,
                    ))
                }
            }
        }
        if let Some(id) = gpu.texture {
            ui.painter().image(
                id,
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
    }

    fn interact(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let response = ui.interact(
            rect,
            ui.id().with("vehicle scene"),
            egui::Sense::click_and_drag(),
        );
        let delta = response.drag_delta();
        if response.dragged_by(egui::PointerButton::Primary) {
            self.camera.orbit(delta.x, delta.y);
        } else if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
        {
            self.camera.pan(delta.x, delta.y, rect.height());
        }
        if response.double_clicked() {
            self.set_view(self.view);
        }
        if response.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            if scroll != 0.0 {
                self.camera.zoom(scroll);
            } else if pinch != 1.0 {
                self.camera.zoom(pinch.ln() / 0.0016);
            }
        }
    }
}

/// Lateral edges of the drawn bump. The model picks wheels by vehicle side, not by global position,
/// so a steered run needs a strip that stays under the wheels the model actually lifts.
fn strip(params: &Params, input: &Input, state: &State) -> (f32, f32) {
    let half = (0.5 * params.track_m + 0.4).max(2.2);
    let steered = input.controls.front_steer_deg != 0.0 || input.controls.rear_steer_deg != 0.0;
    let (right, left) = match input.road.track {
        Track::Both => (-half, half),
        Track::Left => (0.12, half),
        Track::Right => (-half, -0.12),
    };
    let (right, left) = match (steered, input.road.track) {
        (false, _) => (right, left),
        // Reaches both edges of the paved area.
        (true, Track::Both) => (-11.2, 11.2),
        // Follow the vehicle centreline to where it meets the bump.
        (true, _) => {
            let middle = params.a_m + input.road.front_distance_m + 0.5 * input.road.length_m;
            let ahead = (middle - state[idx::X]).clamp(-params.b_m - 1.0, params.a_m + 1.0);
            let center = state[idx::Y] + ahead * state[idx::YAW].clamp(-0.8, 0.8).tan();
            (right + center, left + center)
        }
    };
    (right as f32, left as f32)
}

fn vehicle(params: &Params, input: &Input, time_s: f64, state: &State, band: (f32, f32)) -> Pose {
    let four = |start: usize| std::array::from_fn(|k| state[start + k] as f32);
    let c = &input.controls;
    // Same smooth ramp as the vehicle model.
    let u = if c.ramp_s > 0.0 {
        ((time_s - c.start_s) / c.ramp_s).clamp(0.0, 1.0)
    } else if time_s >= c.start_s {
        1.0
    } else {
        0.0
    };
    let ramp = u * u * (3.0 - 2.0 * u);
    let (right, left) = band;
    Pose {
        x: state[idx::X] as f32,
        y: state[idx::Y] as f32,
        heave: state[idx::Z] as f32,
        roll: state[idx::ROLL] as f32,
        pitch: state[idx::PITCH] as f32,
        yaw: state[idx::YAW] as f32,
        wheel_z: four(idx::WHEEL_Z),
        // Reduced in f64 so long runs keep their angular resolution.
        wheel_angle: std::array::from_fn(|k| {
            state[idx::WHEEL_ANGLE + k].rem_euclid(std::f64::consts::TAU) as f32
        }),
        front_steer: (c.front_steer_deg * ramp).to_radians() as f32,
        rear_steer: (c.rear_steer_deg * ramp).to_radians() as f32,
        front_axle: params.a_m as f32,
        rear_axle: -params.b_m as f32,
        track: params.track_m as f32,
        cg_height: params.cg_height_m as f32,
        wheel_radius: params.wheel_radius_m as f32,
        bump: [
            (params.a_m + input.road.front_distance_m) as f32,
            input.road.length_m as f32,
            input.road.height_m as f32,
            right,
            left,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_fixed_strip_matches_a_steered_one_wheel_trace() {
        use vms_runner::full;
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
                let v = vehicle(p, &case.input, sample.time_s, s, band);
                assert_eq!(v.bump[3..], [band.0, band.1]);
                let (sn, cs) = s[idx::YAW].sin_cos();
                for (i, axle) in [p.a_m, p.a_m, -p.b_m, -p.b_m].into_iter().enumerate() {
                    let y = if i % 2 == 0 {
                        p.track_m * 0.5
                    } else {
                        -p.track_m * 0.5
                    };
                    let x =
                        s[idx::X] + axle * cs - y * sn - p.a_m - case.input.road.front_distance_m;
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
        input.controls.front_steer_deg = 4.0;
        for (track, side) in [(Track::Left, 1.0_f64), (Track::Right, -1.0)] {
            input.road.track = track;
            let middle = params.a_m + input.road.front_distance_m + 0.5 * input.road.length_m;
            for (axle, yaw) in [
                (params.a_m, 0.0_f64),
                (params.a_m, 0.3),
                (-params.b_m, -0.3),
            ] {
                let mut state = [0.0; 28];
                state[idx::YAW] = yaw;
                state[idx::Y] = 3.0;
                // Put the wheel on this side at the crest.
                let y = side * 0.5 * params.track_m;
                state[idx::X] = middle - axle * yaw.cos() + y * yaw.sin();
                let wheel = |y: f64| (3.0 + axle * yaw.sin() + y * yaw.cos()) as f32;
                let (right, left) = strip(&params, &input, &state);
                assert!(right < wheel(y) && wheel(y) < left);
                assert!(!(right < wheel(-y) && wheel(-y) < left));
            }
        }
    }
}

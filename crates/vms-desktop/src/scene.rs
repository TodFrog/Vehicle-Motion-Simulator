//! Animated 3D view of the vehicle on the test road.
//! The scene is rendered offscreen with its own depth buffer and shown as an egui image.
mod body;
mod gpu;
mod mesh;
mod pose;
mod road;

use body::Body;
use eframe::{egui, egui_wgpu::RenderState};
use glam::{Vec2, Vec3, vec2, vec3};
use pose::{Camera, Pose};
use vms_runner::full::{Case, Sample};
use vms_vehicle::{Params, Road, State, Track, idx};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Orbit,
    Side,
    Top,
    Chase,
}

/// Moves and scales the camera presets, which were tuned on the sedan, to another vehicle.
#[derive(Clone, Copy, PartialEq)]
struct Framing {
    size: f32,
    middle: f32,
    height: f32,
}

impl Framing {
    fn new(params: &Params) -> Self {
        let b = Body::of(params.vehicle_kind());
        let (front, rear) = (params.a_m as f32, -params.b_m as f32);
        let (nose, tail) = (b.fit(b.nose, front, rear), b.fit(b.tail, front, rear));
        Self {
            size: ((nose - tail) / 4.72).max(b.height() / 1.6),
            middle: 0.5 * (nose + tail) + 0.28,
            height: b.height() / 1.45,
        }
    }
    fn target(&self, at: Vec3) -> Vec3 {
        vec3(at.x + self.middle, at.y, at.z * self.height)
    }
}

impl View {
    fn camera(self, framing: Framing) -> Camera {
        let mut camera = self.preset();
        camera.target = framing.target(camera.target);
        camera.distance *= framing.size;
        camera
    }
    fn preset(self) -> Camera {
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
    framing: Framing,
    band: (f32, f32),
    /// Open proving ground without any obstacle, instead of the straight road.
    open: bool,
    /// Surface of the prepared road table, if one surface can show it exactly.
    road: Option<road::Road>,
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
        let framing = Framing::new(&Params::default());
        Self {
            gpu,
            view: View::Orbit,
            camera: View::Orbit.camera(framing),
            framing,
            band: (-2.2, 2.2),
            open: false,
            road: None,
            schematic_road: false,
        }
    }

    /// Selects a preset and discards manual camera changes.
    pub fn set_view(&mut self, view: View) {
        self.view = view;
        self.camera = view.camera(self.framing);
    }

    /// Resolve one static mesh from the *whole* trace, never from a playback
    /// frame. A one-sided track is assigned to wheels by the solver. If the
    /// paths overlap the same world coordinates, no static rectangle can
    /// represent the input exactly. Surface this explicitly in the viewport.
    pub fn prepare(&mut self, case: &Case, samples: &[Sample]) {
        let p = &case.params;
        let u = &case.input;
        self.schematic_road = false;
        self.reframe(p);
        // Read the resolved angles, because steering can also follow a time program.
        let steered = samples.iter().any(|s| s.obs.steer_rad != [0.; 4]);
        // Split friction or a one-sided bump can also push the car off the 22 m wide road.
        let (low, high) = samples.iter().fold((0.0_f64, 0.0_f64), |r, s| {
            let y = s.state[idx::Y];
            (r.0.min(y), r.1.max(y))
        });
        let table = case.profile();
        // The uneven lane is narrower than the road and has cones beside it.
        let room = if table.is_some() { 1.0 } else { 7.0 };
        self.open = steered || low.min(-high) < -room;
        self.road = table.and_then(|table| {
            let width = p.vehicle_kind().size().wheel_width_m;
            road::Road::new(p, table, samples, width, self.open)
        });
        if let Some(gpu) = &mut self.gpu {
            gpu.renderer.set_road(&gpu.state.device, self.road.as_ref());
            gpu.drawn = None;
        }
        self.band = strip(p, &u.road, &samples[0].state, steered);
        if self.open && u.road.track == Track::Both {
            // The model's bump has no lateral end, so the drawn one spans the whole path.
            let margin = 4.0 + 0.05 * (high - low);
            self.band.0 = self.band.0.min((low - margin) as f32);
            self.band.1 = self.band.1.max((high + margin) as f32);
        }
        if u.road.track == Track::Both || u.road.height_m == 0. || !steered {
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

    /// Whether `show` can draw the road table of the prepared run. False without a table, and false
    /// when the left and right wheels cross each other's path or turn so far that no single surface
    /// has the heights the model used at every wheel within 1 mm.
    pub fn can_show_profile(&self) -> bool {
        self.road.is_some()
    }

    /// Keeps the user's angles and zoom while another vehicle takes the place of the old one.
    fn reframe(&mut self, params: &Params) {
        let new = Framing::new(params);
        if new != self.framing {
            let base = self.view.preset().target;
            self.camera.target += new.target(base) - self.framing.target(base);
            self.camera.distance *= new.size / self.framing.size;
            self.framing = new;
        }
    }

    /// Returns true when the vehicle was clicked. Drag orbits, secondary or middle drag pans and
    /// scroll zooms. A double click beside the vehicle resets the camera.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        case: &Case,
        sample: &Sample,
    ) -> bool {
        if !ui.is_rect_visible(rect) || rect.width() < 1.0 || rect.height() < 1.0 {
            return false;
        }
        self.reframe(&case.params);
        let road = self.road.as_ref();
        let v = Pose {
            open: self.open,
            highest: road.map_or(0.0, |r| r.highest),
            area: road.map_or([0.0; 4], |r| r.area),
            blend: road.map_or(0.0, |r| r.blend),
            ..vehicle(case, sample, self.band)
        };
        let clicked = self.interact(ui, rect, &v);
        let Some(gpu) = &mut self.gpu else {
            ui.painter()
                .rect_filled(rect, 0.0, egui::Color32::from_rgb(24, 32, 42));
            return clicked;
        };
        let limit = gpu.state.device.limits().max_texture_dimension_2d as f32;
        let scale = ui
            .ctx()
            .pixels_per_point()
            .min(limit / rect.width().max(rect.height()));
        let size = [rect.width(), rect.height()].map(|v| (v * scale).round().max(1.0) as u32);
        let kind = case.params.vehicle_kind();
        let paint = egui::Rgba::from(crate::vehicle_art::color(kind));
        gpu.renderer
            .set_vehicle(&gpu.state.device, kind, [paint.r(), paint.g(), paint.b()]);
        let frame = pose::frame(&v, &self.camera, size[0] as f32 / size[1] as f32);
        let resized = gpu.renderer.resize(&gpu.state.device, size);
        if resized || gpu.drawn.as_ref() != Some(&frame) {
            gpu.renderer.render(
                &gpu.state.device,
                &gpu.state.queue,
                &frame,
                self.road.as_ref(),
            );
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
        clicked
    }

    fn interact(&mut self, ui: &egui::Ui, rect: egui::Rect, pose: &Pose) -> bool {
        let response = ui.interact(
            rect,
            ui.id().with("vehicle scene"),
            egui::Sense::click_and_drag(),
        );
        // Buttons drawn over the scene take the pointer first, so it is not reported here.
        let over = |at: Option<egui::Pos2>| {
            at.is_some_and(|at| {
                let frame = pose::frame(pose, &self.camera, rect.aspect_ratio());
                pose::hit(pose, &frame, screen(rect, at))
            })
        };
        let clicked = response.clicked() && over(response.interact_pointer_pos());
        let beside = response.double_clicked() && !clicked;
        if response.hovered() && !response.dragged() && over(response.hover_pos()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let delta = response.drag_delta();
        if response.dragged_by(egui::PointerButton::Primary) {
            self.camera.orbit(delta.x, delta.y);
        } else if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
        {
            self.camera.pan(delta.x, delta.y, rect.height());
        }
        if beside {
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
        clicked
    }
}

/// Position in the rectangle from -1 to 1, right and up.
fn screen(rect: egui::Rect, at: egui::Pos2) -> Vec2 {
    let p = (at - rect.center()) / (0.5 * rect.size());
    vec2(p.x, -p.y)
}

/// Lateral edges of the drawn bump. The model picks wheels by vehicle side, not by global position,
/// so a steered run needs a strip that stays under the wheels the model actually lifts.
fn strip(params: &Params, road: &Road, state: &State, steered: bool) -> (f32, f32) {
    let half = (0.5 * params.track_m + 0.4).max(2.2);
    let (right, left) = match road.track {
        Track::Both => (-half, half),
        Track::Left => (0.12, half),
        Track::Right => (-half, -0.12),
    };
    let (right, left) = match (steered, road.track) {
        (false, _) => (right, left),
        // `prepare` widens this to the driven path.
        (true, Track::Both) => (-11.2, 11.2),
        // Follow the vehicle centreline to where it meets the bump.
        (true, _) => {
            let middle = params.a_m + road.front_distance_m + 0.5 * road.length_m;
            let ahead = (middle - state[idx::X]).clamp(-params.b_m - 1.0, params.a_m + 1.0);
            let center = state[idx::Y] + ahead * state[idx::YAW].clamp(-0.8, 0.8).tan();
            (right + center, left + center)
        }
    };
    (right as f32, left as f32)
}

fn vehicle(case: &Case, sample: &Sample, band: (f32, f32)) -> Pose {
    let (params, road, state) = (&case.params, &case.input.road, &sample.state);
    let four = |start: usize| std::array::from_fn(|k| state[start + k] as f32);
    let kind = params.vehicle_kind();
    let (right, left) = band;
    Pose {
        body: Body::of(kind),
        tyre: Body::tyre(kind),
        open: false,
        highest: 0.0,
        area: [0.0; 4],
        blend: 0.0,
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
        steer: sample.obs.steer_rad.map(|a| a as f32),
        front_axle: params.a_m as f32,
        rear_axle: -params.b_m as f32,
        track: params.track_m as f32,
        cg_height: params.cg_height_m as f32,
        wheel_radius: params.wheel_radius_m as f32,
        bump: [
            (params.a_m + road.front_distance_m) as f32,
            road.length_m as f32,
            road.height_m as f32,
            right,
            left,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vms_runner::full;
    use vms_vehicle::{Input, VehicleKind};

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
                let (right, left) = strip(&params, &input.road, &state, true);
                assert!(right < wheel(y) && wheel(y) < left);
                assert!(!(right < wheel(-y) && wheel(-y) < left));
            }
        }
    }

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

    /// Runs one frame with a button over the lower left corner of the scene.
    fn click(scene: &mut Scene, ctx: &egui::Context, case: &Case, at: egui::Pos2) -> [bool; 2] {
        let sample = full::preview(case).unwrap()[0];
        let mut result = [false; 2];
        let time = ctx.input(|i| i.time) + 2.0;
        for (step, pressed) in [None, Some(true), Some(false)].into_iter().enumerate() {
            let mut events = vec![egui::Event::PointerMoved(at)];
            events.extend(pressed.map(|pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }));
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 500.0),
                )),
                time: Some(time + step as f64 * 0.05),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let rect = ctx.screen_rect();
                    result[0] |= scene.show(ui, rect, case, &sample);
                    let button = egui::Rect::from_center_size(rect.center(), egui::vec2(40., 20.));
                    let over = ui.interact(button, ui.id().with("over"), egui::Sense::click());
                    result[1] |= over.clicked();
                });
            });
        }
        result
    }

    #[test]
    fn only_a_click_on_the_visible_vehicle_selects_it() {
        let ctx = egui::Context::default();
        let mut scene = Scene::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
        let case = Case::default();
        for view in [View::Orbit, View::Side, View::Top, View::Chase] {
            scene.set_view(view);
            let mut at = |x, y| click(&mut scene, &ctx, &case, egui::pos2(x, y));
            assert_eq!(at(400.0, 300.0), [true, false], "{view:?}");
            assert_eq!(at(400.0, 250.0), [false, true], "{view:?} button");
            assert_eq!(at(15.0, 15.0), [false, false], "{view:?} background");
        }
    }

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

    /// Case with a road table made of the given components.
    fn uneven(components: &str, controls: &str) -> Case {
        let text = include_str!("../../../examples/full/contact.json");
        let mut json: serde_json::Value = serde_json::from_str(text).unwrap();
        json["road"]["components"] = serde_json::from_str(components).unwrap();
        json["controls"] = serde_json::from_str(controls).unwrap();
        full::parse(json.to_string().as_bytes()).unwrap()
    }
    const HOLE: &str = r#"[{"kind":"trapezoid","start_m":2,"rise_m":0.65,"plateau_m":1.2,"fall_m":0.65,"heights_m":[-0.12,-0.12]}]"#;
    const LEFT_UP: &str = r#"[{"kind":"trapezoid","start_m":2,"rise_m":0.65,"plateau_m":0.6,"fall_m":0.65,"heights_m":[0.085,-0.035]}]"#;

    fn ready(case: &Case) -> (Scene, Vec<Sample>) {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut scene = Scene::new(&cc);
        let samples = full::preview(case).unwrap();
        scene.prepare(case, &samples);
        (scene, samples)
    }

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
        let text = include_str!("../../../examples/full/rough.json");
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
}

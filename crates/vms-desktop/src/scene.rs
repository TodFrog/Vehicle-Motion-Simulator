//! Animated 3D view of the vehicle on the test road.
//! The scene is rendered offscreen with its own depth buffer and shown as an egui image.
mod body;
mod gpu;
mod map;
mod mesh;
mod other;
mod pose;
mod road;
mod surface;
mod things;

use body::Body;
use eframe::{egui, egui_wgpu::RenderState};
use glam::{Vec2, Vec3, vec2, vec3, vec4};
use pose::{Camera, Pose};
use vms_runner::full::{Case, Sample};
use vms_vehicle::{Params, Road, State, Track, VehicleKind, idx};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Orbit,
    Side,
    Top,
    Chase,
}

/// Most vehicles drawn besides the simulated one.
pub const MAX_ACTORS: usize = gpu::ACTORS;

/// Another vehicle on the road. It is only drawn and has no effect on the simulation.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Actor {
    pub kind: VehicleKind,
    /// World position of the middle of the bottom of its outer box, on the ground, m. This is
    /// neither the centre of gravity nor the middle between the axles.
    pub position_m: [f64; 3],
    /// World heading, rad, positive to the left.
    pub yaw_rad: f64,
    /// Length, width and height of the outer box, m. The drawn body fills it; only the door
    /// mirrors stand out at the sides.
    pub size_m: [f64; 3],
}

/// Forward-looking sensor on the simulated vehicle.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sensor {
    /// Forward, left and up from the ground below the centre of gravity, m.
    pub origin_m: [f64; 3],
    /// Direction relative to the vehicle heading, rad, positive to the left.
    pub yaw_rad: f64,
    /// Half of the horizontal field of view, rad, up to pi.
    pub half_angle_rad: f64,
    pub range_m: f64,
}

/// Names of the road drawn left and right of the vehicle, by the same rule as the picture.
pub fn surface_names(case: &Case, time_s: f64) -> [&'static str; 2] {
    surface::covers(case, time_s).map(surface::name)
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
        let b = Body::for_params(params);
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
    drawn: Option<Drawn>,
}

/// Everything that decides the picture of one moment.
#[derive(Clone, PartialEq)]
struct Drawn {
    frame: gpu::Frame,
    trail: [std::ops::Range<u32>; 4],
    actors: Vec<(VehicleKind, gpu::Frame)>,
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
    /// Line between the two sides of a road with different friction.
    divide: Option<surface::Divide>,
    trail: Option<surface::Trail>,
    /// The left and right wheels cross each other's path, so the two sides are drawn beside the
    /// moving vehicle and not at fixed places.
    pub schematic_grip: bool,
    /// Draws falling rain and snow.
    pub precipitation: bool,
    actors: Vec<Actor>,
    sensor: Option<Sensor>,
    /// Shown map, kept to notice changes.
    map: Option<vms_lab::map::Map>,
}

/// Longest distance of the camera from the vehicle, m. A map needs a wider look around.
const FARTHEST: f32 = 60.0;
const FARTHEST_ON_MAP: f32 = 240.0;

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
            divide: None,
            trail: None,
            schematic_grip: false,
            precipitation: true,
            actors: Vec::new(),
            sensor: None,
            map: None,
        }
    }

    /// Roads and fixed obstacles around the vehicle, in the coordinates of the simulation, or none.
    /// Call it once after `prepare` and after an edit. An unchanged map costs only a comparison, and
    /// a map that is not valid is not drawn.
    pub fn set_map(&mut self, map: Option<&vms_lab::map::Map>) {
        let map = map.filter(|m| m.validate().is_ok());
        if self.map.as_ref() == map {
            return;
        }
        self.map = map.cloned();
        self.camera.distance = self.camera.distance.min(self.farthest());
        if let Some(gpu) = &mut self.gpu {
            upload(&mut gpu.renderer, &gpu.state.device, map);
            gpu.drawn = None;
        }
    }

    fn farthest(&self) -> f32 {
        if self.map.is_some() {
            FARTHEST_ON_MAP
        } else {
            FARTHEST
        }
    }

    /// Vertical field of view, degrees.
    pub fn field_of_view(&self) -> f32 {
        self.camera.fov.to_degrees()
    }

    /// Sets the vertical field of view from 20 to 90 degrees. `set_view` restores the preset.
    pub fn set_field_of_view(&mut self, degrees: f32) {
        if degrees.is_finite() {
            self.camera.fov = degrees.clamp(20.0, 90.0).to_radians();
        }
    }

    /// Other vehicles at the shown moment. Draws the first `MAX_ACTORS`; an empty slice removes
    /// all. Entries that are not finite or have no size are left out.
    pub fn set_actors(&mut self, actors: &[Actor]) {
        self.actors.clear();
        let finite = |a: &&Actor| {
            a.position_m.iter().all(|v| v.is_finite())
                && a.yaw_rad.is_finite()
                && a.size_m.iter().all(|v| v.is_finite() && *v > 0.0)
        };
        self.actors
            .extend(actors.iter().filter(finite).take(MAX_ACTORS));
    }

    /// Shows the area a sensor covers, or removes it.
    pub fn set_sensor(&mut self, sensor: Option<Sensor>) {
        self.sensor = sensor.filter(|s| {
            s.origin_m.iter().all(|v| v.is_finite())
                && s.yaw_rad.is_finite()
                && s.half_angle_rad > 0.0
                && s.range_m > 0.0
                && s.range_m.is_finite()
        });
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
            let width = p.vehicle_size().wheel_width_m;
            road::Road::new(p, table, samples, width, self.open)
        });
        self.divide = surface::Divide::new(case, samples);
        self.schematic_grip = self.divide.as_ref().is_some_and(|d| !d.exact);
        let trail = surface::Trail::new(p, samples, p.vehicle_size().wheel_width_m);
        if let Some(gpu) = &mut self.gpu {
            gpu.renderer.set_road(&gpu.state.device, self.road.as_ref());
            gpu.renderer.set_trail(&gpu.state.device, &trail);
            gpu.drawn = None;
        }
        self.trail = Some(trail);
        let Some(first) = samples.first() else {
            self.band = (-2.2, 2.2);
            return;
        };
        self.band = strip(p, &u.road, &first.state, steered);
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
        let v = self.pose(case, sample);
        let clicked = self.interact(ui, rect, &v);
        let Some(gpu) = &self.gpu else {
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
        let now = self.moment(case, sample, &v, size[0] as f32 / size[1] as f32);
        let Some(gpu) = &mut self.gpu else {
            return clicked;
        };
        let resized = gpu.renderer.resize(&gpu.state.device, size);
        if resized || gpu.drawn.as_ref() != Some(&now) {
            let (device, queue) = (&gpu.state.device, &gpu.state.queue);
            draw(
                &mut gpu.renderer,
                device,
                queue,
                case,
                &now,
                self.road.as_ref(),
            );
            gpu.drawn = Some(now);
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

    fn pose(&self, case: &Case, sample: &Sample) -> Pose {
        let road = self.road.as_ref();
        Pose {
            // The scenery beside the straight road would stand on the roads of a map.
            open: self.open || self.map.is_some(),
            highest: road.map_or(0.0, |r| r.highest),
            area: road.map_or([0.0; 4], |r| r.area),
            blend: road.map_or(0.0, |r| r.blend),
            ..vehicle(case, sample, self.band)
        }
    }

    fn moment(&self, case: &Case, sample: &Sample, v: &Pose, aspect: f32) -> Drawn {
        let mut frame = pose::frame(v, &self.camera, aspect);
        frame.road.w = f32::from(u8::from(self.map.is_some()));
        let covers = surface::covers(case, sample.time_s);
        // The sky follows the road only when both sides agree; split friction is a test track.
        let [wet, snow, _] = std::array::from_fn(|k| covers[0][k].min(covers[1][k]));
        let fall = f32::from(u8::from(self.precipitation));
        // Reduced so that long runs keep an even motion.
        let time = sample.time_s.rem_euclid(4096.0) as f32;
        let covered = covers != [[0.0; 3]; 2];
        // A dry road does not depend on time, so a standing picture is not drawn again.
        frame.weather = vec4(
            (wet + snow).min(1.0),
            wet * fall,
            snow * fall,
            if covered { time } else { 0.0 },
        );
        frame.cover = covers.map(|c| Vec3::from(c).extend(0.0));
        if let (true, Some(d)) = (covers[0] != covers[1], &self.divide) {
            frame.divide = vec4(d.start, d.step, if d.exact { 1.0 } else { 2.0 }, 0.0);
            frame.middle = d.y;
        }
        frame.paint = Vec3::from(paint(case.params.vehicle_kind())).extend(1.0);
        if let Some(s) = &self.sensor {
            let (sin, cos) = v.yaw.sin_cos();
            let [x, y, z] = s.origin_m.map(|v| v as f32);
            let at = vec2(v.x + x * cos - y * sin, v.y + x * sin + y * cos);
            frame.sensor = at.extend(z).extend(s.range_m as f32);
            let half = s.half_angle_rad.min(std::f64::consts::PI) as f32;
            // Above every bump, so the area is never cut by the road.
            let bump = case.input.road.height_m.max(0.0) as f32;
            let height = v.highest.max(bump) + 0.02;
            frame.sweep = vec4(v.yaw + s.yaw_rad as f32, half, height, 0.0);
        }
        for (k, a) in self.actors.iter().enumerate() {
            [frame.other[k], frame.extent[k]] = other::outline(a);
        }
        let actors = self
            .actors
            .iter()
            .map(|a| (a.kind, other::frame(a, &frame)))
            .collect();
        let trail = self.trail.as_ref().filter(|_| covered);
        Drawn {
            frame,
            trail: trail.map_or([const { 0..0 }; 4], |t| t.parts(sample.time_s)),
            actors,
        }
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
            let most = self.farthest();
            if scroll != 0.0 {
                self.camera.zoom(scroll, most);
            } else if pinch != 1.0 {
                self.camera.zoom(pinch.ln() / 0.0016, most);
            }
        }
        clicked
    }
}

fn paint(kind: VehicleKind) -> [f32; 3] {
    let c = egui::Rgba::from(crate::vehicle_art::color(kind));
    [c.r(), c.g(), c.b()]
}

/// Paint of the other vehicles, unlike any simulated one.
const OTHER_PAINT: [f32; 3] = [0.62, 0.36, 0.015];

/// Prepares a valid map for drawing, or removes the last one.
fn upload(renderer: &mut gpu::Renderer, device: &wgpu::Device, map: Option<&vms_lab::map::Map>) {
    let layout = map.map(map::Layout::new);
    let place = layout.as_ref().zip(map);
    renderer.set_map(
        device,
        place.map(|(layout, map)| (layout, &map.obstacles[..])),
    );
}

fn draw(
    renderer: &mut gpu::Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    case: &Case,
    now: &Drawn,
    road: Option<&road::Road>,
) {
    let color = paint(case.params.vehicle_kind());
    renderer.set_vehicle(device, Body::for_params(&case.params), color);
    let kinds: Vec<_> = now.actors.iter().map(|a| a.0).collect();
    renderer.set_others(device, &kinds, OTHER_PAINT);
    let moving = gpu::Moving {
        road,
        trail: now.trail.clone(),
        actors: &now.actors,
    };
    renderer.render(device, queue, &now.frame, &moving);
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
    let (right, left) = band;
    Pose {
        body: Body::for_params(params),
        tyre: Body::tyre(params.vehicle_size().wheel_width_m),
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
    use vms_vehicle::{Input, VehicleKind, catalog::Design};

    /// Waits for the graphics driver without another dependency.
    fn wait<T>(work: impl Future<Output = T>) -> T {
        let mut work = std::pin::pin!(work);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            match work.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(value) => return value,
                std::task::Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::default();
        let adapter = wait(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))?;
        eprintln!("{}", adapter.get_info().name);
        wait(adapter.request_device(&Default::default(), None)).ok()
    }

    /// Draws one moment without a window and returns its pixels.
    fn picture(
        gpu: &(wgpu::Device, wgpu::Queue),
        renderer: &mut gpu::Renderer,
        scene: &Scene,
        case: &Case,
        sample: &Sample,
        [w, h]: [u32; 2],
    ) -> Vec<u8> {
        let (device, queue) = gpu;
        renderer.set_road(device, scene.road.as_ref());
        renderer.set_trail(device, scene.trail.as_ref().unwrap());
        upload(renderer, device, scene.map.as_ref());
        renderer.resize(device, [w, h]);
        let v = scene.pose(case, sample);
        let now = scene.moment(case, sample, &v, w as f32 / h as f32);
        draw(renderer, device, queue, case, &now, scene.road.as_ref());
        let row = (w * 4).next_multiple_of(256);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            renderer.output().unwrap().0.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.unwrap());
        let _ = device.poll(wgpu::Maintain::Wait);
        let data = buffer.slice(..).get_mapped_range();
        data.chunks(row as usize)
            .flat_map(|line| line[..(w * 4) as usize].iter().copied())
            .collect()
    }

    fn save(path: &std::path::Path, [w, h]: [u32; 2], pixels: &[u8]) {
        let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        let mut png = png::Encoder::new(file, w, h);
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        let mut out = png.write_header().unwrap();
        out.write_image_data(pixels).unwrap();
    }

    #[test]
    #[ignore = "measures the graphics card"]
    fn time_pictures() {
        let (device, queue) = device().unwrap();
        let mut renderer = gpu::Renderer::new(&device);
        let size = [1500, 900];
        let run = |renderer: &mut gpu::Renderer, scene: &Scene, case: &Case, s: &Sample| {
            let mut times: Vec<f64> = (0..240)
                .map(|_| {
                    let start = std::time::Instant::now();
                    let v = scene.pose(case, s);
                    let now = scene.moment(case, s, &v, 1500.0 / 900.0);
                    draw(renderer, &device, &queue, case, &now, None);
                    let _ = device.poll(wgpu::Maintain::Wait);
                    start.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            times.drain(..40);
            times.sort_by(f64::total_cmp);
            times[times.len() / 2]
        };
        for round in 0..3 {
            for mu in [0.95, 0.6, 0.3, 0.15] {
                let case = with_mu(Case::default(), mu);
                let (mut scene, samples) = ready(&case);
                let s = &samples[samples.len() / 2];
                scene.set_view(View::Chase);
                renderer.set_trail(&device, scene.trail.as_ref().unwrap());
                renderer.resize(&device, size);
                let alone = run(&mut renderer, &scene, &case, s);
                let four = [12.0, 24.0, 36.0, 48.0];
                scene.set_actors(&four.map(|x| lead(&case, s, VehicleKind::Suv, x, 0.0)));
                let all = run(&mut renderer, &scene, &case, s);
                eprintln!("round {round} mu {mu}: {alone:.2} ms, with 4 vehicles {all:.2} ms");
            }
        }
    }

    fn scenario(id: &str, kind: VehicleKind) -> Case {
        let one = full::scenarios::find(id).unwrap();
        let mut base = Case {
            params: Design::standard(kind).params(),
            ..Case::default()
        };
        base.input.speed_kmh = one.speed_kmh;
        base.duration_us = one.duration_us;
        full::scenarios::apply(one, &base).unwrap()
    }

    fn with_mu(mut case: Case, mu: f64) -> Case {
        case.params.mu = mu;
        case
    }

    fn lead(case: &Case, sample: &Sample, kind: VehicleKind, gap: f64, left: f64) -> Actor {
        let s = &sample.state;
        let front = 0.5 * (case.params.a_m - case.params.b_m);
        let size = kind.size();
        Actor {
            kind,
            position_m: [s[idx::X] + front + gap, s[idx::Y] + left, 0.0],
            yaw_rad: 0.0,
            size_m: [size.length_m, size.width_m, size.height_m],
        }
    }

    /// Any valid frame, to place other vehicles in.
    pub fn blank_frame() -> gpu::Frame {
        let case = Case::default();
        let (scene, samples) = ready(&case);
        pose::frame(&scene.pose(&case, &samples[0]), &scene.camera, 1.6)
    }

    /// Draws the edges of the given box over a picture, to compare them with the vehicle.
    fn trace_box(pixels: &mut [u8], [w, h]: [u32; 2], frame: &gpu::Frame, actor: &Actor) {
        let half = actor.size_m.map(|v| 0.5 * v as f32);
        let place = glam::Mat4::from_translation(Vec3::from(actor.position_m.map(|v| v as f32)))
            * glam::Mat4::from_rotation_z(actor.yaw_rad as f32);
        let corner = |k: usize| {
            let sign = |bit: usize| if k >> bit & 1 == 1 { 1.0 } else { -1.0 };
            let p = vec3(
                sign(0) * half[0],
                sign(1) * half[1],
                (sign(2) + 1.0) * half[2],
            );
            frame.view_proj * place * p.extend(1.0)
        };
        for k in 0..8 {
            for bit in (0..3).filter(|bit| k >> bit & 1 == 0) {
                let (a, b) = (corner(k), corner(k | 1 << bit));
                for step in 0..=2000 {
                    let p = a.lerp(b, step as f32 / 2000.0);
                    let x = (0.5 + 0.5 * p.x / p.w) * w as f32;
                    let y = (0.5 - 0.5 * p.y / p.w) * h as f32;
                    if p.w > 0.0 && x >= 0.0 && y >= 0.0 && x < w as f32 && y < h as f32 {
                        let at = ((y as u32 * w + x as u32) * 4) as usize;
                        pixels[at..at + 3].copy_from_slice(&[255, 0, 200]);
                    }
                }
            }
        }
    }

    /// Other vehicles with the box they must fill: set VMS_SCENE_OUT to an existing folder.
    #[test]
    #[ignore = "writes pictures"]
    fn save_sizes() {
        let out = std::path::PathBuf::from(std::env::var_os("VMS_SCENE_OUT").unwrap());
        let gpu = device().unwrap();
        let mut renderer = gpu::Renderer::new(&gpu.0);
        let size = [960, 540];
        let case = Case::default();
        let (mut scene, samples) = ready(&case);
        let sample = &samples[0];
        for (name, kind, size_m) in [
            ("bus", VehicleKind::Minivan, [12.0, 2.55, 3.2]),
            ("low", VehicleKind::Sport, [4.4, 1.9, 1.05]),
            ("flat", VehicleKind::Sedan, [12.0, 2.5, 1.0]),
            ("tall", VehicleKind::Hatchback, [2.5, 1.5, 1.9]),
            ("truck", VehicleKind::Pickup, [12.0, 2.5, 3.0]),
            ("suv", VehicleKind::Suv, [4.8, 1.9, 1.7]),
        ] {
            let mut actor = lead(&case, sample, kind, 0.0, 5.0);
            actor.size_m = size_m;
            scene.set_actors(&[actor]);
            let long = size_m[0].max(4.5) as f32;
            for (view, tag) in [(View::Orbit, "orbit"), (View::Side, "side")] {
                scene.set_view(view);
                scene.camera.azimuth = if tag == "side" {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.8
                };
                scene.camera.elevation = if tag == "side" { 0.03 } else { 0.25 };
                scene.camera.target.y = 5.0;
                scene.camera.distance = long * if tag == "side" { 1.9 } else { 2.0 };
                let mut pixels = picture(&gpu, &mut renderer, &scene, &case, sample, size);
                let v = scene.pose(&case, sample);
                let frame = pose::frame(&v, &scene.camera, size[0] as f32 / size[1] as f32);
                trace_box(&mut pixels, size, &frame, &actor);
                save(&out.join(format!("size-{name}-{tag}.png")), size, &pixels);
            }
        }
    }

    /// Mean of red, green and blue over a part of the picture given in fractions.
    fn mean(pixels: &[u8], [w, h]: [u32; 2], x: [f32; 2], y: [f32; 2]) -> [f32; 3] {
        let mut sum = [0.0; 3];
        let mut count = 0.0;
        for r in (y[0] * h as f32) as u32..(y[1] * h as f32) as u32 {
            for c in (x[0] * w as f32) as u32..(x[1] * w as f32) as u32 {
                let at = ((r * w + c) * 4) as usize;
                (0..3).for_each(|k| sum[k] += f32::from(pixels[at + k]));
                count += 1.0;
            }
        }
        sum.map(|v| v / count)
    }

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

    /// Pictures for review: set VMS_SCENE_OUT to an existing folder.
    #[test]
    #[ignore = "writes pictures"]
    fn save_pictures() {
        let out = std::path::PathBuf::from(std::env::var_os("VMS_SCENE_OUT").unwrap());
        let gpu = device().unwrap();
        let mut renderer = gpu::Renderer::new(&gpu.0);
        let size = [1280, 720];
        let mut shoot = |name: &str, scene: &Scene, case: &Case, t: f64| {
            let samples = full::preview(case).unwrap();
            let k = samples
                .partition_point(|s| s.time_s < t)
                .min(samples.len() - 1);
            let start = std::time::Instant::now();
            let pixels = picture(&gpu, &mut renderer, scene, case, &samples[k], size);
            eprintln!("{name} {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
            save(&out.join(format!("{name}.png")), size, &pixels);
        };
        let plain = |id| scenario(id, VehicleKind::Sedan);
        for (look, mu) in [("dry", 0.95), ("wet", 0.6), ("snow", 0.3), ("ice", 0.15)] {
            for (place, id) in [("road", "slippery-brake"), ("pad", "slippery-lane")] {
                let mut case = with_mu(plain(id), mu);
                if let Some(p) = &mut case.input.controls.program {
                    p.grip = [1.0; 2];
                }
                let (mut scene, _) = ready(&case);
                for (view, tag) in [
                    (View::Chase, "chase"),
                    (View::Orbit, "orbit"),
                    (View::Top, "top"),
                ] {
                    scene.set_view(view);
                    shoot(&format!("{look}-{place}-{tag}"), &scene, &case, 2.4);
                }
            }
            let case = with_mu(uneven(LEFT_UP, "{}"), mu);
            let (mut scene, _) = ready(&case);
            scene.set_view(View::Chase);
            shoot(&format!("{look}-uneven"), &scene, &case, 0.4);
        }
        let mut lane = plain("slippery-lane");
        lane.input.controls.program.as_mut().unwrap().grip = [0.3, 1.0];
        for (name, case) in [("split", plain("split-brake")), ("split-lane", lane)] {
            let (mut scene, _) = ready(&case);
            for (view, tag) in [(View::Chase, "chase"), (View::Top, "top")] {
                scene.set_view(view);
                shoot(&format!("{name}-{tag}"), &scene, &case, 2.4);
            }
        }
        let case = plain("brake-to-ice");
        let (mut scene, _) = ready(&case);
        scene.set_view(View::Chase);
        for t in [1.5, 1.9, 2.4] {
            shoot(&format!("change-{t}"), &scene, &case, t);
        }
        for (k, kind) in VehicleKind::ALL.into_iter().enumerate() {
            let case = scenario("slippery-brake", kind);
            let (mut scene, samples) = ready(&case);
            scene.set_view(View::Chase);
            let at = &samples[samples.partition_point(|s| s.time_s < 2.0)];
            let next = VehicleKind::ALL[(k + 1) % VehicleKind::ALL.len()];
            scene.set_actors(&[
                lead(&case, at, next, 16.0, 0.0),
                lead(&case, at, VehicleKind::ALL[(k + 2) % 6], 30.0, 4.4),
            ]);
            scene.set_sensor((k % 2 == 0).then_some(Sensor {
                origin_m: [2.0, 0.0, 0.6],
                yaw_rad: 0.0,
                half_angle_rad: 0.35,
                range_m: 40.0,
            }));
            shoot(
                &format!("kind-{k}"),
                &scene,
                &with_mu(case, [0.95, 2.0][k % 2]),
                2.0,
            );
        }
    }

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

    /// Town with a junction, a bend, a one-way street and every kind of obstacle.
    fn town() -> vms_lab::map::Map {
        use vms_lab::map::{Obstacle, ObstacleKind};
        let bend: Vec<_> = (0..=20)
            .map(|k| f64::from(k) * std::f64::consts::FRAC_PI_2 / 20.0)
            .map(|a| [90.0 + 30.0 * a.sin(), 30.0 - 30.0 * a.cos()])
            .chain([[120.0, 120.0]])
            .collect();
        let main: Vec<_> = [[-60.0, 0.0]].into_iter().chain(bend).collect();
        let mut town = map::tests::map(vec![
            map::tests::road("main", &main, 4, false),
            map::tests::road("cross", &[[35.0, -90.0], [35.0, 90.0]], 2, false),
            map::tests::road(
                "one",
                &[[-20.0, 0.0], [-20.0, 60.0], [120.0, 70.0]],
                1,
                true,
            ),
            map::tests::road("two", &[[35.0, -45.0], [140.0, -80.0]], 3, true),
        ]);
        town.obstacles = [
            (ObstacleKind::Box, [16.0, 6.0], 20.0),
            (ObstacleKind::Cone, [12.0, -3.4], 0.0),
            (ObstacleKind::Barrier, [22.0, -7.8], 0.0),
            (ObstacleKind::Car, [24.0, 1.9], 180.0),
            (ObstacleKind::Car, [33.0, 18.0], -90.0),
            (ObstacleKind::Pedestrian, [27.0, -5.0], 90.0),
        ]
        .into_iter()
        .enumerate()
        .map(|(k, (kind, at, yaw))| {
            let mut o = Obstacle::new(format!("o{k}"), kind, at);
            o.yaw_deg = yaw;
            o
        })
        .collect();
        town.validate().unwrap();
        town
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

    #[test]
    fn a_map_opens_the_ground_and_a_broken_one_is_not_shown() {
        let case = Case::default();
        let (mut scene, samples) = ready(&case);
        let open = |scene: &Scene| scene.pose(&case, &samples[0]).open;
        assert!(!open(&scene));
        scene.set_map(Some(&town()));
        assert!(open(&scene) && scene.map.is_some());
        scene.camera.zoom(-1e5, scene.farthest());
        assert_eq!(scene.camera.distance, FARTHEST_ON_MAP);
        let mut broken = town();
        broken.obstacles[0].position_m[0] = f64::NAN;
        scene.set_map(Some(&broken));
        assert!(!open(&scene) && scene.map.is_none());
        assert_eq!(scene.camera.distance, FARTHEST);
    }

    #[test]
    fn pictures_show_the_roads_and_obstacles_of_a_map() {
        let Some(gpu) = device() else {
            eprintln!("no graphics adapter: skipped");
            return;
        };
        let size = [400, 400];
        let mut renderer = gpu::Renderer::new(&gpu.0);
        let case = Case::default();
        let (mut scene, samples) = ready(&case);
        let before = picture(&gpu, &mut renderer, &scene, &case, &samples[0], size);
        // Straight down on the junction, 100 m wide
        scene.set_view(View::Top);
        scene.camera.target = vec3(35.0, 0.0, 0.0);
        scene.camera.distance = 50.0 / (0.5 * scene.camera.fov).tan();
        let mut shoot =
            |scene: &Scene| picture(&gpu, &mut renderer, scene, &case, &samples[0], size);
        let mut town = town();
        let obstacles = std::mem::take(&mut town.obstacles);
        scene.set_map(Some(&town));
        let roads = shoot(&scene);
        assert!(roads == shoot(&scene), "not repeatable");
        // Colour around a place in the world, from a square of 0.75 m
        let at = |p: &[u8], x: f32, y: f32| {
            let (c, r) = ((x - 35.0) / 100.0 + 0.5, 0.5 - y / 100.0);
            mean(p, size, [c - 0.004, c + 0.004], [r - 0.004, r + 0.004])
        };
        let green = |c: [f32; 3]| c[1] > c[0] + 8.0 && c[1] > c[2] + 20.0;
        let grey = |c: [f32; 3]| (c[1] - c[0]).abs() < 8.0 && (c[1] - c[2]).abs() < 12.0;
        for (x, y) in [
            (20.0, 2.0),
            (20.0, -5.0),
            (35.0, 0.0),
            (33.0, 30.0),
            (37.0, -30.0),
            (60.0, 1.7),
        ] {
            assert!(
                grey(at(&roads, x, y)),
                "road {x} {y} {:?}",
                at(&roads, x, y)
            );
        }
        for (x, y) in [(20.0, 12.0), (50.0, 20.0), (20.0, -20.0), (45.0, 40.0)] {
            assert!(
                green(at(&roads, x, y)),
                "grass {x} {y} {:?}",
                at(&roads, x, y)
            );
        }
        // Yellow between the directions, but not inside the junction
        let yellow = |c: [f32; 3]| c[0] > c[2] + 25.0;
        assert!(yellow(at(&roads, 60.0, 0.0)), "{:?}", at(&roads, 60.0, 0.0));
        assert!(!yellow(at(&roads, 35.0, 0.0)));

        town.obstacles = obstacles;
        scene.set_map(Some(&town));
        let full = shoot(&scene);
        let apart = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).abs()).sum::<f32>();
        for o in &town.obstacles {
            let [x, y] = o.position_m.map(|v| v as f32);
            let change = apart(at(&full, x, y), at(&roads, x, y));
            assert!(change > 12.0, "{:?} {change}", o.kind);
        }
        // The map leaves nothing behind.
        scene.set_map(None);
        scene.set_view(View::Orbit);
        assert!(shoot(&scene) == before);
    }

    /// Pictures of a map and the reference vehicle: set VMS_SCENE_OUT to an existing folder.
    #[test]
    #[ignore = "writes pictures"]
    fn save_map() {
        let out = std::path::PathBuf::from(std::env::var_os("VMS_SCENE_OUT").unwrap());
        let gpu = device().unwrap();
        let mut renderer = gpu::Renderer::new(&gpu.0);
        let size = [1280, 720];
        let reference = Case {
            params: vms_vehicle::ioniq5(),
            ..Case::default()
        };
        let mut shoot = |name: &str, scene: &Scene, case: &Case, sample: &Sample| {
            let pixels = picture(&gpu, &mut renderer, scene, case, sample, size);
            save(&out.join(format!("{name}.png")), size, &pixels);
        };
        for (look, mu) in [("dry", 0.95), ("wet", 0.6), ("snow", 0.3), ("ice", 0.15)] {
            let case = with_mu(reference.clone(), mu);
            let (mut scene, samples) = ready(&case);
            scene.set_map(Some(&town()));
            scene.set_view(View::Chase);
            shoot(&format!("map-{look}-chase"), &scene, &case, &samples[0]);
            scene.camera.distance = 45.0;
            scene.camera.elevation = 0.55;
            scene.camera.target.x = 25.0;
            shoot(&format!("map-{look}-high"), &scene, &case, &samples[0]);
        }
        let (mut scene, samples) = ready(&reference);
        for (tag, azimuth, elevation, distance) in [
            ("front", 0.55, 0.12, 7.4),
            ("side", -std::f32::consts::FRAC_PI_2, 0.04, 11.0),
            ("rear", 2.5, 0.16, 7.4),
            ("nose", 0.0, 0.08, 8.0),
            ("tail", std::f32::consts::PI, 0.08, 8.0),
            ("above", 0.6, 0.7, 9.0),
        ] {
            scene.set_view(View::Orbit);
            scene.camera.azimuth = azimuth;
            scene.camera.elevation = elevation;
            scene.camera.distance = distance;
            shoot(&format!("cuv-{tag}"), &scene, &reference, &samples[0]);
        }
        scene.set_map(Some(&town()));
        scene.set_view(View::Top);
        scene.camera.distance = 200.0;
        scene.camera.target = vec3(35.0, 0.0, 0.0);
        shoot("map-top", &scene, &reference, &samples[0]);
        for (k, o) in town().obstacles.iter().enumerate() {
            scene.set_view(View::Orbit);
            let [x, y] = o.position_m.map(|v| v as f32);
            scene.camera.target = vec3(x, y, 0.45 * o.size_m[2] as f32);
            scene.camera.elevation = 0.25;
            scene.camera.distance = 5.0 + 1.2 * o.size_m[0] as f32;
            shoot(&format!("thing-{k}"), &scene, &reference, &samples[0]);
        }
    }

    /// The largest map the format allows, compared with no map at all.
    #[test]
    #[ignore = "measures the graphics card"]
    fn time_maps() {
        let (device, queue) = device().unwrap();
        let mut renderer = gpu::Renderer::new(&device);
        renderer.resize(&device, [1500, 900]);
        let case = Case::default();
        let (mut scene, samples) = ready(&case);
        renderer.set_trail(&device, scene.trail.as_ref().unwrap());
        for (name, map) in [
            ("none", None),
            ("town", Some(town())),
            ("largest", Some(map::tests::largest())),
        ] {
            let start = std::time::Instant::now();
            scene.set_map(map.as_ref());
            let copied = start.elapsed();
            upload(&mut renderer, &device, scene.map.as_ref());
            let built = start.elapsed() - copied;
            let start = std::time::Instant::now();
            scene.set_map(map.as_ref());
            let same = start.elapsed();
            for (view, distance) in [(View::Chase, 7.6), (View::Top, 200.0)] {
                scene.set_view(view);
                scene.camera.distance = distance;
                let mut times: Vec<[f64; 2]> = (0..140)
                    .map(|_| {
                        let start = std::time::Instant::now();
                        let ms = |s: std::time::Instant| s.elapsed().as_secs_f64() * 1e3;
                        let v = scene.pose(&case, &samples[0]);
                        let now = scene.moment(&case, &samples[0], &v, 1500.0 / 900.0);
                        draw(&mut renderer, &device, &queue, &case, &now, None);
                        let cpu = ms(start);
                        let _ = device.poll(wgpu::Maintain::Wait);
                        [cpu, ms(start)]
                    })
                    .skip(40)
                    .collect();
                let mut middle = |k: usize| {
                    times.sort_by(|a, b| a[k].total_cmp(&b[k]));
                    times[times.len() / 2][k]
                };
                eprintln!(
                    "{name} {view:?}: processor {:.2} ms, picture {:.2} ms; validated {copied:?}, built {built:?}, unchanged {same:?}",
                    middle(0),
                    middle(1)
                );
            }
        }
    }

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

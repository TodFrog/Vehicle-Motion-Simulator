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
        if self.map.as_ref() == map {
            return;
        }
        let map = map.filter(|m| m.validate().is_ok());
        if self.map.is_none() && map.is_none() {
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
        let simple = vehicle(case, sample, self.band);
        Pose {
            // The scenery beside the straight road would stand on the roads of a map.
            open: self.open || self.map.is_some(),
            highest: road.map_or(simple.highest, |r| r.highest.max(simple.highest)),
            area: road.map_or([0.0; 4], |r| r.area),
            blend: road.map_or(0.0, |r| r.blend),
            ..simple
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
            let height = v.highest + 0.02;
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
        highest: road.height_m.max(0.0) as f32,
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
mod tests;

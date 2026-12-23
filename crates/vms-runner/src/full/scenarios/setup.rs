//! Converts targets such as a lateral acceleration to model inputs.
use super::super::{Case, terrain, terrain::Terrain};
use crate::Result;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;
use vms_vehicle::profile::{Component, ProfileSpec};
use vms_vehicle::tire::Model;
use vms_vehicle::wave::{GripChange, Program, Wave};
use vms_vehicle::{Controls, GRAVITY, Road, Track};

/// Largest front or rear road-wheel angle, deg.
const STEER_LIMIT_DEG: f64 = 12.0;
/// Share of the available friction that steering may request.
const GRIP_SHARE: f64 = 0.75;
/// Share of the static rollover threshold that steering may request.
const ROLLOVER_SHARE: f64 = 0.6;
/// Lowest speed used to convert an acceleration to an angle, m/s.
const SPEED_FLOOR: f64 = 1.0;
/// The model rejects a friction below 0.05; stay clear of rounding.
const FRICTION_FLOOR: f64 = 0.0501;

pub(super) struct Setup<'a> {
    base: &'a Case,
    controls: Controls,
    road: Road,
    components: Vec<Component>,
}

pub(super) fn ramp(start_s: f64, rise_s: f64) -> Wave {
    Wave::Ramp { start_s, rise_s }
}

pub(super) fn pulse(start_s: f64, rise_s: f64, hold_s: f64, fall_s: f64) -> Wave {
    Wave::Pulse {
        start_s,
        rise_s,
        hold_s,
        fall_s,
    }
}

/// Lateral acceleration whose single sine cycle shifts the path by `offset_m`:
/// the double integral of A sin(2 pi f t) over one cycle is A / (2 pi f^2).
pub(super) fn lane_accel(offset_m: f64, frequency_hz: f64) -> f64 {
    offset_m * TAU * frequency_hz * frequency_hz
}

pub(super) fn trapezoid(
    start_m: f64,
    rise_m: f64,
    plateau_m: f64,
    heights_m: [f64; 2],
) -> Component {
    Component::Trapezoid {
        start_m,
        rise_m,
        plateau_m,
        fall_m: rise_m,
        heights_m,
    }
}

impl<'a> Setup<'a> {
    pub fn new(base: &'a Case) -> Self {
        Self {
            base,
            controls: Controls::default(),
            road: terrain::no_bump(),
            components: Vec::new(),
        }
    }

    pub fn speed(&self) -> f64 {
        self.base.input.speed_kmh / 3.6
    }

    pub fn track(&self) -> f64 {
        self.base.params.track_m
    }

    pub fn wheelbase(&self) -> f64 {
        self.base.params.a_m + self.base.params.b_m
    }

    fn mass(&self) -> f64 {
        self.base.params.sprung_mass_kg + 4.0 * self.base.params.unsprung_mass_kg
    }

    /// Static load on one front and one rear wheel, N.
    fn loads(&self) -> [f64; 2] {
        let p = &self.base.params;
        [p.b_m, p.a_m].map(|arm| {
            GRAVITY * (0.5 * p.sprung_mass_kg * arm / self.wheelbase() + p.unsprung_mass_kg)
        })
    }

    /// Lowest longitudinal and lateral friction coefficient of the axles.
    pub fn friction(&self) -> [f64; 2] {
        let p = &self.base.params;
        let grip = self.controls.program.map_or(1.0, |x| x.min_grip());
        let peak = match p.tire_model() {
            Model::Brush(_) => [1.0; 2],
            Model::Transient(t) => [t[0].peak_x.min(t[1].peak_x), t[0].peak_y.min(t[1].peak_y)],
        };
        peak.map(|x| x * p.mu * grip)
    }

    fn program(&mut self) -> &mut Program {
        self.controls.program.get_or_insert_with(Program::default)
    }

    /// Steady steer angle per lateral acceleration, rad per m/s²: L/v² plus
    /// the understeer gradient of the linear single-track model.
    fn steer_gain(&self) -> f64 {
        let p = &self.base.params;
        let loads = self.loads();
        let stiffness: [f64; 2] = match p.tire_model() {
            Model::Brush(p) => [
                p.front_cornering_stiffness_per_load,
                p.rear_cornering_stiffness_per_load,
            ],
            Model::Transient(t) => {
                std::array::from_fn(|i| t[i].slip_stiffness_n(loads[i])[1] / loads[i])
            }
        };
        let compliance = stiffness.map(|x| 1.0 / x);
        let geometric = self.wheelbase() / self.speed().max(SPEED_FLOOR).powi(2);
        // An oversteering car needs less; do not follow it to zero.
        (geometric + (compliance[0] - compliance[1]) / GRAVITY).max(0.5 * geometric)
    }

    /// Front and rear angles for `accel`, limited by friction, rollover and
    /// angle. `rear` is the rear angle over the front one.
    fn angles(&self, accel: f64, rear: f64) -> [f64; 2] {
        let p = &self.base.params;
        let accel = accel
            .min(GRIP_SHARE * self.friction()[1] * GRAVITY)
            .min(ROLLOVER_SHARE * GRAVITY * 0.5 * p.track_m / p.cg_height_m);
        let limit = STEER_LIMIT_DEG / rear.abs().max(1.0);
        let front = (self.steer_gain() * accel / (1.0 - rear))
            .to_degrees()
            .min(limit);
        [front, rear * front]
    }

    fn set_steer(mut self, wave: Wave, [front, rear]: [f64; 2]) -> Self {
        self.controls.front_steer_deg = front;
        self.controls.rear_steer_deg = rear;
        self.program().steer_wave = Some(wave);
        self
    }

    /// Front steering that aims at a steady lateral acceleration in m/s².
    pub fn steer(self, wave: Wave, accel: f64) -> Self {
        let angles = self.angles(accel, 0.0);
        self.set_steer(wave, angles)
    }

    /// As [`Self::steer`], with the rear axle at `rear` times the front angle.
    pub fn steer_both(self, wave: Wave, accel: f64, rear: f64) -> Self {
        let angles = self.angles(accel, rear);
        self.set_steer(wave, angles)
    }

    /// Rear steering alone, turning left.
    pub fn steer_rear(self, wave: Wave, accel: f64) -> Self {
        let [angle, _] = self.angles(accel, 0.0);
        self.set_steer(wave, [0.0, -angle])
    }

    /// Steering toward a left circle of this radius.
    pub fn circle(self, wave: Wave, radius_m: f64) -> Self {
        let accel = self.speed().max(SPEED_FLOOR).powi(2) / radius_m;
        self.steer(wave, accel)
    }

    /// Holds the steering until the heading has turned by about 90 deg.
    pub fn right_angle(self, start_s: f64, edge_s: f64, accel: f64) -> Self {
        let angles = self.angles(accel, 0.0);
        let accel = angles[0].to_radians() / self.steer_gain();
        let yaw_rate = accel / self.speed().max(SPEED_FLOOR);
        let hold = (FRAC_PI_2 / yaw_rate - edge_s).clamp(0.0, 30.0);
        self.set_steer(pulse(start_s, edge_s, hold, edge_s), angles)
    }

    /// Angles and torques of the original four-wheel-steer preset, with less
    /// steering at higher speed.
    pub fn four_wheel_preset(mut self) -> Self {
        let rear = -0.5 / 3.0;
        let front = self.angles(4.0, rear)[0].min(3.0);
        self.controls.front_steer_deg = front;
        self.controls.rear_steer_deg = if front == 3.0 { -0.5 } else { rear * front };
        self.controls.start_s = 0.3;
        self.controls.ramp_s = 0.5;
        let scale = self.preset_scale();
        if self.base.params.design.is_some() {
            let total = 160.0 * scale;
            self.program().pedal = self.pedal(total);
        } else {
            self.controls.front_drive_nm = 50.0 * scale;
            self.controls.rear_drive_nm = 30.0 * scale;
        }
        self
    }

    /// Brake torque of the original preset, scaled to the same deceleration.
    pub fn brake_preset(mut self) -> Self {
        self.controls.brake_nm = 480.0 * self.preset_scale();
        self.controls.start_s = 0.35;
        self.controls.ramp_s = 0.25;
        self
    }

    /// Mass times wheel radius relative to the original sedan.
    fn preset_scale(&self) -> f64 {
        let old = vms_vehicle::Params::default();
        let old = (old.sprung_mass_kg + 4.0 * old.unsprung_mass_kg) * old.wheel_radius_m;
        self.mass() * self.base.params.wheel_radius_m / old
    }

    /// Pedal that gives this wheel torque, all wheels together, at the
    /// initial speed.
    fn pedal(&self, total_nm: f64) -> f64 {
        let p = &self.base.params;
        let Some(design) = &p.design else { return 0.0 };
        let spin = [self.speed() / p.wheel_radius_m; 4];
        let full: f64 = design.powertrain().wheel_torque_nm(1.0, spin).iter().sum();
        (total_nm / full.max(1.0)).clamp(0.02, 1.0)
    }

    /// Drives with `accel` in m/s² at the initial speed. Without a powertrain
    /// the front wheels get a torque near their friction limit at most.
    pub fn drive(mut self, wave: Wave, accel: f64) -> Self {
        let p = &self.base.params;
        let radius = p.wheel_radius_m;
        let total = self.mass() * accel * radius;
        if p.design.is_some() {
            self.program().pedal = self.pedal(total);
        } else {
            // This torque never fades with speed, so a wheel that breaks loose
            // spins up without end. Stay below the friction of the front axle
            // after load transfer, or slightly above it for a short pulse.
            let friction = self.friction()[0];
            let transfer = 1.0 + friction * p.cg_height_m / self.wheelbase();
            let share = if matches!(wave, Wave::Ramp { .. }) {
                0.95
            } else {
                1.15
            };
            let carried = share * friction * self.loads()[0] / transfer * radius;
            self.controls.front_drive_nm = (0.5 * total).min(carried);
        }
        self.program().drive_wave = Some(wave);
        self
    }

    /// Brakes with `decel` in m/s² if friction allows it. The rear share
    /// follows the axle loads at that deceleration.
    pub fn brake(mut self, wave: Wave, decel: f64) -> Self {
        let p = &self.base.params;
        let shift = decel * p.cg_height_m / GRAVITY;
        let ratio = ((p.a_m - shift) / (p.b_m + shift)).clamp(0.1, 1.0);
        self.controls.brake_nm = self.mass() * decel * p.wheel_radius_m / (2.0 * (1.0 + ratio));
        let program = self.program();
        program.rear_brake_ratio = ratio;
        program.brake_wave = Some(wave);
        self
    }

    /// Multipliers on the friction of the vehicle, `[left, right]`.
    pub fn grip(mut self, grip: [f64; 2]) -> Self {
        let grip = self.possible(grip);
        self.program().grip = grip;
        self
    }

    /// Later change of the grip. Call it after `steer` to keep the steering
    /// of the initial surface.
    pub fn grip_change(mut self, start_s: f64, rise_s: f64, grip: [f64; 2]) -> Self {
        let grip = self.possible(grip);
        self.program().grip_after = Some(GripChange {
            start_s,
            rise_s,
            grip,
        });
        self
    }

    fn possible(&self, grip: [f64; 2]) -> [f64; 2] {
        let floor = (FRICTION_FLOOR / self.base.params.mu).clamp(0.1, 1.0);
        grip.map(|x| x.max(floor))
    }

    /// One raised-cosine bump of the original model.
    pub fn bump(mut self, track: Track, front_distance_m: f64) -> Self {
        self.road = Road {
            track,
            front_distance_m,
            ..Road::default()
        };
        self
    }

    pub fn road(mut self, components: impl IntoIterator<Item = Component>) -> Self {
        self.components.extend(components);
        self
    }

    /// Continuous wave with separate phases on the left and right.
    pub fn sine_road(self, wavelength_m: f64, amplitude_m: f64, phases_deg: [f64; 2]) -> Self {
        let length_m = self.cover(120.0);
        self.road([Component::Sine {
            start_m: 5.0,
            length_m,
            taper_m: 10.0,
            wavelength_m,
            amplitudes_m: [amplitude_m; 2],
            phases_deg,
        }])
    }

    /// Random road. `psd_m3` holds at 0.1 cycles/m.
    pub fn rough(self, psd_m3: f64, coherence_cutoff_per_m: f64) -> Self {
        let length_m = self.cover(300.0);
        self.road([Component::Roughness {
            start_m: 5.0,
            length_m,
            taper_m: 10.0,
            psd_m3,
            coherence_cutoff_per_m,
            reference_per_m: 0.1,
            waviness: 2.0,
            min_per_m: 0.011,
            // Resolved by both table spacings below.
            max_per_m: 1.6,
        }])
    }

    /// `least` doubled until it is longer than the run. Few distinct lengths
    /// keep a random road the same over a range of speeds.
    fn cover(&self, least: f64) -> f64 {
        let run = self.speed() * f64::from(self.base.duration_us) * 1e-6 + 20.0;
        let mut length = least;
        while length < run && length < 3_000.0 {
            length *= 2.0;
        }
        length
    }

    pub fn finish(self, id: &str) -> Result<Case> {
        let mut case = self.base.clone();
        case.case_id = id.into();
        case.input.controls = self.controls;
        case.input.road = self.road;
        case.terrain = if self.components.is_empty() {
            None
        } else {
            // A wheel must not pass a whole table interval in one step.
            let travel = self.speed() * f64::from(self.base.step_us) * 1e-6;
            let spec = ProfileSpec::Synthetic {
                spacing_m: if 1.25 * travel > 0.05 { 0.1 } else { 0.05 },
                components: self.components,
            };
            // Reuse an immutable road across edits when neither the driving
            // distance nor the required spacing, components or seed changed.
            if let Some(road) = &self.base.terrain
                && road.seed == self.base.seed
                && road.spec == spec
            {
                Some(Arc::clone(road))
            } else {
                Some(Arc::new(Terrain::resolve(spec, self.base.seed, None)?))
            }
        };
        Ok(case)
    }
}

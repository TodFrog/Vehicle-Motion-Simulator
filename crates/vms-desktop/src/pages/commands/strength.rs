//! Weak, normal and strong: how much of a command that is for this vehicle and speed, and what it
//! asks of the tires. Nothing here draws.
use super::{KINDS, Kind, wave_form::*};
use vms_runner::full::Case;
use vms_vehicle::{
    Controls, GRAVITY, Params,
    wave::{Program, Wave},
};

/// Strong over normal; weak is half of normal.
const STRONG: f64 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Drive {
    Pedal(f64),
    /// Front and rear torque per wheel.
    Torque([f64; 2]),
}

pub(super) fn drive_of(c: &Controls) -> Drive {
    match c.program {
        Some(p) if p.pedal > 0. => Drive::Pedal(p.pedal),
        _ => Drive::Torque([c.front_drive_nm, c.rear_drive_nm]),
    }
}

/// The pedal and the direct torques exclude each other, so set them together.
pub(super) fn set_drive(c: &mut Controls, drive: Drive) {
    let (pedal, [front, rear]) = match drive {
        Drive::Pedal(x) => (x, [0.; 2]),
        Drive::Torque(x) => (0., x),
    };
    c.front_drive_nm = front;
    c.rear_drive_nm = rear;
    edit(c, |p| p.pedal = pedal);
    if pedal > 0. {
        edit(c, |p| {
            if p.drive_wave.is_some_and(|w| !w.is_nonnegative()) {
                p.drive_wave = p.drive_wave.map(|w| convert(w, Form::Ramp, 0., true));
            }
        });
    }
}

/// Changes the program, but creates one only if something differs.
pub(super) fn edit(c: &mut Controls, change: impl FnOnce(&mut Program)) {
    let mut p = c.program.unwrap_or_default();
    change(&mut p);
    if c.program.is_some() || p != Program::default() {
        c.program = Some(p);
    }
}

pub(super) fn speed(c: &Case) -> f64 {
    c.input.speed_kmh / 3.6
}

pub(super) fn mass(p: &Params) -> f64 {
    p.sprung_mass_kg + 4. * p.unsprung_mass_kg
}

/// Static load on one front and one rear wheel.
fn loads(p: &Params) -> [f64; 2] {
    [p.b_m, p.a_m]
        .map(|arm| GRAVITY * (0.5 * p.sprung_mass_kg * arm / (p.a_m + p.b_m) + p.unsprung_mass_kg))
}

/// Lowest longitudinal and lateral friction of the axles at any time.
pub(super) fn friction(p: &Params, c: &Controls) -> [f64; 2] {
    let peak = p.tire.map_or([1.; 2], |t| {
        [t[0].peak_x.min(t[1].peak_x), t[0].peak_y.min(t[1].peak_y)]
    });
    let grip = c.program.map_or(1., |x| x.min_grip());
    peak.map(|x| x * p.mu * grip)
}

/// Steady steer angle per lateral acceleration of the linear single-track
/// model, rad per m/s², as in the test library.
fn steer_gain(p: &Params, speed: f64) -> f64 {
    let brush = [
        p.front_cornering_stiffness_per_load,
        p.rear_cornering_stiffness_per_load,
    ];
    let load = loads(p);
    let soft: [f64; 2] = std::array::from_fn(|i| {
        1. / p
            .tire
            .map_or(brush[i], |t| t[i].slip_stiffness_n(load[i])[1] / load[i])
    });
    let geometric = (p.a_m + p.b_m) / speed.max(1.).powi(2);
    (geometric + (soft[0] - soft[1]) / GRAVITY).max(0.5 * geometric)
}

pub(super) fn lateral(p: &Params, speed: f64, c: &Controls) -> f64 {
    (c.front_steer_deg - c.rear_steer_deg).to_radians().abs() / steer_gain(p, speed)
}

pub(super) fn deceleration(p: &Params, c: &Controls) -> f64 {
    let ratio = c.program.map_or(1., |x| x.rear_brake_ratio);
    2. * c.brake_nm * (1. + ratio) / (mass(p) * p.wheel_radius_m)
}

/// Torque of a front and a rear wheel at full wave and this speed.
pub(super) fn axle_torque(p: &Params, speed: f64, drive: Drive) -> [f64; 2] {
    match (drive, p.design) {
        (Drive::Torque(x), _) => x,
        (Drive::Pedal(x), Some(design)) => {
            let spin = [speed / p.wheel_radius_m; 4];
            let torque = design.powertrain().wheel_torque_nm(x, spin);
            [torque[0], torque[2]]
        }
        (Drive::Pedal(_), None) => [0.; 2],
    }
}

/// Commands of the untouched test, or a mild default for an unused one.
pub(super) struct Reference {
    pub(super) steer: [f64; 2],
    pub(super) drive: Drive,
    pub(super) brake_nm: f64,
    rear_brake_ratio: f64,
    /// Factor from the reference to "보통", by [`Kind`]. Below one if the
    /// reference already is as strong as the road or the pedal allows.
    normal: [f64; 3],
    /// Commands that the untouched test has.
    used: [bool; 3],
}

impl Reference {
    pub(super) fn new(case: &Case) -> Self {
        let (p, c, v) = (&case.params, &case.input.controls, speed(case));
        let [grip_x, grip_y] = friction(p, c).map(|x| x * GRAVITY);
        let force = mass(p) * p.wheel_radius_m;

        let steer = if Kind::Steer.active(c) {
            [c.front_steer_deg, c.rear_steer_deg]
        } else {
            let accel = 3_f64.min(0.6 * grip_y);
            [(steer_gain(p, v) * accel).to_degrees().min(12.), 0.]
        };
        let drive = if Kind::Drive.active(c) {
            drive_of(c)
        } else {
            let total = force * 2_f64.min(0.4 * grip_x);
            if p.design.is_some() {
                let [front, rear] = axle_torque(p, v, Drive::Pedal(1.));
                Drive::Pedal((0.5 * total / (front + rear).max(1.)).clamp(0.05, 1.))
            } else {
                Drive::Torque([0.5 * total, 0.])
            }
        };
        let (brake_nm, rear_brake_ratio) = if Kind::Brake.active(c) {
            (c.brake_nm, c.program.map_or(1., |x| x.rear_brake_ratio))
        } else {
            // Shared by the axle loads at this deceleration.
            let decel = 4_f64.min(0.6 * grip_x);
            let shift = decel * p.cg_height_m / GRAVITY;
            let ratio = ((p.a_m - shift) / (p.b_m + shift)).clamp(0.1, 1.);
            (force * decel / (2. * (1. + ratio)), ratio)
        };

        let mut full = Controls {
            front_steer_deg: steer[0],
            rear_steer_deg: steer[1],
            brake_nm,
            ..*c
        };
        edit(&mut full, |x| x.rear_brake_ratio = rear_brake_ratio);
        let at_limit = [
            STRONG * lateral(p, v, &full) > 0.9 * grip_y || STRONG * main_angle(steer) > 45.,
            match drive {
                Drive::Pedal(x) => STRONG * x > 1.,
                torque => slips(p, v, torque, STRONG, grip_x / GRAVITY),
            },
            STRONG * deceleration(p, &full) > grip_x,
        ];
        Self {
            steer,
            drive,
            brake_nm,
            rear_brake_ratio,
            normal: at_limit.map(|strong| if strong { 1. / STRONG } else { 1. }),
            used: KINDS.map(|kind| kind.active(c)),
        }
    }

    pub(super) fn factor(&self, kind: Kind, level: u8) -> f64 {
        let x = self.normal[kind as usize] * [0., 0.5, 1., STRONG][usize::from(level)];
        // The recommended strength must come back bit for bit.
        if (x - 1.).abs() < 1e-9 { 1. } else { x }
    }

    /// Selected strength, or none for a value typed in the details.
    pub(super) fn level(&self, kind: Kind, c: &Controls) -> Option<u8> {
        if !kind.active(c) {
            return Some(0);
        }
        let ratio = self.ratio(kind, c)?;
        (1..=3).find(|&i| (ratio / self.factor(kind, i) - 1.).abs() < 1e-6)
    }

    /// Strength over the reference; none if they are of different types.
    pub(super) fn ratio(&self, kind: Kind, c: &Controls) -> Option<f64> {
        match kind {
            Kind::Steer => {
                Some(main_angle([c.front_steer_deg, c.rear_steer_deg]) / main_angle(self.steer))
            }
            Kind::Brake => Some(c.brake_nm / self.brake_nm),
            Kind::Drive => match (drive_of(c), self.drive) {
                (Drive::Pedal(x), Drive::Pedal(base)) => Some(x / base),
                (Drive::Torque(x), Drive::Torque(base)) => {
                    let i = usize::from(base[0] == 0.);
                    let ratio = x[i] / base[i];
                    ((x[1 - i] - ratio * base[1 - i]).abs() < 1e-6 * x[i].abs()).then_some(ratio)
                }
                _ => None,
            },
        }
    }

    pub(super) fn set_level(&self, kind: Kind, level: u8, c: &mut Controls, duration_s: f64) {
        let was_active = kind.active(c);
        let factor = self.factor(kind, level);
        match kind {
            Kind::Steer => {
                let now = [c.front_steer_deg, c.rear_steer_deg];
                // Keep the direction and the share of the rear axle.
                let [front, rear] = if was_active {
                    let scale = factor * main_angle(self.steer) / main_angle(now);
                    now.map(|x| x * scale + 0.)
                } else {
                    self.steer.map(|x| x * factor)
                };
                let same = |x: f64, base: f64| (x - base).abs() <= 1e-9 * base.abs();
                let [front, rear] = if same(front, self.steer[0]) && same(rear, self.steer[1]) {
                    self.steer
                } else {
                    [front, rear]
                };
                c.front_steer_deg = front.clamp(-45., 45.);
                c.rear_steer_deg = rear.clamp(-45., 45.);
            }
            Kind::Drive => set_drive(
                c,
                match self.drive {
                    _ if level == 0 => Drive::Torque([0.; 2]),
                    Drive::Pedal(x) => Drive::Pedal((x * factor).min(1.)),
                    Drive::Torque(x) => Drive::Torque(x.map(|x| x * factor)),
                },
            ),
            Kind::Brake => {
                c.brake_nm = (self.brake_nm * factor).min(20_000.);
                if !was_active && level > 0 {
                    edit(c, |p| p.rear_brake_ratio = self.rear_brake_ratio);
                }
            }
        }
        // A command the test did not have gets its own time.
        if !was_active && level > 0 && !self.scheduled(kind, c) {
            edit(c, |p| {
                *kind.wave(p) = Some(Wave::Ramp {
                    start_s: tidy((0.2 * duration_s).min(1.)),
                    rise_s: 0.5,
                });
            });
        }
    }

    /// Whether the time of this command is already set, by the test, its own
    /// wave or the common ramp of an original case.
    pub(super) fn scheduled(&self, kind: Kind, c: &Controls) -> bool {
        let own = kind.wave(&mut c.program.unwrap_or_default()).is_some();
        own || self.used[kind as usize] || c.start_s > 0.
    }
}

/// Front angle, or the rear one if only the rear wheels steer.
pub(super) fn main_angle([front, rear]: [f64; 2]) -> f64 {
    if front != 0. { front.abs() } else { rear.abs() }
}

/// Whether either driven axle asks for more than its static grip.
pub(super) fn slips(p: &Params, speed: f64, drive: Drive, scale: f64, friction: f64) -> bool {
    let load = loads(p);
    let torque = axle_torque(p, speed, drive);
    (0..2).any(|i| scale * torque[i].abs() / p.wheel_radius_m > friction * load[i])
}

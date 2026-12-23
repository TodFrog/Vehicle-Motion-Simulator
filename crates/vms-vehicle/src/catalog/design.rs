//! One choice of everything and the parameters it stands for.

use super::{Driven, Linkage, PAYLOAD_KG, Power, Ride, Size, Variant, VehicleKind};
use crate::powertrain::Powertrain;
use crate::serde_util::provided;
use crate::{Aero, GRAVITY, Params, Suspension, Tire};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Damper piston speed at which the valves open, m/s.
const VALVE_MPS: f64 = 0.12;

/// The complete beginner choice. Saved beside the parameters it produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Design {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "provided"
    )]
    pub variant: Option<Variant>,
    pub kind: VehicleKind,
    /// Front and rear.
    pub linkage: [Linkage; 2],
    pub ride: Ride,
    pub power: Power,
    pub driven: Driven,
}

/// Three significant digits: readable, and honest about the precision. Exact
/// powers of ten make the result the double nearest to the decimal, without
/// allocation. For zero and for catalog values of 1e-3 to 1e9.
const fn round(x: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    let mut unit = 1.0;
    if x >= 100.0 {
        while x / unit >= 999.5 {
            unit *= 10.0;
        }
        (x / unit).round() * unit
    } else {
        while x * unit < 99.95 {
            unit *= 10.0;
        }
        (x * unit).round() / unit
    }
}

impl Design {
    /// Common equipment of the class.
    pub const fn standard(kind: VehicleKind) -> Self {
        use Linkage::*;
        let (linkage, power, driven) = match kind {
            VehicleKind::Sedan => ([MacPherson, MultiLink], Power::Gasoline, Driven::Front),
            VehicleKind::Suv => ([MacPherson, MultiLink], Power::Gasoline, Driven::All),
            VehicleKind::Hatchback => ([MacPherson, TorsionBeam], Power::Gasoline, Driven::Front),
            VehicleKind::Sport => ([DoubleWishbone, MultiLink], Power::Gasoline, Driven::Rear),
            VehicleKind::Minivan => ([MacPherson, MultiLink], Power::Hybrid, Driven::Front),
            VehicleKind::Pickup => ([DoubleWishbone, LeafAxle], Power::Diesel, Driven::Rear),
        };
        Self {
            variant: None,
            kind,
            linkage,
            ride: Ride::Balanced,
            power,
            driven,
        }
    }

    pub const fn ioniq5() -> Self {
        Self {
            variant: Some(Variant::Ioniq5),
            power: Power::Electric,
            driven: Driven::Rear,
            ..Self::standard(VehicleKind::Suv)
        }
    }

    pub const fn size(&self) -> Size {
        match self.variant {
            None => self.kind.size(),
            Some(Variant::Ioniq5) => Size {
                length_m: 4.655,
                width_m: 1.890,
                height_m: 1.605,
                wheelbase_m: 3.0,
                track_m: (1.638 + 1.647) / 2.,
                front_overhang_m: 0.865,
                wheel_radius_m: 0.235 * 0.55 + 19. * 0.0254 / 2.,
                wheel_width_m: 0.235,
                ground_clearance_m: 0.16,
            },
        }
    }

    pub const fn aero(&self) -> Aero {
        match self.variant {
            None => self.kind.aero(),
            Some(Variant::Ioniq5) => Aero {
                cd: 0.288,
                front_area_m2: 1.890 * 1.605 * 0.84,
                density_kg_m3: 1.225,
            },
        }
    }

    /// Rejects layouts that cannot be built.
    pub fn check(&self) -> Result<(), String> {
        if self.variant.is_some()
            && (self.kind != VehicleKind::Suv
                || self.power != Power::Electric
                || self.driven != Driven::Rear)
        {
            return Err("IONIQ 5 reference needs the electric rear-driven SUV design".into());
        }
        if self.linkage[0].steerable() {
            Ok(())
        } else {
            Err(format!(
                "linkage[0]: {} is a rear suspension only",
                self.linkage[0].id()
            ))
        }
    }

    /// Model parameters of this choice, with `design` set to it. The transient
    /// tire is always on: the brush tire has no load sensitivity, which would
    /// hide the effect of roll stiffness on balance.
    pub fn params(&self) -> Params {
        let size = self.size();
        let class = self.kind.class();
        let [mass_factor, power_shift, cg_shift] = self.power.mass();
        let [driven_kg, driven_shift] = self.driven.mass();
        let [frequency, lean, damping_ratio] = self.ride.tuning();

        // The model has one unsprung mass, so both axles share the mean.
        let unsprung = class.unsprung_kg
            + 0.5 * (self.linkage[0].unsprung_kg() + self.linkage[1].unsprung_kg());
        let (sprung, front, height) = match self.variant {
            None => (
                round(class.curb_kg * mass_factor + driven_kg + PAYLOAD_KG - 4.0 * unsprung),
                class.front + power_shift + driven_shift,
                class.cg_height_m + cg_shift,
            ),
            // Published curb mass. CG location and inertia are estimates. Do not
            // add a second battery allowance or the generic 150 kg payload.
            Some(Variant::Ioniq5) => (2015.0 - 4.0 * unsprung, 0.49, 0.54),
        };
        let (length, track, radius) = (size.wheelbase_m, size.track_m, size.wheel_radius_m);
        let share = [front, 1.0 - front];

        // Steady roll balance of the model about the ground, tires in series:
        // K phi = moment (ay/g + phi).
        let moment = GRAVITY * (sprung * height + 4.0 * unsprung * radius);
        let roll = moment * (1.0 / (class.roll_deg_per_g * lean).to_radians() + 1.0);
        let roll_share = [class.roll_front, 1.0 - class.roll_front];

        let suspension: [Suspension; 2] = std::array::from_fn(|i| {
            let link = self.linkage[i];
            let corner = 0.5 * sprung * share[i];
            // A slightly quicker rear axle lets pitch settle after a bump.
            let hz = class.ride_hz * frequency * [1.0, 1.12][i];
            let spring = corner * (2.0 * PI * hz).powi(2);
            let critical = 2.0 * (spring * corner).sqrt();
            let damper = |factor: f64| round(factor * damping_ratio * critical);
            let knee = round(VALVE_MPS / link.damper_ratio());

            let series = 2.0 * roll * roll_share[i] / (track * track);
            let wheel = series * class.tire_n_per_m / (class.tire_n_per_m - series);
            // Total anti-roll rate; a twist beam is part of it, not extra.
            let bar = (0.5 * (wheel - spring)).max(link.twist() * spring);
            let [bump_gap_m, rebound_gap_m] = link.travel_m();
            Suspension {
                spring_n_per_m: round(spring),
                compression_low_n_s_per_m: damper(0.77),
                compression_high_n_s_per_m: damper(0.38),
                compression_knee_mps: knee,
                rebound_low_n_s_per_m: damper(1.23),
                rebound_high_n_s_per_m: damper(0.65),
                rebound_knee_mps: knee,
                bump_gap_m,
                rebound_gap_m,
                anti_roll_n_per_m: round(bar),
                ..Suspension::default()
            }
        });
        let tire: [Tire; 2] = std::array::from_fn(|i| Tire {
            nominal_load_n: round(GRAVITY * (0.5 * sprung * share[i] + unsprung)),
            stiffness_y: [16.0, 18.0][i],
            ..Tire::default()
        });
        let mean =
            |of: fn(&Suspension) -> f64| round(0.5 * (of(&suspension[0]) + of(&suspension[1])));
        let a = round(length * (1.0 - front));
        Params {
            design: Some(*self),
            aero: self.variant.map(|_| self.aero()),
            a_m: a,
            // The sum stays the wheelbase that is drawn.
            b_m: ((length - a) * 1e4).round() / 1e4,
            track_m: track,
            cg_height_m: round(height),
            sprung_mass_kg: sprung,
            unsprung_mass_kg: unsprung,
            roll_inertia_kg_m2: round(sprung * (0.385 * track).powi(2)),
            pitch_inertia_kg_m2: round(sprung * (0.45 * length).powi(2)),
            yaw_inertia_kg_m2: round(sprung * (0.47 * length).powi(2)),
            wheel_spin_inertia_kg_m2: round(0.28 * class.unsprung_kg * radius * radius),
            wheel_radius_m: radius,
            tire_n_per_m: class.tire_n_per_m,
            // Used only if the nonlinear suspension is switched off.
            spring_n_per_m: mean(|s| s.spring_n_per_m),
            damper_n_s_per_m: mean(|s| {
                0.5 * (s.compression_low_n_s_per_m + s.rebound_low_n_s_per_m)
            }),
            tire: Some(tire),
            suspension: Some(suspension),
            ..Params::default()
        }
    }

    /// Torque envelope of this choice. It ignores edits of the parameters.
    pub fn powertrain(&self) -> Powertrain {
        if self.variant == Some(Variant::Ioniq5) {
            // Manufacturer motor ratings. Reduction, efficiency and the
            // speed limiter are explicit VMS assumptions, see docs/ioniq5.md.
            let radius = self.size().wheel_radius_m;
            return Powertrain {
                torque_nm: [0., 350.0 * 10.5 * 0.95],
                power_w: [0., 168000.0 * 0.95],
                total_power_w: 168000.0 * 0.95,
                fade_start_rad_s: 48.0 / radius,
                fade_end_rad_s: 51.0 / radius,
                front_share: 0.,
            };
        }
        let class = self.kind.class();
        // Engine and motor torque, engine and motor power, their total power
        // and the car speeds between which the torque fades.
        let [t0, t1, p0, p1, total, start, end] = match self.power {
            Power::Gasoline => [1.0, 0.0, 0.90, 0.0, 0.90, 58.0, 64.0],
            Power::Diesel => [1.20, 0.0, 0.82, 0.0, 0.82, 53.0, 58.0],
            Power::Electric => [0.0, 1.25, 0.0, 1.15, 1.15, 44.0, 50.0],
            Power::Hybrid => [0.75, 0.55, 0.65, 0.45, 1.0, 50.0, 56.0],
        };
        let radius = self.kind.size().wheel_radius_m;
        Powertrain {
            torque_nm: [t0, t1].map(|x| round(x * class.torque_nm)),
            power_w: [p0, p1].map(|x| round(x * class.power_w)),
            total_power_w: round(total * class.power_w),
            fade_start_rad_s: round(start / radius),
            fade_end_rad_s: round(end / radius),
            front_share: self.driven.front_share(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::round;

    #[test]
    fn rounding_gives_the_nearest_decimal_with_three_digits() {
        assert_eq!(round(0.0), 0.0);
        let mut x = 0.001_234_5;
        while x < 1e8 {
            let text: f64 = format!("{x:.2e}").parse().unwrap();
            assert_eq!(round(x), text, "{x}");
            assert_eq!(round(round(x)), round(x), "{x}");
            x *= 1.000_37;
        }
        for (x, y) in [
            (99.96, 100.0),
            (999.6, 1000.0),
            (0.099_96, 0.1),
            (9.996, 10.0),
        ] {
            assert_eq!(round(x), y);
        }
    }
}

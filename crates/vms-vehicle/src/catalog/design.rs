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
        let class = kind.row();
        Self {
            variant: None,
            kind,
            linkage: class.linkage,
            ride: Ride::Balanced,
            power: class.power,
            driven: class.driven,
        }
    }

    /// A reference car as it is sold.
    pub const fn reference(variant: Variant) -> Self {
        let car = variant.row();
        Self {
            variant: Some(variant),
            power: car.power,
            driven: car.driven,
            ..Self::standard(car.kind)
        }
    }

    pub const fn ioniq5() -> Self {
        Self::reference(Variant::Ioniq5)
    }

    /// The same vehicle as the catalog lists it, without a change of its equipment.
    pub const fn as_listed(&self) -> Self {
        match self.variant {
            None => Self::standard(self.kind),
            Some(variant) => Self::reference(variant),
        }
    }

    /// Every vehicle with its name on a command line: the classes, then the reference cars.
    pub fn named() -> impl Iterator<Item = (&'static str, Self)> {
        let classes = VehicleKind::ALL.map(|kind| (kind.id(), Self::standard(kind)));
        let references = Variant::ALL.map(|car| (car.short(), Self::reference(car)));
        classes.into_iter().chain(references)
    }

    pub const fn size(&self) -> Size {
        match self.variant {
            None => self.kind.size(),
            Some(variant) => variant.row().size,
        }
    }

    pub const fn aero(&self) -> Aero {
        match self.variant {
            None => self.kind.aero(),
            Some(variant) => variant.row().aero,
        }
    }

    /// Rejects layouts that cannot be built.
    pub fn check(&self) -> Result<(), String> {
        if let Some(car) = self.variant.map(Variant::row)
            && (self.kind, self.power, self.driven) != (car.kind, car.power, car.driven)
        {
            return Err(car.mismatch.into());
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
        let class = self.kind.row();
        let (source, axles, ride) = (self.power.row(), self.driven.row(), self.ride.row());
        let linkage = self.linkage.map(Linkage::row);

        // The model has one unsprung mass, so both axles share the mean.
        let unsprung = class.unsprung_kg + 0.5 * (linkage[0].unsprung_kg + linkage[1].unsprung_kg);
        let (sprung, front, height) = match self.variant {
            None => (
                round(class.curb_kg * source.mass + axles.added_kg + PAYLOAD_KG - 4.0 * unsprung),
                class.front + source.front + axles.front,
                class.cg_height_m + source.cg_height_m,
            ),
            Some(variant) => {
                let car = variant.row();
                (car.curb_kg - 4.0 * unsprung, car.front, car.cg_height_m)
            }
        };
        let (length, track, radius) = (size.wheelbase_m, size.track_m, size.wheel_radius_m);
        let share = [front, 1.0 - front];

        // Steady roll balance of the model about the ground, tires in series:
        // K phi = moment (ay/g + phi).
        let moment = GRAVITY * (sprung * height + 4.0 * unsprung * radius);
        let roll = moment * (1.0 / (class.roll_deg_per_g * ride.lean).to_radians() + 1.0);
        let roll_share = [class.roll_front, 1.0 - class.roll_front];

        let suspension: [Suspension; 2] = std::array::from_fn(|i| {
            let corner = 0.5 * sprung * share[i];
            // A slightly quicker rear axle lets pitch settle after a bump.
            let hz = class.ride_hz * ride.frequency * [1.0, 1.12][i];
            let spring = corner * (2.0 * PI * hz).powi(2);
            let critical = 2.0 * (spring * corner).sqrt();
            let damper = |factor: f64| round(factor * ride.damping_ratio * critical);
            let knee = round(VALVE_MPS / self.linkage[i].damper_ratio());

            let series = 2.0 * roll * roll_share[i] / (track * track);
            let wheel = series * class.tire_n_per_m / (class.tire_n_per_m - series);
            // Total anti-roll rate; a twist beam is part of it, not extra.
            let bar = (0.5 * (wheel - spring)).max(linkage[i].twist * spring);
            let [bump_gap_m, rebound_gap_m] = linkage[i].travel_m;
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
        if let Some(variant) = self.variant {
            return variant.row().powertrain;
        }
        let class = self.kind.row();
        let source = self.power.row();
        let radius = class.size.wheel_radius_m;
        let [start, end] = source.fade_mps;
        Powertrain {
            torque_nm: source.torque.map(|x| round(x * class.torque_nm)),
            power_w: source.power.map(|x| round(x * class.power_w)),
            total_power_w: round(source.total_power * class.power_w),
            fade_start_rad_s: round(start / radius),
            fade_end_rad_s: round(end / radius),
            front_share: self.driven.row().front_share,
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

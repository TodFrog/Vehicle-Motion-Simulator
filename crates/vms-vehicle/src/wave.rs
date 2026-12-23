//! Time programs for open-loop commands and for the grip under each side.
//!
//! A wave is a pure function of time in -1..=1. The amplitudes stay in
//! [`Controls`], so every bound on an amplitude also bounds the command.
//! `WAVES.md` holds the formulas and the packing for other backends.

use crate::{Controls, Params, ports::Commands};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

// Absence selects the original behaviour. An explicit null is an error, as
// for the optional vehicle models.
fn provided<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// Smooth 0 to 1 transition with zero slope at both ends.
fn smooth(elapsed_s: f64, rise_s: f64) -> f64 {
    let phase = (elapsed_s / rise_s).clamp(0.0, 1.0);
    phase * phase * (3.0 - 2.0 * phase)
}

/// Normalized command history. Zero until `start_s`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
pub enum Wave {
    /// Rises to 1 and stays there.
    Ramp { start_s: f64, rise_s: f64 },
    /// Rises to 1, holds and returns to 0.
    Pulse {
        start_s: f64,
        rise_s: f64,
        hold_s: f64,
        fall_s: f64,
    },
    /// Whole or half cycles, so that it ends at 0.
    Sine {
        start_s: f64,
        frequency_hz: f64,
        cycles: f64,
    },
    /// One cycle, a pause at 0, then one cycle with the opposite sign.
    PairedSine {
        start_s: f64,
        frequency_hz: f64,
        gap_s: f64,
    },
    /// One cycle that pauses at its negative peak.
    SineDwell {
        start_s: f64,
        frequency_hz: f64,
        dwell_s: f64,
    },
    /// Linear frequency sweep that fades in and out over `taper_s`.
    Chirp {
        start_s: f64,
        from_hz: f64,
        to_hz: f64,
        length_s: f64,
        taper_s: f64,
    },
}

impl Wave {
    /// Value in -1..=1.
    pub fn value(&self, time_s: f64) -> f64 {
        match *self {
            Self::Ramp { start_s, rise_s } => smooth(time_s - start_s, rise_s),
            Self::Pulse {
                start_s,
                rise_s,
                hold_s,
                fall_s,
            } => {
                let t = time_s - start_s;
                let top = rise_s + hold_s;
                if t <= top {
                    smooth(t, rise_s)
                } else {
                    1.0 - smooth(t - top, fall_s)
                }
            }
            Self::Sine {
                start_s,
                frequency_hz,
                cycles,
            } => cycle(frequency_hz * (time_s - start_s), cycles),
            Self::PairedSine {
                start_s,
                frequency_hz,
                gap_s,
            } => {
                let t = time_s - start_s;
                let second = t - 1.0 / frequency_hz - gap_s;
                cycle(frequency_hz * t, 1.0) - cycle(frequency_hz * second, 1.0)
            }
            Self::SineDwell {
                start_s,
                frequency_hz,
                dwell_s,
            } => {
                let t = time_s - start_s;
                let peak = 0.75 / frequency_hz;
                if t <= peak {
                    cycle(frequency_hz * t, 1.0)
                } else if t <= peak + dwell_s {
                    -1.0
                } else {
                    cycle(frequency_hz * (t - dwell_s), 1.0)
                }
            }
            Self::Chirp {
                start_s,
                from_hz,
                to_hz,
                length_s,
                taper_s,
            } => {
                let t = time_s - start_s;
                if t <= 0.0 || t >= length_s {
                    return 0.0;
                }
                let turns = t * (from_hz + 0.5 * (to_hz - from_hz) * t / length_s);
                (TAU * turns).sin() * smooth(t, taper_s) * smooth(length_s - t, taper_s)
            }
        }
    }

    /// Time after which the value no longer changes.
    pub fn settled_s(&self) -> f64 {
        match *self {
            Self::Ramp { start_s, rise_s } => start_s + rise_s,
            Self::Pulse {
                start_s,
                rise_s,
                hold_s,
                fall_s,
            } => start_s + rise_s + hold_s + fall_s,
            Self::Sine {
                start_s,
                frequency_hz,
                cycles,
            } => start_s + cycles / frequency_hz,
            Self::PairedSine {
                start_s,
                frequency_hz,
                gap_s,
            } => start_s + 2.0 / frequency_hz + gap_s,
            Self::SineDwell {
                start_s,
                frequency_hz,
                dwell_s,
            } => start_s + 1.0 / frequency_hz + dwell_s,
            Self::Chirp {
                start_s, length_s, ..
            } => start_s + length_s,
        }
    }

    /// Whether the value never drops below zero, as brakes and pedals need.
    pub fn is_nonnegative(&self) -> bool {
        match *self {
            Self::Ramp { .. } | Self::Pulse { .. } => true,
            Self::Sine { cycles, .. } => cycles <= 0.5,
            _ => false,
        }
    }

    /// Shape code 1..=6, then the fields in declaration order, then zeros.
    /// Two `vec4` for a GPU backend.
    pub fn packed(&self) -> [f64; 8] {
        match *self {
            Self::Ramp { start_s, rise_s } => [1., start_s, rise_s, 0., 0., 0., 0., 0.],
            Self::Pulse {
                start_s,
                rise_s,
                hold_s,
                fall_s,
            } => [2., start_s, rise_s, hold_s, fall_s, 0., 0., 0.],
            Self::Sine {
                start_s,
                frequency_hz,
                cycles,
            } => [3., start_s, frequency_hz, cycles, 0., 0., 0., 0.],
            Self::PairedSine {
                start_s,
                frequency_hz,
                gap_s,
            } => [4., start_s, frequency_hz, gap_s, 0., 0., 0., 0.],
            Self::SineDwell {
                start_s,
                frequency_hz,
                dwell_s,
            } => [5., start_s, frequency_hz, dwell_s, 0., 0., 0., 0.],
            Self::Chirp {
                start_s,
                from_hz,
                to_hz,
                length_s,
                taper_s,
            } => [6., start_s, from_hz, to_hz, length_s, taper_s, 0., 0.],
        }
    }

    /// Field names carry the JSON path below `/controls`.
    fn check(&self, path: &str) -> Result<(), String> {
        const START: [f64; 2] = [0.0, 100_000.0];
        const EDGE: [f64; 2] = [0.01, 1_000.0];
        const HOLD: [f64; 2] = [0.0, 1_000.0];
        // At least 50 of the longest permitted steps per cycle.
        const HZ: [f64; 2] = [0.01, 20.0];
        let all = |fields: &[(&str, f64, [f64; 2])]| {
            fields
                .iter()
                .try_for_each(|&(name, x, range)| within(&format!("{path}/{name}"), x, range))
        };
        match *self {
            Self::Ramp { start_s, rise_s } => {
                all(&[("start_s", start_s, START), ("rise_s", rise_s, EDGE)])
            }
            Self::Pulse {
                start_s,
                rise_s,
                hold_s,
                fall_s,
            } => all(&[
                ("start_s", start_s, START),
                ("rise_s", rise_s, EDGE),
                ("hold_s", hold_s, HOLD),
                ("fall_s", fall_s, EDGE),
            ]),
            Self::Sine {
                start_s,
                frequency_hz,
                cycles,
            } => {
                all(&[
                    ("start_s", start_s, START),
                    ("frequency_hz", frequency_hz, HZ),
                    ("cycles", cycles, [0.5, 1_000.0]),
                ])?;
                if (2.0 * cycles).fract() != 0.0 {
                    return Err(format!(
                        "{path}/cycles must be a multiple of 0.5 to end at zero, got {cycles}"
                    ));
                }
                Ok(())
            }
            Self::PairedSine {
                start_s,
                frequency_hz,
                gap_s,
            } => all(&[
                ("start_s", start_s, START),
                ("frequency_hz", frequency_hz, HZ),
                ("gap_s", gap_s, HOLD),
            ]),
            Self::SineDwell {
                start_s,
                frequency_hz,
                dwell_s,
            } => all(&[
                ("start_s", start_s, START),
                ("frequency_hz", frequency_hz, HZ),
                ("dwell_s", dwell_s, HOLD),
            ]),
            Self::Chirp {
                start_s,
                from_hz,
                to_hz,
                length_s,
                taper_s,
            } => {
                all(&[
                    ("start_s", start_s, START),
                    ("from_hz", from_hz, HZ),
                    ("to_hz", to_hz, HZ),
                    ("length_s", length_s, [0.02, 1_000.0]),
                    ("taper_s", taper_s, EDGE),
                ])?;
                if 2.0 * taper_s > length_s {
                    return Err(format!(
                        "{path}/taper_s must not exceed half of length_s, got {taper_s}"
                    ));
                }
                Ok(())
            }
        }
    }
}

/// Sine of `turns` within 0..`count`, otherwise 0.
fn cycle(turns: f64, count: f64) -> f64 {
    if turns <= 0.0 || turns >= count {
        0.0
    } else {
        (TAU * turns).sin()
    }
}

fn within(name: &str, value: f64, [low, high]: [f64; 2]) -> Result<(), String> {
    if (low..=high).contains(&value) {
        Ok(())
    } else {
        Err(format!(
            "{name} must be between {low} and {high}, got {value}"
        ))
    }
}

/// Smooth change to new left and right multipliers on the friction.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GripChange {
    pub start_s: f64,
    pub rise_s: f64,
    /// Left and right multipliers once the change is complete.
    pub grip: [f64; 2],
}

/// Optional additions to [`Controls`]. The default reproduces the original
/// single ramp. A missing wave falls back to `start_s` and `ramp_s`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Program {
    /// Scales front and rear steer.
    #[serde(deserialize_with = "provided", skip_serializing_if = "Option::is_none")]
    pub steer_wave: Option<Wave>,
    /// Scales the direct drive torques, or `pedal`.
    #[serde(deserialize_with = "provided", skip_serializing_if = "Option::is_none")]
    pub drive_wave: Option<Wave>,
    /// Scales `brake_nm`. Never negative.
    #[serde(deserialize_with = "provided", skip_serializing_if = "Option::is_none")]
    pub brake_wave: Option<Wave>,
    /// Rear brake torque per wheel over the front one, 0 to 1.
    pub rear_brake_ratio: f64,
    /// Peak pedal for the powertrain of `Params::design`, 0 to 1. Zero uses
    /// the direct drive torques.
    pub pedal: f64,
    /// Multipliers on the friction under the left and right wheels. They
    /// belong to the road, so external commands do not replace them.
    pub grip: [f64; 2],
    #[serde(deserialize_with = "provided", skip_serializing_if = "Option::is_none")]
    pub grip_after: Option<GripChange>,
}

impl Default for Program {
    fn default() -> Self {
        Self {
            steer_wave: None,
            drive_wave: None,
            brake_wave: None,
            rear_brake_ratio: 1.0,
            pedal: 0.0,
            grip: [1.0; 2],
            grip_after: None,
        }
    }
}

impl Program {
    /// Left and right friction multipliers.
    pub fn grip_at(&self, time_s: f64) -> [f64; 2] {
        let Some(change) = &self.grip_after else {
            return self.grip;
        };
        let part = smooth(time_s - change.start_s, change.rise_s);
        std::array::from_fn(|i| self.grip[i] + (change.grip[i] - self.grip[i]) * part)
    }

    /// Smallest multiplier on either side at any time.
    pub fn min_grip(&self) -> f64 {
        let after = self.grip_after.map_or(self.grip, |change| change.grip);
        self.grip.into_iter().chain(after).fold(1.0, f64::min)
    }

    pub(crate) fn check(&self, controls: &Controls, params: &Params) -> Result<(), String> {
        for (name, wave) in [
            ("steer_wave", &self.steer_wave),
            ("drive_wave", &self.drive_wave),
            ("brake_wave", &self.brake_wave),
        ] {
            if let Some(wave) = wave {
                wave.check(&format!("program/{name}"))?;
            }
        }
        let grips = |path: &str, grip: [f64; 2]| {
            (0..2).try_for_each(|i| within(&format!("{path}/{i}"), grip[i], [0.1, 1.0]))
        };
        within(
            "program/rear_brake_ratio",
            self.rear_brake_ratio,
            [0.0, 1.0],
        )?;
        within("program/pedal", self.pedal, [0.0, 1.0])?;
        grips("program/grip", self.grip)?;
        if let Some(change) = &self.grip_after {
            within(
                "program/grip_after/start_s",
                change.start_s,
                [0.0, 100_000.0],
            )?;
            within("program/grip_after/rise_s", change.rise_s, [0.01, 1_000.0])?;
            grips("program/grip_after/grip", change.grip)?;
        }
        // The same floor as for `mu` itself.
        let friction = params.mu * self.min_grip();
        if friction < 0.05 {
            return Err(format!(
                "program/grip leaves a friction of {friction:.3}, below the limit 0.05: raise mu or grip"
            ));
        }
        if self.brake_wave.is_some_and(|w| !w.is_nonnegative()) {
            return Err(
                "program/brake_wave must not go negative: use ramp, pulse or half a sine".into(),
            );
        }
        if self.pedal > 0.0 {
            if params.design.is_none() {
                return Err("program/pedal needs a vehicle design with a powertrain".into());
            }
            if controls.front_drive_nm != 0.0 || controls.rear_drive_nm != 0.0 {
                return Err(
                    "program/pedal and the direct drive torques are mutually exclusive".into(),
                );
            }
            if self.drive_wave.is_some_and(|w| !w.is_nonnegative()) {
                return Err(
                    "program/drive_wave must not go negative with a pedal: use ramp, pulse or half a sine"
                        .into(),
                );
            }
        }
        Ok(())
    }
}

impl Controls {
    /// Waves for steer, drive and brake after the fallback to the common ramp.
    pub fn waves(&self) -> [Wave; 3] {
        let ramp = Wave::Ramp {
            start_s: self.start_s,
            rise_s: self.ramp_s,
        };
        self.program.map_or([ramp; 3], |p| {
            [p.steer_wave, p.drive_wave, p.brake_wave].map(|wave| wave.unwrap_or(ramp))
        })
    }

    /// Steer, drive and brake commands at every wheel. The spins matter only
    /// to a powertrain driven by the pedal.
    pub fn commands_at(&self, time_s: f64, params: &Params, spin_rad_s: [f64; 4]) -> Commands {
        let [steer, drive, brake] = self.waves().map(|wave| wave.value(time_s));
        let front = (steer * self.front_steer_deg).to_radians();
        let rear = (steer * self.rear_steer_deg).to_radians();
        let (pedal, rear_brake_ratio) = self
            .program
            .map_or((0.0, 1.0), |p| (p.pedal, p.rear_brake_ratio));
        let drive_nm = match &params.design {
            // A released pedal gives zero through the direct torques below.
            Some(design) if pedal * drive > 0.0 => design
                .powertrain()
                .wheel_torque_nm(pedal * drive, spin_rad_s),
            _ => {
                let (front, rear) = (drive * self.front_drive_nm, drive * self.rear_drive_nm);
                [front, front, rear, rear]
            }
        };
        let front_brake = brake * self.brake_nm;
        let rear_brake = front_brake * rear_brake_ratio;
        Commands {
            steer_rad: [front, front, rear, rear],
            drive_nm,
            brake_nm: [front_brake, front_brake, rear_brake, rear_brake],
        }
    }

    /// Friction multipliers in wheel order.
    pub fn grip_at(&self, time_s: f64) -> [f64; 4] {
        let [left, right] = self.program.map_or([1.0; 2], |p| p.grip_at(time_s));
        [left, right, left, right]
    }
}

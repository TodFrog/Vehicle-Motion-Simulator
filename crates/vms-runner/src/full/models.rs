//! The versions of the full-car model and what each of them allows.
//!
//! A version takes every input of the one before it and adds some. To add one,
//! append an entry to `ALL`, name its inputs in `inputs` and write its schema
//! and an example. When the application version changes, append it to
//! `RELEASES`.
use super::{Case, columns, extended_columns};
use vms_vehicle::{Controls, Input, Params, catalog::Design, wave::Program};

pub const ID: &str = "full-car-14";
pub const MODEL: &str = "full-car-14@1.0.0";
pub const EXTENDED: &str = "full-car-14@1.1.0";
pub const DRIVING: &str = "full-car-14@1.2.0";
pub const AERO: &str = "full-car-14@1.3.0";
pub const REFERENCE: &str = "full-car-14@1.4.0";

#[derive(Debug)]
pub struct Model {
    /// Identifier with the version.
    pub name: &'static str,
    /// Format of a request as JSON Schema.
    pub schema: &'static str,
    /// Inputs that this version added.
    pub adds: &'static [&'static str],
    /// First application version that stored runs of this model.
    since: &'static str,
}

pub static ALL: [Model; 5] = [
    Model {
        name: MODEL,
        schema: include_str!("../../../../examples/full/request.schema.json"),
        adds: &[],
        since: "0.2.0",
    },
    Model {
        name: EXTENDED,
        schema: include_str!("../../../../examples/full/advanced.schema.json"),
        adds: &[
            "transient_combined",
            "nonlinear_suspension",
            "two_track_road",
        ],
        since: "0.3.0",
    },
    Model {
        name: DRIVING,
        schema: include_str!("../../../../examples/full/driving.schema.json"),
        adds: &["vehicle_design", "command_program"],
        since: "0.4.0",
    },
    Model {
        name: AERO,
        schema: include_str!("../../../../examples/full/aero.schema.json"),
        adds: &["longitudinal_still_air"],
        since: "0.5.0",
    },
    Model {
        name: REFERENCE,
        schema: include_str!("../../../../examples/full/reference.schema.json"),
        adds: &["reference_variant"],
        since: "0.6.0",
    },
];

/// Application versions whose stored runs can be read, oldest first.
const RELEASES: [&str; 5] = ["0.2.0", "0.3.0", "0.4.0", "0.5.0", "0.6.0"];

pub fn names() -> Vec<&'static str> {
    ALL.iter().map(|model| model.name).collect()
}

pub fn find(name: &str) -> Option<&'static Model> {
    ALL.iter().find(|model| model.name == name)
}

/// The first version that allows everything in this case.
pub fn of(case: &Case) -> &'static Model {
    let used = inputs(case).map(|(version, used)| used.then_some(version));
    let mut newest_first = ALL.iter().rev();
    let found = newest_first.find(|model| used.contains(&Some(model.name)));
    found.unwrap_or(&ALL[0])
}

/// The inputs that came after the first version: the version that added each,
/// and whether the case uses it.
///
/// This names every input. A new one does not compile until it is listed with
/// its version, because a run stored under a version that does not know all of
/// its inputs would mislead every older application.
#[rustfmt::skip]
fn inputs(case: &Case) -> [(&'static str, bool); 7] {
    let Case { case_id: _, params, input, step_us: _, duration_us: _, seed: _, method: _, terrain } = case;
    let Params {
        design, aero, tire, suspension,
        a_m: _, b_m: _, track_m: _, cg_height_m: _, sprung_mass_kg: _, unsprung_mass_kg: _,
        roll_inertia_kg_m2: _, pitch_inertia_kg_m2: _, yaw_inertia_kg_m2: _, wheel_spin_inertia_kg_m2: _,
        wheel_radius_m: _, spring_n_per_m: _, damper_n_s_per_m: _, tire_n_per_m: _, mu: _,
        longitudinal_stiffness_per_load: _, front_cornering_stiffness_per_load: _,
        rear_cornering_stiffness_per_load: _, slip_speed_mps: _,
    } = params;
    let Input { speed_kmh: _, road: _, controls } = input;
    let Controls {
        program, front_steer_deg: _, rear_steer_deg: _, front_drive_nm: _, rear_drive_nm: _,
        brake_nm: _, start_s: _, ramp_s: _,
    } = controls;
    if let Some(program) = program {
        // All of them came with the program itself.
        let Program {
            steer_wave: _, drive_wave: _, brake_wave: _, rear_brake_ratio: _, pedal: _, grip: _, grip_after: _,
        } = program;
    }
    let variant = design.as_ref().is_some_and(|design| {
        let Design { variant, kind: _, linkage: _, ride: _, power: _, driven: _ } = design;
        variant.is_some()
    });
    [
        (EXTENDED, tire.is_some()),
        (EXTENDED, suspension.is_some()),
        (EXTENDED, terrain.is_some()),
        (DRIVING, design.is_some()),
        (DRIVING, program.is_some()),
        (AERO, aero.is_some()),
        (REFERENCE, variant),
    ]
}

/// Whether `app` is a version whose runs can be read and that already knew
/// what came with the version `since`.
pub fn readable(app: &str, since: &str) -> bool {
    let position = |version| RELEASES.iter().position(|v| *v == version);
    position(app).is_some_and(|app| position(since).is_some_and(|since| since <= app))
}

impl Model {
    pub fn version(&self) -> &'static str {
        self.name.split_once('@').expect("versioned model").1
    }
    /// Whether it knows road profiles and records the tire deformation.
    pub fn extended(&self) -> bool {
        self.name != MODEL
    }
    /// Names of the recorded signals.
    pub fn columns(&self) -> Vec<String> {
        if self.extended() {
            extended_columns()
        } else {
            columns()
        }
    }
    /// Everything that was added up to this version.
    pub fn extensions(&self) -> Vec<&'static str> {
        let through = ALL.iter().take_while(|model| model.name != self.name);
        let before = through.flat_map(|model| model.adds);
        before.chain(self.adds).copied().collect()
    }
    /// Whether runs of this model that `app` stored can be read.
    pub fn readable_from(&self, app: &str) -> bool {
        readable(app, self.since)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::APP_VERSION;

    #[test]
    fn this_version_reads_its_own_runs() {
        assert_eq!(RELEASES.last(), Some(&APP_VERSION));
        assert!(ALL.iter().all(|model| model.readable_from(APP_VERSION)));
    }
}

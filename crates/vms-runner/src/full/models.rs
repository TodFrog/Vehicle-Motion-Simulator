//! The versions of the full-car model and what each of them allows.
//!
//! A version takes every input of the one before it and adds some. To add one,
//! append an entry to `ALL` and write its schema and an example. When the
//! application version changes, append it to `RELEASES`.
use super::{Case, columns, extended_columns};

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
    /// Whether a case uses something that this version added.
    needed: fn(&Case) -> bool,
}

pub static ALL: [Model; 5] = [
    Model {
        name: MODEL,
        schema: include_str!("../../../../examples/full/request.schema.json"),
        adds: &[],
        since: "0.2.0",
        needed: |_| true,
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
        needed: |case| {
            case.params.tire.is_some() || case.params.suspension.is_some() || case.terrain.is_some()
        },
    },
    Model {
        name: DRIVING,
        schema: include_str!("../../../../examples/full/driving.schema.json"),
        adds: &["vehicle_design", "command_program"],
        since: "0.4.0",
        needed: |case| case.params.design.is_some() || case.input.controls.program.is_some(),
    },
    Model {
        name: AERO,
        schema: include_str!("../../../../examples/full/aero.schema.json"),
        adds: &["longitudinal_still_air"],
        since: "0.5.0",
        needed: |case| case.params.aero.is_some(),
    },
    Model {
        name: REFERENCE,
        schema: include_str!("../../../../examples/full/reference.schema.json"),
        adds: &["reference_variant"],
        since: "0.6.0",
        needed: |case| case.params.design.is_some_and(|d| d.variant.is_some()),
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
    let mut newest_first = ALL.iter().rev();
    let found = newest_first.find(|model| (model.needed)(case));
    found.expect("the first version needs nothing")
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

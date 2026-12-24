//! Single full vehicle runs resolve to the reference CPU/f64 solver.
use crate::{APP_VERSION, Error, Result, digest, request};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;
use vms_vehicle::profile::Profile;
use vms_vehicle::{Controls, Input, Method, Params, Road, Stepper};

mod format;
pub mod models;
mod run;
pub mod scenarios;
mod signals;
pub mod terrain;
pub mod tire_test;
mod trace;
pub use format::{CASE_LIMIT, parse};
pub use models::{AERO, DRIVING, EXTENDED, MODEL, REFERENCE};
pub use run::{run, run_with_trace};
pub use signals::{Sample, columns, extended_columns, write_signals};
use terrain::Terrain;
pub use trace::{load_trace, load_trace_with_warning, preview, preview_with_warning};

/// Steps of the longest test.
pub const MAX_TICKS: u32 = 40_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    pub case_id: String,
    pub params: Params,
    pub input: Input,
    pub step_us: u32,
    pub duration_us: u32,
    pub seed: u64,
    pub method: Method,
    /// The spec and table are immutable. A sweep shares the resolved table.
    pub terrain: Option<Arc<Terrain>>,
}

impl Default for Case {
    fn default() -> Self {
        Self {
            case_id: "ride-01".into(),
            params: Params::default(),
            input: Input {
                speed_kmh: 30.,
                road: Road {
                    track: vms_vehicle::Track::Both,
                    front_distance_m: 5.,
                    height_m: 0.05,
                    length_m: 1.,
                },
                controls: Controls::default(),
            },
            step_us: 1000,
            duration_us: 2_400_000,
            seed: 42,
            method: Method::Ros2w,
            terrain: None,
        }
    }
}

/// The field that a message of the vehicle model is about. The message starts
/// with its name, or with an axle, a part and a name ("front tire peak_x ...").
fn locate(input: &Value, message: &str) -> String {
    let words: Vec<_> = message.split_whitespace().take(3).collect();
    let paths = match words[..] {
        [axle @ ("front" | "rear"), part, name] => {
            let part = format!("/vehicle/{part}/{}", usize::from(axle == "rear"));
            vec![format!("{part}/{name}"), part]
        }
        [name, ..] => ["/vehicle", "/road", "/controls", "/solver", ""]
            .map(|parent| format!("{parent}/{name}"))
            .into(),
        [] => vec![],
    };
    let found = paths.into_iter().find(|p| input.pointer(p).is_some());
    found.unwrap_or_else(|| "/".into())
}

impl Case {
    /// Rebuild the resolved road atomically, preserving stored nodes if unchanged.
    pub fn reseed(&mut self, seed: u64) -> Result<()> {
        if let Some(t) = &self.terrain
            && t.seed != seed
        {
            self.terrain = Some(Arc::new(Terrain::resolve(t.spec.clone(), seed, None)?));
        }
        self.seed = seed;
        Ok(())
    }
    pub fn profile(&self) -> Option<&Profile> {
        self.terrain.as_ref().map(|t| t.table.as_ref())
    }
    pub fn model(&self) -> &'static str {
        models::of(self).name
    }
    pub fn environment(&self) -> vms_vehicle::Environment<'_> {
        vms_vehicle::Environment {
            profile: self.profile(),
            ..Default::default()
        }
    }
    /// The solver every driver of this case uses.
    pub fn stepper(&self) -> Stepper<'_> {
        Stepper::new(&self.params, &self.input, self.method, self.step_us)
    }
    /// Whether ticks are divided as the run needs it.
    fn adaptive(&self) -> bool {
        match self.method {
            Method::Ros2w => self.params.tire_model().deflects(),
            Method::Rk4 => false,
        }
    }
    pub fn validate(&self) -> Result<()> {
        request::check_case_id(&self.case_id)?;
        if !(1..=1_000).contains(&self.step_us) {
            return Err(Error::invalid(
                "/solver/step_us",
                "expected 1..1000 us within model bounds",
            ));
        }
        if !self.duration_us.is_multiple_of(self.step_us)
            || !(1..=MAX_TICKS).contains(&self.ticks())
        {
            return Err(Error::invalid(
                "/solver/duration_us",
                "expected 1..40000 integer steps",
            ));
        }
        if let Some(t) = &self.terrain {
            if self.seed != t.seed || self.input.road != terrain::no_bump() {
                return Err(Error::invalid(
                    "/road",
                    "rebuild the profile after changing its seed or road",
                ));
            }
            t.table
                .validate_step(
                    self.input.speed_kmh / 3.6,
                    f64::from(self.step_us) * 1e-6 / f64::from(self.substeps()),
                )
                .map_err(|e| Error::invalid("/road", &e))?;
        }
        self.stepper()
            .validate(&self.environment())
            .map_err(|e| Error::invalid(&locate(&self.to_json(), &e), &e))
    }
    pub fn substeps(&self) -> u32 {
        self.method.substeps(self.step_us)
    }
    pub fn ticks(&self) -> u32 {
        self.duration_us.checked_div(self.step_us).unwrap_or(0)
    }
    pub fn hash(&self) -> String {
        self.hash_for(APP_VERSION)
    }
    /// Rebuild a receipt with its original application version during verification.
    pub fn hash_for(&self, version: &str) -> String {
        self.hash_of(&self.to_json(), version)
    }
    fn hash_of(&self, input: &Value, version: &str) -> String {
        /// Sorted by name, like every JSON object of the program.
        #[derive(Serialize)]
        struct Payload<'a> {
            app_version: &'a str,
            input: &'a Value,
            model: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            profile_sha256: Option<&'a str>,
        }
        let payload = Payload {
            app_version: version,
            input,
            model: self.model(),
            profile_sha256: self.terrain.as_ref().map(|t| t.sha256.as_str()),
        };
        digest(&serde_json::to_vec(&payload).expect("a JSON value"))
    }
    fn aero_description(&self) -> Option<Value> {
        self.params.aero.map(|aero| {
            json!({
                "model":"longitudinal_still_air",
                "factor_kg_per_m":aero.factor_kg_per_m(),
            })
        })
    }
    pub fn describe(&self) -> Value {
        let input = self.to_json();
        let mut out = json!({"schema_version":"1.0","kind":"plan","status":"planned","case_id":self.case_id,
            "observation":"at_grid_time","model":self.model(),"plan_hash":self.hash_of(&input, APP_VERSION),"source":null,
            "method":self.method.id(),"substeps":self.substeps(),"ticks":self.ticks(),"samples":u64::from(self.ticks())+1,
            "backend":"cpu","precision":"f64","reason":"single_run_cpu_reference"});
        // Moved, not copied by `json!`: a road table can have 65,536 rows.
        out["input"] = input;
        if let Some(t) = &self.terrain {
            out["profile"] = t.describe();
        }
        if let Some(info) = self.aero_description() {
            out["aero"] = info;
        }
        if models::of(self).extended() {
            out["tire_model"] = json!(self.params.tire_model().id());
            out["suspension_model"] = json!(if self.params.suspension.is_some() {
                "nonlinear"
            } else {
                "linear"
            });
            if self.adaptive() {
                out["adaptive_max_substeps"] = json!(vms_vehicle::MAX_SUBDIVISIONS);
                out["substep_policy"] = json!("adaptive_dyadic");
            }
        }
        out
    }
}

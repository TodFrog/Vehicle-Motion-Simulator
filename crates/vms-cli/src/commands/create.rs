//! Case creation from the choices shared with the desktop.
use crate::io;
use crate::reply::{self, internal, invalid};
use clap::Args;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use vms_runner::{self as vms, Error, Result, full};
use vms_vehicle::catalog::{Design, Driven, Linkage, Power, Ride, Variant, VehicleKind};

/// Clap parser that accepts exactly the stable identifiers of the catalog.
fn choice<T: Copy + Send + Sync + 'static>(
    all: &'static [T],
    id: fn(T) -> &'static str,
) -> impl TypedValueParser<Value = T> {
    PossibleValuesParser::new(all.iter().map(move |&x| id(x))).map(move |s| {
        *all.iter()
            .find(|&&x| id(x) == s)
            .expect("listed identifier")
    })
}

/// The body classes with their common equipment, then the reference cars.
fn vehicle() -> impl TypedValueParser<Value = Design> {
    let classes = VehicleKind::ALL.map(|kind| (kind.id(), Design::standard(kind)));
    let references = Variant::ALL.map(|car| (car.short(), Design::reference(car)));
    let all: Vec<_> = classes.into_iter().chain(references).collect();
    PossibleValuesParser::new(all.iter().map(|v| v.0)).map(move |name| {
        let found = all.iter().find(|v| v.0 == name);
        found.expect("listed identifier").1
    })
}

/// Create a full-car case from catalog choices, on stdout or in a new file.
#[derive(Args)]
pub(crate) struct Create {
    /// Scenario id from `vms catalog`. It also becomes the case_id.
    #[arg(long)]
    scenario: String,
    /// Vehicle class or a reference variant, e.g. ioniq5.
    #[arg(long, default_value = "sedan", value_parser = vehicle())]
    vehicle: Design,
    #[arg(long, value_parser = choice(&Ride::ALL, Ride::id))]
    ride: Option<Ride>,
    /// torsion_beam and leaf_axle are rear only.
    #[arg(long, value_parser = choice(&Linkage::ALL, Linkage::id))]
    front_suspension: Option<Linkage>,
    #[arg(long, value_parser = choice(&Linkage::ALL, Linkage::id))]
    rear_suspension: Option<Linkage>,
    #[arg(long, value_parser = choice(&Power::ALL, Power::id))]
    power: Option<Power>,
    /// Driven axles.
    #[arg(long, value_parser = choice(&Driven::ALL, Driven::id))]
    drive: Option<Driven>,
    /// Longitudinal drag. Defaults on for ioniq5 and off for generic vehicles.
    #[arg(long, value_parser = ["off", "on"])]
    aero: Option<String>,
    /// Drag coefficient, 0..2. Requires --aero on.
    #[arg(long)]
    cd: Option<f64>,
    /// Projected frontal area, 0.1..10 square metres. Requires --aero on.
    #[arg(long)]
    front_area_m2: Option<f64>,
    /// Air density, 0.1..2 kg/m^3. Requires --aero on.
    #[arg(long)]
    density_kg_m3: Option<f64>,
    /// Initial speed. Defaults to the recommendation of the scenario.
    #[arg(long)]
    speed_kmh: Option<f64>,
    /// Simulated time. Defaults to the recommendation of the scenario.
    #[arg(long)]
    duration_s: Option<f64>,
    /// Integration and output step.
    #[arg(long, default_value_t = 1000)]
    step_us: u32,
    /// ros2w also runs in sweeps. rk4 is the slower CPU reference.
    #[arg(long, default_value = "ros2w", value_parser = ["ros2w", "rk4"])]
    method: String,
    #[arg(long, default_value_t = 42)]
    seed: u64,
    /// New case file. Without it, or with -, stdout carries the case itself.
    #[arg(long)]
    out: Option<PathBuf>,
}

fn duration_us(seconds: f64) -> Result<u32> {
    let us = (seconds * 1e6).round();
    // One nanosecond absorbs decimal rounding, not a real fraction of a step.
    if (1.0..=f64::from(u32::MAX)).contains(&us) && (seconds * 1e6 - us).abs() < 1e-3 {
        Ok(us as u32)
    } else {
        Err(invalid("expected a positive time in whole microseconds").at("--duration-s"))
    }
}

impl Create {
    fn case(&self) -> Result<full::Case> {
        let scenario = full::scenarios::find(&self.scenario).ok_or_else(|| {
            let ids: Vec<_> = full::scenarios::ALL.iter().map(|s| s.id).collect();
            Error::new(
                2,
                "UNKNOWN_SCENARIO",
                "validate",
                format!("expected one of: {}", ids.join(", ")),
            )
            .at("--scenario")
        })?;
        let mut design = self.vehicle;
        design.ride = self.ride.unwrap_or(design.ride);
        design.power = self.power.unwrap_or(design.power);
        design.driven = self.drive.unwrap_or(design.driven);
        design.linkage = [
            self.front_suspension.unwrap_or(design.linkage[0]),
            self.rear_suspension.unwrap_or(design.linkage[1]),
        ];
        design.check().map_err(|e| {
            let path = if design.variant.is_some() && design.power != self.vehicle.power {
                "/vehicle/design/power"
            } else if design.variant.is_some() && design.driven != self.vehicle.driven {
                "/vehicle/design/driven"
            } else {
                "/vehicle/design/linkage/0"
            };
            invalid(e).at(path)
        })?;

        let mut base = full::Case {
            case_id: scenario.id.into(),
            params: design.params(),
            step_us: self.step_us,
            duration_us: self
                .duration_s
                .map_or(Ok(scenario.duration_us), duration_us)?,
            seed: self.seed,
            method: self.method.clone(),
            ..Default::default()
        };
        if self.aero.as_deref() == Some("off") {
            base.params.aero = None;
        }
        if self.aero.as_deref() == Some("on") {
            let default = design.aero();
            base.params.aero = Some(vms_vehicle::Aero {
                cd: self.cd.unwrap_or(default.cd),
                front_area_m2: self.front_area_m2.unwrap_or(default.front_area_m2),
                density_kg_m3: self.density_kg_m3.unwrap_or(default.density_kg_m3),
            });
        } else if let Some((flag, _)) = [
            ("--cd", self.cd),
            ("--front-area-m2", self.front_area_m2),
            ("--density-kg-m3", self.density_kg_m3),
        ]
        .into_iter()
        .find(|(_, value)| value.is_some())
        {
            return Err(invalid(format!("{flag} requires --aero on")).at(flag));
        }
        base.input.speed_kmh = self.speed_kmh.unwrap_or(scenario.speed_kmh);
        let mut case = full::scenarios::apply(scenario, &base)?;
        case.case_id = scenario.id.into();
        case.validate()?;

        let kept = case.params == base.params
            && case.input.speed_kmh == base.input.speed_kmh
            && (case.step_us, case.duration_us, case.seed)
                == (base.step_us, base.duration_us, base.seed)
            && case.method == base.method;
        if !kept {
            return Err(internal(
                "create",
                "the scenario replaced a chosen vehicle or test condition",
            ));
        }
        Ok(case)
    }

    pub(super) fn run(self, _: &Path) -> Result<Value> {
        let case = self.case()?;
        let body = case.to_json();
        let mut bytes = serde_json::to_vec_pretty(&body).map_err(|e| internal("create", e))?;
        bytes.push(b'\n');
        // What a later command reads must be the case that was checked here.
        let read = full::parse(&bytes)?;
        if read.hash() != case.hash() {
            return Err(internal("create", "the case changed when it was read back"));
        }
        let Some(out) = io::new_file(self.out) else {
            return Ok(body);
        };
        vms::write_new(&out, &bytes)?;
        let mut summary = json!({"scenario":self.scenario,"design":case.params.design,
            "speed_kmh":case.input.speed_kmh,"duration_s":f64::from(case.duration_us)/1e6,
            "step_us":case.step_us,"samples":u64::from(case.ticks())+1,
            "method":case.method,"seed":case.seed});
        if let Some(aero) = case.params.aero {
            summary["aero"] = json!(aero);
        }
        Ok(reply::body(
            "create",
            json!({"status":"created","file":out.display().to_string(),
                "case_id":case.case_id,"model":case.model(),"plan_hash":case.hash(),
                "summary":summary}),
        ))
    }
}

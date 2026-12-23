//! Opt-in synthetic release check. Set VMS_DRIVING_REPORT to an unused JSON path.
//! Set VMS_REFERENCE_REPORT for the 50 IONIQ 5 trials (separate vehicle contract).
//! cargo test --release -p vms-runner --test driving_hardware -- --ignored --test-threads=1
#![cfg(feature = "batch")]

use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::File,
    io::Write,
    sync::Arc,
    time::{Instant, SystemTime},
};
use vms_compute::{
    Backend, Batch, Budget, Cases, Decision, Deviation, MAX_FULL_GPU_US as MAX_GPU_US, Options,
    Report, SAMPLED_FULL_GPU_US, execute, preflight,
};
use vms_runner::{
    APP_VERSION,
    full::{
        Case, DRIVING, REFERENCE,
        scenarios::{self, ALL},
    },
};
use vms_vehicle::{
    VehicleKind,
    catalog::{self, Design, Driven, Power},
};

fn fleet() -> Vec<Design> {
    let mut fleet = VehicleKind::ALL.map(Design::standard).to_vec();
    fleet.push(Design {
        power: Power::Electric,
        driven: Driven::All,
        ..Design::standard(VehicleKind::Sedan)
    });
    fleet
}

fn label(c: &Case) -> Value {
    json!({"scenario":c.case_id,"design":c.params.design,"speed_kmh":c.input.speed_kmh,
        "duration_us":c.duration_us,"step_us":c.step_us,"seed":c.seed,"case_hash":c.hash()})
}

fn grid(group: &[Case]) -> Batch {
    let first = &group[0];
    assert!(group.iter().all(|c| c.step_us == first.step_us
        && c.duration_us == first.duration_us
        && c.profile() == first.profile()));
    let items = group.iter().map(|c| (c.params, c.input)).collect();
    let cases = match first.profile() {
        None => Cases::Full(items),
        Some(profile) => Cases::Profiled(items, Arc::new(profile.clone())),
    };
    Batch {
        cases,
        step_us: first.step_us,
        steps: first.ticks(),
    }
}

fn run(batch: &Batch, backend: Backend) -> Result<Report, String> {
    let report = execute(
        batch,
        Options {
            backend,
            budget: Budget::Background,
        },
        &mut |_| Decision::Proceed,
    )
    .map_err(|e| format!("{}: {}", e.code, e.message))?;
    if report.backend != backend || report.results.len() != batch.count() {
        return Err("unexpected backend or incomplete output".into());
    }
    if backend == Backend::Gpu
        && batch.step_us * batch.steps > SAMPLED_FULL_GPU_US
        && (report.rechecks_passed != Some(true)
            || !report
                .cpu_rechecks
                .iter()
                .map(|check| check.index)
                .eq(0..batch.count()))
    {
        return Err("missing full CPU audit for extended GPU run".into());
    }
    Ok(report)
}

#[derive(Default)]
struct Audit {
    adapters: BTreeSet<String>,
    maxima: BTreeMap<String, f64>,
    worst: Value,
    rows: Vec<Value>,
    errors: Vec<Value>,
    exclusions: Vec<Value>,
    warnings: Vec<Value>,
    direct: usize,
    prefix: usize,
    cpu_full: usize,
}

impl Audit {
    fn compare(&mut self, group: &[Case], prefix: bool) {
        let batch = grid(group);
        // Isolate an execution or built-in audit failure. Keep the original
        // failure even if every lane passes on a subsequent smaller grid.
        let pair = run(&batch, Backend::Cpu)
            .and_then(|cpu| run(&batch, Backend::Gpu).map(|gpu| (cpu, gpu)));
        let (cpu, gpu) = match pair {
            Ok(pair) => pair,
            Err(reason) => {
                self.errors.push(json!({"stage":"execute","cases":group.iter().map(label).collect::<Vec<_>>(),"reason":reason}));
                if group.len() > 1
                    && (reason.starts_with("GPU_TOLERANCE_FAILED")
                        || reason.starts_with("NUMERICAL_FAILURE")
                        || reason.contains("trajectory"))
                {
                    let (a, b) = group.split_at(group.len() / 2);
                    self.compare(a, prefix);
                    self.compare(b, prefix);
                }
                return;
            }
        };
        self.adapters.insert(gpu.adapter.expect("hardware adapter"));
        for ((c, a), b) in group.iter().zip(&cpu.results).zip(&gpu.results) {
            let key = label(c);
            let diff = Deviation::between(a, b);
            if !diff.within_limits() {
                self.errors
                    .push(json!({"stage":"comparison","case":key,"delta":diff}));
            }
            if a.intervals_at_limit > 0 || b.intervals_at_limit > 0 {
                self.warnings.push(json!({"case":key,"prefix":prefix,"cpu_intervals_at_limit":a.intervals_at_limit,"gpu_intervals_at_limit":b.intervals_at_limit}));
            }
            if self.worst.is_null() || diff.max_scaled_error > self.maxima["max_scaled_error"] {
                self.worst = json!({"case":key,"prefix":prefix,"delta":diff});
            }
            for (name, value) in json!(diff).as_object().unwrap() {
                if let Some(x) = value.as_f64() {
                    self.maxima
                        .entry(name.clone())
                        .and_modify(|v| *v = v.max(x))
                        .or_insert(x);
                }
            }
            self.rows
                .push(json!({"case":key,"prefix":prefix,"delta":diff}));
            if prefix {
                self.prefix += 1;
            } else {
                self.direct += 1;
                self.cpu_full += 1;
            }
        }
    }

    fn scenario(&mut self, s: &scenarios::Scenario, designs: &[Design], model: &str) {
        let mut groups: Vec<Vec<Case>> = Vec::new();
        for design in designs {
            let mut base = Case {
                params: design.params(),
                duration_us: s.duration_us,
                ..Case::default()
            };
            base.input.speed_kmh = s.speed_kmh;
            let mut c = match scenarios::apply(s, &base).and_then(|c| {
                c.validate()?;
                Ok(c)
            }) {
                Ok(c) => c,
                Err(e) => {
                    self.errors.push(json!({"stage":"prepare","scenario":s.id,"design":design,"reason":e.to_string()}));
                    continue;
                }
            };
            assert_eq!(c.model(), model, "inconsistent contract for {}", s.id);
            if c.duration_us > MAX_GPU_US {
                let original = grid(std::slice::from_ref(&c));
                let reason =
                    preflight(&original, Backend::Gpu).expect_err("review GPU duration limit");
                self.exclusions
                    .push(json!({"case":label(&c),"reason":reason.message,"prefix_us":MAX_GPU_US}));
                match run(&original, Backend::Cpu) {
                    Ok(report) => {
                        self.cpu_full += 1;
                        let n = report.results[0].intervals_at_limit;
                        if n > 0 {
                            self.warnings.push(json!({"case":label(&c),"cpu_intervals_at_limit":n,"cpu_only":true}));
                        }
                    }
                    Err(e) => self
                        .errors
                        .push(json!({"stage":"cpu_full","case":label(&c),"reason":e})),
                }
                // Preserve the original chirp and road, only truncate the solver horizon.
                c.duration_us = MAX_GPU_US;
            }
            if let Some(g) = groups.iter_mut().find(|g| g[0].profile() == c.profile()) {
                g.push(c);
            } else {
                groups.push(vec![c]);
            }
        }
        for group in groups {
            self.compare(&group, s.duration_us > MAX_GPU_US);
        }
    }
}

#[test]
#[ignore = "requires a hardware compute adapter, runs every driving scenario"]
fn driving_hardware() {
    check_fleet("VMS_DRIVING_REPORT", DRIVING, &fleet());
}

#[test]
#[ignore = "requires a hardware compute adapter, runs the public-spec reference car"]
fn reference_hardware() {
    check_fleet("VMS_REFERENCE_REPORT", REFERENCE, &[Design::ioniq5()]);
}

fn check_fleet(report_var: &str, model: &str, designs: &[Design]) {
    let start = Instant::now();
    let epoch = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let file = env::var_os(report_var).map(|path| File::create_new(path).expect("new report path"));
    let expected = ALL.len() * designs.len();
    let mut audit = Audit::default();
    for (i, s) in ALL.iter().enumerate() {
        audit.scenario(s, designs, model);
        eprintln!(
            "{}/{} {} errors={} elapsed={:.1}s",
            i + 1,
            ALL.len(),
            s.id,
            audit.errors.len(),
            start.elapsed().as_secs_f64()
        );
    }
    let ok = expected > 0
        && audit.errors.is_empty()
        && audit.direct + audit.prefix == expected
        && audit.cpu_full == expected
        && audit.exclusions.len() == audit.prefix
        && audit.adapters.len() == 1;
    let summary = json!({
        "scope":"synthetic open-loop numerical comparison, not real-vehicle validation",
        "version":APP_VERSION,"model":model,"catalog":catalog::VERSION,
        "started_unix_s":epoch,"elapsed_s":start.elapsed().as_secs_f64(),
        "os":env::consts::OS,"arch":env::consts::ARCH,"adapters":audit.adapters,
        "budget":"background","reference":"CPU f64","candidate":"GPU f32",
        "vehicle_kinds":designs.iter().map(|d|d.kind.id()).collect::<BTreeSet<_>>().len(),
        "designs":designs.len(),"standard_designs":designs.iter().filter(|d|**d == Design::standard(d.kind)).count(),
        "scenarios":ALL.len(),"requested":expected,"cpu_full":audit.cpu_full,
        "gpu_full":audit.direct,"gpu_prefix":audit.prefix,"gpu_full_excluded":audit.exclusions.len(),
        "errors":audit.errors.len(),"warning_rows":audit.warnings.len(),"scaled_limit":1.0,
        "max_errors":audit.maxima,"worst":audit.worst,"passed_within_scope":ok,
    });
    eprintln!("{summary}");
    if let Some(mut file) = file {
        serde_json::to_writer_pretty(
            &mut file,
            &json!({"summary":summary,"fleet":designs,"exclusions":audit.exclusions,
            "warnings":audit.warnings,"errors":audit.errors,"comparisons":audit.rows}),
        )
        .unwrap();
        file.write_all(b"\n").unwrap();
        file.sync_all().unwrap();
    }
    assert!(ok, "driving comparison failed: {:?}", audit.errors.first());
}

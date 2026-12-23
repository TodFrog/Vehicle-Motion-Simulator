use super::*;
use crate::world::Rig;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use vms_vehicle as vehicle;

#[derive(Default)]
struct Clock {
    pending: VecDeque<(u64, Commands)>,
    command: Commands,
    source_us: Option<u64>,
}

impl Clock {
    fn update(
        &mut self,
        ecu: Option<Ecu>,
        time_us: u64,
        stats: &mut Stats,
        compute: impl FnOnce() -> Result<Commands, String>,
    ) -> Result<bool, String> {
        let due = ecu.is_none_or(|e| time_us.is_multiple_of(u64::from(e.period_us)));
        let delay = ecu.map_or(0, |e| u64::from(e.delay_us));
        if due {
            let command = compute()?;
            stats.computations += 1;
            if ecu.is_some_and(|e| e.delay_us > e.deadline_us) {
                stats.deadline_misses += 1;
            }
            self.pending.push_back((time_us, command));
        }
        // Fixed delay and one issue per period mean at most one arrival.
        if self
            .pending
            .front()
            .is_some_and(|(t, _)| t + delay <= time_us)
        {
            let (from, c) = self.pending.pop_front().expect("due command");
            self.source_us = Some(from);
            self.command = c;
            stats.applications += 1;
        }
        Ok(due)
    }
}

fn warnings(lab: &Lab, stats: &Stats, limited: bool) -> Vec<String> {
    let mut out = Vec::new();
    if stats.deadline_misses > 0 {
        out.push(format!(
            "ECU delay exceeded the simulated deadline on {} computations",
            stats.deadline_misses
        ));
    }
    if stats.applications == 0 {
        out.push("No command arrived before the end of the experiment".into())
    }
    if lab.world.traffic.len() > MAX_TARGETS_SHOWN {
        out.push(format!("Showing the first {MAX_TARGETS_SHOWN} traffic targets; sensors and statistics cover all targets"));
    }
    if !lab.world.sensors.is_empty() && stats.deliveries == 0 {
        out.push("No sensor reports arrived during the experiment".into());
    }
    if stats.overlap_ticks > 0 {
        out.push("Vehicle outlines overlapped; no collision force is modeled".into());
    }
    if limited {
        out.push("The numerical refinement limit was reached".into())
    }
    out
}

/// Record grid-time observations before integrating each interval. Without
/// external inputs the vehicle retains its own continuous off-grid commands.
pub fn simulate(
    case: &Case,
    lab: &Lab,
    mut cancel: impl FnMut() -> bool,
) -> Result<Outcome, String> {
    let start = Instant::now();
    lab.validate(case)?;
    let input_hash = Outcome::hash_inputs(case, lab)?;
    let (p, u) = (&case.params, &case.input);
    let dt = f64::from(case.step_us) * 1e-6;
    let internal_dt = dt / f64::from(case.substeps());
    let mut state = vehicle::initial(p, u);
    let mut rig = Rig::new(&lab.world, p, case.step_us)?;
    let external = lab.driver.is_some() || lab.ecu.is_some() || rig.controls_speed();
    let mut clock = Clock::default();
    let mut stats = Stats::default();
    let mut solver = Duration::ZERO;
    let mut refinement_limited = false;
    let n = case.ticks() as usize + 1;
    let mut samples = Vec::with_capacity(n);
    let mut frames = Vec::with_capacity(n);
    let rk4 = case.method == "rk4";
    for tick in 0..=case.ticks() {
        if cancel() {
            return Err("cancelled".into());
        }
        let time_us = u64::from(tick) * u64::from(case.step_us);
        let time_s = f64::from(tick) * dt;
        let fail = |e: String| format!("tick {tick}, t={time_us} us: {e}");
        let mut env = case.environment();
        // Rig checks the incoming vehicle state before sampling the scene.
        rig.step(time_us, &state).map_err(fail)?;
        env.check_step(p, &state, internal_dt).map_err(fail)?;
        let computed = clock
            .update(lab.ecu, time_us, &mut stats, || {
                let cmd = if let Some(driver) = &lab.driver {
                    driver.commands(case, time_us, &state)
                } else {
                    let spin = std::array::from_fn(|i| state[idx::SPIN + i]);
                    rig.commands(u.controls.commands_at(time_s, p, spin), &state)
                };
                if external {
                    let mut check = env;
                    check.commands = Some(cmd);
                    check.validate(p, u, case.step_us, rk4)?;
                }
                Ok(cmd)
            })
            .map_err(fail)?;
        if external {
            env.commands = Some(clock.command);
        }
        let obs = vehicle::observe_with(p, u, time_s, &state, env);
        if !obs.channels().iter().all(|x| x.is_finite()) {
            return Err(fail("nonfinite observation".into()));
        }
        let frame = stats.record(
            rig.frame(),
            frames.last(),
            clock.command,
            computed,
            clock.source_us,
        );
        frames.push(frame);
        samples.push(Sample { time_s, state, obs });
        if tick < case.ticks() {
            let before = Instant::now();
            if rk4 {
                vehicle::try_step_rk4_with(p, u, time_s, dt, &mut state, env).map_err(fail)?;
            } else {
                let report =
                    vehicle::try_step_with(p, u, time_s, dt, &mut state, env).map_err(fail)?;
                refinement_limited |= report.limit_reached;
            }
            solver += before.elapsed();
        }
    }
    let elapsed_s = start.elapsed().as_secs_f64();
    let solver_s = solver.as_secs_f64();
    let duration = f64::from(case.duration_us) * 1e-6;
    let timing = Timing {
        elapsed_s,
        solver_s,
        solver_s_per_sim_s: solver_s / duration,
        total_s_per_sim_s: elapsed_s / duration,
    };
    let warnings = warnings(lab, &stats, refinement_limited);
    Ok(Outcome {
        input_hash,
        samples,
        frames,
        stats,
        refinement_limited,
        warnings,
        timing,
    })
}

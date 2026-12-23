use super::*;
use crate::world::{Rig, Rules};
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
    fn due(ecu: Option<Ecu>, time_us: u64) -> bool {
        ecu.is_none_or(|e| time_us.is_multiple_of(u64::from(e.period_us)))
    }

    fn update(
        &mut self,
        ecu: Option<Ecu>,
        time_us: u64,
        stats: &mut Stats,
        compute: impl FnOnce() -> Result<Commands, String>,
    ) -> Result<bool, String> {
        let due = Self::due(ecu, time_us);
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
    if lab.map.is_some() && lab.target_count() > MAX_TARGETS_SHOWN {
        out.push(format!("Showing the first {MAX_TARGETS_SHOWN} targets in traffic then obstacle order. All targets are sensed and included in statistics."));
    } else if lab.world.traffic.len() > MAX_TARGETS_SHOWN {
        out.push(format!("Showing the first {MAX_TARGETS_SHOWN} traffic targets; sensors and statistics cover all targets"));
    }
    if !lab.world.sensors.is_empty() && stats.deliveries == 0 {
        out.push("No sensor reports arrived during the experiment".into());
    }
    if stats.first_road_departure_us.is_some() {
        out.push("The vehicle centre left the selected road width".into());
    }
    if stats.route_end_us.is_some() {
        out.push("Passed the final road cross-section. Steering commands ramp toward zero and longitudinal commands continue.".into());
    }
    if stats.first_obstacle_overlap_us.is_some() {
        out.push("Vehicle and obstacle outlines overlapped. No impact forces are applied.".into());
    } else if stats.overlap_ticks > 0 {
        out.push("Vehicle outlines overlapped; no collision force is modeled".into());
    }
    if limited {
        out.push("The numerical refinement limit was reached".into())
    }
    out
}

/// Record grid-time observations before integrating each interval. Without
/// external inputs the vehicle retains its own continuous off-grid commands.
pub fn simulate(case: &Case, lab: &Lab, cancel: impl FnMut() -> bool) -> Result<Outcome, String> {
    simulate_by(Rules::Current, case, lab, cancel)
}

/// As [`simulate`], also for a run that was saved under earlier rules.
pub fn simulate_by(
    rules: Rules,
    case: &Case,
    lab: &Lab,
    mut cancel: impl FnMut() -> bool,
) -> Result<Outcome, String> {
    let start = Instant::now();
    lab.validate(case)?;
    let input_hash = Outcome::hash_inputs(case, lab)?;
    let (p, u) = (&case.params, &case.input);
    let stepper = case.stepper();
    let mut state = vehicle::initial(p, u);
    let mut rig = Rig::new(&lab.world, p, case.step_us)?.with_rules(rules);
    if let Some(map) = &lab.map {
        rig = rig.with_obstacles(&map.obstacles);
    }
    let mut follower = path::Follower::new(lab)?;
    let external =
        lab.driver.is_some() || lab.ecu.is_some() || rig.controls_speed() || follower.is_some();
    let mut clock = Clock::default();
    let mut stats = Stats::default();
    let mut solver = Duration::ZERO;
    let mut refinement_limited = false;
    let n = case.ticks() as usize + 1;
    let mut samples = Vec::with_capacity(n);
    let mut frames = Vec::with_capacity(n);
    for tick in 0..=case.ticks() {
        if cancel() {
            return Err("cancelled".into());
        }
        let time_us = u64::from(tick) * u64::from(case.step_us);
        let time_s = stepper.time_s(tick);
        let fail = |e: String| format!("tick {tick}, t={time_us} us: {e}");
        let mut env = case.environment();
        // Rig checks the incoming vehicle state before sampling the scene.
        rig.step(time_us, &state).map_err(fail)?;
        stepper.check(&env, &state).map_err(fail)?;
        let due = Clock::due(lab.ecu, time_us);
        let tracking = follower
            .as_mut()
            .map(|path| path.observe(p, &state, time_us, due));
        if let Some(t) = tracking {
            if t.past_end {
                stats.route_end_us.get_or_insert(time_us);
            } else {
                stats.max_abs_offset_m =
                    Some(stats.max_abs_offset_m.unwrap_or(0.).max(t.offset_m.abs()));
            }
            if t.outside {
                stats.first_road_departure_us.get_or_insert(time_us);
            }
        }
        if stats.first_obstacle_overlap_us.is_none()
            && let Some(index) = rig.frame().targets[lab.world.traffic.len()..]
                .iter()
                .position(|t| t.is_some_and(|t| t.overlap))
        {
            stats.first_obstacle_overlap_us = Some(time_us);
            stats.first_obstacle_id = lab
                .target_name(index + lab.world.traffic.len())
                .map(str::to_owned);
        }
        let computed = clock
            .update(lab.ecu, time_us, &mut stats, || {
                let mut cmd = if let Some(driver) = &lab.driver {
                    driver.commands(case, time_us, &state)
                } else {
                    let spin = std::array::from_fn(|i| state[idx::SPIN + i]);
                    rig.commands(u.controls.commands_at(time_s, p, spin), &state)
                };
                if let Some(t) = tracking {
                    cmd.steer_rad = [t.steering_rad, t.steering_rad, 0., 0.];
                }
                if external {
                    let mut check = env;
                    check.commands = Some(cmd);
                    stepper.validate(&check)?;
                }
                Ok(cmd)
            })
            .map_err(fail)?;
        if external {
            env.commands = Some(clock.command);
        }
        // The step starts from these forces, so they count as solver time.
        let before = Instant::now();
        let stage = stepper.evaluate(env, time_s, &state);
        solver += before.elapsed();
        let obs = *stage.observations();
        if !obs.is_finite() {
            return Err(fail("nonfinite observation".into()));
        }
        let mut frame = stats.record(
            rig.frame(),
            frames.last(),
            clock.command,
            computed,
            clock.source_us,
        );
        frame.tracking = tracking;
        frames.push(frame);
        samples.push(Sample { time_s, state, obs });
        if tick < case.ticks() {
            let before = Instant::now();
            let (next, report) = stage.advance().map_err(fail)?;
            solver += before.elapsed();
            refinement_limited |= report.limit_reached;
            state = next;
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
    let mut warnings = warnings(lab, &stats, refinement_limited);
    if let Some(path) = follower {
        if path.envelope_limited {
            warnings.push("Route steering target limited by angle or speed. No automatic speed reduction for bends.".into());
        }
        if path.behind {
            warnings.push("Route target behind the rear axle. Tracking may fail on tight turns or after departure.".into());
        }
        if path.off_end {
            warnings.push("Crossed the end plane outside the selected road width.".into());
        }
    }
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

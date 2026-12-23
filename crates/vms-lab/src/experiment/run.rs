use super::*;
use crate::control::Control;
use crate::world::{Rig, Rules};
use std::time::{Duration, Instant};
use vms_vehicle as vehicle;

/// Record grid-time observations before integrating each interval. Without
/// external inputs the vehicle retains its own continuous off-grid commands.
pub fn simulate(case: &Case, lab: &Lab, cancel: impl FnMut() -> bool) -> Result<Outcome, Error> {
    simulate_by(Rules::Current, case, lab, cancel)
}

/// As [`simulate`], also for a run that was saved under earlier rules.
pub fn simulate_by(
    rules: Rules,
    case: &Case,
    lab: &Lab,
    mut cancel: impl FnMut() -> bool,
) -> Result<Outcome, Error> {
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
    let mut control = Control::new(case, lab, &rig)?;
    let mut stats = Stats::default();
    let mut solver = Duration::ZERO;
    let mut refinement_limited = false;
    let n = case.ticks() as usize + 1;
    let mut samples = Vec::with_capacity(n);
    let mut frames = Vec::with_capacity(n);
    for tick in 0..=case.ticks() {
        if cancel() {
            return Err(Error::Cancelled);
        }
        let time_us = u64::from(tick) * u64::from(case.step_us);
        let time_s = stepper.time_s(tick);
        let fail = |e: String| format!("tick {tick}, t={time_us} us: {e}");
        let mut env = case.environment();
        // Rig checks the incoming vehicle state before sampling the scene.
        rig.step(time_us, &state).map_err(fail)?;
        stepper.check(&env, &state).map_err(fail)?;
        let tracking = control.track(time_us, &state);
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
        let computed = control
            .update(time_us, time_s, &state, &rig, tracking, &mut stats)
            .map_err(fail)?;
        env.commands = control.applied();
        // The step starts from these forces, so they count as solver time.
        let before = Instant::now();
        let stage = stepper.evaluate(env, time_s, &state);
        solver += before.elapsed();
        let obs = *stage.observations();
        if !obs.is_finite() {
            return Err(fail("nonfinite observation".into()).into());
        }
        let mut frame = stats.record(
            rig.frame(),
            frames.last(),
            control.clock.command,
            computed,
            control.clock.source_us,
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
    let follower = control.follower.as_ref();
    let warnings = warnings::collect(lab, &stats, refinement_limited, follower);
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

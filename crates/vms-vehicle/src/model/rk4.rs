use super::evaluate;
use crate::{Environment, Input, Params, RK4_MAX_STEP_US, State};

/// Number of equal internal steps [`step_rk4`] takes for one outer step.
pub fn rk4_substeps(step_us: u32) -> u32 {
    step_us.div_ceil(RK4_MAX_STEP_US).max(1)
}

/// Advances `state` with classical fourth-order Runge-Kutta, subdivided by
/// [`rk4_substeps`]. A slow explicit reference for [`crate::step`]: check inputs with
/// [`crate::validate_rk4`], because wheel spin is stiff at low speed.
pub fn step_rk4(params: &Params, input: &Input, time_s: f64, dt_s: f64, state: &mut State) {
    let env = Environment::default();
    let count = rk4_substeps((dt_s * 1e6).round() as u32);
    let h = dt_s / f64::from(count);
    for n in 0..count {
        rk4(params, input, env, time_s + f64::from(n) * h, h, state);
    }
}

fn rk4(
    params: &Params,
    input: &Input,
    env: Environment<'_>,
    time_s: f64,
    h: f64,
    state: &mut State,
) {
    rk4_interval::<false>(params, input, env, time_s, h, state)
        .expect("unchecked reference integration cannot fail");
}

/// As [`step_rk4`] with `env` held constant, checking the actual rates at all four stages of
/// every internal step. Initial-speed bounds alone can miss a free-spinning
/// unloaded wheel. As in [`crate::try_step_with`], the caller validates inputs and
/// the initial state, and gets the original state back on any failure.
pub fn try_step_rk4_with(
    params: &Params,
    input: &Input,
    time_s: f64,
    dt_s: f64,
    state: &mut State,
    env: Environment<'_>,
) -> Result<(), String> {
    let count = rk4_substeps((dt_s * 1e6).round() as u32);
    let h = dt_s / f64::from(count);
    let mut next = *state;
    for n in 0..count {
        rk4_interval::<true>(params, input, env, time_s + f64::from(n) * h, h, &mut next)?;
        crate::check_state(&next)?;
        env.check_step(params, &next, h)?;
    }
    *state = next;
    Ok(())
}

fn rk4_interval<const CHECK: bool>(
    params: &Params,
    input: &Input,
    env: Environment<'_>,
    time_s: f64,
    h: f64,
    state: &mut State,
) -> Result<(), String> {
    let start = *state;
    let rate = |offset: f64, slope: &State| -> Result<State, String> {
        let at: State = std::array::from_fn(|i| start[i] + offset * slope[i]);
        let e = evaluate(params, input, env, time_s + offset, &at);
        if CHECK {
            for i in 0..4 {
                let x = h * e.decay_x[i];
                let y = h * e.decay_y[i];
                let spin = -h * e.spin_slope[i];
                if !(0.0..=2.5).contains(&x)
                    || !(0.0..=2.5).contains(&y)
                    || !(0.0..=2.0).contains(&spin)
                {
                    return Err(format!(
                        "wheel {i} is too stiff for rk4 at t={} s (h*rate x={x}, y={y}, spin={spin}); use a smaller step_us or ros2w",
                        time_s + offset
                    ));
                }
            }
        }
        Ok(e.rate)
    };
    let k1 = rate(0.0, &[0.0; 36])?;
    let k2 = rate(0.5 * h, &k1)?;
    let k3 = rate(0.5 * h, &k2)?;
    let k4 = rate(h, &k3)?;
    for i in 0..state.len() {
        state[i] += h / 6.0 * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{idx::VZ, initial};

    #[test]
    fn rk4_error_falls_with_the_fourth_power_of_the_step() {
        // Constant steer, contact and nonzero slip keep the equations smooth.
        let params = Params::default();
        let mut input = Input {
            speed_kmh: 100.0,
            ..Input::default()
        };
        input.road.front_distance_m = 10_000.0;
        input.controls.front_steer_deg = 3.0;
        input.controls.rear_steer_deg = 3.0;
        let mut start = initial(&params, &input);
        start[VZ] = 0.1;
        let solve = |count: u32| {
            let mut state = start;
            let h = 0.064 / f64::from(count);
            for n in 0..count {
                rk4(
                    &params,
                    &input,
                    Environment::default(),
                    1.0 + f64::from(n) * h,
                    h,
                    &mut state,
                );
            }
            state
        };
        let reference = solve(1024);
        let errors = [32, 64, 128].map(|count| {
            let state = solve(count);
            (0..36)
                .map(|i| (state[i] - reference[i]).abs())
                .fold(0.0, f64::max)
        });
        println!("RK4 errors at 2000, 1000, 500 us: {errors:?}");
        assert!(
            errors[0] / errors[1] > 12.0 && errors[1] / errors[2] > 12.0,
            "{errors:?}"
        );
    }
}

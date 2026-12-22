#![allow(dead_code)]
use vms_vehicle::*;

/// Default car on a road whose bump is out of reach.
pub fn flat(speed_kmh: f64) -> Input {
    let mut input = Input {
        speed_kmh,
        ..Input::default()
    };
    input.road.front_distance_m = 10_000.0;
    input
}

/// Runs for `seconds`, calling `visit` with the time and state after each step.
pub fn run_with(
    params: &Params,
    input: &Input,
    step_us: u32,
    seconds: f64,
    mut visit: impl FnMut(f64, &State),
) -> State {
    validate(params, input, step_us).unwrap();
    let dt = f64::from(step_us) * 1e-6;
    let mut state = initial(params, input);
    for n in 0..(seconds / dt).round() as u64 {
        step(params, input, n as f64 * dt, dt, &mut state);
        check_state(&state).unwrap_or_else(|e| panic!("{e} at step {n} for {input:?} {params:?}"));
        visit((n + 1) as f64 * dt, &state);
    }
    state
}

pub fn run(params: &Params, input: &Input, step_us: u32, seconds: f64) -> State {
    run_with(params, input, step_us, seconds, |_, _| {})
}

/// State derivative recovered through the public step with a tiny step size.
pub fn rates(params: &Params, input: &Input, time_s: f64, state: &State) -> State {
    let h = 1e-8;
    let mut next = *state;
    step(params, input, time_s, h, &mut next);
    std::array::from_fn(|i| (next[i] - state[i]) / h)
}

pub fn close(name: &str, actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{name}: {actual} is not within {tolerance} of {expected}"
    );
}

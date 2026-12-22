use crate::types::idx::*;
use crate::{BRAKE_SPIN, GRAVITY, Input, Params, State, rk4_substeps};

/// Checks one named value against an inclusive range; rejects NaN.
fn within(name: &str, value: f64, low: f64, high: f64) -> Result<(), String> {
    if (low..=high).contains(&value) {
        Ok(())
    } else {
        Err(format!(
            "{name} must be between {low} and {high}, got {value}"
        ))
    }
}

/// Rejects inputs outside the model range and steps that the integrator
/// cannot resolve. `step_us` is the step size in microseconds.
pub fn validate(params: &Params, input: &Input, step_us: u32) -> Result<(), String> {
    if !(1..=1000).contains(&step_us) {
        return Err(format!("step_us must be between 1 and 1000, got {step_us}"));
    }
    let v = params;
    for (name, value, low, high) in [
        ("a_m", v.a_m, 0.3, 5.0),
        ("b_m", v.b_m, 0.3, 5.0),
        ("track_m", v.track_m, 0.5, 3.0),
        ("cg_height_m", v.cg_height_m, 0.1, 2.0),
        ("sprung_mass_kg", v.sprung_mass_kg, 100.0, 20_000.0),
        ("unsprung_mass_kg", v.unsprung_mass_kg, 5.0, 1_000.0),
        ("roll_inertia_kg_m2", v.roll_inertia_kg_m2, 10.0, 100_000.0),
        (
            "pitch_inertia_kg_m2",
            v.pitch_inertia_kg_m2,
            10.0,
            300_000.0,
        ),
        ("yaw_inertia_kg_m2", v.yaw_inertia_kg_m2, 10.0, 300_000.0),
        (
            "wheel_spin_inertia_kg_m2",
            v.wheel_spin_inertia_kg_m2,
            0.05,
            100.0,
        ),
        ("wheel_radius_m", v.wheel_radius_m, 0.1, 1.0),
        ("spring_n_per_m", v.spring_n_per_m, 1_000.0, 1_000_000.0),
        ("damper_n_s_per_m", v.damper_n_s_per_m, 0.0, 100_000.0),
        ("tire_n_per_m", v.tire_n_per_m, 10_000.0, 5_000_000.0),
        ("mu", v.mu, 0.05, 2.0),
        (
            "longitudinal_stiffness_per_load",
            v.longitudinal_stiffness_per_load,
            1.0,
            60.0,
        ),
        (
            "front_cornering_stiffness_per_load",
            v.front_cornering_stiffness_per_load,
            1.0,
            60.0,
        ),
        (
            "rear_cornering_stiffness_per_load",
            v.rear_cornering_stiffness_per_load,
            1.0,
            60.0,
        ),
        ("slip_speed_mps", v.slip_speed_mps, 0.1, 5.0),
        ("speed_kmh", input.speed_kmh, 0.0, 250.0),
        (
            "front_distance_m",
            input.road.front_distance_m,
            0.0,
            10_000.0,
        ),
        ("height_m", input.road.height_m, -0.15, 0.15),
        ("length_m", input.road.length_m, 0.2, 1_000.0),
        (
            "front_steer_deg",
            input.controls.front_steer_deg,
            -45.0,
            45.0,
        ),
        ("rear_steer_deg", input.controls.rear_steer_deg, -45.0, 45.0),
        (
            "front_drive_nm",
            input.controls.front_drive_nm,
            -10_000.0,
            10_000.0,
        ),
        (
            "rear_drive_nm",
            input.controls.rear_drive_nm,
            -10_000.0,
            10_000.0,
        ),
        ("brake_nm", input.controls.brake_nm, 0.0, 20_000.0),
        ("start_s", input.controls.start_s, 0.0, 100_000.0),
        ("ramp_s", input.controls.ramp_s, 0.01, 1_000.0),
    ] {
        within(name, value, low, high)?;
    }
    if input.road.height_m.abs() * std::f64::consts::PI / input.road.length_m > 0.5 {
        return Err("the bump is too steep for point contact: slope exceeds 0.5".into());
    }

    let dt = f64::from(step_us) * 1e-6;
    if input.speed_kmh / 3.6 * dt > 0.1 * input.road.length_m {
        return Err("fewer than ten steps cross the bump: lower step_us or speed_kmh".into());
    }
    let jump = dt * input.controls.brake_nm / v.wheel_spin_inertia_kg_m2;
    if jump > 5.0 {
        return Err(format!(
            "brake_nm changes wheel spin by {jump:.1} rad/s per step, limit 5: lower brake_nm or step_us"
        ));
    }
    // A leaning body must be held up by its springs.
    let lever = v.cg_height_m - v.wheel_radius_m;
    let mass = v.sprung_mass_kg + 4.0 * v.unsprung_mass_kg;
    let half = 0.5 * v.track_m;
    let topple = GRAVITY * (lever * v.sprung_mass_kg + v.wheel_radius_m * mass);
    let series = v.spring_n_per_m * v.tire_n_per_m / (v.spring_n_per_m + v.tire_n_per_m);
    // Heave is free to relax, so pitch stiffness is series * wheelbase^2.
    let base = v.track_m.min(v.a_m + v.b_m);
    if series * base * base < 1.5 * topple {
        return Err("suspension is too soft to hold the body upright".into());
    }

    // Fastest rates of the explicitly integrated coordinates.
    let arm = v.a_m.max(v.b_m);
    let mobility = 1.0 / v.sprung_mass_kg
        + half * half / v.roll_inertia_kg_m2
        + arm * arm / v.pitch_inertia_kg_m2;
    let stiffness = v.spring_n_per_m + v.tire_n_per_m;
    let hop = dt * (stiffness / v.unsprung_mass_kg + 4.0 * v.spring_n_per_m * mobility).sqrt();
    let damping = dt * v.damper_n_s_per_m * (1.0 / v.unsprung_mass_kg + 4.0 * mobility);
    let grip = v
        .front_cornering_stiffness_per_load
        .max(v.rear_cornering_stiffness_per_load)
        .max(v.longitudinal_stiffness_per_load);
    let slip = dt * grip * mass * GRAVITY / v.slip_speed_mps
        * (1.0 / mass
            + v.cg_height_m.powi(2) * (1.0 / v.roll_inertia_kg_m2 + 1.0 / v.pitch_inertia_kg_m2)
            + (arm * arm + half * half) / v.yaw_inertia_kg_m2);
    // Brake reaction on the body: all of it in pitch, and up to sin^2(45 deg)
    // of it in roll when the wheels are steered.
    let reaction = dt * 4.0 * input.controls.brake_nm / BRAKE_SPIN
        * (1.0 / v.pitch_inertia_kg_m2 + 0.5 / v.roll_inertia_kg_m2);
    for (name, value, limit) in [
        ("brake reaction on the body", reaction, 0.5),
        ("wheel hop frequency", hop, 0.5),
        ("suspension damping", damping, 0.5),
        ("low-speed tire slip", slip, 1.0),
    ] {
        if value > limit {
            return Err(format!(
                "step_us is too large for the {name}: rate times step is {value:.3}, limit {limit}"
            ));
        }
    }
    Ok(())
}

/// As [`validate`], and also rejects wheel-spin stiffness that the explicit
/// [`crate::step_rk4`] could not integrate stably at its internal step.
pub fn validate_rk4(params: &Params, input: &Input, step_us: u32) -> Result<(), String> {
    validate(params, input, step_us)?;
    let v = params;
    let h = f64::from(step_us) * 1e-6 / f64::from(rk4_substeps(step_us));
    let heavier_axle = v.a_m.max(v.b_m) / (v.a_m + v.b_m);
    let load = GRAVITY * (0.5 * v.sprung_mass_kg * heavier_axle + v.unsprung_mass_kg);
    // Three times the static load allows for load transfer and road impacts.
    // The slip term is largest at rest; stability ends near 2.78.
    let slip = 3.0 * load * v.longitudinal_stiffness_per_load * v.wheel_radius_m.powi(2)
        / v.slip_speed_mps;
    let value = h * (slip + input.controls.brake_nm / BRAKE_SPIN) / v.wheel_spin_inertia_kg_m2;
    if value > 2.0 {
        return Err(format!(
            "wheel spin is too stiff for rk4: rate times internal step is {value:.3}, limit 2; \
             use the default integrator, a smaller brake_nm or a larger slip_speed_mps"
        ));
    }
    Ok(())
}

/// Rejects a diverged state or one outside the small-angle model range.
pub fn check_state(state: &State) -> Result<(), String> {
    if let Some(i) = state.iter().position(|value| !value.is_finite()) {
        return Err(format!("state[{i}] is not finite"));
    }
    let limit = |name: &str, first: usize, count: usize, bound: f64| match state
        [first..first + count]
        .iter()
        .find(|value| value.abs() > bound)
    {
        Some(value) => Err(format!(
            "{name} left the model range: |{value:.4}| > {bound}"
        )),
        None => Ok(()),
    };
    limit("heave_m", Z, 1, 0.5)?;
    limit("roll and pitch_rad", ROLL, 2, 0.2)?;
    limit("wheel heave_m", WHEEL_Z, 4, 0.5)?;
    limit("horizontal velocity_mps", VX, 2, 100.0)?;
    limit("vertical velocity_mps", VZ, 1, 10.0)?;
    limit("angular rate_rad_s", P, 3, 10.0)?;
    limit("wheel vertical velocity_mps", WHEEL_VZ, 4, 20.0)?;
    limit("wheel spin_rad_s", SPIN, 4, 1_000.0)
}

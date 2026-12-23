use crate::powertrain::Powertrain;
use crate::tire::LOAD_FLOOR;
use crate::types::idx::*;
use crate::{BRAKE_SPIN, GRAVITY, Input, Params, State, Tire, rk4_substeps};

/// Stop compression assumed when bounding stop damping, m.
pub(crate) const STOP_DEPTH: f64 = 0.1;

/// Static load on the more heavily loaded wheel.
fn heavier_load(v: &Params) -> f64 {
    let heavier_axle = v.a_m.max(v.b_m) / (v.a_m + v.b_m);
    GRAVITY * (0.5 * v.sprung_mass_kg * heavier_axle + v.unsprung_mass_kg)
}

/// Rejects inputs outside the model range and steps that the integrator
/// cannot resolve. `step_us` is the step size in microseconds.
pub fn validate(params: &Params, input: &Input, step_us: u32) -> Result<(), String> {
    if !(1..=1000).contains(&step_us) {
        return Err(format!("step_us must be between 1 and 1000, got {step_us}"));
    }
    let v = params;
    v.check_ranges()?;
    input.check_ranges()?;
    if let Some(aero) = v.aero {
        aero.check_ranges()?;
    }
    if let Some(design) = &v.design {
        // Lead with the JSON path below /vehicle.
        design
            .check()
            .map_err(|e| format!("design/linkage is not valid: {e}"))?;
    }
    if let Some(program) = &input.controls.program {
        program.check(&input.controls, v)?;
    }
    for (i, axle) in ["front", "rear"].into_iter().enumerate() {
        if let Some(tires) = &v.tire {
            tires[i].check_ranges(axle)?;
            let peak = tires[i].peak_n(3.0 * heavier_load(v), v.mu);
            let t = &tires[i];
            let factor = (1. + t.relaxation_speed_y_s_per_m * t.relaxation_cap_mps).sqrt();
            let stretch =
                (peak[0] / t.carcass_x_n_per_m).max(peak[1] * factor / t.carcass_y_n_per_m);
            if stretch > 0.25 {
                return Err(format!(
                    "{axle} tire carcass is too soft: peak force deflects it by {stretch:.3} m, limit 0.25"
                ));
            }
        }
        if let Some(suspensions) = &v.suspension {
            suspensions[i].check_ranges(axle)?;
        }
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
    // The softest spring, the stiffest elastic slope and the largest damping.
    let (soft, stiff, damper) = match &v.suspension {
        None => (v.spring_n_per_m, v.spring_n_per_m, v.damper_n_s_per_m),
        Some([front, rear]) => (
            front.spring_n_per_m.min(rear.spring_n_per_m),
            front.max_stiffness().max(rear.max_stiffness()),
            front
                .max_damping(STOP_DEPTH)
                .max(rear.max_damping(STOP_DEPTH)),
        ),
    };
    let series = soft * v.tire_n_per_m / (soft + v.tire_n_per_m);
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
    let stiffness = stiff + v.tire_n_per_m;
    let hop = dt * (stiffness / v.unsprung_mass_kg + 4.0 * stiff * mobility).sqrt();
    let damping = dt * damper * (1.0 / v.unsprung_mass_kg + 4.0 * mobility);
    let grip = v
        .front_cornering_stiffness_per_load
        .max(v.rear_cornering_stiffness_per_load)
        .max(v.longitudinal_stiffness_per_load);
    // Contact velocity per unit friction force, summed over the four wheels.
    let yielding = 1.0 / mass
        + v.cg_height_m.powi(2) * (1.0 / v.roll_inertia_kg_m2 + 1.0 / v.pitch_inertia_kg_m2)
        + (arm * arm + half * half) / v.yaw_inertia_kg_m2;
    let (slip, carcass, carcass_damping) = match &v.tire {
        None => (
            dt * grip * mass * GRAVITY / v.slip_speed_mps * yielding,
            0.0,
            0.0,
        ),
        Some(tires) => {
            let largest = |of: fn(&Tire) -> f64| of(&tires[0]).max(of(&tires[1]));
            let k = largest(|t| t.carcass_x_n_per_m.max(t.carcass_y_n_per_m));
            let d = largest(|t| t.damping_x_n_s_per_m.max(t.damping_y_n_s_per_m));
            (
                0.0,
                dt * (4.0 * k * yielding).sqrt(),
                dt * 4.0 * d * yielding,
            )
        }
    };
    // Drive torque falls with speed. That feedback on the spin is explicit.
    let drive = match (&v.design, &input.controls.program) {
        (Some(design), Some(program)) if program.pedal > 0.0 => {
            dt * program.pedal * drive_slope(&design.powertrain()) / v.wheel_spin_inertia_kg_m2
        }
        _ => 0.0,
    };
    // Brake reaction on the body: all of it in pitch, and up to sin^2(45 deg)
    // of it in roll when the wheels are steered.
    let reaction = dt * 4.0 * input.controls.brake_nm / BRAKE_SPIN
        * (1.0 / v.pitch_inertia_kg_m2 + 0.5 / v.roll_inertia_kg_m2);
    for (name, value, limit) in [
        ("brake reaction on the body", reaction, 0.5),
        ("drive torque over wheel speed", drive, 0.5),
        ("wheel hop frequency", hop, 0.5),
        ("suspension damping", damping, 0.5),
        ("low-speed tire slip", slip, 1.0),
        ("tire carcass stiffness", carcass, 0.5),
        ("tire carcass damping", carcass_damping, 0.5),
    ] {
        if value > limit {
            return Err(format!(
                "step_us is too large for the {name}: rate times step is {value:.3}, limit {limit}"
            ));
        }
    }
    Ok(())
}

/// Bound on the drop of one wheel's torque per axle speed at full pedal,
/// N m s/rad. A source leaves its torque limit T for its power limit P at
/// P/T, where P/w falls fastest, by T^2/P. The fade adds its own slope.
fn drive_slope(p: &Powertrain) -> f64 {
    let steepest = |torque: f64, power: f64| {
        if torque > 0.0 && power > 0.0 {
            torque * torque / power
        } else {
            0.0
        }
    };
    let sources: f64 = (0..2).map(|i| steepest(p.torque_nm[i], p.power_w[i])).sum();
    let torque = p.torque_nm[0] + p.torque_nm[1];
    let limited = sources.max(steepest(torque, p.total_power_w));
    let fade =
        torque.min(p.total_power_w / p.fade_start_rad_s) / (p.fade_end_rad_s - p.fade_start_rad_s);
    0.5 * p.front_share.max(1.0 - p.front_share) * (limited + fade)
}

/// As [`validate`], and also rejects wheel-spin stiffness that the explicit
/// [`crate::step_rk4`] could not integrate stably at its internal step.
pub fn validate_rk4(params: &Params, input: &Input, step_us: u32) -> Result<(), String> {
    validate(params, input, step_us)?;
    let v = params;
    let h = f64::from(step_us) * 1e-6 / f64::from(rk4_substeps(step_us));
    if let Some(tires) = &v.tire {
        return tires.iter().try_for_each(|t| rk4_tire(t, v, input, h));
    }
    let load = heavier_load(v);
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

/// Explicit stability with the transient tire. Relaxation is fastest for a
/// locked wheel that barely touches the road; RK4 is stable up to about 2.78.
fn rk4_tire(t: &Tire, v: &Params, input: &Input, h: f64) -> Result<(), String> {
    let load = LOAD_FLOOR * t.nominal_load_n;
    // Low grip saturates the tire earlier and speeds up its relaxation.
    let friction = v.mu * input.controls.program.map_or(1.0, |p| p.min_grip());
    let (stiffness, peak) = (t.slip_stiffness_n(load), t.peak_n(load, friction));
    let carcass = [t.carcass_x_n_per_m, t.carcass_y_n_per_m];
    let speed = (input.speed_kmh / 3.6).max(1.0);
    let relaxation = (0..2)
        .map(|i| carcass[i] * speed * (1.0 / stiffness[i] + 1.0 / (peak[i] * t.sliding_ratio())))
        .fold(0.0, f64::max);
    let spin = (v.wheel_radius_m.powi(2) * t.damping_x_n_s_per_m
        + input.controls.brake_nm / BRAKE_SPIN)
        / v.wheel_spin_inertia_kg_m2;
    for (name, rate, limit) in [
        ("tire relaxation", relaxation, 2.5),
        ("wheel spin", spin, 2.0),
    ] {
        if h * rate > limit {
            return Err(format!(
                "{name} is too stiff for rk4: rate times internal step is {:.3}, limit {limit}; \
                 use the default integrator, a lower speed_kmh or a smaller brake_nm",
                h * rate
            ));
        }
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
    limit("wheel spin_rad_s", SPIN, 4, 1_000.0)?;
    limit("tire deflection_m", TIRE_UX, 8, 0.5)
}

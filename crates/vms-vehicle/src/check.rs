use crate::powertrain::Powertrain;
use crate::tire::LOAD_FLOOR;
use crate::types::idx::*;
use crate::{BRAKE_SPIN, GRAVITY, Input, Params, State, Suspension, Tire, rk4_substeps};

/// Stop compression assumed when bounding stop damping, m.
pub(crate) const STOP_DEPTH: f64 = 0.1;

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

fn check_tire(axle: &str, t: &Tire) -> Result<(), String> {
    for (name, value, low, high) in [
        ("nominal_load_n", t.nominal_load_n, 100.0, 200_000.0),
        ("peak_x", t.peak_x, 0.1, 3.0),
        ("peak_y", t.peak_y, 0.1, 3.0),
        ("peak_load_x", t.peak_load_x, 0.0, 2.0),
        ("peak_load_y", t.peak_load_y, 0.0, 2.0),
        ("stiffness_x", t.stiffness_x, 1.0, 100.0),
        ("stiffness_y", t.stiffness_y, 1.0, 100.0),
        ("stiffness_load_x", t.stiffness_load_x, 0.0, 5.0),
        ("stiffness_load_y", t.stiffness_load_y, 0.0, 5.0),
        ("shape_x", t.shape_x, 1.0, 1.9),
        ("shape_y", t.shape_y, 1.0, 1.9),
        ("curvature_x", t.curvature_x, -20.0, 1.0),
        ("curvature_y", t.curvature_y, -20.0, 1.0),
        ("carcass_x_n_per_m", t.carcass_x_n_per_m, 1e4, 1e7),
        ("carcass_y_n_per_m", t.carcass_y_n_per_m, 1e4, 1e7),
        ("damping_x_n_s_per_m", t.damping_x_n_s_per_m, 0.0, 1e5),
        ("damping_y_n_s_per_m", t.damping_y_n_s_per_m, 0.0, 1e5),
        (
            "relaxation_speed_y_s_per_m",
            t.relaxation_speed_y_s_per_m,
            0.0,
            1.0,
        ),
        ("relaxation_cap_mps", t.relaxation_cap_mps, 1.0, 100.0),
        ("rolling_constant", t.rolling_constant, 0.0, 0.2),
        (
            "rolling_linear_s_per_m",
            t.rolling_linear_s_per_m,
            0.0,
            0.01,
        ),
        (
            "rolling_quartic_s4_per_m4",
            t.rolling_quartic_s4_per_m4,
            0.0,
            1e-6,
        ),
        ("low_speed_mps", t.low_speed_mps, 0.001, 0.5),
    ] {
        within(&format!("{axle} tire {name}"), value, low, high)?;
    }
    Ok(())
}

fn check_suspension(axle: &str, u: &Suspension) -> Result<(), String> {
    for (name, value, low, high) in [
        ("spring_n_per_m", u.spring_n_per_m, 1_000.0, 1_000_000.0),
        (
            "compression_low_n_s_per_m",
            u.compression_low_n_s_per_m,
            0.0,
            100_000.0,
        ),
        (
            "compression_high_n_s_per_m",
            u.compression_high_n_s_per_m,
            0.0,
            100_000.0,
        ),
        ("compression_knee_mps", u.compression_knee_mps, 0.005, 5.0),
        (
            "rebound_low_n_s_per_m",
            u.rebound_low_n_s_per_m,
            0.0,
            100_000.0,
        ),
        (
            "rebound_high_n_s_per_m",
            u.rebound_high_n_s_per_m,
            0.0,
            100_000.0,
        ),
        ("rebound_knee_mps", u.rebound_knee_mps, 0.005, 5.0),
        ("bump_gap_m", u.bump_gap_m, 0.0, 0.5),
        ("rebound_gap_m", u.rebound_gap_m, 0.0, 0.5),
        ("bump_stop_n_per_m", u.bump_stop_n_per_m, 0.0, 5e6),
        ("rebound_stop_n_per_m", u.rebound_stop_n_per_m, 0.0, 5e6),
        ("stop_blend_m", u.stop_blend_m, 0.001, 0.2),
        ("stop_damping_s_per_m", u.stop_damping_s_per_m, 0.0, 10.0),
        ("anti_roll_n_per_m", u.anti_roll_n_per_m, 0.0, 1e6),
    ] {
        within(&format!("{axle} suspension {name}"), value, low, high)?;
    }
    Ok(())
}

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
    if let Some(aero) = v.aero {
        within("aero/cd", aero.cd, 0.0, 2.0)?;
        within("aero/front_area_m2", aero.front_area_m2, 0.1, 10.0)?;
        within("aero/density_kg_m3", aero.density_kg_m3, 0.1, 2.0)?;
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
            check_tire(axle, &tires[i])?;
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
            check_suspension(axle, &suspensions[i])?;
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

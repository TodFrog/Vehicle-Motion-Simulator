//! Limits that depend on several inputs or on the step.

use crate::powertrain::Powertrain;
use crate::suspension::STOP_DEPTH;
use crate::{BRAKE_SPIN, GRAVITY, Input, Params};

/// Rejects a step in which an explicitly integrated rate changes too much.
pub(crate) fn resolves(name: &str, value: f64, limit: f64) -> Result<(), String> {
    if value > limit {
        return Err(format!(
            "step_us is too large for the {name}: rate times step is {value:.3}, limit {limit}"
        ));
    }
    Ok(())
}

/// Rejects steps of `dt` seconds that miss the bump or that the integrator
/// cannot resolve, and springs that do not hold the body up.
pub(super) fn check_step(v: &Params, input: &Input, dt: f64) -> Result<(), String> {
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
    // Contact velocity per unit friction force, summed over the four wheels.
    let yielding = 1.0 / mass
        + v.cg_height_m.powi(2) * (1.0 / v.roll_inertia_kg_m2 + 1.0 / v.pitch_inertia_kg_m2)
        + (arm * arm + half * half) / v.yaw_inertia_kg_m2;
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
    resolves("brake reaction on the body", reaction, 0.5)?;
    resolves("drive torque over wheel speed", drive, 0.5)?;
    resolves("wheel hop frequency", hop, 0.5)?;
    resolves("suspension damping", damping, 0.5)?;
    v.tire_model().check_step(v, dt, yielding)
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

//! Transient combined-slip tire. `ADVANCED.md` holds the equations, the units
//! and the evaluation order that other backends follow.
//!
//! Axis 0 is along the wheel, axis 1 is to its left. Slip speeds and
//! deflections are positive when they push the car along the positive axis.

use super::Reaction;
use crate::check::resolves;
use crate::model::heavier_load;
use crate::range::check_ranges;
use crate::{BRAKE_SPIN, Input, Params};
use serde::{Deserialize, Serialize};

/// Below this fraction of the nominal load, relaxation uses this load. It
/// bounds the relaxation rate; the force itself still follows the real load.
pub const LOAD_FLOOR: f64 = 0.05;
/// Spin over which rolling resistance changes sign, rad/s.
pub const ROLLING_SPIN: f64 = 0.5;
/// Normalized slip below which the shape function equals its limit, 1.
pub const SMALL_SLIP: f64 = 1e-4;

/// Tire coefficients of one axle. The defaults are synthetic, not measured.
///
/// `Params::mu` multiplies both peak coefficients, so use `mu = 1` on the
/// surface where the peaks were fitted. Vertical stiffness and radius stay in
/// `Params`; its brush coefficients are not used with this tire.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tire {
    /// Load at which the peak and stiffness coefficients apply.
    pub nominal_load_n: f64,
    /// Peak force per load at the nominal load.
    pub peak_x: f64,
    pub peak_y: f64,
    /// Loss of peak coefficient with load; zero means proportional to load.
    pub peak_load_x: f64,
    pub peak_load_y: f64,
    /// Slip stiffness per load at the nominal load, per unit slip ratio and
    /// per unit tan(slip angle).
    pub stiffness_x: f64,
    pub stiffness_y: f64,
    /// Loss of stiffness per load with load; zero means proportional to load.
    pub stiffness_load_x: f64,
    pub stiffness_load_y: f64,
    /// Shape: 1 keeps the peak force when sliding, larger values lose more.
    pub shape_x: f64,
    pub shape_y: f64,
    /// Curvature around the peak, at most 1.
    pub curvature_x: f64,
    pub curvature_y: f64,
    /// Deflection stiffness of the contact patch against the rim.
    pub carcass_x_n_per_m: f64,
    pub carcass_y_n_per_m: f64,
    /// Damping of that deflection near standstill; fades with rolling.
    pub damping_x_n_s_per_m: f64,
    pub damping_y_n_s_per_m: f64,
    /// Optional slope of the lateral relaxation length multiplier, s/m.
    /// The synthetic preset makes no assumption about this dependence.
    pub relaxation_speed_y_s_per_m: f64,
    /// Hold the length multiplier constant above this speed.
    pub relaxation_cap_mps: f64,
    /// Rolling resistance coefficient: constant, linear and quartic in speed.
    pub rolling_constant: f64,
    pub rolling_linear_s_per_m: f64,
    pub rolling_quartic_s4_per_m4: f64,
    /// Rolling speed added in quadrature, only to avoid division by zero.
    pub low_speed_mps: f64,
}

impl Default for Tire {
    fn default() -> Self {
        Self {
            nominal_load_n: 4_000.0,
            peak_x: 1.10,
            peak_y: 1.05,
            peak_load_x: 0.10,
            peak_load_y: 0.18,
            stiffness_x: 22.0,
            stiffness_y: 18.0,
            stiffness_load_x: 0.05,
            stiffness_load_y: 0.5,
            shape_x: 1.6,
            shape_y: 1.35,
            curvature_x: 0.0,
            curvature_y: -0.5,
            carcass_x_n_per_m: 300_000.0,
            carcass_y_n_per_m: 150_000.0,
            damping_x_n_s_per_m: 1_000.0,
            damping_y_n_s_per_m: 1_500.0,
            relaxation_speed_y_s_per_m: 0.0,
            relaxation_cap_mps: 20.0,
            rolling_constant: 0.010,
            rolling_linear_s_per_m: 0.0,
            rolling_quartic_s4_per_m4: 1e-9,
            low_speed_mps: 0.01,
        }
    }
}

/// Operating point of one contact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub load_n: f64,
    /// Multiplier on both peak coefficients.
    pub friction: f64,
    pub radius_m: f64,
    pub spin_rad_s: f64,
    /// Ground velocity of the contact along and to the left of the wheel.
    pub along_mps: f64,
    pub across_mps: f64,
    pub deflection_m: [f64; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Response {
    /// Friction force on the car.
    pub force_n: [f64; 2],
    pub deflection_rate_mps: [f64; 2],
    /// Relaxation rate of each deflection, never negative.
    pub decay_per_s: [f64; 2],
    /// Damping after fading.
    pub damping_n_s_per_m: [f64; 2],
    /// Factor on force and slip that keeps the force inside the friction
    /// ellipse, 0 to 1.
    pub limit: f64,
    /// Semi-axes of the friction ellipse.
    pub peak_n: [f64; 2],
    /// Rolling resistance moment on the wheel, opposite to its spin.
    pub rolling_nm: f64,
    /// `rolling_nm` is `-rolling_slope * spin`, N m s/rad.
    pub rolling_slope: f64,
}

impl Tire {
    fn check_ranges(&self, axle: &str) -> Result<(), String> {
        check_ranges! { self, format_args!("{axle} tire "), Tire {
            nominal_load_n: 100.0..=200_000.0,
            peak_x: 0.1..=3.0,
            peak_y: 0.1..=3.0,
            peak_load_x: 0.0..=2.0,
            peak_load_y: 0.0..=2.0,
            stiffness_x: 1.0..=100.0,
            stiffness_y: 1.0..=100.0,
            stiffness_load_x: 0.0..=5.0,
            stiffness_load_y: 0.0..=5.0,
            shape_x: 1.0..=1.9,
            shape_y: 1.0..=1.9,
            curvature_x: -20.0..=1.0,
            curvature_y: -20.0..=1.0,
            carcass_x_n_per_m: 1e4..=1e7,
            carcass_y_n_per_m: 1e4..=1e7,
            damping_x_n_s_per_m: 0.0..=1e5,
            damping_y_n_s_per_m: 0.0..=1e5,
            relaxation_speed_y_s_per_m: 0.0..=1.0,
            relaxation_cap_mps: 1.0..=100.0,
            rolling_constant: 0.0..=0.2,
            rolling_linear_s_per_m: 0.0..=0.01,
            rolling_quartic_s4_per_m4: 0.0..=1e-6,
            low_speed_mps: 0.001..=0.5,
        } }
    }

    /// Rejects coefficients outside the model range, and a carcass that
    /// large forces would deflect too far.
    pub(super) fn check(&self, v: &Params, axle: &str) -> Result<(), String> {
        self.check_ranges(axle)?;
        let peak = self.peak_n(3.0 * heavier_load(v), v.mu);
        let factor = (1. + self.relaxation_speed_y_s_per_m * self.relaxation_cap_mps).sqrt();
        let stretch =
            (peak[0] / self.carcass_x_n_per_m).max(peak[1] * factor / self.carcass_y_n_per_m);
        if stretch > 0.25 {
            return Err(format!(
                "{axle} tire carcass is too soft: peak force deflects it by {stretch:.3} m, limit 0.25"
            ));
        }
        Ok(())
    }

    /// Explicit stability. Relaxation is fastest for a locked wheel that
    /// barely touches the road; RK4 is stable up to about 2.78.
    pub(super) fn check_rk4(&self, v: &Params, input: &Input, h: f64) -> Result<(), String> {
        let load = LOAD_FLOOR * self.nominal_load_n;
        // Low grip saturates the tire earlier and speeds up its relaxation.
        let friction = v.mu * input.controls.program.map_or(1.0, |p| p.min_grip());
        let (stiffness, peak) = (self.slip_stiffness_n(load), self.peak_n(load, friction));
        let carcass = [self.carcass_x_n_per_m, self.carcass_y_n_per_m];
        let speed = (input.speed_kmh / 3.6).max(1.0);
        let relaxation = (0..2)
            .map(|i| {
                carcass[i] * speed * (1.0 / stiffness[i] + 1.0 / (peak[i] * self.sliding_ratio()))
            })
            .fold(0.0, f64::max);
        let spin = (v.wheel_radius_m.powi(2) * self.damping_x_n_s_per_m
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

    /// Peak friction forces at `load_n`.
    pub fn peak_n(&self, load_n: f64, friction: f64) -> [f64; 2] {
        let ratio = load_n / self.nominal_load_n;
        let fall = |q: f64| (1.0 + q) / (1.0 + q * ratio);
        let base = friction * load_n;
        [
            base * self.peak_x * fall(self.peak_load_x),
            base * self.peak_y * fall(self.peak_load_y),
        ]
    }

    /// Slip stiffnesses at `load_n`, N per unit slip.
    pub fn slip_stiffness_n(&self, load_n: f64) -> [f64; 2] {
        let ratio = load_n / self.nominal_load_n;
        let fall = |p: f64| (1.0 + p) / (1.0 + p * ratio);
        [
            load_n * self.stiffness_x * fall(self.stiffness_load_x),
            load_n * self.stiffness_y * fall(self.stiffness_load_y),
        ]
    }

    /// Reference relaxation lengths at small slip, before speed scaling.
    pub fn relaxation_m(&self, load_n: f64) -> [f64; 2] {
        let [x, y] = self.slip_stiffness_n(load_n);
        [x / self.carcass_x_n_per_m, y / self.carcass_y_n_per_m]
    }

    fn lateral_factor(&self, along_mps: f64) -> f64 {
        1.0 + self.relaxation_speed_y_s_per_m * along_mps.abs().min(self.relaxation_cap_mps)
    }

    /// Small-slip equivalent deflection lengths. A measured force delay
    /// also includes damping, which gives a zero in the transfer function.
    pub fn relaxation_at_m(&self, load_n: f64, along_mps: f64) -> [f64; 2] {
        let [x, y] = self.relaxation_m(load_n);
        [x, y * self.lateral_factor(along_mps)]
    }

    /// Settled forces at a slip ratio and tan(slip angle), for fitting
    /// steady-state measurements. Positive slip gives positive force.
    pub fn steady_force_n(&self, load_n: f64, friction: f64, slip: [f64; 2]) -> [f64; 2] {
        if load_n <= 0.0 {
            return [0.0; 2];
        }
        let peak = self.peak_n(load_n, friction);
        let stiffness = self.slip_stiffness_n(load_n);
        let gain = self.gain(
            stiffness[0] * slip[0] / peak[0],
            stiffness[1] * slip[1] / peak[1],
        );
        [stiffness[0] * slip[0] * gain, stiffness[1] * slip[1] * gain]
    }

    /// Secant of the normalized force characteristic, 1 at zero slip.
    fn gain(&self, nx: f64, ny: f64) -> f64 {
        let n = nx.hypot(ny);
        if n < SMALL_SLIP {
            return 1.0;
        }
        let shape = |c: f64, e: f64| {
            let x = n / c;
            // Avoid subtracting nearly equal terms at unit curvature.
            (c * ((1.0 - e) * x + e * x.atan()).atan()).sin()
        };
        let (wx, wy) = (nx / n, ny / n);
        (wx * wx * shape(self.shape_x, self.curvature_x)
            + wy * wy * shape(self.shape_y, self.curvature_y))
            / n
    }

    /// Conservative high-slip factor for the explicit stability check.
    /// At E=1 (and over a long plateau near E=1), the nested atan has
    /// argument pi/2 rather than infinity. Check both limiting shapes.
    fn sliding_ratio(&self) -> f64 {
        let half_pi = std::f64::consts::FRAC_PI_2;
        let end = |c: f64| (c * half_pi).sin().min((c * half_pi.atan()).sin());
        end(self.shape_x).min(end(self.shape_y))
    }

    /// [`Tire::respond`] with the slopes that the W-method needs.
    #[inline]
    pub(super) fn react(&self, at: &Contact) -> Reaction {
        let t = self.respond(at);
        let damping = t.damping_n_s_per_m[0];
        // The limit scales the force and the slip that feeds the deflection.
        let arm = t.limit * at.radius_m;
        Reaction {
            force_n: t.force_n,
            rolling_nm: t.rolling_nm,
            rolling_slope: t.rolling_slope,
            friction_slope: arm * arm * damping,
            deflection_slope: -arm * (self.carcass_x_n_per_m - damping * t.decay_per_s[0]),
            deflection_rate_mps: t.deflection_rate_mps,
            deflection_spin_m: arm,
            decay_per_s: t.decay_per_s,
        }
    }

    /// Forces and deflection rates at one instant.
    pub fn respond(&self, at: &Contact) -> Response {
        let slip = [at.spin_rad_s * at.radius_m - at.along_mps, -at.across_mps];
        let carcass = [self.carcass_x_n_per_m, self.carcass_y_n_per_m];
        let damping = [self.damping_x_n_s_per_m, self.damping_y_n_s_per_m];

        let relax_load = at.load_n.max(LOAD_FLOOR * self.nominal_load_n);
        let peak = self.peak_n(relax_load, at.friction);
        let stiffness = self.slip_stiffness_n(relax_load);
        let speed = at.along_mps.hypot(self.low_speed_mps);
        let gain = self.gain(
            stiffness[0] * slip[0] / (peak[0] * speed),
            stiffness[1] * slip[1] / (peak[1] * speed),
        );

        // Force before limiting: an elastic part and, near standstill, a
        // damping part. Fading keeps the elastic part along the deflection.
        let mut decay = [0.0; 2];
        let mut faded = [0.0; 2];
        let mut elastic = [0.0; 2];
        let mut viscous = [0.0; 2];
        // Power-conjugate coupling scales BOTH the slip feeding the
        // internal deflection and its force. Stored energy stays k*u²/2.
        let coupling = [1., 1. / self.lateral_factor(at.along_mps).sqrt()];
        for i in 0..2 {
            let chi = coupling[i];
            decay[i] = carcass[i] * speed / (stiffness[i] * gain) * (chi * chi);
            faded[i] = damping[i] / (1.0 + damping[i] * decay[i] / carcass[i]);
            elastic[i] = (carcass[i] - faded[i] * decay[i]) * at.deflection_m[i] * chi;
            viscous[i] = faded[i] * slip[i] * (chi * chi);
        }

        // The same factor scales the force and the slip that feeds the
        // deflection, which makes the tire passive for any factor in 0..=1.
        let load = at.load_n.max(0.0);
        let peak = self.peak_n(load, at.friction);
        let limit = if load > 0.0 {
            let size = |f: [f64; 2]| (f[0] / peak[0]).hypot(f[1] / peak[1]);
            // With N at least |P| and |P + Q|, |P + Q/N| <= N holds, so the
            // force below cannot leave the ellipse.
            let whole = size([elastic[0] + viscous[0], elastic[1] + viscous[1]]);
            1.0 / whole.max(size(elastic)).max(1.0)
        } else {
            0.0
        };
        let force = std::array::from_fn(|i| limit * (elastic[i] + limit * viscous[i]));
        let rate =
            std::array::from_fn(|i| limit * coupling[i] * slip[i] - decay[i] * at.deflection_m[i]);

        let v = at.along_mps.abs();
        let coefficient = self.rolling_constant
            + self.rolling_linear_s_per_m * v
            + self.rolling_quartic_s4_per_m4 * (v * v) * (v * v);
        let rolling_slope = load * at.radius_m * coefficient / at.spin_rad_s.hypot(ROLLING_SPIN);
        Response {
            force_n: force,
            deflection_rate_mps: rate,
            decay_per_s: decay,
            damping_n_s_per_m: faded,
            limit,
            peak_n: peak,
            rolling_nm: -rolling_slope * at.spin_rad_s,
            rolling_slope,
        }
    }
}

/// The spin and the deflections are implicit, but the car behind the elastic
/// contact is not.
pub(super) fn check_step(axles: &[Tire; 2], dt: f64, yielding: f64) -> Result<(), String> {
    let largest = |of: fn(&Tire) -> f64| of(&axles[0]).max(of(&axles[1]));
    let k = largest(|t| t.carcass_x_n_per_m.max(t.carcass_y_n_per_m));
    let d = largest(|t| t.damping_x_n_s_per_m.max(t.damping_y_n_s_per_m));
    resolves(
        "tire carcass stiffness",
        dt * (4.0 * k * yielding).sqrt(),
        0.5,
    )?;
    resolves("tire carcass damping", dt * 4.0 * d * yielding, 0.5)
}

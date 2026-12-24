//! Quarter-car vertical dynamics with a fixed-step RK4 integrator.
//!
//! Conventions: z is positive upwards. Every displacement is measured from the
//! static equilibrium on a flat road (`road_z_m = 0`), so gravity appears only
//! through the static tire load `Fz0 = (ms + mu) g`.
//!
//! ```text
//! d         = zu - zs                          suspension compression
//! Fz        = max(0, Fz0 + kt (zr - zu))       total tire load, never tensile
//! ms zs''   =  ks d + cs d'
//! mu zu''   = -ks d - cs d' + (Fz - Fz0)
//! ```
//!
//! The tire is a pure spring: road velocity is not an input. Bump stops,
//! friction and tire enveloping are not modelled.

#![forbid(unsafe_code)]

use std::fmt;

/// Standard gravity [m/s^2].
pub const G: f64 = 9.80665;

/// Every `z` with `Re(z) <= 0` and `|z| <= 2.5` lies inside the RK4 stability
/// region (checked numerically in the unit tests).
const RK4_STABLE_RADIUS: f64 = 2.5;

/// Quarter-car coefficients. The defaults are synthetic, not a real vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub sprung_mass_kg: f64,
    pub unsprung_mass_kg: f64,
    pub spring_n_m: f64,
    pub damper_n_s_m: f64,
    pub tire_n_m: f64,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            sprung_mass_kg: 300.0,
            unsprung_mass_kg: 40.0,
            spring_n_m: 20_000.0,
            damper_n_s_m: 1_500.0,
            tire_n_m: 200_000.0,
        }
    }
}

impl Params {
    /// Masses and stiffnesses must be finite and positive. Damping may be zero.
    pub fn validate(&self) -> Result<(), Error> {
        for (name, value) in [
            ("sprung_mass_kg", self.sprung_mass_kg),
            ("unsprung_mass_kg", self.unsprung_mass_kg),
            ("spring_n_m", self.spring_n_m),
            ("tire_n_m", self.tire_n_m),
        ] {
            if !value.is_finite() || value <= 0.0 {
                return Err(Error::InvalidParameter { name, value });
            }
        }
        if !self.damper_n_s_m.is_finite() || self.damper_n_s_m < 0.0 {
            return Err(Error::InvalidParameter {
                name: "damper_n_s_m",
                value: self.damper_n_s_m,
            });
        }
        Ok(())
    }

    /// Static tire load `(ms + mu) g` [N].
    pub fn static_tire_load_n(&self) -> f64 {
        (self.sprung_mass_kg + self.unsprung_mass_kg) * G
    }

    /// Largest step accepted by [`step_rk4`] [s].
    ///
    /// This is a sufficient (conservative) linear stability limit, valid with
    /// and without road contact. It is not an accuracy recommendation.
    pub fn max_stable_dt_s(&self) -> Result<f64, Error> {
        self.validate()?;
        let (ms, mu) = (self.sprung_mass_kg, self.unsprung_mass_kg);
        // Largest eigenvalues of the mass-normalised damping and stiffness
        // matrices. Any mode then satisfies |s|^2 <= c |s| + k.
        let c = self.damper_n_s_m * (1.0 / ms + 1.0 / mu);
        let k_body = self.spring_n_m / ms;
        let k_wheel = (self.spring_n_m + self.tire_n_m) / mu;
        let coupling = self.spring_n_m / ms.sqrt() / mu.sqrt();
        let k = 0.5 * (k_body + k_wheel) + (0.5 * (k_wheel - k_body)).hypot(coupling);
        let fastest_mode = 0.5 * c + (0.5 * c).hypot(k.sqrt());
        let limit = RK4_STABLE_RADIUS / fastest_mode;
        if limit.is_finite() && limit > 0.0 {
            Ok(limit)
        } else {
            Err(Error::NonFiniteResult)
        }
    }
}

/// State relative to static equilibrium. The default is at rest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub body_z_m: f64,
    pub body_vz_mps: f64,
    pub wheel_z_m: f64,
    pub wheel_vz_mps: f64,
}

impl State {
    fn is_finite(&self) -> bool {
        self.body_z_m.is_finite()
            && self.body_vz_mps.is_finite()
            && self.wheel_z_m.is_finite()
            && self.wheel_vz_mps.is_finite()
    }

    fn advanced(&self, rate: &Rate, dt_s: f64) -> Self {
        Self {
            body_z_m: self.body_z_m + dt_s * rate.body_vz,
            body_vz_mps: self.body_vz_mps + dt_s * rate.body_az,
            wheel_z_m: self.wheel_z_m + dt_s * rate.wheel_vz,
            wheel_vz_mps: self.wheel_vz_mps + dt_s * rate.wheel_az,
        }
    }
}

/// Quantities derived from a state and the road height at the same instant.
///
/// Accelerations are coordinate accelerations: zero at rest, `-G` in free fall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Output {
    pub body_az_mps2: f64,
    pub wheel_az_mps2: f64,
    /// `zu - zs`, positive in compression, zero at static equilibrium.
    pub susp_compression_m: f64,
    /// Total tire load including the static part. Zero when airborne.
    pub tire_fz_n: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    InvalidParameter { name: &'static str, value: f64 },
    NonFiniteInput { name: &'static str },
    InvalidTimeStep { dt_s: f64 },
    UnstableTimeStep { dt_s: f64, limit_s: f64 },
    NonFiniteResult,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidParameter { name, value } => {
                write!(f, "invalid parameter {name}: {value}")
            }
            Self::NonFiniteInput { name } => write!(f, "input {name} is not finite"),
            Self::InvalidTimeStep { dt_s } => {
                write!(f, "time step must be finite and positive, got {dt_s} s")
            }
            Self::UnstableTimeStep { dt_s, limit_s } => {
                write!(f, "time step {dt_s} s exceeds stability limit {limit_s} s")
            }
            Self::NonFiniteResult => write!(f, "calculation produced a non-finite value"),
        }
    }
}

impl std::error::Error for Error {}

struct Rate {
    body_vz: f64,
    body_az: f64,
    wheel_vz: f64,
    wheel_az: f64,
}

// Without `inline` a batch in another crate runs a third slower.
#[inline]
fn evaluate(p: &Params, s: &State, road_z_m: f64) -> Output {
    let compression = s.wheel_z_m - s.body_z_m;
    let compression_rate = s.wheel_vz_mps - s.body_vz_mps;
    let suspension_n = p.spring_n_m * compression + p.damper_n_s_m * compression_rate;
    let static_load_n = p.static_tire_load_n();
    // f64::max would turn a NaN load into 0 and hide the failure.
    let elastic_n = static_load_n + p.tire_n_m * (road_z_m - s.wheel_z_m);
    let tire_fz_n = if elastic_n <= 0.0 { 0.0 } else { elastic_n };
    Output {
        body_az_mps2: suspension_n / p.sprung_mass_kg,
        wheel_az_mps2: (tire_fz_n - static_load_n - suspension_n) / p.unsprung_mass_kg,
        susp_compression_m: compression,
        tire_fz_n,
    }
}

#[inline]
fn rate(p: &Params, s: &State, road_z_m: f64) -> Rate {
    let out = evaluate(p, s, road_z_m);
    Rate {
        body_vz: s.body_vz_mps,
        body_az: out.body_az_mps2,
        wheel_vz: s.wheel_vz_mps,
        wheel_az: out.wheel_az_mps2,
    }
}

fn check_state(state: &State) -> Result<(), Error> {
    if state.is_finite() {
        Ok(())
    } else {
        Err(Error::NonFiniteInput { name: "state" })
    }
}

/// [`observe`] for parameters that have already been validated.
#[inline]
fn observe_valid(p: &Params, state: &State, road_z_m: f64) -> Result<Output, Error> {
    check_state(state)?;
    if !road_z_m.is_finite() {
        return Err(Error::NonFiniteInput { name: "road_z_m" });
    }
    let out = evaluate(p, state, road_z_m);
    if out.body_az_mps2.is_finite()
        && out.wheel_az_mps2.is_finite()
        && out.susp_compression_m.is_finite()
        && out.tire_fz_n.is_finite()
    {
        Ok(out)
    } else {
        Err(Error::NonFiniteResult)
    }
}

/// Evaluates outputs. `road_z_m` must be the road height at the time of `state`.
///
/// After [`step_rk4`], that is `road_m[2]` of the step just taken.
pub fn observe(p: &Params, state: &State, road_z_m: f64) -> Result<Output, Error> {
    p.validate()?;
    observe_valid(p, state, road_z_m)
}

/// Advances `state` from `t` to `t + dt_s` with classical RK4.
///
/// `road_m` holds the road height at `t`, `t + dt_s / 2` and `t + dt_s`.
/// Fourth-order accuracy requires a smooth road within the step and no change
/// of contact; lift-off and touchdown inside a step reduce the order.
pub fn step_rk4(p: &Params, state: &State, dt_s: f64, road_m: [f64; 3]) -> Result<State, Error> {
    Stepper::new(p, dt_s)?.step(state, road_m)
}

/// Parameters and a fixed step, validated once for a whole trajectory.
///
/// It owns a private copy of both, so they cannot change after the check.
/// State, road and results are still checked on every call. Values and errors
/// are identical to those of [`observe`] and [`step_rk4`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stepper {
    params: Params,
    dt_s: f64,
}

impl Stepper {
    /// Checks the time step, the parameters and the stability limit.
    pub fn new(p: &Params, dt_s: f64) -> Result<Self, Error> {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return Err(Error::InvalidTimeStep { dt_s });
        }
        let limit_s = p.max_stable_dt_s()?;
        if dt_s > limit_s {
            return Err(Error::UnstableTimeStep { dt_s, limit_s });
        }
        Ok(Self { params: *p, dt_s })
    }

    /// Same as [`observe`] with the prepared parameters.
    #[inline]
    pub fn observe(&self, state: &State, road_z_m: f64) -> Result<Output, Error> {
        observe_valid(&self.params, state, road_z_m)
    }

    /// Same as [`step_rk4`] with the prepared parameters and time step.
    #[inline]
    pub fn step(&self, state: &State, road_m: [f64; 3]) -> Result<State, Error> {
        let (p, dt_s) = (&self.params, self.dt_s);
        check_state(state)?;
        if !road_m.iter().all(|z| z.is_finite()) {
            return Err(Error::NonFiniteInput { name: "road_m" });
        }

        let half = 0.5 * dt_s;
        let k1 = rate(p, state, road_m[0]);
        let k2 = rate(p, &state.advanced(&k1, half), road_m[1]);
        let k3 = rate(p, &state.advanced(&k2, half), road_m[1]);
        let k4 = rate(p, &state.advanced(&k3, dt_s), road_m[2]);
        let mean = |a: f64, b: f64, c: f64, d: f64| (a + 2.0 * (b + c) + d) / 6.0;
        let next = state.advanced(
            &Rate {
                body_vz: mean(k1.body_vz, k2.body_vz, k3.body_vz, k4.body_vz),
                body_az: mean(k1.body_az, k2.body_az, k3.body_az, k4.body_az),
                wheel_vz: mean(k1.wheel_vz, k2.wheel_vz, k3.wheel_vz, k4.wheel_vz),
                wheel_az: mean(k1.wheel_az, k2.wheel_az, k3.wheel_az, k4.wheel_az),
            },
            dt_s,
        );
        if next.is_finite() {
            Ok(next)
        } else {
            Err(Error::NonFiniteResult)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The step and observation as written before `Stepper`, kept as an oracle
    /// because the public functions now share its code.
    mod original {
        use super::super::*;

        pub fn observe(p: &Params, state: &State, road_z_m: f64) -> Result<Output, Error> {
            p.validate()?;
            check_state(state)?;
            if !road_z_m.is_finite() {
                return Err(Error::NonFiniteInput { name: "road_z_m" });
            }
            let out = evaluate(p, state, road_z_m);
            if out.body_az_mps2.is_finite()
                && out.wheel_az_mps2.is_finite()
                && out.susp_compression_m.is_finite()
                && out.tire_fz_n.is_finite()
            {
                Ok(out)
            } else {
                Err(Error::NonFiniteResult)
            }
        }

        pub fn step_rk4(
            p: &Params,
            state: &State,
            dt_s: f64,
            road_m: [f64; 3],
        ) -> Result<State, Error> {
            if !dt_s.is_finite() || dt_s <= 0.0 {
                return Err(Error::InvalidTimeStep { dt_s });
            }
            let limit_s = p.max_stable_dt_s()?;
            if dt_s > limit_s {
                return Err(Error::UnstableTimeStep { dt_s, limit_s });
            }
            check_state(state)?;
            if !road_m.iter().all(|z| z.is_finite()) {
                return Err(Error::NonFiniteInput { name: "road_m" });
            }

            let half = 0.5 * dt_s;
            let k1 = rate(p, state, road_m[0]);
            let k2 = rate(p, &state.advanced(&k1, half), road_m[1]);
            let k3 = rate(p, &state.advanced(&k2, half), road_m[1]);
            let k4 = rate(p, &state.advanced(&k3, dt_s), road_m[2]);
            let mean = |a: f64, b: f64, c: f64, d: f64| (a + 2.0 * (b + c) + d) / 6.0;
            let next = state.advanced(
                &Rate {
                    body_vz: mean(k1.body_vz, k2.body_vz, k3.body_vz, k4.body_vz),
                    body_az: mean(k1.body_az, k2.body_az, k3.body_az, k4.body_az),
                    wheel_vz: mean(k1.wheel_vz, k2.wheel_vz, k3.wheel_vz, k4.wheel_vz),
                    wheel_az: mean(k1.wheel_az, k2.wheel_az, k3.wheel_az, k4.wheel_az),
                },
                dt_s,
            );
            if next.is_finite() {
                Ok(next)
            } else {
                Err(Error::NonFiniteResult)
            }
        }
    }

    /// Debug output of f64 is exact, separates 0 from -0 and matches NaN.
    fn same<T: std::fmt::Debug>(a: T, b: T) {
        assert_eq!(format!("{a:?}"), format!("{b:?}"));
    }

    fn check_call(p: &Params, s: &State, dt: f64, road: [f64; 3]) -> Result<State, Error> {
        let expected = original::step_rk4(p, s, dt, road);
        same(step_rk4(p, s, dt, road), expected);
        same(Stepper::new(p, dt).and_then(|x| x.step(s, road)), expected);
        let output = original::observe(p, s, road[0]);
        same(observe(p, s, road[0]), output);
        if let Ok(stepper) = Stepper::new(p, dt) {
            same(stepper.observe(s, road[0]), output);
        }
        expected
    }

    #[test]
    fn stepper_trajectories_are_identical() {
        let undamped = Params {
            damper_n_s_m: 0.0,
            ..Params::default()
        };
        for (p, dt, height) in [
            (Params::default(), 1e-3, 0.02),
            (Params::default(), 2.5e-4, 0.2),
            (undamped, 1e-3, 0.1),
        ] {
            let stepper = Stepper::new(&p, dt).unwrap();
            let road = |k: u32| height * (f64::from(k) * dt * 10.0).sin();
            let (mut state, mut prepared) = (State::default(), State::default());
            let mut airborne = false;
            for k in 0..3000 {
                let z = [road(2 * k), road(2 * k + 1), road(2 * k + 2)];
                airborne |= observe(&p, &state, z[0]).unwrap().tire_fz_n == 0.0;
                state = check_call(&p, &state, dt, z).unwrap();
                prepared = stepper.step(&prepared, z).unwrap();
                same(prepared, state);
            }
            assert!(airborne || height < 0.1);
        }
    }

    #[test]
    fn stepper_rejections_are_identical() {
        let good = Params::default();
        let mut params = vec![good];
        for value in [f64::NAN, f64::INFINITY, -1.0, 0.0, 1e-320, 1e308] {
            for field in 0..5 {
                let mut p = good;
                *[
                    &mut p.sprung_mass_kg,
                    &mut p.unsprung_mass_kg,
                    &mut p.spring_n_m,
                    &mut p.damper_n_s_m,
                    &mut p.tire_n_m,
                ][field] = value;
                params.push(p);
            }
        }
        let limit = good.max_stable_dt_s().unwrap();
        let steps = [
            1e-3,
            limit,
            limit.next_up(),
            0.0,
            -1e-3,
            f64::NAN,
            f64::INFINITY,
        ];
        let state = |body_z_m, wheel_vz_mps| State {
            body_z_m,
            wheel_vz_mps,
            ..State::default()
        };
        let states = [
            state(0.01, -0.0),
            state(f64::NAN, 0.0),
            state(0.0, f64::INFINITY),
            state(1e308, -1e308),
        ];
        let roads = [
            [0.0, 0.01, 0.02],
            [f64::NAN, 0.0, 0.0],
            [0.0, f64::INFINITY, 0.0],
            [0.0, 0.0, f64::NAN],
            [1e308; 3],
        ];
        // Combinations also pin which error wins when several inputs are bad.
        let mut seen = [0; 6];
        for p in &params {
            for dt in steps {
                for s in &states {
                    for road in roads {
                        seen[match check_call(p, s, dt, road) {
                            Ok(_) => 0,
                            Err(Error::InvalidParameter { .. }) => 1,
                            Err(Error::NonFiniteInput { .. }) => 2,
                            Err(Error::InvalidTimeStep { .. }) => 3,
                            Err(Error::UnstableTimeStep { .. }) => 4,
                            Err(Error::NonFiniteResult) => 5,
                        }] += 1;
                    }
                }
            }
        }
        assert!(seen.iter().all(|&n| n > 0), "{seen:?}");
    }

    #[test]
    fn stable_radius_is_inside_rk4_region() {
        // Maximum modulus principle: checking the half-disc boundary suffices.
        let amplification = |re: f64, im: f64| {
            let (mut term, mut sum) = ((1.0, 0.0), (1.0, 0.0));
            for n in 1..=4 {
                let n = f64::from(n);
                term = (
                    (term.0 * re - term.1 * im) / n,
                    (term.0 * im + term.1 * re) / n,
                );
                sum = (sum.0 + term.0, sum.1 + term.1);
            }
            f64::hypot(sum.0, sum.1)
        };
        for i in 0..=10_000 {
            let x = f64::from(i) / 10_000.0;
            let angle = std::f64::consts::FRAC_PI_2 * (1.0 + x);
            let arc = amplification(
                RK4_STABLE_RADIUS * angle.cos(),
                RK4_STABLE_RADIUS * angle.sin(),
            );
            let axis = amplification(0.0, RK4_STABLE_RADIUS * x);
            assert!(arc <= 1.0 + 1e-12, "arc angle {angle}: {arc}");
            assert!(axis <= 1.0 + 1e-12, "axis {x}: {axis}");
        }
    }
}

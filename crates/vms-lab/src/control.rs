//! Everything that can take over the controls of the simulated car.
//!
//! Each controller has its own file. This one says which of them can work
//! together and who decides about steering, drive and brakes. A new one needs
//! its file, its settings in `Lab` or `World`, its checks in [`check`] and its
//! part in [`Control::decide`]. Both list every setting, so they do not compile
//! until they know the new one.

pub(crate) mod acc;
pub(crate) mod clock;
pub(crate) mod driver;
pub(crate) mod path;

use crate::experiment::{Lab, Stats};
use crate::world::{Rig, World};
use clock::Clock;
use path::{Follower, Tracking};
use vms_runner::full::Case;
use vms_vehicle::{State, Stepper, idx, ports::Commands};

/// Checks the settings of every controller and whether they can work
/// together. A route needs a valid map, so the map comes before it.
pub(crate) fn check(lab: &Lab, case: &Case) -> Result<(), String> {
    let Lab {
        world,
        map,
        follow_route,
        ecu,
        driver,
    } = lab;
    if let Some(ecu) = ecu {
        ecu.check(case.step_us)?;
    }
    if let Some(driver) = driver {
        if world.acc.is_some() {
            return Err("driver and world/acc cannot operate together".into());
        }
        driver.check(case)?;
    }
    if let Some(map) = map {
        map.validate().map_err(|e| format!("map/{e}"))?;
    }
    if follow_route.is_some() {
        if driver.is_some() {
            return Err("follow_route and recorded driver steering cannot operate together".into());
        }
        Follower::road(lab)?;
    }
    Ok(())
}

/// The controllers during one run. The ACC lives in the [`Rig`], next to the
/// sensor that it follows.
pub(crate) struct Control<'a> {
    case: &'a Case,
    lab: &'a Lab,
    stepper: Stepper<'a>,
    pub follower: Option<Follower>,
    pub clock: Clock,
    /// Commands of the case at the last computation.
    base: Commands,
}

impl<'a> Control<'a> {
    pub fn new(case: &'a Case, lab: &'a Lab) -> Result<Self, String> {
        Ok(Self {
            case,
            lab,
            stepper: case.stepper(),
            follower: Follower::new(lab)?,
            clock: Clock::new(lab.ecu),
            base: Commands::default(),
        })
    }

    /// Where the car is on its route. Call it once per tick, before `update`.
    pub fn track(&mut self, time_us: u64, state: &State) -> Option<Tracking> {
        let due = self.clock.due(time_us);
        let path = self.follower.as_mut()?;
        Some(path.observe(&self.case.params, state, time_us, due))
    }

    /// Computes commands when they are due and applies those that arrive at
    /// this tick. Returns whether it computed any.
    pub fn update(
        &mut self,
        time_us: u64,
        time_s: f64,
        state: &State,
        rig: &Rig,
        tracking: Option<Tracking>,
        stats: &mut Stats,
    ) -> Result<bool, String> {
        let due = self.clock.due(time_us);
        if due {
            let Case { params, input, .. } = self.case;
            let spin = std::array::from_fn(|i| state[idx::SPIN + i]);
            self.base = input.controls.commands_at(time_s, params, spin);
            let given = self.decide(time_us, state, rig, tracking);
            if given.is_some() {
                let mut env = self.case.environment();
                env.commands = given;
                self.stepper.validate(&env)?;
            }
            self.clock.issue(time_us, given, stats);
        }
        self.clock.deliver(time_us, stats);
        Ok(due)
    }

    /// The commands of the controllers, `None` if they leave the car to its
    /// case. Recorded pedals replace the controls of the case, an ACC replaces
    /// the drive torque and may brake, and a route replaces the steering.
    fn decide(
        &self,
        time_us: u64,
        state: &State,
        rig: &Rig,
        tracking: Option<Tracking>,
    ) -> Option<Commands> {
        let Lab {
            world:
                World {
                    seed: _,
                    sensors: _,
                    traffic: _,
                    // Runs in the rig.
                    acc: _,
                },
            map: _,
            // Already in `tracking`.
            follow_route: _,
            ecu,
            driver,
        } = self.lab;
        // An ECU alone samples the commands of the case.
        let mut given = ecu.map(|_| self.base);
        if let Some(driver) = driver {
            given = Some(driver.commands(self.case, time_us, state));
        }
        if rig.controls_speed() {
            given = Some(rig.commands(given.unwrap_or(self.base), state));
        }
        if let Some(t) = tracking {
            given = Some(Commands {
                steer_rad: [t.steering_rad, t.steering_rad, 0., 0.],
                ..given.unwrap_or(self.base)
            });
        }
        given
    }

    /// The commands that hold until the next tick. With `None` the car follows
    /// its case, whose commands can also change between two ticks.
    pub fn applied(&self) -> Option<Commands> {
        self.clock.applied
    }

    /// The same for the record of this tick.
    pub fn recorded(&self) -> Commands {
        self.applied().unwrap_or(self.base)
    }
}

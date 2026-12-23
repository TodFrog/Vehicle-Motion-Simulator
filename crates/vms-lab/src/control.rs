//! Everything that can take over the controls of the simulated car.
//!
//! Each controller has its own file. This one says which of them can work
//! together and who decides about steering, drive and brakes. A new one needs
//! its file, its settings in `Lab` or `World`, its checks in [`check`] and its
//! part in [`Control::decide`].

pub(crate) mod acc;
pub(crate) mod clock;
pub(crate) mod driver;
pub(crate) mod path;

use crate::experiment::{Lab, Stats};
use crate::world::Rig;
use clock::Clock;
use path::{Follower, Tracking};
use vms_runner::full::Case;
use vms_vehicle::{State, Stepper, idx, ports::Commands};

/// Checks the settings of every controller and whether they can work
/// together. A route needs a valid map, so the map comes before it.
pub(crate) fn check(lab: &Lab, case: &Case) -> Result<(), String> {
    if let Some(ecu) = lab.ecu {
        ecu.check(case.step_us)?;
    }
    if let Some(driver) = &lab.driver {
        if lab.world.acc.is_some() {
            return Err("driver and world/acc cannot operate together".into());
        }
        driver.check(case)?;
    }
    if let Some(map) = &lab.map {
        map.validate().map_err(|e| format!("map/{e}"))?;
    }
    if lab.follow_route.is_some() {
        if lab.driver.is_some() {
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
    /// Without a controller the car keeps the commands of its case, which can
    /// also change between two ticks.
    active: bool,
}

impl<'a> Control<'a> {
    pub fn new(case: &'a Case, lab: &'a Lab, rig: &Rig) -> Result<Self, String> {
        let follower = Follower::new(lab)?;
        Ok(Self {
            case,
            lab,
            stepper: case.stepper(),
            active: lab.driver.is_some()
                || lab.ecu.is_some()
                || rig.controls_speed()
                || follower.is_some(),
            follower,
            clock: Clock::new(lab.ecu),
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
            let commands = self.decide(time_us, time_s, state, rig, tracking);
            if self.active {
                let mut env = self.case.environment();
                env.commands = Some(commands);
                self.stepper.validate(&env)?;
            }
            self.clock.issue(time_us, commands, stats);
        }
        self.clock.deliver(time_us, stats);
        Ok(due)
    }

    /// Recorded pedals replace the controls of the case, an ACC replaces the
    /// drive torque and may brake, and a route replaces the steering.
    fn decide(
        &self,
        time_us: u64,
        time_s: f64,
        state: &State,
        rig: &Rig,
        tracking: Option<Tracking>,
    ) -> Commands {
        let Case { params, input, .. } = self.case;
        let mut commands = if let Some(driver) = &self.lab.driver {
            driver.commands(self.case, time_us, state)
        } else {
            let spin = std::array::from_fn(|i| state[idx::SPIN + i]);
            rig.commands(input.controls.commands_at(time_s, params, spin), state)
        };
        if let Some(t) = tracking {
            commands.steer_rad = [t.steering_rad, t.steering_rad, 0., 0.];
        }
        commands
    }

    /// The commands that hold until the next tick, if a controller gives any.
    pub fn applied(&self) -> Option<Commands> {
        self.active.then_some(self.clock.command)
    }
}

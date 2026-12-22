//! FMI 2.0 Co-Simulation export of the synthetic quarter-car model.
//!
//! Supported: synchronous co-simulation, start time 0, a fixed 1 ms
//! communication step, one zero-order-hold road input, four outputs, reset and
//! any number of instances.
//!
//! Not supported (declared in `modelDescription.xml`): variable steps, state
//! rollback or serialization, input/output derivatives, directional
//! derivatives, asynchronous steps, parameters and Model Exchange.
//!
//! * `model` is the safe state machine around `vms_engine`.
//! * `abi` holds the C types of the public FMI 2.0 standard.
//! * `exports` holds the `fmi2*` symbols and all pointer handling.
//!
//! Any call returning `fmi2Error` stops the instance: only `fmi2Reset`,
//! `fmi2FreeInstance`, logging control and reading the last completed values
//! (for debugging) remain possible.

mod abi;
mod exports;
mod model;

#[cfg(test)]
mod tests;

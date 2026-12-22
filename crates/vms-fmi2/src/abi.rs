//! C types of FMI 2.0 (`fmi2TypesPlatform` "default").

use std::ffi::{c_char, c_int, c_uint, c_void};

pub type Component = *mut c_void;
pub type ComponentEnvironment = *mut c_void;
pub type FmuState = *mut c_void;
pub type ValueReference = c_uint;
pub type Real = f64;
pub type Integer = c_int;
pub type Boolean = c_int;
pub type FmiString = *const c_char;
pub type Byte = c_char;

/// Values received from the host stay plain integers: an out-of-range value in
/// a Rust enum would be undefined behaviour.
pub type RawEnum = c_int;

pub const FALSE: Boolean = 0;
pub const CO_SIMULATION: RawEnum = 1;
pub const LAST_SUCCESSFUL_TIME: RawEnum = 2;
pub const TERMINATED: RawEnum = 3;

/// Statuses this FMU can return (`fmi2Warning` and `fmi2Pending` are unused).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok = 0,
    Discard = 2,
    Error = 3,
    Fatal = 4,
}

pub type Logger =
    unsafe extern "C" fn(ComponentEnvironment, FmiString, Status, FmiString, FmiString, ...);
pub type StepFinished = unsafe extern "C" fn(ComponentEnvironment, Status);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CallbackFunctions {
    pub logger: Option<Logger>,
    pub allocate_memory: Option<unsafe extern "C" fn(usize, usize) -> *mut c_void>,
    pub free_memory: Option<unsafe extern "C" fn(*mut c_void)>,
    pub step_finished: Option<StepFinished>,
    pub component_environment: ComponentEnvironment,
}

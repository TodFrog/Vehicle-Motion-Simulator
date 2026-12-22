//! Exported `fmi2*` C symbols.
//!
//! * A component handle is an opaque number looked up in a table, never a
//!   dereferenced pointer. Stale, repeated or invented handles give `fmi2Error`.
//! * Host callbacks run after the instance lock is released.
//! * Panics never cross the C boundary; they become `fmi2Fatal`.
//!
//! Array and string pointers cannot be verified beyond null checks. As in C,
//! the host must pass valid memory for the given length.

#![allow(non_snake_case)]

use crate::abi::*;
use crate::model::{Failure, Model, Outcome, error};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::{Arc, Mutex, OnceLock};

pub const GUID: &CStr = c"{9790dfa4-bf90-4a8e-8b56-e1f96cc7d80b}";
const LOG_ERROR: &CStr = c"logStatusError";
const LOG_DISCARD: &CStr = c"logStatusDiscard";

#[derive(Clone, Copy)]
struct Callbacks {
    logger: Option<Logger>,
    step_finished: Option<StepFinished>,
    environment: ComponentEnvironment,
}

// SAFETY: the environment pointer is never dereferenced here, only handed back
// to the host's own callbacks on the thread that made the FMI call.
unsafe impl Send for Callbacks {}
// SAFETY: as above; the struct is immutable after creation.
unsafe impl Sync for Callbacks {}

impl Callbacks {
    fn log(&self, name: &CStr, status: Status, category: &CStr, message: &str) {
        let Some(logger) = self.logger else { return };
        // The message is a printf format in which '#' marks variables.
        let escaped = message.replace('%', "%%").replace('#', "##");
        let Ok(text) = CString::new(escaped) else {
            return;
        };
        // SAFETY: the host supplied this function pointer with the FMI
        // signature; all strings outlive the call.
        unsafe {
            logger(
                self.environment,
                name.as_ptr(),
                status,
                category.as_ptr(),
                text.as_ptr(),
            );
        }
    }
}

#[derive(Clone, Copy)]
struct LogSwitches {
    error: bool,
    discard: bool,
}

struct Inner {
    model: Model,
    log: LogSwitches,
}

struct Instance {
    name: CString,
    callbacks: Callbacks,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Registry {
    last_id: usize,
    instances: HashMap<usize, Arc<Instance>>,
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(Mutex::default)
}

fn find(c: Component) -> Option<Arc<Instance>> {
    registry().lock().ok()?.instances.get(&c.addr()).cloned()
}

fn guard(body: impl FnOnce() -> Status) -> Status {
    catch_unwind(AssertUnwindSafe(body)).unwrap_or(Status::Fatal)
}

fn with_inner(c: Component, body: impl FnOnce(&mut Inner) -> Outcome) -> Status {
    guard(|| {
        let Some(instance) = find(c) else {
            return Status::Error;
        };
        let (outcome, log) = {
            // A poisoned lock means an earlier call panicked midway.
            let Ok(mut inner) = instance.inner.lock() else {
                return Status::Fatal;
            };
            let outcome = body(&mut inner);
            if let Err(Failure::Error(_)) = outcome {
                inner.model.fail();
            }
            (outcome, inner.log)
        };
        let (status, enabled, category, message) = match outcome {
            Ok(()) => return Status::Ok,
            Err(Failure::Error(m)) => (Status::Error, log.error, LOG_ERROR, m),
            Err(Failure::Discard(m)) => (Status::Discard, log.discard, LOG_DISCARD, m),
        };
        if enabled {
            instance
                .callbacks
                .log(&instance.name, status, category, &message);
        }
        status
    })
}

fn with_model(c: Component, body: impl FnOnce(&mut Model) -> Outcome) -> Status {
    with_inner(c, |inner| body(&mut inner.model))
}

fn unsupported(c: Component, call: &str) -> Status {
    with_model(c, |_| error(format!("{call} is not supported by this FMU")))
}

fn require_pointer<T>(pointer: *const T, name: &str) -> Outcome {
    if pointer.is_null() {
        error(format!("argument {name} is null"))
    } else {
        Ok(())
    }
}

/// # Safety
/// A non-null `value` must be writable.
unsafe fn store<T>(value: *mut T, result: T) -> Outcome {
    require_pointer(value, "value")?;
    // SAFETY: non-null, and writable by the caller's contract.
    unsafe { value.write_unaligned(result) };
    Ok(())
}

// Inquiry and logging

#[unsafe(no_mangle)]
pub extern "C" fn fmi2GetTypesPlatform() -> *const c_char {
    c"default".as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2GetVersion() -> *const c_char {
    c"2.0".as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fmi2SetDebugLogging(
    c: Component,
    loggingOn: Boolean,
    nCategories: usize,
    categories: *const FmiString,
) -> Status {
    with_inner(c, |inner| {
        let on = loggingOn != FALSE;
        if nCategories == 0 {
            inner.log = LogSwitches {
                error: on,
                discard: on,
            };
            return Ok(());
        }
        require_pointer(categories, "categories")?;
        let mut log = inner.log;
        for i in 0..nCategories {
            // SAFETY: the host passes nCategories readable string pointers.
            let category = unsafe { categories.add(i).read_unaligned() };
            require_pointer(category, "categories[i]")?;
            // SAFETY: non-null and NUL-terminated by the FMI contract.
            let category = unsafe { CStr::from_ptr(category) };
            if category == LOG_ERROR {
                log.error = on;
            } else if category == LOG_DISCARD {
                log.discard = on;
            } else {
                return error("unknown log category");
            }
        }
        inner.log = log;
        Ok(())
    })
}

// Creation and destruction

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fmi2Instantiate(
    instanceName: FmiString,
    fmuType: RawEnum,
    fmuGUID: FmiString,
    _fmuResourceLocation: FmiString,
    functions: *const CallbackFunctions,
    _visible: Boolean,
    loggingOn: Boolean,
) -> Component {
    let create = || {
        if functions.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: non-null and pointing to the FMI callback struct by contract.
        let functions = unsafe { functions.read_unaligned() };
        let callbacks = Callbacks {
            logger: functions.logger,
            step_finished: functions.step_finished,
            environment: functions.component_environment,
        };
        let name = if instanceName.is_null() {
            CString::default()
        } else {
            // SAFETY: non-null and NUL-terminated by the FMI contract.
            unsafe { CStr::from_ptr(instanceName) }.to_owned()
        };
        // SAFETY: non-null and NUL-terminated by the FMI contract.
        let guid_matches = !fmuGUID.is_null() && unsafe { CStr::from_ptr(fmuGUID) } == GUID;

        let model = if name.is_empty() {
            error("instanceName is missing")
        } else if fmuType != CO_SIMULATION {
            error("only fmi2CoSimulation is supported")
        } else if !guid_matches {
            error("fmuGUID does not match this FMU")
        } else {
            Model::new()
        };
        let model = match model {
            Ok(model) => model,
            Err(Failure::Error(message) | Failure::Discard(message)) => {
                // Always reported: the host has no handle to ask for details.
                callbacks.log(&name, Status::Error, LOG_ERROR, &message);
                return ptr::null_mut();
            }
        };
        let on = loggingOn != FALSE;
        let instance = Arc::new(Instance {
            name,
            callbacks,
            inner: Mutex::new(Inner {
                model,
                log: LogSwitches {
                    error: on,
                    discard: on,
                },
            }),
        });
        let Ok(mut registry) = registry().lock() else {
            return ptr::null_mut();
        };
        // Never reused, so a freed handle can not reach a newer instance.
        registry.last_id += 1;
        let id = registry.last_id;
        registry.instances.insert(id, instance);
        ptr::without_provenance_mut(id)
    };
    catch_unwind(AssertUnwindSafe(create)).unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2FreeInstance(c: Component) {
    guard(|| {
        let removed = registry()
            .lock()
            .ok()
            .and_then(|mut r| r.instances.remove(&c.addr()));
        drop(removed);
        Status::Ok
    });
}

// Life cycle

#[unsafe(no_mangle)]
pub extern "C" fn fmi2SetupExperiment(
    c: Component,
    _toleranceDefined: Boolean,
    _tolerance: Real,
    startTime: Real,
    stopTimeDefined: Boolean,
    stopTime: Real,
) -> Status {
    let stop = (stopTimeDefined != FALSE).then_some(stopTime);
    with_model(c, |m| m.setup_experiment(startTime, stop))
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2EnterInitializationMode(c: Component) -> Status {
    with_model(c, Model::enter_initialization)
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2ExitInitializationMode(c: Component) -> Status {
    with_model(c, Model::exit_initialization)
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2Terminate(c: Component) -> Status {
    with_model(c, Model::terminate)
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2Reset(c: Component) -> Status {
    with_model(c, Model::reset)
}

// Variables

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fmi2GetReal(
    c: Component,
    vr: *const ValueReference,
    nvr: usize,
    value: *mut Real,
) -> Status {
    with_model(c, |m| {
        m.require_readable()?;
        if nvr == 0 {
            return Ok(());
        }
        require_pointer(vr, "vr")?;
        require_pointer(value, "value")?;
        // SAFETY: the host passes nvr readable references.
        let reference = |i| unsafe { vr.add(i).read_unaligned() };
        // Validate everything first so a failed call writes nothing.
        for i in 0..nvr {
            m.real(reference(i))?;
        }
        for i in 0..nvr {
            let result = m.real(reference(i))?;
            // SAFETY: the host passes nvr writable values.
            unsafe { value.add(i).write_unaligned(result) };
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fmi2SetReal(
    c: Component,
    vr: *const ValueReference,
    nvr: usize,
    value: *const Real,
) -> Status {
    with_model(c, |m| {
        m.require_writable()?;
        if nvr == 0 {
            return Ok(());
        }
        require_pointer(vr, "vr")?;
        require_pointer(value, "value")?;
        // SAFETY: the host passes nvr readable references and values.
        let pair = |i| unsafe { (vr.add(i).read_unaligned(), value.add(i).read_unaligned()) };
        // Validate everything first so a failed call changes nothing.
        for i in 0..nvr {
            let (reference, value) = pair(i);
            m.check_real_input(reference, value)?;
        }
        for i in 0..nvr {
            let (reference, value) = pair(i);
            m.set_real(reference, value)?;
        }
        Ok(())
    })
}

/// The model has Real variables only; an empty request is still valid.
fn no_variables(c: Component, nvr: usize, writing: bool) -> Status {
    with_model(c, |m| {
        if writing {
            m.require_writable()?;
        } else {
            m.require_readable()?;
        }
        if nvr == 0 {
            Ok(())
        } else {
            error("this FMU has no Integer, Boolean or String variables")
        }
    })
}

macro_rules! no_variable_functions {
    ($($get:ident $set:ident $type:ty;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "C" fn $get(
            c: Component,
            _vr: *const ValueReference,
            nvr: usize,
            _value: *mut $type,
        ) -> Status {
            no_variables(c, nvr, false)
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn $set(
            c: Component,
            _vr: *const ValueReference,
            nvr: usize,
            _value: *const $type,
        ) -> Status {
            no_variables(c, nvr, true)
        }
    )*};
}

no_variable_functions! {
    fmi2GetInteger fmi2SetInteger Integer;
    fmi2GetBoolean fmi2SetBoolean Boolean;
    fmi2GetString fmi2SetString FmiString;
}

// Stepping

#[unsafe(no_mangle)]
pub extern "C" fn fmi2DoStep(
    c: Component,
    currentCommunicationPoint: Real,
    communicationStepSize: Real,
    _noSetFMUStatePriorToCurrentPoint: Boolean,
) -> Status {
    let status = with_model(c, |m| {
        m.do_step(currentCommunicationPoint, communicationStepSize)
    });
    if status == Status::Ok {
        // FMI 2.0.5 section 2.1.5: a supplied stepFinished must be called after
        // every completed communication step.
        guard(|| {
            if let Some(instance) = find(c)
                && let Some(finished) = instance.callbacks.step_finished
            {
                // SAFETY: host function pointer with the FMI signature.
                unsafe { finished(instance.callbacks.environment, Status::Ok) };
            }
            Status::Ok
        });
    }
    status
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2CancelStep(c: Component) -> Status {
    unsupported(c, "fmi2CancelStep")
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2GetStatus(c: Component, _s: RawEnum, _value: *mut Status) -> Status {
    with_model(c, |m| m.unavailable_status())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fmi2GetRealStatus(c: Component, s: RawEnum, value: *mut Real) -> Status {
    with_model(c, |m| {
        if s != LAST_SUCCESSFUL_TIME {
            return m.unavailable_status();
        }
        let time = m.last_successful_time()?;
        // SAFETY: the host passes one writable value.
        unsafe { store(value, time) }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2GetIntegerStatus(c: Component, _s: RawEnum, _value: *mut Integer) -> Status {
    with_model(c, |m| m.unavailable_status())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fmi2GetBooleanStatus(
    c: Component,
    s: RawEnum,
    value: *mut Boolean,
) -> Status {
    with_model(c, |m| {
        if s != TERMINATED {
            return m.unavailable_status();
        }
        let terminated = m.wants_termination()?;
        // SAFETY: the host passes one writable value.
        unsafe { store(value, Boolean::from(terminated)) }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2GetStringStatus(c: Component, _s: RawEnum, _value: *mut FmiString) -> Status {
    with_model(c, |m| m.unavailable_status())
}

// Optional capabilities, all declared as absent in modelDescription.xml

#[unsafe(no_mangle)]
pub extern "C" fn fmi2GetFMUstate(c: Component, _state: *mut FmuState) -> Status {
    unsupported(c, "fmi2GetFMUstate")
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2SetFMUstate(c: Component, _state: FmuState) -> Status {
    unsupported(c, "fmi2SetFMUstate")
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2FreeFMUstate(c: Component, _state: *mut FmuState) -> Status {
    unsupported(c, "fmi2FreeFMUstate")
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2SerializedFMUstateSize(
    c: Component,
    _state: FmuState,
    _size: *mut usize,
) -> Status {
    unsupported(c, "fmi2SerializedFMUstateSize")
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2SerializeFMUstate(
    c: Component,
    _state: FmuState,
    _serialized: *mut Byte,
    _size: usize,
) -> Status {
    unsupported(c, "fmi2SerializeFMUstate")
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2DeSerializeFMUstate(
    c: Component,
    _serialized: *const Byte,
    _size: usize,
    _state: *mut FmuState,
) -> Status {
    unsupported(c, "fmi2DeSerializeFMUstate")
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2GetDirectionalDerivative(
    c: Component,
    _vUnknown: *const ValueReference,
    _nUnknown: usize,
    _vKnown: *const ValueReference,
    _nKnown: usize,
    _dvKnown: *const Real,
    _dvUnknown: *mut Real,
) -> Status {
    unsupported(c, "fmi2GetDirectionalDerivative")
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2SetRealInputDerivatives(
    c: Component,
    _vr: *const ValueReference,
    _nvr: usize,
    _order: *const Integer,
    _value: *const Real,
) -> Status {
    unsupported(c, "fmi2SetRealInputDerivatives")
}

#[unsafe(no_mangle)]
pub extern "C" fn fmi2GetRealOutputDerivatives(
    c: Component,
    _vr: *const ValueReference,
    _nvr: usize,
    _order: *const Integer,
    _value: *mut Real,
) -> Status {
    unsupported(c, "fmi2GetRealOutputDerivatives")
}

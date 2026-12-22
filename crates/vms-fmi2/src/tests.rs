//! Tests drive the exported C functions the way a host does.

use crate::abi::*;
use crate::exports::*;
use crate::model::*;
use std::ffi::{CStr, c_void};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use vms_engine::{Params, State, observe, step_rk4};

const OUTPUTS: [u32; 4] = [VR_BODY_AZ, VR_TIRE_FZ, VR_BODY_Z, VR_WHEEL_Z];
const XML: &str = include_str!("../modelDescription.xml");

#[derive(Default)]
struct Host {
    logs: Mutex<Vec<(Status, String, String)>>,
    finished: AtomicU32,
}

unsafe extern "C" fn log(
    env: ComponentEnvironment,
    _name: FmiString,
    status: Status,
    category: FmiString,
    message: FmiString,
) {
    // SAFETY: every test passes a live Host as the environment.
    let (host, category, message) = unsafe {
        (
            &*env.cast::<Host>(),
            CStr::from_ptr(category),
            CStr::from_ptr(message),
        )
    };
    let text = |s: &CStr| s.to_str().unwrap().to_owned();
    let entry = (status, text(category), text(message));
    host.logs.lock().unwrap().push(entry);
}

unsafe extern "C" fn finished(env: ComponentEnvironment, status: Status) {
    assert_eq!(status, Status::Ok);
    // SAFETY: every test passes a live Host as the environment.
    let host = unsafe { &*env.cast::<Host>() };
    host.finished.fetch_add(1, Ordering::Relaxed);
}

fn callbacks(host: &Host) -> CallbackFunctions {
    // Stable Rust cannot define variadic functions. On win64 a callee that
    // ignores the variadic part is call-compatible, as with ctypes hosts.
    let logger = unsafe {
        std::mem::transmute::<
            unsafe extern "C" fn(ComponentEnvironment, FmiString, Status, FmiString, FmiString),
            Logger,
        >(log)
    };
    CallbackFunctions {
        logger: Some(logger),
        allocate_memory: None,
        free_memory: None,
        step_finished: Some(finished),
        component_environment: std::ptr::from_ref(host).cast_mut().cast::<c_void>(),
    }
}

fn instantiate(host: &Host) -> Component {
    let f = callbacks(host);
    let c = unsafe { fmi2Instantiate(c"car".as_ptr(), 1, GUID.as_ptr(), null(), &f, 0, 1) };
    assert!(!c.is_null());
    c
}

fn initialize(c: Component, road: f64) {
    assert_eq!(fmi2SetupExperiment(c, 0, 0.0, 0.0, 0, 0.0), Status::Ok);
    assert_eq!(fmi2EnterInitializationMode(c), Status::Ok);
    assert_eq!(set(c, road), Status::Ok);
    assert_eq!(fmi2ExitInitializationMode(c), Status::Ok);
}

fn ready(host: &Host) -> Component {
    let c = instantiate(host);
    initialize(c, 0.0);
    c
}

fn set(c: Component, road: f64) -> Status {
    unsafe { fmi2SetReal(c, &VR_ROAD_Z, 1, &road) }
}

fn get(c: Component) -> (Status, [f64; 4]) {
    let mut values = [f64::NAN; 4];
    let status = unsafe { fmi2GetReal(c, OUTPUTS.as_ptr(), 4, values.as_mut_ptr()) };
    (status, values)
}

fn step(c: Component, n: u32) -> Status {
    fmi2DoStep(c, f64::from(n) / 1000.0, 0.001, 1)
}

#[test]
fn trajectory_is_bit_identical_to_engine_with_held_input() {
    let host = Host::default();
    let c = ready(&host);
    let p = Params::default();
    let mut s = State::default();
    assert_eq!(get(c).1, [0.0, p.static_tire_load_n(), 0.0, 0.0]);
    for n in 0..2000 {
        let road = 0.01 * (f64::from(n) * 0.01).sin();
        assert_eq!(set(c, road), Status::Ok);
        assert_eq!(step(c, n), Status::Ok);
        s = step_rk4(&p, &s, 0.001, [road; 3]).unwrap();
        let o = observe(&p, &s, road).unwrap();
        let expected = [o.body_az_mps2, o.tire_fz_n, s.body_z_m, s.wheel_z_m];
        assert_eq!(get(c), (Status::Ok, expected));
    }
    assert_eq!(host.finished.load(Ordering::Relaxed), 2000);
    assert_eq!(fmi2Terminate(c), Status::Ok);
    assert_eq!(get(c).0, Status::Ok);
    assert_eq!(step(c, 2000), Status::Error);
    fmi2FreeInstance(c);
}

#[test]
fn input_is_held_when_not_set_again() {
    let host = Host::default();
    let c = instantiate(&host);
    initialize(c, 0.01);
    for n in 0..10_000 {
        assert_eq!(step(c, n), Status::Ok);
    }
    let (_, v) = get(c);
    assert!((v[2] - 0.01).abs() < 1e-9 && (v[3] - 0.01).abs() < 1e-9);
    fmi2FreeInstance(c);
}

#[test]
fn initialization_outputs_follow_the_input() {
    let host = Host::default();
    let c = instantiate(&host);
    assert_eq!(fmi2SetupExperiment(c, 1, 1e-6, 0.0, 1, 1.0), Status::Ok);
    assert_eq!(fmi2EnterInitializationMode(c), Status::Ok);
    for road in [0.0, 0.01, -0.1] {
        assert_eq!(set(c, road), Status::Ok);
        let o = observe(&Params::default(), &State::default(), road).unwrap();
        assert_eq!(get(c).1[1], o.tire_fz_n);
    }
    fmi2FreeInstance(c);
}

#[test]
fn calls_outside_their_state_are_errors() {
    type Call = fn(Component) -> Status;
    let setup: Call = |c| fmi2SetupExperiment(c, 0, 0.0, 0.0, 0, 0.0);
    let instantiated: [Call; 8] = [
        |c| fmi2EnterInitializationMode(c), // no fmi2SetupExperiment yet
        |c| fmi2ExitInitializationMode(c),
        |c| fmi2Terminate(c),
        |c| step(c, 0),
        |c| set(c, 0.0),
        |c| get(c).0,
        |c| fmi2GetInteger(c, null(), 0, null_mut()),
        |c| fmi2GetStatus(c, 0, null_mut()),
    ];
    let initialized: [Call; 3] = [
        setup,
        |c| fmi2EnterInitializationMode(c),
        |c| fmi2ExitInitializationMode(c),
    ];
    let host = Host::default();
    for call in instantiated {
        let c = instantiate(&host);
        assert_eq!(call(c), Status::Error);
        // The instance stays stopped until it is reset.
        assert_eq!(setup(c), Status::Error);
        assert_eq!(fmi2Reset(c), Status::Ok);
        assert_eq!(setup(c), Status::Ok);
        fmi2FreeInstance(c);
    }
    for call in initialized {
        let c = ready(&host);
        assert_eq!(call(c), Status::Error);
        fmi2FreeInstance(c);
    }
}

#[test]
fn outputs_cannot_be_read_between_set_and_step() {
    let host = Host::default();
    let c = ready(&host);
    assert_eq!(set(c, 0.01), Status::Ok);
    let (status, values) = get(c);
    assert_eq!(status, Status::Error);
    assert!(values.iter().all(|v| v.is_nan()), "nothing is written");
    fmi2FreeInstance(c);
}

#[test]
fn wrong_time_or_step_is_rejected_without_advancing() {
    for (time, size) in [
        (0.0, 0.001),
        (0.002, 0.001),
        (0.001_01, 0.001),
        (f64::NAN, 0.001),
        (0.001, 0.0),
        (0.001, -0.001),
        (0.001, 0.0005),
        (0.001, 0.002),
        (0.001, 0.001_001),
        (0.001, f64::NAN),
        (0.001, f64::INFINITY),
    ] {
        let host = Host::default();
        let c = instantiate(&host);
        initialize(c, 0.01);
        assert_eq!(step(c, 0), Status::Ok);
        let before = get(c).1;
        assert_eq!(fmi2DoStep(c, time, size, 1), Status::Error);
        assert_eq!(get(c), (Status::Ok, before));
        assert_eq!(step(c, 1), Status::Error);
        let logs = host.logs.lock().unwrap();
        assert_eq!(logs[0].0, Status::Error);
        assert_eq!(logs[0].1, "logStatusError");
        assert!(logs[0].2.contains("communication"), "{}", logs[0].2);
        drop(logs);
        fmi2FreeInstance(c);
    }
}

#[test]
fn host_time_accumulated_by_addition_is_accepted() {
    let host = Host::default();
    let c = ready(&host);
    let mut t = 0.0;
    for _ in 0..200_000 {
        assert_eq!(fmi2DoStep(c, t, 0.001, 1), Status::Ok);
        t += 0.001;
    }
    let mut last = 0.0;
    assert_eq!(unsafe { fmi2GetRealStatus(c, 2, &mut last) }, Status::Ok);
    assert_eq!(last, 200.0);
    fmi2FreeInstance(c);
}

#[test]
fn experiment_limits_are_enforced() {
    let host = Host::default();
    for (start, stop) in [(1.0, 2.0), (f64::NAN, 1.0), (0.0, -1.0), (0.0, f64::NAN)] {
        let c = instantiate(&host);
        assert_eq!(
            fmi2SetupExperiment(c, 0, 0.0, start, 1, stop),
            Status::Error
        );
        fmi2FreeInstance(c);
    }
    let c = instantiate(&host);
    assert_eq!(fmi2SetupExperiment(c, 0, 0.0, 0.0, 1, 0.002), Status::Ok);
    assert_eq!(fmi2EnterInitializationMode(c), Status::Ok);
    assert_eq!(fmi2ExitInitializationMode(c), Status::Ok);
    assert_eq!(step(c, 0), Status::Ok);
    assert_eq!(step(c, 1), Status::Ok);
    assert_eq!(step(c, 2), Status::Error);
    fmi2FreeInstance(c);
}

#[test]
fn non_finite_input_is_discarded_and_simulation_continues() {
    let host = Host::default();
    let c = instantiate(&host);
    initialize(c, 0.01);
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(set(c, bad), Status::Discard);
    }
    // A mixed request is all or nothing.
    let (vr, values) = ([VR_ROAD_Z; 2], [0.5, f64::NAN]);
    let status = unsafe { fmi2SetReal(c, vr.as_ptr(), 2, values.as_ptr()) };
    assert_eq!(status, Status::Discard);
    let mut road = 0.0;
    assert_eq!(
        unsafe { fmi2GetReal(c, &VR_ROAD_Z, 1, &mut road) },
        Status::Ok
    );
    assert_eq!(road, 0.01);
    assert_eq!(step(c, 0), Status::Ok);
    assert_eq!(host.logs.lock().unwrap()[0].1, "logStatusDiscard");
    fmi2FreeInstance(c);
}

#[test]
fn engine_overflow_is_an_error_and_keeps_the_last_state() {
    let host = Host::default();
    let c = ready(&host);
    let before = get(c).1;
    assert_eq!(set(c, f64::MAX), Status::Ok);
    assert_eq!(step(c, 0), Status::Error);
    assert_eq!(get(c), (Status::Ok, before));
    fmi2FreeInstance(c);
}

#[test]
fn bad_references_and_null_pointers_are_errors() {
    type Call = fn(Component) -> Status;
    let calls: [Call; 8] = [
        |c| unsafe { fmi2GetReal(c, &5, 1, &mut 0.0) },
        |c| unsafe { fmi2GetReal(c, null(), 1, &mut 0.0) },
        |c| unsafe { fmi2GetReal(c, &1, 1, null_mut()) },
        |c| unsafe { fmi2SetReal(c, &VR_BODY_Z, 1, &0.0) },
        |c| unsafe { fmi2SetReal(c, &99, 1, &0.0) },
        |c| unsafe { fmi2SetReal(c, &0, 1, null()) },
        |c| unsafe { fmi2GetRealStatus(c, 2, null_mut()) },
        |c| fmi2SetInteger(c, &0, 1, &0),
    ];
    let host = Host::default();
    for call in calls {
        let c = ready(&host);
        assert_eq!(call(c), Status::Error);
        fmi2FreeInstance(c);
    }
    let c = ready(&host);
    assert_eq!(unsafe { fmi2GetReal(c, null(), 0, null_mut()) }, Status::Ok);
    assert_eq!(unsafe { fmi2SetReal(c, null(), 0, null()) }, Status::Ok);
    assert_eq!(fmi2GetString(c, null(), 0, null_mut()), Status::Ok);
    fmi2FreeInstance(c);
}

#[test]
fn invalid_and_freed_handles_are_safe() {
    let host = Host::default();
    let c = ready(&host);
    fmi2FreeInstance(c);
    fmi2FreeInstance(c);
    fmi2FreeInstance(null_mut());
    let invented = std::ptr::without_provenance_mut(usize::MAX);
    for handle in [c, null_mut(), invented] {
        assert_eq!(step(handle, 0), Status::Error);
        assert_eq!(get(handle).0, Status::Error);
        assert_eq!(fmi2Reset(handle), Status::Error);
    }
}

#[test]
fn instantiation_is_validated() {
    let host = Host::default();
    let f = callbacks(&host);
    let make = |name: FmiString, kind, guid: FmiString, functions: *const CallbackFunctions| unsafe {
        fmi2Instantiate(name, kind, guid, null(), functions, 0, 0)
    };
    let (name, guid) = (c"a".as_ptr(), GUID.as_ptr());
    assert!(make(name, 1, guid, null()).is_null());
    assert!(make(null(), 1, guid, &f).is_null());
    assert!(make(c"".as_ptr(), 1, guid, &f).is_null());
    assert!(make(name, 0, guid, &f).is_null());
    assert!(make(name, 7, guid, &f).is_null());
    assert!(make(name, 1, null(), &f).is_null());
    assert!(make(name, 1, c"{other}".as_ptr(), &f).is_null());
    assert_eq!(host.logs.lock().unwrap().len(), 6);

    let silent = CallbackFunctions {
        logger: None,
        step_finished: None,
        ..f
    };
    let c = make(name, 1, guid, &silent);
    initialize(c, 0.0);
    assert_eq!(step(c, 0), Status::Ok);
    assert_eq!(step(c, 0), Status::Error);
    fmi2FreeInstance(c);
}

#[test]
fn reset_reproduces_the_first_run() {
    let host = Host::default();
    let c = instantiate(&host);
    let run = || {
        initialize(c, 0.02);
        (0..300)
            .map(|n| {
                assert_eq!(step(c, n), Status::Ok);
                get(c).1
            })
            .collect::<Vec<_>>()
    };
    let first = run();
    assert_eq!(step(c, 0), Status::Error);
    assert_eq!(fmi2Reset(c), Status::Ok);
    assert_eq!(run(), first);
    fmi2FreeInstance(c);
}

#[test]
fn instances_are_independent_across_threads() {
    let run = |road: f64| {
        let host = Host::default();
        let c = instantiate(&host);
        initialize(c, road);
        for n in 0..1000 {
            assert_eq!(step(c, n), Status::Ok);
        }
        let values = get(c).1;
        fmi2FreeInstance(c);
        values
    };
    let roads = [-0.1, 0.0, 0.01, 0.05];
    let expected = roads.map(run);
    std::thread::scope(|scope| {
        let handles = roads.map(|road| scope.spawn(move || run(road)));
        for (handle, expected) in handles.into_iter().zip(expected) {
            assert_eq!(handle.join().unwrap(), expected);
        }
    });

    // Interleaved on one thread, with one instance failing.
    let host = Host::default();
    let (a, b) = (ready(&host), ready(&host));
    assert_ne!(a, b);
    assert_eq!(step(a, 5), Status::Error);
    assert_eq!(step(b, 0), Status::Ok);
    fmi2FreeInstance(a);
    assert_eq!(step(b, 1), Status::Ok);
    fmi2FreeInstance(b);
}

#[test]
fn unsupported_functions_return_error() {
    type Call = fn(Component) -> Status;
    let calls: [Call; 10] = [
        |c| fmi2GetFMUstate(c, null_mut()),
        |c| fmi2SetFMUstate(c, null_mut()),
        |c| fmi2FreeFMUstate(c, null_mut()),
        |c| fmi2SerializedFMUstateSize(c, null_mut(), null_mut()),
        |c| fmi2SerializeFMUstate(c, null_mut(), null_mut(), 0),
        |c| fmi2DeSerializeFMUstate(c, null(), 0, null_mut()),
        |c| fmi2GetDirectionalDerivative(c, null(), 0, null(), 0, null(), null_mut()),
        |c| fmi2SetRealInputDerivatives(c, null(), 0, null(), null()),
        |c| fmi2GetRealOutputDerivatives(c, null(), 0, null(), null_mut()),
        |c| fmi2CancelStep(c),
    ];
    let host = Host::default();
    for call in calls {
        let c = ready(&host);
        assert_eq!(call(c), Status::Error);
        fmi2FreeInstance(c);
    }
    assert_eq!(host.logs.lock().unwrap().len(), calls.len());
}

#[test]
fn status_queries_report_what_is_known() {
    let host = Host::default();
    let c = ready(&host);
    assert_eq!(step(c, 0), Status::Ok);
    let (mut time, mut terminated) = (0.0, 9);
    assert_eq!(unsafe { fmi2GetRealStatus(c, 2, &mut time) }, Status::Ok);
    assert_eq!(
        unsafe { fmi2GetBooleanStatus(c, 3, &mut terminated) },
        Status::Ok
    );
    assert_eq!((time, terminated), (0.001, 0));
    assert_eq!(fmi2GetStatus(c, 0, null_mut()), Status::Discard);
    assert_eq!(fmi2GetIntegerStatus(c, 0, null_mut()), Status::Discard);
    assert_eq!(fmi2GetStringStatus(c, 1, null_mut()), Status::Discard);
    assert_eq!(
        unsafe { fmi2GetRealStatus(c, 77, &mut time) },
        Status::Discard
    );
    assert_eq!(step(c, 1), Status::Ok);
    fmi2FreeInstance(c);
}

#[test]
fn logging_can_be_switched_by_category() {
    let host = Host::default();
    let c = ready(&host);
    let count = || host.logs.lock().unwrap().len();
    let discard = [c"logStatusDiscard".as_ptr()];
    assert_eq!(
        unsafe { fmi2SetDebugLogging(c, 0, 1, discard.as_ptr()) },
        Status::Ok
    );
    assert_eq!(set(c, f64::NAN), Status::Discard);
    assert_eq!(count(), 0);
    let unknown = [c"other".as_ptr()];
    assert_eq!(
        unsafe { fmi2SetDebugLogging(c, 1, 1, unknown.as_ptr()) },
        Status::Error
    );
    assert_eq!(count(), 1);
    assert_eq!(unsafe { fmi2SetDebugLogging(c, 0, 0, null()) }, Status::Ok);
    assert_eq!(step(c, 0), Status::Error);
    assert_eq!(count(), 1);
    fmi2FreeInstance(c);
}

#[test]
fn model_description_matches_the_code() {
    let guid = GUID.to_str().unwrap();
    assert!(XML.contains(&format!("guid=\"{guid}\"")));
    assert!(XML.contains("modelIdentifier=\"vms_fmi2\""));
    for (name, vr) in [
        ("road_z_m", VR_ROAD_Z),
        ("body_az_mps2", VR_BODY_AZ),
        ("tire_fz_n", VR_TIRE_FZ),
        ("body_z_m", VR_BODY_Z),
        ("wheel_z_m", VR_WHEEL_Z),
    ] {
        assert!(XML.contains(&format!("name=\"{name}\" valueReference=\"{vr}\"")));
    }
    assert_eq!(XML.matches("<ScalarVariable ").count(), 5);
    assert!(XML.contains(&format!("stepSize=\"{STEP_S}\"")));
    let text = |p| unsafe { CStr::from_ptr(p) }.to_str().unwrap();
    assert_eq!(text(fmi2GetVersion()), "2.0");
    assert_eq!(text(fmi2GetTypesPlatform()), "default");
}

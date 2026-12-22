//! Simulation-only C ABI. PWork stores a key, never a Rust allocation address.
//! Each callback is synchronous. Caller-owned buffers are never retained.
use std::{
    collections::BTreeMap,
    panic::catch_unwind,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use vms_runner::full::{self, Case};
use vms_vehicle::{self as vehicle, Environment, State, ports::Commands};

const ABI: i32 = 1;
const TIME: i32 = 2;
const INPUT: i32 = 3;
const RANGE: i32 = 4;
const PANIC: i32 = 5;
// The step was accepted. Signal this only once per block, even across
// multiple brief losses of tire contact.
const LIMIT_WARNING: i32 = 6;

struct Block {
    case: Case,
    mode: u32,
    dt: f64,
    tick: u32,
    state: State,
    held: [f64; 20],
    warned: bool,
}

impl Block {
    fn time(&self, t: f64) -> Result<f64, i32> {
        let reference = self.dt * f64::from(self.tick);
        if !t.is_finite() || (reference - t).abs() > 1e-10 {
            return Err(TIME);
        }
        Ok(reference)
    }
    fn environment(&self, u: [f64; 20]) -> Result<Environment<'_>, i32> {
        if !u.iter().all(|x| x.is_finite()) {
            return Err(INPUT);
        }
        let &[road, steer_rad, drive_nm, brake_nm, actuator_n] = u.as_chunks::<4>().0 else {
            unreachable!()
        };
        let plates = self.mode & 2 != 0;
        Ok(Environment {
            profile: if plates { None } else { self.case.profile() },
            commands: (self.mode & 1 != 0).then_some(Commands {
                steer_rad,
                drive_nm,
                brake_nm,
            }),
            road_m: plates.then_some(road),
            actuator_n,
        })
    }
    fn advance(&mut self, t: f64, u: [f64; 20]) -> Result<i32, i32> {
        let t = self.time(t)?;
        let c = &self.case;
        let env = self.environment(u)?;
        let rk4 = c.method == "rk4";
        env.validate(&c.params, &c.input, c.step_us, rk4)
            .map_err(|_| INPUT)?;
        if self.tick == c.ticks() {
            return Ok(0);
        }
        let mut next = self.state;
        let mut status = 0;
        if rk4 {
            vehicle::try_step_rk4_with(&c.params, &c.input, t, self.dt, &mut next, env)
                .map_err(|_| RANGE)?;
        } else {
            let report = vehicle::try_step_with(&c.params, &c.input, t, self.dt, &mut next, env)
                .map_err(|_| RANGE)?;
            if report.limit_reached && !self.warned {
                self.warned = true;
                status = LIMIT_WARNING;
            }
        }
        self.state = next;
        self.held = u;
        self.tick += 1;
        Ok(status)
    }
    fn observations(&self, t: f64) -> Result<[f64; 43], i32> {
        let t = self.time(t)?;
        let c = &self.case;
        let obs = vehicle::observe_with(
            &c.params,
            &c.input,
            t,
            &self.state,
            self.environment(self.held)?,
        )
        .channels();
        if !obs.iter().all(|x| x.is_finite()) {
            return Err(RANGE);
        }
        Ok(obs)
    }
}

// Serialize access even if Simulink dispatches callbacks from different threads.
// A panic poisons this registry, preventing reuse of potentially damaged state.
static BLOCKS: Mutex<BTreeMap<usize, Block>> = Mutex::new(BTreeMap::new());
static NEXT: AtomicUsize = AtomicUsize::new(1);
fn with_block(
    id: usize,
    f: impl FnOnce(&mut Block) -> Result<i32, i32> + std::panic::UnwindSafe,
) -> i32 {
    catch_unwind(|| {
        let mut blocks = BLOCKS.lock().map_err(|_| PANIC)?;
        f(blocks.get_mut(&id).ok_or(ABI)?)
    })
    .unwrap_or(Err(PANIC))
    .unwrap_or_else(|error| error)
}
fn valid<T>(p: *const T, len: usize) -> bool {
    !p.is_null() && p.is_aligned() && p.addr().checked_add(len * size_of::<T>()).is_some()
}

/// Returns 0 on failure.
/// # Safety
/// json must point to len readable bytes and dt to one writable double.
/// Null, invalid lengths and misalignment are rejected.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vms_open(json: *const u8, len: usize, mode: u32, dt: *mut f64) -> usize {
    if len == 0 || len as u64 > full::CASE_LIMIT || mode > 3 || !valid(json, len) || !valid(dt, 1) {
        return 0;
    }
    if json.addr() < dt.addr() + 8 && dt.addr() < json.addr() + len {
        return 0;
    }
    catch_unwind(|| {
        // SAFETY: caller provides a readable byte range, bounded above.
        let case = full::parse(unsafe { std::slice::from_raw_parts(json, len) }).ok()?;
        let state = vehicle::initial(&case.params, &case.input);
        vehicle::check_state(&state).ok()?;
        let interval = f64::from(case.step_us) * 1e-6;
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .ok()?;
        BLOCKS.lock().ok()?.insert(
            id,
            Block {
                case,
                mode,
                dt: interval,
                tick: 0,
                state,
                held: [0.; 20],
                warned: false,
            },
        );
        // SAFETY: checked scalar destination supplied by caller.
        unsafe { dt.write(interval) };
        Some(id)
    })
    .ok()
    .flatten()
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn vms_close(id: usize) {
    let _ = catch_unwind(|| {
        BLOCKS.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    });
}

/// # Safety
/// state and obs must point to separate writable arrays of 36 and 43 doubles.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vms_read(
    id: usize,
    t: f64,
    state: *mut f64,
    n: usize,
    obs: *mut f64,
    m: usize,
) -> i32 {
    if n != 36
        || m != 43
        || !valid(state, n)
        || !valid(obs, m)
        || (state.addr() < obs.addr() + 8 * m && obs.addr() < state.addr() + 8 * n)
    {
        return ABI;
    }
    with_block(id, |b| {
        let channels = b.observations(t)?;
        // SAFETY: checked lengths and caller-provided writable arrays.
        unsafe {
            state.cast::<State>().write(b.state);
            obs.cast::<[f64; 43]>().write(channels);
        }
        Ok(0)
    })
}

/// # Safety
/// u must point to 20 initialized, readable doubles for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vms_advance(id: usize, t: f64, u: *const f64, n: usize) -> i32 {
    if n != 20 || !valid(u, n) {
        return ABI;
    }
    // SAFETY: fixed length and alignment checked. Caller owns the input.
    with_block(id, |b| {
        b.advance(t, unsafe { u.cast::<[f64; 20]>().read() })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};
    const JSON: &str = include_str!("../../../examples/full/bump.json");

    fn open(case: &str, mode: u32) -> (usize, f64) {
        let mut dt = 0.;
        let id = unsafe { vms_open(case.as_ptr(), case.len(), mode, &mut dt) };
        assert_ne!(id, 0);
        (id, dt)
    }
    fn read(id: usize, t: f64) -> (State, [f64; 43]) {
        let mut state = [0.; 36];
        let mut obs = [0.; 43];
        assert_eq!(
            unsafe { vms_read(id, t, state.as_mut_ptr(), 36, obs.as_mut_ptr(), 43) },
            0
        );
        (state, obs)
    }
    fn step(id: usize, t: f64, input: [f64; 20]) -> i32 {
        unsafe { vms_advance(id, t, input.as_ptr(), 20) }
    }
    #[test]
    fn replay_matches_every_cli_channel_and_stops_at_horizon() {
        for method in ["ros2w", "rk4"] {
            let json = JSON.replace("ros2w", method);
            let case = full::parse(json.as_bytes()).unwrap();
            let (id, dt) = open(&json, 0);
            let reference = full::preview(&case).unwrap();
            for sample in &reference {
                assert_eq!(
                    read(id, sample.time_s),
                    (sample.state, sample.obs.channels())
                );
                assert_eq!(step(id, sample.time_s, [0.; 20]), 0);
            }
            let last = reference.last().unwrap();
            assert_eq!(read(id, last.time_s), (last.state, last.obs.channels()));
            assert_eq!(step(id, last.time_s + dt, [0.; 20]), TIME);
            vms_close(id);
        }
    }
    #[test]
    fn limit_warning_is_once_and_the_step_is_committed() {
        let json = include_str!("../../../examples/full/contact.json")
            .replace("\"step_us\": 250", "\"step_us\": 1000");
        let case = full::parse(json.as_bytes()).unwrap();
        let (id, _) = open(&json, 0);
        let mut warnings = 0;
        for s in full::preview(&case).unwrap() {
            assert_eq!(read(id, s.time_s), (s.state, s.obs.channels()));
            match step(id, s.time_s, [0.; 20]) {
                0 => (),
                LIMIT_WARNING => warnings += 1,
                e => panic!("unexpected step status {e}"),
            }
        }
        assert_eq!(warnings, 1);
        vms_close(id);
    }
    #[test]
    fn mixed_road_matches_runner_and_can_be_replaced_by_plates() {
        let json = include_str!("../../../examples/full/advanced.json");
        let case = full::parse(json.as_bytes()).unwrap();
        let (replay, _) = open(json, 0);
        let (plates, _) = open(json, 2);
        let mut moved = false;
        for s in full::preview(&case).unwrap() {
            let t = s.time_s;
            assert_eq!(read(replay, t), (s.state, s.obs.channels()));
            moved |= s.obs.road_m != [0.; 4];
            assert_eq!(&read(plates, t).1[3..7], &[0.; 4]);
            assert_eq!(step(replay, t, [0.; 20]), 0);
            assert_eq!(step(plates, t, [0.; 20]), 0);
        }
        assert!(moved);
        vms_close(replay);
        vms_close(plates);
    }
    #[test]
    fn mode_bits_are_independent_and_outputs_are_repeatable() {
        let (other, _) = open(JSON, 3);
        let initial = read(other, 0.);
        let mut u = [0.; 20];
        u[..4].copy_from_slice(&[0.001, 0.002, 0.003, 0.004]);
        u[4..8].copy_from_slice(&[0.01, 0.02, 0.03, 0.04]);
        u[8..12].copy_from_slice(&[1., 2., 3., 4.]);
        u[16] = 150.;
        for mode in 0..4 {
            let (id, dt) = open(JSON, mode);
            assert_eq!(read(id, 0.), initial);
            assert_eq!(step(id, 0., u), 0);
            let (x, y) = read(id, dt);
            assert_eq!(read(id, dt), (x, y));
            assert_eq!(&y[3..7], if mode & 2 != 0 { &u[..4] } else { &[0.; 4] });
            assert_eq!(&y[39..], if mode & 1 != 0 { &u[4..8] } else { &[0.; 4] });
            assert_eq!(&y[35..39], if mode & 1 != 0 { &u[8..12] } else { &[0.; 4] });
            assert!(x[16] > 0.);
            assert_eq!(read(other, 0.), initial);
            vms_close(id);
        }
        vms_close(other);
    }
    #[test]
    fn invalid_requests_do_not_commit() {
        let (id, dt) = open(JSON, 0);
        let initial = read(id, 0.);
        let mut buf = [0.; 43];
        let p = buf.as_mut_ptr();
        unsafe {
            assert_eq!(vms_open(null(), 1, 0, p), 0);
            assert_eq!(vms_open(JSON.as_ptr(), JSON.len(), 4, p), 0);
            assert_eq!(vms_open(JSON.as_ptr(), JSON.len(), 0, null_mut()), 0);
            assert_eq!(vms_open(JSON.as_ptr(), 4, 0, p), 0);
            assert_eq!(vms_read(id, 0., p, 36, p, 43), ABI);
            assert_eq!(vms_read(id, 0., p, 35, p, 43), ABI);
            assert_eq!(vms_read(id, 0., null_mut(), 36, p, 43), ABI);
            assert_eq!(vms_advance(id, 0., null(), 20), ABI);
            assert_eq!(vms_advance(id, 0., p, 19), ABI);
            assert_eq!(vms_advance(id, 0., p.byte_add(1), 20), ABI);
        }
        for (i, value) in [(0, f64::NAN), (8, f64::INFINITY), (19, 20001.)] {
            let mut u = [0.; 20];
            u[i] = value;
            assert_eq!(step(id, 0., u), INPUT);
        }
        assert_eq!(step(id, dt, [0.; 20]), TIME);
        assert_eq!(read(id, 0.), initial);
        vms_close(id);
        vms_close(id);
        let (new, _) = open(JSON, 3);
        assert_eq!(step(id, 0., [0.; 20]), ABI);
        let mut u = [0.; 20];
        u[12] = -1.;
        assert_eq!(step(new, 0., u), INPUT);
        assert_eq!(read(new, 0.), initial);
        vms_close(new);
    }
}

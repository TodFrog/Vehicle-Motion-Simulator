//! One worker thread owns the device. It sleeps until asked for something,
//! polls only while a device is open and records at the moment of each read.
use crate::{AXES, Axes, Backend, Calibration, Controls, DeviceInfo};
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{Receiver, Sender, TryRecvError, channel},
    },
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_millis(5);
/// Longest time without a successful read before the signal counts as lost.
pub const MAX_GAP: Duration = Duration::from_millis(100);
pub const MAX_RECORDING_S: f64 = 40.;
/// An axis has to change this much once before it is trusted. Some devices
/// report a made-up position until they are first moved.
const AWAKE: f64 = 0.002;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    /// Seconds since the first sample, strictly increasing.
    pub time_s: f64,
    /// -1..1, positive to the left.
    pub steering: f64,
    /// 0..1
    pub throttle: f64,
    /// 0..1
    pub brake: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// Ended by the user.
    Stopped,
    /// Unplugged, or no reading for longer than [`MAX_GAP`].
    SignalLost,
    /// Reached [`MAX_RECORDING_S`].
    TimeLimit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recording {
    /// Never empty. The first sample is at 0 s.
    pub samples: Vec<Sample>,
    pub end: End,
    /// Made with test input rather than a device.
    pub synthetic: bool,
}
impl Recording {
    pub fn duration_s(&self) -> f64 {
        self.samples.last().map_or(0., |s| s.time_s)
    }
    /// Linear interpolation. `None` outside the recorded time.
    pub fn at(&self, time_s: f64) -> Option<Controls> {
        let controls = |s: &Sample| Controls {
            steering: s.steering,
            throttle: s.throttle,
            brake: s.brake,
        };
        let i = self.samples.partition_point(|s| s.time_s < time_s);
        let b = self.samples.get(i)?;
        if b.time_s == time_s {
            return Some(controls(b));
        }
        let a = self.samples.get(i.checked_sub(1)?)?;
        let w = (time_s - a.time_s) / (b.time_s - a.time_s);
        let mix = |a: f64, b: f64| a + w * (b - a);
        w.is_finite().then(|| Controls {
            steering: mix(a.steering, b.steering),
            throttle: mix(a.throttle, b.throttle),
            brake: mix(a.brake, b.brake),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Nothing requested yet, or the device was closed.
    #[default]
    Idle,
    Searching,
    /// Search finished; `Status::devices` may be empty.
    Listed,
    Open,
    /// The open device stopped answering. A new search is needed.
    Lost,
    /// The worker thread could not start or has ended.
    Failed,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub phase: Phase,
    pub devices: Vec<DeviceInfo>,
    /// The open device, or the one that was lost.
    pub device: Option<DeviceInfo>,
    /// Latest reading. `None` unless a device is open and answering.
    pub raw: Option<Axes>,
    /// Axes that have changed since the device was opened.
    pub moved: [bool; AXES],
    /// Length so far while recording.
    pub recording_s: Option<f64>,
}
impl Status {
    /// Why this calibration cannot drive or record right now.
    pub fn ready(&self, calibration: Option<&Calibration>) -> Result<(), &'static str> {
        let (Phase::Open, Some(device), Some(_)) = (self.phase, &self.device, &self.raw) else {
            return Err("연결된 장치에서 신호를 받지 못하고 있습니다.");
        };
        let calibration = calibration.ok_or("먼저 핸들과 페달을 보정하세요.")?;
        calibration.check(device)?;
        if calibration.axes().any(|a| !self.moved[a as usize]) {
            return Err("핸들과 페달을 한 번씩 움직이면 사용할 수 있습니다.");
        }
        Ok(())
    }
}

#[derive(Default)]
struct Shared {
    status: Status,
    calibration: Option<Calibration>,
    read_at: Option<Instant>,
    finished: Option<Recording>,
    take: Option<Take>,
}

impl Shared {
    // The device read runs outside this mutex. Even when a driver blocks,
    // stopping or closing can drain all samples received so far.
    fn finish(&mut self, end: End) {
        let Some(take) = self.take.take() else { return };
        self.status.recording_s = None;
        if !take.samples.is_empty() {
            self.finished = Some(Recording {
                samples: take.samples,
                end,
                synthetic: self.status.device.as_ref().is_some_and(|d| d.synthetic),
            });
        }
    }
    fn expire(&mut self) {
        if self.take.is_some() && self.read_at.is_none_or(|t| t.elapsed() > MAX_GAP) {
            self.finish(End::SignalLost);
        }
    }
}
type State = Arc<Mutex<Shared>>;

fn lock(state: &State) -> MutexGuard<'_, Shared> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Latest controls for another thread, such as a live simulation.
#[derive(Clone)]
pub struct LiveInput(State);
impl LiveInput {
    /// `None` as soon as a read fails, the reading is older than [`MAX_GAP`],
    /// or the calibration does not fit. The last value is never held, so the
    /// caller decides what a missing driver means.
    pub fn latest(&self) -> Option<Controls> {
        let shared = lock(&self.0);
        if shared.read_at?.elapsed() > MAX_GAP {
            return None;
        }
        let calibration = shared.calibration.as_ref()?;
        shared.status.ready(Some(calibration)).ok()?;
        calibration.apply(shared.status.raw.as_ref()?)
    }
}

enum Command {
    Search,
    Open(DeviceInfo),
    Close,
}

pub struct Monitor {
    state: State,
    backend: Option<Box<dyn Backend>>,
    commands: Option<Sender<Command>>,
}
impl Monitor {
    /// Starts nothing. The thread is created by the first search.
    pub fn new(backend: Box<dyn Backend>) -> Self {
        Self {
            state: State::default(),
            backend: Some(backend),
            commands: None,
        }
    }

    pub fn status(&self) -> Status {
        let shared = lock(&self.state);
        let mut status = shared.status.clone();
        // A blocked driver call must not leave an old reading on screen.
        if shared.read_at.is_none_or(|t| t.elapsed() > MAX_GAP) {
            status.raw = None;
        }
        status
    }
    pub fn live(&self) -> LiveInput {
        LiveInput(self.state.clone())
    }
    pub fn set_calibration(&self, calibration: Option<Calibration>) {
        lock(&self.state).calibration = calibration;
    }
    /// The last finished recording, once.
    pub fn take_recording(&self) -> Option<Recording> {
        let mut shared = lock(&self.state);
        shared.expire();
        shared.finished.take()
    }

    pub fn search(&mut self) {
        if let Some(backend) = self.backend.take() {
            let (send, receive) = channel();
            let state = self.state.clone();
            let spawned = std::thread::Builder::new()
                .name("vms-wheel".into())
                .spawn(move || Worker::new(backend, state).run(&receive));
            if spawned.is_ok() {
                self.commands = Some(send);
            }
        }
        lock(&self.state).status.phase = Phase::Searching;
        self.send(Command::Search);
    }
    pub fn open(&self, device: DeviceInfo) {
        self.send(Command::Open(device));
    }
    pub fn close(&self) {
        self.send(Command::Close);
    }
    /// Ignored unless [`Status::ready`] accepts the current calibration,
    /// which stays fixed for the whole recording.
    pub fn start_recording(&self) -> bool {
        let mut shared = lock(&self.state);
        let Some(calibration) = shared.calibration else {
            return false;
        };
        if shared.take.is_some()
            || shared.finished.is_some()
            || shared.read_at.is_none_or(|t| t.elapsed() > MAX_GAP)
            || shared.status.ready(Some(&calibration)).is_err()
        {
            return false;
        }
        // The screen already shows this fresh sample. Use it at the instant
        // recording starts, even if the pedal changes before the next poll.
        let Some(c) = shared
            .status
            .raw
            .as_ref()
            .and_then(|r| calibration.apply(r))
        else {
            return false;
        };
        shared.take = Some(Take {
            calibration,
            start: Instant::now(),
            samples: vec![Sample {
                time_s: 0.,
                steering: c.steering,
                throttle: c.throttle,
                brake: c.brake,
            }],
        });
        shared.status.recording_s = Some(0.);
        true
    }

    pub fn is_recording(&self) -> bool {
        lock(&self.state).take.is_some()
    }

    pub fn stop_recording(&self) {
        let mut shared = lock(&self.state);
        shared.expire();
        shared.finish(End::Stopped);
    }

    fn send(&self, command: Command) {
        let sent = self.commands.as_ref().map(|c| c.send(command));
        if !matches!(sent, Some(Ok(()))) {
            lock(&self.state).status.phase = Phase::Failed;
        }
    }
}

struct Take {
    calibration: Calibration,
    start: Instant,
    samples: Vec<Sample>,
}
struct Opened {
    slot: u32,
    first: Option<Axes>,
    last_ok: Instant,
}
struct Worker {
    backend: Box<dyn Backend>,
    state: State,
    open: Option<Opened>,
}

impl Worker {
    fn new(backend: Box<dyn Backend>, state: State) -> Self {
        Self {
            backend,
            state,
            open: None,
        }
    }

    /// Ends when the `Monitor` is dropped.
    fn run(mut self, commands: &Receiver<Command>) {
        loop {
            let command = if self.open.is_some() {
                match commands.try_recv() {
                    Ok(c) => Some(c),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return,
                }
            } else {
                match commands.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                }
            };
            match command {
                Some(c) => self.handle(c),
                None => {
                    self.poll();
                    std::thread::sleep(POLL);
                }
            }
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Search => {
                self.release(End::Stopped);
                let devices = self.backend.scan();
                let mut shared = lock(&self.state);
                shared.status.devices = devices;
                shared.status.device = None;
                shared.status.phase = Phase::Listed;
            }
            Command::Open(device) => {
                self.release(End::Stopped);
                self.open = Some(Opened {
                    slot: device.slot,
                    first: None,
                    last_ok: Instant::now(),
                });
                let mut shared = lock(&self.state);
                shared.status.moved = [false; AXES];
                shared.status.device = Some(device);
                // Becomes `Open` with the first successful read.
                shared.status.phase = Phase::Searching;
            }
            Command::Close => {
                self.release(End::Stopped);
                let mut shared = lock(&self.state);
                shared.status.device = None;
                shared.status.phase = Phase::Idle;
            }
        }
    }

    fn poll(&mut self) {
        let Some(open) = &mut self.open else { return };
        let raw = self.backend.read(open.slot);
        let now = Instant::now();
        let gap = now - open.last_ok;
        let Some(raw) = raw else {
            lock(&self.state).status.raw = None;
            if gap > MAX_GAP {
                self.release(End::SignalLost);
                lock(&self.state).status.phase = Phase::Lost;
            }
            return;
        };
        open.last_ok = now;
        let first = *open.first.get_or_insert(raw);

        let mut shared = lock(&self.state);
        let mut end = None;
        if let Some(take) = &mut shared.take {
            if gap > MAX_GAP {
                end = Some(End::SignalLost);
            } else if let Some(c) = take.calibration.apply(&raw) {
                let time_s = now.saturating_duration_since(take.start).as_secs_f64();
                let time_s = time_s.min(MAX_RECORDING_S);
                if take.samples.last().is_none_or(|s| time_s > s.time_s) {
                    take.samples.push(Sample {
                        time_s,
                        steering: c.steering,
                        throttle: c.throttle,
                        brake: c.brake,
                    });
                }
                if time_s >= MAX_RECORDING_S {
                    end = Some(End::TimeLimit);
                }
            } else {
                end = Some(End::SignalLost);
            }
        }
        shared.read_at = Some(now);
        shared.status.recording_s = shared
            .take
            .as_ref()
            .map(|t| t.samples.last().map_or(0., |s| s.time_s));
        let status = &mut shared.status;
        status.phase = Phase::Open;
        status.raw = Some(raw);
        for i in 0..AXES {
            if let (Some(a), Some(b)) = (first[i], raw[i]) {
                status.moved[i] |= (a - b).abs() > AWAKE;
            }
        }
        if let Some(end) = end {
            shared.finish(end);
        }
    }

    fn release(&mut self, end: End) {
        self.open = None;
        let mut shared = lock(&self.state);
        shared.finish(end);
        shared.read_at = None;
        shared.status.raw = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Axis, Synthetic, calibration::tests::separate};

    fn wait(what: &str, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "timed out: {what}"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn opened() -> (Synthetic, Monitor) {
        let device = Synthetic::new([Some(0.4), Some(1.), Some(1.), None, None, None]);
        let mut monitor = Monitor::new(Box::new(device.clone()));
        monitor.set_calibration(Some(separate()));
        monitor.search();
        wait("search", || monitor.status().phase == Phase::Listed);
        monitor.open(monitor.status().devices.remove(0));
        wait("open", || monitor.status().raw.is_some());
        (device, monitor)
    }
    fn wake(device: &Synthetic, monitor: &Monitor) {
        for (axis, rest) in [(Axis::X, 0.4), (Axis::Y, 1.), (Axis::Z, 1.)] {
            device.set(axis, 0.5);
            wait("movement", || monitor.status().moved[axis as usize]);
            device.set(axis, rest);
        }
        let live = monitor.live();
        wait("rest", || live.latest() == Some(Controls::default()));
    }

    #[test]
    fn nothing_starts_before_a_search_and_an_empty_search_shows_no_device() {
        let device = Synthetic::new([None; AXES]);
        device.connect(false);
        let mut monitor = Monitor::new(Box::new(device));
        assert_eq!(monitor.status().phase, Phase::Idle);
        assert!(monitor.commands.is_none() && monitor.live().latest().is_none());
        monitor.search();
        wait("search", || monitor.status().phase == Phase::Listed);
        assert!(monitor.status().devices.is_empty() && monitor.status().device.is_none());
    }

    #[test]
    fn untouched_axes_give_no_controls_and_cannot_be_recorded() {
        let (device, monitor) = opened();
        assert!(monitor.live().latest().is_none());
        monitor.start_recording();
        wake(&device, &monitor);
        assert_eq!(monitor.status().recording_s, None);
        assert_eq!(monitor.take_recording(), None);
    }

    #[test]
    fn records_from_zero_in_order_after_an_explicit_start() {
        let (device, monitor) = opened();
        wake(&device, &monitor);
        assert_eq!(monitor.take_recording(), None);
        monitor.start_recording();
        wait("first sample", || monitor.status().recording_s > Some(0.));
        device.set(Axis::X, 0.);
        device.set(Axis::Y, 0.);
        let live = monitor.live();
        wait("full left", || {
            live.latest()
                .is_some_and(|c| c.steering == 1. && c.throttle == 1.)
        });
        monitor.stop_recording();
        let mut taken = None;
        wait("recording", || {
            taken = monitor.take_recording();
            taken.is_some()
        });
        let r = taken.unwrap();
        assert_eq!((r.end, r.synthetic), (End::Stopped, true));
        assert_eq!(r.samples[0].time_s, 0.);
        assert!(r.samples.windows(2).all(|w| w[1].time_s > w[0].time_s));
        assert_eq!(r.samples.last().unwrap().steering, 1.);
        assert_eq!(monitor.take_recording(), None);
        assert_eq!(monitor.status().phase, Phase::Open);
    }

    #[test]
    fn unplugging_drops_live_input_and_ends_the_recording() {
        let (device, monitor) = opened();
        wake(&device, &monitor);
        monitor.start_recording();
        wait("sample", || monitor.status().recording_s > Some(0.));
        device.connect(false);
        wait("loss", || monitor.status().phase == Phase::Lost);
        assert!(monitor.live().latest().is_none() && monitor.status().raw.is_none());
        assert_eq!(monitor.take_recording().unwrap().end, End::SignalLost);
        // Coming back does not resume by itself.
        device.connect(true);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(monitor.status().phase, Phase::Lost);
    }

    struct Stuck(Synthetic, Arc<Mutex<()>>);
    impl Backend for Stuck {
        fn scan(&mut self) -> Vec<DeviceInfo> {
            self.0.scan()
        }
        fn read(&mut self, slot: u32) -> Option<Axes> {
            let _wait = self.1.lock().unwrap();
            self.0.read(slot)
        }
    }

    #[test]
    fn a_blocked_driver_neither_blocks_the_caller_nor_keeps_old_values() {
        let gate = Arc::new(Mutex::new(()));
        let device = Synthetic::new([Some(0.4), Some(1.), Some(1.), None, None, None]);
        let mut monitor = Monitor::new(Box::new(Stuck(device.clone(), gate.clone())));
        monitor.set_calibration(Some(separate()));
        monitor.search();
        wait("search", || monitor.status().phase == Phase::Listed);
        monitor.open(monitor.status().devices.remove(0));
        wait("open", || monitor.status().raw.is_some());
        wake(&device, &monitor);
        monitor.start_recording();
        wait("sample", || monitor.status().recording_s > Some(0.));
        let blocked = gate.lock().unwrap();
        std::thread::sleep(MAX_GAP * 2);
        let start = Instant::now();
        assert!(monitor.status().raw.is_none() && monitor.live().latest().is_none());
        assert!(start.elapsed() < Duration::from_millis(50));
        // Recover before unblocking the backend, as the GUI does at shutdown.
        assert!(monitor.is_recording());
        let recording = monitor.take_recording().expect("stalled capture");
        assert_eq!(recording.end, End::SignalLost);
        assert!(!monitor.is_recording());
        drop(blocked);
        assert_eq!(monitor.take_recording(), None);
    }

    #[test]
    fn stop_is_synchronous_and_does_not_replace_a_pending_capture() {
        let (device, monitor) = opened();
        wake(&device, &monitor);
        assert!(monitor.start_recording());
        wait("two samples", || {
            monitor.status().recording_s.is_some_and(|s| s > 0.)
        });
        monitor.stop_recording();
        assert!(!monitor.start_recording());
        let mut taken = None;
        wait("recording", || {
            taken = monitor.take_recording();
            taken.is_some()
        });
        assert_eq!(taken.unwrap().end, End::Stopped);
        assert!(monitor.start_recording());
    }

    #[test]
    fn playback_interpolates_inside_the_recording_only() {
        let sample = |time_s, steering| Sample {
            time_s,
            steering,
            throttle: 0.,
            brake: 1.,
        };
        let r = Recording {
            samples: vec![sample(0., 0.), sample(0.5, 1.)],
            end: End::Stopped,
            synthetic: true,
        };
        assert_eq!(r.at(0.).unwrap().steering, 0.);
        assert_eq!(r.at(0.25).unwrap().steering, 0.5);
        assert_eq!(r.at(0.5).unwrap().brake, 1.);
        assert!(r.at(-0.1).is_none() && r.at(0.6).is_none() && r.at(f64::NAN).is_none());
    }
}

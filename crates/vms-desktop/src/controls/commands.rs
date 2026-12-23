//! Steering, drive and brake inputs. The first view speaks of strength and
//! direction. Angles, torques, times and grip appear only in the details.
//!
//! Strengths are relative to the commands of the untouched test, so "보통" is
//! what the test recommends for this vehicle and speed. Drawing never edits:
//! values change only on a click or a drag.
use super::*;
use vms_vehicle::{
    Controls, GRAVITY, Params,
    wave::{GripChange, Program, Wave},
};

/// Strong over normal; weak is half of normal.
const STRONG: f64 = 1.5;
const GRAPH_H: f32 = 84.;
const TILE_H: f32 = 58.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Steer,
    Drive,
    Brake,
}
const KINDS: [Kind; 3] = [Kind::Steer, Kind::Drive, Kind::Brake];

impl Kind {
    fn title(self) -> &'static str {
        match self {
            Self::Steer => "핸들 조작",
            Self::Drive => "가속",
            Self::Brake => "제동",
        }
    }
    fn color(self) -> Color32 {
        match self {
            Self::Steer => MINT,
            Self::Drive => BLUE,
            Self::Brake => BAD,
        }
    }
    fn levels(self) -> [(Option<u8>, &'static str); 4] {
        let [weak, strong] = match self {
            Self::Steer => ["작게", "크게"],
            _ => ["약하게", "강하게"],
        };
        [
            (Some(0), "안 함"),
            (Some(1), weak),
            (Some(2), "보통"),
            (Some(3), strong),
        ]
    }
    fn wave(self, p: &mut Program) -> &mut Option<Wave> {
        match self {
            Self::Steer => &mut p.steer_wave,
            Self::Drive => &mut p.drive_wave,
            Self::Brake => &mut p.brake_wave,
        }
    }
    fn active(self, c: &Controls) -> bool {
        match self {
            Self::Steer => c.front_steer_deg != 0. || c.rear_steer_deg != 0.,
            Self::Drive => drive_of(c) != Drive::Torque([0.; 2]),
            Self::Brake => c.brake_nm != 0.,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drive {
    Pedal(f64),
    /// Front and rear torque per wheel.
    Torque([f64; 2]),
}

fn drive_of(c: &Controls) -> Drive {
    match c.program {
        Some(p) if p.pedal > 0. => Drive::Pedal(p.pedal),
        _ => Drive::Torque([c.front_drive_nm, c.rear_drive_nm]),
    }
}

/// The pedal and the direct torques exclude each other, so set them together.
fn set_drive(c: &mut Controls, drive: Drive) {
    let (pedal, [front, rear]) = match drive {
        Drive::Pedal(x) => (x, [0.; 2]),
        Drive::Torque(x) => (0., x),
    };
    c.front_drive_nm = front;
    c.rear_drive_nm = rear;
    edit(c, |p| p.pedal = pedal);
    if pedal > 0. {
        edit(c, |p| {
            if p.drive_wave.is_some_and(|w| !w.is_nonnegative()) {
                p.drive_wave = p.drive_wave.map(|w| convert(w, Form::Ramp, 0., true));
            }
        });
    }
}

/// Changes the program, but creates one only if something differs.
fn edit(c: &mut Controls, change: impl FnOnce(&mut Program)) {
    let mut p = c.program.unwrap_or_default();
    change(&mut p);
    if c.program.is_some() || p != Program::default() {
        c.program = Some(p);
    }
}

fn speed(c: &Case) -> f64 {
    c.input.speed_kmh / 3.6
}
fn mass(p: &Params) -> f64 {
    p.sprung_mass_kg + 4. * p.unsprung_mass_kg
}
/// Static load on one front and one rear wheel.
fn loads(p: &Params) -> [f64; 2] {
    [p.b_m, p.a_m]
        .map(|arm| GRAVITY * (0.5 * p.sprung_mass_kg * arm / (p.a_m + p.b_m) + p.unsprung_mass_kg))
}
/// Lowest longitudinal and lateral friction of the axles at any time.
fn friction(p: &Params, c: &Controls) -> [f64; 2] {
    let peak = p.tire.map_or([1.; 2], |t| {
        [t[0].peak_x.min(t[1].peak_x), t[0].peak_y.min(t[1].peak_y)]
    });
    let grip = c.program.map_or(1., |x| x.min_grip());
    peak.map(|x| x * p.mu * grip)
}
/// Steady steer angle per lateral acceleration of the linear single-track
/// model, rad per m/s², as in the test library.
fn steer_gain(p: &Params, speed: f64) -> f64 {
    let brush = [
        p.front_cornering_stiffness_per_load,
        p.rear_cornering_stiffness_per_load,
    ];
    let load = loads(p);
    let soft: [f64; 2] = std::array::from_fn(|i| {
        1. / p
            .tire
            .map_or(brush[i], |t| t[i].slip_stiffness_n(load[i])[1] / load[i])
    });
    let geometric = (p.a_m + p.b_m) / speed.max(1.).powi(2);
    (geometric + (soft[0] - soft[1]) / GRAVITY).max(0.5 * geometric)
}
fn lateral(p: &Params, speed: f64, c: &Controls) -> f64 {
    (c.front_steer_deg - c.rear_steer_deg).to_radians().abs() / steer_gain(p, speed)
}
fn deceleration(p: &Params, c: &Controls) -> f64 {
    let ratio = c.program.map_or(1., |x| x.rear_brake_ratio);
    2. * c.brake_nm * (1. + ratio) / (mass(p) * p.wheel_radius_m)
}
/// Torque of a front and a rear wheel at full wave and this speed.
fn axle_torque(p: &Params, speed: f64, drive: Drive) -> [f64; 2] {
    match (drive, p.design) {
        (Drive::Torque(x), _) => x,
        (Drive::Pedal(x), Some(design)) => {
            let spin = [speed / p.wheel_radius_m; 4];
            let torque = design.powertrain().wheel_torque_nm(x, spin);
            [torque[0], torque[2]]
        }
        (Drive::Pedal(_), None) => [0.; 2],
    }
}

/// Commands of the untouched test, or a mild default for an unused one.
struct Reference {
    steer: [f64; 2],
    drive: Drive,
    brake_nm: f64,
    rear_brake_ratio: f64,
    /// Factor from the reference to "보통", by [`Kind`]. Below one if the
    /// reference already is as strong as the road or the pedal allows.
    normal: [f64; 3],
    /// Commands that the untouched test has.
    used: [bool; 3],
}

impl Reference {
    fn new(case: &Case) -> Self {
        let (p, c, v) = (&case.params, &case.input.controls, speed(case));
        let [grip_x, grip_y] = friction(p, c).map(|x| x * GRAVITY);
        let force = mass(p) * p.wheel_radius_m;

        let steer = if Kind::Steer.active(c) {
            [c.front_steer_deg, c.rear_steer_deg]
        } else {
            let accel = 3_f64.min(0.6 * grip_y);
            [(steer_gain(p, v) * accel).to_degrees().min(12.), 0.]
        };
        let drive = if Kind::Drive.active(c) {
            drive_of(c)
        } else {
            let total = force * 2_f64.min(0.4 * grip_x);
            if p.design.is_some() {
                let [front, rear] = axle_torque(p, v, Drive::Pedal(1.));
                Drive::Pedal((0.5 * total / (front + rear).max(1.)).clamp(0.05, 1.))
            } else {
                Drive::Torque([0.5 * total, 0.])
            }
        };
        let (brake_nm, rear_brake_ratio) = if Kind::Brake.active(c) {
            (c.brake_nm, c.program.map_or(1., |x| x.rear_brake_ratio))
        } else {
            // Shared by the axle loads at this deceleration.
            let decel = 4_f64.min(0.6 * grip_x);
            let shift = decel * p.cg_height_m / GRAVITY;
            let ratio = ((p.a_m - shift) / (p.b_m + shift)).clamp(0.1, 1.);
            (force * decel / (2. * (1. + ratio)), ratio)
        };

        let mut full = Controls {
            front_steer_deg: steer[0],
            rear_steer_deg: steer[1],
            brake_nm,
            ..*c
        };
        edit(&mut full, |x| x.rear_brake_ratio = rear_brake_ratio);
        let at_limit = [
            STRONG * lateral(p, v, &full) > 0.9 * grip_y || STRONG * main_angle(steer) > 45.,
            match drive {
                Drive::Pedal(x) => STRONG * x > 1.,
                torque => slips(p, v, torque, STRONG, grip_x / GRAVITY),
            },
            STRONG * deceleration(p, &full) > grip_x,
        ];
        Self {
            steer,
            drive,
            brake_nm,
            rear_brake_ratio,
            normal: at_limit.map(|strong| if strong { 1. / STRONG } else { 1. }),
            used: KINDS.map(|kind| kind.active(c)),
        }
    }

    fn factor(&self, kind: Kind, level: u8) -> f64 {
        let x = self.normal[kind as usize] * [0., 0.5, 1., STRONG][usize::from(level)];
        // The recommended strength must come back bit for bit.
        if (x - 1.).abs() < 1e-9 { 1. } else { x }
    }

    /// Selected strength, or none for a value typed in the details.
    fn level(&self, kind: Kind, c: &Controls) -> Option<u8> {
        if !kind.active(c) {
            return Some(0);
        }
        let ratio = self.ratio(kind, c)?;
        (1..=3).find(|&i| (ratio / self.factor(kind, i) - 1.).abs() < 1e-6)
    }

    /// Strength over the reference; none if they are of different types.
    fn ratio(&self, kind: Kind, c: &Controls) -> Option<f64> {
        match kind {
            Kind::Steer => {
                Some(main_angle([c.front_steer_deg, c.rear_steer_deg]) / main_angle(self.steer))
            }
            Kind::Brake => Some(c.brake_nm / self.brake_nm),
            Kind::Drive => match (drive_of(c), self.drive) {
                (Drive::Pedal(x), Drive::Pedal(base)) => Some(x / base),
                (Drive::Torque(x), Drive::Torque(base)) => {
                    let i = usize::from(base[0] == 0.);
                    let ratio = x[i] / base[i];
                    ((x[1 - i] - ratio * base[1 - i]).abs() < 1e-6 * x[i].abs()).then_some(ratio)
                }
                _ => None,
            },
        }
    }

    fn set_level(&self, kind: Kind, level: u8, c: &mut Controls, duration_s: f64) {
        let was_active = kind.active(c);
        let factor = self.factor(kind, level);
        match kind {
            Kind::Steer => {
                let now = [c.front_steer_deg, c.rear_steer_deg];
                // Keep the direction and the share of the rear axle.
                let [front, rear] = if was_active {
                    let scale = factor * main_angle(self.steer) / main_angle(now);
                    now.map(|x| x * scale + 0.)
                } else {
                    self.steer.map(|x| x * factor)
                };
                let same = |x: f64, base: f64| (x - base).abs() <= 1e-9 * base.abs();
                let [front, rear] = if same(front, self.steer[0]) && same(rear, self.steer[1]) {
                    self.steer
                } else {
                    [front, rear]
                };
                c.front_steer_deg = front.clamp(-45., 45.);
                c.rear_steer_deg = rear.clamp(-45., 45.);
            }
            Kind::Drive => set_drive(
                c,
                match self.drive {
                    _ if level == 0 => Drive::Torque([0.; 2]),
                    Drive::Pedal(x) => Drive::Pedal((x * factor).min(1.)),
                    Drive::Torque(x) => Drive::Torque(x.map(|x| x * factor)),
                },
            ),
            Kind::Brake => {
                c.brake_nm = (self.brake_nm * factor).min(20_000.);
                if !was_active && level > 0 {
                    edit(c, |p| p.rear_brake_ratio = self.rear_brake_ratio);
                }
            }
        }
        // A command the test did not have gets its own time.
        if !was_active && level > 0 && !self.scheduled(kind, c) {
            edit(c, |p| {
                *kind.wave(p) = Some(Wave::Ramp {
                    start_s: tidy((0.2 * duration_s).min(1.)),
                    rise_s: 0.5,
                });
            });
        }
    }

    /// Whether the time of this command is already set, by the test, its own
    /// wave or the common ramp of an original case.
    fn scheduled(&self, kind: Kind, c: &Controls) -> bool {
        let own = kind.wave(&mut c.program.unwrap_or_default()).is_some();
        own || self.used[kind as usize] || c.start_s > 0.
    }
}

/// Front angle, or the rear one if only the rear wheels steer.
fn main_angle([front, rear]: [f64; 2]) -> f64 {
    if front != 0. { front.abs() } else { rear.abs() }
}
fn tidy(x: f64) -> f64 {
    (x * 100.).round() / 100.
}
/// Whether either driven axle asks for more than its static grip.
fn slips(p: &Params, speed: f64, drive: Drive, scale: f64, friction: f64) -> bool {
    let load = loads(p);
    let torque = axle_torque(p, speed, drive);
    (0..2).any(|i| scale * torque[i].abs() / p.wheel_radius_m > friction * load[i])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Form {
    Ramp,
    Pulse,
    Sine,
    Paired,
    Dwell,
    Chirp,
}
const FORMS: [Form; 6] = [
    Form::Ramp,
    Form::Pulse,
    Form::Sine,
    Form::Paired,
    Form::Dwell,
    Form::Chirp,
];

impl Form {
    fn of(w: &Wave) -> Self {
        match w {
            Wave::Ramp { .. } => Self::Ramp,
            Wave::Pulse { .. } => Self::Pulse,
            Wave::Sine { .. } => Self::Sine,
            Wave::PairedSine { .. } => Self::Paired,
            Wave::SineDwell { .. } => Self::Dwell,
            Wave::Chirp { .. } => Self::Chirp,
        }
    }
    fn name(self, kind: Kind) -> &'static str {
        match (self, kind) {
            (Self::Ramp, Kind::Steer) => "꺾고 유지",
            (Self::Pulse, Kind::Steer) => "잠깐 꺾기",
            (Self::Ramp, _) => "밟고 유지",
            (Self::Pulse, _) => "밟았다 떼기",
            (Self::Sine, Kind::Steer) => "좌우로 흔들기",
            (Self::Sine, _) => "부드럽게 한 번",
            (Self::Paired, _) => "갔다 돌아오기",
            (Self::Dwell, _) => "흔들다 멈춤",
            (Self::Chirp, _) => "점점 빠르게",
        }
    }
}

fn start_of(w: &Wave) -> f64 {
    w.packed()[1]
}

/// Another shape with the same start and, where both have one, frequency.
fn convert(from: Wave, to: Form, duration_s: f64, one_way: bool) -> Wave {
    let start_s = start_of(&from);
    let old_hz = match from {
        Wave::Sine { frequency_hz, .. }
        | Wave::PairedSine { frequency_hz, .. }
        | Wave::SineDwell { frequency_hz, .. } => Some(frequency_hz),
        _ => None,
    };
    match to {
        Form::Ramp => Wave::Ramp {
            start_s,
            rise_s: 0.5,
        },
        Form::Pulse => Wave::Pulse {
            start_s,
            rise_s: 0.3,
            hold_s: 1.,
            fall_s: 0.3,
        },
        Form::Sine => Wave::Sine {
            start_s,
            frequency_hz: old_hz.unwrap_or(0.4),
            cycles: if one_way { 0.5 } else { 1. },
        },
        Form::Paired => Wave::PairedSine {
            start_s,
            frequency_hz: old_hz.unwrap_or(0.4),
            gap_s: 1.,
        },
        Form::Dwell => Wave::SineDwell {
            start_s,
            frequency_hz: old_hz.unwrap_or(0.7),
            dwell_s: 0.5,
        },
        Form::Chirp => Wave::Chirp {
            start_s,
            from_hz: 0.2,
            to_hz: 2.,
            length_s: tidy((duration_s - start_s).clamp(2., 10.)),
            taper_s: 0.5,
        },
    }
}

/// Read-only surroundings of the edited commands.
struct Scope<'a> {
    case: &'a Case,
    initial: &'a Case,
    /// Replay position, s.
    now: f64,
}

impl Scope<'_> {
    fn duration(&self) -> f64 {
        (f64::from(self.case.duration_us) * 1e-6).max(1e-3)
    }
}

impl Workbench {
    pub(super) fn commands(&mut self, ui: &mut Ui) {
        let mut c = self.draft.input.controls;
        let scope = Scope {
            case: &self.draft,
            initial: &self.initial,
            now: self.time,
        };
        show(ui, &scope, &mut c, &mut self.studio.detail[2]);
        self.draft.input.controls = c;
    }
}

fn show(ui: &mut Ui, scope: &Scope, c: &mut Controls, open: &mut bool) {
    let reference = Reference::new(scope.initial);
    // The order follows the test, not the edits, so nothing jumps on a click.
    let original = &scope.initial.input.controls;
    let (used, extra): (Vec<_>, Vec<_>) = KINDS.into_iter().partition(|k| k.active(original));
    for &kind in &used {
        group(ui, kind.title());
        basic(ui, scope, &reference, kind, c);
        ui.add_space(8.);
    }
    if !extra.is_empty() {
        if used.is_empty() {
            message(
                ui,
                "이 시험은 핸들과 페달을 쓰지 않습니다. 원하는 동작을 더할 수 있습니다.",
            );
            ui.add_space(6.);
        } else {
            group(ui, "더할 수 있는 동작");
        }
        for &kind in &extra {
            ui.label(RichText::new(kind.title()).font(bold(13.)).color(SOFT));
            basic(ui, scope, &reference, kind, c);
            ui.add_space(6.);
        }
    }
    if c.program
        .is_some_and(|p| p.grip != [1.; 2] || p.grip_after.is_some())
    {
        group(ui, "바퀴 밑 노면");
        grip_view(ui, scope, c);
        message(ui, grip_words(c));
        ui.add_space(6.);
    }
    if *c != *original && action(ui, "commands-reset", "이 시험의 권장 동작으로", true) {
        *c = *original;
    }
    ui.add_space(4.);
    if details(ui, open) {
        // The reset button above appears with the first change.
        steady(ui, "commands", |ui| {
            for kind in used.into_iter().chain(extra) {
                match kind {
                    Kind::Steer => steer_details(ui, scope, c),
                    Kind::Drive => drive_details(ui, scope, c),
                    Kind::Brake => brake_details(ui, scope, c),
                }
            }
            grip_details(ui, scope, c);
        });
    }
}

fn basic(ui: &mut Ui, scope: &Scope, reference: &Reference, kind: Kind, c: &mut Controls) {
    let level = reference.level(kind, c);
    let mut pick = level;
    choice(
        ui,
        ["steer-level", "drive-level", "brake-level"][kind as usize],
        &kind.levels(),
        &mut pick,
    );
    if pick != level
        && let Some(level) = pick
    {
        reference.set_level(kind, level, c, scope.duration());
    }
    if !kind.active(c) {
        return;
    }
    if pick.is_none() {
        note(ui, "세부 설정에서 직접 정한 세기입니다.");
    }
    if kind == Kind::Steer {
        steer_basic(ui, reference, c);
    }
    let strongest = match kind {
        Kind::Steer => main_angle(reference.steer),
        Kind::Drive => match reference.drive {
            Drive::Pedal(x) => x,
            Drive::Torque(x) => x[0].abs().max(x[1].abs()),
        },
        Kind::Brake => reference.brake_nm,
    } * reference.factor(kind, 3);
    let amplitude = match kind {
        Kind::Steer => main_angle([c.front_steer_deg, c.rear_steer_deg]),
        Kind::Drive => match drive_of(c) {
            Drive::Pedal(x) => x,
            Drive::Torque(x) => x[0].abs().max(x[1].abs()),
        },
        Kind::Brake => c.brake_nm,
    };
    // Different units after a change of type in the details: full height.
    let comparable = reference.ratio(kind, c).is_some();
    let height = if comparable {
        (amplitude / strongest).clamp(0.15, 1.)
    } else {
        1.
    };
    graph(ui, scope, kind, c, height);
    let wave = c.waves()[kind as usize];
    message(ui, &words(scope, kind, c));
    let (start, end, duration) = (start_of(&wave), wave.settled_s(), scope.duration());
    if start >= duration {
        warn(
            ui,
            &format!(
                "{start:.1}초에 시작하지만 시험은 {duration:.1}초에 끝나 동작이 나타나지 않습니다."
            ),
        );
    } else if end > duration + 1e-9 {
        warn(
            ui,
            &format!(
                "동작은 {end:.1}초에 끝나지만 시험은 {duration:.1}초에 끝납니다. 시험 시간을 늘리세요."
            ),
        );
    }
}

fn warn(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(font(12.5)).color(BAD));
}

fn steer_basic(ui: &mut Ui, reference: &Reference, c: &mut Controls) {
    let angles = [c.front_steer_deg, c.rear_steer_deg];
    // Rear wheels that steer right turn the car left.
    let left = if angles[0] != 0. {
        angles[0] > 0.
    } else {
        angles[1] < 0.
    };
    let mut pick = left;
    choice(
        ui,
        "steer-side",
        &[(true, "왼쪽"), (false, "오른쪽")],
        &mut pick,
    );
    if pick != left {
        // Subtracting keeps an unused axle at plain zero.
        c.front_steer_deg = 0. - c.front_steer_deg;
        c.rear_steer_deg = 0. - c.rear_steer_deg;
    }
    let [front, rear] = [c.front_steer_deg, c.rear_steer_deg];
    let mode = (front != 0.).then_some({
        if rear == 0. {
            0_i8
        } else if (rear > 0.) == (front > 0.) {
            1
        } else {
            -1
        }
    });
    ui.add_space(2.);
    ui.label(RichText::new("뒷바퀴").font(font(12.5)).color(SOFT));
    let mut next = mode;
    choice(
        ui,
        "steer-rear",
        &[
            (Some(0), "고정"),
            (Some(1), "같은 쪽"),
            (Some(-1), "반대쪽"),
        ],
        &mut next,
    );
    if next != mode
        && let Some(mode) = next
    {
        // From rear-only steering, turn the same way with the front wheels.
        let front = if front != 0. { front } else { -rear };
        let [base_front, base_rear] = reference.steer;
        let base = if base_front == 0. {
            0.
        } else {
            base_rear / base_front
        };
        let sign = f64::from(mode);
        let share = if base * sign > 0. { base } else { 0.3 * sign };
        c.front_steer_deg = front;
        c.rear_steer_deg = if mode == 0 {
            0.
        } else {
            (share * front).clamp(-45., 45.)
        };
    }
    note(
        ui,
        match next {
            Some(1) => "빠른 속도에서 차체가 덜 돌며 옆으로 옮겨갑니다.",
            Some(-1) => "느린 속도에서 더 작은 원으로 돕니다.",
            Some(_) => "일반 승용차처럼 앞바퀴만 움직입니다.",
            None => "이 시험은 뒷바퀴만 움직입니다.",
        },
    );
}

/// What the strength means on the road, in everyday units.
fn words(scope: &Scope, kind: Kind, c: &Controls) -> String {
    let (p, v) = (&scope.case.params, speed(scope.case));
    let [grip_x, grip_y] = friction(p, c);
    match kind {
        Kind::Steer => {
            if v < 0.3 {
                return "서 있는 차는 핸들을 돌려도 방향이 바뀌지 않습니다.".into();
            }
            let share = lateral(p, v, c) / GRAVITY;
            if share > 0.9 * grip_y {
                "타이어가 버틸 수 있는 한계에 가까워 미끄러질 수 있습니다.".into()
            } else if share < 0.01 {
                "차가 거의 돌지 않는 세기입니다.".into()
            } else {
                format!(
                    "이대로 계속 돌면 몸무게의 약 {:.0}%만큼 옆으로 쏠립니다.",
                    100. * share
                )
            }
        }
        Kind::Drive => {
            let drive = drive_of(c);
            let source = match (drive, p.design) {
                (Drive::Pedal(x), Some(design)) => {
                    format!("{}, 페달 {:.0}%. ", source_name(design.power), 100. * x)
                }
                _ => "바퀴를 직접 돌리는 힘. ".into(),
            };
            let torque = axle_torque(p, v, drive);
            let accel = 2. * (torque[0] + torque[1]) / (mass(p) * p.wheel_radius_m);
            let effect = if slips(p, v, drive, 1., grip_x) {
                "바퀴가 헛돌 수 있습니다.".into()
            } else if accel < 0. {
                format!("1초마다 시속 약 {:.0} km씩 느려집니다.", -3.6 * accel)
            } else {
                format!(
                    "처음에는 1초마다 시속 약 {:.0} km씩 빨라집니다.",
                    3.6 * accel
                )
            };
            source + &effect
        }
        Kind::Brake => {
            let decel = deceleration(p, c);
            if v < 0.3 && !Kind::Drive.active(c) {
                "이미 서 있어 속도가 바뀌지 않습니다.".into()
            } else if decel > 0.95 * grip_x * GRAVITY {
                "타이어가 버틸 수 있는 한계에 가까워 바퀴가 잠길 수 있습니다.".into()
            } else {
                format!("1초마다 시속 약 {:.0} km씩 느려집니다.", 3.6 * decel)
            }
        }
    }
}

fn source_name(power: Power) -> &'static str {
    match power {
        Power::Gasoline => "가솔린 엔진",
        Power::Diesel => "디젤 엔진",
        Power::Electric => "전기 모터",
        Power::Hybrid => "하이브리드",
    }
}

/// Command over the test time. `height` is the strength in 0..=1.
fn graph(ui: &mut Ui, scope: &Scope, kind: Kind, c: &Controls, height: f64) {
    let r = ui
        .allocate_exact_size(vec2(ui.available_width(), GRAPH_H), Sense::hover())
        .0;
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter_at(r);
    p.rect_filled(r, 4., BG);
    let steer = kind == Kind::Steer;
    let left = if steer { 66. } else { 10. };
    let plot = Rect::from_min_max(
        r.left_top() + vec2(left, 9.),
        r.right_bottom() - vec2(10., 21.),
    );
    let sign = match kind {
        Kind::Steer if c.front_steer_deg != 0. => c.front_steer_deg.signum(),
        Kind::Steer => -c.rear_steer_deg.signum(),
        _ => 1.,
    };
    let wave = c.waves()[kind as usize];
    let two_way = steer || !wave.is_nonnegative();
    let (zero, reach) = if two_way {
        (plot.center().y, 0.5 * plot.height())
    } else {
        (plot.bottom(), plot.height())
    };
    line(
        &p,
        pos2(plot.left(), zero),
        pos2(plot.right(), zero),
        BORDER,
    );
    let duration = scope.duration();
    let x_at = |t: f64| plot.left() + plot.width() * (t / duration) as f32;
    let count = (plot.width() as usize).max(2);
    let points = (0..=count)
        .map(|i| {
            let t = duration * i as f64 / count as f64;
            let y = sign * height * wave.value(t);
            pos2(x_at(t), zero - reach * y as f32)
        })
        .collect();
    if (0.0..=duration).contains(&scope.now) {
        let x = x_at(scope.now);
        line(&p, pos2(x, plot.top()), pos2(x, plot.bottom()), DIM);
    }
    p.add(Shape::line(points, Stroke::new(2_f32, kind.color())));
    let y = r.bottom() - 10.;
    label(
        &p,
        pos2(plot.left(), y),
        Align2::LEFT_CENTER,
        "0초",
        font(11.5),
        DIM,
    );
    label(
        &p,
        pos2(plot.right(), y),
        Align2::RIGHT_CENTER,
        format!("{duration:.1}초"),
        font(11.5),
        DIM,
    );
    label(
        &p,
        pos2(plot.center().x, y),
        Align2::CENTER_CENTER,
        form_name(&wave, kind),
        font(11.5),
        SOFT,
    );
    if steer {
        let angles = [c.front_steer_deg, c.rear_steer_deg];
        car(&p, pos2(r.left() + 32., r.center().y), angles);
    }
}

/// Name of an actual wave: a single sine is one swerve, not a shake.
fn form_name(wave: &Wave, kind: Kind) -> &'static str {
    match wave {
        Wave::Sine { cycles, .. } if kind == Kind::Steer && *cycles == 1. => "좌우로 한 번",
        w => Form::of(w).name(kind),
    }
}

/// Top view, front up. The larger angle is always drawn as 28 degrees.
fn car(p: &Painter, center: Pos2, [front, rear]: [f64; 2]) {
    p.rect_stroke(
        Rect::from_center_size(center, vec2(22., 52.)),
        7.,
        Stroke::new(1.3_f32, SOFT),
        StrokeKind::Middle,
    );
    line(p, center + vec2(-7., -12.), center + vec2(7., -12.), SOFT);
    let largest = front.abs().max(rear.abs()).max(1e-9);
    for (y, angle) in [(-16., front), (16., rear)] {
        let a = (angle / largest * 28_f64.to_radians()) as f32;
        let half = vec2(-a.sin(), -a.cos()) * 6.5;
        for x in [-15., 15.] {
            let hub = center + vec2(x, y);
            let color = if angle == 0. { DIM } else { MINT };
            p.line_segment([hub - half, hub + half], Stroke::new(5_f32, color));
        }
    }
}

/// A number that is limited only when the user changes it.
#[allow(clippy::too_many_arguments)]
fn number(
    ui: &mut Ui,
    name: &str,
    value: &mut f64,
    scale: f64,
    [low, high]: [f64; 2],
    drag: f64,
    unit: &str,
    decimals: usize,
) -> bool {
    let mut shown = *value * scale;
    let changed = field(ui, name, &mut shown, drag, unit, decimals).changed();
    if changed && shown.is_finite() {
        *value = (shown / scale).clamp(low, high);
    }
    changed
}

fn wave_details(ui: &mut Ui, scope: &Scope, kind: Kind, c: &mut Controls) {
    let old = c.waves()[kind as usize];
    let mut w = old;
    let steer = kind == Kind::Steer;
    let current = Form::of(&w);
    let offered: Vec<_> = FORMS
        .into_iter()
        .filter(|&s| steer || matches!(s, Form::Ramp | Form::Pulse | Form::Sine) || s == current)
        .collect();
    for row in offered.chunks(2) {
        let r = ui.allocate_space(vec2(ui.available_width(), TILE_H)).1;
        let width = 0.5 * (r.width() - 6.);
        for (i, &shape) in row.iter().enumerate() {
            let cell = rect(r.left() + i as f32 * (width + 6.), r.top(), width, TILE_H);
            if tile(ui, kind, shape, cell, shape == current) && shape != current {
                w = convert(w, shape, scope.duration(), !steer);
            }
        }
    }
    const EDGE: [f64; 2] = [0.01, 1_000.];
    const HOLD: [f64; 2] = [0., 1_000.];
    const HZ: [f64; 2] = [0.01, 20.];
    let mut time = |name: &str, value: &mut f64, range| {
        number(ui, name, value, 1., range, 0.02, "초", 2);
    };
    let begin = "시작 시각";
    const START: [f64; 2] = [0., 100_000.];
    match &mut w {
        Wave::Ramp { start_s, rise_s } => {
            time(begin, start_s, START);
            time("걸리는 시간", rise_s, EDGE);
        }
        Wave::Pulse {
            start_s,
            rise_s,
            hold_s,
            fall_s,
        } => {
            time(begin, start_s, START);
            time("걸리는 시간", rise_s, EDGE);
            time("유지 시간", hold_s, HOLD);
            time("놓는 시간", fall_s, EDGE);
        }
        Wave::Sine {
            start_s,
            frequency_hz,
            cycles,
        } => {
            time(begin, start_s, START);
            if !steer && *cycles == 0.5 {
                let mut length = 0.5 / *frequency_hz;
                if number(
                    ui,
                    "전체 시간",
                    &mut length,
                    1.,
                    [0.025, 50.],
                    0.02,
                    "초",
                    2,
                ) {
                    *frequency_hz = (0.5 / length).clamp(HZ[0], HZ[1]);
                }
            } else {
                frequency(ui, "빠르기", frequency_hz);
                if number(ui, "반복 횟수", cycles, 1., [0.5, 1_000.], 0.05, "회", 1) {
                    *cycles = (2. * *cycles).round().max(1.) / 2.;
                }
                period(ui, *frequency_hz);
            }
        }
        Wave::PairedSine {
            start_s,
            frequency_hz,
            gap_s,
        } => {
            time(begin, start_s, START);
            time("사이 시간", gap_s, HOLD);
            frequency(ui, "빠르기", frequency_hz);
            period(ui, *frequency_hz);
        }
        Wave::SineDwell {
            start_s,
            frequency_hz,
            dwell_s,
        } => {
            time(begin, start_s, START);
            time("멈추는 시간", dwell_s, HOLD);
            frequency(ui, "빠르기", frequency_hz);
            period(ui, *frequency_hz);
        }
        Wave::Chirp {
            start_s,
            from_hz,
            to_hz,
            length_s,
            taper_s,
        } => {
            time(begin, start_s, START);
            time("전체 시간", length_s, [0.02, 1_000.]);
            time("서서히 구간", taper_s, EDGE);
            frequency(ui, "처음 빠르기", from_hz);
            frequency(ui, "끝 빠르기", to_hz);
        }
    }
    if w != old {
        if let Wave::Chirp {
            length_s, taper_s, ..
        } = &mut w
        {
            *taper_s = taper_s.min(0.5 * *length_s);
        }
        edit(c, |p| *kind.wave(p) = Some(w));
    }
}

fn frequency(ui: &mut Ui, name: &str, hz: &mut f64) {
    number(ui, name, hz, 1., [0.01, 20.], 0.01, "Hz", 2);
}
fn period(ui: &mut Ui, hz: f64) {
    note(ui, &format!("좌우로 한 번 오가는 데 {:.2}초", 1. / hz));
}

fn tile(ui: &mut Ui, kind: Kind, shape: Form, r: Rect, selected: bool) -> bool {
    let name = shape.name(kind);
    let hit = click(ui, ("wave-shape", kind, shape), r);
    hit.widget_info(|| {
        WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), selected, name)
    });
    follow(&hit);
    if !ui.is_rect_visible(r) {
        return hit.clicked();
    }
    let active = hit.hovered() || hit.has_focus();
    let p = ui.painter_at(r);
    p.rect_filled(r, 4., if selected { ACTIVE } else { RAISED });
    outline(&p, r, if selected || active { MINT } else { BORDER });
    let sample = match shape {
        Form::Chirp => Wave::Chirp {
            start_s: 0.,
            from_hz: 0.4,
            to_hz: 2.4,
            length_s: 3.,
            taper_s: 0.3,
        },
        Form::Sine if kind == Kind::Steer => Wave::Sine {
            start_s: 0.,
            frequency_hz: 1.,
            cycles: 2.,
        },
        _ => convert(
            Wave::Ramp {
                start_s: 0.,
                rise_s: 1.,
            },
            shape,
            4.,
            kind != Kind::Steer,
        ),
    };
    let end = if shape == Form::Ramp {
        1.5
    } else {
        sample.settled_s()
    };
    let plot = rect(r.left() + 14., r.top() + 8., r.width() - 28., 22.);
    let (zero, reach) = if kind == Kind::Steer {
        (plot.center().y, 0.5 * plot.height())
    } else {
        (plot.bottom(), plot.height())
    };
    line(
        &p,
        pos2(plot.left(), zero),
        pos2(plot.right(), zero),
        BORDER,
    );
    let points = (0..=60)
        .map(|i| {
            let u = i as f32 / 60.;
            // A short lead shows where the motion starts.
            let t = end * (f64::from(u) * 1.16 - 0.08);
            pos2(
                plot.left() + u * plot.width(),
                zero - reach * sample.value(t) as f32,
            )
        })
        .collect();
    let color = if selected { MINT } else { SOFT };
    p.add(Shape::line(points, Stroke::new(1.7_f32, color)));
    label(
        &p,
        pos2(r.center().x, r.bottom() - 13.),
        Align2::CENTER_CENTER,
        name,
        bold(11.5),
        color,
    );
    hit.clicked()
}

fn steer_details(ui: &mut Ui, scope: &Scope, c: &mut Controls) {
    group(ui, "핸들 조작의 각도와 시간");
    const ANGLE: [f64; 2] = [-45., 45.];
    number(
        ui,
        "앞바퀴 각도",
        &mut c.front_steer_deg,
        1.,
        ANGLE,
        0.05,
        "°",
        2,
    );
    number(
        ui,
        "뒷바퀴 각도",
        &mut c.rear_steer_deg,
        1.,
        ANGLE,
        0.05,
        "°",
        2,
    );
    note(
        ui,
        "핸들이 아니라 바퀴가 꺾인 각도입니다. 양수는 왼쪽입니다.",
    );
    wave_details(ui, scope, Kind::Steer, c);
}

fn drive_details(ui: &mut Ui, scope: &Scope, c: &mut Controls) {
    group(ui, "가속의 세기와 시간");
    let params = &scope.case.params;
    let v = speed(scope.case);
    // With both at zero the value does not tell the type. Remember the last
    // one, so that dragging a torque through zero does not swap the field.
    let memory = ui.id().with("drive-by-pedal");
    let pedal = match drive_of(c) {
        Drive::Pedal(_) => true,
        Drive::Torque([0., 0.]) => {
            params.design.is_some() && ui.data(|d| d.get_temp(memory)).unwrap_or(true)
        }
        Drive::Torque(_) => false,
    };
    let mut pick = pedal;
    if params.design.is_some() {
        choice(
            ui,
            "drive-type",
            &[(true, "가속 페달"), (false, "바퀴 토크")],
            &mut pick,
        );
        if pick != pedal {
            // Carry the present strength over to the other type.
            let old = drive_of(c);
            if old != Drive::Torque([0.; 2]) {
                let torque = axle_torque(params, v, old);
                set_drive(
                    c,
                    if pick {
                        let full = axle_torque(params, v, Drive::Pedal(1.));
                        let share = (torque[0] + torque[1]) / (full[0] + full[1]).max(1.);
                        Drive::Pedal(share.clamp(0.01, 1.))
                    } else {
                        Drive::Torque(torque.map(|x| x.round()))
                    },
                );
            }
        }
        ui.data_mut(|d| d.insert_temp(memory, pick));
    }
    if pick {
        let mut value = match drive_of(c) {
            Drive::Pedal(x) => x,
            Drive::Torque(_) => 0.,
        };
        if number(ui, "페달 밟기", &mut value, 100., [0., 1.], 0.5, "%", 1) {
            set_drive(c, Drive::Pedal(value));
        }
        note(
            ui,
            "동력 종류와 속도에 따라 바퀴에 전달되는 힘이 달라집니다.",
        );
    } else {
        let mut torque = [c.front_drive_nm, c.rear_drive_nm];
        const TORQUE: [f64; 2] = [-10_000., 10_000.];
        let front = number(ui, "앞바퀴 토크", &mut torque[0], 1., TORQUE, 5., "N m", 0);
        let rear = number(ui, "뒷바퀴 토크", &mut torque[1], 1., TORQUE, 5., "N m", 0);
        if front || rear {
            set_drive(c, Drive::Torque(torque));
        }
        note(
            ui,
            "바퀴 한 개에 거는 힘입니다. 속도가 올라가도 줄지 않습니다.",
        );
    }
    wave_details(ui, scope, Kind::Drive, c);
}

fn brake_details(ui: &mut Ui, scope: &Scope, c: &mut Controls) {
    group(ui, "제동의 세기와 시간");
    number(
        ui,
        "앞바퀴 제동",
        &mut c.brake_nm,
        1.,
        [0., 20_000.],
        5.,
        "N m",
        0,
    );
    let mut ratio = c.program.map_or(1., |p| p.rear_brake_ratio);
    if number(ui, "뒷바퀴 비율", &mut ratio, 100., [0., 1.], 0.5, "%", 0) {
        edit(c, |p| p.rear_brake_ratio = ratio);
    }
    pair(ui, "뒷바퀴 제동", &format!("{:.0} N m", c.brake_nm * ratio));
    note(
        ui,
        "바퀴 한 개에 거는 힘입니다. 뒷바퀴가 먼저 잠기면 차가 돌 수 있어 보통 앞을 더 세게 합니다.",
    );
    wave_details(ui, scope, Kind::Brake, c);
}

/// Grip of the left and right wheels over the test time. Brighter is better.
fn grip_view(ui: &mut Ui, scope: &Scope, c: &Controls) {
    let r = ui
        .allocate_exact_size(vec2(ui.available_width(), 68.), Sense::hover())
        .0;
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter_at(r);
    p.rect_filled(r, 4., BG);
    let program = c.program.unwrap_or_default();
    let duration = scope.duration();
    let bar = rect(r.left() + 58., 0., r.width() - 68., 16.);
    const CELLS: usize = 48;
    for (side, name) in ["왼쪽", "오른쪽"].into_iter().enumerate() {
        let y = r.top() + 8. + 22. * side as f32;
        label(
            &p,
            pos2(r.left() + 10., y + 8.),
            Align2::LEFT_CENTER,
            name,
            font(12.),
            SOFT,
        );
        for i in 0..CELLS {
            let t = duration * (i as f64 + 0.5) / CELLS as f64;
            let grip = program.grip_at(t)[side] as f32;
            let w = bar.width() / CELLS as f32;
            // Overlap a little so that no seams show.
            let cell = rect(bar.left() + i as f32 * w, y, w + 0.6, bar.height());
            let color = Color32::from(lerp(Rgba::from(BLUE)..=Rgba::from(MINT), grip))
                .gamma_multiply(0.25 + 0.6 * grip);
            box_fill(&p, cell.intersect(r.shrink(2.)), color);
        }
        let start = program.grip_at(0.)[side];
        let end = program.grip_at(duration)[side];
        let percent = |x: f64| format!("{:.0}%", 100. * x);
        let text = |x, align, value| {
            label(
                &p,
                pos2(x, y + 8.),
                align,
                percent(value),
                bold(11.5),
                WHITE,
            )
        };
        text(bar.left() + 5., Align2::LEFT_CENTER, start);
        if (end - start).abs() > 0.005 {
            text(bar.right() - 5., Align2::RIGHT_CENTER, end);
        }
    }
    let y = r.bottom() - 8.;
    label(
        &p,
        pos2(bar.left(), y),
        Align2::LEFT_CENTER,
        "0초",
        font(11.),
        DIM,
    );
    label(
        &p,
        pos2(bar.right(), y),
        Align2::RIGHT_CENTER,
        format!("{duration:.1}초"),
        font(11.),
        DIM,
    );
}

fn grip_words(c: &Controls) -> &'static str {
    let p = c.program.unwrap_or_default();
    if let Some(after) = p.grip_after {
        let sum = |x: [f64; 2]| x[0] + x[1];
        return if sum(after.grip) < sum(p.grip) {
            "달리는 도중 네 바퀴 밑이 함께 미끄러워집니다."
        } else {
            "달리는 도중 네 바퀴 밑의 접지력이 바뀝니다."
        };
    }
    match p.grip[0].total_cmp(&p.grip[1]) {
        std::cmp::Ordering::Less => "왼쪽 바퀴 밑이 더 미끄럽습니다.",
        std::cmp::Ordering::Greater => "오른쪽 바퀴 밑이 더 미끄럽습니다.",
        std::cmp::Ordering::Equal => "네 바퀴 밑이 모두 미끄럽습니다.",
    }
}

fn grip_details(ui: &mut Ui, scope: &Scope, c: &mut Controls) {
    group(ui, "좌우 노면의 접지력");
    let mut p = c.program.unwrap_or_default();
    // The model needs a friction of 0.05; stay clear of rounding.
    let low = (0.0501 / scope.case.params.mu).clamp(0.1, 1.);
    let sides = |ui: &mut Ui, grip: &mut [f64; 2], names: [&str; 2]| {
        for (value, name) in grip.iter_mut().zip(names) {
            number(ui, name, value, 100., [low, 1.], 0.5, "%", 0);
        }
    };
    sides(ui, &mut p.grip, ["왼쪽 바퀴", "오른쪽 바퀴"]);
    note(ui, "100%는 차량 제원의 마찰계수를 그대로 쓴다는 뜻입니다.");
    let changes = p.grip_after.is_some();
    let mut pick = changes;
    choice(
        ui,
        "grip-change",
        &[(false, "계속 같음"), (true, "도중에 바뀜")],
        &mut pick,
    );
    if pick != changes {
        p.grip_after = pick.then(|| GripChange {
            start_s: tidy(0.5 * scope.duration()),
            rise_s: 0.2,
            grip: [0.3_f64.max(low); 2],
        });
    }
    if let Some(after) = &mut p.grip_after {
        number(
            ui,
            "바뀌는 시각",
            &mut after.start_s,
            1.,
            [0., 100_000.],
            0.02,
            "초",
            2,
        );
        number(
            ui,
            "걸리는 시간",
            &mut after.rise_s,
            1.,
            [0.01, 1_000.],
            0.02,
            "초",
            2,
        );
        sides(ui, &mut after.grip, ["바뀐 왼쪽", "바뀐 오른쪽"]);
    }
    if p != c.program.unwrap_or_default() {
        c.program = Some(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vms_runner::full::scenarios;
    use vms_vehicle::Tire;

    const WIDTHS: [f32; 2] = [211., 266.];

    fn base(kind: VehicleKind) -> Case {
        Case {
            params: Design::standard(kind).params(),
            ..studio::base()
        }
    }
    fn test_case(id: &str) -> Case {
        let s = scenarios::find(id).unwrap();
        let mut c = base(VehicleKind::Sedan);
        c.input.speed_kmh = s.speed_kmh;
        c.duration_us = s.duration_us;
        scenarios::apply(s, &c).unwrap()
    }

    struct Page {
        ctx: Context,
        initial: Case,
        draft: Case,
        open: bool,
        width: f32,
    }
    impl Page {
        fn new(case: Case, open: bool, width: f32) -> Self {
            let ctx = Context::default();
            install(&ctx);
            let mut page = Self {
                ctx,
                initial: case.clone(),
                draft: case,
                open,
                width,
            };
            page.frame(vec![]);
            page
        }
        /// Texts with their bounds, after one frame.
        fn frame(&mut self, events: Vec<Event>) -> Vec<(String, Rect)> {
            let input = RawInput {
                screen_rect: Some(rect(0., 0., 400., 3_000.)),
                events,
                ..Default::default()
            };
            let mut c = self.draft.input.controls;
            let scope = Scope {
                case: &self.draft,
                initial: &self.initial,
                now: 0.5,
            };
            let open = &mut self.open;
            let width = self.width;
            let out = self.ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    // The panel already claims the window, so narrow a child instead.
                    let max = UiBuilder::new().max_rect(rect(0., 0., width, 3_000.));
                    ui.allocate_new_ui(max, |ui| show(ui, &scope, &mut c, open));
                });
            });
            self.draft.input.controls = c;
            out.shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
                    _ => None,
                })
                .collect()
        }
        /// Clicks the `nth` text that reads exactly `text`.
        fn click(&mut self, text: &str, nth: usize) {
            let texts = self.frame(vec![]);
            let found: Vec<_> = texts.iter().filter(|(t, _)| t == text).collect();
            assert!(found.len() > nth, "{text} is not on the page: {texts:?}");
            let pos = found[nth].1.center();
            for pressed in [true, false] {
                self.frame(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
        }
        fn controls(&self) -> Controls {
            self.draft.input.controls
        }
        fn valid(&self) {
            self.draft.validate().unwrap();
        }
    }

    #[test]
    fn drawing_never_edits_and_no_text_overflows_or_overlaps() {
        let mut wrong = std::collections::BTreeSet::new();
        for s in ALL {
            let case = test_case(s.id);
            for width in WIDTHS {
                for open in [false, true] {
                    let mut page = Page::new(case.clone(), open, width);
                    let texts = page.frame(vec![]);
                    assert_eq!(page.controls(), case.input.controls, "{}", s.id);
                    for (i, (text, r)) in texts.iter().enumerate() {
                        // Glyph meshes carry up to a pixel of smoothing around them.
                        if r.left() < -1. || r.right() > width + 1. {
                            let (l, r) = (r.left(), r.right());
                            wrong.insert(format!("{width}: {text} spans {l:.1} to {r:.1}"));
                        }
                        for (other, o) in &texts[..i] {
                            if r.shrink(1.).intersect(o.shrink(1.)).is_positive() {
                                wrong.insert(format!("{width}: {text} covers {other}"));
                            }
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn details_start_with_the_command_the_test_uses() {
        for (id, first) in [
            ("brake-straight", "제동의 세기와 시간"),
            ("lane-single", "핸들 조작의 각도와 시간"),
        ] {
            let texts = Page::new(test_case(id), true, WIDTHS[0]).frame(vec![]);
            let title = texts.iter().find(|(t, _)| t.ends_with("와 시간"));
            assert_eq!(title.map(|(t, _)| t.as_str()), Some(first), "{id}");
        }
    }

    #[test]
    fn opening_and_closing_the_details_keeps_every_bit() {
        for s in ALL {
            let mut page = Page::new(test_case(s.id), false, WIDTHS[1]);
            page.click("세부 설정", 0);
            assert!(page.open);
            page.click("세부 설정 접기", 0);
            assert!(!page.open);
            assert_eq!(page.controls(), page.initial.input.controls, "{}", s.id);
        }
    }

    #[test]
    fn every_test_starts_at_a_named_strength() {
        for s in ALL {
            for kind in VehicleKind::ALL {
                let mut c = base(kind);
                c.input.speed_kmh = s.speed_kmh;
                c.duration_us = s.duration_us;
                let case = scenarios::apply(s, &c).unwrap();
                let reference = Reference::new(&case);
                for command in KINDS {
                    let level = reference.level(command, &case.input.controls);
                    let used = command.active(&case.input.controls);
                    assert!(
                        if used {
                            matches!(level, Some(2 | 3))
                        } else {
                            level == Some(0)
                        },
                        "{} {kind:?} {command:?}: {level:?}",
                        s.id
                    );
                }
            }
        }
    }

    #[test]
    fn each_strength_is_valid_distinct_and_reversible() {
        // An original car without a powertrain and a vehicle of the catalog.
        let old = Case {
            params: Params::default(),
            ..studio::base()
        };
        for common in [old, base(VehicleKind::Pickup)] {
            for s in ALL {
                let mut c = common.clone();
                c.input.speed_kmh = s.speed_kmh;
                c.duration_us = s.duration_us;
                let case = scenarios::apply(s, &c).unwrap();
                let reference = Reference::new(&case);
                for kind in KINDS {
                    let start = reference.level(kind, &case.input.controls).unwrap();
                    let mut draft = case.clone();
                    for level in [1, 2, 3, 0, 3, 1, 2] {
                        let c = &mut draft.input.controls;
                        reference.set_level(kind, level, c, 6.);
                        assert_eq!(reference.level(kind, c), Some(level), "{} {kind:?}", s.id);
                        draft
                            .validate()
                            .unwrap_or_else(|e| panic!("{} {kind:?} {level}: {e}", s.id));
                    }
                    reference.set_level(kind, start, &mut draft.input.controls, 6.);
                    if start > 0 {
                        assert_eq!(draft.input.controls, case.input.controls, "{}", s.id);
                    }
                }
            }
        }
    }

    #[test]
    fn clicks_change_strength_direction_and_rear_wheels() {
        let mut page = Page::new(test_case("lane-single"), false, WIDTHS[0]);
        let normal = page.controls().front_steer_deg;
        page.click("크게", 0);
        close(page.controls().front_steer_deg, 1.5 * normal);
        page.click("오른쪽", 0);
        close(page.controls().front_steer_deg, -1.5 * normal);
        page.click("반대쪽", 0);
        let c = page.controls();
        assert!(c.front_steer_deg < 0. && c.rear_steer_deg > 0.);
        page.click("같은 쪽", 0);
        assert!(page.controls().rear_steer_deg < 0.);
        page.click("고정", 0);
        assert_eq!(page.controls().rear_steer_deg, 0.);
        page.valid();
        page.click("이 시험의 권장 동작으로", 0);
        assert_eq!(page.controls(), page.initial.input.controls);
    }

    #[test]
    fn rear_only_steering_can_move_to_the_front() {
        let mut page = Page::new(test_case("steer-rear"), false, WIDTHS[0]);
        let rear = page.controls().rear_steer_deg;
        assert!(rear < 0.);
        page.click("고정", 0);
        assert_eq!(page.controls().front_steer_deg, -rear);
        assert_eq!(page.controls().rear_steer_deg, 0.);
        page.valid();
    }

    #[test]
    fn a_new_command_gets_a_time_and_uses_the_pedal_when_it_can() {
        let mut page = Page::new(test_case("bump-both"), false, WIDTHS[0]);
        // Steering, drive and brake each have their own "안 함" and "보통".
        page.click("보통", 1);
        let c = page.controls();
        assert!(matches!(drive_of(&c), Drive::Pedal(x) if x > 0.));
        assert!(matches!(
            c.program.unwrap().drive_wave,
            Some(Wave::Ramp { start_s, .. }) if start_s > 0.
        ));
        page.valid();

        let mut case = page.initial.clone();
        case.params = Params::default();
        let mut page = Page::new(case, false, WIDTHS[0]);
        page.click("보통", 1);
        assert!(matches!(drive_of(&page.controls()), Drive::Torque([x, 0.]) if x > 0.));
        page.valid();
    }

    #[test]
    fn pedal_and_torque_never_coexist() {
        let mut page = Page::new(test_case("launch"), true, WIDTHS[0]);
        page.click("바퀴 토크", 0);
        let c = page.controls();
        assert_eq!(c.program.unwrap().pedal, 0.);
        assert!(c.front_drive_nm > 0.);
        page.valid();
        // A shape that pushes both ways is allowed for torques only.
        page.draft
            .input
            .controls
            .program
            .as_mut()
            .unwrap()
            .drive_wave = Some(Wave::Sine {
            start_s: 0.7,
            frequency_hz: 1.,
            cycles: 2.,
        });
        page.valid();
        page.click("가속 페달", 0);
        let c = page.controls();
        assert_eq!([c.front_drive_nm, c.rear_drive_nm], [0.; 2]);
        let p = c.program.unwrap();
        assert!(p.pedal > 0.);
        assert_eq!(start_of(&p.drive_wave.unwrap()), 0.7);
        page.valid();
    }

    #[test]
    fn every_shape_can_be_chosen_and_keeps_the_start() {
        for (id, kind) in [
            ("lane-single", Kind::Steer),
            ("launch", Kind::Drive),
            ("brake-hard", Kind::Brake),
        ] {
            for form in FORMS {
                if kind != Kind::Steer && !matches!(form, Form::Ramp | Form::Pulse | Form::Sine) {
                    continue;
                }
                let mut page = Page::new(test_case(id), true, WIDTHS[0]);
                let start = start_of(&page.controls().waves()[kind as usize]);
                // The graph above repeats the name of the present shape, and
                // drive and brake share names. The command in use comes first.
                let name = form.name(kind);
                let texts = page.frame(vec![]);
                let matches = texts.iter().filter(|(t, _)| t == name).count();
                let nth = if kind == Kind::Steer {
                    matches - 1
                } else {
                    matches - 2
                };
                page.click(name, nth);
                let wave = page.controls().waves()[kind as usize];
                assert_eq!(Form::of(&wave), form, "{id}");
                assert_eq!(start_of(&wave), start);
                page.valid();
            }
        }
    }

    #[test]
    fn grip_change_respects_the_friction_floor() {
        let mut case = test_case("brake-straight");
        case.params.mu = 0.1;
        case.params.tire = Some([Tire::default(); 2]);
        let mut page = Page::new(case, true, WIDTHS[0]);
        page.click("도중에 바뀜", 0);
        assert!(page.controls().program.unwrap().grip_after.is_some());
        page.valid();
        page.click("계속 같음", 0);
        assert!(page.controls().program.unwrap().grip_after.is_none());
    }

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9 * b.abs(), "{a} is not {b}");
    }
}

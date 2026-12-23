//! The shapes a command can take over time, by name.
use super::Kind;
use vms_vehicle::wave::Wave;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Form {
    Ramp,
    Pulse,
    Sine,
    Paired,
    Dwell,
    Chirp,
}

pub(super) const FORMS: [Form; 6] = [
    Form::Ramp,
    Form::Pulse,
    Form::Sine,
    Form::Paired,
    Form::Dwell,
    Form::Chirp,
];

impl Form {
    pub(super) fn of(w: &Wave) -> Self {
        match w {
            Wave::Ramp { .. } => Self::Ramp,
            Wave::Pulse { .. } => Self::Pulse,
            Wave::Sine { .. } => Self::Sine,
            Wave::PairedSine { .. } => Self::Paired,
            Wave::SineDwell { .. } => Self::Dwell,
            Wave::Chirp { .. } => Self::Chirp,
        }
    }
    pub(super) fn name(self, kind: Kind) -> &'static str {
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

pub(super) fn start_of(w: &Wave) -> f64 {
    w.packed()[1]
}

/// Another shape with the same start and, where both have one, frequency.
pub(super) fn convert(from: Wave, to: Form, duration_s: f64, one_way: bool) -> Wave {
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

/// Name of an actual wave: a single sine is one swerve, not a shake.
pub(super) fn form_name(wave: &Wave, kind: Kind) -> &'static str {
    match wave {
        Wave::Sine { cycles, .. } if kind == Kind::Steer && *cycles == 1. => "좌우로 한 번",
        w => Form::of(w).name(kind),
    }
}

pub(super) fn tidy(x: f64) -> f64 {
    (x * 100.).round() / 100.
}

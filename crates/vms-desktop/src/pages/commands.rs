//! Steering, drive and brake inputs. The first view speaks of strength and
//! direction. Angles, torques, times and grip appear only in the details.
//!
//! Strengths are relative to the commands of the untouched test, so "보통" is
//! what the test recommends for this vehicle and speed. Drawing never edits:
//! values change only on a click or a drag.
use super::Section;
use crate::{
    app::Workbench,
    ui::{form::*, theme::*},
};
use eframe::egui::*;
use vms_runner::full::Case;
use vms_vehicle::{
    Controls,
    wave::{Program, Wave},
};

mod basic;
mod details;
mod graph;
mod strength;
#[cfg(test)]
mod tests;
mod wave_form;

use basic::basic;
use details::*;
use graph::{grip_view, grip_words};
use strength::{Drive, Reference, drive_of};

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
    pub(crate) fn commands(&mut self, ui: &mut Ui) {
        let mut c = self.draft.input.controls;
        let scope = Scope {
            case: &self.draft,
            initial: &self.initial,
            now: self.time,
        };
        show(
            ui,
            &scope,
            &mut c,
            &mut self.choices.open[Section::Controls],
        );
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

//! Steering wheel and pedal panel. It only shows the latest state copied from
//! the input thread, so a slow driver never holds up a frame.
use crate::ui::theme::*;
use eframe::egui::{self, *};
use std::time::Duration;
use vms_wheel::{
    Axes, Axis, Calibration, Controls, End, LiveInput, MAX_RECORDING_S, Monitor, Pedal, Pedals,
    Phase, Recording, Settings, Shape, Status, Step, Wizard,
};

mod editor;
mod shelf;
pub use shelf::Shelf;
#[cfg(test)]
mod tests;

/// What the application has to act on after a frame.
#[derive(Debug)]
pub enum Event {
    /// `WheelPanel::settings` changed and should be saved.
    SettingsChanged,
    /// The user started and finished a recording. The flag is their choice to
    /// keep it on this computer, as shown when the recording started.
    Recorded(Recording, bool),
}

enum Mode {
    Normal,
    Wizard(Box<Wizard>, Option<&'static str>),
    Edit(Calibration),
}

pub struct WheelPanel {
    settings: Settings,
    monitor: Monitor,
    mode: Mode,
    last: Option<(f64, End)>,
    keep: bool,
}

impl WheelPanel {
    /// Opens no device and starts no thread.
    pub fn new(settings: Settings) -> Self {
        Self::with_monitor(settings, Monitor::new(vms_wheel::system_backend()))
    }
    fn with_monitor(settings: Settings, monitor: Monitor) -> Self {
        monitor.set_calibration(settings.calibration);
        Self {
            settings,
            monitor,
            mode: Mode::Normal,
            last: None,
            keep: false,
        }
    }
    pub fn settings(&self) -> &Settings {
        &self.settings
    }
    /// Latest controls for a live simulation on another thread.
    #[allow(dead_code)]
    pub fn live(&self) -> LiveInput {
        self.monitor.live()
    }

    /// Fits a column about 200 points wide. Call inside a vertical scroll area.
    /// `keep` is the option to save finished recordings; `None` hides it.
    pub fn show(&mut self, ui: &mut Ui, keep: Option<&mut bool>) -> Option<Event> {
        let status = self.monitor.status();
        if matches!(status.phase, Phase::Searching | Phase::Open) {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        if status.phase != Phase::Open {
            self.mode = Mode::Normal;
        }
        let mut changed = false;
        ui.push_id("wheel", |ui| {
            self.device(ui, &status);
            if status.phase == Phase::Open {
                heading(ui, "축 확인");
                axes(ui, &status);
                heading(ui, "보정");
                changed = self.calibration(ui, &status);
                heading(ui, "기록");
                self.recording(ui, &status, keep);
            }
            if let Some((seconds, end)) = self.last {
                note(ui, &format!("마지막 기록: {seconds:.1}초"), SOFT);
                match end {
                    End::Stopped => {}
                    End::SignalLost => note(ui, "신호가 끊겨 그 시점에서 기록을 끝냈습니다.", BAD),
                    End::TimeLimit => note(
                        ui,
                        &format!("최대 길이 {MAX_RECORDING_S:.0}초에 도달해 기록을 끝냈습니다."),
                        SOFT,
                    ),
                }
            }
        });
        if changed {
            // A recording that ended in this frame is handed over in the next.
            return Some(Event::SettingsChanged);
        }
        self.completed()
    }

    /// Drain independently of which inspector is visible. Stopping here only
    /// locks the last published samples, never the platform device.
    pub fn poll(&mut self, ctx: &Context) -> Option<Event> {
        if self.monitor.is_recording() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        self.completed()
    }

    pub fn finish(&mut self) -> Option<Event> {
        self.monitor.stop_recording();
        self.completed()
    }

    fn completed(&mut self) -> Option<Event> {
        let recording = self.monitor.take_recording()?;
        self.last = Some((recording.duration_s(), recording.end));
        Some(Event::Recorded(recording, self.keep))
    }

    fn device(&mut self, ui: &mut Ui, status: &Status) {
        let name = status.device.as_ref().map(|d| d.label());
        match (status.phase, name) {
            (Phase::Idle, _) => note(ui, "USB 핸들을 연결한 뒤 장치를 찾으세요.", SOFT),
            (Phase::Searching, _) => note(ui, "장치를 확인하고 있습니다.", SOFT),
            (Phase::Listed, _) if status.devices.is_empty() => {
                note(ui, "응답하는 장치가 없습니다.", BAD);
                note(
                    ui,
                    "USB 연결과 전원을 확인하세요. 앱을 켠 뒤 연결한 장치가 보이지 않으면 앱을 다시 실행하세요.",
                    SOFT,
                );
            }
            (Phase::Listed, _) => note(ui, "사용할 장치를 선택하세요.", SOFT),
            (Phase::Open, Some(name)) => note(ui, &format!("신호 수신 중: {name}"), MINT),
            (Phase::Lost, Some(name)) => {
                note(ui, &format!("연결이 끊어졌습니다: {name}"), BAD);
                note(ui, "케이블을 확인하고 장치를 다시 찾으세요.", SOFT);
            }
            (Phase::Open | Phase::Lost, None) => {}
            (Phase::Failed, _) => note(
                ui,
                "입력 기능을 시작하지 못했습니다. 앱을 다시 실행하세요.",
                BAD,
            ),
        }
        match status.phase {
            Phase::Listed => {
                for device in &status.devices {
                    if wide(ui, &device.label(), true) {
                        self.monitor.open(device.clone());
                    }
                }
                if wide(ui, "다시 찾기", true) {
                    self.monitor.search();
                }
            }
            Phase::Open => {
                if wide(ui, "장치 사용 끝내기", status.recording_s.is_none()) {
                    self.monitor.close();
                }
            }
            Phase::Idle | Phase::Lost => {
                if wide(ui, "장치 찾기", true) {
                    self.monitor.search();
                }
            }
            Phase::Searching | Phase::Failed => {}
        }
    }

    /// Returns true when the saved calibration changed.
    fn calibration(&mut self, ui: &mut Ui, status: &Status) -> bool {
        let (Some(device), Some(raw)) = (&status.device, &status.raw) else {
            return false;
        };
        let idle = status.recording_s.is_none();
        let mut next = None;
        let mut save = None;
        match &mut self.mode {
            Mode::Normal => {
                match self.settings.calibration {
                    Some(c) => match c.check(device) {
                        Ok(()) => controls(ui, c.apply(raw)),
                        Err(reason) => note(ui, reason, BAD),
                    },
                    None => note(ui, "아직 보정하지 않았습니다.", SOFT),
                }
                if wide(ui, "안내에 따라 보정", idle) {
                    next = Some(Mode::Wizard(Box::new(Wizard::new(device.key)), None));
                }
                if wide(ui, "직접 설정", idle) {
                    let current = self.settings.calibration.filter(|c| c.device == device.key);
                    next = current
                        .or_else(|| Calibration::draft(device))
                        .map(Mode::Edit);
                }
            }
            Mode::Wizard(wizard, error) => {
                wizard.observe(raw);
                let step = wizard.step();
                note(ui, &format!("{}/{}단계", step.number(), Step::COUNT), DIM);
                note(ui, step.instruction(), WHITE);
                if let Some(error) = error {
                    note(ui, error, BAD);
                }
                if wide(ui, "이 동작 완료", true) {
                    match wizard.confirm() {
                        Ok(None) => *error = None,
                        Ok(Some(c)) => match c.check(device) {
                            Ok(()) => save = Some(c),
                            Err(reason) => *error = Some(reason),
                        },
                        Err(reason) => *error = Some(reason),
                    }
                }
                if wide(ui, "처음부터", true) {
                    next = Some(Mode::Wizard(Box::new(Wizard::new(device.key)), None));
                }
                if wide(ui, "보정 취소", true) {
                    next = Some(Mode::Normal);
                }
            }
            Mode::Edit(draft) => {
                editor::show(ui, draft, device, raw);
                let check = draft.check(device);
                match check {
                    Ok(()) => controls(ui, draft.apply(raw)),
                    Err(reason) => note(ui, reason, BAD),
                }
                if wide(ui, "이 설정 사용", check.is_ok()) {
                    save = Some(*draft);
                }
                if wide(ui, "변경 취소", true) {
                    next = Some(Mode::Normal);
                }
            }
        }
        if let Some(calibration) = save {
            self.settings.calibration = Some(calibration);
            self.monitor.set_calibration(Some(calibration));
            self.mode = Mode::Normal;
            return true;
        }
        if let Some(next) = next {
            self.mode = next;
        }
        false
    }

    fn recording(&mut self, ui: &mut Ui, status: &Status, keep: Option<&mut bool>) {
        if let Some(seconds) = status.recording_s {
            note(
                ui,
                &format!("기록 중: {seconds:.1} / {MAX_RECORDING_S:.0}초"),
                MINT,
            );
            if self.keep {
                note(ui, "끝나면 이 PC에 보관합니다.", SOFT);
            }
            if wide(ui, "기록 끝내기", true) {
                self.monitor.stop_recording();
            }
            return;
        }
        let ready = match self.mode {
            Mode::Normal => status.ready(self.settings.calibration.as_ref()),
            _ => Err("보정을 마치면 기록할 수 있습니다."),
        };
        if let Err(reason) = ready {
            note(ui, reason, SOFT);
        }
        let mut chosen = false;
        if let Some(keep) = keep {
            ui.checkbox(keep, "기록을 이 PC에 보관");
            chosen = *keep;
            let text = if chosen {
                "기록이 끝나면 앱의 보관 폴더에 CSV 파일로 저장합니다."
            } else {
                "앱을 끄면 직접 저장한 기록만 남습니다."
            };
            note(ui, text, SOFT);
        }
        if wide(ui, "기록 시작", ready.is_ok()) && self.monitor.start_recording() {
            self.last = None;
            self.keep = chosen;
        }
    }
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(8.);
    ui.label(RichText::new(text).font(bold(14.)).color(WHITE));
}
fn note(ui: &mut Ui, text: &str, color: Color32) {
    ui.add(Label::new(RichText::new(text).font(font(12.)).color(color)).wrap());
}
/// A button across the column. Long device names wrap onto more lines.
fn wide(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    let button = Button::new(RichText::new(text).font(font(13.)))
        .wrap()
        .min_size(vec2(ui.available_width(), 28.));
    ui.add_enabled(enabled, button).clicked()
}

/// One labelled bar. `from` and `to` are shares of its width.
fn bar(ui: &mut Ui, name: &str, value: &str, from: f64, to: f64, color: Color32) {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 18.), Sense::hover());
    response
        .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, format!("{name} {value}")));
    let p = ui.painter();
    let track = Rect::from_min_max(
        pos2(r.left() + 54., r.center().y - 4.),
        pos2(r.right() - 44., r.center().y + 4.),
    );
    p.text(r.left_center(), Align2::LEFT_CENTER, name, font(12.), SOFT);
    p.text(
        r.right_center(),
        Align2::RIGHT_CENTER,
        value,
        mono(12.),
        WHITE,
    );
    p.rect_filled(track, 3., BG);
    let x = |v: f64| egui::lerp(track.x_range(), v.clamp(0., 1.) as f32);
    let (a, b) = (x(from.min(to)), x(from.max(to)));
    p.rect_filled(
        Rect::from_min_max(pos2(a - 1., track.top()), pos2(b + 1., track.bottom())),
        2.,
        color,
    );
}

fn axes(ui: &mut Ui, status: &Status) {
    let Some(raw) = &status.raw else {
        note(ui, "신호를 기다리고 있습니다.", BAD);
        return;
    };
    for axis in Axis::ALL {
        if let Some(v) = raw[axis as usize] {
            let moved = status.moved[axis as usize];
            let name = format!("{}축", axis.name());
            bar(
                ui,
                &name,
                &format!("{v:.2}"),
                0.,
                v,
                if moved { BLUE } else { DIM },
            );
        }
    }
}

fn controls(ui: &mut Ui, controls: Option<Controls>) {
    let Some(c) = controls else {
        note(ui, "선택한 축에서 값을 읽지 못했습니다.", BAD);
        return;
    };
    // Positive is left, so the bar grows to the left like the wheel turns.
    let side = match c.steering {
        v if v > 0. => "왼쪽",
        v if v < 0. => "오른쪽",
        _ => "핸들",
    };
    let turned = 0.5 - c.steering / 2.;
    bar(ui, side, &format!("{:+.2}", c.steering), 0.5, turned, MINT);
    bar(
        ui,
        "가속",
        &format!("{:.2}", c.throttle),
        0.,
        c.throttle,
        MINT,
    );
    bar(ui, "브레이크", &format!("{:.2}", c.brake), 0., c.brake, BAD);
}

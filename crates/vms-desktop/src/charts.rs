//! Linked native playback, wheel measurements and sorted batch results.
use crate::{
    app::{Section, Tab, Workbench, backend_name, phase_name},
    theme::*,
    work::Request,
};
use eframe::egui::*;
use vms_runner::full::Sample;
use vms_vehicle::idx;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    Vertical,
    Pitch,
    Roll,
    Heave,
    Longitudinal,
    Lateral,
    YawRate,
    Speed,
    LeftLoad,
    RightLoad,
    RearLeftLoad,
    RearRightLoad,
    MinimumLoad,
    FrontLoadDifference,
    FrontRoad,
    Compression,
    FrontSteer,
    RearSteer,
    FrontTorque,
    RearTorque,
    LongitudinalSlip,
    RightSlip,
    RearLeftSlip,
    RearRightSlip,
    SlipAngle,
    RearSlipAngle,
    BodyY,
    LeftLateralForce,
    LeftLongitudinalForce,
    RollRate,
    PitchRate,
    Heading,
}
impl Signal {
    /// Match the catalog's "what to watch" to the completed run. An explicit
    /// choice always wins and a custom case falls back to its actual inputs.
    pub fn for_scenario(case: &vms_runner::full::Case) -> Option<[Self; 2]> {
        use Signal::*;
        let rear = if case.input.controls.program.is_some_and(|p| p.pedal > 0.) {
            case.params
                .design
                .is_some_and(|d| d.driven == vms_vehicle::catalog::Driven::Rear)
        } else {
            case.input.controls.rear_drive_nm.abs() > case.input.controls.front_drive_nm.abs()
        };
        Some(match case.case_id.as_str() {
            "bump-both" => [Vertical, Pitch],
            "bump-left" | "bump-right" => [Roll, FrontLoadDifference],
            "pothole-left" | "washboard" => [LeftLoad, Vertical],
            "step-up" | "bump-series" | "wave-long" => [Heave, Vertical],
            "speed-hump" => [Pitch, Compression],
            "wave-roll" => [Roll, RollRate],
            "wave-pitch" => [Pitch, Heave],
            "road-sweep" | "bridge-joints" | "rough-paved" => [Vertical, FrontRoad],
            "rough-broken" => [RollRate, MinimumLoad],
            "bump-oblique" => [Roll, Pitch],
            "brake-straight" | "launch" => [Pitch, Speed],
            "cruise-flat" => [Longitudinal, Speed],
            "accel-full" => [if rear { RearTorque } else { FrontTorque }, Longitudinal],
            "pedal-tip" | "brake-release" => [Longitudinal, Pitch],
            "brake-hard" | "slippery-brake" | "brake-to-ice" => [LongitudinalSlip, Longitudinal],
            "accel-brake" => [LeftLoad, Speed],
            "lane-single" | "lane-in-phase" | "turn-corner" => [BodyY, Heading],
            "lane-double" => [BodyY, Roll],
            "sine-dwell" | "steer-sweep" | "steer-step" | "steer-pulse" => [FrontSteer, YawRate],
            "slalom" => [YawRate, Roll],
            "steer-four-wheel" | "steer-rear" | "circle-steady" | "turn-counter-phase" => {
                [Lateral, YawRate]
            }
            "circle-tighten" | "slippery-lane" => [SlipAngle, YawRate],
            "brake-in-turn" => [Longitudinal, YawRate],
            "turn-in-braking" | "turn-over-pothole" => [LeftLateralForce, YawRate],
            "power-in-turn" => [SlipAngle, RearSlipAngle],
            "lift-in-turn" => [YawRate, RearLeftLoad],
            "brake-over-bump" => [LeftLoad, LongitudinalSlip],
            "slippery-launch" => [if rear { RearLeftSlip } else { LongitudinalSlip }, Speed],
            "split-brake" => [Heading, YawRate],
            "split-launch" if rear => [RearLeftSlip, RearRightSlip],
            "split-launch" => [LongitudinalSlip, RightSlip],
            _ => return None,
        })
    }
    const ALL: [Self; 32] = [
        Self::Vertical,
        Self::Pitch,
        Self::Roll,
        Self::Heave,
        Self::Longitudinal,
        Self::Lateral,
        Self::YawRate,
        Self::Speed,
        Self::LeftLoad,
        Self::RightLoad,
        Self::RearLeftLoad,
        Self::RearRightLoad,
        Self::MinimumLoad,
        Self::FrontLoadDifference,
        Self::FrontRoad,
        Self::Compression,
        Self::FrontSteer,
        Self::RearSteer,
        Self::FrontTorque,
        Self::RearTorque,
        Self::LongitudinalSlip,
        Self::RightSlip,
        Self::RearLeftSlip,
        Self::RearRightSlip,
        Self::SlipAngle,
        Self::RearSlipAngle,
        Self::BodyY,
        Self::LeftLateralForce,
        Self::LeftLongitudinalForce,
        Self::RollRate,
        Self::PitchRate,
        Self::Heading,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Vertical => "차체 수직가속도",
            Self::Pitch => "피치각 (앞뒤 기울기)",
            Self::Roll => "롤각 (좌우 기울기)",
            Self::Heave => "히브 (상하 변위)",
            Self::Longitudinal => "종가속도 (앞뒤)",
            Self::Lateral => "횡가속도 (좌우)",
            Self::YawRate => "요 각속도 (회전)",
            Self::Speed => "주행 속도",
            Self::LeftLoad => "왼쪽 앞바퀴 하중",
            Self::RightLoad => "오른쪽 앞바퀴 하중",
            Self::RearLeftLoad => "왼쪽 뒷바퀴 하중",
            Self::RearRightLoad => "오른쪽 뒷바퀴 하중",
            Self::MinimumLoad => "네 바퀴 최소 하중",
            Self::FrontLoadDifference => "앞바퀴 좌우 하중차",
            Self::FrontRoad => "왼쪽 앞 노면",
            Self::Compression => "왼쪽 앞 현가 압축",
            Self::FrontSteer => "왼쪽 앞 조향각",
            Self::RearSteer => "왼쪽 뒤 조향각",
            Self::FrontTorque => "왼쪽 앞 순토크",
            Self::RearTorque => "왼쪽 뒤 순토크",
            Self::LongitudinalSlip => "왼쪽 앞 슬립률",
            Self::RightSlip => "오른쪽 앞 슬립률",
            Self::RearLeftSlip => "왼쪽 뒤 슬립률",
            Self::RearRightSlip => "오른쪽 뒤 슬립률",
            Self::SlipAngle => "왼쪽 앞 슬립각",
            Self::RearSlipAngle => "왼쪽 뒤 슬립각",
            Self::BodyY => "옆 위치 (전역 Y)",
            Self::LeftLateralForce => "왼쪽 앞 횡력",
            Self::LeftLongitudinalForce => "왼쪽 앞 종력",
            Self::RollRate => "롤 각속도",
            Self::PitchRate => "피치 각속도",
            Self::Heading => "요각 (주행 방향)",
        }
    }
    fn help(self) -> &'static str {
        match self {
            Self::Vertical => {
                "차체가 위아래로 가속하는 정도입니다. 요철을 넘는 동안의 충격을 봅니다."
            }
            Self::Pitch | Self::PitchRate => "차체 앞이 내려가고 뒤가 올라가는 방향이 양수입니다.",
            Self::Roll | Self::RollRate => {
                "차체 왼쪽이 올라가고 오른쪽이 내려가는 방향이 양수입니다."
            }
            Self::Heave => "평지에서 정지한 높이와 비교한 차체 무게중심의 상하 이동입니다.",
            Self::Longitudinal => "차량 앞쪽이 양수이고 제동 중에는 보통 음수입니다.",
            Self::Lateral => "차량 왼쪽으로 가속할 때 양수입니다.",
            Self::YawRate | Self::Heading => "차량 앞부분이 왼쪽으로 도는 방향이 양수입니다.",
            Self::Speed => "평면 속도의 크기입니다. 후진해도 양수로 표시합니다.",
            Self::MinimumLoad => {
                "매 순간 네 바퀴 중 가장 작은 수직하중입니다. 0이면 한 바퀴 이상이 노면을 누르지 못합니다."
            }
            Self::FrontLoadDifference => {
                "왼쪽 앞바퀴 하중에서 오른쪽 앞바퀴 하중을 뺀 값입니다. 왼쪽에 더 많이 실리면 양수입니다."
            }
            Self::LeftLoad | Self::RightLoad | Self::RearLeftLoad | Self::RearRightLoad => {
                "노면이 바퀴를 위로 미는 힘입니다. 0이면 수직하중이 없습니다."
            }
            Self::FrontRoad => "현재 앞 왼쪽 바퀴 아래의 노면 높이입니다.",
            Self::Compression => "정적 평형에서 현가장치가 더 눌리면 양수입니다.",
            Self::FrontSteer | Self::RearSteer => {
                "바퀴가 차체에 대해 실제로 향하는 각도입니다. 왼쪽이 양수입니다."
            }
            Self::FrontTorque | Self::RearTorque => {
                "구동 토크와 제동 토크를 합한 값입니다. 가속 페달을 놓으면 달라집니다."
            }
            Self::LongitudinalSlip | Self::RightSlip | Self::RearLeftSlip | Self::RearRightSlip => {
                "바퀴 둘레와 노면의 상대적인 속도 차이입니다. 구동할 때 양수, 제동할 때 음수입니다."
            }
            Self::SlipAngle | Self::RearSlipAngle => {
                "바퀴가 향하는 방향과 바퀴가 움직이는 방향 사이의 각도입니다. 왼쪽 횡력을 내는 쪽이 양수입니다."
            }
            Self::BodyY => "출발 지점의 왼쪽으로 얼마나 이동했는지 보여줍니다.",
            Self::LeftLateralForce => "바퀴를 기준으로 왼쪽으로 작용하는 타이어 힘이 양수입니다.",
            Self::LeftLongitudinalForce => {
                "바퀴를 기준으로 앞쪽으로 작용하는 타이어 힘이 양수입니다."
            }
        }
    }
    fn unit(self) -> &'static str {
        match self {
            Self::Vertical | Self::Longitudinal | Self::Lateral => "m/s²",
            Self::Pitch
            | Self::Roll
            | Self::FrontSteer
            | Self::RearSteer
            | Self::SlipAngle
            | Self::RearSlipAngle
            | Self::Heading => "°",
            Self::YawRate | Self::RollRate | Self::PitchRate => "°/s",
            Self::Speed => "km/h",
            Self::Heave | Self::FrontRoad | Self::Compression => "mm",
            Self::LeftLoad
            | Self::RightLoad
            | Self::RearLeftLoad
            | Self::RearRightLoad
            | Self::MinimumLoad
            | Self::FrontLoadDifference
            | Self::LeftLateralForce
            | Self::LeftLongitudinalForce => "N",
            Self::LongitudinalSlip | Self::RightSlip | Self::RearLeftSlip | Self::RearRightSlip => {
                "%"
            }
            Self::BodyY => "m",
            Self::FrontTorque | Self::RearTorque => "N·m",
        }
    }
    fn at(self, s: &Sample) -> f64 {
        let v = &s.state;
        match self {
            Self::Vertical => s.obs.body_az_mps2,
            Self::Pitch => v[idx::PITCH].to_degrees(),
            Self::Roll => v[idx::ROLL].to_degrees(),
            Self::Heave => v[idx::Z] * 1000.,
            Self::Longitudinal => s.obs.body_ax_mps2,
            Self::Lateral => s.obs.body_ay_mps2,
            Self::YawRate => v[idx::R].to_degrees(),
            Self::Speed => v[idx::VX].hypot(v[idx::VY]) * 3.6,
            Self::LeftLoad => s.obs.tire_fz_n[0],
            Self::RightLoad => s.obs.tire_fz_n[1],
            Self::RearLeftLoad => s.obs.tire_fz_n[2],
            Self::RearRightLoad => s.obs.tire_fz_n[3],
            Self::MinimumLoad => s.obs.tire_fz_n.into_iter().fold(f64::INFINITY, f64::min),
            Self::FrontLoadDifference => s.obs.tire_fz_n[0] - s.obs.tire_fz_n[1],
            Self::FrontRoad => s.obs.road_m[0] * 1000.,
            Self::Compression => s.obs.compression_m[0] * 1000.,
            Self::FrontSteer => s.obs.steer_rad[0].to_degrees(),
            Self::RearSteer => s.obs.steer_rad[2].to_degrees(),
            Self::FrontTorque => s.obs.wheel_torque_nm[0],
            Self::RearTorque => s.obs.wheel_torque_nm[2],
            Self::LongitudinalSlip => s.obs.slip_ratio[0] * 100.,
            Self::RightSlip => s.obs.slip_ratio[1] * 100.,
            Self::RearLeftSlip => s.obs.slip_ratio[2] * 100.,
            Self::RearRightSlip => s.obs.slip_ratio[3] * 100.,
            Self::SlipAngle => s.obs.slip_angle_rad[0].to_degrees(),
            Self::RearSlipAngle => s.obs.slip_angle_rad[2].to_degrees(),
            Self::BodyY => v[idx::Y],
            Self::LeftLateralForce => s.obs.tire_fy_n[0],
            Self::LeftLongitudinalForce => s.obs.tire_fx_n[0],
            Self::RollRate => v[idx::P].to_degrees(),
            Self::PitchRate => v[idx::Q].to_degrees(),
            Self::Heading => v[idx::YAW].to_degrees(),
        }
    }
}
pub fn value(v: f64) -> String {
    if v.abs() >= 1000. {
        format!("{v:.0}")
    } else if v.abs() >= 10. {
        format!("{v:.1}")
    } else if v.abs() < 0.0005 {
        "0.000".into()
    } else {
        format!("{v:.3}")
    }
}
pub fn bounds(values: &[f64]) -> (f64, f64) {
    let (mut lo, mut hi) = (0.0_f64, 0.0_f64);
    for &v in values {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    if hi - lo < 1e-7 {
        return (-1., 1.);
    }
    let step = 10f64.powf((hi - lo).log10().floor()) * 0.1;
    let margin = (hi - lo) * 0.075;
    (
        ((lo - margin) / step).floor() * step,
        ((hi + margin) / step).ceil() * step,
    )
}
/// Emit extrema in source order for each occupied pixel bucket. Uniform
/// decimation can miss a one-tick unloading event.
pub fn trace_points(data: &[f64], w: usize) -> Vec<usize> {
    if data.len() <= w * 2 {
        return (0..data.len()).collect();
    }
    let mut indices = vec![0];
    for x in 0..w {
        let a = x * data.len() / w;
        let b = (x + 1) * data.len() / w;
        let (mut lo, mut hi) = (a, a);
        for k in a + 1..b {
            if data[k] < data[lo] {
                lo = k;
            }
            if data[k] > data[hi] {
                hi = k;
            }
        }
        indices.push(lo.min(hi));
        if lo != hi {
            indices.push(lo.max(hi));
        }
    }
    indices.push(data.len() - 1);
    indices.dedup();
    indices
}
pub fn scrub(ui: &mut Ui, id: &str, r: Rect, t: &mut f64, duration: f64) -> bool {
    let response = ui
        .interact(r, ui.id().with(id), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Crosshair);
    if (response.clicked() || response.dragged())
        && let Some(v) = response.interact_pointer_pos()
    {
        *t = duration * f64::from(((v.x - r.left()) / r.width()).clamp(0., 1.));
        return true;
    }
    false
}
impl Workbench {
    pub fn transport(&mut self, ui: &mut Ui, r: Rect) {
        if !self.has_trace() {
            self.waiting_bar(ui, r);
            return;
        }
        let p = ui.painter_at(r);
        let (x, y) = (r.left(), r.center().y);
        let a = |dx: f32| rect(x + dx, y - 15., 29., 30.);
        if icon_button(ui, "rewind", a(10.), Icon::Back, "처음으로  Home", false).clicked() {
            self.playing = false;
            self.time = 0.;
        }
        if icon_button(
            ui,
            "toggle",
            a(42.),
            if self.playing {
                Icon::Pause
            } else {
                Icon::Play
            },
            "재생 / 일시정지  Space",
            self.playing,
        )
        .clicked()
        {
            self.toggle_play();
            ui.ctx().request_repaint();
        }
        if icon_button(ui, "next", a(75.), Icon::Next, "한 단계 앞으로  →", false).clicked()
        {
            self.advance(1);
        }
        let total = self.duration();
        label(
            &p,
            pos2(x + 113., y),
            Align2::LEFT_CENTER,
            format!("{:.3} s", self.run.samples[self.tick()].time_s),
            mono(13.),
            MINT,
        );
        let range = rect(x + 193., y - 12., r.width() - 384., 24.);
        if scrub(ui, "time", range, &mut self.time, total) {
            self.playing = false;
        }
        let pos = range.left() + (self.time / total) as f32 * range.width();
        p.rect_filled(rect(range.left(), y - 2., range.width(), 4.), 2., BORDER);
        p.rect_filled(rect(range.left(), y - 2., pos - range.left(), 4.), 2., MINT);
        p.circle_filled(pos2(pos, y), 5.7, MINT);
        label(
            &p,
            pos2(range.right() + 11., y),
            Align2::LEFT_CENTER,
            format!("{total:.3} s"),
            mono(12.),
            SOFT,
        );
        let speed = rect(r.right() - 101., y - 14., 53., 28.);
        if button(
            ui,
            "playback-speed",
            speed,
            &format!("{}×", self.rate),
            false,
            true,
        )
        .on_hover_text("재생 배속 변경")
        .clicked()
        {
            self.rate = if self.rate >= 2. {
                0.25
            } else {
                self.rate * 2.
            };
        }
        if icon_button(
            ui,
            "loop",
            rect(r.right() - 41., y - 15., 30., 30.),
            Icon::Repeat,
            "반복 재생",
            self.looping,
        )
        .clicked()
        {
            self.looping = !self.looping;
        }
        line(&p, r.left_bottom(), r.right_bottom(), BORDER);
    }
    pub fn analysis(&mut self, ui: &mut Ui, r: Rect) {
        let has_map = self.setup.lab.map.is_some();
        if self.tab == Tab::Map && !has_map {
            self.tab = Tab::Lab;
        }
        let p = ui.painter_at(r);
        let y = r.top() + 20.;
        let tabs = [
            (Tab::Signals, Icon::Chart, "신호"),
            (Tab::Wheels, Icon::Car, "바퀴 상태"),
            (Tab::Batch, Icon::Grid, "배치 결과"),
            (Tab::Compare, Icon::Repeat, "비교"),
            (Tab::Log, Icon::Terminal, "로그"),
            (Tab::Lab, Icon::Cpu, "실험"),
            (Tab::Map, Icon::Road, "지도"),
        ];
        let mut x = r.left() + 13.;
        for (i, (tab, ico, title)) in tabs.into_iter().enumerate() {
            if tab == Tab::Map && !has_map {
                continue;
            }
            let w = if r.width() < 637. {
                if matches!(tab, Tab::Wheels | Tab::Batch) {
                    96.
                } else {
                    66.
                }
            } else if matches!(tab, Tab::Wheels | Tab::Batch) {
                102.
            } else {
                74.
            };
            let hit = rect(x, r.top(), w, 40.);
            let response = click(ui, ("tab", i), hit);
            if response.clicked() {
                self.tab = tab;
                if tab == Tab::Batch {
                    self.section = Section::Batch;
                }
            }
            let selected = tab == self.tab;
            let c = if selected {
                MINT
            } else if response.hovered() {
                WHITE
            } else {
                DIM
            };
            icon(&p, pos2(x + 15., y), 15., c, ico);
            label(
                &p,
                pos2(x + 29., y),
                Align2::LEFT_CENTER,
                title,
                bold(13.),
                c,
            );
            if selected {
                p.rect_filled(rect(x + 4., r.top() + 38., w - 13., 2.), 0., MINT);
            }
            x += w;
        }
        if r.width() > 760. && r.right() - x > 186. {
            let info = if self.tab == Tab::Batch {
                "조건별 최대 상하가속도".into()
            } else {
                if self.has_trace() {
                    format!("{} / {} 단계", self.tick(), self.run.case.ticks())
                } else {
                    format!("{} 단계 예정", self.draft.ticks())
                }
            };
            label(
                &p,
                pos2(r.right() - 54., y),
                Align2::RIGHT_CENTER,
                info,
                font(12.5),
                DIM,
            );
        }
        if self.tab != Tab::Log
            && (self.has_trace() || self.tab == Tab::Batch)
            && !self.busy()
            && (self.tab != Tab::Batch || self.current_search().is_some())
            && icon_button(
                ui,
                "export",
                rect(r.right() - 43., y - 15., 30., 30.),
                Icon::Download,
                if self.tab == Tab::Batch {
                    "전체 배치 JSON 내보내기"
                } else {
                    "원본 CSV 내보내기"
                },
                false,
            )
            .clicked()
        {
            self.export();
        }
        line(
            &p,
            pos2(r.left(), r.top() + 40.),
            pos2(r.right(), r.top() + 40.),
            BORDER,
        );
        let body = rect(
            r.left() + 15.,
            r.top() + 48.,
            r.width() - 30.,
            r.height() - 56.,
        );
        if !self.has_trace()
            && !matches!(self.tab, Tab::Log | Tab::Batch)
            && (self.tab != Tab::Map || self.pose_pending)
        {
            self.preparation(ui, body);
            return;
        }
        match self.tab {
            Tab::Signals => self.graphs(ui, body),
            Tab::Wheels => self.wheels(&p, body),
            Tab::Batch => self.batch_table(ui, body),
            Tab::Compare => self.compare(ui, body),
            Tab::Lab => {
                if let Some(tick) = crate::lab_results::show(
                    ui,
                    body,
                    &self.run,
                    self.tick(),
                    self.rig.panel.selected,
                ) {
                    self.playing = false;
                    self.time =
                        (tick as f64 * self.run.case.step_us as f64 * 1e-6).min(self.duration());
                }
            }
            Tab::Map => {
                let tick = self.tick();
                let lab = self
                    .run
                    .experiment
                    .as_ref()
                    .map_or(&self.setup.lab, |e| &e.setup.lab);
                if let Some(at) = self.replay_map.show(ui, body, &self.run, lab, tick) {
                    self.playing = false;
                    self.time = self.run.samples[at].time_s;
                }
            }
            Tab::Log => {
                let mut list = ui.new_child(UiBuilder::new().id_salt("log").max_rect(body));
                list.set_clip_rect(body);
                ScrollArea::vertical().show(&mut list, |ui| {
                    ui.label(
                        RichText::new(format!("실행 폴더    {}", self.root.display())).color(DIM),
                    );
                    for item in &self.log {
                        ui.label(RichText::new(item).color(SOFT));
                    }
                });
            }
        }
    }
    /// The mesh supports a single bump only. Show the actual wheel inputs
    /// on a shared scale, including steering and rear-axle delay.
    pub fn road_graphs(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter_at(r);
        let area = r.shrink2(vec2(20., 12.));
        label(
            &p,
            area.left_top(),
            Align2::LEFT_TOP,
            "바퀴별 노면 높이 [mm]    /    시간 [s]",
            bold(14.),
            WHITE,
        );
        if !self.calculated() {
            label(
                &p,
                area.right_top(),
                Align2::RIGHT_TOP,
                "변경 전 계산 결과 표시 중",
                bold(13.),
                MINT,
            );
        }
        let chart = Rect::from_min_max(area.min + vec2(145., 32.), area.max - vec2(16., 22.));
        let total = self.duration();
        if scrub(ui, "road-graphs", chart, &mut self.time, total) {
            self.playing = false;
        }
        let idx = self.tick();
        let end = self.run.samples.len() - 1;
        let xpos = |i: usize| chart.left() + chart.width() * i as f32 / end as f32;
        for j in 0..=4 {
            let x = chart.left() + chart.width() * j as f32 / 4.;
            line(&p, pos2(x, chart.top()), pos2(x, chart.bottom()), BORDER);
            let digits = if total < 0.01 {
                7
            } else if total < 1. {
                4
            } else {
                2
            };
            label(
                &p,
                pos2(x, chart.bottom() + 13.),
                Align2::CENTER_CENTER,
                format!("{:.digits$}", total * j as f64 / 4.),
                mono(11.),
                DIM,
            );
        }
        let max_mm = self
            .run
            .samples
            .iter()
            .flat_map(|s| s.obs.road_m)
            .map(|v| v.abs() * 1000.)
            .fold(0., f64::max);
        let (lo, hi) = bounds(&[-max_mm, max_mm]);
        let height = chart.height() / 4.;
        let mut values = Vec::with_capacity(end + 1);
        for (i, name) in ["왼쪽 앞", "오른쪽 앞", "왼쪽 뒤", "오른쪽 뒤"]
            .into_iter()
            .enumerate()
        {
            let mid = chart.top() + (i as f32 + 0.5) * height;
            let ypos = |v: f64| mid - (v / (hi - lo)) as f32 * (height - 14.);
            let color = if i % 2 == 0 { MINT } else { BLUE };
            values.clear();
            values.extend(self.run.samples.iter().map(|s| 1000. * s.obs.road_m[i]));
            label(
                &p,
                pos2(area.left(), mid - 10.),
                Align2::LEFT_CENTER,
                name,
                bold(13.),
                WHITE,
            );
            label(
                &p,
                pos2(area.left(), mid + 10.),
                Align2::LEFT_CENTER,
                value(values[idx]),
                mono(13.),
                color,
            );
            for v in [lo, 0., hi] {
                let y = ypos(v);
                line(
                    &p,
                    pos2(chart.left(), y),
                    pos2(chart.right(), y),
                    if v == 0. { rgb(64, 83, 101) } else { BORDER },
                );
                label(
                    &p,
                    pos2(chart.left() - 6., y),
                    Align2::RIGHT_CENTER,
                    value(v),
                    mono(10.5),
                    DIM,
                );
            }
            let points = trace_points(&values, chart.width().ceil() as usize)
                .into_iter()
                .map(|j| pos2(xpos(j), ypos(values[j])))
                .collect();
            p.add(Shape::line(points, Stroke::new(1.8_f32, color)));
            p.circle_filled(pos2(xpos(idx), ypos(values[idx])), 3.3, color);
        }
        line(
            &p,
            pos2(xpos(idx), chart.top()),
            pos2(xpos(idx), chart.bottom()),
            WHITE,
        );
    }
    fn graphs(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter_at(r);
        let name_width = if r.width() < 700. { 144. } else { 168. };
        let chart = rect(
            r.left() + name_width + 35.,
            r.top() + 5.,
            r.width() - name_width - 54.,
            r.height() - 30.,
        );
        let total = self.duration();
        if scrub(ui, "graphs", chart, &mut self.time, total) {
            self.playing = false;
        }
        let n = if chart.width() > 520. { 6 } else { 4 };
        for j in 0..=n {
            let x = chart.left() + chart.width() * j as f32 / n as f32;
            line(&p, pos2(x, chart.top()), pos2(x, chart.bottom()), BORDER);
            let label_time = total * j as f64 / n as f64;
            let digits = if total < 1. { 3 } else { 2 };
            label(
                &p,
                pos2(x, chart.bottom() + 14.),
                Align2::CENTER_CENTER,
                format!("{label_time:.digits$}"),
                mono(11.),
                DIM,
            );
        }
        let idx = self.tick();
        let end = self.run.samples.len() - 1;
        let sample = &self.run.samples[idx];
        let cursor = chart.left() + idx as f32 / end as f32 * chart.width();
        let h = (chart.height() - 13.) * 0.5;
        for (row, recommended) in self.recommended_signals().into_iter().enumerate() {
            let a = rect(
                chart.left(),
                chart.top() + row as f32 * (h + 13.),
                chart.width(),
                h,
            );
            let color = if row == 0 { MINT } else { BLUE };
            let box_r = rect(r.left(), a.center().y - 28., name_width, 29.);
            let mut child =
                ui.new_child(UiBuilder::new().id_salt(("channel", row)).max_rect(box_r));
            let selected = &mut self.studio.channels[row];
            let signal = selected.unwrap_or(recommended);
            ComboBox::from_id_salt(("y-axis", row))
                .width(name_width - 3.)
                .selected_text(RichText::new(signal.name()).font(bold(12.5)))
                .show_ui(&mut child, |ui| {
                    ui.selectable_value(selected, None, "자동 (시험별 추천)")
                        .on_hover_text("현재 시험에 어울리는 신호를 표시합니다. 아래에서 직접 고른 신호는 시험을 바꿔도 유지됩니다.");
                    ui.separator();
                    for option in Signal::ALL {
                        ui.selectable_value(selected, Some(option), option.name())
                            .on_hover_text(option.help());
                    }
                })
                .response
                .on_hover_text(signal.help());
            let val = signal.at(sample);
            label(
                &p,
                pos2(r.left() + 6., a.center().y + 16.),
                Align2::LEFT_CENTER,
                format!("{}  {}", value(val), signal.unit()),
                mono(13.),
                color,
            );
            let values = self
                .run
                .samples
                .iter()
                .map(|s| signal.at(s))
                .collect::<Vec<_>>();
            let (lo, hi) = bounds(&values);
            let ypos = |v: f64| a.bottom() - ((v - lo) / (hi - lo)) as f32 * a.height();
            for v in [lo, 0., hi] {
                let y = ypos(v);
                line(
                    &p,
                    pos2(a.left(), y),
                    pos2(a.right(), y),
                    if v == 0. {
                        rgb(64, 83, 101)
                    } else {
                        rgb(34, 46, 60)
                    },
                );
                if v != 0. || (y > a.top() + 12. && y < a.bottom() - 12.) {
                    let ticks = if v == 0. {
                        "0".into()
                    } else if v.abs() > 100. {
                        format!("{v:.0}")
                    } else if v.abs() < 1. {
                        format!("{v:.2}")
                    } else {
                        format!("{v:.1}")
                    };
                    label(
                        &p,
                        pos2(a.left() - 7., y),
                        Align2::RIGHT_CENTER,
                        ticks,
                        mono(10.5),
                        DIM,
                    );
                }
            }
            let pts = trace_points(&values, a.width().ceil().max(1.) as usize)
                .into_iter()
                .map(|i| {
                    pos2(
                        a.left() + a.width() * i as f32 / end as f32,
                        ypos(values[i]),
                    )
                })
                .collect();
            p.add(Shape::line(pts, Stroke::new(1.9_f32, color)));
            p.circle_filled(pos2(cursor, ypos(val)), 3.3, color);
        }
        let mut y = chart.top();
        while y < chart.bottom() {
            line(
                &p,
                pos2(cursor, y),
                pos2(cursor, (y + 3.).min(chart.bottom())),
                WHITE,
            );
            y += 6.;
        }
        p.add(Shape::convex_polygon(
            vec![
                pos2(cursor - 4., chart.top()),
                pos2(cursor + 4., chart.top()),
                pos2(cursor, chart.top() + 5.),
            ],
            WHITE,
            Stroke::NONE,
        ));
    }
    fn wheels(&self, p: &Painter, r: Rect) {
        let s = &self.run.samples[self.tick()];
        let step = (r.height() / 6.).min(38.);
        let x = |j: usize| r.left() + r.width() * [0.012, 0.29, 0.46, 0.64, 0.81, 0.99][j];
        p.rect_filled(rect(r.left(), r.top(), r.width(), step), 4., RAISED);
        for (j, text) in [
            "바퀴",
            "하중 [N]",
            "압축 [mm]",
            "회전 [rad/s]",
            "조향각 [°]",
            "노면 [mm]",
        ]
        .into_iter()
        .enumerate()
        {
            label(
                p,
                pos2(x(j), r.top() + step * 0.5),
                if j == 0 {
                    Align2::LEFT_CENTER
                } else {
                    Align2::RIGHT_CENTER
                },
                text,
                bold(12.5),
                SOFT,
            );
        }
        for (i, name) in ["앞 왼쪽", "앞 오른쪽", "뒤 왼쪽", "뒤 오른쪽"]
            .into_iter()
            .enumerate()
        {
            let cy = r.top() + step * (i as f32 + 1.5);
            label(
                p,
                pos2(x(0), cy),
                Align2::LEFT_CENTER,
                name,
                font(13.),
                WHITE,
            );
            let o = &s.obs;
            for (j, v) in [
                o.tire_fz_n[i],
                o.compression_m[i] * 1000.,
                s.state[idx::SPIN + i],
                o.steer_rad[i].to_degrees(),
                o.road_m[i] * 1000.,
            ]
            .into_iter()
            .enumerate()
            {
                label(
                    p,
                    pos2(x(j + 1), cy),
                    Align2::RIGHT_CENTER,
                    format!("{v:.2}"),
                    mono(12.5),
                    if j == 0 && v <= 0. {
                        BAD
                    } else if j == 0 {
                        MINT
                    } else {
                        WHITE
                    },
                );
            }
            line(
                p,
                pos2(r.left(), cy + step * 0.5),
                pos2(r.right(), cy + step * 0.5),
                BORDER,
            );
        }
        label(
            p,
            pos2(x(0), r.top() + 5.5 * step),
            Align2::LEFT_CENTER,
            format!(
                "{:.3} s      총 수직하중  {:.1} N      접지 바퀴  {} / 4",
                s.time_s,
                s.obs.tire_fz_n.iter().sum::<f64>(),
                s.obs.tire_fz_n.iter().filter(|&&z| z > 0.).count()
            ),
            font(13.),
            SOFT,
        );
    }
    fn batch_table(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter_at(r);
        let ctx = ui.ctx().clone();
        if let Some(task) = &self.job
            && task.batch
        {
            let state = *task.progress.lock().unwrap();
            let ratio = state.done as f32 / state.total.max(1) as f32;
            label(
                &p,
                r.center() - vec2(0., 43.),
                Align2::CENTER_CENTER,
                format!("{}    {:.1}%", phase_name(state.phase), 100. * ratio),
                bold(16.),
                WHITE,
            );
            let bar = rect(
                r.left() + r.width() * 0.15,
                r.center().y - 14.,
                r.width() * 0.7,
                5.,
            );
            p.rect_filled(bar, 3., BORDER);
            p.rect_filled(
                rect(bar.left(), bar.top(), bar.width() * ratio, bar.height()),
                3.,
                MINT,
            );
            if button(
                ui,
                "cancel",
                rect(r.center().x - 56., r.center().y + 13., 112., 32.),
                "시험 취소",
                false,
                true,
            )
            .clicked()
            {
                task.stop();
            }
            return;
        }
        let Some(search) = self.current_search() else {
            let previous = self.results.is_some();
            let blocked = self.draft.method == "rk4";
            label(
                &p,
                r.center() - vec2(0., 23.),
                Align2::CENTER_CENTER,
                if blocked {
                    "빠른 계산에서 여러 조건을 비교할 수 있어요."
                } else if previous {
                    "마지막 배치와 입력 또는 계산 설정이 다릅니다."
                } else {
                    "속도와 감쇠를 바꿔 차체의 반응을 비교합니다."
                },
                font(14.),
                SOFT,
            );
            if previous
                && button(
                    ui,
                    "batch-restore",
                    rect(r.center().x - 145., r.center().y + 6., 140., 34.),
                    "이전 조건 복원",
                    false,
                    !self.busy(),
                )
                .clicked()
            {
                self.restore_search(&ctx);
            }
            if button(
                ui,
                "batch-begin",
                rect(
                    r.center().x + if previous { 5. } else { -70. },
                    r.center().y + 6.,
                    140.,
                    34.,
                ),
                "배치 시험 실행",
                true,
                !self.busy() && !blocked,
            )
            .clicked()
            {
                self.start(&ctx, Request::Sweep(self.config.clone()));
            }
            return;
        };
        let report = &search.report;
        let info = format!(
            "{}    {}개    {:.1} ms    {}",
            backend_name(report.backend),
            report.cases,
            report.timings.elapsed_ms,
            match report.rechecks_passed {
                Some(true) => "선정 후보 CPU 재검산 통과",
                Some(false) => "CPU 재검산 오차 초과",
                None => "CPU 기준 계산",
            }
        );
        label(
            &p,
            r.left_top() + vec2(5., 13.),
            Align2::LEFT_CENTER,
            info,
            bold(13.),
            MINT,
        );
        // The order is a single measure, not a verdict on the vehicle.
        let road = &search.case_input;
        let flat = road.profile().is_none() && road.input.road.height_m == 0.;
        label(
            &p,
            r.left_top() + vec2(5., 32.),
            Align2::LEFT_CENTER,
            if flat {
                "최대 상하가속도가 작은 순서. 평탄로에서는 주행 성능의 순위가 아닙니다."
            } else {
                "최대 상하가속도가 작은 순서. 다른 성능의 우열을 뜻하지 않습니다."
            },
            font(12.),
            SOFT,
        );
        let scaled = road.params.suspension.is_some();
        let start = r.top() + 43.;
        let x = |k: usize| r.left() + [0.01, 0.22, 0.41, 0.62, 0.79, 0.97][k] * r.width();
        for (j, text) in [
            "번호",
            "속도 [km/h]",
            if scaled {
                "감쇠 [배]"
            } else {
                "감쇠 [N s/m]"
            },
            "상하 최대 [m/s²]",
            "최소 하중 [N]",
            "CPU로 열기",
        ]
        .into_iter()
        .enumerate()
        {
            label(
                &p,
                pos2(x(j), start + 13.),
                if j == 0 {
                    Align2::LEFT_CENTER
                } else {
                    Align2::RIGHT_CENTER
                },
                text,
                font(12.),
                DIM,
            );
        }
        let list = rect(r.left(), start + 28., r.width(), r.bottom() - start - 28.);
        let mut child = ui.new_child(UiBuilder::new().id_salt("ranking").max_rect(list));
        child.set_clip_rect(list);
        let mut selected = None;
        let sep = ui.spacing().item_spacing.y;
        ScrollArea::vertical()
            .id_salt("ranking-scroll")
            .auto_shrink([false; 2])
            .show_rows(&mut child, 26., report.results.len(), |ui, rows| {
                for i in rows {
                    let (a, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
                    let row = search.order[i];
                    let index = search.grid.axes[1].values.len();
                    let speed = search.grid.axes[0].values[row / index];
                    let damper = search.grid.axes[1].values[row % index];
                    let metric = &report.results[row];
                    let y = a.center().y;
                    let pp = ui.painter();
                    if i == 0 && !flat {
                        pp.rect_filled(a.expand2(vec2(0., sep * 0.25)), 3., ACTIVE);
                    }
                    for (j, text) in [
                        (i + 1).to_string(),
                        format!("{speed:.1}"),
                        if scaled {
                            format!("{damper:.2}")
                        } else {
                            format!("{damper:.1}")
                        },
                        format!("{:.4}", metric.peak_az_mps2),
                        format!("{:.1}", metric.min_fz_n),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        label(
                            pp,
                            pos2(x(j), y),
                            if j == 0 {
                                Align2::LEFT_CENTER
                            } else {
                                Align2::RIGHT_CENTER
                            },
                            text,
                            mono(12.),
                            if i == 0 && !flat { MINT } else { WHITE },
                        );
                    }
                    if button(
                        ui,
                        ("pick", row),
                        rect(x(5) - 60., y - 12., 60., 24.),
                        "열기",
                        false,
                        !self.busy(),
                    )
                    .clicked()
                    {
                        selected = Some(search.case(row));
                    }
                }
            });
        if let Some(case) = selected {
            match case {
                Ok(c) => self.set_draft(&ctx, c, None),
                Err(e) => self.fail(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recommendations_cover_the_library_and_follow_the_driven_axle() {
        use vms_vehicle::catalog::Driven;
        let mut case = crate::studio::base();
        for test in crate::app::PRESETS {
            case.case_id = test.id.into();
            let [a, b] = Signal::for_scenario(&case).expect(test.id);
            assert_ne!(a, b, "{}", test.id);
            assert!(Signal::ALL.contains(&a) && Signal::ALL.contains(&b));
        }
        let mut start = vms_runner::full::scenarios::apply(
            vms_runner::full::scenarios::find("split-launch").unwrap(),
            &case,
        )
        .unwrap();
        for (axle, pair) in [
            (Driven::Front, [Signal::LongitudinalSlip, Signal::RightSlip]),
            (Driven::Rear, [Signal::RearLeftSlip, Signal::RearRightSlip]),
        ] {
            start.params.design.as_mut().unwrap().driven = axle;
            assert_eq!(Signal::for_scenario(&start), Some(pair));
        }
        start.case_id = "custom".into();
        assert_eq!(Signal::for_scenario(&start), None);
    }
    #[test]
    fn published_channels_keep_the_wheel_and_sign_conventions() {
        let c = crate::app::preset(3);
        let run = vms_runner::full::preview(&c).unwrap();
        let s = &run[950];
        assert!(Signal::FrontSteer.at(s) > 0. && Signal::RearSteer.at(s) < 0.);
        assert_eq!(Signal::FrontSteer.at(s), s.obs.steer_rad[0].to_degrees());
        assert_eq!(Signal::RearTorque.at(s), s.obs.wheel_torque_nm[2]);
        assert_eq!(Signal::LongitudinalSlip.at(s), s.obs.slip_ratio[0] * 100.);
        assert_eq!(Signal::BodyY.at(s), s.state[idx::Y]);
        let mut distinct = *s;
        distinct.obs.slip_ratio = [-0.1, 0.25, 0.5, -0.75];
        distinct.obs.tire_fz_n = [1250., 1500., 2150., 360.];
        distinct.obs.slip_angle_rad[2] = -0.042;
        assert_eq!(Signal::RightSlip.at(&distinct), 25.);
        assert_eq!(Signal::RearLeftSlip.at(&distinct), 50.);
        assert_eq!(Signal::RearRightSlip.at(&distinct), -75.);
        assert_eq!(
            Signal::RearSlipAngle.at(&distinct),
            (-0.042_f64).to_degrees()
        );
        assert_eq!(Signal::RearLeftLoad.at(&distinct), 2150.);
        assert_eq!(Signal::RearRightLoad.at(&distinct), 360.);
        assert_eq!(Signal::MinimumLoad.at(&distinct), 360.);
        assert_eq!(Signal::FrontLoadDifference.at(&distinct), -250.);
        let mut labels = std::collections::HashSet::new();
        for signal in Signal::ALL {
            assert!(labels.insert(signal.name()));
            assert!(!signal.help().is_empty() && !signal.unit().is_empty());
            assert!(signal.at(s).is_finite());
        }
    }
    #[test]
    fn peak_preserving_display() {
        let mut signal = vec![0.; 1231];
        signal[410] = 100.;
        signal[411] = -123.;
        signal[1] = 42.;
        let ix = trace_points(&signal, 10);
        assert!(ix.windows(2).all(|w| w[0] < w[1]));
        for k in [0, 1, 410, 411, 1230] {
            assert!(ix.contains(&k));
        }
    }
}

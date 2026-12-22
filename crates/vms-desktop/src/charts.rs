//! Linked native playback, wheel measurements and sorted batch results.
use crate::{
    app::{Section, Tab, Workbench, backend_name, phase_name},
    theme::*,
    work::Request,
};
use eframe::egui::*;
use vms_runner::full::Sample;
use vms_vehicle::idx;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    FrontRoad,
    Compression,
}
impl Signal {
    const ALL: [Self; 12] = [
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
        Self::FrontRoad,
        Self::Compression,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Vertical => "차체 수직가속도",
            Self::Pitch => "피치각",
            Self::Roll => "롤각",
            Self::Heave => "히브 변위",
            Self::Longitudinal => "종가속도",
            Self::Lateral => "횡가속도",
            Self::YawRate => "요 각속도",
            Self::Speed => "주행 속도",
            Self::LeftLoad => "왼쪽 앞바퀴 하중",
            Self::RightLoad => "오른쪽 앞바퀴 하중",
            Self::FrontRoad => "왼쪽 앞 노면",
            Self::Compression => "왼쪽 앞 현가 압축",
        }
    }
    fn unit(self) -> &'static str {
        match self {
            Self::Vertical | Self::Longitudinal | Self::Lateral => "m/s²",
            Self::Pitch | Self::Roll => "°",
            Self::YawRate => "°/s",
            Self::Speed => "km/h",
            Self::Heave | Self::FrontRoad | Self::Compression => "mm",
            Self::LeftLoad | Self::RightLoad => "N",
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
            Self::FrontRoad => s.obs.road_m[0] * 1000.,
            Self::Compression => s.obs.compression_m[0] * 1000.,
        }
    }
}
fn value(v: f64) -> String {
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
fn bounds(values: &[f64]) -> (f64, f64) {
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
fn trace_points(data: &[f64], w: usize) -> Vec<usize> {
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
fn scrub(ui: &mut Ui, id: &str, r: Rect, t: &mut f64, duration: f64) -> bool {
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
        let p = ui.painter_at(r);
        let y = r.top() + 20.;
        let tabs = [
            (Tab::Signals, Icon::Chart, "신호"),
            (Tab::Wheels, Icon::Car, "바퀴 상태"),
            (Tab::Batch, Icon::Grid, "배치 결과"),
            (Tab::Log, Icon::Terminal, "로그"),
        ];
        let mut x = r.left() + 13.;
        for (i, (tab, ico, title)) in tabs.into_iter().enumerate() {
            let w = if matches!(tab, Tab::Wheels | Tab::Batch) {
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
        if r.width() > 690. {
            let info = if self.tab == Tab::Batch {
                "조건별 최대 수직가속도".into()
            } else {
                format!("{} / {} 단계", self.tick(), self.run.case.ticks())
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
        match self.tab {
            Tab::Signals => self.graphs(ui, body),
            Tab::Wheels => self.wheels(&p, body),
            Tab::Batch => self.batch_table(ui, body),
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
        if self.draft != self.run.case {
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
        for row in 0..2 {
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
            let signal = &mut self.signals[row];
            ComboBox::from_id_salt(("y-axis", row))
                .width(name_width - 3.)
                .selected_text(RichText::new(signal.name()).font(bold(12.5)))
                .show_ui(&mut child, |ui| {
                    for option in Signal::ALL {
                        ui.selectable_value(signal, option, option.name());
                    }
                });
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
            let blocked = self.draft.params.suspension.is_some();
            label(
                &p,
                r.center() - vec2(0., 23.),
                Align2::CENTER_CENTER,
                if blocked {
                    crate::work::NO_LINEAR_SWEEP
                } else if previous {
                    "마지막 배치와 입력 또는 계산 설정이 다릅니다."
                } else {
                    "속도와 감쇠계수를 바꿔 차체의 반응을 비교합니다."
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
        let start = r.top() + 31.;
        let x = |k: usize| r.left() + [0.01, 0.22, 0.41, 0.62, 0.79, 0.97][k] * r.width();
        for (j, text) in [
            "순위",
            "속도 [km/h]",
            "감쇠 [N s/m]",
            "최대 |az| [m/s²]",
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
                    if i == 0 {
                        pp.rect_filled(a.expand2(vec2(0., sep * 0.25)), 3., ACTIVE);
                    }
                    for (j, text) in [
                        (i + 1).to_string(),
                        format!("{speed:.1}"),
                        format!("{damper:.1}"),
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
                            if i == 0 { MINT } else { WHITE },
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

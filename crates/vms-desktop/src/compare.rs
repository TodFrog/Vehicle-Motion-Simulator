//! One pinned result against the displayed one. Values come straight from the
//! recorded samples: nothing is resampled, aligned or extrapolated.
use crate::{
    app::Workbench,
    charts,
    signals::Signal,
    ui::{names, theme::*, widgets::*},
    work::Run,
};
use eframe::egui::{
    text::{LayoutJob, TextWrapping},
    *,
};
use std::sync::Arc;
use vms_lab::{experiment::Lab, world::World};
use vms_runner::full::{Case, Sample};
use vms_vehicle::{
    Controls, Params,
    catalog::{self, Design},
    idx,
};

#[derive(Clone, Copy, PartialEq)]
enum Rule {
    /// Largest magnitude.
    Peak,
    Min,
    Last,
    /// Travelled length of the plan-view path.
    Length,
}
struct Metric {
    name: &'static str,
    /// Open question where it differs from the name of the signal, see `signals`.
    curve: &'static str,
    unit: &'static str,
    rule: Rule,
    at: fn(&Sample) -> f64,
}
const fn metric(name: &'static str, curve: &'static str, signal: Signal, rule: Rule) -> Metric {
    let signal = signal.row();
    Metric {
        name,
        curve,
        unit: signal.unit,
        rule,
        at: signal.at,
    }
}
const METRICS: [Metric; 10] = [
    metric(
        "최대 상하 가속도",
        "상하 가속도",
        Signal::Vertical,
        Rule::Peak,
    ),
    metric("최대 롤각", "롤각", Signal::Roll, Rule::Peak),
    metric("최대 피치각", "피치각", Signal::Pitch, Rule::Peak),
    metric("최대 횡가속도", "횡가속도", Signal::Lateral, Rule::Peak),
    metric("최대 요 각속도", "요 각속도", Signal::YawRate, Rule::Peak),
    metric(
        "최대 앞뒤 가속도",
        "앞뒤 가속도",
        Signal::Longitudinal,
        Rule::Peak,
    ),
    Metric {
        name: "최소 바퀴 하중",
        curve: "가장 가벼운 바퀴 하중",
        unit: "N",
        rule: Rule::Min,
        at: lightest,
    },
    metric("최종 속도", "주행 속도", Signal::Speed, Rule::Last),
    Metric {
        name: "이동 거리",
        curve: "차량 경로",
        unit: "m",
        rule: Rule::Length,
        at: |s| s.state[idx::X],
    },
    metric("최종 옆 위치", "차량 경로", Signal::BodyY, Rule::Last),
];
/// The last two rows share the plan view: series X and Y instead of a signal.
const X: usize = 8;
const Y: usize = 9;

/// Not `Signal::MinimumLoad`: f64::min drops NaN, which would hide an invalid wheel.
fn lightest(s: &Sample) -> f64 {
    let load = &s.obs.tire_fz_n;
    if load.iter().any(|z| z.is_nan()) {
        f64::NAN
    } else {
        load.iter().copied().fold(f64::INFINITY, f64::min)
    }
}

/// Identifies a result without comparing its samples. Runs are deterministic
/// in their case, and holding the terrain keeps its address from being reused.
struct Key {
    address: usize,
    count: usize,
    run_id: Option<String>,
    case: Case,
    // Keep the experiment alive so an allocator cannot reuse its address.
    setup: Option<Arc<crate::work::Setup>>,
}
impl Key {
    fn new(run: &Run) -> Self {
        Self {
            address: run.samples.as_ptr() as usize,
            count: run.samples.len(),
            run_id: run.run_id.clone(),
            case: run.case.clone(),
            setup: run.experiment.as_ref().map(|e| Arc::clone(&e.setup)),
        }
    }
    fn matches(&self, run: &Run) -> bool {
        let (a, b) = (&self.case, &run.case);
        self.address == run.samples.as_ptr() as usize
            && self.count == run.samples.len()
            && self.run_id == run.run_id
            && match (&self.setup, &run.experiment) {
                (Some(setup), Some(trace)) => Arc::ptr_eq(setup, &trace.setup),
                (None, None) => true,
                _ => false,
            }
            && match (&a.terrain, &b.terrain) {
                (Some(x), Some(y)) => Arc::ptr_eq(x, y),
                (None, None) => true,
                _ => false,
            }
            && a.params == b.params
            && a.input == b.input
            && (a.step_us, a.duration_us, a.seed) == (b.step_us, b.duration_us, b.seed)
            && a.method == b.method
    }
}

struct Trace {
    key: Key,
    label: String,
    step_s: f64,
    series: Vec<Vec<f64>>,
    /// Value and time. None if any contributing sample is not finite.
    stats: Vec<Option<(f64, f64)>>,
}
impl Trace {
    fn new(run: &Run) -> Self {
        let step_s = f64::from(run.case.step_us) * 1e-6;
        let mut series = vec![Vec::with_capacity(run.samples.len()); METRICS.len()];
        for s in &run.samples {
            for (out, metric) in series.iter_mut().zip(&METRICS) {
                out.push((metric.at)(s));
            }
        }
        let stats = METRICS
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let finite = |v: &[f64]| v.iter().all(|v| v.is_finite());
                if !finite(&series[i]) || (m.rule == Rule::Length && !finite(&series[Y])) {
                    return None;
                }
                let v = &series[i];
                let last = v.len().checked_sub(1)?;
                let (value, at) = match m.rule {
                    Rule::Last => (v[last], last),
                    Rule::Length => (
                        v.windows(2)
                            .zip(series[Y].windows(2))
                            .map(|(x, y)| (x[1] - x[0]).hypot(y[1] - y[0]))
                            .sum(),
                        last,
                    ),
                    Rule::Min | Rule::Peak => {
                        let score = |k: usize| {
                            if m.rule == Rule::Min {
                                -v[k]
                            } else {
                                v[k].abs()
                            }
                        };
                        let k =
                            (1..v.len()).fold(0, |a, k| if score(k) > score(a) { k } else { a });
                        (
                            if m.rule == Rule::Min {
                                v[k]
                            } else {
                                v[k].abs()
                            },
                            k,
                        )
                    }
                };
                Some((value, at as f64 * step_s))
            })
            .collect();
        Self {
            label: summary(&run.case),
            key: Key::new(run),
            step_s,
            series,
            stats,
        }
    }
    fn duration(&self) -> f64 {
        self.series[0].len().saturating_sub(1) as f64 * self.step_s
    }
    fn finite(&self, i: usize) -> bool {
        self.series[i].iter().all(|v| v.is_finite())
    }
    /// Sample recorded at exactly this time, if there is one.
    fn at(&self, time_s: f64) -> Option<usize> {
        let k = (time_s / self.step_s).round();
        ((k * self.step_s - time_s).abs() < 1e-9 && k >= 0. && (k as usize) < self.series[0].len())
            .then_some(k as usize)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Relation {
    Identical,
    SolverOnly,
    SameScenario,
    OtherScenario,
}
struct Comparison {
    base: Trace,
    now: Trace,
    relation: Relation,
    headline: String,
    /// Same duration, so that extremes and final values cover the same time.
    same_span: bool,
    /// Largest sample-by-sample difference; needs an identical time grid.
    gaps: Option<Vec<Option<f64>>>,
}
impl Comparison {
    fn new(base: &Run, now: &Run) -> Self {
        let (relation, headline) = relate_runs(base, now);
        let (a, b) = (Trace::new(base), Trace::new(now));
        let grid = base.case.step_us == now.case.step_us && a.key.count == b.key.count;
        let gaps = grid.then(|| {
            (0..METRICS.len())
                .map(|i| {
                    let path = i >= X;
                    let used: &[usize] = if path { &[X, Y] } else { &[i] };
                    if !used.iter().all(|&j| a.finite(j) && b.finite(j)) {
                        return None;
                    }
                    let gap = |j: usize, k: usize| b.series[j][k] - a.series[j][k];
                    Some(
                        (0..a.key.count)
                            .map(|k| {
                                if path {
                                    gap(X, k).hypot(gap(Y, k))
                                } else {
                                    gap(i, k).abs()
                                }
                            })
                            .fold(0., f64::max),
                    )
                })
                .collect()
        });
        Self {
            relation,
            headline,
            same_span: base.case.duration_us == now.case.duration_us,
            gaps,
            base: a,
            now: b,
        }
    }
}

fn method(c: &Case) -> &'static str {
    names::method_in_comparison(c.solver())
}
fn kind(p: &Params) -> &'static str {
    p.design.map_or(names::NO_BODY_IN_COMPARISON, |d| {
        names::body_in_comparison(d.kind)
    })
}
fn summary(c: &Case) -> String {
    format!(
        "{}, {} km/h, {}",
        kind(&c.params),
        c.input.speed_kmh,
        method(c)
    )
}
/// The part that tells the two results apart, for narrow windows.
fn brief(c: &Case, other: &Case) -> String {
    if c.method != other.method {
        method(c).into()
    } else {
        format!("{}, {} km/h", kind(&c.params), c.input.speed_kmh)
    }
}
/// First picture to show: the one the experiment is about.
fn opening(c: &Case) -> usize {
    let u = &c.input.controls;
    let pedal = u.program.is_some_and(|p| p.pedal != 0.);
    if u.front_steer_deg != 0. || u.rear_steer_deg != 0. {
        Y
    } else if u.brake_nm != 0. || u.front_drive_nm != 0. || u.rear_drive_nm != 0. || pedal {
        7
    } else {
        0
    }
}
/// Splits friction, which belongs to the road, from the driver's commands.
fn commands(c: &Controls) -> (Controls, ([f64; 2], Option<vms_vehicle::wave::GripChange>)) {
    let mut c = *c;
    let mut grip = ([1.; 2], None);
    if let Some(p) = &mut c.program {
        grip = (p.grip, p.grip_after.take());
        p.grip = [1.; 2];
        if *p == Default::default() {
            c.program = None;
        }
    }
    (c, grip)
}
fn vehicle_changes(a: &Params, b: &Params, out: &mut Vec<String>) {
    if a == b {
        return;
    }
    let base = |p: &Params| p.design.map_or_else(Params::default, |d| d.params());
    match (a.design, b.design) {
        (Some(x), Some(y)) => {
            // Every field by name, so that a new one cannot be left out of the comparison.
            let Design {
                variant,
                kind,
                linkage,
                ride,
                power,
                driven,
            } = x;
            for (same, name) in [
                ((variant, kind) == (y.variant, y.kind), "차종"),
                (linkage == y.linkage, "현가 구조"),
                (ride == y.ride, "승차감"),
                (power == y.power, "동력원"),
                (driven == y.driven, "구동 바퀴"),
            ] {
                if !same {
                    out.push(name.into());
                }
            }
        }
        (None, None) => {}
        _ => out.push("차량 구성".into()),
    }
    // What is left once a's manual edits are carried over to b's choices.
    let expected = catalog::rebase(&base(a), a, &base(b));
    let mut fields = catalog::edited_fields(&expected, b);
    if fields.iter().any(|k| k.starts_with("aero")) {
        out.push("공기 저항".into());
        fields.retain(|k| !k.starts_with("aero"));
    }
    match fields.as_slice() {
        [] => {}
        ["damper_n_s_per_m"] => out.push("감쇠계수".into()),
        ["spring_n_per_m"] => out.push("스프링 강성".into()),
        ["sprung_mass_kg"] => out.push("차체 질량".into()),
        ["mu"] => out.push("타이어 마찰".into()),
        more => out.push(format!("세부 제원 {}개", more.len())),
    }
}
fn relate_runs(a: &Run, b: &Run) -> (Relation, String) {
    let (relation, detail) = relate(&a.case, &b.case);
    let (left, right) = (a.setup(), b.setup());
    // Every field by name, so that a new one cannot be left out of the comparison.
    let Lab {
        world:
            World {
                seed,
                sensors,
                traffic,
                acc,
            },
        map,
        follow_route,
        ecu,
        driver,
    } = &left.lab;
    let y = &right.lab;
    let mut edits = Vec::new();
    for (same, label) in [
        (*traffic == y.world.traffic, "주변 차량"),
        (*sensors == y.world.sensors, "센서"),
        (*seed == y.world.seed, "센서 난수"),
        (*acc == y.world.acc, "ACC"),
        (*map == y.map, "지도와 장애물"),
        (*follow_route == y.follow_route, "주행 경로"),
        (*ecu == y.ecu, "차량 컴퓨터"),
        (*driver == y.driver, "운전 기록"),
    ] {
        if !same {
            edits.push(label);
        }
    }
    if edits.is_empty() {
        return (relation, detail);
    }
    let rest = match relation {
        Relation::Identical => String::new(),
        Relation::SolverOnly => ", 계산 방법".into(),
        _ => format!(" / {detail}"),
    };
    (
        Relation::OtherScenario,
        format!("실험 설정 변경  {}{rest}", edits.join(", ")),
    )
}
fn relate(a: &Case, b: &Case) -> (Relation, String) {
    let flat = |c: &Case| c.profile().is_none() && c.input.road.height_m == 0.;
    let same_road = (flat(a) && flat(b))
        || match (&a.terrain, &b.terrain) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y) || x == y,
            (None, None) => a.input.road == b.input.road,
            _ => false,
        };
    let (ca, ga) = commands(&a.input.controls);
    let (cb, gb) = commands(&b.input.controls);
    let mut scenario = Vec::new();
    for (same, name) in [
        (same_road, "노면"),
        (ga == gb, "노면 마찰"),
        (ca == cb, "조향/가감속 조작"),
    ] {
        if !same {
            scenario.push(name);
        }
    }
    let mut changes = Vec::new();
    if a.input.speed_kmh != b.input.speed_kmh {
        changes.push(format!(
            "속도 {} → {} km/h",
            a.input.speed_kmh, b.input.speed_kmh
        ));
    }
    vehicle_changes(&a.params, &b.params, &mut changes);
    if a.duration_us != b.duration_us {
        changes.push("시험 시간".into());
    }
    if a.step_us != b.step_us {
        changes.push("계산 간격".into());
    }
    let solver = a.method != b.method;
    if scenario.is_empty() && changes.is_empty() {
        return if solver {
            (
                Relation::SolverOnly,
                "입력은 같고 계산 방법만 다름 (실제 차량과의 오차가 아님)".into(),
            )
        } else {
            (
                Relation::Identical,
                "기준과 현재의 입력이 같음. 설정을 바꾸면 차이가 표시됩니다".into(),
            )
        };
    }
    if solver {
        changes.push("계산 방법".into());
    }
    let changed = changes.join(", ");
    if scenario.is_empty() {
        (
            Relation::SameScenario,
            format!("같은 시나리오, 바꾼 항목: {changed}"),
        )
    } else {
        let mut s = format!("다른 시나리오 ({} 다름)", scenario.join(", "));
        if !changed.is_empty() {
            s += &format!(", 바꾼 항목: {changed}");
        }
        (Relation::OtherScenario, s)
    }
}

fn number(v: f64) -> String {
    if v != 0. && v.abs() < 0.0005 {
        "<0.001".into()
    } else {
        charts::value(v)
    }
}
fn signed(v: f64) -> String {
    if v == 0. {
        "0".into()
    } else if v.abs() < 0.0005 {
        "약 0".into()
    } else {
        format!(
            "{}{}",
            if v > 0. { "+" } else { "−" },
            charts::value(v.abs())
        )
    }
}
/// Single line cut with an ellipsis. Returns the drawn width.
fn text(p: &Painter, at: Pos2, width: f32, s: &str, f: FontId, c: Color32) -> f32 {
    let mut job = LayoutJob::simple_singleline(s.into(), f, c);
    job.wrap = TextWrapping::truncate_at_width(width.max(1.));
    let galley = p.layout_job(job);
    let size = galley.size();
    p.galley(pos2(at.x, at.y - size.y * 0.5), galley, c);
    size.x
}
/// The baseline is wide and underneath, so equal curves both stay visible.
fn strokes() -> [Stroke; 2] {
    [
        Stroke::new(4.2_f32, rgb(74, 112, 178)),
        Stroke::new(1.6_f32, MINT),
    ]
}
/// Round interval giving at most `n` divisions of `span`.
fn tick_step(span: f64, n: f64) -> f64 {
    let raw = span / n;
    let unit = 10f64.powf(raw.log10().floor());
    [1., 2., 5., 10.]
        .into_iter()
        .map(|k| k * unit)
        .find(|&s| s >= raw * 0.999)
        .unwrap_or(10. * unit)
}
fn decimals(step: f64) -> usize {
    (-step.log10().floor()).clamp(0., 6.) as usize
}

impl Workbench {
    fn comparison(&self, ctx: &Context) -> Option<Arc<Comparison>> {
        let base = self.pinned.as_deref()?;
        let id = Id::new("comparison-cache");
        if let Some(c) = ctx.data(|d| d.get_temp::<Arc<Comparison>>(id))
            && c.base.key.matches(base)
            && c.now.key.matches(&self.run)
        {
            return Some(c);
        }
        let c = Arc::new(Comparison::new(base, &self.run));
        ctx.data_mut(|d| d.insert_temp(id, c.clone()));
        Some(c)
    }
    fn pin_current(&mut self) {
        self.pinned = Some(Box::new(self.run.clone()));
        self.note("현재 결과를 비교 기준으로 저장했습니다. 앱을 닫으면 기준은 사라집니다.");
    }
    /// Contents of the comparison tab.
    pub fn compare(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter_at(r);
        let ctx = ui.ctx().clone();
        let busy = self.busy();
        let stale = !self.calculated();
        let ready = !busy && !stale;
        let solver_hint = "현재 결과를 기준으로 두고, 나머지 조건은 그대로 둔 채 다른 계산 방법으로 다시 계산합니다.";
        let Some(c) = self.comparison(&ctx) else {
            let y = r.center().y;
            label(
                &p,
                pos2(r.center().x, y - 42.),
                Align2::CENTER_CENTER,
                "바꾸기 전과 후를 나란히 비교하세요",
                bold(15.),
                WHITE,
            );
            label(
                &p,
                pos2(r.center().x, y - 17.),
                Align2::CENTER_CENTER,
                if busy {
                    "계산이 끝나면 기준으로 저장할 수 있습니다."
                } else if stale {
                    "바꾼 설정의 계산이 끝나면 기준으로 저장할 수 있습니다."
                } else {
                    "현재 결과를 기준으로 저장한 뒤 차량, 승차감, 조작을 바꿔 보세요."
                },
                font(13.),
                SOFT,
            );
            let x = r.center().x;
            if button(
                ui,
                "compare-pin",
                rect(x - 193., y + 8., 188., 34.),
                "비교 기준으로 저장",
                true,
                ready,
            )
            .clicked()
            {
                self.pin_current();
            }
            if button(
                ui,
                "compare-solver",
                rect(x + 5., y + 8., 188., 34.),
                "두 계산 방법 비교",
                false,
                ready,
            )
            .on_hover_text(solver_hint)
            .clicked()
            {
                self.compare_solver(&ctx);
            }
            return;
        };

        let mut right = r.right();
        let mut action = |ui: &mut Ui, id: &str, w: f32, title: &str, on: bool, hint: &str| {
            right -= w;
            let hit = rect(right, r.top(), w, 25.);
            right -= 5.;
            button(ui, id, hit, title, false, on)
                .on_hover_text(hint)
                .clicked()
        };
        let clear = action(
            ui,
            "compare-clear",
            46.,
            "해제",
            true,
            "비교 기준을 지웁니다.",
        );
        let replace = action(
            ui,
            "compare-pin",
            76.,
            "기준 교체",
            ready,
            "지금 표시된 결과를 새 기준으로 저장합니다.",
        );
        let solver = action(
            ui,
            "compare-solver",
            108.,
            "계산 방법 비교",
            ready,
            solver_hint,
        );
        let y = r.top() + 12.5;
        let half = (right - r.left() - 4.) * 0.5;
        for (i, (name, t, other)) in [("기준", &c.base, &c.now), ("현재", &c.now, &c.base)]
            .into_iter()
            .enumerate()
        {
            let a = rect(r.left() + i as f32 * half, r.top(), half - 8., 25.);
            p.line_segment([pos2(a.left(), y), pos2(a.left() + 18., y)], strokes()[i]);
            let color = [BLUE, MINT][i];
            let w = text(&p, pos2(a.left() + 25., y), 40., name, bold(13.), color);
            let x = a.left() + 32. + w;
            let title = if r.width() < 700. {
                brief(&t.key.case, &other.key.case)
            } else {
                t.label.clone()
            };
            text(&p, pos2(x, y), a.right() - x, &title, font(12.5), WHITE);
            ui.interact(a, ui.id().with(("compare-legend", i)), Sense::hover())
                .on_hover_text(format!(
                    "{name}: {}\n계산 간격 {} µs, 시험 시간 {:.3} s",
                    t.label,
                    t.key.case.step_us,
                    t.duration()
                ));
        }

        // An outdated display matters more than how the two results relate.
        let caution = rgb(255, 205, 120);
        let (status, color) = if busy {
            ("계산 중. 아래 값은 이전 결과입니다".to_owned(), caution)
        } else if stale {
            (
                "바꾼 설정은 아직 계산 전. 아래 값은 이전 결과입니다".to_owned(),
                caution,
            )
        } else {
            let mut s = c.headline.clone();
            if !c.same_span {
                s = format!("시험 시간이 달라 차이를 계산하지 않음. {s}");
            } else if c.gaps.is_none() {
                s = format!("계산 간격이 달라 곡선 차이는 계산하지 않음. {s}");
            }
            let warn = c.relation == Relation::OtherScenario || c.gaps.is_none();
            (s, if warn { caution } else { SOFT })
        };
        let choice = Id::new("comparison-metric");
        let mut picked = ctx
            .data(|d| d.get_temp::<usize>(choice))
            .filter(|&i| i < METRICS.len())
            .unwrap_or_else(|| opening(&self.run.case));
        let before = picked;
        let y = r.top() + 36.;
        let mut end = r.right();
        if let Some(gap) = c.gaps.as_ref().and_then(|g| g[picked]) {
            let s = format!(
                "{} {} {}",
                if picked >= X {
                    "같은 시각 최대 거리"
                } else {
                    "곡선 최대 차이"
                },
                number(gap),
                METRICS[picked].unit
            );
            end = label_right(&p, pos2(end, y), &s) - 12.;
        }
        let line_box = rect(r.left(), y - 9., end - r.left(), 18.);
        text(
            &p,
            line_box.left_center(),
            line_box.width(),
            &status,
            font(12.5),
            color,
        );
        ui.interact(line_box, ui.id().with("compare-status"), Sense::hover())
            .on_hover_text(&status);

        let body = Rect::from_min_max(pos2(r.left(), r.top() + 50.), r.max);
        let table_w = (body.width() * 0.5).clamp(326., 440.);
        let table = rect(body.left(), body.top(), table_w, body.height());
        let plot = Rect::from_min_max(pos2(table.right() + 14., body.top()), body.max);
        let path = picked >= X;
        let swap = button(
            ui,
            "compare-view",
            rect(plot.right() - 66., plot.top() - 1., 66., 21.),
            if path {
                "곡선 보기"
            } else {
                "경로 보기"
            },
            false,
            true,
        )
        .clicked();
        if swap {
            picked = if path { 0 } else { Y };
        }
        table_rows(ui, table, &c, &mut picked, swap);
        if picked != before {
            ctx.data_mut(|d| d.insert_temp(choice, picked));
        }
        if picked >= X {
            self.compare_path(ui, plot, &c);
        } else {
            self.compare_curve(ui, plot, &c, picked);
        }

        if clear {
            self.pinned = None;
            ctx.data_mut(|d| d.remove::<Arc<Comparison>>(Id::new("comparison-cache")));
            self.note("비교 기준을 해제했습니다.");
        } else if replace {
            self.pin_current();
        } else if solver {
            self.compare_solver(&ctx);
        }
    }
    fn compare_curve(&mut self, ui: &mut Ui, r: Rect, c: &Comparison, i: usize) {
        let p = ui.painter_at(r);
        let m = &METRICS[i];
        plot_title(&p, r, &format!("{} [{}]", m.curve, m.unit), "[s]");
        let a = Rect::from_min_max(r.min + vec2(44., 23.), r.max - vec2(9., 17.));
        if !c.base.finite(i) || !c.now.finite(i) {
            invalid(&p, a);
            return;
        }
        let span = c.base.duration().max(c.now.duration()).max(1e-9);
        let mut t = self.time;
        if charts::scrub(ui, "compare-curve", a, &mut t, span) {
            self.time = t.min(self.duration());
            self.playing = false;
        }
        let traces = [&c.base, &c.now];
        let (mut lo, mut hi) = (0_f64, 0_f64);
        for v in traces.iter().flat_map(|t| &t.series[i]) {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        let (lo, hi) = charts::bounds(&[lo, hi]);
        let xpos = |t: f64| a.left() + (t / span) as f32 * a.width();
        let ypos = |v: f64| a.bottom() - ((v - lo) / (hi - lo)) as f32 * a.height();
        let step = tick_step(span, if a.width() > 330. { 6. } else { 3. });
        for k in 0..=(span / step + 1e-6) as usize {
            let t = k as f64 * step;
            let x = xpos(t);
            line(&p, pos2(x, a.top()), pos2(x, a.bottom()), BORDER);
            label(
                &p,
                pos2(x, a.bottom() + 9.),
                Align2::CENTER_CENTER,
                format!("{t:.*}", decimals(step)),
                mono(10.5),
                DIM,
            );
        }
        let step = tick_step(hi - lo, if a.height() > 90. { 4. } else { 3. });
        let mut v = (lo / step).ceil() * step;
        while v <= hi + step * 1e-6 {
            let zero = v.abs() < step * 1e-6;
            let y = ypos(v);
            let shade = if zero {
                rgb(74, 94, 113)
            } else {
                rgb(34, 46, 60)
            };
            line(&p, pos2(a.left(), y), pos2(a.right(), y), shade);
            let shown = if zero { 0. } else { v };
            label(
                &p,
                pos2(a.left() - 6., y),
                Align2::RIGHT_CENTER,
                format!("{shown:.*}", decimals(step)),
                mono(10.5),
                DIM,
            );
            v += step;
        }
        let pixels = a.width().ceil().max(1.) as usize;
        for (t, stroke) in traces.into_iter().zip(strokes()) {
            let v = &t.series[i];
            let points = charts::trace_points(v, pixels)
                .into_iter()
                .map(|k| pos2(xpos(k as f64 * t.step_s), ypos(v[k])))
                .collect();
            p.add(Shape::line(points, stroke));
        }
        let time = self.run.samples[self.tick()].time_s;
        let x = xpos(time);
        line(&p, pos2(x, a.top()), pos2(x, a.bottom()), SOFT);
        for (t, color) in traces.into_iter().zip([BLUE, MINT]) {
            if let Some(k) = t.at(time) {
                p.circle_filled(pos2(x, ypos(t.series[i][k])), 3.2, color);
            }
        }
    }
    /// Plan view with one scale for both directions, so shapes are true.
    fn compare_path(&self, ui: &mut Ui, r: Rect, c: &Comparison) {
        let p = ui.painter_at(r);
        plot_title(&p, r, "차량 경로 [m], 위쪽이 왼쪽", "[m]");
        let a = Rect::from_min_max(r.min + vec2(44., 23.), r.max - vec2(9., 17.));
        let traces = [&c.base, &c.now];
        if traces.iter().any(|t| !t.finite(X) || !t.finite(Y)) {
            invalid(&p, a);
            return;
        }
        let range = |j: usize| {
            traces
                .iter()
                .flat_map(|t| &t.series[j])
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
                    (lo.min(v), hi.max(v))
                })
        };
        let ((x0, x1), (y0, y1)) = (range(X), range(Y));
        let inner = a.shrink(9.);
        // At least one metre, or numerical noise would fill the plot.
        let scale = (f64::from(inner.width()) / (x1 - x0).max(1.))
            .min(f64::from(inner.height()) / (y1 - y0).max(1.));
        let (cx, cy) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
        let at = |x: f64, y: f64| {
            a.center() + vec2(((x - cx) * scale) as f32, ((cy - y) * scale) as f32)
        };
        let half = [
            f64::from(a.width()) * 0.5 / scale,
            f64::from(a.height()) * 0.5 / scale,
        ];
        let sx = tick_step(half[0] * 2., if a.width() > 330. { 6. } else { 3. });
        let mut v = ((cx - half[0]) / sx).ceil() * sx;
        while v <= cx + half[0] {
            let x = at(v, cy).x;
            line(&p, pos2(x, a.top()), pos2(x, a.bottom()), rgb(34, 46, 60));
            label(
                &p,
                pos2(x, a.bottom() + 9.),
                Align2::CENTER_CENTER,
                format!("{:.*}", decimals(sx), v + 0.),
                mono(10.5),
                DIM,
            );
            v += sx;
        }
        let sy = tick_step(half[1] * 2., if a.height() > 90. { 4. } else { 3. });
        let mut v = ((cy - half[1]) / sy).ceil() * sy;
        while v <= cy + half[1] {
            let y = at(cx, v).y;
            line(&p, pos2(a.left(), y), pos2(a.right(), y), rgb(34, 46, 60));
            label(
                &p,
                pos2(a.left() - 6., y),
                Align2::RIGHT_CENTER,
                format!("{:.*}", decimals(sy), v + 0.),
                mono(10.5),
                DIM,
            );
            v += sy;
        }
        let time = self.run.samples[self.tick()].time_s;
        for ((t, stroke), color) in traces.into_iter().zip(strokes()).zip([BLUE, MINT]) {
            let (x, y) = (&t.series[X], &t.series[Y]);
            // Paths are smooth. Skip points closer than half a pixel.
            let mut points: Vec<Pos2> = Vec::new();
            for k in 0..x.len() {
                let q = at(x[k], y[k]);
                if k + 1 == x.len() || points.last().is_none_or(|l| l.distance(q) >= 0.5) {
                    points.push(q);
                }
            }
            if let Some(&q) = points.last() {
                p.circle_stroke(
                    q,
                    if color == BLUE { 6. } else { 3.5 },
                    Stroke::new(1.5_f32, color),
                );
            }
            p.add(Shape::line(points, stroke));
            if let Some(k) = t.at(time) {
                p.circle_filled(at(x[k], y[k]), 3.2, color);
            }
        }
    }
}

fn label_right(p: &Painter, at: Pos2, s: &str) -> f32 {
    p.text(at, Align2::RIGHT_CENTER, s, font(12.5), WHITE)
        .left()
}
/// Title left of the view switch, and the unit of the horizontal axis.
fn plot_title(p: &Painter, r: Rect, title: &str, unit: &str) {
    text(
        p,
        pos2(r.left(), r.top() + 9.),
        r.width() - 72.,
        title,
        bold(12.5),
        WHITE,
    );
    label(
        p,
        r.left_bottom() + vec2(4., -8.),
        Align2::LEFT_CENTER,
        unit,
        mono(10.5),
        DIM,
    );
}
fn invalid(p: &Painter, r: Rect) {
    label(
        p,
        r.center(),
        Align2::CENTER_CENTER,
        "유효하지 않은 값이 있어\n그리지 않습니다",
        font(12.5),
        BAD,
    );
}
fn table_rows(ui: &mut Ui, r: Rect, c: &Comparison, picked: &mut usize, reveal: bool) {
    let p = ui.painter_at(r);
    let edge = |j: usize| r.left() + (r.width() - 12.) * [0.60, 0.79, 1.][j];
    let head = rect(r.left(), r.top(), r.width(), 19.);
    text(
        &p,
        head.left_center() + vec2(7., 0.),
        edge(0) - r.left() - 50.,
        "항목 (누르면 그림)",
        font(12.),
        DIM,
    );
    for (j, (name, color)) in [("기준", BLUE), ("현재", MINT), ("차이", SOFT)]
        .into_iter()
        .enumerate()
    {
        label(
            &p,
            pos2(edge(j), head.center().y),
            Align2::RIGHT_CENTER,
            name,
            bold(12.),
            color,
        );
    }
    line(&p, head.left_bottom(), head.right_bottom(), BORDER);
    let list = Rect::from_min_max(pos2(r.left(), head.bottom() + 2.), r.max);
    let mut child = ui.new_child(UiBuilder::new().id_salt("compare-table").max_rect(list));
    child.set_clip_rect(list);
    child.spacing_mut().item_spacing.y = 1.;
    ScrollArea::vertical()
        .id_salt("compare-scroll")
        .auto_shrink([false; 2])
        .show(&mut child, |ui| {
            for (i, m) in METRICS.iter().enumerate() {
                let (a, _) =
                    ui.allocate_exact_size(vec2(r.width() - 10., 20.), Sense::hover());
                let hit = click(ui, ("compare-row", i), a);
                let selected = *picked == i;
                hit.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, m.name)
                });
                if reveal && selected {
                    hit.scroll_to_me(Some(Align::Center));
                }
                let pp = ui.painter();
                if selected || hit.hovered() || hit.has_focus() {
                    pp.rect_filled(a, 3., if selected { ACTIVE } else { RAISED });
                }
                let y = a.center().y;
                let x = a.left() + 7.;
                let w = text(pp, pos2(x, y), 110., m.name, font(12.5), WHITE);
                text(pp, pos2(x + w + 5., y), 36., m.unit, font(11.), DIM);
                let (old, new) = (c.base.stats[i], c.now.stats[i]);
                let delta = match (old, new) {
                    (Some(a), Some(b)) if c.same_span => signed(b.0 - a.0),
                    (Some(_), Some(_)) => "기간 다름".into(),
                    _ => "계산 불가".into(),
                };
                let shown = |v: Option<(f64, f64)>| v.map_or("무효".into(), |v| number(v.0));
                for (j, (s, ok)) in [
                    (shown(old), old.is_some()),
                    (shown(new), new.is_some()),
                    (delta, old.is_some() && new.is_some()),
                ]
                .into_iter()
                .enumerate()
                {
                    label(
                        pp,
                        pos2(edge(j), y),
                        Align2::RIGHT_CENTER,
                        s,
                        mono(12.),
                        if !ok {
                            BAD
                        } else if j == 2 {
                            SOFT
                        } else {
                            WHITE
                        },
                    );
                }
                let when = |v: Option<(f64, f64)>| {
                    v.map_or("유효하지 않은 값 포함".into(), |v| format!("{:.3} s", v.1))
                };
                let rule = match m.rule {
                    Rule::Peak => "방향과 관계없이 가장 큰 크기",
                    Rule::Min => "네 바퀴 중 가장 작은 하중. 0이면 바퀴가 노면에서 떨어진 상태",
                    Rule::Last if i == Y => "마지막 시각의 위치. 양수는 출발 방향의 왼쪽",
                    Rule::Last => "마지막 시각의 값",
                    Rule::Length => "차량이 지나간 경로의 길이",
                };
                if hit
                    .on_hover_text(format!(
                        "{rule}\n해당 시각: 기준 {}, 현재 {}\n차이는 현재에서 기준을 뺀 값이며 좋고 나쁨을 뜻하지 않습니다.",
                        when(old),
                        when(new)
                    ))
                    .clicked()
                {
                    *picked = i;
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::{ExperimentTrace, Setup};
    use vms_lab::{
        map::Route,
        world::{Traffic, default_sensors},
    };
    use vms_vehicle::VehicleKind;
    fn case(ms: u32) -> Case {
        Case {
            duration_us: ms * 1000,
            ..Default::default()
        }
    }
    #[test]
    fn relation_separates_solver_scenario_and_vehicle() {
        let a = case(100);
        let mut b = a.clone();
        b.case_id = "renamed".into();
        assert_eq!(relate(&a, &b).0, Relation::Identical);
        b.method = "rk4".into();
        assert_eq!(relate(&a, &b).0, Relation::SolverOnly);
        b.params.damper_n_s_per_m += 100.;
        let (relation, text) = relate(&a, &b);
        assert_eq!(relation, Relation::SameScenario);
        assert!(
            text.contains("감쇠계수") && text.contains("계산 방법"),
            "{text}"
        );
        b.input.controls.brake_nm = 10.;
        assert_eq!(relate(&a, &b).0, Relation::OtherScenario);
        let (mut a, mut b) = (case(100), case(100));
        a.input.road.height_m = 0.;
        b.input.road.height_m = 0.;
        b.input.road.track = vms_vehicle::Track::Left;
        assert_eq!(relate(&a, &b).0, Relation::Identical);
    }
    #[test]
    fn design_choices_are_named_without_counting_their_values() {
        let mut d = catalog::Design::standard(VehicleKind::Sedan);
        let (mut a, mut b) = (case(100), case(100));
        a.params = d.params();
        d.ride = catalog::Ride::Firm;
        b.params = d.params();
        let text = relate(&a, &b).1;
        assert!(text.ends_with("바꾼 항목: 승차감"), "{text}");
    }
    type Change<T> = fn(&mut T);
    /// Two runs whose experiments differ by one change.
    fn related(change: Change<Lab>) -> (Relation, String) {
        let base = Run::preview(case(1)).unwrap();
        let mut other = base.clone();
        let mut setup = Setup::default();
        change(&mut setup.lab);
        assert_ne!(setup.lab, Lab::default());
        other.experiment = Some(Arc::new(ExperimentTrace {
            setup: Arc::new(setup),
            frames: Vec::new(),
            stats: Default::default(),
            warnings: Vec::new(),
            timing: Default::default(),
        }));
        assert_eq!(relate_runs(&other, &other).0, Relation::Identical);
        relate_runs(&base, &other)
    }
    #[test]
    fn every_part_of_an_experiment_is_compared() {
        let edits: [(Change<Lab>, &str); 8] = [
            (|l| l.world.seed += 1, "센서 난수"),
            (
                |l| l.world.sensors = default_sensors(1, &Params::default()),
                "센서",
            ),
            (
                |l| l.world.traffic = vec![Traffic::leading("car", 20., 50.)],
                "주변 차량",
            ),
            (|l| l.world.acc = Some(Default::default()), "ACC"),
            (|l| l.map = Some(Default::default()), "지도와 장애물"),
            (
                |l| {
                    l.follow_route = Some(Route {
                        road_id: "road".into(),
                        reverse: false,
                    })
                },
                "주행 경로",
            ),
            (|l| l.ecu = Some(Default::default()), "차량 컴퓨터"),
            (|l| l.driver = Some(Default::default()), "운전 기록"),
        ];
        for (change, name) in edits {
            let (relation, text) = related(change);
            assert_eq!(relation, Relation::OtherScenario, "{name}");
            assert_eq!(text, format!("실험 설정 변경  {name}"));
        }
    }
    #[test]
    fn every_design_choice_is_compared() {
        use catalog::{Driven, Linkage, Power, Ride};
        let base = Design::ioniq5();
        let edits: [(Change<Design>, &str); 6] = [
            (|d| d.variant = None, "차종"),
            (
                |d| (d.variant, d.kind) = (None, VehicleKind::Pickup),
                "차종",
            ),
            (|d| d.linkage[1] = Linkage::TorsionBeam, "현가 구조"),
            (|d| d.ride = Ride::Firm, "승차감"),
            (|d| d.power = Power::Gasoline, "동력원"),
            (|d| d.driven = Driven::All, "구동 바퀴"),
        ];
        for (change, name) in edits {
            let mut design = base;
            change(&mut design);
            let (mut a, mut b) = (case(1), case(1));
            (a.params, b.params) = (base.params(), design.params());
            let (relation, text) = relate(&a, &b);
            assert_eq!(relation, Relation::SameScenario, "{name}");
            assert!(text.contains(name), "{name}: {text}");
        }
    }
    #[test]
    fn differences_need_equal_time_grids_and_finite_values() {
        let a = Run::preview(case(100)).unwrap();
        let mut c = case(100);
        c.method = "rk4".into();
        let b = Run::preview(c).unwrap();
        let both = Comparison::new(&a, &b);
        assert!(both.same_span && both.gaps.is_some());
        let mut c = case(100);
        c.step_us = 500;
        let fine = Run::preview(c).unwrap();
        let both = Comparison::new(&a, &fine);
        assert!(both.same_span && both.gaps.is_none());
        let long = Run::preview(case(200)).unwrap();
        let both = Comparison::new(&a, &long);
        assert!(!both.same_span && both.gaps.is_none());
        assert!(both.base.at(0.15).is_none() && both.now.at(0.15).is_some());
        let mut bad = Run::preview(case(100)).unwrap();
        bad.samples[3].obs.tire_fz_n[2] = f64::NAN;
        let both = Comparison::new(&a, &bad);
        assert!(both.now.stats[6].is_none() && both.now.stats[0].is_some());
        assert!(both.gaps.unwrap()[6].is_none());
    }
    #[test]
    fn cache_key_tracks_the_displayed_result() {
        let a = Run::preview(case(100)).unwrap();
        let b = Run::preview(case(100)).unwrap();
        let key = Key::new(&a);
        assert!(key.matches(&a));
        assert!(!key.matches(&b));
    }
    #[test]
    fn ticks_and_small_differences_are_readable() {
        assert!((tick_step(2.4, 6.) - 0.5).abs() < 1e-12);
        assert_eq!(decimals(0.5), 1);
        assert_eq!(decimals(20.), 0);
        assert_eq!(signed(0.), "0");
        assert_eq!(signed(-1e-6), "약 0");
        assert_eq!(signed(1.25), "+1.250");
    }
}

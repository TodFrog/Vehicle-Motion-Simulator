//! Result of an experiment with traffic, sensors, ACC, ECU or a recorded
//! driver. Every number comes from the recorded frames and statistics.
use crate::{
    theme::*,
    work::{ExperimentTrace, Run},
};
use eframe::egui::*;
use std::sync::Arc;
use vms_lab::{experiment::Frame, world::SensorKind};
use vms_vehicle::idx;

mod data;
mod plot;
mod readout;
#[cfg(test)]
mod tests;
use data::{Data, Key};

/// Paints into `r`. `selected` is an index in `World::sensors`. Without a
/// valid one the sensor of the ACC is shown. Returns the tick the user chose.
pub fn show(
    ui: &mut Ui,
    r: Rect,
    run: &Run,
    tick: usize,
    selected: Option<usize>,
) -> Option<usize> {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt("lab-results")
            .max_rect(r)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(r.intersect(ui.clip_rect()));
    let ui = &mut child;
    let Some(trace) = run.experiment.as_ref().filter(|t| t.setup.active()) else {
        guide(ui, r);
        return None;
    };
    let count = trace.frames.len().min(run.samples.len());
    if count == 0 {
        guide(ui, r);
        return None;
    }
    let tick = tick.min(count - 1);
    let world = &trace.setup.lab.world;
    let sensor = selected.filter(|&i| i < world.sensors.len()).or_else(|| {
        let used = world.acc.as_ref().map(|acc| acc.sensor.as_str());
        let followed = world
            .sensors
            .iter()
            .position(|s| Some(s.id.as_str()) == used);
        followed.or((!world.sensors.is_empty()).then_some(0))
    });
    // The choice of a vehicle belongs to one run.
    let choice_id = ui.id().with("target");
    let address = Arc::as_ptr(trace) as usize;
    let chosen = ui
        .data(|d| d.get_temp::<(usize, usize)>(choice_id))
        .filter(|c| c.0 == address)
        .map(|c| c.1);

    let area = r.shrink2(vec2(10., 7.));
    let side = (0.36 * area.width()).clamp(214., 330.);
    let tiles = Rect::from_min_size(area.min, vec2(area.width(), 40.));
    let below = Rect::from_min_max(pos2(area.left(), tiles.bottom() + 7.), area.max);
    let charts = Rect::from_min_max(below.min, pos2(below.right() - side - 10., below.bottom()));
    let numbers = Rect::from_min_max(pos2(below.right() - side, below.top()), below.max);

    let key = Key {
        trace: Arc::downgrade(trace),
        chosen,
        sensor,
        width: plot::width(charts) as usize,
    };
    let cache_id = ui.id().with("data");
    let data = ui
        .data(|d| d.get_temp::<Arc<Data>>(cache_id))
        .filter(|d| d.key.same(&key))
        .unwrap_or_else(|| {
            let data = Arc::new(Data::build(key, run, trace, count));
            ui.data_mut(|d| d.insert_temp(cache_id, data.clone()));
            data
        });

    let mut jump = summary(ui, tiles, trace, &data);
    jump = plot::lanes(ui, charts, &data, tick, count).or(jump);
    let now = readout::Now {
        run,
        trace,
        frame: &trace.frames[tick],
        state: &run.samples[tick].state,
        target: data.target,
        sensor,
    };
    if let Some(target) = now.show(ui, numbers) {
        ui.data_mut(|d| d.insert_temp(choice_id, (address, target)));
        ui.ctx().request_repaint();
    }
    jump
}

fn guide(ui: &Ui, r: Rect) {
    let p = ui.painter();
    let center = r.center();
    icon(p, center - vec2(0., 44.), 24., DIM, Icon::Car);
    for (dy, text, f, c) in [
        (
            -14.,
            "주변 교통과 센서를 쓰지 않은 시험입니다",
            bold(15.),
            WHITE,
        ),
        (
            12.,
            "주행 환경에서 앞차, 센서, ACC를 고르거나 ECU 또는 운전자 입력을 설정하세요.",
            font(13.),
            SOFT,
        ),
        (
            34.,
            "시험을 다시 실행하면 간격, 감지, 제어 결과가 여기에 표시됩니다.",
            font(13.),
            SOFT,
        ),
    ] {
        label(p, center + vec2(0., dy), Align2::CENTER_CENTER, text, f, c);
    }
}

/// Four results of the whole run. One with a recorded moment is a button.
fn summary(ui: &mut Ui, r: Rect, trace: &ExperimentTrace, data: &Data) -> Option<usize> {
    let (stats, world) = (&trace.stats, &trace.setup.lab.world);
    let step_s = |tick: usize| trace.frames[tick].time_us as f64 * 1e-6;
    let traffic = trace.setup.lab.target_count() > 0;
    let absent = |text: &str| {
        if traffic {
            text.to_owned()
        } else {
            "주변 차량 없음".into()
        }
    };
    let overlap = trace.stats.overlap_ticks > 0;
    let tiles = if !traffic && trace.setup.lab.follow_route.is_some() {
        let route_time = |tick: Option<usize>, none: &str| {
            tick.map_or_else(|| none.to_owned(), |at| format!("{:.3}초", step_s(at)))
        };
        [
            (
                "최대 중심선 편차",
                stats
                    .max_abs_offset_m
                    .map_or_else(|| "측정 없음".into(), |m| format!("{m:.3} m")),
                data.events.max_offset,
                false,
                "도로 끝을 지나기 전 차량 무게중심에서 도로 중심선까지 가장 멀어진 거리입니다.",
            ),
            (
                "최대 조향각",
                data.events.max_steer.map_or_else(
                    || "적용 없음".into(),
                    |t| {
                        format!(
                            "{:.2}°",
                            trace.frames[t].commands.steer_rad[0].abs().to_degrees()
                        )
                    },
                ),
                data.events.max_steer,
                false,
                "앞바퀴에 적용된 조향각의 절댓값이 가장 큰 시각입니다.",
            ),
            (
                "첫 도로 이탈",
                route_time(data.events.departed, "없음"),
                data.events.departed,
                data.events.departed.is_some(),
                "차량 무게중심이 선택한 도로 폭을 처음 벗어난 시각입니다. 차선 이탈과는 기준이 다릅니다.",
            ),
            (
                "도로 끝 통과",
                route_time(data.events.end, "미도달"),
                data.events.end,
                false,
                "도로 끝의 연장선을 지난 시각입니다. 이후 조향을 풀고 가감속은 유지합니다.",
            ),
        ]
    } else {
        [
            (
                "내 경로 최소 간격",
                stats.min_gap_m.map_or_else(
                    || {
                        absent(if trace.setup.lab.map.is_some() {
                            "전방에 대상 없음"
                        } else {
                            "경로에 앞차 없음"
                        })
                    },
                    |v| format!("{v:.2} m"),
                ),
                data.events.min_gap,
                false,
                "진행 방향과 겹친 차량이나 장애물까지의 가장 작은 종방향 간격입니다.",
            ),
            (
                "최소 충돌 예상 시간",
                stats
                    .min_ttc_s
                    .map_or_else(|| absent("접근 없음"), |v| format!("{v:.2}초")),
                data.events.min_ttc,
                false,
                "실제 간격을 접근 속도로 나눈 값(TTC) 중 가장 작은 값입니다. 겹치면 0초입니다.",
            ),
            (
                "차체 겹침",
                if overlap {
                    format!("{:.3}초", f64::from(stats.overlap_ticks) * data.step_s)
                } else {
                    absent("없음")
                },
                data.events.overlap,
                overlap,
                "다른 차량 또는 장애물과 차체 외곽이 겹친 표본 수에 계산 간격을 곱했습니다. 충돌 반력은 없습니다.",
            ),
            (
                "첫 감지",
                if world.sensors.is_empty() {
                    "센서 없음".into()
                } else {
                    data.events
                        .detection
                        .map_or_else(|| absent("감지 없음"), |t| format!("{:.3}초", step_s(t)))
                },
                data.events.detection,
                false,
                "물체를 담은 센서 결과가 처음 도착한 시각입니다. 전달 지연이 들어 있습니다.",
            ),
        ]
    };
    let mut jump = None;
    let w = (r.width() + 7.) / tiles.len() as f32;
    for (i, (name, value, at, bad, hint)) in tiles.into_iter().enumerate() {
        let a = rect(r.left() + i as f32 * w, r.top(), w - 7., r.height());
        let response = if at.is_some() {
            click(ui, ("event", i), a)
        } else {
            ui.interact(a, ui.id().with(("event", i)), Sense::hover())
        };
        response.widget_info(|| {
            let kind = if at.is_some() {
                WidgetType::Button
            } else {
                WidgetType::Label
            };
            WidgetInfo::labeled(kind, at.is_some(), format!("{name} {value}"))
        });
        let hot = at.is_some() && (response.hovered() || response.has_focus());
        let p = ui.painter_at(a);
        p.rect_filled(a, 5., if hot { ACTIVE } else { RAISED });
        outline(&p, a, if hot { MINT } else { BORDER });
        let color = match (bad, at) {
            (true, _) => BAD,
            (_, Some(_)) => WHITE,
            _ => SOFT,
        };
        let left = a.left() + 9.;
        label(
            &p,
            pos2(left, a.top() + 11.),
            Align2::LEFT_CENTER,
            name,
            font(11.5),
            DIM,
        );
        label(
            &p,
            pos2(left, a.top() + 28.),
            Align2::LEFT_CENTER,
            value,
            bold(13.),
            color,
        );
        if at.is_some() {
            icon(&p, a.right_bottom() - vec2(12., 12.), 11., DIM, Icon::Arrow);
        }
        let hint = match at {
            Some(t) => format!("{hint}\n누르면 {:.3}초로 이동합니다.", step_s(t)),
            None => hint.to_owned(),
        };
        if response.on_hover_text(hint).clicked() {
            jump = at;
        }
    }
    jump
}

fn kind_name(kind: SensorKind) -> &'static str {
    match kind {
        SensorKind::Radar => "레이더",
        SensorKind::Camera => "카메라",
        SensorKind::Lidar => "라이다",
        SensorKind::Ultrasonic => "초음파",
    }
}

/// Speed at which the bumper gap shrinks, m/s. The record holds the speed of
/// the other vehicle minus that of the car.
fn closing(t: &vms_lab::world::TargetState) -> f64 {
    if t.ahead {
        -t.relative_speed_mps
    } else {
        t.relative_speed_mps
    }
}

/// Range from the sensor to the nearest visible point in the last delivery.
fn measured(frame: &Frame, sensor: usize, target: usize) -> Option<f64> {
    let s = frame.sensors.get(sensor)?;
    s.captured_us?;
    let d = s.detections.iter().find(|d| d.target == target)?;
    Some(d.measurement.range_m)
}

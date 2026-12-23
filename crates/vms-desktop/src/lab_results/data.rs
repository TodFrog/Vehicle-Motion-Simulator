//! Chart data reduced once per run, choice and width. A frame of the user
//! interface never walks through the recorded ticks.
use super::*;
use std::sync::Weak;
use vms_lab::experiment::{Pedals, Stats};

/// A weak pointer keeps the address from being reused by a later run.
#[derive(Clone)]
pub struct Key {
    pub trace: Weak<ExperimentTrace>,
    pub chosen: Option<usize>,
    pub sensor: Option<usize>,
    pub width: usize,
}
impl Key {
    pub fn same(&self, other: &Self) -> bool {
        self.trace.ptr_eq(&other.trace)
            && (self.chosen, self.sensor, self.width) == (other.chosen, other.sensor, other.width)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Events {
    pub min_gap: Option<usize>,
    pub min_ttc: Option<usize>,
    pub overlap: Option<usize>,
    pub detection: Option<usize>,
    pub max_offset: Option<usize>,
    pub max_steer: Option<usize>,
    pub departed: Option<usize>,
    pub end: Option<usize>,
}

pub struct Line {
    pub name: &'static str,
    pub color: Color32,
    pub width: f32,
    /// Runs of recorded values. Between them the quantity did not exist.
    pub segments: Vec<Vec<(usize, f64)>>,
}

pub struct Lane {
    pub title: &'static str,
    pub unit: &'static str,
    pub hint: &'static str,
    pub lines: Vec<Line>,
    pub bounds: (f64, f64),
}

pub struct Data {
    pub key: Key,
    /// Vehicle shown in the charts, an index below the recorded four.
    pub target: Option<usize>,
    pub step_s: f64,
    pub events: Events,
    pub lanes: Vec<Lane>,
    /// First and last tick of each time the shown vehicle overlaps.
    pub overlaps: Vec<(usize, usize)>,
}

/// Extrema of each pixel in recorded order, so that a single tick stays visible.
pub fn reduce(
    count: usize,
    width: usize,
    value: impl Fn(usize) -> Option<f64>,
) -> Vec<Vec<(usize, f64)>> {
    let width = width.max(1);
    let mut out: Vec<Vec<(usize, f64)>> = Vec::new();
    // First, least, greatest and last of the open pixel.
    let mut open: Option<(usize, [(usize, f64); 4])> = None;
    let flush = |out: &mut Vec<Vec<(usize, f64)>>, mut p: [(usize, f64); 4]| {
        p.sort_by_key(|x| x.0);
        let line = out.last_mut().expect("open segment");
        for x in p {
            if line.last().is_none_or(|last| last.0 < x.0) {
                line.push(x);
            }
        }
    };
    for tick in 0..count {
        let Some(v) = value(tick).filter(|v| v.is_finite()) else {
            if let Some((_, p)) = open.take() {
                flush(&mut out, p);
            }
            continue;
        };
        let pixel = tick * width / count;
        let here = (tick, v);
        match &mut open {
            Some((at, p)) if *at == pixel => {
                if v < p[1].1 {
                    p[1] = here;
                }
                if v > p[2].1 {
                    p[2] = here;
                }
                p[3] = here;
            }
            _ => {
                if let Some((_, p)) = open.take() {
                    flush(&mut out, p);
                } else {
                    out.push(Vec::new());
                }
                open = Some((pixel, [here; 4]));
            }
        }
    }
    if let Some((_, p)) = open {
        flush(&mut out, p);
    }
    out
}

/// Range of all lines with a margin. Zero is always inside.
fn bounds(lines: &[Line]) -> (f64, f64) {
    let values = lines.iter().flat_map(|l| l.segments.iter().flatten());
    let (lo, hi) = values.fold((0.0_f64, 0.0_f64), |(a, b), &(_, v)| (a.min(v), b.max(v)));
    if hi - lo < 1e-6 {
        return (-1., 1.);
    }
    let margin = 0.08 * (hi - lo);
    (
        if lo < 0. { lo - margin } else { 0. },
        if hi > 0. { hi + margin } else { 0. },
    )
}

/// First ticks of the results of the run. The statistics cover all vehicles
/// but only four are recorded, so a moment can be unknown.
pub fn events(frames: &[Frame], stats: &Stats) -> Events {
    let targets = |f: &'_ Frame| f.targets.iter().flatten().copied().collect::<Vec<_>>();
    let mut e = Events::default();
    for (i, f) in frames.iter().enumerate() {
        if let Some(route) = f.tracking {
            if !route.past_end && Some(route.offset_m.abs()) == stats.max_abs_offset_m {
                e.max_offset.get_or_insert(i);
            }
            if Some(f.time_us) == stats.first_road_departure_us {
                e.departed = Some(i);
            }
            if Some(f.time_us) == stats.route_end_us {
                e.end = Some(i);
            }
            if f.applied_from_us.is_some()
                && e.max_steer.is_none_or(|prev| {
                    frames[prev].commands.steer_rad[0].abs() < f.commands.steer_rad[0].abs()
                })
            {
                e.max_steer = Some(i);
            }
        }
        for t in targets(f) {
            if e.min_gap.is_none() && t.in_path && Some(t.gap_m) == stats.min_gap_m {
                e.min_gap = Some(i);
            }
            if e.min_ttc.is_none() && t.ttc_s.is_some() && t.ttc_s == stats.min_ttc_s {
                e.min_ttc = Some(i);
            }
            if e.overlap.is_none() && t.overlap {
                e.overlap = Some(i);
            }
        }
        if e.detection.is_none()
            && f.sensors
                .iter()
                .any(|s| s.fresh && !s.detections.is_empty())
        {
            e.detection = Some(i);
        }
    }
    e
}

/// The recorded vehicle that came closest in the path, or the first present.
fn main_target(frames: &[Frame]) -> Option<usize> {
    let mut best: Option<(bool, f64, usize)> = None;
    for f in frames {
        for (i, t) in f.targets.iter().enumerate() {
            let Some(t) = t else { continue };
            let gap = if t.in_path { t.gap_m } else { f64::INFINITY };
            if best.is_none_or(|(path, least, _)| (t.in_path && !path) || gap < least) {
                best = Some((t.in_path, gap, i));
            }
        }
    }
    best.map(|b| b.2)
}

/// Row in use at a time, as in the simulation: the last one not in the future.
pub fn pedals(samples: &[Pedals], time_us: u64) -> Option<Pedals> {
    let n = samples.partition_point(|s| s.time_s <= time_us as f64 / 1e6);
    samples.get(n.checked_sub(1)?).copied()
}

impl Data {
    pub fn build(key: Key, run: &Run, trace: &ExperimentTrace, count: usize) -> Self {
        let frames = &trace.frames[..count];
        let lab = &trace.setup.lab;
        let recorded = frames[0].targets.len();
        let target = key
            .chosen
            .filter(|&i| i < recorded)
            .or_else(|| main_target(frames));
        let width = key.width;
        let line = |name, color, value: &dyn Fn(usize) -> Option<f64>| Line {
            name,
            color,
            width: 1.5,
            segments: reduce(count, width, value),
        };
        let mut lanes = Vec::new();
        let mut lane = |title, unit, hint, lines: Vec<Line>| {
            lanes.push(Lane {
                title,
                unit,
                hint,
                bounds: bounds(&lines),
                lines,
            });
        };
        let acc = lab.world.acc.is_some();
        if let Some(i) = target {
            let state = |k: usize| frames[k].targets[i].as_ref();
            let mut lines = vec![line("실제", MINT, &|k| state(k).map(|t| t.gap_m))];
            // With more vehicles the ACC may follow another one.
            if acc && lab.target_count() == 1 {
                // Wide and below, because both curves nearly coincide.
                let mut estimate = line("ACC 추정", BLUE, &|k| frames[k].acc?.gap_m);
                estimate.width = 4.;
                estimate.color = BLUE.gamma_multiply(0.6);
                lines.insert(0, estimate);
            }
            lane(
                "범퍼 간격",
                "m",
                "두 차의 범퍼 사이 거리입니다. 나란히 있으면 0입니다. ACC 추정은 측정값을 앞 범퍼 기준으로 바꾸고 지연 동안의 움직임을 더한 값입니다.",
                lines,
            );
            if let Some(s) = key.sensor {
                lane(
                    "센서 측정 거리",
                    "m",
                    "센서에서 물체의 보이는 가장 가까운 점까지의 거리입니다. 범퍼 간격과 기준점이 달라 따로 그립니다. 다음 결과가 도착할 때까지 같은 값을 유지합니다.",
                    vec![line("도착한 값", BLUE, &|k| measured(&frames[k], s, i))],
                );
            }
            lane(
                "접근 속도",
                "km/h",
                "간격이 줄어드는 빠르기입니다. 간격이 벌어지면 음수입니다.",
                vec![line("실제", MINT, &|k| {
                    state(k).map(|t| closing(t) * 3.6)
                })],
            );
        }
        if acc {
            lane(
                "가속도",
                "m/s²",
                "ACC가 요구한 값과 차체에 실제로 생긴 앞뒤 가속도입니다. 제동이면 음수입니다.",
                vec![
                    line("차체", SOFT, &|k| Some(run.samples[k].obs.body_ax_mps2)),
                    line("ACC 요구", MINT, &|k| Some(frames[k].acc?.accel_mps2)),
                ],
            );
        }
        if let Some(driver) = &lab.driver {
            let at = |k: usize| pedals(&driver.samples, frames[k].time_us);
            lane(
                "운전자 입력",
                "%",
                "기록된 핸들과 페달 값입니다. 핸들은 왼쪽이 양수입니다.",
                vec![
                    line("핸들", BLUE, &|k| Some(at(k)?.steering * 100.)),
                    line("가속", MINT, &|k| Some(at(k)?.throttle * 100.)),
                    line("브레이크", BAD, &|k| Some(at(k)?.brake * 100.)),
                ],
            );
        }
        let applied = |k: usize| frames[k].applied_from_us.map(|_| &frames[k].commands);
        if lab.follow_route.is_some() {
            lane(
                "중심선 편차",
                "m",
                "차량 무게중심에서 선택한 도로 중심선까지의 거리입니다. 왼쪽은 양수입니다. 도로 끝을 지난 뒤에는 표시하지 않습니다.",
                vec![line("왼쪽 +", MINT, &|k| {
                    let t = frames[k].tracking?;
                    (!t.past_end).then_some(t.offset_m)
                })],
            );
            let mut issued = line("제어 명령", BLUE, &|k| {
                Some(frames[k].tracking?.steering_rad.to_degrees())
            });
            issued.width = 3.5;
            lane(
                "앞바퀴 조향각",
                "°",
                "경로를 따라가도록 계산한 조향각과 ECU 지연을 거쳐 바퀴에 적용된 각도입니다. 두 선이 겹치면 같은 값입니다.",
                vec![
                    issued,
                    line("적용", MINT, &|k| {
                        Some(applied(k)?.steer_rad[0].to_degrees())
                    }),
                ],
            );
        }
        if lab.follow_route.is_none()
            || frames
                .iter()
                .any(|f| f.commands.drive_nm != [0.; 4] || f.commands.brake_nm != [0.; 4])
        {
            lane(
                "적용된 토크 명령",
                "N·m",
                "그 시각에 바퀴로 보낸 명령을 네 바퀴에 대해 더한 값입니다. 첫 명령이 도착하기 전에는 선이 없습니다.",
                vec![
                    line("구동", MINT, &|k| Some(applied(k)?.drive_nm.iter().sum())),
                    line("제동", BAD, &|k| Some(applied(k)?.brake_nm.iter().sum())),
                ],
            );
        }
        let mut overlaps: Vec<(usize, usize)> = Vec::new();
        if let Some(i) = target {
            for (k, f) in frames.iter().enumerate() {
                if f.targets[i].is_some_and(|t| t.overlap) {
                    match overlaps.last_mut() {
                        Some(last) if last.1 + 1 == k => last.1 = k,
                        _ => overlaps.push((k, k)),
                    }
                }
            }
        }
        Self {
            key,
            target,
            step_s: f64::from(run.case.step_us) * 1e-6,
            events: events(frames, &trace.stats),
            lanes,
            overlaps,
        }
    }
}

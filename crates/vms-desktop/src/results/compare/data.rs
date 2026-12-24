//! The compared values: extremes, final values and curves, reduced once per pair of runs.
use super::relation::{Relation, relate_runs, summary};
use crate::{results::signals::Signal, work::Run};
use std::sync::Arc;
use vms_runner::full::{Case, Sample};
use vms_vehicle::idx;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Rule {
    /// Largest magnitude.
    Peak,
    Min,
    Last,
    /// Travelled length of the plan-view path.
    Length,
}

pub(super) struct Metric {
    pub(super) name: &'static str,
    /// Open question where it differs from the name of the signal, see `signals`.
    pub(super) curve: &'static str,
    pub(super) unit: &'static str,
    pub(super) rule: Rule,
    signal: Option<Signal>,
    at: fn(&Sample) -> f64,
}

const fn metric(name: &'static str, curve: &'static str, signal: Signal, rule: Rule) -> Metric {
    let row = signal.row();
    Metric {
        name,
        curve,
        unit: row.unit,
        rule,
        signal: Some(signal),
        at: row.at,
    }
}

pub(super) const METRICS: &[Metric] = &[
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
        signal: None,
        at: lightest,
    },
    metric("최종 속도", "주행 속도", Signal::Speed, Rule::Last),
    Metric {
        name: "이동 거리",
        curve: "차량 경로",
        unit: "m",
        rule: Rule::Length,
        signal: None,
        at: |s| s.state[idx::X],
    },
    metric("최종 옆 위치", "차량 경로", Signal::BodyY, Rule::Last),
];

/// The last two rows share the plan view: series X and Y instead of a signal.
pub(super) const X: usize = METRICS.len() - 2;
pub(super) const Y: usize = METRICS.len() - 1;
const _: () = assert!(matches!(METRICS[X].rule, Rule::Length));

/// Not `Signal::MinimumLoad`: f64::min drops NaN, which would hide an invalid wheel.
fn lightest(s: &Sample) -> f64 {
    let load = &s.obs.tire_fz_n;
    if load.iter().any(|z| z.is_nan()) {
        f64::NAN
    } else {
        load.iter().copied().fold(f64::INFINITY, f64::min)
    }
}

/// First picture to show: the one the experiment is about.
pub(super) fn opening(c: &Case) -> usize {
    let u = &c.input.controls;
    let pedal = u.program.is_some_and(|p| p.pedal != 0.);
    if u.front_steer_deg != 0. || u.rear_steer_deg != 0. {
        Y
    } else if u.brake_nm != 0. || u.front_drive_nm != 0. || u.rear_drive_nm != 0. || pedal {
        row_of(Signal::Speed)
    } else {
        row_of(Signal::Vertical)
    }
}

fn row_of(signal: Signal) -> usize {
    let found = METRICS.iter().position(|m| m.signal == Some(signal));
    found.expect("a compared signal")
}

/// Identifies a result without comparing its samples. Runs are deterministic
/// in their case, and holding the terrain keeps its address from being reused.
pub(super) struct Key {
    address: usize,
    count: usize,
    run_id: Option<String>,
    pub(super) case: Case,
    // Keep the experiment alive so an allocator cannot reuse its address.
    setup: Option<Arc<crate::work::Setup>>,
}

impl Key {
    pub(super) fn new(run: &Run) -> Self {
        Self {
            address: run.samples.as_ptr() as usize,
            count: run.samples.len(),
            run_id: run.run_id.clone(),
            case: run.case.clone(),
            setup: run.experiment.as_ref().map(|e| Arc::clone(&e.setup)),
        }
    }
    pub(super) fn matches(&self, run: &Run) -> bool {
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

pub(super) struct Trace {
    pub(super) key: Key,
    pub(super) label: String,
    pub(super) step_s: f64,
    pub(super) series: Vec<Vec<f64>>,
    /// Value and time. None if any contributing sample is not finite.
    pub(super) stats: Vec<Option<(f64, f64)>>,
}

impl Trace {
    fn new(run: &Run) -> Self {
        let step_s = f64::from(run.case.step_us) * 1e-6;
        let mut series = vec![Vec::with_capacity(run.samples.len()); METRICS.len()];
        for s in &run.samples {
            for (out, metric) in series.iter_mut().zip(METRICS) {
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
    pub(super) fn duration(&self) -> f64 {
        self.series[0].len().saturating_sub(1) as f64 * self.step_s
    }
    pub(super) fn finite(&self, i: usize) -> bool {
        self.series[i].iter().all(|v| v.is_finite())
    }
    /// Sample recorded at exactly this time, if there is one.
    pub(super) fn at(&self, time_s: f64) -> Option<usize> {
        let k = (time_s / self.step_s).round();
        ((k * self.step_s - time_s).abs() < 1e-9 && k >= 0. && (k as usize) < self.series[0].len())
            .then_some(k as usize)
    }
}

pub(super) struct Comparison {
    pub(super) base: Trace,
    pub(super) now: Trace,
    pub(super) relation: Relation,
    pub(super) headline: String,
    /// Same duration, so that extremes and final values cover the same time.
    pub(super) same_span: bool,
    /// Largest sample-by-sample difference; needs an identical time grid.
    pub(super) gaps: Option<Vec<Option<f64>>>,
}

impl Comparison {
    pub(super) fn new(base: &Run, now: &Run) -> Self {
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

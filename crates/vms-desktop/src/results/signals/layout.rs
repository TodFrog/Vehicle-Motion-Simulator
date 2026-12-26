//! Keep the time scale common to both channels and reserve a separate gutter for values.
use crate::ui::{plot::*, theme::*, widgets::*};
use eframe::egui::*;

pub(super) struct GraphLayout {
    pub chart: Rect,
    pub controls: f32,
    pub export: Rect,
}

impl GraphLayout {
    pub fn new(area: Rect) -> Self {
        let controls = if area.width() < 700. { 168. } else { 184. };
        let chart = Rect::from_min_max(
            area.min + vec2(controls + 70., 12.),
            area.max - vec2(9., 32.),
        );
        let export = rect(area.left(), area.bottom() - 30., controls, 29.);
        Self {
            chart,
            controls,
            export,
        }
    }

    pub fn lane(&self, row: usize) -> Rect {
        let h = (self.chart.height() - 20.) / 2.;
        rect(
            self.chart.left(),
            self.chart.top() + row as f32 * (h + 20.),
            self.chart.width(),
            h,
        )
    }

    pub fn time_axis(&self, p: &Painter, total: f64) {
        let a = self.chart;
        // Halving a whole number of microseconds up to three times is exact at nine places.
        // Allow extra room for the last label, which extends entirely to the left.
        let mut count = if a.width() >= 520. { 8 } else { 4 };
        loop {
            let spacing = a.width() / count as f32;
            let labels: Vec<_> = (0..=count)
                .map(|i| {
                    let time = total * i as f64 / count as f64;
                    let text = format!("{time:.9}");
                    let seconds = text.trim_end_matches('0').trim_end_matches('.');
                    p.layout_no_wrap(format!("{seconds} s"), mono(12.), SOFT)
                })
                .collect();
            if count > 2
                && (spacing < 65. || labels.iter().any(|l| l.size().x * 1.5 + 12. > spacing))
            {
                count /= 2;
                continue;
            }
            for (i, text) in labels.into_iter().enumerate() {
                let x = a.left() + i as f32 * spacing;
                for lane in [self.lane(0), self.lane(1)] {
                    line(p, pos2(x, lane.top()), pos2(x, lane.bottom()), BORDER);
                }
                let left = (x - text.size().x / 2.).min(a.right() - text.size().x);
                p.galley(pos2(left, a.bottom() + 10.), text, SOFT);
            }
            break;
        }
    }
}

pub(super) fn sample_time(seconds: f64, step_us: u32) -> String {
    let digits = if step_us.is_multiple_of(1000) {
        3
    } else if step_us.is_multiple_of(100) {
        4
    } else if step_us.is_multiple_of(10) {
        5
    } else {
        6
    };
    format!("{seconds:.digits$} s")
}

pub(super) fn reading(v: f64) -> String {
    match v.abs() {
        0. => "0.000".into(),
        a if !(0.001..1e6).contains(&a) => format!("{v:.4e}"),
        a if a < 0.1 => format!("{v:.5}"),
        a if a >= 1000. => format!("{v:.1}"),
        _ => format!("{v:.3}"),
    }
}

fn tick_label(v: f64, step: f64) -> String {
    if v == 0. {
        "0".into()
    } else if step < 0.0001 || v.abs() >= 1e6 {
        let label = format!("{v:.2e}");
        if label.len() <= 8 {
            label
        } else {
            format!("{v:.1e}")
        }
    } else {
        format!("{:.*}", decimals(step), v)
    }
}

pub(super) fn value_axis(p: &Painter, lane: Rect, range: [f64; 2]) -> (f64, f64) {
    let span = range[1] - range[0];
    // Preserve sub-micro signals. Only a truly flat zero trace needs a default scale.
    let (lo, hi) = if span > 0. && span < 1e-7 {
        let padding = (span * 0.1).max(f64::MIN_POSITIVE);
        (range[0] - padding, range[1] + padding)
    } else {
        bounds(&range)
    };
    let divisions = (lane.height() / 20.).floor().clamp(3., 8.);
    let step = tick_step(hi - lo, f64::from(divisions));
    let y = y_in(lane, (lo, hi));
    // The coarse grid may contain only zero. Label both limits at the resolution
    // used by bounds(), then zero and finally any intermediate ticks that fit.
    let precision = if span == 0. {
        1.
    } else {
        10f64.powf(span.log10().floor()) * 0.1
    };
    let grid = (lo / step).ceil() as i32..=(hi / step).floor() as i32;
    let mut occupied: Vec<f32> = Vec::with_capacity(11);
    for v in [lo, hi, 0.]
        .into_iter()
        .chain(grid.filter(|&i| i != 0).map(|i| f64::from(i) * step))
    {
        let at = pos2(lane.left(), y(v));
        let fits = occupied.iter().all(|&other| (at.y - other).abs() >= 18.);
        if v == 0. || fits {
            line(
                p,
                at,
                pos2(lane.right(), at.y),
                if v == 0. { ZERO } else { BORDER },
            );
        }
        if !fits {
            continue;
        }
        occupied.push(at.y);
        label(
            p,
            at - vec2(8., 0.),
            Align2::RIGHT_CENTER,
            tick_label(v, precision.min(step)),
            mono(12.),
            SOFT,
        );
    }
    (lo, hi)
}

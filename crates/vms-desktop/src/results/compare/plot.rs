//! The two curves of one value, or the two paths from above.
use super::{data::*, text};
use crate::{
    app::Workbench,
    ui::{plot, theme::*, widgets::*},
};
use eframe::egui::*;

/// The baseline is wide and underneath, so equal curves both stay visible.
pub(super) fn strokes() -> [Stroke; 2] {
    [
        Stroke::new(4.2_f32, rgb(74, 112, 178)),
        Stroke::new(1.6_f32, MINT),
    ]
}

/// Round interval giving at most `n` divisions of `span`.
pub(super) fn tick_step(span: f64, n: f64) -> f64 {
    let raw = span / n;
    let unit = 10f64.powf(raw.log10().floor());
    [1., 2., 5., 10.]
        .into_iter()
        .map(|k| k * unit)
        .find(|&s| s >= raw * 0.999)
        .unwrap_or(10. * unit)
}

pub(super) fn decimals(step: f64) -> usize {
    (-step.log10().floor()).clamp(0., 6.) as usize
}

impl Workbench {
    pub(super) fn compare_curve(&mut self, ui: &mut Ui, r: Rect, c: &Comparison, i: usize) {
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
        if plot::scrub(ui, "compare-curve", a, &mut t, span) {
            self.time = t.min(self.duration());
            self.playing = false;
        }
        let traces = [&c.base, &c.now];
        let (mut lo, mut hi) = (0_f64, 0_f64);
        for v in traces.iter().flat_map(|t| &t.series[i]) {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        let (lo, hi) = plot::bounds(&[lo, hi]);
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
            let points = plot::trace_points(v, pixels)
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
    pub(super) fn compare_path(&self, ui: &mut Ui, r: Rect, c: &Comparison) {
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

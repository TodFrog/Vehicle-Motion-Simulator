//! The road under the wheels over time.
use crate::{
    app::Workbench,
    ui::{names, plot::*, theme::*, widgets::*},
};
use eframe::egui::*;

impl Workbench {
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
        for (i, name) in names::WHEELS.into_iter().enumerate() {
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
}

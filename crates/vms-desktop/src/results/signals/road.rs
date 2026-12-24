//! The road under the wheels over time.
use super::curve::Curve;
use crate::{
    app::Workbench,
    ui::{names, plot::*, theme::*, widgets::*},
};
use eframe::egui::*;
use vms_runner::full::Sample;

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
        let axes = Axes {
            p: &p,
            area: chart,
            below: (13., 11.),
            left: (6., 10.5),
        };
        for j in 0..=4 {
            let x = chart.left() + chart.width() * j as f32 / 4.;
            let digits = if total < 0.01 {
                7
            } else if total < 1. {
                4
            } else {
                2
            };
            axes.column(x, BORDER, format!("{:.digits$}", total * j as f64 / 4.));
        }
        let samples = &self.run.samples;
        let height_mm = |i: usize| move |s: &Sample| 1000. * s.obs.road_m[i];
        let curves: [_; 4] = std::array::from_fn(|i| {
            Curve::of(ui, ("road", i), samples, chart.width(), height_mm(i))
        });
        let ranges = curves.iter().flat_map(|c| c.range);
        let max_mm = ranges.map(f64::abs).fold(0., f64::max);
        let (lo, hi) = bounds(&[-max_mm, max_mm]);
        let height = chart.height() / 4.;
        for (i, name) in names::WHEELS.into_iter().enumerate() {
            let mid = chart.top() + (i as f32 + 0.5) * height;
            let ypos = |v: f64| mid - (v / (hi - lo)) as f32 * (height - 14.);
            let color = if i % 2 == 0 { MINT } else { BLUE };
            let now = height_mm(i)(&samples[idx]);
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
                value(now),
                mono(13.),
                color,
            );
            for v in [lo, 0., hi] {
                let shade = if v == 0. { ZERO } else { BORDER };
                axes.row(ypos(v), shade, value(v));
            }
            let points = curves[i].points.iter();
            let points = points.map(|&(j, v)| pos2(xpos(j), ypos(v))).collect();
            p.add(Shape::line(points, Stroke::new(1.8_f32, color)));
            p.circle_filled(pos2(xpos(idx), ypos(now)), 3.3, color);
        }
        line(
            &p,
            pos2(xpos(idx), chart.top()),
            pos2(xpos(idx), chart.bottom()),
            WHITE,
        );
    }
}

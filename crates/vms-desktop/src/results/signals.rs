//! Two signals of the run over time, with the tick of the picture.
use crate::{
    app::Workbench,
    ui::{plot::*, theme::*, widgets::*},
};
use eframe::egui::*;
use vms_vehicle::Track;

mod catalog;
mod road;

use catalog::SIGNALS;
pub use catalog::Signal;

impl Workbench {
    pub(super) fn graphs(&mut self, ui: &mut Ui, r: Rect) {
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
            let signal = selected.unwrap_or(recommended).row();
            ComboBox::from_id_salt(("y-axis", row))
                .width(name_width - 3.)
                .selected_text(RichText::new(signal.name).font(bold(12.5)))
                .show_ui(&mut child, |ui| {
                    ui.selectable_value(selected, None, "자동 (시험별 추천)")
                        .on_hover_text("현재 시험에 어울리는 신호를 표시합니다. 아래에서 직접 고른 신호는 시험을 바꿔도 유지됩니다.");
                    ui.separator();
                    for option in SIGNALS {
                        ui.selectable_value(selected, Some(option.id), option.name)
                            .on_hover_text(option.help);
                    }
                })
                .response
                .on_hover_text(signal.help);
            let val = (signal.at)(sample);
            label(
                &p,
                pos2(r.left() + 6., a.center().y + 16.),
                Align2::LEFT_CENTER,
                format!("{}  {}", value(val), signal.unit),
                mono(13.),
                color,
            );
            let values: Vec<_> = self.run.samples.iter().map(signal.at).collect();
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

    pub fn recommended_signals(&self) -> [Signal; 2] {
        let case = &self.run.case;
        if let Some(channels) = Signal::for_scenario(case) {
            return channels;
        }
        let c = &case.input;
        if c.controls.brake_nm > 0.
            || c.controls.front_drive_nm != 0.
            || c.controls.rear_drive_nm != 0.
            || c.controls.program.is_some_and(|p| p.pedal > 0.)
        {
            [Signal::Longitudinal, Signal::Speed]
        } else if c.controls.front_steer_deg != 0. || c.controls.rear_steer_deg != 0. {
            [Signal::Lateral, Signal::YawRate]
        } else if c.road.track == Track::Both && self.run.case.terrain.is_none() {
            [Signal::Vertical, Signal::Pitch]
        } else {
            [Signal::Vertical, Signal::Roll]
        }
    }
}

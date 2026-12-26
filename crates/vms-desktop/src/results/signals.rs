//! Two signals of the run over time, with the tick of the picture.
use crate::{
    app::Workbench,
    ui::{plot::*, theme::*, widgets::*},
};
use eframe::egui::*;
use vms_vehicle::Track;

mod catalog;
mod curve;
mod layout;
mod road;
#[cfg(test)]
mod tests;

use catalog::SIGNALS;
pub use catalog::Signal;
use curve::Curve;
use layout::{GraphLayout, reading, sample_time};

impl Workbench {
    /// Resolve automatic channels against the displayed run, including when exporting.
    pub(crate) fn graph_signals(&self) -> [Signal; 2] {
        let recommended = self.recommended_signals();
        std::array::from_fn(|i| self.choices.channels[i].unwrap_or(recommended[i]))
    }

    pub(super) fn graphs(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter_at(r);
        let layout = GraphLayout::new(r);
        let chart = layout.chart;
        let total = self.duration();
        if scrub(ui, "graphs", chart, &mut self.time, total) {
            self.playing = false;
        }
        let idx = self.tick();
        let end = (self.run.samples.len() - 1).max(1);
        let sample = &self.run.samples[idx];
        let x = |i: usize| chart.left() + chart.width() * (i as f32 / end as f32);
        let cursor = x(idx);
        label(
            &p,
            r.left_top() + vec2(4., 10.),
            Align2::LEFT_CENTER,
            format!(
                "현재  {}",
                sample_time(sample.time_s, self.run.case.step_us)
            ),
            bold(13.),
            WHITE,
        );
        layout.time_axis(&p, total);
        for (row, id) in self.graph_signals().into_iter().enumerate() {
            let a = layout.lane(row);
            let color = if row == 0 { MINT } else { BLUE };
            let signal = id.row();
            let box_r = rect(r.left(), a.center().y - 26., layout.controls, 29.);
            select_signal(ui, row, box_r, &mut self.choices.channels[row], id);
            let val = (signal.at)(sample);
            label(
                &p,
                pos2(r.left() + 6., a.center().y + 19.),
                Align2::LEFT_CENTER,
                format!("{}  {}", reading(val), signal.unit),
                mono(15.),
                color,
            );
            let curve = Curve::of(ui, signal.id, &self.run.samples, a.width(), signal.at);
            let ypos = y_in(a, layout::value_axis(&p, a, curve.range));
            let pts = curve
                .points
                .iter()
                .map(|&(i, v)| pos2(x(i), ypos(v)))
                .collect();
            p.add(Shape::line(pts, Stroke::new(2_f32, color)));
            let mut y = a.top();
            while y < a.bottom() {
                line(
                    &p,
                    pos2(cursor, y),
                    pos2(cursor, (y + 3.).min(a.bottom())),
                    WHITE,
                );
                y += 6.;
            }
            let marker = pos2(cursor, ypos(val));
            p.circle(marker, 4., color, Stroke::new(1.5_f32, BG));
        }
        let hint = self.graph_export_hint();
        let export = button(
            ui,
            "graph-export",
            layout.export,
            "그래프 내보내기",
            false,
            hint.is_ok(),
        );
        if export.has_focus() {
            outline(&p, layout.export, MINT);
        }
        if export
            .on_hover_text(hint.unwrap_or_else(|reason| reason))
            .clicked()
            && hint.is_ok()
        {
            self.open_graph_export();
        }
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

fn select_signal(ui: &mut Ui, row: usize, area: Rect, selected: &mut Option<Signal>, id: Signal) {
    let mut child = ui.new_child(UiBuilder::new().id_salt(("channel", row)).max_rect(area));
    ComboBox::from_id_salt(("y-axis", row))
        .width(area.width())
        .selected_text(RichText::new(id.row().name).font(bold(12.5)))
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
        .on_hover_text(id.row().help);
}

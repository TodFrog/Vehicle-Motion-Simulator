//! Load, force and slip of the four wheels at one tick.
use super::MARGIN;
use crate::{
    app::Workbench,
    ui::{names, theme::*, widgets::*},
};
use eframe::egui::*;
use vms_vehicle::idx;

impl Workbench {
    pub(super) fn wheels(&mut self, ui: &mut Ui, r: Rect) {
        // It may use the margin as well.
        let p = &ui.painter_at(r + MARGIN);
        let s = &self.run.samples[self.tick()];
        let step = (r.height() / 6.).min(38.);
        let x = |j: usize| r.left() + r.width() * [0.012, 0.29, 0.46, 0.64, 0.81, 0.99][j];
        p.rect_filled(rect(r.left(), r.top(), r.width(), step), 4., RAISED);
        for (j, text) in [
            "바퀴",
            "하중 [N]",
            "압축 [mm]",
            "회전 [rad/s]",
            "조향각 [°]",
            "노면 [mm]",
        ]
        .into_iter()
        .enumerate()
        {
            label(
                p,
                pos2(x(j), r.top() + step * 0.5),
                if j == 0 {
                    Align2::LEFT_CENTER
                } else {
                    Align2::RIGHT_CENTER
                },
                text,
                bold(12.5),
                SOFT,
            );
        }
        for (i, name) in names::WHEELS_IN_TABLE.into_iter().enumerate() {
            let cy = r.top() + step * (i as f32 + 1.5);
            label(
                p,
                pos2(x(0), cy),
                Align2::LEFT_CENTER,
                name,
                font(13.),
                WHITE,
            );
            let o = &s.obs;
            for (j, v) in [
                o.tire_fz_n[i],
                o.compression_m[i] * 1000.,
                s.state[idx::SPIN + i],
                o.steer_rad[i].to_degrees(),
                o.road_m[i] * 1000.,
            ]
            .into_iter()
            .enumerate()
            {
                label(
                    p,
                    pos2(x(j + 1), cy),
                    Align2::RIGHT_CENTER,
                    format!("{v:.2}"),
                    mono(12.5),
                    if j == 0 && v <= 0. {
                        BAD
                    } else if j == 0 {
                        MINT
                    } else {
                        WHITE
                    },
                );
            }
            line(
                p,
                pos2(r.left(), cy + step * 0.5),
                pos2(r.right(), cy + step * 0.5),
                BORDER,
            );
        }
        label(
            p,
            pos2(x(0), r.top() + 5.5 * step),
            Align2::LEFT_CENTER,
            format!(
                "{:.3} s      총 수직하중  {:.1} N      접지 바퀴  {} / 4",
                s.time_s,
                s.obs.tire_fz_n.iter().sum::<f64>(),
                s.obs.tire_fz_n.iter().filter(|&&z| z > 0.).count()
            ),
            font(13.),
            SOFT,
        );
    }
}

//! The windows in which something is chosen before a test: vehicle, scenario, method and reset.
use crate::{
    app::Workbench,
    ui::{icons::*, theme::*, widgets::*},
};
use eframe::egui::*;

mod reset;
mod scenarios;
mod solver;
mod vehicles;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Vehicles,
    Scenarios,
    Solver,
    Reset,
}

impl Workbench {
    pub fn pickers(&mut self, ctx: &Context) {
        let Some(panel) = self.studio.panel else {
            return;
        };
        let (title, width): (&str, f32) = match panel {
            Panel::Vehicles => ("차량 선택", 850.),
            Panel::Scenarios => ("시나리오 찾기", 880.),
            Panel::Solver => ("계산 방법 고르기", 520.),
            Panel::Reset => ("되돌릴 항목 선택", 430.),
        };
        let frame = Frame::new()
            .fill(PANEL)
            .corner_radius(12)
            .stroke(Stroke::new(1_f32, BORDER))
            .inner_margin(22);
        let response = Modal::new(Id::new(("selector", panel as u8)))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(162))
            .show(ctx, |ui| {
                ui.set_width(width.min(ctx.screen_rect().width() - 80.));
                let r = ui.allocate_space(vec2(ui.available_width(), 31.)).1;
                label(
                    ui.painter(),
                    r.left_center(),
                    Align2::LEFT_CENTER,
                    title,
                    bold(21.),
                    WHITE,
                );
                if icon_button(
                    ui,
                    "close-picker",
                    Rect::from_center_size(r.right_center() - vec2(15., 0.), vec2(30., 30.)),
                    Icon::Close,
                    "닫기   Esc",
                    false,
                )
                .clicked()
                {
                    self.studio.panel = None;
                }
                ui.add_space(2.);
                match panel {
                    Panel::Vehicles => self.vehicles(ui),
                    Panel::Scenarios => self.library(ui, ctx),
                    Panel::Solver => self.solvers(ui, ctx),
                    Panel::Reset => self.reset_menu(ui, ctx),
                }
            });
        if response.should_close() {
            self.studio.panel = None;
        }
    }
}

//! The frame around a settings page: title, details button, reset and what is wrong with the input.
use super::*;
use crate::{pages::Extra, ui::form::*};
use vms_runner::full::MAX_TICKS;

impl Workbench {
    pub(crate) fn inspector(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        self.refresh_validation();
        let page = self.section.row();
        let pos = r.left_top();
        icon(&p, pos + vec2(22., 25.), 17., SOFT, Icon::Sliders);
        label(
            &p,
            pos + vec2(41., 25.),
            Align2::LEFT_CENTER,
            page.title,
            bold(15.),
            WHITE,
        );
        let enabled = !self.busy();
        if page.extra == Extra::MapEditor {
            if button(
                ui,
                "large-map",
                rect(r.right() - 129., pos.y + 10., 80., 29.),
                "지도 편집",
                false,
                enabled && !self.paused(),
            )
            .clicked()
            {
                self.map_editor.open_editor();
            }
        } else {
            let open = &mut self.choices.open[page.id];
            if button(
                ui,
                "detail-top",
                rect(r.right() - 129., pos.y + 10., 80., 29.),
                if *open {
                    "간편 설정"
                } else {
                    "세부 설정"
                },
                false,
                enabled,
            )
            .clicked()
            {
                *open = !*open;
                let below = *open && page.extra == Extra::DetailsBelow;
                ui.ctx()
                    .data_mut(|d| d.insert_temp(Id::new("focus-details"), below));
            }
        }
        if icon_button(
            ui,
            "restore",
            rect(r.right() - 44., pos.y + 10., 30., 30.),
            Icon::Reset,
            "되돌릴 조건 선택",
            false,
        )
        .clicked()
            && !self.busy()
        {
            self.choices.panel = Some(Panel::Reset);
        }
        line(&p, pos + vec2(0., 49.), pos + vec2(r.width(), 49.), BORDER);
        let content = rect(
            r.left() + 15.,
            r.top() + 61.,
            r.width() - 25.,
            r.height() - 70.,
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt("settings")
                .max_rect(content)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(content);
        if self.busy() {
            child.disable();
        }
        // ScrollArea normally applies a scroll_to_rect request on the next
        // frame. Remember the actual, laid-out position even while collapsed,
        // so the header button can put the very first frame at the right row.
        let anchor = Id::new(("detail-anchor", self.section as u8));
        let focus = ctx.data(|d| d.get_temp::<bool>(Id::new("focus-details")));
        let mut area = ScrollArea::vertical()
            .id_salt(("inspector", self.section as u8))
            .animated(false)
            .auto_shrink([false; 2]);
        if let Some(request) = focus {
            let offset = if request {
                ctx.data(|d| d.get_temp::<f32>(anchor)).unwrap_or_default()
            } else {
                0.
            };
            area = area.vertical_scroll_offset(offset);
        }
        let drawn = area.show_viewport(&mut child, |ui, viewport| {
            ctx.data_mut(|d| d.insert_temp(Id::new("detail-origin"), (anchor, ui.cursor().min.y)));
            ui.set_width((content.width() - 9.).max(170.));
            if ui
                .ctx()
                .data(|d| d.get_temp::<bool>(Id::new("focus-details")))
                == Some(false)
            {
                ui.scroll_to_rect(
                    Rect::from_min_size(ui.cursor().min, Vec2::splat(1.)),
                    Some(Align::Min),
                );
                ui.ctx()
                    .data_mut(|d| d.remove::<bool>(Id::new("focus-details")));
            }
            if let Some((hint, raw)) = &self.equipment.problem {
                ui.label(RichText::new(hint).font(font(13.)).color(BAD))
                    .on_hover_text(raw);
                steady(ui, "repair", |ui| self.repair(ui));
            }
            if let Some(problem) = &self.choices.named_error {
                ui.label(RichText::new(problem).color(BAD));
            }
            steady(ui, "inspector-fields", |ui| (page.draw)(self, ui));
            ui.add_space(14.);
            ctx.data_mut(|d| d.remove::<(Id, f32)>(Id::new("detail-origin")));
            viewport.top()
        });
        // A newly visible validation warning or a short form can change the
        // maximum offset. Resolve it before presenting this click, never in a
        // continuous scroll or drag.
        if focus.is_some() && (drawn.state.offset.y - drawn.inner).abs() > 1. {
            ctx.request_discard("resolve changed inspector height");
        }
        #[cfg(test)]
        ctx.data_mut(|d| {
            d.insert_temp(
                Id::new("inspector-drawn"),
                (drawn.inner, drawn.state.offset.y),
            )
        });
        if !self.busy()
            && self
                .equipment
                .checked
                .as_ref()
                .is_some_and(|old| self.draft != *old)
        {
            let old = self.equipment.checked.take().expect("checked above");
            self.apply_edit(&old);
            self.edited();
        }
    }

    fn repair(&mut self, ui: &mut Ui) {
        if !(1..=1000).contains(&self.draft.step_us) {
            if action(ui, "fix-dt", "간격을 1 ms로 변경", true) {
                self.draft.step_us = 1000;
            }
        } else if !(1..=MAX_TICKS).contains(&self.draft.ticks())
            || !self.draft.duration_us.is_multiple_of(self.draft.step_us)
        {
            let dt = self.draft.step_us;
            let us = ((self.draft.duration_us as f64 / dt as f64).round() as u32)
                .clamp(1, MAX_TICKS)
                * dt;
            if action(
                ui,
                "fix-duration",
                &format!("시험 시간을 {:.6}초로 맞추기", us as f64 / 1e6),
                true,
            ) {
                self.draft.duration_us = us;
            }
        } else if self.draft.method == Method::Rk4
            && action(ui, "fix-method", "빠른 계산 사용", true)
        {
            self.draft.method = Method::Ros2w;
        }
    }
}

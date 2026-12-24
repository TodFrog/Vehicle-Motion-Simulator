//! Every built-in test, by group and search words.
use crate::{
    app::Workbench,
    ui::{form::*, theme::*, widgets::*},
};
use eframe::egui::*;
use vms_runner::full::scenarios::ALL;

impl Workbench {
    pub(super) fn library(&mut self, ui: &mut Ui, ctx: &Context) {
        let mut groups = vec![];
        for test in ALL {
            if !groups.contains(&test.group) {
                groups.push(test.group);
            }
        }
        let w = ui.available_width();
        ui.horizontal(|ui| {
            ui.add_sized(
                [w - 310., 33.],
                TextEdit::singleline(&mut self.choices.query)
                    .hint_text("시험 이름이나 관심 항목 검색   예) 제동, 롤, 차로 변경")
                    .margin(vec2(10., 8.)),
            );
            if ui.button("지우기").clicked() {
                self.choices.query.clear();
                self.choices.group = None;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "유지할 조건   {:.1} km/h    {:.2}초",
                        self.draft.input.speed_kmh,
                        self.draft.duration_us as f64 * 1e-6
                    ))
                    .color(MINT)
                    .font(bold(13.)),
                );
            });
        });
        ui.horizontal_wrapped(|ui| {
            for g in std::iter::once(None).chain(groups.iter().copied().map(Some)) {
                let selected = self.choices.group == g;
                let id = g.unwrap_or("전체");
                let text =
                    RichText::new(id)
                        .font(bold(13.))
                        .color(if selected { INK } else { SOFT });
                if ui
                    .add(
                        Button::new(text)
                            .fill(if selected { MINT } else { RAISED })
                            .corner_radius(5)
                            .min_size(vec2(64., 31.)),
                    )
                    .clicked()
                {
                    self.choices.group = g;
                }
            }
        });
        let q = self.choices.query.trim().to_lowercase().replace(' ', "");
        let matches = ALL
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                self.choices.group.is_none_or(|group| s.group == group)
                    && (q.is_empty()
                        || [s.title, s.group, s.id, s.watch, s.description]
                            .iter()
                            .any(|s| s.to_lowercase().replace(' ', "").contains(&q)))
            })
            .collect::<Vec<_>>();
        note(
            ui,
            &format!(
                "{}개 시험   /   원하는 시험을 누르세요. 처음 설정한 속도와 시간은 자동으로 바뀌지 않습니다.",
                matches.len()
            ),
        );
        let mut next = None;
        let h = (ctx.screen_rect().height() - 255.).clamp(286., 520.);
        let inner = ui.allocate_space(vec2(w, h)).1;
        let mut scroll = ui.new_child(UiBuilder::new().id_salt("scenario-list").max_rect(inner));
        scroll.set_clip_rect(inner);
        if matches.is_empty() {
            label(
                ui.painter(),
                inner.center(),
                Align2::CENTER_CENTER,
                "검색 결과가 없습니다. 분류나 검색어를 바꿔보세요.",
                font(15.),
                SOFT,
            );
        } else {
            ScrollArea::vertical()
                .id_salt(("test-scroll", self.choices.group, &q))
                .auto_shrink([false; 2])
                .show(&mut scroll, |ui| {
                    for pair in matches.chunks(2) {
                        let r = ui.allocate_space(vec2(w - 15., 113.)).1;
                        let rw = (r.width() - 10.) / 2.;
                        for (col, &(i, test)) in pair.iter().enumerate() {
                            let card = rect(r.left() + col as f32 * (rw + 10.), r.top(), rw, 112.);
                            let chosen = self.selected_preset == Some(i);
                            let hit =
                                card_button(ui, ("test-id", test.id), card, test.title, chosen);
                            let p = ui.painter_at(card.shrink(1.));
                            let xy = card.left_top() + vec2(14., 20.);
                            label(
                                &p,
                                xy,
                                Align2::LEFT_CENTER,
                                test.title,
                                bold(15.),
                                if chosen { MINT } else { WHITE },
                            );
                            label(
                                &p,
                                card.right_top() + vec2(-14., 20.),
                                Align2::RIGHT_CENTER,
                                test.group,
                                bold(12.5),
                                MINT,
                            );
                            let summary =
                                p.layout(test.description.into(), font(13.), SOFT, rw - 28.);
                            p.galley(xy + vec2(0., 16.), summary, SOFT);
                            label(
                                &p,
                                card.left_bottom() + vec2(14., -17.),
                                Align2::LEFT_CENTER,
                                format!(
                                    "권장   {:.0} km/h   /   {:.1}초",
                                    test.speed_kmh,
                                    test.duration_us as f64 / 1e6
                                ),
                                font(12.5),
                                DIM,
                            );
                            if chosen {
                                label(
                                    &p,
                                    card.right_bottom() + vec2(-14., -17.),
                                    Align2::RIGHT_CENTER,
                                    "선택됨",
                                    bold(12.),
                                    MINT,
                                );
                            }
                            if hit
                                .on_hover_text(format!("{}\n{}", test.watch, test.id))
                                .clicked()
                            {
                                next = Some(i);
                            }
                        }
                    }
                });
        }
        if let Some(i) = next {
            self.select_scenario(ctx, i);
        }
    }
}

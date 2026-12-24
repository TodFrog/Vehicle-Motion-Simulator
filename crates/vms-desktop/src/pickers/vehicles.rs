//! The built-in vehicles as cards.
use crate::{
    app::Workbench,
    ui::{form::*, icons::*, names, theme::*, widgets::*},
    vehicle::Vehicle,
    workspace::scenario_edits,
};
use eframe::egui::*;
use vms_vehicle::{
    VehicleKind,
    catalog::{Design, Variant},
};

impl Workbench {
    pub(super) fn vehicles(&mut self, ui: &mut Ui) {
        let old = self.draft.params.design;
        let edited = old
            .map(|d| scenario_edits::vehicle_edits(d, &self.draft.params).len())
            .unwrap_or(0);
        ui.horizontal_wrapped(|ui| {
            let classes = VehicleKind::ALL.len();
            ui.label(
                RichText::new(format!(
                    "기본 {classes}종은 합성 차량입니다.     공개 제원 차량"
                ))
                .color(SOFT),
            );
            for variant in Variant::ALL {
                let (car, design) = (Vehicle::reference(variant), Design::reference(variant));
                let text = format!("{}   {}   →", names::body(design.kind), car.name);
                if ui
                    .selectable_label(
                        old.is_some_and(|d| d.variant == Some(variant)),
                        RichText::new(text).color(MINT).strong(),
                    )
                    .on_hover_text(car.note)
                    .clicked()
                {
                    self.use_vehicle(design.params(), car.name.into());
                }
            }
        });
        ui.add_space(5.);
        let w = (ui.available_width() - 24.) / 3.;
        let h = ((ui.ctx().screen_rect().height() - 253.) / 2.).clamp(154., 200.);
        let mut selected = None;
        for row in VehicleKind::ALL.chunks(3) {
            let r = ui.allocate_space(vec2(ui.available_width(), h)).1;
            for (i, &kind) in row.iter().enumerate() {
                let design = Design::standard(kind);
                let chosen = old.is_some_and(|d| d.kind == kind && d.variant.is_none());
                let params = design.params();
                let card = rect(r.left() + i as f32 * (w + 12.), r.top(), w, h);
                let hit = card_button(ui, ("kind", kind.id()), card, names::body(kind), chosen);
                let p = ui.painter_at(card);
                label(
                    &p,
                    card.left_top() + vec2(14., 21.),
                    Align2::LEFT_CENTER,
                    names::body(kind),
                    bold(16.),
                    if chosen { MINT } else { WHITE },
                );
                if chosen {
                    icon(
                        &p,
                        card.right_top() + vec2(-21., 21.),
                        17.,
                        MINT,
                        Icon::Check,
                    );
                } else {
                    label(
                        &p,
                        card.right_top() + vec2(-14., 21.),
                        Align2::RIGHT_CENTER,
                        names::body_trait(kind),
                        font(12.),
                        SOFT,
                    );
                }
                let drawing = rect(card.left() + 12., card.top() + 32., w - 24., h - 80.);
                Vehicle::of(kind).paint(&p, drawing);
                let mass = params.sprung_mass_kg + 4. * params.unsprung_mass_kg;
                label(
                    &p,
                    card.center_bottom() - vec2(0., 34.),
                    Align2::CENTER_CENTER,
                    format!(
                        "{}    /    {}",
                        names::power(design.power),
                        names::driven(design.driven)
                    ),
                    bold(13.),
                    WHITE,
                );
                label(
                    &p,
                    card.center_bottom() - vec2(0., 15.),
                    Align2::CENTER_CENTER,
                    format!(
                        "차량 질량 {mass:.0} kg     축거 {:.2} m",
                        params.a_m + params.b_m
                    ),
                    font(12.),
                    SOFT,
                );
                if hit
                    .on_hover_text(format!(
                        "앞 {} / 뒤 {}\n{}",
                        names::linkage(design.linkage[0]),
                        names::linkage(design.linkage[1]),
                        names::body_trait(kind)
                    ))
                    .clicked()
                {
                    selected = Some(kind);
                }
            }
            ui.add_space(4.);
        }
        if old.is_some() {
            ui.checkbox(
                &mut self.studio.keep_edits,
                if edited > 0 {
                    format!("변경한 승차감과 구동 방식, 현가 형식, 직접 입력한 값 {edited}개 유지")
                } else {
                    "변경한 승차감, 구동 방식과 현가 형식 유지".to_owned()
                },
            );
            note(
                ui,
                if edited > 0 && self.studio.keep_edits {
                    "직접 입력한 값은 새 차의 기본 제원보다 우선합니다. 관성과 현가가 새 질량에 맞는지 확인하세요."
                } else {
                    "위 수치는 각 차종의 기본 구성입니다. 노면 상태와 시험 조건은 유지됩니다."
                },
            );
        } else {
            message(
                ui,
                "차종을 고르면 현재 차량 제원을 교체합니다. 원본 파일과 기록은 그대로 남습니다.",
            );
        }
        if let Some(kind) = selected {
            let mut next = Design::standard(kind);
            if let Some(prev) = old
                && self.studio.keep_edits
            {
                let base = prev
                    .variant
                    .map_or(Design::standard(prev.kind), Design::reference);
                if prev.ride != base.ride {
                    next.ride = prev.ride;
                }
                if prev.power != base.power {
                    next.power = prev.power;
                }
                if prev.driven != base.driven {
                    next.driven = prev.driven;
                }
                for i in 0..2 {
                    if prev.linkage[i] != base.linkage[i] {
                        next.linkage[i] = prev.linkage[i];
                    }
                }
            }
            self.choose_design(next, self.studio.keep_edits);
        }
    }
}

//! The car: its card, comfort, power, suspension, air drag and every number behind them.
use super::Section;
use crate::{
    app::Workbench,
    pickers::Panel,
    ui::{form::*, icons::*, names, theme::*, widgets::*},
    vehicle::Vehicle,
    workspace::scenario_edits,
};
use eframe::egui::*;
use vms_runner::full::Case;
use vms_vehicle::{
    VehicleKind,
    catalog::{Driven, Linkage, Power, Ride, Variant},
};

mod tire;

impl Workbench {
    pub(super) fn vehicle_setup(&mut self, ui: &mut Ui) {
        self.car_card(ui);
        if action(ui, "personal-garage", "내 차량 보관함", !self.busy()) {
            self.open_garage();
        }
        if self.setup().vehicle_label.is_some() {
            let reference = self
                .draft
                .params
                .design
                .is_some_and(|d| d.variant.is_some());
            note(
                ui,
                if reference {
                    "사진은 카드에만 표시합니다. 3D는 이 차의 전용 외형입니다."
                } else {
                    "사진은 카드에만 표시합니다. 3D는 선택한 차종의 기본 외형입니다."
                },
            );
        }
        if let Some(mut d) = self.draft.params.design {
            self.comfort(ui);
            d.ride = self.draft.params.design.unwrap().ride;
            group(ui, "동력과 구동");
            dropdown(ui, "동력원", &mut d.power, &Power::ALL, Power::name);
            choice(
                ui,
                "driven",
                &names::named(Driven::ALL, names::driven_short),
                &mut d.driven,
            );
            note(
                ui,
                match d.power {
                    Power::Electric => "전동기로 구동합니다. 저속에서 큰 토크를 쓸 수 있습니다.",
                    Power::Hybrid => {
                        "엔진과 모터의 힘을 합칩니다. 배터리 잔량은 계산하지 않습니다."
                    }
                    Power::Gasoline => "가솔린 엔진의 회전 속도에 따른 구동력 한계를 적용합니다.",
                    Power::Diesel => "저속 토크가 큰 디젤의 구동력 한계를 적용합니다.",
                },
            );
            if !self
                .draft
                .input
                .controls
                .program
                .is_some_and(|p| p.pedal > 0.)
            {
                note(
                    ui,
                    "구동력 차이는 가속 페달을 쓰는 시험에서 볼 수 있습니다.",
                );
            }
            group(ui, "현가장치");
            dropdown(
                ui,
                "앞바퀴",
                &mut d.linkage[0],
                &[
                    Linkage::MacPherson,
                    Linkage::DoubleWishbone,
                    Linkage::MultiLink,
                ],
                names::linkage,
            );
            dropdown(
                ui,
                "뒷바퀴",
                &mut d.linkage[1],
                &Linkage::ALL,
                names::linkage,
            );
            note(
                ui,
                "형식별 질량과 스프링, 감쇠, 좌우 연결 효과를 바퀴 기준으로 근사합니다. 링크의 실제 궤적은 계산하지 않습니다.",
            );
            if Some(d) != self.draft.params.design {
                self.choose_design(d, true);
            }
            let changes = scenario_edits::vehicle_edits(d, &self.draft.params);
            if !changes.is_empty() {
                message(
                    ui,
                    "직접 입력한 제원을 유지합니다. 질량이나 바퀴 위치를 바꿔도 관성, 현가와 타이어가 함께 보정되지는 않습니다.",
                );
            }
            if !changes.is_empty()
                && action(
                    ui,
                    "reset-overrides",
                    &format!("직접 바꾼 값 {}개 되돌리기", changes.len()),
                    true,
                )
            {
                self.choose_design(d, false);
            }
        } else {
            message(
                ui,
                "직접 지정한 차량입니다. 차종을 고르면 해당 차종의 현가와 동력 구성을 쓸 수 있습니다.",
            );
        }
        self.aero_choice(ui);
        let p = &self.draft.params;
        pair(
            ui,
            "전체 질량",
            &format!("{:.0} kg", p.sprung_mass_kg + 4. * p.unsprung_mass_kg),
        );
        pair(ui, "앞뒤 바퀴 거리", &format!("{:.2} m", p.a_m + p.b_m));
        if details(ui, &mut self.choices.open[Section::Vehicle]) {
            if p.tire.is_some() && action(ui, "to-tire", "타이어 힘 곡선 보기", true) {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(Id::new("focus-tire"), true));
            }
            self.aero_fields(ui);
            vehicle(ui, &mut self.draft);
            if let Some(axles) = &mut self.draft.params.suspension {
                for (i, x) in axles.iter_mut().enumerate() {
                    let title = if i == 0 {
                        "앞축 현가"
                    } else {
                        "뒤축 현가"
                    };
                    group(ui, title);
                    steady(ui, title, |ui| {
                        field(ui, "스프링 강성", &mut x.spring_n_per_m, 100., "N/m", 1);
                        field(ui, "롤 강성 계수", &mut x.anti_roll_n_per_m, 100., "N/m", 1);
                        for (side, lo, hi, knee) in [
                            (
                                "압축",
                                &mut x.compression_low_n_s_per_m,
                                &mut x.compression_high_n_s_per_m,
                                &mut x.compression_knee_mps,
                            ),
                            (
                                "복원",
                                &mut x.rebound_low_n_s_per_m,
                                &mut x.rebound_high_n_s_per_m,
                                &mut x.rebound_knee_mps,
                            ),
                        ] {
                            field(ui, &format!("{side} 저속 감쇠"), lo, 10., "N s/m", 1);
                            field(ui, &format!("{side} 고속 감쇠"), hi, 10., "N s/m", 1);
                            field(ui, &format!("{side} 전환 속도"), knee, 0.005, "m/s", 3);
                        }
                        field(ui, "압축 여유", &mut x.bump_gap_m, 0.001, "m", 3);
                        field(ui, "복원 여유", &mut x.rebound_gap_m, 0.001, "m", 3);
                        field(ui, "압축 스토퍼", &mut x.bump_stop_n_per_m, 500., "N/m", 0);
                        field(
                            ui,
                            "복원 스토퍼",
                            &mut x.rebound_stop_n_per_m,
                            500.,
                            "N/m",
                            0,
                        );
                        field(ui, "스토퍼 전환 길이", &mut x.stop_blend_m, 0.001, "m", 4);
                        field(
                            ui,
                            "스토퍼 감쇠",
                            &mut x.stop_damping_s_per_m,
                            0.01,
                            "s/m",
                            3,
                        );
                    });
                }
            }
        }
    }

    pub(super) fn car_card(&mut self, ui: &mut Ui) {
        let params = &self.draft.params;
        let r = ui.allocate_space(vec2(ui.available_width(), 94.)).1;
        let response = card_button(ui, "vehicle-card", r, "차량 바꾸기", false);
        let p = ui.painter_at(r);
        let width = (r.width() * 0.56).min(175.);
        let name = self.setup().vehicle_label.clone();
        if let Some(id) = name.and_then(|n| self.garage.photo(ui.ctx(), params, &n)) {
            let w = (width - 9.).min(2. * (r.height() - 12.));
            p.image(
                id,
                Rect::from_center_size(
                    pos2(r.left() + width * 0.5, r.center().y),
                    vec2(w, w * 0.5),
                ),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                WHITE,
            );
        } else {
            Vehicle::for_params(params).paint(
                &p,
                rect(r.left() + 6., r.top() + 6., width - 9., r.height() - 12.),
            );
        }
        let left = r.left() + width + 7.;
        let car = match params.design {
            Some(_) => Vehicle::for_params(params).name,
            None => names::NO_BODY,
        };
        // A long name gets smaller letters. Without its end it could be another car.
        let wide = p.layout_no_wrap(car.into(), bold(15.5), WHITE).size().x;
        let fit = (15.5 * (r.right() - 6. - left) / wide).min(15.5);
        label(
            &p,
            pos2(left, r.top() + 22.),
            Align2::LEFT_CENTER,
            car,
            bold((2. * fit).floor() * 0.5),
            WHITE,
        );
        label(
            &p,
            pos2(left, r.top() + 45.),
            Align2::LEFT_CENTER,
            params.design.map_or_else(
                || "직접 설정".to_owned(),
                |d| format!("{}  {}", d.power.name(), names::driven_short(d.driven)),
            ),
            font(12.5),
            SOFT,
        );
        label(
            &p,
            pos2(left, r.top() + 70.),
            Align2::LEFT_CENTER,
            "차량 바꾸기",
            bold(13.),
            MINT,
        );
        icon(&p, pos2(left + 77., r.top() + 70.), 12., MINT, Icon::Arrow);
        if response.on_hover_text(choices()).clicked() {
            self.choices.panel = Some(Panel::Vehicles);
        }
        let own = self.setup().vehicle_label.as_deref();
        if let Some(name) = own.filter(|name| *name != car) {
            ui.label(RichText::new(name).font(bold(14.)).color(MINT));
        }
    }

    pub(super) fn comfort(&mut self, ui: &mut Ui) {
        let Some(mut design) = self.draft.params.design else {
            return;
        };
        group(ui, "승차감");
        let current = design.ride;
        choice(
            ui,
            "comfort",
            &names::named(Ride::ALL, names::ride),
            &mut design.ride,
        );
        if current != design.ride {
            self.choose_design(design, true);
        }
        let edited = scenario_edits::vehicle_edits(design, &self.draft.params);
        if edited.iter().any(|s| s.starts_with("suspension")) {
            note(
                ui,
                "직접 바꾼 현가 수치는 유지됩니다. 차량 설정에서 기본값으로 되돌릴 수 있습니다.",
            );
        } else {
            note(
                ui,
                match design.ride {
                    Ride::Soft => "충격을 부드럽게 받지만 차체가 더 기울 수 있어요.",
                    Ride::Balanced => "노면 충격과 차체 흔들림을 함께 고려합니다.",
                    Ride::Firm => "차체 기울기를 줄이지만 충격이 더 클 수 있어요.",
                },
            );
        }
    }

    fn aero_choice(&mut self, ui: &mut Ui) {
        let p = &mut self.draft.params;
        group(ui, "공기 저항");
        let mut on = p.aero.is_some();
        choice(
            ui,
            "aero-toggle",
            &[(false, "끄기"), (true, "켜기")],
            &mut on,
        );
        if on != p.aero.is_some() {
            p.aero = on.then(|| p.suggested_aero());
        }
        if let Some(a) = p.aero {
            pair(
                ui,
                "진입 시 저항",
                &format!(
                    "{:.1} N",
                    a.drag_force_n(self.draft.input.speed_kmh / 3.6).abs()
                ),
            );
            note(
                ui,
                "앞뒤 방향의 속도에 따라 저항이 달라집니다. 차종 기본값은 합성값입니다.",
            );
        } else {
            note(
                ui,
                "켜면 차종에 맞춘 계수로 공기가 차를 늦추는 힘을 계산합니다.",
            );
        }
    }

    fn aero_fields(&mut self, ui: &mut Ui) {
        if ui
            .ctx()
            .data_mut(|d| d.remove_temp::<bool>(Id::new("focus-aero")))
            == Some(true)
        {
            ui.scroll_to_rect(
                Rect::from_min_size(ui.cursor().min, Vec2::splat(1.)),
                Some(Align::Min),
            );
        }
        let p = &mut self.draft.params;
        let default_aero = p.suggested_aero();
        if let Some(a) = &mut p.aero {
            group(ui, "공기 저항 직접 입력");
            field(ui, "저항 계수 Cd", &mut a.cd, 0.001, "", 3);
            field(ui, "전면 면적", &mut a.front_area_m2, 0.01, "m²", 3);
            field(ui, "공기 밀도", &mut a.density_kg_m3, 0.001, "kg/m³", 3);
            if action(ui, "aero-restore", "차종 기본 공기 저항 적용", true) {
                *a = default_aero;
            }
            note(
                ui,
                "범위는 계수 0~2, 면적 0.1~10 m², 밀도 0.1~2 kg/m³입니다. 옆바람과 양력은 제외합니다.",
            );
        }
    }
}

fn vehicle(ui: &mut Ui, c: &mut Case) {
    steady(ui, "vehicle", |ui| vehicle_rows(ui, c));
}

fn vehicle_rows(ui: &mut Ui, c: &mut Case) {
    let p = &mut c.params;
    group(ui, "차체와 바퀴");
    field(ui, "현가 질량", &mut p.sprung_mass_kg, 5., "kg", 1);
    field(ui, "비현가 질량", &mut p.unsprung_mass_kg, 0.25, "kg", 2);
    field(ui, "무게중심 높이", &mut p.cg_height_m, 0.005, "m", 3);
    field(ui, "앞축까지", &mut p.a_m, 0.01, "m", 3);
    field(ui, "뒤축까지", &mut p.b_m, 0.01, "m", 3);
    field(ui, "윤거", &mut p.track_m, 0.01, "m", 3);
    field(ui, "휠 반지름", &mut p.wheel_radius_m, 0.001, "m", 3);
    group(ui, "현가장치와 타이어");
    if p.suspension.is_some() {
        note(ui, "바퀴 기준 수치입니다. 앞뒤 축을 따로 바꿀 수 있습니다.");
    } else {
        field(ui, "스프링 강성", &mut p.spring_n_per_m, 100., "N/m", 0);
        field(ui, "감쇠계수", &mut p.damper_n_s_per_m, 25., "N s/m", 0);
    }
    field(ui, "수직 강성", &mut p.tire_n_per_m, 1000., "N/m", 0);
    field(ui, "노면 마찰계수", &mut p.mu, 0.01, "", 3);
    if p.tire.is_none() {
        field(ui, "저속 기준", &mut p.slip_speed_mps, 0.02, "m/s", 2);
    }
    group(ui, "관성 모멘트");
    field(ui, "롤", &mut p.roll_inertia_kg_m2, 5., "kg m²", 1);
    field(ui, "피치", &mut p.pitch_inertia_kg_m2, 5., "kg m²", 1);
    field(ui, "요", &mut p.yaw_inertia_kg_m2, 5., "kg m²", 1);
    field(
        ui,
        "바퀴 회전",
        &mut p.wheel_spin_inertia_kg_m2,
        0.01,
        "kg m²",
        2,
    );
    if let Some(axles) = &mut p.tire {
        group(ui, "타이어 접지 모델");
        tire::editor(ui, axles, p.mu);
    } else {
        group(ui, "하중당 타이어 강성");
        field(
            ui,
            "종방향",
            &mut p.longitudinal_stiffness_per_load,
            0.1,
            "",
            2,
        );
        field(
            ui,
            "앞축 횡방향",
            &mut p.front_cornering_stiffness_per_load,
            0.1,
            "",
            2,
        );
        field(
            ui,
            "뒤축 횡방향",
            &mut p.rear_cornering_stiffness_per_load,
            0.1,
            "",
            2,
        );
    }
    note(ui, "비현가 질량과 현가장치 제원은 바퀴 한 개 기준입니다.");
}

/// What the picker of the card offers.
fn choices() -> String {
    format!(
        "차량 그림을 누르면 기본 {}개 차종과 {} 중에서 고를 수 있습니다.",
        VehicleKind::ALL.len(),
        Variant::ALL.map(names::reference_in_hint).join(", ")
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_card_names_what_it_offers() {
        assert_eq!(
            super::choices(),
            "차량 그림을 누르면 기본 7개 차종과 아이오닉 5 중에서 고를 수 있습니다."
        );
    }
}

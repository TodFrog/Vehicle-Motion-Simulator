use crate::{
    app::Workbench,
    pages::Section,
    results::Tab,
    ui::{form::*, icons::*, names, theme::*, widgets::*},
    vehicle_art,
    work::{Request, SweepConfig},
    workspace::{preferences::Panel, scenario_edits},
};
use eframe::egui::*;
use vms_compute::{Backend, Budget};
use vms_runner::full::Case;
use vms_runner::full::scenarios::ALL;
use vms_vehicle::{
    Method, VehicleKind,
    catalog::{Design, Driven, Linkage, Power, Ride},
};
mod commands;
mod equipment;
mod pickers;
mod simple;
mod tire;

fn bump(ui: &mut Ui, c: &mut Case) {
    steady(ui, "bump", |ui| bump_rows(ui, c));
}
fn bump_rows(ui: &mut Ui, c: &mut Case) {
    choice(
        ui,
        "road-track",
        &names::named(names::TRACKS, names::track),
        &mut c.input.road.track,
    );
    let road = &mut c.input.road;
    let mut height = road.height_m * 1000.;
    if field(ui, "높이", &mut height, 1., "mm", 1).changed() {
        road.height_m = height / 1000.;
    }
    field(ui, "길이", &mut road.length_m, 0.025, "m", 2);
    field(ui, "앞바퀴 거리", &mut road.front_distance_m, 0.1, "m", 2);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 70.), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter_at(r);
    p.rect_filled(r, 4., BG);
    let mid = r.center().x;
    let y = if height >= 0. {
        r.bottom() - 17.
    } else {
        r.top() + 17.
    };
    let ht = if height == 0. {
        0.
    } else {
        height.signum() as f32 * (height.abs() as f32 * 0.55).clamp(5., 39.)
    };
    let width = r.width() * 0.68;
    let segments: Vec<_> = (0..=72)
        .map(|j| {
            let u = j as f32 / 72.;
            pos2(
                mid + width * (u - 0.5),
                y - ht * 0.5 * (1. - (u * std::f32::consts::TAU).cos()),
            )
        })
        .collect();
    line(&p, pos2(r.left() + 9., y), pos2(r.right() - 9., y), DIM);
    for i in 0..6 {
        let a = mid - width * 0.5 + i as f32 * width / 6.;
        line(&p, pos2(a, y - ht), pos2(a + width / 12., y - ht), BORDER);
    }
    p.add(Shape::line(segments, Stroke::new(2_f32, MINT)));
    label(
        &p,
        pos2(
            mid,
            if height >= 0. {
                r.bottom() - 8.
            } else {
                r.top() + 8.
            },
        ),
        Align2::CENTER_CENTER,
        format!("{:.2} m", road.length_m),
        mono(11.),
        SOFT,
    );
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

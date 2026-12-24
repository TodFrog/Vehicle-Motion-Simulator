//! What two runs have in common, and in words what was changed between them.
use crate::{ui::names, vehicle::Vehicle, work::Run};
use std::sync::Arc;
use vms_lab::{experiment::Lab, world::World};
use vms_runner::full::Case;
use vms_vehicle::{
    Controls, Input, Params,
    catalog::{self, Design},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Relation {
    Identical,
    SolverOnly,
    SameScenario,
    OtherScenario,
}

fn method(c: &Case) -> &'static str {
    names::method_in_comparison(c.method)
}

fn vehicle(p: &Params) -> &'static str {
    match p.design {
        None => names::NO_BODY_IN_COMPARISON,
        Some(Design {
            variant: Some(car), ..
        }) => Vehicle::reference(car).name,
        Some(d) => names::body_in_comparison(d.kind),
    }
}

pub(super) fn summary(c: &Case) -> String {
    format!(
        "{}, {} km/h, {}",
        vehicle(&c.params),
        c.input.speed_kmh,
        method(c)
    )
}

/// The part that tells the two results apart, for narrow windows.
pub(super) fn brief(c: &Case, other: &Case) -> String {
    if c.method != other.method {
        method(c).into()
    } else {
        format!("{}, {} km/h", vehicle(&c.params), c.input.speed_kmh)
    }
}

/// Splits friction, which belongs to the road, from the driver's commands.
fn commands(c: &Controls) -> (Controls, ([f64; 2], Option<vms_vehicle::wave::GripChange>)) {
    let mut c = *c;
    let mut grip = ([1.; 2], None);
    if let Some(p) = &mut c.program {
        grip = (p.grip, p.grip_after.take());
        p.grip = [1.; 2];
        if *p == Default::default() {
            c.program = None;
        }
    }
    (c, grip)
}

fn vehicle_changes(a: &Params, b: &Params, out: &mut Vec<String>) {
    if a == b {
        return;
    }
    let base = |p: &Params| p.design.map_or_else(Params::default, |d| d.params());
    match (a.design, b.design) {
        (Some(x), Some(y)) => {
            // Every field by name, so that a new one cannot be left out of the comparison.
            let Design {
                variant,
                kind,
                linkage,
                ride,
                power,
                driven,
            } = x;
            for (same, name) in [
                ((variant, kind) == (y.variant, y.kind), "차종"),
                (linkage == y.linkage, "현가 구조"),
                (ride == y.ride, "승차감"),
                (power == y.power, "동력원"),
                (driven == y.driven, "구동 바퀴"),
            ] {
                if !same {
                    out.push(name.into());
                }
            }
        }
        (None, None) => {}
        _ => out.push("차량 구성".into()),
    }
    // What is left once a's manual edits are carried over to b's choices.
    let expected = catalog::rebase(&base(a), a, &base(b));
    let mut fields = catalog::edited_fields(&expected, b);
    if fields.iter().any(|k| k.starts_with("aero")) {
        out.push("공기 저항".into());
        fields.retain(|k| !k.starts_with("aero"));
    }
    match fields.as_slice() {
        [] => {}
        ["damper_n_s_per_m"] => out.push("감쇠계수".into()),
        ["spring_n_per_m"] => out.push("스프링 강성".into()),
        ["sprung_mass_kg"] => out.push("차체 질량".into()),
        ["mu"] => out.push("타이어 마찰".into()),
        more => out.push(format!("세부 제원 {}개", more.len())),
    }
}

pub(super) fn relate_runs(a: &Run, b: &Run) -> (Relation, String) {
    let (relation, detail) = relate(&a.case, &b.case);
    let (left, right) = (a.setup(), b.setup());
    // Every field by name, so that a new one cannot be left out of the comparison.
    let Lab {
        world:
            World {
                seed,
                sensors,
                traffic,
                acc,
            },
        map,
        follow_route,
        ecu,
        driver,
    } = &left.lab;
    let y = &right.lab;
    let mut edits = Vec::new();
    for (same, label) in [
        (*traffic == y.world.traffic, "주변 차량"),
        (*sensors == y.world.sensors, "센서"),
        (*seed == y.world.seed, "센서 난수"),
        (*acc == y.world.acc, "ACC"),
        (*map == y.map, "지도와 장애물"),
        (*follow_route == y.follow_route, "주행 경로"),
        (*ecu == y.ecu, "차량 컴퓨터"),
        (*driver == y.driver, "운전 기록"),
    ] {
        if !same {
            edits.push(label);
        }
    }
    if edits.is_empty() {
        return (relation, detail);
    }
    let rest = match relation {
        Relation::Identical => String::new(),
        Relation::SolverOnly => ", 계산 방법".into(),
        _ => format!(" / {detail}"),
    };
    (
        Relation::OtherScenario,
        format!("실험 설정 변경  {}{rest}", edits.join(", ")),
    )
}

pub(super) fn relate(a: &Case, b: &Case) -> (Relation, String) {
    // Every field by name, so that a new one cannot be left out of the comparison.
    let Case {
        params,
        input: Input {
            speed_kmh,
            road,
            controls,
        },
        step_us,
        duration_us,
        method,
        terrain,
        // It only names the test.
        case_id: _,
        // Only the road table is made from it.
        seed: _,
    } = a;
    let flat = |c: &Case| c.profile().is_none() && c.input.road.height_m == 0.;
    let same_road = (flat(a) && flat(b))
        || match (terrain, &b.terrain) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y) || x == y,
            (None, None) => *road == b.input.road,
            _ => false,
        };
    let (ca, ga) = commands(controls);
    let (cb, gb) = commands(&b.input.controls);
    let mut scenario = Vec::new();
    for (same, name) in [
        (same_road, "노면"),
        (ga == gb, "노면 마찰"),
        (ca == cb, "조향/가감속 조작"),
    ] {
        if !same {
            scenario.push(name);
        }
    }
    let mut changes = Vec::new();
    if *speed_kmh != b.input.speed_kmh {
        changes.push(format!("속도 {speed_kmh} → {} km/h", b.input.speed_kmh));
    }
    vehicle_changes(params, &b.params, &mut changes);
    if *duration_us != b.duration_us {
        changes.push("시험 시간".into());
    }
    if *step_us != b.step_us {
        changes.push("계산 간격".into());
    }
    let solver = *method != b.method;
    if scenario.is_empty() && changes.is_empty() {
        return if solver {
            (
                Relation::SolverOnly,
                "입력은 같고 계산 방법만 다름 (실제 차량과의 오차가 아님)".into(),
            )
        } else {
            (
                Relation::Identical,
                "기준과 현재의 입력이 같음. 설정을 바꾸면 차이가 표시됩니다".into(),
            )
        };
    }
    if solver {
        changes.push("계산 방법".into());
    }
    let changed = changes.join(", ");
    if scenario.is_empty() {
        (
            Relation::SameScenario,
            format!("같은 시나리오, 바꾼 항목: {changed}"),
        )
    } else {
        let mut s = format!("다른 시나리오 ({} 다름)", scenario.join(", "));
        if !changed.is_empty() {
            s += &format!(", 바꾼 항목: {changed}");
        }
        (Relation::OtherScenario, s)
    }
}

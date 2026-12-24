use super::{
    data::{Comparison, METRICS, Trace, opening},
    relation::*,
    signed,
};
use crate::{
    ui::plot::{decimals, tick_step},
    work::{ExperimentTrace, Run, Setup},
};
use std::sync::Arc;
use vms_lab::{
    experiment::Lab,
    map::Route,
    world::{Traffic, default_sensors},
};
use vms_runner::full::Case;
use vms_vehicle::{
    Method, Params, VehicleKind,
    catalog::{self, Design},
};

fn case(ms: u32) -> Case {
    Case {
        duration_us: ms * 1000,
        ..Default::default()
    }
}
#[test]
fn relation_separates_solver_scenario_and_vehicle() {
    let a = case(100);
    let mut b = a.clone();
    b.case_id = "renamed".into();
    assert_eq!(relate(&a, &b).0, Relation::Identical);
    b.method = Method::Rk4;
    assert_eq!(relate(&a, &b).0, Relation::SolverOnly);
    b.params.damper_n_s_per_m += 100.;
    let (relation, text) = relate(&a, &b);
    assert_eq!(relation, Relation::SameScenario);
    assert!(
        text.contains("감쇠계수") && text.contains("계산 방법"),
        "{text}"
    );
    b.input.controls.brake_nm = 10.;
    assert_eq!(relate(&a, &b).0, Relation::OtherScenario);
    let (mut a, mut b) = (case(100), case(100));
    a.input.road.height_m = 0.;
    b.input.road.height_m = 0.;
    b.input.road.track = vms_vehicle::Track::Left;
    assert_eq!(relate(&a, &b).0, Relation::Identical);
}
#[test]
fn design_choices_are_named_without_counting_their_values() {
    let mut d = catalog::Design::standard(VehicleKind::Sedan);
    let (mut a, mut b) = (case(100), case(100));
    a.params = d.params();
    d.ride = catalog::Ride::Firm;
    b.params = d.params();
    let text = relate(&a, &b).1;
    assert!(text.ends_with("바꾼 항목: 승차감"), "{text}");
}
#[test]
fn a_reference_car_is_not_called_by_its_class() {
    let mut design = Design::ioniq5();
    let mut car = case(1);
    car.params = design.params();
    car.params.sprung_mass_kg += 120.;
    let mut suv = case(1);
    design.variant = None;
    suv.params = Params {
        design: Some(design),
        ..car.params
    };
    for (case, name) in [(&car, "Hyundai IONIQ 5"), (&suv, "SUV")] {
        assert!(summary(case).starts_with(&format!("{name}, ")));
        assert!(brief(case, &suv).starts_with(&format!("{name}, ")));
    }
}
type Change<T> = fn(&mut T);
/// Two runs whose experiments differ by one change.
fn related(change: Change<Lab>) -> (Relation, String) {
    let base = Run::preview(case(1)).unwrap();
    let mut other = base.clone();
    let mut setup = Setup::default();
    change(&mut setup.lab);
    assert_ne!(setup.lab, Lab::default());
    other.experiment = Some(Arc::new(ExperimentTrace {
        setup: Arc::new(setup),
        frames: Vec::new(),
        stats: Default::default(),
        warnings: Vec::new(),
        timing: Default::default(),
    }));
    assert_eq!(relate_runs(&other, &other).0, Relation::Identical);
    relate_runs(&base, &other)
}
#[test]
fn every_part_of_an_experiment_is_compared() {
    let edits: [(Change<Lab>, &str); 8] = [
        (|l| l.world.seed += 1, "센서 난수"),
        (
            |l| l.world.sensors = default_sensors(1, &Params::default()),
            "센서",
        ),
        (
            |l| l.world.traffic = vec![Traffic::leading("car", 20., 50.)],
            "주변 차량",
        ),
        (|l| l.world.acc = Some(Default::default()), "ACC"),
        (|l| l.map = Some(Default::default()), "지도와 장애물"),
        (
            |l| {
                l.follow_route = Some(Route {
                    road_id: "road".into(),
                    reverse: false,
                })
            },
            "주행 경로",
        ),
        (|l| l.ecu = Some(Default::default()), "차량 컴퓨터"),
        (|l| l.driver = Some(Default::default()), "운전 기록"),
    ];
    for (change, name) in edits {
        let (relation, text) = related(change);
        assert_eq!(relation, Relation::OtherScenario, "{name}");
        assert_eq!(text, format!("실험 설정 변경  {name}"));
    }
}
#[test]
fn every_design_choice_is_compared() {
    use catalog::{Driven, Linkage, Power, Ride};
    let base = Design::ioniq5();
    let edits: [(Change<Design>, &str); 6] = [
        (|d| d.variant = None, "차종"),
        (
            |d| (d.variant, d.kind) = (None, VehicleKind::Pickup),
            "차종",
        ),
        (|d| d.linkage[1] = Linkage::TorsionBeam, "현가 구조"),
        (|d| d.ride = Ride::Firm, "승차감"),
        (|d| d.power = Power::Gasoline, "동력원"),
        (|d| d.driven = Driven::All, "구동 바퀴"),
    ];
    for (change, name) in edits {
        let mut design = base;
        change(&mut design);
        let (mut a, mut b) = (case(1), case(1));
        (a.params, b.params) = (base.params(), design.params());
        let (relation, text) = relate(&a, &b);
        assert_eq!(relation, Relation::SameScenario, "{name}");
        assert!(text.contains(name), "{name}: {text}");
    }
}
#[test]
fn the_first_curve_is_what_the_test_is_about() {
    let first = |change: Change<Case>| {
        let mut c = case(1);
        change(&mut c);
        METRICS[opening(&c)].name
    };
    assert_eq!(first(|_| ()), "최대 상하 가속도");
    assert_eq!(first(|c| c.input.controls.brake_nm = 10.), "최종 속도");
    assert_eq!(
        first(|c| c.input.controls.rear_steer_deg = 1.),
        "최종 옆 위치"
    );
}
#[test]
fn differences_need_equal_time_grids_and_finite_values() {
    let a = Run::preview(case(100)).unwrap();
    let mut c = case(100);
    c.method = Method::Rk4;
    let b = Run::preview(c).unwrap();
    let both = Comparison::new(&a, &b);
    assert!(both.same_span && both.gaps.is_some());
    let mut c = case(100);
    c.step_us = 500;
    let fine = Run::preview(c).unwrap();
    let both = Comparison::new(&a, &fine);
    assert!(both.same_span && both.gaps.is_none());
    let long = Run::preview(case(200)).unwrap();
    let both = Comparison::new(&a, &long);
    assert!(!both.same_span && both.gaps.is_none());
    assert!(both.base.at(0.15).is_none() && both.now.at(0.15).is_some());
    let mut bad = Run::preview(case(100)).unwrap();
    std::sync::Arc::get_mut(&mut bad.samples).unwrap()[3]
        .obs
        .tire_fz_n[2] = f64::NAN;
    let both = Comparison::new(&a, &bad);
    assert!(both.now.stats[6].is_none() && both.now.stats[0].is_some());
    assert!(both.gaps.unwrap()[6].is_none());
}
#[test]
fn cache_key_tracks_the_displayed_result() {
    let a = Run::preview(case(100)).unwrap();
    let b = Run::preview(case(100)).unwrap();
    let trace = Trace::new(&a);
    assert!(trace.shows(&a) && trace.shows(&a.clone()));
    assert!(!trace.shows(&b));
}
#[test]
fn ticks_and_small_differences_are_readable() {
    assert!((tick_step(2.4, 6.) - 0.5).abs() < 1e-12);
    assert_eq!(decimals(0.5), 1);
    assert_eq!(decimals(20.), 0);
    assert_eq!(signed(0.), "0");
    assert_eq!(signed(-1e-6), "약 0");
    assert_eq!(signed(1.25), "+1.250");
}

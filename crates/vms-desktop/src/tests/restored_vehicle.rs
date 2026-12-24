//! A saved test brings its own vehicle back, however it is opened.
//!
//! `design.variant` tells a reference car from its class. It is part of the vehicle in cases, runs,
//! sessions, the garage and the settings file. A name is a text of the user and equal numbers prove
//! nothing, so neither of them decides.
use crate::{
    garage,
    pages::Section,
    pickers::Panel,
    testkit::{App, VERSIONS, copied},
    ui::names,
    vehicle::Vehicle,
    work::{self, Request, Setup},
};
use std::{path::Path, sync::Arc};
use vms_lab::layouts::Layout;
use vms_runner::full::Case;
use vms_vehicle::{
    Params, VehicleKind,
    catalog::{Design, Linkage, Power, Ride, Variant},
};

/// The car as it is listed, with other equipment and values, and with other values and no drag.
fn reference_cars() -> [Params; 3] {
    let mut design = Design::ioniq5();
    (design.ride, design.linkage[0]) = (Ride::Firm, Linkage::DoubleWishbone);
    let mut changed = design.params();
    changed.sprung_mass_kg += 120.;
    changed.tire.as_mut().unwrap()[1].peak_y *= 0.9;
    changed.suspension.as_mut().unwrap()[0].spring_n_per_m += 1500.;
    let without_drag = Params {
        aero: None,
        mu: 0.6,
        ..changed
    };
    [vms_vehicle::ioniq5(), changed, without_drag]
}

/// The nearest a class gets to the reference car: its equipment, and even all of its numbers.
fn plain_cars() -> [Params; 2] {
    let mut design = Design::ioniq5();
    design.variant = None;
    let twin = Params {
        design: Some(design),
        ..vms_vehicle::ioniq5()
    };
    [design.params(), twin]
}

/// The vehicle of the test and of the picture, and what the pages say about it.
fn shows(app: &mut App, params: &Params, setup: &Setup, how: &str) {
    let reference = params.design.unwrap().variant.is_some();
    let work = &app.work;
    assert_eq!(work.error, None, "{how}");
    assert_eq!(work.draft.params, *params, "{how}");
    assert_eq!(work.run.case.params, *params, "{how}");
    assert_eq!(**work.setup(), *setup, "{how}");
    let expected = if reference {
        Vehicle::reference(Variant::Ioniq5)
    } else {
        Vehicle::of(VehicleKind::Suv)
    };
    for params in [&work.draft.params, &work.run.case.params] {
        assert!(
            std::ptr::eq(Vehicle::for_params(params), expected),
            "{how}: {}",
            Vehicle::for_params(params).name
        );
    }
    app.work.section = Section::Vehicle;
    app.work.choices.panel = None;
    app.settle();
    let (suv, car) = (
        names::body(VehicleKind::Suv),
        Vehicle::reference(Variant::Ioniq5).name,
    );
    assert_eq!(app.sees(car), reference, "{how}: card");
    assert_eq!(app.sees(suv), !reference, "{how}: card");
    // A named car may have a photo, so the page says which body the 3D view draws.
    let named = setup.vehicle_label.is_some();
    let own = app.sees("사진은 카드에만 표시합니다. 3D는 이 차의 전용 외형입니다.");
    let basic = app.sees("사진은 카드에만 표시합니다. 3D는 선택한 차종의 기본 외형입니다.");
    let expected = (named && reference, named && !reference);
    assert_eq!((own, basic), expected, "{how}: 3D body");
    // The card of a class says what is special about it unless the class is in use.
    app.work.choices.panel = Some(Panel::Vehicles);
    app.settle();
    let offered = app.sees(names::body_trait(VehicleKind::Suv));
    assert_eq!(offered, reference, "{how}: picker");
    app.work.choices.panel = None;
    app.settle();
}

/// Opens the saved test: its file, the file with its experiment, the id of its run.
type Open = fn(&mut App, &Path, &str);
const WAYS: [(&str, Open); 6] = [
    ("list of runs", |app, _, id| {
        app.work.start(&app.window.ctx, Request::Load(id.into()));
        app.finish();
    }),
    ("--run-id", |app, _, id| {
        app.restart(&["VMS-Desktop", "--run-id", id]);
    }),
    ("--run-id --preview", |app, _, id| {
        app.restart(&["VMS-Desktop", "--run-id", id, "--preview"]);
    }),
    ("open a file", |app, file, _| {
        let (case, setup) = work::read_input(file).unwrap();
        app.work.apply_input(&app.window.ctx, case, None, setup);
        app.finish();
    }),
    ("--case", |app, file, _| {
        app.restart(&["VMS-Desktop", "--case", file.to_str().unwrap()]);
    }),
    ("file --preview", |app, file, _| {
        app.restart(&["VMS-Desktop", file.to_str().unwrap(), "--preview"]);
    }),
];

fn experiments(params: &Params) -> [Setup; 3] {
    let mut sensors = Setup::default();
    sensors.lab.world.sensors = Layout::HyundaiIoniq5Drive.sensors(params);
    let named = Setup {
        vehicle_label: Some("출퇴근 차".into()),
        ..sensors.clone()
    };
    [Setup::default(), sensors, named]
}

fn short_test(params: Params) -> Case {
    Case {
        params,
        duration_us: 30_000,
        ..Case::default()
    }
}

#[test]
fn every_way_to_open_a_test_brings_its_vehicle_back() {
    for params in reference_cars().into_iter().chain(plain_cars()) {
        for setup in experiments(&params) {
            let mut app = App::open(&["VMS-Desktop", "--fresh"]);
            let ctx = app.window.ctx.clone();
            let setup = Arc::new(setup);
            let case = short_test(params);
            app.work
                .apply_input(&ctx, case.clone(), None, setup.clone());
            shows(&mut app, &params, &setup, "new");
            app.work.start(&ctx, Request::Persist);
            app.finish();
            let id = app.work.run.run_id.clone().unwrap();
            let file = app.dir.path().join("test.json");
            work::save_input(&case, &setup, &file).unwrap();
            for (name, open) in WAYS {
                // Another vehicle first, so that nothing stays from the test itself.
                let sedan = short_test(Design::standard(VehicleKind::Sedan).params());
                app.work.apply_input(&ctx, sedan, None, Default::default());
                app.finish();
                open(&mut app, &file, &id);
                shows(&mut app, &params, &setup, name);
            }
            // Back to the test as it was opened, after another vehicle was chosen
            app.work
                .choose_design(Design::standard(VehicleKind::Sport), false);
            app.work.reopen_input();
            app.work.edited();
            app.pass_edit_delay();
            shows(&mut app, &params, &setup, "first state of the file");
        }
    }
}

#[test]
fn the_settings_of_the_last_start_bring_the_vehicle_back() {
    for params in reference_cars().into_iter().chain(plain_cars()) {
        for setup in experiments(&params) {
            let mut app = App::with_files(&["VMS-Desktop"], tempfile::tempdir().unwrap());
            app.work.draft.params = params;
            app.work.replace_setup(Arc::new(setup.clone()));
            app.work.save_preferences();
            for argv in [&["VMS-Desktop"][..], &["VMS-Desktop", "--preview"]] {
                app.restart(argv);
                shows(&mut app, &params, &setup, "settings");
            }
            // An experiment that is set aside for a sweep, and the condition of the sweep
            app.work.suspend_lab();
            app.pass_edit_delay();
            let kept = Setup {
                lab: Default::default(),
                ..setup.clone()
            };
            shows(&mut app, &params, &kept, "paused");
            app.work.config.samples = [2, 2];
            app.work.config.options.backend = vms_compute::Backend::Cpu;
            app.work
                .start(&app.window.ctx, Request::Sweep(app.work.config.clone()));
            app.finish();
            let row = app.work.current_search().unwrap().case(3).unwrap();
            assert_eq!(row.params.design, params.design);
            app.work
                .choose_design(Design::standard(VehicleKind::Pickup), false);
            app.pass_edit_delay();
            app.work.restore_search(&app.window.ctx);
            app.finish();
            shows(&mut app, &params, &kept, "condition of the sweep");
        }
    }
}

/// The name belongs to the vehicle of the sweep, whatever was chosen since then.
#[test]
fn the_condition_of_a_sweep_comes_back_with_its_own_name() {
    let car = (vms_vehicle::ioniq5(), Some("Hyundai IONIQ 5"));
    let same_car = (vms_vehicle::ioniq5(), Some("출퇴근 차"));
    let plain = (Design::standard(VehicleKind::Suv).params(), None);
    for (swept, chosen) in [(plain, car), (car, plain), (same_car, car)] {
        let mut app = App::open(&["VMS-Desktop", "--fresh"]);
        let ctx = app.window.ctx.clone();
        let setup = |name: Option<&str>| Setup {
            vehicle_label: name.map(Into::into),
            ..Setup::default()
        };
        let use_car = |app: &mut App, (params, name): (Params, Option<&str>)| {
            let case = short_test(params);
            app.work
                .apply_input(&ctx, case, None, Arc::new(setup(name)));
            app.finish();
        };
        use_car(&mut app, swept);
        app.work.config.samples = [2, 2];
        app.work.config.options.backend = vms_compute::Backend::Cpu;
        app.work
            .start(&ctx, Request::Sweep(app.work.config.clone()));
        app.finish();
        use_car(&mut app, chosen);
        app.work.restore_search(&ctx);
        app.finish();
        let (params, name) = swept;
        shows(&mut app, &params, &setup(name), "condition of the sweep");
        // It is also the first state of this input.
        app.work
            .choose_design(Design::standard(VehicleKind::Sport), false);
        app.work.reopen_input();
        app.work.edited();
        app.pass_edit_delay();
        shows(&mut app, &params, &setup(name), "first state");
    }
}

#[test]
fn the_garage_brings_the_vehicle_back() {
    let mut app = App::with_files(&["VMS-Desktop"], tempfile::tempdir().unwrap());
    let root = app.dir.path().join("user/garage");
    for (i, params) in reference_cars().into_iter().chain(plain_cars()).enumerate() {
        let (name, mu) = (format!("차 {i}"), app.work.draft.params.mu);
        garage::write_vehicle(&root, &name, params);
        app.work
            .choose_design(Design::standard(VehicleKind::Suv), false);
        app.work.open_garage();
        app.settle();
        // The newest one is the last of the list.
        let uses = |app: &mut App| {
            let texts = app.texts();
            let found = texts.into_iter().filter(|(text, _)| text == "이 차 사용");
            found.map(|(_, area)| area).collect::<Vec<_>>()
        };
        let card = uses(&mut app);
        assert_eq!(card.len(), 2, "the recommended one and {name}");
        app.click(card[1].center());
        app.pass_edit_delay();
        let setup = Setup {
            vehicle_label: Some(name),
            ..Setup::default()
        };
        shows(&mut app, &Params { mu, ..params }, &setup, "garage");
        std::fs::remove_dir_all(&root).unwrap();
    }
}

#[test]
fn the_first_state_of_a_vehicle_is_the_one_in_the_list() {
    let cars = reference_cars().into_iter().chain(plain_cars());
    for params in cars {
        let design = params.design.unwrap();
        let listed = match design.variant {
            Some(variant) => Design::reference(variant),
            None => Design::standard(design.kind),
        };
        // Friction belongs to the road, and drag is a choice of its own.
        let expected = Params {
            mu: params.mu,
            aero: params.aero.map(|_| listed.aero()),
            ..listed.params()
        };
        // The name of a car of the user goes with its values.
        for vehicle_label in [None, Some("출퇴근 차".into())] {
            let mut app = App::open(&["VMS-Desktop", "--fresh"]);
            let setup = Setup {
                vehicle_label,
                ..Setup::default()
            };
            app.work
                .apply_input(&app.window.ctx, short_test(params), None, Arc::new(setup));
            app.work.choices.panel = Some(Panel::Reset);
            app.settle();
            app.click_text("현재 차종의 기본 제원과 구성으로 복원");
            app.pass_edit_delay();
            shows(&mut app, &expected, &Setup::default(), "reset");
        }
    }
}

#[test]
fn the_vehicles_of_earlier_files_come_back() {
    for version in VERSIONS {
        for paused in [false, true] {
            let dir = copied(version);
            if paused {
                let user = dir.path().join("user");
                std::fs::rename(&user, dir.path().join("used")).unwrap();
                std::fs::rename(dir.path().join("paused"), &user).unwrap();
            }
            let mut app = App::with_files(&["VMS-Desktop"], dir);
            let reference = version == "0.6";
            let check = |app: &mut App, how: &str| {
                let how = format!("{version} {how}");
                let design = app.work.draft.params.design.unwrap();
                assert_eq!(design.variant.is_some(), reference, "{how}");
                let setup = Setup::clone(app.work.setup());
                let params = app.work.draft.params;
                if reference {
                    let car = vms_vehicle::ioniq5();
                    let heavier = params.sprung_mass_kg - car.sprung_mass_kg;
                    assert!((heavier - 120.).abs() < 1e-9, "{how}");
                    shows(app, &params, &setup, &how);
                }
            };
            check(&mut app, "settings");
            let runs: Vec<_> = app.work.history.runs.iter().map(|r| r.id.clone()).collect();
            assert_eq!(runs.len(), 2);
            for (i, file) in ["case.json", "session.json"].into_iter().enumerate() {
                let file = app.dir.path().join(file);
                for (name, open) in WAYS {
                    open(&mut app, &file, &runs[i]);
                    check(&mut app, name);
                }
            }
        }
    }
}

#[test]
fn a_changed_drive_makes_it_a_plain_suv() {
    let mut app = App::open(&["VMS-Desktop", "--fresh"]);
    app.work
        .use_vehicle(vms_vehicle::ioniq5(), "Hyundai IONIQ 5".into());
    app.pass_edit_delay();
    let mut design = Design::ioniq5();
    design.power = Power::Diesel;
    app.work.choose_design(design, true);
    app.pass_edit_delay();
    design.variant = None;
    let params = Params {
        aero: Some(design.aero()),
        ..design.params()
    };
    shows(&mut app, &params, &Setup::default(), "diesel");
}

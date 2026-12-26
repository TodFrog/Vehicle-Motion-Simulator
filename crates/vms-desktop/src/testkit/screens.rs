//! The screens that a refactoring must not change. `ui_dump` writes all of them as text:
//!
//! `VMS_UI_OUT=<new folder>` writes the dumps, `VMS_UI_BASE=<folder>` compares with earlier ones.
//! Both can be set. The fonts of the PC decide the positions, so compare only dumps of one PC.
//!
//! `cargo test --release -p vms-desktop ui_dump -- --ignored --nocapture`
use super::{
    dump::{self, Dump},
    *,
};
use crate::{
    app::Exit,
    pages::{PAGES, Section},
    pickers::Panel,
    results::{Needs, RESULTS, Tab},
    work::Request,
};
use vms_compute::Backend;
use vms_lab::{experiment::Ecu, session::Listed, world::Traffic};

const WINDOWS: [[f32; 2]; 3] = [[1060., 680.], [1500., 900.], [1920., 1080.]];
/// Widths of the settings column in the smallest and in a large window.
const COLUMNS: [f32; 2] = [280., 352.];
const PICKERS: [(Panel, &str); 5] = [
    (Panel::Vehicles, "vehicles"),
    (Panel::Scenarios, "scenarios"),
    (Panel::Solver, "solver"),
    (Panel::Reset, "reset"),
    (Panel::Settings, "settings"),
];

/// How to bring the application to the state that is dumped.
struct Setup {
    name: &'static str,
    argv: &'static [&'static str],
    /// Example session, relative to the folder of the examples.
    session: Option<&'static str>,
    /// Version whose saved files are used, see `saved`.
    files: Option<&'static str>,
    prepare: fn(&mut App),
}

const PLAIN: Setup = Setup {
    name: "",
    argv: &["--fresh"],
    session: None,
    files: None,
    prepare: |_| {},
};

const SETUPS: [Setup; 13] = [
    Setup {
        name: "start",
        ..PLAIN
    },
    Setup {
        name: "bump",
        argv: &["--preview"],
        ..PLAIN
    },
    Setup {
        name: "lane",
        argv: &["--preview", "--scenario", "lane-double"],
        prepare: |app| app.work.choices.last_custom = None,
        ..PLAIN
    },
    Setup {
        name: "rough",
        argv: &["--preview", "--scenario", "rough-broken"],
        prepare: |app| app.work.choices.profile_plot = true,
        ..PLAIN
    },
    Setup {
        name: "ioniq5",
        argv: &["--fresh", "--vehicle", "ioniq5"],
        prepare: |app| {
            app.work
                .use_vehicle(vms_vehicle::ioniq5(), "Hyundai IONIQ 5".into());
            app.pass_edit_delay();
        },
        ..PLAIN
    },
    Setup {
        name: "follow",
        argv: &[],
        session: Some("follow.json"),
        prepare: |app| run(app, Request::Persist),
        ..PLAIN
    },
    Setup {
        name: "junction",
        argv: &["--preview"],
        session: Some("junction.json"),
        ..PLAIN
    },
    Setup {
        name: "batch",
        prepare: |app| {
            app.work.config.options.backend = Backend::Cpu;
            app.work.config.samples = [3, 2];
            run(app, Request::Sweep(app.work.config.clone()));
        },
        ..PLAIN
    },
    Setup {
        name: "compare",
        argv: &["--preview"],
        prepare: |app| {
            // The table of a batch that no longer fits the input offers to go back.
            app.work.config.options.backend = Backend::Cpu;
            app.work.config.samples = [2, 2];
            run(app, Request::Sweep(app.work.config.clone()));
            app.work.compare_solver(&app.window.ctx);
            app.finish();
        },
        ..PLAIN
    },
    Setup {
        name: "driver",
        prepare: |app| {
            app.work.change_lab(|lab| {
                lab.driver = Some(driver());
                lab.ecu = Some(Default::default());
            });
            app.work.equipment.recordings.put_back(driver(), true);
            run(app, Request::Preview);
        },
        ..PLAIN
    },
    Setup {
        name: "invalid",
        prepare: |app| {
            app.work.draft.input.speed_kmh = 900.;
            app.work.edited();
            app.pass_edit_delay();
        },
        ..PLAIN
    },
    // An experiment that is switched off for a sweep
    Setup {
        name: "paused",
        argv: &["--fresh"],
        session: Some("junction.json"),
        prepare: |app| {
            app.work.suspend_lab();
            app.pass_edit_delay();
        },
        ..PLAIN
    },
    // Settings, garage and history of an earlier start
    Setup {
        name: "restored",
        argv: &[],
        files: Some("0.6"),
        ..PLAIN
    },
];

/// An experiment that ends before the first command and sensor report, with a car in the way and
/// more cars than are recorded. Only its log is dumped.
const WARNINGS: Setup = Setup {
    name: "warnings",
    argv: &["--fresh"],
    session: Some("follow.json"),
    prepare: |app| {
        app.work.draft.duration_us = 300_000;
        app.work.change_lab(|lab| {
            lab.world.acc = None;
            for sensor in &mut lab.world.sensors {
                sensor.delay_us = 400_000;
            }
            lab.world.traffic = (0..5)
                .map(|i| Traffic::leading(&format!("car-{i}"), 20. * f64::from(i) - 3., 60.))
                .collect();
            lab.ecu = Some(Ecu {
                delay_us: 400_000,
                ..Ecu::default()
            });
        });
        run(app, Request::Preview);
    },
    ..PLAIN
};

fn run(app: &mut App, request: Request) {
    app.work.start(&app.window.ctx, request);
    app.finish();
}

impl App {
    /// Manual edits are taken over after a short pause.
    pub fn pass_edit_delay(&mut self) {
        std::thread::sleep(Duration::from_millis(200));
        self.frame(vec![]);
        self.finish();
    }

    /// Names and times that differ from run to run are set to fixed values.
    fn fix(&mut self) {
        let work = &mut self.work;
        let id = work.run.run_id.take();
        if id.is_some() {
            // The prefix marks an experiment.
            work.run.run_id = Some("lab-0".into());
            let listed = |id: &str, case: &str| Listed {
                id: id.into(),
                case_id: Some(case.into()),
            };
            work.history.runs = vec![
                listed("lab-0", "follow-lead"),
                listed("run-1", "lane-double"),
                listed("run-2", "시험 이름이 목록보다 긴 기록"),
            ];
        }
        if let Some(trace) = work
            .run
            .experiment
            .as_mut()
            .and_then(std::sync::Arc::get_mut)
        {
            trace.timing.elapsed_s = 1.25;
        }
        let mut took = None;
        if let Some(search) = &mut work.results {
            took = Some(format!("{:.1} ms", search.report.timings.elapsed_ms));
            search.report.timings.elapsed_ms = 12.5;
        }
        for mut text in std::mem::take(&mut work.log).into_iter().rev() {
            for (real, fixed) in [(&id, "run-0"), (&took, "12.5 ms")] {
                if let Some(real) = real {
                    text = text.replace(real.as_str(), fixed);
                }
            }
            work.note(text);
        }
        work.root = "runs".into();
        work.time = 0.4 * work.duration();
        if !work.has_trace() {
            work.time = 0.;
        }
    }

    /// Forgets scroll positions, focus and everything else of the last screen.
    fn clear(&mut self) {
        self.window.ctx.memory_mut(|m| {
            m.data = Default::default();
            m.reset_areas();
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        let work = &mut self.work;
        work.choices.panel = None;
        work.choices.open = Default::default();
        work.section = Section::Experiment;
        work.tab = Tab::Signals;
        work.movie.expanded = false;
        work.show_help = false;
        work.error = None;
        work.exit = Exit::Open;
    }

    fn screen(&mut self) -> String {
        self.settle();
        dump::frame(&self.frame(vec![]))
    }
}

fn open(setup: &Setup, size: [f32; 2]) -> App {
    let session = setup.session.map(|name| {
        let examples = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/lab/");
        format!("{examples}{name}")
    });
    let argv = ["VMS-Desktop"]
        .into_iter()
        .chain(setup.argv.iter().copied());
    let argv: Vec<_> = argv.chain(session.as_deref()).collect();
    let dir = setup
        .files
        .map_or_else(|| tempfile::tempdir().unwrap(), saved::copied);
    let mut app = App::start(&argv, size.into(), Part::Everything, dir);
    // The search field of a picker has the focus. Its cursor must not depend on the clock.
    let ctx = &app.window.ctx;
    ctx.all_styles_mut(|style| style.visuals.text_cursor.blink = false);
    (setup.prepare)(&mut app);
    app.fix();
    app
}

fn file_name(page: Section) -> String {
    format!("{page:?}").to_lowercase()
}

/// The whole window: every result tab, picker, editor and message.
fn windows(setup: &Setup, size: [f32; 2], out: &mut Dump) {
    let mut app = open(setup, size);
    let prefix = format!("{}/{}x{}", setup.name, size[0], size[1]);
    let mut add = |app: &mut App, name: &str| out.add(format!("{prefix}/{name}"), app.screen());
    for row in RESULTS {
        if row.needs == Needs::Map && app.work.setup().lab.map.is_none() {
            continue;
        }
        app.clear();
        app.work.tab = row.id;
        add(&mut app, &format!("tab-{}", row.arg));
    }
    for page in PAGES {
        app.clear();
        app.work.section = page.id;
        add(&mut app, &format!("page-{}", file_name(page.id)));
    }
    for (panel, name) in PICKERS {
        app.clear();
        app.work.choices.panel = Some(panel);
        add(&mut app, &format!("pick-{name}"));
    }
    app.clear();
    app.work.movie.expanded = true;
    add(&mut app, "movie");
    app.clear();
    app.work.show_help = true;
    add(&mut app, "help");
    app.clear();
    app.work.error = Some("첫 줄\n둘째 줄".into());
    add(&mut app, "error");
    app.clear();
    app.work.exit = Exit::Asking;
    add(&mut app, "exit");
    app.clear();
    app.work.open_garage();
    add(&mut app, "garage");
    if setup.files.is_some() {
        for (button, name) in [
            ("수정", "garage-edit"),
            ("현재 차량 저장 (SUV)", "garage-new"),
        ] {
            app.click_text(button);
            add(&mut app, name);
            app.key(Key::Escape);
        }
    }
    app.key(Key::Escape);
    app.clear();
    app.work.section = Section::World;
    app.work.equipment.world_editor.open_editor();
    add(&mut app, "sensor-editor");
    app.work.equipment.world_editor.hide_editor();
    // Last, because an empty map is added to a test without one.
    app.clear();
    app.work.section = Section::Map;
    app.work.map_editor.open_editor();
    add(&mut app, "map-editor");
}

/// The complete settings pages, without scrolling, and the order of their fields.
fn columns(setup: &Setup, width: f32, out: &mut Dump) {
    // Only the whole application collects finished jobs, so it draws until everything is ready.
    let mut app = open(setup, [width, 6000.]);
    app.part = Part::Inspector;
    for page in PAGES {
        for open in [false, true] {
            app.clear();
            app.work.section = page.id;
            app.details(open);
            let details = if open { "-details" } else { "" };
            let page = file_name(page.id);
            let name = format!("{}/column-{width}/{page}{details}", setup.name);
            out.add(name.clone(), app.screen());
            out.add(format!("{name}-tab"), dump::tab_order(&mut app));
        }
    }
}

fn warnings(out: &mut Dump) {
    for size in WINDOWS {
        let mut app = open(&WARNINGS, size);
        app.clear();
        app.work.tab = Tab::Log;
        out.add(
            format!("warnings/{}x{}/tab-log", size[0], size[1]),
            app.screen(),
        );
    }
}

fn everything(setups: &[Setup]) -> Dump {
    let mut out = Dump::default();
    warnings(&mut out);
    for setup in setups {
        println!("{}", setup.name);
        for size in WINDOWS {
            windows(setup, size, &mut out);
        }
        for width in COLUMNS {
            columns(setup, width, &mut out);
        }
    }
    out
}

#[test]
fn the_same_input_gives_the_same_screens() {
    let once = || {
        let mut out = Dump::default();
        windows(&SETUPS[0], WINDOWS[0], &mut out);
        columns(&SETUPS[0], COLUMNS[0], &mut out);
        out
    };
    let (a, b) = (once(), once());
    assert!(a.len() > 40);
    let changed = a.differences(&b);
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

#[test]
#[ignore = "writes or compares every screen, see the top of this file"]
fn ui_dump() {
    let folder = |name| std::env::var_os(name).map(PathBuf::from);
    let now = everything(&SETUPS);
    println!("{} screens", now.len());
    if let Some(dir) = folder("VMS_UI_OUT") {
        now.write(&dir);
    }
    if let Some(dir) = folder("VMS_UI_BASE") {
        let changed = now.differences(&Dump::read(&dir));
        println!("{}", changed.join("\n"));
        assert!(changed.is_empty(), "{} screens differ", changed.len());
    }
}

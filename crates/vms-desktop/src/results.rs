//! The result area below the picture. The bar, `--tab`, the export button and the drawing of a
//! result come from its row in `RESULTS`. A new result is a file with its `draw`, a `Tab` and a row.
use crate::{
    app::Workbench,
    pages::Section,
    ui::{icons::*, theme::*, widgets::*},
    work::Setup,
};
use eframe::egui::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Signals,
    Wheels,
    Batch,
    Compare,
    Log,
    Lab,
    Map,
}

/// What a result shows. Without it the planned test takes its place.
#[derive(Clone, Copy, PartialEq)]
pub enum Needs {
    /// A calculated run.
    Run,
    /// The map of the test. The result is hidden without one and can be opened before the run.
    Map,
    /// It has its own message as long as it is empty.
    Nothing,
}

pub struct Row {
    pub id: Tab,
    /// Value of `--tab`.
    pub arg: &'static str,
    name: &'static str,
    icon: Icon,
    /// In a narrow and in a wide result area.
    widths: [f32; 2],
    pub needs: Needs,
    /// Hint of the export button. `Workbench::export` writes the file.
    export: Option<&'static str>,
    draw: fn(&mut Workbench, &mut Ui, Rect),
}

/// Around a result, below the bar.
pub const MARGIN: Margin = Margin {
    left: 15,
    right: 15,
    top: 48,
    bottom: 8,
};
const SHORT: [f32; 2] = [66., 74.];
const LONG: [f32; 2] = [96., 102.];
const CSV: Option<&str> = Some("원본 CSV 내보내기");

/// In the order of the bar.
pub const RESULTS: [Row; 7] = [
    Row {
        id: Tab::Signals,
        arg: "signals",
        name: "신호",
        icon: Icon::Chart,
        widths: SHORT,
        needs: Needs::Run,
        export: CSV,
        draw: Workbench::graphs,
    },
    Row {
        id: Tab::Wheels,
        arg: "wheels",
        name: "바퀴 상태",
        icon: Icon::Car,
        widths: LONG,
        needs: Needs::Run,
        export: CSV,
        draw: Workbench::wheels,
    },
    Row {
        id: Tab::Batch,
        arg: "batch",
        name: "배치 결과",
        icon: Icon::Grid,
        widths: LONG,
        needs: Needs::Nothing,
        export: Some("전체 배치 JSON 내보내기"),
        draw: Workbench::batch_table,
    },
    Row {
        id: Tab::Compare,
        arg: "compare",
        name: "비교",
        icon: Icon::Repeat,
        widths: SHORT,
        needs: Needs::Run,
        export: CSV,
        draw: Workbench::compare,
    },
    Row {
        id: Tab::Log,
        arg: "log",
        name: "로그",
        icon: Icon::Terminal,
        widths: SHORT,
        needs: Needs::Nothing,
        export: None,
        draw: Workbench::log_result,
    },
    Row {
        id: Tab::Lab,
        arg: "lab",
        name: "실험",
        icon: Icon::Cpu,
        widths: SHORT,
        needs: Needs::Run,
        export: CSV,
        draw: Workbench::lab_result,
    },
    Row {
        id: Tab::Map,
        arg: "map",
        name: "지도",
        icon: Icon::Road,
        widths: SHORT,
        needs: Needs::Map,
        export: CSV,
        draw: Workbench::map_result,
    },
];

impl Tab {
    fn row(self) -> &'static Row {
        RESULTS
            .iter()
            .find(|row| row.id == self)
            .expect("every result has a row")
    }
}

/// Everything that `--tab` accepts.
pub fn tabs() -> impl Iterator<Item = &'static str> {
    std::iter::once("auto").chain(RESULTS.iter().map(|row| row.arg))
}

/// The result for a value of `--tab`.
pub fn first_tab(name: &str, setup: &Setup) -> Result<Tab, &'static str> {
    match RESULTS.iter().find(|row| row.arg == name) {
        Some(row) if row.needs == Needs::Map && setup.lab.map.is_none() => {
            Err("지도 탭을 보려면 지도를 포함한 시험 세션을 여세요.")
        }
        Some(row) => Ok(row.id),
        None if setup.active() => Ok(Tab::Lab),
        None => Ok(Tab::Signals),
    }
}

impl Workbench {
    pub fn analysis(&mut self, ui: &mut Ui, r: Rect) {
        let has_map = self.setup.lab.map.is_some();
        if self.tab == Tab::Map && !has_map {
            self.tab = Tab::Lab;
        }
        let p = ui.painter_at(r);
        let y = r.top() + 20.;
        let mut x = r.left() + 13.;
        for (i, row) in RESULTS.iter().enumerate() {
            if row.needs == Needs::Map && !has_map {
                continue;
            }
            let w = row.widths[usize::from(r.width() >= 637.)];
            let hit = rect(x, r.top(), w, 40.);
            let response = click(ui, ("tab", i), hit);
            if response.clicked() {
                self.tab = row.id;
                if row.id == Tab::Batch {
                    self.section = Section::Batch;
                }
            }
            let selected = row.id == self.tab;
            let c = if selected {
                MINT
            } else if response.hovered() {
                WHITE
            } else {
                DIM
            };
            icon(&p, pos2(x + 15., y), 15., c, row.icon);
            label(
                &p,
                pos2(x + 29., y),
                Align2::LEFT_CENTER,
                row.name,
                bold(13.),
                c,
            );
            if selected {
                p.rect_filled(rect(x + 4., r.top() + 38., w - 13., 2.), 0., MINT);
            }
            x += w;
        }
        if r.width() > 760. && r.right() - x > 186. {
            let info = if self.tab == Tab::Batch {
                "조건별 최대 상하가속도".into()
            } else {
                if self.has_trace() {
                    format!("{} / {} 단계", self.tick(), self.run.case.ticks())
                } else {
                    format!("{} 단계 예정", self.draft.ticks())
                }
            };
            label(
                &p,
                pos2(r.right() - 54., y),
                Align2::RIGHT_CENTER,
                info,
                font(12.5),
                DIM,
            );
        }
        let row = self.tab.row();
        let ready = match row.needs {
            Needs::Nothing => self.current_search().is_some(),
            Needs::Run | Needs::Map => self.has_trace(),
        };
        if let Some(hint) = row.export
            && ready
            && !self.busy()
            && icon_button(
                ui,
                "export",
                rect(r.right() - 43., y - 15., 30., 30.),
                Icon::Download,
                hint,
                false,
            )
            .clicked()
        {
            self.export();
        }
        line(
            &p,
            pos2(r.left(), r.top() + 40.),
            pos2(r.right(), r.top() + 40.),
            BORDER,
        );
        let body = r - MARGIN;
        let waits = match row.needs {
            Needs::Run => !self.has_trace(),
            Needs::Map => !self.has_trace() && self.pose_pending,
            Needs::Nothing => false,
        };
        if waits {
            self.preparation(ui, body);
        } else {
            (row.draw)(self, ui, body);
        }
    }
    fn lab_result(&mut self, ui: &mut Ui, r: Rect) {
        let (tick, selected) = (self.tick(), self.equipment.panel.selected);
        if let Some(tick) = crate::lab_results::show(ui, r, &self.run, tick, selected) {
            self.playing = false;
            self.time = (tick as f64 * self.run.case.step_us as f64 * 1e-6).min(self.duration());
        }
    }
    fn map_result(&mut self, ui: &mut Ui, r: Rect) {
        let tick = self.tick();
        let recorded = self.run.experiment.as_ref();
        let lab = recorded.map_or(&self.setup.lab, |e| &e.setup.lab);
        if let Some(at) = self.replay_map.show(ui, r, &self.run, lab, tick) {
            self.playing = false;
            self.time = self.run.samples[at].time_s;
        }
    }
    fn log_result(&mut self, ui: &mut Ui, r: Rect) {
        let mut list = ui.new_child(UiBuilder::new().id_salt("log").max_rect(r));
        list.set_clip_rect(r);
        ScrollArea::vertical().show(&mut list, |ui| {
            ui.label(RichText::new(format!("실행 폴더    {}", self.root.display())).color(DIM));
            for item in &self.log {
                ui.label(RichText::new(item).color(SOFT));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{args::Args, testkit::App};
    use clap::Parser;

    #[test]
    fn every_result_has_one_row_and_opens_by_its_name() {
        let names = [
            ("auto", Tab::Signals),
            ("signals", Tab::Signals),
            ("wheels", Tab::Wheels),
            ("batch", Tab::Batch),
            ("compare", Tab::Compare),
            ("log", Tab::Log),
            ("lab", Tab::Lab),
        ];
        // The map needs a test with one, see below.
        assert_eq!(tabs().count(), names.len() + 1);
        for (name, tab) in names {
            let work = App::open(&["VMS-Desktop", "--fresh", "--tab", name]).work;
            assert_eq!(work.tab, tab, "{name}");
            let page = if tab == Tab::Batch {
                Section::Batch
            } else {
                Section::Experiment
            };
            assert_eq!(work.section, page, "{name}");
        }
        for row in &RESULTS {
            assert_eq!(row.id.row().arg, row.arg);
        }
        assert!(Args::try_parse_from(["VMS-Desktop", "--tab", "unknown"]).is_err());
    }

    #[test]
    fn the_map_result_needs_a_map_and_an_active_lab_opens_its_own_result() {
        let mut setup = Setup::default();
        assert_eq!(first_tab("auto", &setup), Ok(Tab::Signals));
        assert!(first_tab("map", &setup).is_err());
        setup.lab.map = Some(vms_lab::map::Map::sample());
        assert_eq!(first_tab("map", &setup), Ok(Tab::Map));
        assert_eq!(first_tab("auto", &setup), Ok(Tab::Lab));
        assert_eq!(first_tab("signals", &setup), Ok(Tab::Signals));
    }
}

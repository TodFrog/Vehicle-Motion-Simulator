//! The settings pages. Menu, title, `--panel` and everything else about a page comes from its row
//! in `PAGES`. A new page is a file with its `draw`, a `Section` and a row.
use crate::{app::Workbench, results::Tab, ui::icons::Icon, workspace::preferences::Panel};
use eframe::egui::{Context, Id, Ui};
use std::ops::{Index, IndexMut};

mod batch;
mod commands;
mod computer;
mod experiment;
mod map;
mod vehicle;
mod wheel;
mod world;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Experiment,
    Vehicle,
    Controls,
    Batch,
    World,
    Computer,
    Wheel,
    Map,
}

/// The button beside the title of a page.
#[derive(Clone, Copy, PartialEq)]
pub enum Extra {
    /// Opens the details below a button at the end of the page. The view moves there.
    DetailsBelow,
    /// Opens more fields between the simple settings.
    DetailsBetween,
    MapEditor,
}

pub struct Page {
    pub id: Section,
    /// Value of `--panel` that opens the page.
    pub arg: Option<&'static str>,
    pub menu: &'static str,
    /// Open question where it differs from `menu`, see `ui::names`.
    pub title: &'static str,
    pub icon: Icon,
    /// Result that the menu shows with the page. Without one only the results of a batch give way.
    pub tab: Option<Tab>,
    pub extra: Extra,
    pub draw: fn(&mut Workbench, &mut Ui),
}

/// In the order of the menu.
pub const PAGES: [Page; 8] = [
    Page {
        id: Section::Experiment,
        arg: None,
        menu: "시험 조건",
        title: "시험 조건",
        icon: Icon::Sliders,
        tab: None,
        extra: Extra::DetailsBelow,
        draw: Workbench::experiment,
    },
    Page {
        id: Section::Vehicle,
        arg: Some("vehicle"),
        menu: "차량과 현가장치",
        title: "차량 제원",
        icon: Icon::Car,
        tab: None,
        extra: Extra::DetailsBelow,
        draw: Workbench::vehicle_setup,
    },
    Page {
        id: Section::Controls,
        arg: Some("controls"),
        menu: "조향과 가감속",
        title: "조향과 가감속",
        icon: Icon::Chart,
        tab: None,
        extra: Extra::DetailsBelow,
        draw: Workbench::commands,
    },
    Page {
        id: Section::Batch,
        arg: None,
        menu: "여러 조건 비교",
        title: "여러 조건 비교",
        icon: Icon::Grid,
        tab: Some(Tab::Batch),
        extra: Extra::DetailsBelow,
        draw: Workbench::search,
    },
    Page {
        id: Section::World,
        arg: None,
        menu: "주행 환경과 센서",
        title: "주행 환경",
        icon: Icon::Road,
        tab: Some(Tab::Lab),
        extra: Extra::DetailsBetween,
        draw: Workbench::environment_controls,
    },
    Page {
        id: Section::Map,
        arg: Some("map"),
        menu: "지도와 장애물",
        title: "지도와 장애물",
        icon: Icon::Road,
        tab: Some(Tab::Lab),
        extra: Extra::MapEditor,
        draw: Workbench::map_controls,
    },
    Page {
        id: Section::Computer,
        arg: Some("computer"),
        menu: "차량 컴퓨터",
        title: "차량 컴퓨터",
        icon: Icon::Cpu,
        tab: Some(Tab::Lab),
        extra: Extra::DetailsBetween,
        draw: Workbench::computer_controls,
    },
    Page {
        id: Section::Wheel,
        arg: Some("wheel"),
        menu: "핸들과 페달",
        title: "핸들과 페달",
        icon: Icon::Sliders,
        tab: Some(Tab::Lab),
        extra: Extra::DetailsBetween,
        draw: Workbench::wheel_controls,
    },
];

impl Section {
    pub fn page(self) -> &'static Page {
        PAGES
            .iter()
            .find(|page| page.id == self)
            .expect("every section has a row")
    }
}

type OpenPart = fn(&mut Workbench, &Context);
/// Values of `--panel` that open a window or a certain part of a page.
const PARTS: [(&str, OpenPart); 11] = [
    ("vehicles", |w, _| w.studio.panel = Some(Panel::Vehicles)),
    ("scenarios", |w, _| w.studio.panel = Some(Panel::Scenarios)),
    ("solver", |w, _| w.studio.panel = Some(Panel::Solver)),
    ("garage", |w, _| w.open_garage()),
    ("details", |w, ctx| {
        // The present page stays: a start with a batch result opens on its page.
        w.studio.open[Section::Experiment] = true;
        turn_to_part(ctx, "focus-details");
    }),
    ("tire", |w, ctx| {
        w.open_details(Section::Vehicle, true);
        let has_model = w.draft.params.tire.is_some();
        turn_to_part(
            ctx,
            if has_model {
                "focus-tire"
            } else {
                "focus-details"
            },
        );
    }),
    ("aero", |w, ctx| {
        w.open_details(Section::Vehicle, true);
        turn_to_part(ctx, "focus-aero");
    }),
    // Without the details, even if they were open at the end of the last session.
    ("world", |w, _| w.open_details(Section::World, false)),
    ("sensors", |w, _| w.open_details(Section::World, true)),
    ("sensor-editor", |w, _| {
        w.section = Section::World;
        w.equipment.panel.open_editor();
    }),
    ("map-editor", |w, _| {
        w.section = Section::Map;
        w.map_editor.open_editor();
    }),
];

/// The page scrolls to this part when it is drawn.
fn turn_to_part(ctx: &Context, name: &str) {
    ctx.data_mut(|d| d.insert_temp(Id::new(name), true));
}

/// Everything that `--panel` accepts.
pub fn panels() -> impl Iterator<Item = &'static str> {
    let parts = PARTS.iter().map(|(name, _)| *name);
    PAGES.iter().filter_map(|page| page.arg).chain(parts)
}

impl Workbench {
    pub(crate) fn open_panel(&mut self, ctx: &Context, name: &str) {
        if let Some(page) = PAGES.iter().find(|page| page.arg == Some(name)) {
            self.section = page.id;
        } else if let Some((_, open)) = PARTS.iter().find(|(part, _)| *part == name) {
            open(self, ctx);
        }
    }
    fn open_details(&mut self, section: Section, open: bool) {
        self.section = section;
        self.studio.open[section] = open;
    }
    /// A choice in the menu.
    pub(crate) fn turn_to(&mut self, page: &Page) {
        self.section = page.id;
        if let Some(tab) = page.tab {
            self.tab = tab;
        } else if self.tab == Tab::Batch {
            self.tab = Tab::Signals;
        }
    }
}

/// The pages whose details are open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Open([bool; PAGES.len()]);

impl Index<Section> for Open {
    type Output = bool;
    fn index(&self, section: Section) -> &bool {
        &self.0[section as usize]
    }
}
impl IndexMut<Section> for Open {
    fn index_mut(&mut self, section: Section) -> &mut bool {
        &mut self.0[section as usize]
    }
}
impl Open {
    pub fn get<const N: usize>(&self, pages: [Section; N]) -> [bool; N] {
        pages.map(|page| self[page])
    }
    pub fn set<const N: usize>(&mut self, pages: [Section; N], open: [bool; N]) {
        for (page, open) in pages.into_iter().zip(open) {
            self[page] = open;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::App;

    #[test]
    fn every_page_has_one_row_and_every_panel_one_name() {
        let mut open = Open::default();
        for page in &PAGES {
            assert_eq!(page.id.page().menu, page.menu);
            assert!(!std::mem::replace(&mut open[page.id], true));
        }
        let mut names: Vec<_> = panels().collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), panels().count());
    }

    #[test]
    fn every_panel_opens_its_page_part_or_window() {
        use Section::*;
        let cases = [
            ("vehicles", Experiment, Some(Panel::Vehicles), false),
            ("scenarios", Experiment, Some(Panel::Scenarios), false),
            ("solver", Experiment, Some(Panel::Solver), false),
            ("garage", Experiment, None, false),
            ("details", Experiment, None, true),
            ("vehicle", Vehicle, None, false),
            ("tire", Vehicle, None, true),
            ("aero", Vehicle, None, true),
            ("controls", Controls, None, false),
            ("world", World, None, false),
            ("sensors", World, None, true),
            ("sensor-editor", World, None, false),
            ("computer", Computer, None, false),
            ("wheel", Wheel, None, false),
            ("map", Map, None, false),
            ("map-editor", Map, None, false),
        ];
        assert_eq!(cases.len(), panels().count());
        for (name, section, panel, details) in cases {
            let work = App::open(&["VMS-Desktop", "--fresh", "--panel", name]).work;
            assert_eq!(
                (work.section, work.studio.panel),
                (section, panel),
                "{name}"
            );
            assert_eq!(work.studio.open[section], details, "{name}");
            let windows = [
                work.garage.is_open(),
                work.equipment.panel.editor_open(),
                work.map_editor.editor_open(),
            ];
            let named = ["garage", "sensor-editor", "map-editor"].map(|window| window == name);
            assert_eq!(windows, named, "{name}");
        }
    }

    #[test]
    fn the_world_page_opens_without_the_details_of_the_last_session() {
        let mut t = App::open(&["VMS-Desktop", "--fresh"]);
        t.work.studio.open[Section::World] = true;
        let ctx = t.window.ctx.clone();
        t.work.open_panel(&ctx, "world");
        assert!(!t.work.studio.open[Section::World]);
    }
}

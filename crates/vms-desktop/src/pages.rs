//! The settings pages. Menu, title, `--panel` and everything else about a page comes from its row
//! in `PAGES`. A new page is a file with its `draw` and a row. Its open details are kept for the
//! next start by `TEST_PAGES` or `EQUIPMENT_PAGES` in `workspace/preferences.rs`. A name for
//! `--panel` that opens its window or a part of it is an entry in `PARTS`. A page edits the draft
//! directly and the experiment through `Workbench::change_lab`.
use crate::{app::Workbench, pickers::Panel, results::Tab, table::table, ui::icons::Icon};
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

/// The button beside the title of a page.
#[derive(Clone, Copy, PartialEq)]
pub enum Extra {
    /// Opens the details below a button at the end of the page. The view moves there.
    DetailsBelow,
    /// Opens more fields between the simple settings.
    DetailsBetween,
    /// Opens the window of the map page, which has no details.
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
    /// Heading above the page in the menu. Pages of one group follow each other.
    pub group: &'static str,
    /// What the page holds, for the pointer on its row.
    pub about: &'static str,
    /// Result that the menu shows with the page. Without one only the results of a batch give way.
    pub tab: Option<Tab>,
    pub extra: Extra,
    pub window: Option<EditorWindow>,
    pub draw: fn(&mut Workbench, &mut Ui),
}

const TEST: &str = "시험 설정";
const EQUIPMENT: &str = "환경과 장비";

/// A window with the large editor of a page. While it is open, shortcuts and automatic previews
/// wait. It closes with the page and when a calculation starts.
#[derive(Clone, Copy)]
pub struct EditorWindow {
    is_open: fn(&Workbench) -> bool,
    close: fn(&mut Workbench),
}

table! {
    /// In the order of the menu.
    Section in PAGES: Page {
        Experiment {
            arg: None,
            menu: "시험 조건",
            title: "시험 조건",
            icon: Icon::Sliders,
            group: TEST,
            about: "속도, 시간, 노면과 계산 방법을 정합니다.",
            tab: None,
            extra: Extra::DetailsBelow,
            window: None,
            draw: Workbench::experiment,
        }
        Vehicle {
            arg: Some("vehicle"),
            menu: "차량과 현가장치",
            title: "차량 제원",
            icon: Icon::Car,
            group: TEST,
            about: "승차감, 구동, 현가장치와 타이어를 바꿉니다.",
            tab: None,
            extra: Extra::DetailsBelow,
            window: None,
            draw: Workbench::vehicle_setup,
        }
        Controls {
            arg: Some("controls"),
            menu: "조향과 가감속",
            title: "조향과 가감속",
            icon: Icon::Chart,
            group: TEST,
            about: "핸들, 가속과 제동의 세기와 시간을 정합니다.",
            tab: None,
            extra: Extra::DetailsBelow,
            window: None,
            draw: Workbench::commands,
        }
        Batch {
            arg: None,
            menu: "여러 조건 비교",
            title: "여러 조건 비교",
            icon: Icon::Grid,
            group: TEST,
            about: "속도와 감쇠를 바꾼 여러 시험을 한 번에 계산합니다.",
            tab: Some(Tab::Batch),
            extra: Extra::DetailsBelow,
            window: None,
            draw: Workbench::batch_controls,
        }
        World {
            arg: None,
            menu: "주행 환경과 센서",
            title: "주행 환경",
            icon: Icon::Road,
            group: EQUIPMENT,
            about: "주변 차량, 앞차 간격 유지와 센서를 정합니다.",
            tab: Some(Tab::Lab),
            extra: Extra::DetailsBetween,
            window: Some(EditorWindow {
                is_open: |w| w.equipment.world_editor.editor_open(),
                close: |w| w.equipment.world_editor.hide_editor(),
            }),
            draw: Workbench::environment_controls,
        }
        Map {
            arg: Some("map"),
            menu: "지도와 장애물",
            title: "지도와 장애물",
            icon: Icon::Road,
            group: EQUIPMENT,
            about: "도로, 경로와 장애물을 편집합니다.",
            tab: Some(Tab::Lab),
            extra: Extra::MapEditor,
            window: Some(EditorWindow {
                is_open: |w| w.map_editor.editor_open(),
                close: |w| w.map_editor.hide_editor(),
            }),
            draw: Workbench::map_controls,
        }
        Computer {
            arg: Some("computer"),
            menu: "차량 컴퓨터",
            title: "차량 컴퓨터",
            icon: Icon::Cpu,
            group: EQUIPMENT,
            about: "제어 명령의 주기와 지연을 정합니다.",
            tab: Some(Tab::Lab),
            extra: Extra::DetailsBetween,
            window: None,
            draw: Workbench::computer_controls,
        }
        Wheel {
            arg: Some("wheel"),
            menu: "핸들과 페달",
            title: "핸들과 페달",
            icon: Icon::Sliders,
            group: EQUIPMENT,
            about: "장치를 보정하고 운전 기록을 적용합니다.",
            tab: Some(Tab::Lab),
            extra: Extra::DetailsBetween,
            window: None,
            draw: Workbench::wheel_controls,
        }
    }
}

type OpenPart = fn(&mut Workbench, &Context);
/// Values of `--panel` that open a window or a certain part of a page.
const PARTS: [(&str, OpenPart); 11] = [
    ("vehicles", |w, _| w.choices.panel = Some(Panel::Vehicles)),
    ("scenarios", |w, _| w.choices.panel = Some(Panel::Scenarios)),
    ("solver", |w, _| w.choices.panel = Some(Panel::Solver)),
    ("garage", |w, _| w.open_garage()),
    ("details", |w, ctx| {
        // The present page stays: a start with a batch result opens on its page.
        w.choices.open[Section::Experiment] = true;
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
        w.equipment.world_editor.open_editor();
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
        self.choices.open[section] = open;
    }
    /// Opens the details of a page. The view moves there if they are below its button.
    pub(crate) fn show_details(&mut self, ctx: &Context, section: Section) {
        self.open_details(section, true);
        if section.row().extra == Extra::DetailsBelow {
            turn_to_part(ctx, "focus-details");
        }
    }
    pub(crate) fn editor_open(&self) -> bool {
        let mut windows = PAGES.iter().filter_map(|page| page.window);
        windows.any(|window| (window.is_open)(self))
    }
    /// Closes the editors of all pages but this one.
    pub(crate) fn close_editors(&mut self, except: Option<Section>) {
        for page in PAGES.iter().filter(|page| Some(page.id) != except) {
            if let Some(window) = page.window {
                (window.close)(self);
            }
        }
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
        for page in PAGES {
            assert_eq!(page.id.row().menu, page.menu);
            assert!(!std::mem::replace(&mut open[page.id], true));
        }
        // A group that came back would get a second heading.
        let mut groups: Vec<_> = PAGES.iter().map(|page| page.group).collect();
        groups.dedup();
        assert_eq!(groups, [TEST, EQUIPMENT]);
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
                (work.section, work.choices.panel),
                (section, panel),
                "{name}"
            );
            assert_eq!(work.choices.open[section], details, "{name}");
            let windows = [
                work.garage.is_open(),
                work.equipment.world_editor.editor_open(),
                work.map_editor.editor_open(),
            ];
            let named = ["garage", "sensor-editor", "map-editor"].map(|window| window == name);
            assert_eq!(windows, named, "{name}");
        }
    }

    #[test]
    fn the_world_page_opens_without_the_details_of_the_last_session() {
        let mut t = App::open(&["VMS-Desktop", "--fresh"]);
        t.work.choices.open[Section::World] = true;
        let ctx = t.window.ctx.clone();
        t.work.open_panel(&ctx, "world");
        assert!(!t.work.choices.open[Section::World]);
    }
}

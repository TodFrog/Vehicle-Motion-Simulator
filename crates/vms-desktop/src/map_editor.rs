//! Local road and obstacle editor. Only a committed edit publishes a new map.
use crate::theme::*;
use eframe::egui::*;
use vms_lab::map::{Map, Obstacle, ObstacleKind, Origin, Road, Route};

mod canvas;
pub(crate) use canvas::replay::Replay;
mod details;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Import,
    Load,
    Save,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
enum Item {
    #[default]
    None,
    Point(usize, usize),
    Object(usize),
}

impl Item {
    fn at(self, m: &Map) -> Option<[f64; 2]> {
        match self {
            Self::None => None,
            Self::Point(i, j) => m.roads.get(i)?.centerline.get(j).copied(),
            Self::Object(i) => Some(m.obstacles.get(i)?.position_m),
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Tool {
    #[default]
    Select,
    Draw,
    Place,
}

enum Edit {
    New(Option<Map>),
    Road(Vec<[f64; 2]>),
    Add(ObstacleKind, [f64; 2]),
    Move(Item, [f64; 2]),
    Insert(usize, usize, [f64; 2]),
    Extend(usize, f64, f64),
    Remove(Item),
    DeleteRoad(usize),
    Shape(usize, String, f64, u8, bool),
    Resize(usize, ObstacleKind, [f64; 3], f64),
    Origin(Origin),
    Align(usize, usize, bool, bool),
    Stop,
}

struct Record {
    map: Option<Map>,
    follow: Option<Route>,
    selection: Item,
}

#[derive(Default)]
pub struct Editor {
    pub changed: bool,
    open: bool,
    custom: bool,
    geo: [f64; 3],
    selection: Item,
    tool: Tool,
    kind: Option<ObstacleKind>,
    view: canvas::View,
    draft: Vec<[f64; 2]>,
    edit: Option<Edit>,
    undo: Vec<Record>,
    redo: Vec<Record>,
    error: String,
    reverse: bool,
    geo_edit: Option<[f64; 3]>,
    group: Option<Id>,
    last_group: Option<Id>,
    extension: Option<[f64; 2]>,
}

fn new_id(m: &Map, prefix: &str) -> String {
    let used: std::collections::HashSet<_> = m
        .roads
        .iter()
        .map(|r| r.id.as_str())
        .chain(m.obstacles.iter().map(|o| o.id.as_str()))
        .collect();
    (1..)
        .map(|i| format!("{prefix}-{i}"))
        .find(|s| !used.contains(s.as_str()))
        .unwrap()
}

fn origin([lat_deg, lon_deg, heading_deg]: [f64; 3]) -> Origin {
    Origin {
        lat_deg,
        lon_deg,
        heading_deg,
    }
}

impl Editor {
    pub fn import_origin(&self) -> Result<Option<Origin>, String> {
        if !self.custom {
            return Ok(None);
        }
        let o = origin(self.geo);
        o.validate()?;
        Ok(Some(o))
    }
    pub fn reset(&mut self) {
        *self = Self {
            open: self.open,
            custom: self.custom,
            geo: self.geo,
            ..Self::default()
        };
    }
    pub fn editor_open(&self) -> bool {
        self.open
    }
    pub fn open_editor(&mut self) {
        self.open = true;
    }
    pub fn hide_editor(&mut self) {
        self.open = false;
        self.view.cancel_drag()
    }
    fn select(&mut self, it: Item) {
        if self.selection != it {
            self.geo_edit = None;
            self.last_group = None;
            self.error.clear()
        }
        self.selection = it;
    }

    fn restore(&mut self, map: &mut Option<Map>, follow: &mut Option<Route>, redo: bool) {
        let (src, dest) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(saved) = src.pop() {
            dest.push(Record {
                map: map.take(),
                follow: follow.take(),
                selection: self.selection,
            });
            *map = saved.map;
            *follow = saved.follow;
            self.selection = saved.selection;
            self.geo_edit = None;
            self.changed = true;
            self.last_group = None;
            self.error.clear();
            self.view = Default::default();
            self.tool = Tool::Select;
        }
    }

    fn commit(
        &mut self,
        map: &mut Option<Map>,
        follow: &mut Option<Route>,
        edit: Edit,
    ) -> Result<(), String> {
        let mut route = follow.clone();
        let mut selected = self.selection;
        let mut fit = false;
        let next = if let Edit::New(value) = edit {
            selected = Item::None;
            route = None;
            fit = true;
            value
        } else {
            let mut m = map.clone().ok_or("먼저 지도를 만드세요.")?;
            let mut changed_path = None;
            match edit {
                Edit::New(_) => unreachable!(),
                Edit::Road(points) => {
                    selected = Item::Point(m.roads.len(), 0);
                    let mut road = Road::straight(new_id(&m, "road"), [0.; 2], [0.; 2]);
                    road.centerline = points;
                    fit = true;
                    m.roads.push(road)
                }
                Edit::Add(kind, p) => {
                    selected = Item::Object(m.obstacles.len());
                    m.obstacles
                        .push(Obstacle::new(new_id(&m, "object"), kind, p))
                }
                Edit::Move(item, p) => {
                    match item {
                        Item::Point(i, j) => {
                            m.roads[i].centerline[j] = p;
                            changed_path = Some(i)
                        }
                        Item::Object(i) => m.obstacles[i].position_m = p,
                        Item::None => return Err("이동할 항목을 선택하세요.".into()),
                    }
                    selected = item;
                }
                Edit::Insert(i, j, p) => {
                    m.roads[i].centerline.insert(j, p);
                    changed_path = Some(i);
                    selected = Item::Point(i, j)
                }
                Edit::Extend(i, dimension, angle) => {
                    let r = &mut m.roads[i];
                    let n = r.centerline.len();
                    let a = r.centerline[n - 2];
                    let b = r.centerline[n - 1];
                    let heading = (b[1] - a[1]).atan2(b[0] - a[0]);
                    let (s, c) = heading.sin_cos();
                    if angle == 0. {
                        r.centerline
                            .push([b[0] + dimension * c, b[1] + dimension * s]);
                    } else {
                        if dimension <= r.width_m * 0.5 {
                            return Err("회전 반경은 도로 폭의 절반보다 크게 설정하세요.".into());
                        }
                        // Sample the tangent arc with at most three degrees per chord.
                        let count = (angle.abs() / 3.).ceil() as usize;
                        for k in 1..=count {
                            let (sin, cos) =
                                (angle.abs().to_radians() * k as f64 / count as f64).sin_cos();
                            let x = dimension * sin;
                            let y = angle.signum() * dimension * (1. - cos);
                            r.centerline
                                .push([b[0] + c * x - s * y, b[1] + s * x + c * y]);
                        }
                    }
                    changed_path = Some(i);
                    selected = Item::Point(i, r.centerline.len() - 1);
                    fit = true;
                }
                Edit::Remove(Item::Object(i)) => {
                    m.obstacles.remove(i);
                    selected = Item::None
                }
                Edit::Remove(Item::Point(i, j)) => {
                    m.roads[i].centerline.remove(j);
                    changed_path = Some(i);
                    selected = Item::Point(i, j.saturating_sub(1))
                }
                Edit::Remove(Item::None) => return Ok(()),
                Edit::DeleteRoad(i) => {
                    let r = m.roads.remove(i);
                    if route.as_ref().is_some_and(|v| v.road_id == r.id) {
                        route = None
                    }
                    selected = Item::None
                }
                Edit::Shape(i, name, width, lanes, one_way) => {
                    let road = &mut m.roads[i];
                    road.name = name;
                    road.width_m = width;
                    road.lanes = lanes;
                    road.one_way = one_way;
                    if one_way
                        && route
                            .as_ref()
                            .is_some_and(|v| v.road_id == road.id && v.reverse)
                    {
                        route = None
                    }
                }
                Edit::Resize(i, kind, size, yaw) => {
                    let o = &mut m.obstacles[i];
                    o.kind = kind;
                    o.size_m = size;
                    o.yaw_deg = yaw;
                }
                Edit::Origin(o) => {
                    m.reanchor(o)?;
                    route = None;
                    fit = true;
                }
                Edit::Align(i, j, reverse, drive) => {
                    if drive && reverse && m.roads[i].one_way {
                        return Err("일방통행 도로는 정방향으로 선택하세요.".into());
                    }
                    m.align_road(i, j, reverse)?;
                    route = drive.then(|| Route {
                        road_id: m.roads[i].id.clone(),
                        reverse,
                    });
                    selected = Item::Point(i, j);
                    fit = true;
                }
                Edit::Stop => route = None,
            }
            if let Some(i) = changed_path
                && route.as_ref().is_some_and(|v| v.road_id == m.roads[i].id)
            {
                route = None
            }
            Some(m)
        };
        if let Some(m) = &next {
            m.validate()?
        }
        if self.group.is_none() || self.group != self.last_group {
            if self.undo.len() >= 12 {
                self.undo.remove(0);
            }
            self.undo.push(Record {
                map: map.take(),
                follow: follow.take(),
                selection: self.selection,
            });
        }
        self.last_group = self.group;
        self.redo.clear();
        *map = next;
        *follow = route;
        self.changed = true;
        self.selection = selected;
        self.error.clear();
        self.geo_edit = None;
        self.draft.clear();
        self.tool = Tool::Select;
        if fit {
            self.view = Default::default();
        }
        Ok(())
    }

    fn history(&mut self, ui: &mut Ui, map: &mut Option<Map>, follow: &mut Option<Route>) {
        let idle = self.draft.is_empty();
        if ui
            .add_enabled(idle && !self.undo.is_empty(), Button::new("실행 취소"))
            .clicked()
        {
            self.restore(map, follow, false)
        }
        if ui
            .add_enabled(idle && !self.redo.is_empty(), Button::new("다시 실행"))
            .clicked()
        {
            self.restore(map, follow, true)
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        map: &mut Option<Map>,
        follow: &mut Option<Route>,
    ) -> Option<Action> {
        self.changed = false;
        self.group = None;
        let mut action = None;
        // The persistent toolbar and --panel map-editor also work before
        // any map exists. Use the same undoable edit as the blank map button.
        if self.open && map.is_none() {
            self.edit = Some(Edit::New(Some(Map::default())));
        }
        if let Some(m) = map.as_ref() {
            ui.label(format!(
                "도로 {}개   장애물 {}개",
                m.roads.len(),
                m.obstacles.len()
            ));
            if let Some(v) = follow.as_ref() {
                ui.colored_label(MINT, format!("따라가기  {}", v.road_id));
            }
            if ui.button("지도 크게 열고 편집").clicked() {
                self.open = true
            }
            summary(ui, m);
        } else {
            ui.label("빈 지도에 도로를 그리거나 OSM 파일을 가져오세요.");
        }
        ui.add_enabled_ui(self.draft.is_empty(), |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("빈 지도").clicked() {
                    self.edit = Some(Edit::New(Some(Map::default())));
                    self.open = true;
                }
                if ui.button("교차로 예제").clicked() {
                    self.edit = Some(Edit::New(Some(Map::sample())));
                    self.open = true;
                }
                if map.is_some() && ui.button("지도 제거").clicked() {
                    self.edit = Some(Edit::New(None))
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("지도 열기").clicked() {
                    action = Some(Action::Load)
                }
                if ui
                    .add_enabled(map.is_some(), Button::new("지도 저장"))
                    .on_hover_text(
                        "도로와 장애물만 JSON으로 저장합니다. 따라가기는 시험 설정에 저장됩니다.",
                    )
                    .clicked()
                {
                    action = Some(Action::Save)
                }
            });
            ui.separator();
            if ui.button("OSM 파일 가져오기").clicked() {
                action = Some(Action::Import)
            }
        });
        ui.small("OSM XML 또는 Overpass JSON");
        ui.checkbox(&mut self.custom, "가져올 기준점 직접 지정");
        if self.custom {
            details::origin_fields(ui, &mut self.geo);
        } else {
            ui.small("첫 도로의 시작점과 진행 방향 사용");
        }
        ui.horizontal_wrapped(|ui| self.history(ui, map, follow));
        if !self.draft.is_empty() && !self.open {
            ui.colored_label(BLUE, "편집창에서 도로를 완성하거나 그리기를 취소하세요.");
        }
        if !self.error.is_empty() {
            ui.colored_label(BAD, &self.error);
        }
        if self.open
            && let Some(m) = map.as_ref()
        {
            if self.selection.at(m).is_none() {
                self.select(Item::None)
            }
            let mut open = true;
            let area = ui.ctx().screen_rect().size();
            Window::new("지도와 장애물 편집")
                .id(Id::new("map_editor_window"))
                .open(&mut open)
                .collapsible(false)
                .default_size(vec2((area.x * 0.8).min(1180.), (area.y * 0.78).min(800.)))
                .min_size(vec2(560., 330.))
                .show(ui.ctx(), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        self.history(ui, map, follow);
                        self.toolbar(ui);
                    });
                    if let Some(m) = map.as_ref() {
                        ui.separator();
                        if !self.error.is_empty() {
                            ui.colored_label(BAD, &self.error);
                        }
                        let size = ui.available_size();
                        ui.horizontal_top(|ui| {
                            let space = ui.spacing().item_spacing.x;
                            let side = (size.x * 0.30).clamp(218., 274.);
                            self.canvas(
                                ui,
                                m,
                                follow.as_ref(),
                                vec2((size.x - side - space).max(200.), size.y.max(180.)),
                            );
                            ui.allocate_ui_with_layout(
                                vec2(side, size.y),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ScrollArea::vertical()
                                        .id_salt("map_props")
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            self.details(ui, m, follow.as_ref());
                                        });
                                },
                            );
                        });
                    }
                });
            if !open {
                self.hide_editor()
            }
        }
        if let Some(edit) = self.edit.take() {
            if let Err(e) = self.commit(map, follow, edit) {
                self.error = e
            }
            ui.ctx().request_repaint();
        }
        if self.group.is_none()
            && !ui.input(|i| i.pointer.primary_down())
            && !ui.ctx().wants_keyboard_input()
        {
            self.last_group = None;
        }
        if map.is_none() {
            self.hide_editor()
        }
        action
    }
}

fn summary(ui: &mut Ui, m: &Map) {
    if let Some(o) = m.origin {
        ui.small(format!(
            "위도 {:.7}°  경도 {:.7}°\n진북 기준 {:.2}°",
            o.lat_deg, o.lon_deg, o.heading_deg
        ));
    }
    if let Some(s) = &m.osm {
        ui.small("© OpenStreetMap contributors (ODbL)");
        ui.collapsing("가져오기 내역",|ui|{
            ui.label(format!("전체 way {}개\n도로 유형 외 {}개\n좌표 누락 {}개\n길이 부족 {}개\n폭 추정 {}개\n차로 수 추정 {}개",s.ways_seen,s.skipped_non_road,s.skipped_incomplete,s.skipped_degenerate,s.inferred_width,s.inferred_lanes));
            ui.small(&s.attribution);
        });
    }
}

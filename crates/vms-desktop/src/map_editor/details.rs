use super::*;

fn kind_name(k: ObstacleKind) -> &'static str {
    match k {
        ObstacleKind::Box => "상자",
        ObstacleKind::Car => "정차 차량",
        ObstacleKind::Barrier => "방호벽",
        ObstacleKind::Cone => "안전 콘",
        ObstacleKind::Pedestrian => "보행자",
    }
}

fn kinds(ui: &mut Ui, k: &mut ObstacleKind) {
    ComboBox::from_id_salt("category")
        .selected_text(kind_name(*k))
        .width(106.)
        .show_ui(ui, |ui| {
            for v in ObstacleKind::ALL {
                ui.selectable_value(k, v, kind_name(v));
            }
        });
}

fn field(
    ui: &mut Ui,
    label: &str,
    v: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    digits: usize,
    speed: f64,
) -> Response {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(
            DragValue::new(v)
                .range(range)
                .speed(speed)
                .fixed_decimals(digits)
                .update_while_editing(false),
        )
    })
    .inner
}

pub(super) fn origin_fields(ui: &mut Ui, values: &mut [f64; 3]) {
    field(ui, "위도 °", &mut values[0], -90.0..=90., 7, 0.000001);
    field(ui, "경도 °", &mut values[1], -180.0..=180., 7, 0.000001);
    field(ui, "방향 °", &mut values[2], -360.0..=360., 2, 0.5);
    ui.small("진북 0°   동쪽 90°");
}

fn road_label(r: &Road) -> String {
    if r.name.is_empty() {
        return r.id.clone();
    }
    format!(
        "{}  ({})",
        r.name.chars().take(15).collect::<String>(),
        r.id
    )
}

impl Editor {
    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        if self.tool == Tool::Draw {
            ui.colored_label(MINT, format!("중심선 {}점", self.draft.len()));
            if ui.button("마지막 점 취소").clicked() {
                self.draft.pop();
            }
            if ui
                .add_enabled(self.draft.len() >= 2, Button::new("도로 완성"))
                .clicked()
            {
                self.edit = Some(Edit::Road(self.draft.clone()))
            }
            if ui.button("그리기 취소").clicked() {
                self.draft.clear();
                self.tool = Tool::Select;
            }
        } else {
            ui.selectable_value(&mut self.tool, Tool::Select, "선택과 이동");
            ui.selectable_value(&mut self.tool, Tool::Draw, "도로 그리기");
            ui.selectable_value(&mut self.tool, Tool::Place, "장애물 놓기");
            kinds(ui, self.kind.get_or_insert(ObstacleKind::Cone));
        }
        if ui.button("전체 보기").clicked() {
            self.view = Default::default();
        }
        if ui.button("출발점 보기").clicked() {
            self.view.focus([0., 0.]);
        }
    }

    pub(super) fn details(&mut self, ui: &mut Ui, m: &Map, follow: Option<&Route>) {
        ui.spacing_mut().combo_width = 120.;
        ui.spacing_mut().text_edit_width = 110.;
        match self.tool {
            Tool::Draw => {
                ui.label("중심선을 따라 차례로 클릭하세요. 곡선 구간은 점을 촘촘히 찍으세요.");
            }
            Tool::Place => {
                ui.label("지도에서 장애물을 놓을 곳을 클릭하세요.");
            }
            Tool::Select => {
                ui.label("도로의 점이나 장애물을 끌어 옮기세요.");
            }
        }
        ui.small("휠 확대   우클릭 드래그 이동");
        ui.small("위쪽 +x 전방   왼쪽 +y 좌측");
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(BLUE, RichText::new("선택 도로").small());
            ui.colored_label(MINT, RichText::new("출발과 추종").small());
            ui.colored_label(BAD, RichText::new("장애물").small());
        });
        ui.separator();
        if self.tool != Tool::Select {
            if self.tool == Tool::Draw {
                ui.label("수치로 점 추가 (m)");
                let mut p = self.view.entry;
                field(ui, "x", &mut p[0], -20_000.0..=20_000., 3, 0.1);
                field(ui, "y", &mut p[1], -20_000.0..=20_000., 3, 0.1);
                self.view.entry = p;
                if ui.button("점 추가").clicked() {
                    self.push_point(p);
                }
            }
            summary(ui, m);
            return;
        }
        self.list(ui, m);
        ui.separator();
        if let Some(route) = follow {
            ui.colored_label(
                MINT,
                format!(
                    "따라가기  {} {}",
                    route.road_id,
                    if route.reverse {
                        "역방향"
                    } else {
                        "정방향"
                    }
                ),
            );
            if ui.button("따라가기 해제").clicked() {
                self.edit = Some(Edit::Stop);
            }
            ui.small("해당 중심선 또는 기준점을 바꾸면 따라가기가 해제됩니다.");
        }
        match self.selection {
            Item::Point(i, j) => {
                ui.push_id(("road", i, j), |ui| self.road(ui, &m.roads[i], i, j))
                    .inner
            }
            Item::Object(i) => {
                ui.push_id(("obs", i), |ui| self.object(ui, &m.obstacles[i], i))
                    .inner
            }
            Item::None => {
                ui.colored_label(SOFT, "도로 또는 장애물을 선택하세요.");
            }
        }
        if let Some(mut p) = self.selection.at(m) {
            ui.separator();
            ui.push_id(("position", format!("{:?}", self.selection)), |ui| {
                ui.label("위치 (m)");
                let x = field(ui, "x", &mut p[0], -20_000.0..=20_000., 3, 0.1);
                let y = field(ui, "y", &mut p[1], -20_000.0..=20_000., 3, 0.1);
                if self.edited(&[x, y]) {
                    self.edit = Some(Edit::Move(self.selection, p))
                }
                if let Some(o) = m.origin
                    && let Ok(mut geo) = o.to_geo(p)
                {
                    let a = field(ui, "위도 °", &mut geo[0], -90.0..=90., 7, 0.000001);
                    let b = field(ui, "경도 °", &mut geo[1], -180.0..=180., 7, 0.000001);
                    if self.edited(&[a, b]) {
                        match o.to_local(geo) {
                            Ok(v) => self.edit = Some(Edit::Move(self.selection, v)),
                            Err(e) => self.error = e,
                        }
                    }
                }
                if ui.button("이 위치 확대").clicked() {
                    self.view.focus(p)
                }
            });
        }
        ui.separator();
        ui.collapsing("지도 기준점 설정", |ui| {
            let mut geo = self.geo_edit.unwrap_or_else(|| {
                m.origin
                    .map_or([0.; 3], |o| [o.lat_deg, o.lon_deg, o.heading_deg])
            });
            origin_fields(ui, &mut geo);
            self.geo_edit = Some(geo);
            if m.origin.is_some() {
                ui.small("도로와 장애물의 위경도를 유지합니다. 주변 차량 경로는 그대로입니다.");
            } else {
                ui.small("현재 (0, 0)에 위경도를 부여합니다.");
            }
            if ui.button("기준점 적용").clicked() {
                self.edit = Some(Edit::Origin(origin(geo)))
            }
        });
        summary(ui, m);
    }

    fn edited(&mut self, fields: &[Response]) -> bool {
        let changed = fields.iter().find(|r| r.changed());
        if let Some(r) = changed {
            self.group = Some(r.id)
        }
        changed.is_some()
    }

    fn list(&mut self, ui: &mut Ui, m: &Map) {
        if !m.roads.is_empty() {
            let name = match self.selection {
                Item::Point(i, _) => road_label(&m.roads[i]),
                _ => format!("도로 {}개", m.roads.len()),
            };
            ComboBox::from_id_salt("roads")
                .selected_text(name)
                .width(ui.available_width() - 8.)
                .truncate()
                .show_ui(ui, |ui| {
                    let h = ui.spacing().interact_size.y;
                    ScrollArea::vertical().max_height(190.).show_rows(
                        ui,
                        h,
                        m.roads.len(),
                        |ui, rows| {
                            for i in rows {
                                if ui
                                    .selectable_label(
                                        matches!(self.selection,Item::Point(k,_) if k==i),
                                        road_label(&m.roads[i]),
                                    )
                                    .clicked()
                                {
                                    self.select(Item::Point(i, 0));
                                    self.view.focus(m.roads[i].centerline[0]);
                                }
                            }
                        },
                    );
                });
        }
        if !m.obstacles.is_empty() {
            ComboBox::from_id_salt("objects")
                .selected_text(format!("장애물 {}개", m.obstacles.len()))
                .width(ui.available_width() - 8.)
                .show_ui(ui, |ui| {
                    for (i, o) in m.obstacles.iter().enumerate() {
                        if ui
                            .selectable_label(
                                self.selection == Item::Object(i),
                                format!("{}  {}", kind_name(o.kind), o.id),
                            )
                            .clicked()
                        {
                            self.select(Item::Object(i));
                            self.view.focus(o.position_m);
                        }
                    }
                });
        }
    }

    fn road(&mut self, ui: &mut Ui, r: &Road, i: usize, j: usize) {
        let mut name = r.name.clone();
        let mut width = r.width_m;
        let mut lanes = r.lanes;
        let mut one = r.one_way;
        let text = ui.add(
            TextEdit::singleline(&mut name)
                .hint_text("도로 이름")
                .char_limit(512)
                .desired_width(ui.available_width() - 12.),
        );
        let a = field(ui, "전체 폭 m", &mut width, 1.0..=100., 2, 0.05);
        let b = ui
            .horizontal(|ui| {
                ui.label("전체 차로 수");
                ui.add(DragValue::new(&mut lanes).range(1..=16))
            })
            .inner;
        let c = ui.checkbox(&mut one, "일방통행");
        if self.edited(&[text, a, b, c]) {
            self.edit = Some(Edit::Shape(i, name, width, lanes, one))
        }
        ui.separator();
        let count = r.centerline.len();
        let mut idx = j + 1;
        ui.horizontal(|ui| {
            ui.label("중심점");
            if ui.add(DragValue::new(&mut idx).range(1..=count)).changed() {
                self.select(Item::Point(i, idx - 1));
                self.view.focus(r.centerline[idx - 1]);
            }
            ui.label(format!("/ {count}"));
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("점 추가")
                .on_hover_text("다음 점과의 중간에 삽입합니다. 끝에서는 마지막 구간을 연장합니다.")
                .clicked()
            {
                let p = r.centerline[j];
                let q = r
                    .centerline
                    .get(j + 1)
                    .copied()
                    .unwrap_or_else(|| r.centerline[j - 1]);
                let f = if j + 1 == count { -1. } else { 0.5 };
                self.edit = Some(Edit::Insert(
                    i,
                    j + 1,
                    [p[0] + f * (q[0] - p[0]), p[1] + f * (q[1] - p[1])],
                ));
            }
            if ui.add_enabled(count > 2, Button::new("점 삭제")).clicked() {
                self.edit = Some(Edit::Remove(Item::Point(i, j)))
            }
            if ui.button("도로 삭제").clicked() {
                self.edit = Some(Edit::DeleteRoad(i))
            }
        });
        ui.collapsing("끝에 직선 또는 원호 추가", |ui| {
            let [dim, angle] = self.extension.get_or_insert([30., 90.]);
            field(ui, "회전각 °", angle, -360.0..=360., 1, 1.);
            field(
                ui,
                if *angle == 0. { "길이 m" } else { "반경 m" },
                dim,
                0.1..=10_000.,
                2,
                0.5,
            );
            ui.small("0° 직진, 양수 좌회전, 음수 우회전");
            if ui.button("끝점에서 연장").clicked() {
                self.edit = Some(Edit::Extend(i, *dim, *angle));
            }
        });
        ui.checkbox(&mut self.reverse, "역방향");
        if ui.button("이 점에서 출발").clicked() {
            self.edit = Some(Edit::Align(i, j, self.reverse, false))
        }
        if ui
            .add_enabled(!r.one_way || !self.reverse, Button::new("이 도로 따라가기"))
            .clicked()
        {
            self.edit = Some(Edit::Align(
                i,
                if self.reverse { count - 1 } else { 0 },
                self.reverse,
                true,
            ))
        }
        ui.small(
            "따라가기는 진행 방향 첫 점에서 출발합니다. 도로와 장애물 전체가 함께 이동합니다.",
        );
    }

    fn object(&mut self, ui: &mut Ui, o: &Obstacle, i: usize) {
        ui.label(&o.id);
        let mut k = o.kind;
        kinds(ui, &mut k);
        let mut size = if k == o.kind { o.size_m } else { k.size_m() };
        let mut yaw = o.yaw_deg;
        let a = field(ui, "방향 °", &mut yaw, -360.0..=360., 1, 0.5);
        let b = field(ui, "길이 m", &mut size[0], 0.05..=100., 2, 0.05);
        let c = field(ui, "폭 m", &mut size[1], 0.05..=100., 2, 0.05);
        let d = field(ui, "높이 m", &mut size[2], 0.05..=100., 2, 0.05);
        if self.edited(&[a, b, c, d]) || k != o.kind {
            self.edit = Some(Edit::Resize(i, k, size, yaw))
        }
        ui.small("방향은 전방 0°, 왼쪽 90°입니다. 종류를 바꾸면 기본 치수가 적용됩니다.");
        if ui.button("장애물 삭제").clicked() {
            self.edit = Some(Edit::Remove(Item::Object(i)))
        }
    }
}

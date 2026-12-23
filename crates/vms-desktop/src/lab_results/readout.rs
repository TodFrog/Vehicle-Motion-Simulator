//! Recorded values at the current tick, and the counts of the whole run.
use super::*;
use vms_lab::experiment::MAX_TARGETS_SHOWN;
use vms_vehicle::State;

pub struct Now<'a> {
    pub run: &'a Run,
    pub trace: &'a ExperimentTrace,
    pub frame: &'a Frame,
    pub state: &'a State,
    pub target: Option<usize>,
    pub sensor: Option<usize>,
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(3.);
    ui.label(RichText::new(text).font(bold(12.5)).color(MINT));
}
fn note(ui: &mut Ui, text: &str, color: Color32) {
    ui.add(Label::new(RichText::new(text).font(font(11.5)).color(color)).wrap());
}
fn row(ui: &mut Ui, name: &str, value: impl Into<String>, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 17.), Sense::hover());
    let p = ui.painter();
    label(
        p,
        r.left_center(),
        Align2::LEFT_CENTER,
        name,
        font(12.),
        SOFT,
    );
    let at = r.right_center();
    label(p, at, Align2::RIGHT_CENTER, value.into(), bold(12.), color);
}
fn ms(us: u64) -> String {
    let ms = us as f64 / 1000.;
    if us.is_multiple_of(1000) {
        format!("{ms:.0} ms")
    } else {
        format!("{ms:.2} ms")
    }
}

/// Things to know before trusting the result.
pub fn cautions(run: &Run, trace: &ExperimentTrace) -> Vec<String> {
    let (stats, lab) = (&trace.stats, &trace.setup.lab);
    let mut out = Vec::new();
    if stats.overlap_ticks > 0 {
        out.push("차체가 다른 차량 또는 장애물과 겹쳤습니다. 충돌 반력이 없어 이후 움직임은 실제와 다릅니다.".into());
    }
    if let Some(time) = stats.first_road_departure_us {
        out.push(format!(
            "{:.3}초에 차량 무게중심이 도로 폭을 벗어났습니다.",
            time as f64 / 1e6
        ));
    }
    if stats.applications == 0 {
        out.push("시험이 끝날 때까지 도착한 제어 명령이 없습니다.".into());
    }
    if stats.deadline_misses > 0 {
        out.push(format!(
            "ECU 계산 {}회 중 {}회가 설정한 마감 시간을 넘었습니다.",
            stats.computations, stats.deadline_misses
        ));
    }
    if !lab.world.sensors.is_empty() && stats.deliveries == 0 {
        out.push("시험이 끝날 때까지 도착한 센서 결과가 없습니다.".into());
    }
    if run.refinement_limited {
        out.push("계산 간격을 더 나누지 못한 구간이 있습니다. 더 짧은 간격으로 확인하세요.".into());
    }
    let traffic = lab.target_count();
    if traffic > MAX_TARGETS_SHOWN && traffic == lab.world.traffic.len() {
        out.push(format!("차량 {traffic}대 중 앞의 {MAX_TARGETS_SHOWN}대만 시간별로 기록합니다. 전체 통계에는 모두 들어 있습니다."));
    } else if traffic > MAX_TARGETS_SHOWN {
        out.push(format!(
            "대상 {traffic}개 중 앞의 {MAX_TARGETS_SHOWN}개만 시간별로 기록합니다. 전체 통계에는 모두 들어 있습니다."
        ));
    }
    out
}

impl Now<'_> {
    /// Returns the vehicle that the user wants to see.
    pub fn show(&self, ui: &mut Ui, r: Rect) -> Option<usize> {
        let mut picked = None;
        ui.painter().rect_filled(r, 5., PANEL);
        outline(ui.painter(), r, BORDER);
        let inner = r.shrink2(vec2(10., 5.));
        let mut child = ui.new_child(UiBuilder::new().id_salt("numbers").max_rect(inner));
        child.set_clip_rect(inner.intersect(ui.clip_rect()));
        child.spacing_mut().item_spacing.y = 2.;
        ScrollArea::vertical()
            .id_salt("numbers")
            .auto_shrink([false; 2])
            .show(&mut child, |ui| {
                ui.set_width(inner.width() - 8.);
                self.car(ui);
                picked = self.target(ui);
                self.sensor(ui);
                self.acc(ui);
                self.commands(ui);
                self.totals(ui);
            });
        picked
    }

    fn car(&self, ui: &mut Ui) {
        let time = self.frame.time_us as f64 * 1e-6;
        row(ui, "현재 시각", format!("{time:.3}초"), MINT);
        let speed = self.state[idx::VX].hypot(self.state[idx::VY]);
        if speed < 0.1 {
            row(ui, "내 차 속도", "정지", WHITE);
        } else {
            row(ui, "내 차 속도", format!("{:.1} km/h", speed * 3.6), WHITE);
        }
        if let Some(t) = self.frame.tracking {
            row(ui, "경로 진행 거리", format!("{:.2} m", t.station_m), WHITE);
            row(
                ui,
                "중심선 편차",
                if t.past_end {
                    "경로 종료".into()
                } else if t.offset_m.abs() < 5e-4 {
                    "0.000 m".into()
                } else {
                    format!(
                        "{} {:.3} m",
                        if t.offset_m.is_sign_negative() {
                            "오른쪽"
                        } else {
                            "왼쪽"
                        },
                        t.offset_m.abs()
                    )
                },
                if t.outside { BAD } else { WHITE },
            );
            if t.past_end {
                note(ui, "주행 경로 끝을 지났습니다.", BLUE);
            }
        }
        if let Some(time) = self.trace.stats.first_obstacle_overlap_us
            && let Some(id) = &self.trace.stats.first_obstacle_id
        {
            note(
                ui,
                &format!("첫 장애물 겹침   {}   {:.3}초", id, time as f64 * 1e-6),
                BAD,
            );
        }
        for text in cautions(self.run, self.trace) {
            note(ui, &text, BAD);
        }
    }

    fn target(&self, ui: &mut Ui) -> Option<usize> {
        let lab = &self.trace.setup.lab;
        let kind = |i| {
            if i < lab.world.traffic.len() {
                "차량"
            } else {
                "장애물"
            }
        };
        if lab.target_count() == 0 && lab.follow_route.is_some() {
            return None;
        }
        heading(ui, "차량과 장애물");
        if lab.target_count() == 0 {
            note(ui, "주변 차량이 없어 간격과 접근 속도가 없습니다.", DIM);
            return None;
        }
        let recorded = self.frame.targets.len();
        let mut picked = None;
        if recorded > 1 {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
            let w = (r.width() + 4.) / recorded as f32;
            for i in 0..recorded {
                let a = rect(r.left() + i as f32 * w, r.top(), w - 4., r.height());
                let on = self.target == Some(i);
                let response = click(ui, ("vehicle", i), a);
                let name = format!(
                    "{}번 {} {}",
                    i + 1,
                    kind(i),
                    lab.target_name(i).unwrap_or_default()
                );
                response.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), on, &name)
                });
                let p = ui.painter();
                p.rect_filled(a, 4., if on { ACTIVE } else { RAISED });
                if on || response.hovered() || response.has_focus() {
                    outline(p, a, MINT);
                }
                label(
                    p,
                    a.center(),
                    Align2::CENTER_CENTER,
                    format!("{}번", i + 1),
                    bold(12.),
                    if on { MINT } else { SOFT },
                );
                if response.on_hover_text(name).clicked() {
                    picked = Some(i);
                }
            }
        }
        let Some(i) = self.target else {
            note(ui, "기록된 시간 동안 나타난 차량이 없습니다.", DIM);
            return picked;
        };
        note(
            ui,
            &format!("{}   {}", kind(i), lab.target_name(i).unwrap_or_default()),
            SOFT,
        );
        let Some(t) = &self.frame.targets[i] else {
            note(ui, "이 시각에는 이 대상이 없습니다.", DIM);
            return picked;
        };
        let place = if t.overlap {
            "겹침"
        } else if t.in_path {
            "내 경로 앞"
        } else if t.gap_m == 0. {
            "옆"
        } else if t.ahead {
            "앞, 경로 밖"
        } else {
            "뒤"
        };
        row(ui, "위치", place, if t.overlap { BAD } else { WHITE });
        row(ui, "실제 간격", format!("{:.2} m", t.gap_m), WHITE);
        row(
            ui,
            "접근 속도",
            format!("{:+.1} km/h", closing(t) * 3.6),
            WHITE,
        );
        let ttc = t
            .ttc_s
            .map_or_else(|| "접근 안 함".into(), |v| format!("{v:.2}초"));
        row(ui, "충돌 예상 시간", ttc, WHITE);
        picked
    }

    fn sensor(&self, ui: &mut Ui) {
        heading(ui, "센서");
        let sensors = &self.trace.setup.lab.world.sensors;
        let Some(i) = self.sensor else {
            note(ui, "센서가 없어 측정값이 없습니다.", DIM);
            return;
        };
        let (setting, out) = (&sensors[i], &self.frame.sensors[i]);
        note(
            ui,
            &format!(
                "{}번 {}: {}",
                i + 1,
                names::sensor(setting.kind),
                setting.id
            ),
            SOFT,
        );
        row(ui, "설정 지연", ms(setting.delay_us.into()), WHITE);
        let Some(captured) = out.captured_us else {
            note(ui, "첫 측정 결과가 아직 도착하지 않았습니다.", DIM);
            return;
        };
        row(
            ui,
            "측정 후 지난 시간",
            ms(self.frame.time_us.saturating_sub(captured)),
            WHITE,
        );
        row(
            ui,
            "감지한 물체",
            format!("{}개", out.detections.len()),
            WHITE,
        );
        if let Some(target) = self.target {
            match measured(self.frame, i, target) {
                Some(v) => {
                    row(ui, "센서에서 잰 거리", format!("{v:.2} m"), BLUE);
                    note(
                        ui,
                        "센서에서 보이는 가장 가까운 점까지의 거리이며 범퍼 간격과 기준이 다릅니다.",
                        DIM,
                    );
                }
                None => note(ui, "마지막 결과에 이 대상이 없습니다.", DIM),
            }
        }
    }

    fn acc(&self, ui: &mut Ui) {
        heading(ui, "ACC");
        let Some(acc) = &self.frame.acc else {
            note(ui, "ACC를 쓰지 않았습니다.", DIM);
            return;
        };
        row(
            ui,
            "요구 가속도",
            format!("{:+.2} m/s²", acc.accel_mps2),
            WHITE,
        );
        match acc.gap_m {
            Some(gap) => {
                row(ui, "추정 범퍼 간격", format!("{gap:.2} m"), BLUE);
                if let Some(age) = acc.age_us {
                    row(ui, "추정에 쓴 측정", format!("{} 전", ms(age)), WHITE);
                }
            }
            None => note(ui, "따라갈 앞차가 없어 목표 속도에 맞춥니다.", DIM),
        }
    }

    fn commands(&self, ui: &mut Ui) {
        let lab = &self.trace.setup.lab;
        if let Some(driver) = &lab.driver
            && let Some(s) = data::pedals(&driver.samples, self.frame.time_us)
        {
            heading(ui, "운전자 입력");
            let side = match s.steering {
                v if v > 0. => " 왼쪽",
                v if v < 0. => " 오른쪽",
                _ => "",
            };
            let steering = format!("{:.0}%{side}", s.steering.abs() * 100.);
            row(ui, "핸들", steering, WHITE);
            row(ui, "가속 페달", format!("{:.0}%", s.throttle * 100.), WHITE);
            row(
                ui,
                "브레이크 페달",
                format!("{:.0}%", s.brake * 100.),
                WHITE,
            );
        }
        heading(ui, "적용된 명령");
        let Some(from) = self.frame.applied_from_us else {
            note(ui, "첫 명령이 아직 도착하지 않았습니다.", DIM);
            return;
        };
        let c = &self.frame.commands;
        let steer = format!("{:+.2}°", c.steer_rad[0].to_degrees());
        row(ui, "왼쪽 앞 조향", steer, WHITE);
        let sum = |v: &[f64; 4]| format!("{:.0} N·m", v.iter().sum::<f64>());
        row(ui, "구동 합계", sum(&c.drive_nm), WHITE);
        row(ui, "제동 합계", sum(&c.brake_nm), WHITE);
        if lab.ecu.is_some() {
            let age = self.frame.time_us.saturating_sub(from);
            row(ui, "명령 계산 시점", format!("{} 전", ms(age)), WHITE);
        }
    }

    fn totals(&self, ui: &mut Ui) {
        let (stats, lab) = (&self.trace.stats, &self.trace.setup.lab);
        if !lab.world.sensors.is_empty() {
            heading(ui, "시험 전체 센서");
            row(ui, "도착한 결과", format!("{}회", stats.deliveries), WHITE);
            row(ui, "감지 합계", format!("{}건", stats.detections), WHITE);
        }
        heading(ui, "시험 전체 ECU");
        if let Some(ecu) = lab.ecu {
            row(ui, "설정 주기", ms(ecu.period_us.into()), WHITE);
            row(ui, "설정 지연", ms(ecu.delay_us.into()), WHITE);
            row(ui, "명령 계산", format!("{}회", stats.computations), WHITE);
            row(ui, "명령 적용", format!("{}회", stats.applications), WHITE);
            let missed = stats.deadline_misses;
            row(
                ui,
                "마감 초과",
                format!("{missed}회"),
                if missed > 0 { BAD } else { WHITE },
            );
            note(
                ui,
                "시뮬레이션 안의 시각으로 센 값입니다. 실제 장치의 실시간 동작을 보장하지 않습니다.",
                DIM,
            );
        } else {
            note(ui, "ECU를 쓰지 않아 명령에 주기와 지연이 없습니다.", DIM);
        }
        let host = format!("{:.2}초", self.trace.timing.elapsed_s);
        row(ui, "이 PC의 계산 시간", host, SOFT);
    }
}

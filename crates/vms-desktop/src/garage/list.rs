//! The saved vehicles of one kind, and above them the recommended one.
use super::{card::*, *};

const RECOMMENDED_TRIM: &str = "롱레인지 2WD 19인치, 84 kWh, 후륜, 공차 2,015 kg";
const RECOMMENDED_BASIS: &str = "공개 제원으로 만든 근사 모델, 보관 대수에 포함되지 않음";

impl Garage {
    fn tabs(&self, ui: &mut Ui, act: &mut Option<Act>) {
        let r = ui.allocate_space(vec2(ui.available_width(), 42.)).1;
        let n = VehicleKind::ALL.len() as f32;
        let w = (r.width() - 6. * (n - 1.)) / n;
        for (i, kind) in VehicleKind::ALL.into_iter().enumerate() {
            let r = rect(r.left() + i as f32 * (w + 6.), r.top(), w, r.height());
            let (on, count) = (kind == self.kind, count(&self.items, kind));
            let response = click(ui, ("garage-kind", kind.id()), r);
            response.widget_info(|| {
                let text = format!("{} {count}/{MOST}대", names::body(kind));
                WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), on, text)
            });
            let lit = on || response.hovered() || response.has_focus();
            let p = ui.painter();
            p.rect_filled(r, 5., if on { ACTIVE } else { RAISED });
            outline(p, r, if lit { MINT } else { BORDER });
            let (x, middle) = (r.center().x, Align2::CENTER_CENTER);
            let color = if on { MINT } else { WHITE };
            label(
                p,
                pos2(x, r.top() + 14.),
                middle,
                names::body(kind),
                bold(13.),
                color,
            );
            let color = if count >= MOST { BAD } else { SOFT };
            let text = format!("{count}/{MOST}");
            label(p, pos2(x, r.top() + 30.), middle, text, font(12.), color);
            if response.clicked() && !on {
                *act = Some(Act::Kind(kind));
            }
        }
    }

    fn recommendation(&self, ui: &mut Ui, act: &mut Option<Act>) {
        let name = drawn_name(&self.recommended);
        let r = ui.allocate_space(vec2(ui.available_width(), 74.)).1;
        // A test that was made on the command line has this car without a name.
        let label = self.label.as_deref().unwrap_or(name);
        let used = in_use(name, &self.recommended, Some(label), &self.current);
        ui.painter().rect_filled(r, 6., RAISED);
        outline(ui.painter(), r, if used { MINT } else { BORDER });
        let art = rect(r.left() + 7., r.top() + 7., 120., 60.);
        picture(ui, art, None, &self.recommended);
        let wide = 116.;
        let at = rect(r.right() - wide - 12., r.center().y - 16., wide, 32.);
        let title = if used { "사용 중" } else { "이 차 사용" };
        if button(ui, "garage-recommended", at, title, !used, !used).clicked() {
            *act = Some(Act::UseRecommended);
        }
        let x = art.right() + 12.;
        let wide = at.left() - 10. - x;
        let kind = names::body(self.recommended.vehicle_kind());
        let title = format!("추천 {kind}: {name}");
        let color = if used { MINT } else { WHITE };
        short(ui, pos2(x, r.top() + 8.), wide, &title, bold(15.), color);
        let y = r.top() + 31.;
        short(ui, pos2(x, y), wide, RECOMMENDED_TRIM, font(12.), SOFT);
        short(
            ui,
            pos2(x, y + 18.),
            wide,
            RECOMMENDED_BASIS,
            font(12.),
            SOFT,
        );
        ui.interact(
            Rect::from_min_max(r.min, pos2(at.left() - 6., r.bottom())),
            ui.id().with("garage-recommended-about"),
            Sense::hover(),
        )
        .on_hover_text(format!(
            "{name}\n{RECOMMENDED_TRIM}\n{}\n제조사 공식 모델이 아니며, 공개되지 않은 값은 추정했습니다. 그림과 3D는 제원에 맞춘 자체 외형이며 실제 디자인이 아닙니다.",
            size_text(&self.recommended)
        ));
    }

    pub(super) fn list(&mut self, ui: &mut Ui, act: &mut Option<Act>) {
        ui.colored_label(
            SOFT,
            "저장한 차는 이 PC에만 있고 어디로도 보내지 않습니다. 차를 바꿔도 노면 마찰은 지금 시험 조건을 유지합니다.",
        );
        self.recommendation(ui, act);
        self.tabs(ui, act);
        let (saving, current, removing) = (self.root.is_some(), self.current, self.removing);
        let (kind, own) = (self.kind, current.vehicle_kind());
        let (shown, places) = (count(&self.items, kind), count(&self.items, own));
        let notes = [
            self.unread.is_some(),
            self.unreadable > 0,
            self.error.is_some(),
        ];
        let below = 62. + 26. * notes.iter().filter(|&&note| note).count() as f32;
        let high = Self::room(ui, below).min(2. * card::HIGH + 6.);
        let mut outdated = false;
        if shown == 0 {
            let r = ui.allocate_space(vec2(ui.available_width(), high)).1;
            outline(ui.painter(), r, BORDER);
            let text = if self.unread.is_some() {
                "저장한 차를 확인하지 못했습니다.".to_owned()
            } else if saving {
                format!("{} 보관함이 비어 있습니다.", names::body(kind))
            } else {
                "이번 실행에서는 저장할 수 없습니다.".to_owned()
            };
            let hint = if saving && places >= MOST {
                format!(
                    "현재 차량이 들어갈 {} 보관함은 가득 찼습니다.",
                    names::body(own)
                )
            } else if saving {
                format!("현재 차량은 {} 보관함에 저장됩니다.", names::body(own))
            } else {
                "현재 차량에 이름만 붙여 쓸 수 있습니다.".to_owned()
            };
            let (p, c) = (ui.painter(), r.center());
            let middle = Align2::CENTER_CENTER;
            label(p, c - vec2(0., 12.), middle, text, bold(15.), WHITE);
            label(p, c + vec2(0., 12.), middle, hint, font(13.), SOFT);
        } else {
            // Nothing is tried in every frame while the folder cannot be read.
            let root = self.root.as_deref().filter(|_| self.unread.is_none());
            let label_now = self.label.as_deref();
            let mut cars: Vec<_> = self
                .items
                .iter_mut()
                .flatten()
                .enumerate()
                .filter(|(_, item)| item.kind() == kind)
                .collect();
            // A new place in the list for every kind, so each starts at its top.
            ScrollArea::vertical()
                .id_salt(("garage-list", kind.id()))
                .auto_shrink([false, false])
                .max_height(high)
                .show(ui, |ui| {
                    let wide = ui.available_width();
                    let n = ((wide + 12.) / 237.).floor().clamp(1., 3.);
                    let w = ((wide - 12. * (n - 1.)) / n).floor();
                    let mut read = false;
                    for row in cars.chunks_mut(n as usize) {
                        let r = ui.allocate_space(vec2(wide, card::HIGH)).1;
                        let visible = ui.is_rect_visible(r);
                        for (i, (k, item)) in row.iter_mut().enumerate() {
                            // One photo in a frame keeps scrolling smooth.
                            if let Some(root) = root
                                && visible
                                && matches!(item.photo, Photo::Waiting)
                            {
                                if !read {
                                    outdated = !item.load(ui.ctx(), root);
                                    read = true;
                                }
                                ui.ctx().request_repaint();
                            }
                            let r = rect(r.left() + i as f32 * (w + 12.), r.top(), w, card::HIGH);
                            let used = item.used(label_now, &current);
                            card(ui, r, *k, item, used, removing == Some(*k), act);
                        }
                    }
                });
        }
        // A choice refers to a place in the list, so the list may not change before it is carried out.
        if outdated && act.is_none() {
            self.reload();
        }
        if let Some(reason) = &self.unread {
            ui.horizontal_wrapped(|ui| {
                if ui.button("다시 읽기").clicked() {
                    *act = Some(Act::Reload);
                }
                ui.colored_label(BAD, reason);
            });
        }
        if self.unreadable > 0 {
            ui.colored_label(
                BAD,
                format!(
                    "사용할 수 없는 차량 파일 {}개는 바꾸지 않고 그대로 두었습니다.",
                    self.unreadable
                ),
            );
        }
        ui.add_space(4.);
        let r = ui.allocate_space(vec2(ui.available_width(), 34.)).1;
        let title = if saving {
            format!("현재 차량 저장 ({})", names::body(own))
        } else {
            "현재 차량에 이름 붙이기".to_owned()
        };
        let add = rect(r.right() - 220., r.top(), 220., 34.);
        if button(ui, "garage-new", add, &title, true, true).clicked() {
            *act = Some(Act::New);
        }
        let all = self.items.as_ref().map_or(0, Vec::len);
        let text = if saving && places >= MOST {
            format!(
                "{} 보관함이 가득 찼습니다. 한 대를 지워 주세요.",
                names::body(own)
            )
        } else {
            format!(
                "{} {shown}/{MOST}대, 전체 {all}/{}대",
                names::body(kind),
                MOST * VehicleKind::ALL.len()
            )
        };
        let at = pos2(r.left(), r.center().y - 9.);
        short(ui, at, add.left() - 10. - r.left(), &text, font(13.), SOFT);
    }
}

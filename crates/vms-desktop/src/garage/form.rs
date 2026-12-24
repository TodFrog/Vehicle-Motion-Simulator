//! The form for a new vehicle or for changing a saved one.
use super::{card::*, *};

impl Garage {
    pub(super) fn form(&mut self, ui: &mut Ui, act: &mut Option<Act>) {
        let saving = self.root.is_some();
        let Page::Form(form) = &mut self.page else {
            return;
        };
        let editing = form.id.is_some();
        let stored = form.vehicle.kind();
        let kind = if form.renew || !editing {
            self.current.vehicle_kind()
        } else {
            stored
        };
        let places = count(&self.items, kind);
        ui.add_space(6.);
        let high = Self::room(ui, if self.error.is_some() { 82. } else { 56. });
        let body = ScrollArea::vertical()
            .auto_shrink([false, true])
            .max_height(high);
        body.show(ui, |ui| ui.horizontal_top(|ui| {
            let left = 330_f32.min(0.42 * ui.available_width());
            ui.vertical(|ui| {
                ui.set_width(left);
                let r = ui.allocate_space(vec2(left, 0.5 * left)).1;
                picture(ui, r, form.texture.as_ref().map(TextureHandle::id), &form.vehicle.params);
                let r = ui.allocate_space(vec2(left, 30.)).1;
                let half = 0.5 * (left - 8.);
                let pick = rect(r.left(), r.top(), half, 30.);
                if button(ui, "garage-photo", pick, "PNG 사진 선택", false, saving).clicked() {
                    *act = Some(Act::PickPhoto);
                }
                let clear = rect(r.right() - half, r.top(), half, 30.);
                let has = form.vehicle.photo.is_some();
                if button(ui, "garage-no-photo", clear, "사진 빼기", false, has).clicked() {
                    *act = Some(Act::ClearPhoto);
                }
                ui.label(
                    RichText::new("내가 사용할 권한이 있는 사진만 고르세요. 작은 미리보기만 저장하고 촬영 정보는 지웁니다. 3D 화면에는 기본 차종이 나옵니다.")
                        .color(SOFT)
                        .size(12.),
                );
            });
            ui.add_space(14.);
            ui.vertical(|ui| {
                let wide = ui.available_width();
                let title = ui.strong("차 이름");
                ui.add(
                    TextEdit::singleline(&mut form.vehicle.name)
                        .char_limit(NAME_LIMIT)
                        .hint_text(RichText::new("예: 내 시험차").color(DIM))
                        .desired_width(wide - 20.),
                )
                .labelled_by(title.id);
                ui.add_space(4.);
                ui.strong("제원 자료 구분");
                ComboBox::from_id_salt("garage-source")
                    .width(180.)
                    .selected_text(form.vehicle.source.title())
                    .show_ui(ui, |ui| {
                        for s in Source::ALL {
                            ui.selectable_value(&mut form.vehicle.source, s, s.title());
                        }
                    });
                ui.add_space(4.);
                let title = ui.strong("근거 메모 (선택)");
                ui.add(
                    TextEdit::multiline(&mut form.vehicle.note)
                        .char_limit(NOTE_LIMIT)
                        .hint_text(RichText::new("예: 제원표를 보고 질량과 축거만 입력").color(DIM))
                        .desired_rows(3)
                        .desired_width(wide - 20.),
                )
                .labelled_by(title.id);
                ui.add_space(4.);
                if editing {
                    ui.checkbox(&mut form.renew, "저장된 제원을 지금 차량 값으로 바꾸기");
                }
                let shown = if form.renew { &self.current } else { &form.vehicle.params };
                ui.colored_label(WHITE, body_text(shown));
                ui.colored_label(SOFT, size_text(shown));
                if saving {
                    let name = names::body(kind);
                    let text = if editing && kind != stored {
                        format!("저장하면 {name} 보관함({places}/{MOST}대)으로 옮깁니다.")
                    } else {
                        format!("보관 위치: {name} {places}/{MOST}대")
                    };
                    let own = editing && kind == stored;
                    let color = if places >= MOST && !own { BAD } else { SOFT };
                    ui.colored_label(color, text);
                }
            });
        }));
        ui.add_space(8.);
        let r = ui.allocate_space(vec2(ui.available_width(), 34.)).1;
        let mut right = r.right();
        let mut place = |w: f32| {
            right -= w;
            let at = rect(right, r.top(), w, 34.);
            right -= 8.;
            at
        };
        let title = if editing {
            "기존 저장값 바꾸기"
        } else {
            "저장하고 사용"
        };
        if saving && button(ui, "garage-save", place(170.), title, true, true).clicked() {
            *act = Some(Act::Save);
        }
        if !editing
            && button(
                ui,
                "garage-name",
                place(170.),
                "저장 없이 이름만 사용",
                !saving,
                true,
            )
            .clicked()
        {
            *act = Some(Act::NameOnly);
        }
        if button(ui, "garage-back", place(90.), "취소", false, true).clicked() {
            *act = Some(Act::Back);
        }
    }
}

//! The card of a saved vehicle, and the picture and texts that the other views share with it.
use super::*;

pub(super) const HIGH: f32 = 252.;

/// Name of the vehicle that is drawn for these values.
pub(super) fn drawn_name(params: &Params) -> &'static str {
    vehicle::Vehicle::for_params(params).name
}

/// The 3D body drawn for these values.
pub(super) fn body_text(params: &Params) -> String {
    if params.design.is_some_and(|d| d.variant.is_some()) {
        return format!("전용 3D 외형: {}", drawn_name(params));
    }
    let kind = names::body(params.vehicle_kind());
    if params.design.is_some() {
        format!("기본 3D 차종: {kind}")
    } else {
        format!("기본 3D 차종: {kind} (차종 정보 없음)")
    }
}

pub(super) fn size_text(params: &Params) -> String {
    format!(
        "질량 {:.0} kg, 축거 {:.2} m, 윤거 {:.2} m",
        params.sprung_mass_kg + 4. * params.unsprung_mass_kg,
        params.a_m + params.b_m,
        params.track_m
    )
}

/// Photo in its 2:1 area, or the drawing of the vehicle.
pub(super) fn picture(ui: &Ui, r: Rect, texture: Option<TextureId>, params: &Params) {
    // Most cards of a full garage are scrolled away, and the drawing is the costly part of one.
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter_at(r);
    p.rect_filled(r, 5., BG);
    match texture {
        Some(id) => {
            let all = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
            p.image(id, r, all, Color32::WHITE);
        }
        None => vehicle::Vehicle::for_params(params).paint(&p, r.shrink(8.)),
    }
}

/// One line that ends with dots when it does not fit.
pub(super) fn short(ui: &Ui, at: Pos2, wide: f32, text: &str, font: FontId, color: Color32) {
    let mut job =
        text::LayoutJob::single_section(text.replace('\n', " "), TextFormat::simple(font, color));
    job.wrap = text::TextWrapping::truncate_at_width(wide);
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(at, galley, color);
}

pub(super) fn card(
    ui: &mut Ui,
    r: Rect,
    k: usize,
    item: &Item,
    used: bool,
    removing: bool,
    act: &mut Option<Act>,
) {
    let texture = item.texture();
    let v = &item.saved.vehicle;
    ui.painter().rect_filled(r, 6., RAISED);
    outline(ui.painter(), r, if used { MINT } else { BORDER });
    let inner = r.shrink(10.);
    let high = 0.5 * inner.width();
    let high = high.min(124.);
    let photo = Rect::from_center_size(
        pos2(inner.center().x, inner.top() + 0.5 * high),
        vec2(2. * high, high),
    );
    picture(ui, photo, texture, &v.params);
    let (x, wide) = (inner.left(), inner.width());
    let y = photo.bottom() + 6.;
    let color = if used { MINT } else { WHITE };
    short(ui, pos2(x, y), wide, &v.name, bold(15.), color);
    let line = format!("{}, {}", v.source.title(), body_text(&v.params));
    short(ui, pos2(x, y + 22.), wide, &line, font(12.), SOFT);
    short(
        ui,
        pos2(x, y + 39.),
        wide,
        &size_text(&v.params),
        font(12.),
        SOFT,
    );
    let about = ui.interact(
        rect(x, inner.top(), wide, y + 56. - inner.top()),
        ui.id().with(("garage-about", k)),
        Sense::hover(),
    );
    let note = if v.note.is_empty() {
        "근거 메모 없음"
    } else {
        &v.note
    };
    let photo = match item.photo {
        Photo::Damaged => "\n저장된 사진을 읽을 수 없어 기본 그림을 표시합니다.",
        _ => "",
    };
    about.on_hover_text(format!("{}\n{note}{photo}", v.name));
    let bar = rect(x, inner.bottom() - 28., wide, 28.);
    let part = |from: f32, to: f32| {
        Rect::from_x_y_ranges(
            bar.left() + from * wide..=bar.left() + to * wide,
            bar.y_range(),
        )
    };
    // Reached by the Tab key, a button outside the visible part is scrolled to.
    let mut press = |id: &str, from: f32, to: f32, title: &str, primary: bool, enabled: bool| {
        let response = button(ui, (id, k), part(from, to), title, primary, enabled);
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
        response.clicked()
    };
    if removing {
        if press("garage-sure", 0., 0.60, "이 차 완전히 삭제", false, true) {
            *act = Some(Act::Remove(k));
        }
        if press("garage-keep", 0.63, 1., "그대로 두기", false, true) {
            *act = Some(Act::AskRemove(None));
        }
        return;
    }
    let title = if used { "사용 중" } else { "이 차 사용" };
    if press("garage-use", 0., 0.44, title, !used, !used) {
        *act = Some(Act::Use(k));
    }
    if press("garage-edit", 0.47, 0.72, "수정", false, true) {
        *act = Some(Act::Edit(k));
    }
    if press("garage-remove", 0.75, 1., "삭제", false, true) {
        *act = Some(Act::AskRemove(Some(k)));
    }
}

//! Drawing and the plain controls that everything is made of.
use super::{
    icons::{Icon, icon},
    theme::*,
};
use eframe::egui::*;

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(0.), h.max(0.)))
}

pub fn line(p: &Painter, a: Pos2, b: Pos2, c: Color32) {
    p.line_segment([a, b], Stroke::new(1_f32, c));
}

pub fn label(
    p: &Painter,
    pos: Pos2,
    align: Align2,
    text: impl ToString,
    font: FontId,
    color: Color32,
) {
    p.text(pos, align, text, font, color);
}

pub fn box_fill(p: &Painter, r: Rect, fill: Color32) {
    p.rect_filled(r, 0, fill);
}

pub fn outline(p: &Painter, r: Rect, c: Color32) {
    p.rect_stroke(r, 5., Stroke::new(1_f32, c), StrokeKind::Inside);
}

pub fn click(ui: &mut Ui, id: impl std::hash::Hash, r: Rect) -> Response {
    ui.interact(r, ui.id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}

pub fn button(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    r: Rect,
    title: &str,
    primary: bool,
    enabled: bool,
) -> Response {
    let response = if enabled {
        click(ui, id, r)
    } else {
        ui.interact(r, ui.id().with(id), Sense::hover())
    };
    let hover = response.hovered() && enabled;
    response.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Button, enabled && ui.is_enabled(), title.trim())
    });
    let (fill, fg) = if !enabled {
        (RAISED, DIM)
    } else if primary {
        (if hover { rgb(130, 247, 227) } else { MINT }, INK)
    } else {
        (
            if hover { ACTIVE } else { RAISED },
            if hover { MINT } else { WHITE },
        )
    };
    ui.painter().rect_filled(r, 5., fill);
    if !primary {
        outline(ui.painter(), r, if hover { MINT } else { BORDER });
    }
    label(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        title,
        bold(13.),
        fg,
    );
    response
}

pub fn icon_button(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    r: Rect,
    i: Icon,
    hint: &str,
    active: bool,
) -> Response {
    let response = click(ui, id, r).on_hover_text(hint);
    if response.hovered() || active {
        ui.painter()
            .rect_filled(r, 4., if active { ACTIVE } else { BORDER });
    }
    icon(
        ui.painter(),
        r.center(),
        17.,
        if active || response.hovered() {
            MINT
        } else {
            SOFT
        },
        i,
    );
    response
}

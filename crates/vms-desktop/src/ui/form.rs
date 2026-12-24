//! The parts of the settings pages: headings, texts, number boxes, buttons and choices.
use super::{icons::*, theme::*, widgets::*};
use eframe::egui::*;

pub fn group(ui: &mut Ui, title: &str) {
    ui.add_space(3.);
    underlined(ui, title);
    ui.add_space(1.);
}

/// A title over a line across the column.
pub fn underlined(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).font(bold(14.)).color(MINT));
    let r = ui.allocate_space(vec2(ui.available_width(), 1.)).1;
    line(ui.painter(), r.left_center(), r.right_center(), BORDER);
}

pub fn note(ui: &mut Ui, s: &str) {
    note_in(ui, s, DIM);
}

/// A note in the color of what it says.
pub fn note_in(ui: &mut Ui, text: &str, color: Color32) {
    ui.add(small(text, color));
}

/// The label of a note, for a place that needs its response.
pub fn small(text: &str, color: Color32) -> Label {
    Label::new(RichText::new(text).font(font(12.)).color(color)).wrap()
}

pub fn message(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(font(13.)).color(SOFT));
}

pub fn pair(ui: &mut Ui, key: &str, value: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
    label(
        ui.painter(),
        r.left_center(),
        Align2::LEFT_CENTER,
        key,
        font(13.),
        SOFT,
    );
    label(
        ui.painter(),
        r.right_center(),
        Align2::RIGHT_CENTER,
        value,
        bold(13.),
        WHITE,
    );
}

pub fn field<T: emath::Numeric>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    speed: f64,
    unit: &str,
    dec: usize,
) -> Response {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
    let suffix = if unit.is_empty() {
        0.
    } else if unit.len() > 5 {
        48.
    } else {
        40.
    };
    let input = rect(r.right() - suffix - 79., r.top(), 79., r.height());
    // Detached: the row above already has the space.
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(input)
            .layout(Layout::centered_and_justified(Direction::TopDown)),
    );
    if let Some(response) = resting(&child, input) {
        return response;
    }
    let response = child.add(DragValue::new(value).speed(speed).fixed_decimals(dec));
    follow(&response);
    let p = ui.painter();
    label(
        p,
        r.left_center(),
        Align2::LEFT_CENTER,
        name,
        font(13.),
        SOFT,
    );
    label(
        p,
        r.right_center(),
        Align2::RIGHT_CENTER,
        unit,
        font(12.),
        DIM,
    );
    response
}

pub fn choice<T: Copy + PartialEq>(ui: &mut Ui, id: &str, values: &[(T, &str)], current: &mut T) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 29.), Sense::hover());
    let w = r.width() / values.len() as f32;
    for (i, (v, s)) in values.iter().enumerate() {
        let a = rect(r.left() + i as f32 * w, r.top(), w - 3., r.height());
        let response = segment(ui, (id, i), a, s, *current == *v);
        if response.clicked() {
            *current = *v;
        }
        follow(&response);
    }
}

/// One button of a row in which one is chosen.
pub fn segment(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    r: Rect,
    name: &str,
    selected: bool,
) -> Response {
    let response = click(ui, id, r);
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), selected, name)
    });
    if !ui.is_rect_visible(r) {
        return response;
    }
    let (fill, color) = if selected {
        (ACTIVE, MINT)
    } else if response.hovered() || response.has_focus() {
        (BORDER, SOFT)
    } else {
        (RAISED, SOFT)
    };
    let p = ui.painter();
    p.rect_filled(r, 4., fill);
    if selected {
        outline(p, r, CHOSEN);
    }
    label(
        p,
        r.center(),
        Align2::CENTER_CENTER,
        name,
        bold(12.5),
        color,
    );
    response
}

pub fn dropdown<T: Copy + PartialEq>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    choices: &[T],
    title: fn(T) -> &'static str,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).font(font(13.)).color(SOFT));
        let size = (ui.available_width() - 2.).min(176.);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ComboBox::from_id_salt(name)
                .width(size)
                .selected_text(RichText::new(title(*value)).font(bold(13.)))
                .show_ui(ui, |ui| {
                    for &v in choices {
                        ui.selectable_value(value, v, title(v));
                    }
                });
        });
    });
}

pub fn action(ui: &mut Ui, id: &str, title: &str, enabled: bool) -> bool {
    let r = ui.allocate_space(vec2(ui.available_width(), 32.)).1;
    button(ui, id, r, title, false, enabled).clicked()
}

pub fn details(ui: &mut Ui, open: &mut bool) -> bool {
    ui.add_space(4.);
    let r = ui.allocate_space(vec2(ui.available_width(), 33.)).1;
    let spacing = ui.spacing().item_spacing.y;
    ui.ctx().data_mut(|d| {
        if let Some((anchor, origin)) = d.get_temp::<(Id, f32)>(Id::new("detail-origin")) {
            d.insert_temp(anchor, (r.top() - origin - spacing).max(0.));
        }
    });
    let title = if *open {
        "세부 설정 접기"
    } else {
        "세부 설정"
    };
    if button(ui, "show-details", r, title, false, true).clicked() {
        *open = !*open;
        if *open {
            ui.scroll_to_rect(r, Some(Align::Min));
        }
        ui.ctx().request_discard("show the new details viewport");
    }
    if *open
        && ui
            .ctx()
            .data_mut(|d| d.remove_temp::<bool>(Id::new("focus-details")))
            == Some(true)
    {
        ui.scroll_to_rect(r, Some(Align::Min));
    }
    icon(
        ui.painter(),
        r.left_center() + vec2(15., 0.),
        14.,
        SOFT,
        Icon::Sliders,
    );
    let center = r.right_center() - vec2(16., 0.);
    let a = if *open { -1. } else { 1. };
    ui.painter().add(Shape::line(
        vec![
            center + vec2(-4., -2. * a),
            center + vec2(0., 2. * a),
            center + vec2(4., -2. * a),
        ],
        Stroke::new(1.6_f32, SOFT),
    ));
    *open
}

pub fn card_button(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    card: Rect,
    title: &str,
    selected: bool,
) -> Response {
    let hit = click(ui, id, card);
    hit.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            title,
        )
    });
    let active = hit.hovered() || hit.has_focus();
    ui.painter().rect_filled(
        card,
        7.,
        if selected {
            ACTIVE
        } else if active {
            rgb(38, 52, 67)
        } else {
            RAISED
        },
    );
    outline(
        ui.painter(),
        card,
        if active || selected { MINT } else { BORDER },
    );
    hit
}

/// Rows whose automatic ids do not depend on what is above them. A message or
/// button that appears after the first typed digit or dragged point would
/// otherwise take the focus or the drag away. `name` is unique in `ui`.
pub fn steady<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let builder = UiBuilder::new()
        .layer_id(ui.layer_id())
        .max_rect(ui.available_rect_before_wrap())
        .layout(*ui.layout())
        .style(ui.style().clone());
    let mut child = Ui::new(ui.ctx().clone(), ui.id().with(("steady", name)), builder);
    child.set_clip_rect(ui.clip_rect());
    if !ui.is_enabled() {
        child.disable();
    }
    let result = add(&mut child);
    ui.advance_cursor_after_rect(child.min_rect());
    result
}

/// Keeps the turn of a number box that is scrolled out of view in the Tab
/// order without building it. `None` asks for the real one: it is being
/// edited or dragged, or must still take over the text it was given.
pub fn resting(ui: &Ui, r: Rect) -> Option<Response> {
    if ui.is_rect_visible(r) {
        return None;
    }
    let response = ui.interact(r, ui.next_auto_id(), Sense::click_and_drag());
    let in_use = response.has_focus()
        || response.lost_focus()
        || response.is_pointer_button_down_on()
        || response.dragged()
        || response.drag_stopped()
        || response.clicked();
    (!in_use).then_some(response)
}

/// Scrolls to a control that the Tab key moved to.
pub fn follow(response: &Response) {
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
}

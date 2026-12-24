//! Controls for a narrow column in the style of the other inspectors.
use super::*;
use crate::{ui::form::small, workspace::messages::world_issue};
use std::ops::RangeInclusive;

pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(8.);
    ui.label(RichText::new(text).font(bold(14.)).color(MINT));
    let r = ui.allocate_space(vec2(ui.available_width(), 1.)).1;
    line(ui.painter(), r.left_center(), r.right_center(), BORDER);
}
pub(super) fn sub(ui: &mut Ui, text: &str) {
    ui.add_space(4.);
    ui.label(RichText::new(text).font(bold(13.)).color(WHITE));
}
/// What the solver refuses, with its own words on hover.
pub(super) fn issue(ui: &mut Ui, e: &str) {
    ui.add(small(&world_issue(e), BAD)).on_hover_text(e);
}
pub fn wide(ui: &mut Ui, id: &str, title: &str, enabled: bool) -> bool {
    let r = ui.allocate_space(vec2(ui.available_width(), 30.)).1;
    let enabled = enabled && ui.is_enabled();
    button(ui, id, r, title, false, enabled).clicked()
}

/// Returns the clicked value. Nothing is marked when `current` is not listed.
pub fn segments<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: &str,
    values: &[(T, &str)],
    current: Option<T>,
    columns: usize,
) -> Option<T> {
    let mut picked = None;
    for (row, values) in values.chunks(columns).enumerate() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
        let w = (r.width() + 3.) / columns as f32;
        for (i, &(value, name)) in values.iter().enumerate() {
            let a = rect(r.left() + i as f32 * w, r.top(), w - 3., r.height());
            let selected = current == Some(value);
            let response = click(ui, (id, row, i), a);
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), selected, name)
            });
            let hot = response.hovered() || response.has_focus();
            let fill = match (selected, hot) {
                (true, _) => ACTIVE,
                (false, true) => BORDER,
                _ => RAISED,
            };
            ui.painter().rect_filled(a, 4., fill);
            if selected || response.has_focus() {
                outline(ui.painter(), a, rgb(44, 119, 114));
            }
            label(
                ui.painter(),
                a.center(),
                Align2::CENTER_CENTER,
                name,
                bold(12.5),
                if selected { MINT } else { SOFT },
            );
            if response.clicked() {
                picked = Some(value);
            }
        }
    }
    picked
}

/// Numbered buttons, six in a row. Returns the clicked index.
pub(super) fn chips(
    ui: &mut Ui,
    id: &str,
    count: usize,
    selected: Option<usize>,
    color: impl Fn(usize) -> Color32,
    enabled: impl Fn(usize) -> bool,
    name: impl Fn(usize) -> String,
) -> Option<usize> {
    const COLUMNS: usize = 6;
    let mut picked = None;
    for row in 0..count.div_ceil(COLUMNS) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
        let w = (r.width() + 4.) / COLUMNS as f32;
        for i in row * COLUMNS..count.min((row + 1) * COLUMNS) {
            let a = rect(
                r.left() + (i % COLUMNS) as f32 * w,
                r.top(),
                w - 4.,
                r.height(),
            );
            let usable = enabled(i) && ui.is_enabled();
            let title = format!("{}번 {}", i + 1, name(i));
            let response = if usable {
                click(ui, (id, i), a)
            } else {
                ui.interact(a, ui.id().with((id, i)), Sense::hover())
            };
            let on = selected == Some(i);
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, usable, on, &title)
            });
            let c = if usable { color(i) } else { DIM };
            let hot = response.hovered() || response.has_focus();
            ui.painter()
                .rect_filled(a, 4., if on { ACTIVE } else { RAISED });
            if on || (hot && usable) {
                outline(ui.painter(), a, c);
            }
            label(
                ui.painter(),
                a.center(),
                Align2::CENTER_CENTER,
                i + 1,
                bold(12.5),
                if usable { c } else { DIM.gamma_multiply(0.6) },
            );
            if response.on_hover_text(title).clicked() {
                picked = Some(i);
            }
        }
    }
    picked
}

/// Count with one-step buttons at both sides.
pub(super) fn stepper(ui: &mut Ui, count: usize, range: RangeInclusive<usize>) -> usize {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
    let on = ui.is_enabled();
    let less = rect(r.left(), r.top(), 40., r.height());
    let more = rect(r.right() - 40., r.top(), 40., r.height());
    let mut wanted = count;
    if button(ui, "less", less, "-", false, on && count > *range.start())
        .on_hover_text("센서 하나 줄이기")
        .clicked()
    {
        wanted = count - 1;
    }
    if button(ui, "more", more, "+", false, on && count < *range.end())
        .on_hover_text("센서 하나 늘리기")
        .clicked()
    {
        wanted = count + 1;
    }
    label(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        format!("센서 {count}개"),
        bold(14.),
        WHITE,
    );
    wanted
}

/// Number with a unit. Returns true after an edit. A value from a file is
/// never rounded or limited by only showing it or by entering the field.
pub fn field<T: emath::Numeric>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    range: RangeInclusive<f64>,
    speed: f64,
    unit: &str,
    decimals: usize,
) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
    label(
        ui.painter(),
        r.left_center(),
        Align2::LEFT_CENTER,
        name,
        font(13.),
        SOFT,
    );
    label(
        ui.painter(),
        r.right_center(),
        Align2::RIGHT_CENTER,
        unit,
        font(12.),
        DIM,
    );
    let old = *value;
    let input = rect(r.right() - 38. - 70., r.top(), 70., r.height());
    ui.put(
        input,
        DragValue::new(value)
            .speed(speed)
            .range(range)
            .clamp_existing_to_range(false)
            .fixed_decimals(decimals),
    );
    let moved = (value.to_f64() - old.to_f64()).abs();
    if moved < 0.499 * 10f64.powi(-(decimals as i32)) {
        *value = old;
        return false;
    }
    true
}

/// Microseconds shown in ms and kept on the grid of the solver step.
pub(super) fn millis(ui: &mut Ui, name: &str, us: &mut u32, step_us: u32, low: u32) -> bool {
    let whole = us.is_multiple_of(1000) && step_us.is_multiple_of(1000);
    let mut ms = f64::from(*us) / 1000.;
    let speed = (f64::from(step_us) / 1000.).max(1.);
    let decimals = if whole { 0 } else { 2 };
    let changed = field(ui, name, &mut ms, 0.0..=1000., speed, "ms", decimals);
    if changed {
        *us = align(ms * 1000., step_us, low);
    }
    changed
}

//! Charts on one time axis. A click or a drag chooses the tick.
use super::*;
use data::Lane;

const AXIS: f32 = 44.;
const HEAD: f32 = 17.;

fn plot_box(lane: Rect) -> Rect {
    Rect::from_min_max(
        pos2(lane.left() + AXIS, lane.top() + HEAD),
        pos2(lane.right() - 14., lane.bottom() - 4.),
    )
}
/// Width of the curves in points.
pub fn width(area: Rect) -> f32 {
    plot_box(area).width().max(1.)
}
fn number(v: f64) -> String {
    match v.abs() {
        a if a >= 100. => format!("{v:.0}"),
        a if a >= 10. => format!("{v:.1}"),
        a if a < 0.005 => "0".into(),
        _ => format!("{v:.2}"),
    }
}

pub fn lanes(ui: &mut Ui, area: Rect, data: &Data, tick: usize, count: usize) -> Option<usize> {
    let n = data.lanes.len() as f32;
    let fit = (area.height() / 62.).floor().max(1.);
    // The title of the next lane at the bottom shows that there are more.
    let height = if fit >= n {
        // Rounding up would make a scroll bar over the curves.
        (area.height() / n).floor()
    } else {
        area.height() / (fit + 0.2)
    };
    let mut jump = None;
    let mut child = ui.new_child(UiBuilder::new().id_salt("charts").max_rect(area));
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing.y = 0.;
    ScrollArea::vertical()
        .id_salt("lanes")
        .drag_to_scroll(false)
        .auto_shrink([false; 2])
        .show(&mut child, |ui| {
            for (i, lane) in data.lanes.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(area.width(), height), Sense::hover());
                if ui.is_rect_visible(r) {
                    jump = paint(ui, r, i, lane, data, tick, count).or(jump);
                }
            }
        });
    jump
}

fn paint(
    ui: &mut Ui,
    r: Rect,
    index: usize,
    lane: &Lane,
    data: &Data,
    tick: usize,
    count: usize,
) -> Option<usize> {
    let b = plot_box(r);
    let last = count.saturating_sub(1).max(1);
    let x = |tick: usize| b.left() + b.width() * (tick as f32 / last as f32);
    let (lo, hi) = lane.bounds;
    let y = |v: f64| b.bottom() - b.height() * ((v - lo) / (hi - lo)) as f32;
    let head = Rect::from_min_max(r.min, pos2(r.right(), b.top()));
    let p = ui.painter().clone();
    p.rect_filled(b, 3., BG);

    let mid = head.center().y;
    let mut at = p
        .text(
            pos2(r.left() + 2., mid),
            Align2::LEFT_CENTER,
            format!("{} [{}]", lane.title, lane.unit),
            bold(12.),
            WHITE,
        )
        .right()
        + 10.;
    for line in &lane.lines {
        p.line_segment(
            [pos2(at, mid), pos2(at + 11., mid)],
            Stroke::new(2_f32, line.color),
        );
        let start = pos2(at + 15., mid);
        let name = p.text(start, Align2::LEFT_CENTER, line.name, font(11.5), SOFT);
        at = name.right() + 10.;
    }

    let zero = y(0.);
    let mut ticks = vec![(hi, b.top() + 5.), (lo, b.bottom() - 5.)];
    if zero - b.top() > 16. && b.bottom() - zero > 16. {
        ticks.push((0., zero));
    }
    for (v, y) in ticks {
        let text = pos2(b.left() - 5., y);
        label(&p, text, Align2::RIGHT_CENTER, number(v), mono(10.), DIM);
    }
    let p = p.with_clip_rect(b.intersect(p.clip_rect()));
    line(&p, pos2(b.left(), zero), pos2(b.right(), zero), BORDER);
    for &(from, to) in &data.overlaps {
        let span = Rect::from_x_y_ranges(x(from) - 0.5..=x(to) + 0.5, b.y_range());
        p.rect_filled(span, 0., BAD.gamma_multiply(0.22));
    }
    let mut empty = true;
    for line in &lane.lines {
        for part in &line.segments {
            empty = false;
            if let [(tick, v)] = part[..] {
                p.circle_filled(pos2(x(tick), y(v)), 1.6, line.color);
                continue;
            }
            let points = part.iter().map(|&(t, v)| pos2(x(t), y(v))).collect();
            p.add(Shape::line(points, Stroke::new(line.width, line.color)));
        }
    }
    if empty {
        label(
            &p,
            b.center(),
            Align2::CENTER_CENTER,
            "이 시험에서 기록된 값이 없습니다",
            font(12.),
            DIM,
        );
    }
    let now = x(tick);
    line(&p, pos2(now, b.top()), pos2(now, b.bottom()), WHITE);

    ui.interact(head, ui.id().with(("lane-head", index)), Sense::hover())
        .on_hover_text(lane.hint);
    let response = ui
        .interact(b, ui.id().with(("lane", index)), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Crosshair);
    response.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Other,
            ui.is_enabled(),
            format!("{} 차트, 누르면 그 시각으로 이동", lane.title),
        )
    });
    if response.clicked() || response.dragged() {
        let at = response.interact_pointer_pos()?;
        let part = ((at.x - b.left()) / b.width()).clamp(0., 1.);
        return Some((part * last as f32).round() as usize);
    }
    None
}

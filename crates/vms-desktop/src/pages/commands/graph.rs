//! The small pictures of the page: a command over time, a shape to choose and the grip of the road.
use super::{Kind, Scope, wave_form::*};
use crate::ui::{form::follow, theme::*, widgets::*};
use eframe::egui::*;
use vms_vehicle::{Controls, wave::Wave};

const GRAPH_H: f32 = 84.;

/// Command over the test time. `height` is the strength in 0..=1.
pub(super) fn graph(ui: &mut Ui, scope: &Scope, kind: Kind, c: &Controls, height: f64) {
    let r = ui
        .allocate_exact_size(vec2(ui.available_width(), GRAPH_H), Sense::hover())
        .0;
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter_at(r);
    p.rect_filled(r, 4., BG);
    let steer = kind == Kind::Steer;
    let left = if steer { 66. } else { 10. };
    let plot = Rect::from_min_max(
        r.left_top() + vec2(left, 9.),
        r.right_bottom() - vec2(10., 21.),
    );
    let sign = match kind {
        Kind::Steer if c.front_steer_deg != 0. => c.front_steer_deg.signum(),
        Kind::Steer => -c.rear_steer_deg.signum(),
        _ => 1.,
    };
    let wave = c.waves()[kind as usize];
    let two_way = steer || !wave.is_nonnegative();
    let (zero, reach) = if two_way {
        (plot.center().y, 0.5 * plot.height())
    } else {
        (plot.bottom(), plot.height())
    };
    line(
        &p,
        pos2(plot.left(), zero),
        pos2(plot.right(), zero),
        BORDER,
    );
    let duration = scope.duration();
    let x_at = |t: f64| plot.left() + plot.width() * (t / duration) as f32;
    let count = (plot.width() as usize).max(2);
    let points = (0..=count)
        .map(|i| {
            let t = duration * i as f64 / count as f64;
            let y = sign * height * wave.value(t);
            pos2(x_at(t), zero - reach * y as f32)
        })
        .collect();
    if (0.0..=duration).contains(&scope.now) {
        let x = x_at(scope.now);
        line(&p, pos2(x, plot.top()), pos2(x, plot.bottom()), DIM);
    }
    p.add(Shape::line(points, Stroke::new(2_f32, kind.color())));
    let y = r.bottom() - 10.;
    label(
        &p,
        pos2(plot.left(), y),
        Align2::LEFT_CENTER,
        "0초",
        font(11.5),
        DIM,
    );
    label(
        &p,
        pos2(plot.right(), y),
        Align2::RIGHT_CENTER,
        format!("{duration:.1}초"),
        font(11.5),
        DIM,
    );
    label(
        &p,
        pos2(plot.center().x, y),
        Align2::CENTER_CENTER,
        form_name(&wave, kind),
        font(11.5),
        SOFT,
    );
    if steer {
        let angles = [c.front_steer_deg, c.rear_steer_deg];
        car(&p, pos2(r.left() + 32., r.center().y), angles);
    }
}

/// Top view, front up. The larger angle is always drawn as 28 degrees.
fn car(p: &Painter, center: Pos2, [front, rear]: [f64; 2]) {
    p.rect_stroke(
        Rect::from_center_size(center, vec2(22., 52.)),
        7.,
        Stroke::new(1.3_f32, SOFT),
        StrokeKind::Middle,
    );
    line(p, center + vec2(-7., -12.), center + vec2(7., -12.), SOFT);
    let largest = front.abs().max(rear.abs()).max(1e-9);
    for (y, angle) in [(-16., front), (16., rear)] {
        let a = (angle / largest * 28_f64.to_radians()) as f32;
        let half = vec2(-a.sin(), -a.cos()) * 6.5;
        for x in [-15., 15.] {
            let hub = center + vec2(x, y);
            let color = if angle == 0. { DIM } else { MINT };
            p.line_segment([hub - half, hub + half], Stroke::new(5_f32, color));
        }
    }
}

pub(super) fn tile(ui: &mut Ui, kind: Kind, shape: Form, r: Rect, selected: bool) -> bool {
    let name = shape.name(kind);
    let hit = click(ui, ("wave-shape", kind, shape), r);
    hit.widget_info(|| {
        WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), selected, name)
    });
    follow(&hit);
    if !ui.is_rect_visible(r) {
        return hit.clicked();
    }
    let active = hit.hovered() || hit.has_focus();
    let p = ui.painter_at(r);
    p.rect_filled(r, 4., if selected { ACTIVE } else { RAISED });
    outline(&p, r, if selected || active { MINT } else { BORDER });
    let sample = match shape {
        Form::Chirp => Wave::Chirp {
            start_s: 0.,
            from_hz: 0.4,
            to_hz: 2.4,
            length_s: 3.,
            taper_s: 0.3,
        },
        Form::Sine if kind == Kind::Steer => Wave::Sine {
            start_s: 0.,
            frequency_hz: 1.,
            cycles: 2.,
        },
        _ => convert(
            Wave::Ramp {
                start_s: 0.,
                rise_s: 1.,
            },
            shape,
            4.,
            kind != Kind::Steer,
        ),
    };
    let end = if shape == Form::Ramp {
        1.5
    } else {
        sample.settled_s()
    };
    let plot = rect(r.left() + 14., r.top() + 8., r.width() - 28., 22.);
    let (zero, reach) = if kind == Kind::Steer {
        (plot.center().y, 0.5 * plot.height())
    } else {
        (plot.bottom(), plot.height())
    };
    line(
        &p,
        pos2(plot.left(), zero),
        pos2(plot.right(), zero),
        BORDER,
    );
    let points = (0..=60)
        .map(|i| {
            let u = i as f32 / 60.;
            // A short lead shows where the motion starts.
            let t = end * (f64::from(u) * 1.16 - 0.08);
            pos2(
                plot.left() + u * plot.width(),
                zero - reach * sample.value(t) as f32,
            )
        })
        .collect();
    let color = if selected { MINT } else { SOFT };
    p.add(Shape::line(points, Stroke::new(1.7_f32, color)));
    label(
        &p,
        pos2(r.center().x, r.bottom() - 13.),
        Align2::CENTER_CENTER,
        name,
        bold(11.5),
        color,
    );
    hit.clicked()
}

/// Grip of the left and right wheels over the test time. Brighter is better.
pub(super) fn grip_view(ui: &mut Ui, scope: &Scope, c: &Controls) {
    let r = ui
        .allocate_exact_size(vec2(ui.available_width(), 68.), Sense::hover())
        .0;
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter_at(r);
    p.rect_filled(r, 4., BG);
    let program = c.program.unwrap_or_default();
    let duration = scope.duration();
    let bar = rect(r.left() + 58., 0., r.width() - 68., 16.);
    const CELLS: usize = 48;
    for (side, name) in ["왼쪽", "오른쪽"].into_iter().enumerate() {
        let y = r.top() + 8. + 22. * side as f32;
        label(
            &p,
            pos2(r.left() + 10., y + 8.),
            Align2::LEFT_CENTER,
            name,
            font(12.),
            SOFT,
        );
        for i in 0..CELLS {
            let t = duration * (i as f64 + 0.5) / CELLS as f64;
            let grip = program.grip_at(t)[side] as f32;
            let w = bar.width() / CELLS as f32;
            // Overlap a little so that no seams show.
            let cell = rect(bar.left() + i as f32 * w, y, w + 0.6, bar.height());
            let color = Color32::from(lerp(Rgba::from(BLUE)..=Rgba::from(MINT), grip))
                .gamma_multiply(0.25 + 0.6 * grip);
            box_fill(&p, cell.intersect(r.shrink(2.)), color);
        }
        let start = program.grip_at(0.)[side];
        let end = program.grip_at(duration)[side];
        let percent = |x: f64| format!("{:.0}%", 100. * x);
        let text = |x, align, value| {
            label(
                &p,
                pos2(x, y + 8.),
                align,
                percent(value),
                bold(11.5),
                WHITE,
            )
        };
        text(bar.left() + 5., Align2::LEFT_CENTER, start);
        if (end - start).abs() > 0.005 {
            text(bar.right() - 5., Align2::RIGHT_CENTER, end);
        }
    }
    let y = r.bottom() - 8.;
    label(
        &p,
        pos2(bar.left(), y),
        Align2::LEFT_CENTER,
        "0초",
        font(11.),
        DIM,
    );
    label(
        &p,
        pos2(bar.right(), y),
        Align2::RIGHT_CENTER,
        format!("{duration:.1}초"),
        font(11.),
        DIM,
    );
}

pub(super) fn grip_words(c: &Controls) -> &'static str {
    let p = c.program.unwrap_or_default();
    if let Some(after) = p.grip_after {
        let sum = |x: [f64; 2]| x[0] + x[1];
        return if sum(after.grip) < sum(p.grip) {
            "달리는 도중 네 바퀴 밑이 함께 미끄러워집니다."
        } else {
            "달리는 도중 네 바퀴 밑의 접지력이 바뀝니다."
        };
    }
    match p.grip[0].total_cmp(&p.grip[1]) {
        std::cmp::Ordering::Less => "왼쪽 바퀴 밑이 더 미끄럽습니다.",
        std::cmp::Ordering::Greater => "오른쪽 바퀴 밑이 더 미끄럽습니다.",
        std::cmp::Ordering::Equal => "네 바퀴 밑이 모두 미끄럽습니다.",
    }
}

//! Every compared value in one row, with the difference.
use super::{data::*, number, signed, text};
use crate::ui::{theme::*, widgets::*};
use eframe::egui::*;

pub(super) fn table_rows(ui: &mut Ui, r: Rect, c: &Comparison, picked: &mut usize, reveal: bool) {
    let p = ui.painter_at(r);
    let edge = |j: usize| r.left() + (r.width() - 12.) * [0.60, 0.79, 1.][j];
    let head = rect(r.left(), r.top(), r.width(), 19.);
    text(
        &p,
        head.left_center() + vec2(7., 0.),
        edge(0) - r.left() - 50.,
        "항목 (누르면 그림)",
        font(12.),
        DIM,
    );
    for (j, (name, color)) in [("기준", BLUE), ("현재", MINT), ("차이", SOFT)]
        .into_iter()
        .enumerate()
    {
        label(
            &p,
            pos2(edge(j), head.center().y),
            Align2::RIGHT_CENTER,
            name,
            bold(12.),
            color,
        );
    }
    line(&p, head.left_bottom(), head.right_bottom(), BORDER);
    let list = Rect::from_min_max(pos2(r.left(), head.bottom() + 2.), r.max);
    let mut child = ui.new_child(UiBuilder::new().id_salt("compare-table").max_rect(list));
    child.set_clip_rect(list);
    child.spacing_mut().item_spacing.y = 1.;
    ScrollArea::vertical()
        .id_salt("compare-scroll")
        .auto_shrink([false; 2])
        .show(&mut child, |ui| {
            for (i, m) in METRICS.iter().enumerate() {
                let (a, _) =
                    ui.allocate_exact_size(vec2(r.width() - 10., 20.), Sense::hover());
                let hit = click(ui, ("compare-row", i), a);
                let selected = *picked == i;
                hit.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, m.name)
                });
                if reveal && selected {
                    hit.scroll_to_me(Some(Align::Center));
                }
                let pp = ui.painter();
                if selected || hit.hovered() || hit.has_focus() {
                    pp.rect_filled(a, 3., if selected { ACTIVE } else { RAISED });
                }
                let y = a.center().y;
                let x = a.left() + 7.;
                let w = text(pp, pos2(x, y), 110., m.name, font(12.5), WHITE);
                text(pp, pos2(x + w + 5., y), 36., m.unit, font(11.), DIM);
                let (old, new) = (c.base.stats[i], c.now.stats[i]);
                let delta = match (old, new) {
                    (Some(a), Some(b)) if c.same_span => signed(b.0 - a.0),
                    (Some(_), Some(_)) => "기간 다름".into(),
                    _ => "계산 불가".into(),
                };
                let shown = |v: Option<(f64, f64)>| v.map_or("무효".into(), |v| number(v.0));
                for (j, (s, ok)) in [
                    (shown(old), old.is_some()),
                    (shown(new), new.is_some()),
                    (delta, old.is_some() && new.is_some()),
                ]
                .into_iter()
                .enumerate()
                {
                    label(
                        pp,
                        pos2(edge(j), y),
                        Align2::RIGHT_CENTER,
                        s,
                        mono(12.),
                        if !ok {
                            BAD
                        } else if j == 2 {
                            SOFT
                        } else {
                            WHITE
                        },
                    );
                }
                let when = |v: Option<(f64, f64)>| {
                    v.map_or("유효하지 않은 값 포함".into(), |v| format!("{:.3} s", v.1))
                };
                let rule = match m.rule {
                    Rule::Peak => "방향과 관계없이 가장 큰 크기",
                    Rule::Min => "네 바퀴 중 가장 작은 하중. 0이면 바퀴가 노면에서 떨어진 상태",
                    Rule::Last if i == Y => "마지막 시각의 위치. 양수는 출발 방향의 왼쪽",
                    Rule::Last => "마지막 시각의 값",
                    Rule::Length => "차량이 지나간 경로의 길이",
                };
                if hit
                    .on_hover_text(format!(
                        "{rule}\n해당 시각: 기준 {}, 현재 {}\n차이는 현재에서 기준을 뺀 값이며 좋고 나쁨을 뜻하지 않습니다.",
                        when(old),
                        when(new)
                    ))
                    .clicked()
                {
                    *picked = i;
                }
            }
        });
}

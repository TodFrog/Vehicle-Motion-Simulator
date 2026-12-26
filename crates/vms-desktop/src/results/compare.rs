//! One pinned result against the displayed one. Values come straight from the
//! recorded samples: nothing is resampled, aligned or extrapolated.
use crate::{
    app::Workbench,
    ui::{plot::value, theme::*, widgets::*},
};
use eframe::egui::{
    text::{LayoutJob, TextWrapping},
    *,
};
use std::sync::Arc;

mod data;
mod plot;
mod relation;
mod table;
#[cfg(test)]
mod tests;

use data::{Comparison, METRICS, X, Y, opening};
use plot::strokes;
use relation::{Relation, brief};
use table::table_rows;

fn number(v: f64) -> String {
    if v != 0. && v.abs() < 0.0005 {
        "<0.001".into()
    } else {
        value(v)
    }
}
fn signed(v: f64) -> String {
    if v == 0. {
        "0".into()
    } else if v.abs() < 0.0005 {
        "약 0".into()
    } else {
        format!("{}{}", if v > 0. { "+" } else { "−" }, value(v.abs()))
    }
}
/// Single line cut with an ellipsis. Returns the drawn width.
fn text(p: &Painter, at: Pos2, width: f32, s: &str, f: FontId, c: Color32) -> f32 {
    let mut job = LayoutJob::simple_singleline(s.into(), f, c);
    job.wrap = TextWrapping::truncate_at_width(width.max(1.));
    let galley = p.layout_job(job);
    let size = galley.size();
    p.galley(pos2(at.x, at.y - size.y * 0.5), galley, c);
    size.x
}

impl Workbench {
    fn comparison(&self, ctx: &Context) -> Option<Arc<Comparison>> {
        let base = self.pinned.as_deref()?;
        let id = Id::new("comparison-cache");
        if let Some(c) = ctx.data(|d| d.get_temp::<Arc<Comparison>>(id))
            && c.base.shows(base)
            && c.now.shows(&self.run)
        {
            return Some(c);
        }
        let c = Arc::new(Comparison::new(base, &self.run));
        ctx.data_mut(|d| d.insert_temp(id, c.clone()));
        Some(c)
    }
    fn pin_current(&mut self) {
        self.pinned = Some(Box::new(self.run.clone()));
        self.note("현재 결과를 비교 기준으로 저장했습니다. 앱을 닫으면 기준은 사라집니다.");
    }
    /// Contents of the comparison tab.
    pub(super) fn compare(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter_at(r);
        let ctx = ui.ctx().clone();
        let busy = self.busy();
        let stale = !self.calculated();
        let ready = !busy && !stale;
        let solver_hint = "현재 결과를 기준으로 두고, 나머지 조건은 그대로 둔 채 다른 계산 방법으로 다시 계산합니다.";
        let Some(c) = self.comparison(&ctx) else {
            let y = r.center().y;
            label(
                &p,
                pos2(r.center().x, y - 42.),
                Align2::CENTER_CENTER,
                "바꾸기 전과 후를 나란히 비교하세요",
                bold(15.),
                WHITE,
            );
            label(
                &p,
                pos2(r.center().x, y - 17.),
                Align2::CENTER_CENTER,
                if busy {
                    "계산이 끝나면 기준으로 저장할 수 있습니다."
                } else if stale {
                    "바꾼 설정의 계산이 끝나면 기준으로 저장할 수 있습니다."
                } else if self.choices.auto_preview {
                    "기준을 저장하고 조건을 바꾸면 미리 계산한 결과와 비교합니다."
                } else {
                    "기준을 저장하고 조건을 바꾼 뒤 단일 시험을 다시 실행하세요."
                },
                font(13.),
                SOFT,
            );
            let x = r.center().x;
            if button(
                ui,
                "compare-pin",
                rect(x - 193., y + 8., 188., 34.),
                "비교 기준으로 저장",
                true,
                ready,
            )
            .clicked()
            {
                self.pin_current();
            }
            if button(
                ui,
                "compare-solver",
                rect(x + 5., y + 8., 188., 34.),
                "두 계산 방법 비교",
                false,
                ready,
            )
            .on_hover_text(solver_hint)
            .clicked()
            {
                self.compare_solver(&ctx);
            }
            return;
        };

        let mut right = r.right();
        let mut action = |ui: &mut Ui, id: &str, w: f32, title: &str, on: bool, hint: &str| {
            right -= w;
            let hit = rect(right, r.top(), w, 25.);
            right -= 5.;
            button(ui, id, hit, title, false, on)
                .on_hover_text(hint)
                .clicked()
        };
        let clear = action(
            ui,
            "compare-clear",
            46.,
            "해제",
            true,
            "비교 기준을 지웁니다.",
        );
        let replace = action(
            ui,
            "compare-pin",
            76.,
            "기준 교체",
            ready,
            "지금 표시된 결과를 새 기준으로 저장합니다.",
        );
        let solver = action(
            ui,
            "compare-solver",
            108.,
            "계산 방법 비교",
            ready,
            solver_hint,
        );
        let y = r.top() + 12.5;
        let half = (right - r.left() - 4.) * 0.5;
        for (i, (name, t, other)) in [("기준", &c.base, &c.now), ("현재", &c.now, &c.base)]
            .into_iter()
            .enumerate()
        {
            let a = rect(r.left() + i as f32 * half, r.top(), half - 8., 25.);
            p.line_segment([pos2(a.left(), y), pos2(a.left() + 18., y)], strokes()[i]);
            let color = [BLUE, MINT][i];
            let w = text(&p, pos2(a.left() + 25., y), 40., name, bold(13.), color);
            let x = a.left() + 32. + w;
            let title = if r.width() < 700. {
                brief(&t.case, &other.case)
            } else {
                t.label.clone()
            };
            text(&p, pos2(x, y), a.right() - x, &title, font(12.5), WHITE);
            ui.interact(a, ui.id().with(("compare-legend", i)), Sense::hover())
                .on_hover_text(format!(
                    "{name}: {}\n계산 간격 {} µs, 시험 시간 {:.3} s",
                    t.label,
                    t.case.step_us,
                    t.duration()
                ));
        }

        // An outdated display matters more than how the two results relate.
        let caution = rgb(255, 205, 120);
        let (status, color) = if busy {
            ("계산 중. 아래 값은 이전 결과입니다".to_owned(), caution)
        } else if stale {
            (
                "바꾼 설정은 아직 계산 전. 아래 값은 이전 결과입니다".to_owned(),
                caution,
            )
        } else {
            let mut s = c.headline.clone();
            if !c.same_span {
                s = format!("시험 시간이 달라 차이를 계산하지 않음. {s}");
            } else if c.gaps.is_none() {
                s = format!("계산 간격이 달라 곡선 차이는 계산하지 않음. {s}");
            }
            let warn = c.relation == Relation::OtherScenario || c.gaps.is_none();
            (s, if warn { caution } else { SOFT })
        };
        let choice = Id::new("comparison-metric");
        let mut picked = ctx
            .data(|d| d.get_temp::<usize>(choice))
            .filter(|&i| i < METRICS.len())
            .unwrap_or_else(|| opening(&self.run.case));
        let before = picked;
        let y = r.top() + 36.;
        let mut end = r.right();
        if let Some(gap) = c.gaps.as_ref().and_then(|g| g[picked]) {
            let s = format!(
                "{} {} {}",
                if picked >= X {
                    "같은 시각 최대 거리"
                } else {
                    "곡선 최대 차이"
                },
                number(gap),
                METRICS[picked].unit
            );
            end = label_right(&p, pos2(end, y), &s) - 12.;
        }
        let line_box = rect(r.left(), y - 9., end - r.left(), 18.);
        text(
            &p,
            line_box.left_center(),
            line_box.width(),
            &status,
            font(12.5),
            color,
        );
        ui.interact(line_box, ui.id().with("compare-status"), Sense::hover())
            .on_hover_text(&status);

        let body = Rect::from_min_max(pos2(r.left(), r.top() + 50.), r.max);
        let table_w = (body.width() * 0.5).clamp(326., 440.);
        let table = rect(body.left(), body.top(), table_w, body.height());
        let plot = Rect::from_min_max(pos2(table.right() + 14., body.top()), body.max);
        let path = picked >= X;
        let swap = button(
            ui,
            "compare-view",
            rect(plot.right() - 66., plot.top() - 1., 66., 21.),
            if path {
                "곡선 보기"
            } else {
                "경로 보기"
            },
            false,
            true,
        )
        .clicked();
        if swap {
            picked = if path { 0 } else { Y };
        }
        table_rows(ui, table, &c, &mut picked, swap);
        if picked != before {
            ctx.data_mut(|d| d.insert_temp(choice, picked));
        }
        if picked >= X {
            self.compare_path(ui, plot, &c);
        } else {
            self.compare_curve(ui, plot, &c, picked);
        }

        if clear {
            self.pinned = None;
            ctx.data_mut(|d| d.remove::<Arc<Comparison>>(Id::new("comparison-cache")));
            self.note("비교 기준을 해제했습니다.");
        } else if replace {
            self.pin_current();
        } else if solver {
            self.compare_solver(&ctx);
        }
    }
}

fn label_right(p: &Painter, at: Pos2, s: &str) -> f32 {
    p.text(at, Align2::RIGHT_CENTER, s, font(12.5), WHITE)
        .left()
}

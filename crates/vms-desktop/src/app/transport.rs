//! The bar below the picture: the time of a run, or the button that starts one.
use super::*;
use crate::ui::plot::scrub;

impl Workbench {
    pub(crate) fn transport(&mut self, ui: &mut Ui, r: Rect) {
        if !self.has_trace() {
            self.waiting_bar(ui, r);
            return;
        }
        let p = ui.painter_at(r);
        let (x, y) = (r.left(), r.center().y);
        let a = |dx: f32| rect(x + dx, y - 15., 29., 30.);
        if icon_button(ui, "rewind", a(10.), Icon::Back, "처음으로  Home", false).clicked() {
            self.playing = false;
            self.time = 0.;
        }
        if icon_button(
            ui,
            "toggle",
            a(42.),
            if self.playing {
                Icon::Pause
            } else {
                Icon::Play
            },
            "재생 / 일시정지  Space",
            self.playing,
        )
        .clicked()
        {
            self.toggle_play();
            ui.ctx().request_repaint();
        }
        if icon_button(ui, "next", a(75.), Icon::Next, "한 단계 앞으로  →", false).clicked()
        {
            self.advance(1);
        }
        let total = self.duration();
        label(
            &p,
            pos2(x + 113., y),
            Align2::LEFT_CENTER,
            format!("{:.3} s", self.run.samples[self.tick()].time_s),
            mono(13.),
            MINT,
        );
        let range = rect(x + 193., y - 12., r.width() - 384., 24.);
        if scrub(ui, "time", range, &mut self.time, total) {
            self.playing = false;
        }
        let pos = range.left() + (self.time / total) as f32 * range.width();
        p.rect_filled(rect(range.left(), y - 2., range.width(), 4.), 2., BORDER);
        p.rect_filled(rect(range.left(), y - 2., pos - range.left(), 4.), 2., MINT);
        p.circle_filled(pos2(pos, y), 5.7, MINT);
        label(
            &p,
            pos2(range.right() + 11., y),
            Align2::LEFT_CENTER,
            format!("{total:.3} s"),
            mono(12.),
            SOFT,
        );
        let speed = rect(r.right() - 101., y - 14., 53., 28.);
        if button(
            ui,
            "playback-speed",
            speed,
            &format!("{}×", self.rate),
            false,
            true,
        )
        .on_hover_text("재생 배속 변경")
        .clicked()
        {
            self.rate = if self.rate >= 2. {
                0.25
            } else {
                self.rate * 2.
            };
        }
        if icon_button(
            ui,
            "loop",
            rect(r.right() - 41., y - 15., 30., 30.),
            Icon::Repeat,
            "반복 재생",
            self.looping,
        )
        .clicked()
        {
            self.looping = !self.looping;
        }
        line(&p, r.left_bottom(), r.right_bottom(), BORDER);
    }

    fn waiting_bar(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter_at(r);
        let mid = r.center().y;
        let batch = self.section == Section::Batch;
        let (title, instruction, color) = if self.busy() {
            ("계산 중", "진행 상황은 아래에서 확인하세요.", BLUE)
        } else if self.input_issue().is_some() {
            ("입력 확인", "표시된 입력값을 먼저 수정하세요.", BAD)
        } else if self.choices.auto_preview && self.pose_pending {
            ("입력 편집", "입력을 마치면 미리 계산합니다.", BLUE)
        } else if batch {
            (
                "단일 시험",
                "현재 조건 한 가지로 계산하고 기록합니다.",
                MINT,
            )
        } else {
            ("실행 준비", "시험 실행 후 Space로 재생하세요.", MINT)
        };
        p.circle_filled(pos2(r.left() + 20., mid), 4., color);
        label(
            &p,
            pos2(r.left() + 34., mid),
            Align2::LEFT_CENTER,
            title,
            bold(14.),
            WHITE,
        );
        if r.width() > 478. {
            label(
                &p,
                pos2(r.left() + 116., mid),
                Align2::LEFT_CENTER,
                instruction,
                font(13.),
                SOFT,
            );
        }
        let start = rect(r.right() - 132., mid - 16., 117., 32.);
        if button(
            ui,
            "start-single",
            start,
            if batch {
                "단일 시험 실행"
            } else {
                "시험 실행  F5"
            },
            false,
            self.can_request_run(),
        )
        .clicked()
        {
            self.request_run(ui.ctx(), Section::Experiment);
        }
    }
}

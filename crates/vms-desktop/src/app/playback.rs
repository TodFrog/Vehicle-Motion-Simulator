//! The clock of the shown run.
use super::*;

impl Workbench {
    pub fn duration(&self) -> f64 {
        self.run.case.duration_us as f64 * 1e-6
    }

    pub fn tick(&self) -> usize {
        ((self.time * 1e6 / self.run.case.step_us as f64).round() as usize)
            .min(self.run.samples.len() - 1)
    }

    pub(super) fn toggle_play(&mut self) {
        if !self.has_trace() {
            self.note("시험 실행(F5) 후 재생할 수 있습니다.");
            return;
        }
        if self.time >= self.duration() {
            self.time = 0.;
        }
        self.playing = !self.playing;
    }

    pub(super) fn advance(&mut self, direction: i32) {
        self.playing = false;
        let idx = (self.tick() as i32 + direction).clamp(0, self.run.samples.len() as i32 - 1);
        self.time = self.run.samples[idx as usize].time_s;
    }

    /// Moves the time of a playing run on by a frame of `dt` seconds.
    pub(super) fn play(&mut self, ctx: &Context, dt: f64) {
        if !self.playing {
            return;
        }
        self.time += dt.min(0.12) * self.rate;
        if self.time >= self.duration() {
            if self.looping {
                self.time %= self.duration();
            } else {
                self.time = self.duration();
                self.playing = false;
            }
        }
        ctx.request_repaint();
    }
}

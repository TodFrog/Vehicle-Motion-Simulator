//! The keys of the workbench. The help window lists them. The enlarged view has its own.
use super::*;

impl Workbench {
    pub(super) fn shortcuts(&mut self, ctx: &Context) {
        // Taken even if it does nothing: in a text field egui deletes the rest of the line with it.
        let find = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K));
        if self.input_taken() || self.error.is_some() || self.show_help {
            return;
        }
        if find {
            // The pages are out of sight behind the enlarged view.
            if !self.movie.expanded {
                self.open_finder(ctx);
            }
        } else if ctx.input(|i| i.key_pressed(Key::F5)) {
            self.request_run(ctx, self.section);
        } else if !ctx.wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(Key::G) && i.modifiers.command) {
                self.open_garage();
            }
            if ctx.input(|i| i.key_pressed(Key::Space)) {
                self.toggle_play();
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
                self.advance(-1);
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
                self.advance(1);
            }
            if ctx.input(|i| i.key_pressed(Key::Home)) {
                self.playing = false;
                self.time = 0.;
            }
            if self.has_trace() && ctx.input(|i| i.key_pressed(Key::End)) {
                self.playing = false;
                self.time = self.duration();
            }
            if ctx.input(|i| i.key_pressed(Key::S) && i.modifiers.command) {
                self.save();
            }
            if ctx.input(|i| i.key_pressed(Key::O) && i.modifiers.command) {
                self.open(ctx);
            }
        }
    }
}

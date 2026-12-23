//! What the app said since it started.
use crate::{app::Workbench, ui::theme::*};
use eframe::egui::*;

impl Workbench {
    pub(super) fn log_result(&mut self, ui: &mut Ui, r: Rect) {
        let mut list = ui.new_child(UiBuilder::new().id_salt("log").max_rect(r));
        list.set_clip_rect(r);
        ScrollArea::vertical().show(&mut list, |ui| {
            ui.label(RichText::new(format!("실행 폴더    {}", self.root.display())).color(DIM));
            for item in &self.log {
                ui.label(RichText::new(item).color(SOFT));
            }
        });
    }
}

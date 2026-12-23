//! A click selects the vehicle and nothing else.
use super::*;

/// Runs one frame with a button over the lower left corner of the scene.
fn click(scene: &mut Scene, ctx: &egui::Context, case: &Case, at: egui::Pos2) -> [bool; 2] {
    let sample = full::preview(case).unwrap()[0];
    let mut result = [false; 2];
    let time = ctx.input(|i| i.time) + 2.0;
    for (step, pressed) in [None, Some(true), Some(false)].into_iter().enumerate() {
        let mut events = vec![egui::Event::PointerMoved(at)];
        events.extend(pressed.map(|pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }));
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 500.0),
            )),
            time: Some(time + step as f64 * 0.05),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = ctx.screen_rect();
                result[0] |= scene.show(ui, rect, case, &sample);
                let button = egui::Rect::from_center_size(rect.center(), egui::vec2(40., 20.));
                let over = ui.interact(button, ui.id().with("over"), egui::Sense::click());
                result[1] |= over.clicked();
            });
        });
    }
    result
}

#[test]
fn only_a_click_on_the_visible_vehicle_selects_it() {
    let ctx = egui::Context::default();
    let mut scene = Scene::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    let case = Case::default();
    for view in [View::Orbit, View::Side, View::Top, View::Chase] {
        scene.set_view(view);
        let mut at = |x, y| click(&mut scene, &ctx, &case, egui::pos2(x, y));
        assert_eq!(at(400.0, 300.0), [true, false], "{view:?}");
        assert_eq!(at(400.0, 250.0), [false, true], "{view:?} button");
        assert_eq!(at(15.0, 15.0), [false, false], "{view:?} background");
    }
}

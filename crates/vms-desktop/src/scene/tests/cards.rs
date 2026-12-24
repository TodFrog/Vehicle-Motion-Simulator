//! Pictures of the screens that show the vehicles, without a window.
use super::{album::Album, offscreen::*, *};
use crate::{
    pickers::Panel,
    testkit::{App, Part, Window},
};
use eframe::egui::{CentralPanel, vec2};

/// Side views at the size of a large card, then the lists in the smallest and in a large window.
#[test]
#[ignore = "writes or compares pictures"]
fn save_cards() {
    let mut album = Album::new("cards");
    let gpu = device().unwrap();
    let size = [840, 300];
    for (name, vehicle) in Vehicle::all() {
        let mut window = Window::new(vec2(840.0, 300.0));
        let mut draw = || {
            window.frame(vec![], |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    vehicle.paint(ui.painter(), ui.max_rect());
                });
            })
        };
        draw();
        let out = draw();
        album.add(
            &format!("side-{name}"),
            size,
            &flat(&gpu, &window.ctx, out, size),
        );
    }
    for size in [[1060, 680], [1500, 900]] {
        let place = size.map(|v| v as f32).into();
        let mut app = App::sized(&["--fresh"], place, Part::Everything);
        let mut add = |app: &mut App, name: &str| {
            app.settle();
            let out = app.frame(vec![]);
            let pixels = flat(&gpu, &app.window.ctx, out, size);
            album.add(&format!("{name}-{}", size[0]), size, &pixels);
        };
        app.work.choices.panel = Some(Panel::Vehicles);
        add(&mut app, "picker");
        app.work.choices.panel = None;
        app.work.open_garage();
        add(&mut app, "garage");
    }
    album.finish();
}

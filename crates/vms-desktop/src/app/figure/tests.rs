use super::*;
use crate::testkit::{App, Part, texts};

#[test]
fn graph_button_opens_a_modal_and_pauses_playback_and_keys() {
    for size in [vec2(1060., 680.), vec2(1500., 900.)] {
        let mut app = App::sized(
            &["vms", "--preview", "--tab", "signals"],
            size,
            Part::Everything,
        );
        app.finish();
        app.work.playing = true;
        app.click_text("그래프 내보내기");
        app.settle();
        assert!(app.work.input_taken());
        app.key(Key::F5);
        app.key(Key::Space);
        assert!(!app.work.playing && !app.work.busy());
        let export = app.work.graph_export.as_mut().unwrap();
        assert!(export.trace.run_id.is_none());
        assert!(Arc::ptr_eq(&export.trace.samples, &app.work.run.samples));
        let image = ColorImage::new([160, 100], Color32::WHITE);
        let texture = app
            .window
            .ctx
            .load_texture("test", image, TextureOptions::LINEAR);
        export.preview = Some((Engine::Matplotlib, Arc::default(), texture));
        app.settle();
        let frame = app.frame(vec![]);
        for label in [
            "Matplotlib 미리보기",
            "MATLAB 미리보기",
            "Excel 저장 (.xlsx)",
            "MATLAB 저장 (.m)",
            "PNG 저장",
        ] {
            assert!(
                texts(&frame).any(|(s, area, clip)| s == label
                    && clip.contains_rect(area)
                    && Rect::from_min_size(Pos2::ZERO, size).contains_rect(area)),
                "{label}"
            );
        }
        app.click_text("PNG 저장"); // Test dialogs always cancel.
        assert!(app.work.graph_export.as_ref().unwrap().job.is_none());
        app.key(Key::Escape);
        assert!(app.work.graph_export.is_none());
    }
}

#[test]
fn only_a_complete_current_trace_can_open_the_exporter() {
    let mut app = App::open(&["vms", "--preview"]);
    app.finish();
    let w = &mut app.work;
    w.run.run_id = Some("saved".into());
    w.open_graph_export();
    let export = w.graph_export.take().unwrap();
    assert_eq!(export.trace.run_id.as_deref(), Some("saved"));
    w.draft.input.speed_kmh += 1.;
    w.open_graph_export();
    assert!(w.graph_export.is_none());
    w.draft = w.run.case.clone();
    w.equipment.dirty = true;
    assert!(w.graph_export_hint().is_err());
    w.equipment.dirty = false;
    w.choices.named_error = Some("unresolved edit".into());
    assert!(w.graph_export_hint().is_err());
    w.choices.named_error = None;
    let _end = app.hold_job(true);
    assert!(app.work.graph_export_hint().is_err());
    app.work.job = None;
    app.work.run.samples = Arc::new(app.work.run.samples[..1].to_vec());
    assert!(app.work.graph_export_hint().is_err());
}

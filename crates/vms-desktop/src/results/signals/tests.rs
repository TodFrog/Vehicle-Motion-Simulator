use super::*;
use crate::testkit::{App, pointer, texts};

// The graph body inside the minimum and normal workbench windows.
const SIZES: [Vec2; 2] = [vec2(574., 235.), vec2(901., 343.)];

fn draw(app: &mut App, area: Rect, events: Vec<Event>) -> FullOutput {
    app.window.frame(events, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            app.work.graphs(ui, area);
        });
    })
}

fn check_labels(out: &FullOutput, area: Rect) {
    let labels: Vec<_> = texts(out).collect();
    let layout = GraphLayout::new(area);
    for (i, &(name, r, clip)) in labels.iter().enumerate() {
        assert!(
            area.contains_rect(r) && clip.contains_rect(r),
            "{name} {r:?}"
        );
        for &(other, bounds, _) in &labels[..i] {
            assert!(!r.intersects(bounds), "{name} overlaps {other}");
        }
        // The marker and cursor can reach either end of either curve.
        assert!(
            !layout.chart.expand(5.).intersects(r),
            "{name} touches the cursor"
        );
    }
    for row in 0..2 {
        let lane = layout.lane(row);
        let mut ticks = Vec::new();
        for &(name, r, _) in &labels {
            if let Ok(number) = name.parse::<f64>()
                && lane.expand(5.).y_range().contains(r.center().y)
            {
                assert!(!ticks.contains(&number), "repeated tick {name}");
                ticks.push(number);
            }
        }
        assert!(
            ticks.iter().any(|&v| v < 0.) && ticks.iter().any(|&v| v > 0.),
            "{ticks:?}"
        );
    }
}

#[test]
fn compact_graph_labels_both_bounds_even_when_only_zero_is_on_the_grid() {
    let mut app = App::open(&["vms", "--preview"]);
    app.work.choices.channels = [Some(Signal::Vertical), Some(Signal::LeftLoad)];
    for (i, sample) in std::sync::Arc::make_mut(&mut app.work.run.samples)
        .iter_mut()
        .enumerate()
    {
        sample.obs.body_az_mps2 = if i == 0 { -4.1 } else { 3.3 };
        sample.obs.tire_fz_n[0] = if i == 0 { -0.29 } else { 0.60 };
    }
    let area = Rect::from_min_size(pos2(16., 16.), SIZES[0]);
    let out = draw(&mut app, area, vec![]);
    check_labels(&out, area);
    for tick in ["-4.7", "3.9", "-0.36", "0.67"] {
        assert!(texts(&out).any(|(s, _, _)| s == tick), "{tick}");
    }
    assert_eq!(texts(&out).filter(|&(s, _, _)| s == "0").count(), 2);
}

#[test]
fn flat_and_minutely_changing_traces_have_distinct_tick_labels() {
    let mut app = App::open(&["vms", "--preview"]);
    app.work.choices.channels = [Some(Signal::Vertical), Some(Signal::LeftLoad)];
    for (i, sample) in std::sync::Arc::make_mut(&mut app.work.run.samples)
        .iter_mut()
        .enumerate()
    {
        sample.obs.body_az_mps2 = 0.;
        sample.obs.tire_fz_n[0] = if i == 0 { -1.2e-10 } else { 1.3e-10 };
    }
    for size in SIZES {
        let area = Rect::from_min_size(pos2(16., 16.), size);
        let out = draw(&mut app, area, vec![]);
        check_labels(&out, area);
        assert!(texts(&out).any(|(s, _, _)| s == "0.5"));
    }
}

#[test]
fn labels_are_separate_even_with_small_accelerations_and_large_loads() {
    let mut app = App::open(&["vms", "--preview"]);
    app.work.choices.channels = [Some(Signal::Vertical), Some(Signal::LeftLoad)];
    let sample = &mut std::sync::Arc::make_mut(&mut app.work.run.samples)[0];
    sample.obs.tire_fz_n[0] = -1.25e7;
    for sample in std::sync::Arc::make_mut(&mut app.work.run.samples) {
        sample.obs.body_az_mps2 = -3.25e-9;
    }
    app.work.time = 0.;
    for size in SIZES {
        let area = Rect::from_min_size(pos2(16., 16.), size);
        let out = draw(&mut app, area, vec![]);
        let labels: Vec<_> = texts(&out).collect();
        for expected in ["그래프 내보내기", "0 s", "-3.2500e-9  m/s²", "-1.2500e7  N"] {
            assert!(labels.iter().any(|(s, _, _)| *s == expected), "{expected}");
        }
        check_labels(&out, area);
    }
}

#[test]
fn dragging_either_lane_pauses_and_reads_the_selected_sample() {
    let mut app = App::open(&["vms", "--preview"]);
    let second = app.work.recommended_signals()[1];
    app.work.choices.channels = [Some(Signal::Speed), None];
    assert_eq!(app.work.graph_signals(), [Signal::Speed, second]);
    for size in SIZES {
        let area = Rect::from_min_size(pos2(16., 16.), size);
        let layout = GraphLayout::new(area);
        draw(&mut app, area, vec![]);
        for row in 0..2 {
            let lane = layout.lane(row);
            let start = lane.center();
            let end = lane.right_center();
            app.work.playing = true;
            draw(
                &mut app,
                area,
                vec![Event::PointerMoved(start), pointer(start, true)],
            );
            let out = draw(&mut app, area, vec![Event::PointerMoved(end)]);
            check_labels(&out, area);
            assert!(!app.work.playing);
            assert_eq!(app.work.tick(), app.work.run.samples.len() - 1);
            let sample = app.work.run.samples.last().unwrap();
            let time = sample_time(sample.time_s, app.work.run.case.step_us);
            let speed = reading((Signal::Speed.row().at)(sample));
            assert!(texts(&out).any(|(s, _, _)| s == format!("현재  {time}")));
            assert!(texts(&out).any(|(s, _, _)| s == format!("{speed}  km/h")));
            draw(&mut app, area, vec![pointer(end, false)]);
        }
    }
}

#[test]
fn adjacent_submillisecond_samples_have_distinct_times() {
    assert_eq!(sample_time(0.0005, 500), "0.0005 s");
    assert_eq!(sample_time(0.00055, 50), "0.00055 s");
    assert_eq!(sample_time(0.000551, 1), "0.000551 s");
}

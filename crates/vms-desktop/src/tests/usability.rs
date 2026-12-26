//! First run, comparison, saved runs and batch controls at both window sizes.
use crate::{
    app::PRESETS,
    pages::Section,
    results::{Export, Tab},
    testkit::{App, Part, scroll, texts},
};
use eframe::egui::{Event, Key, Vec2, vec2};
use vms_compute::Backend;
use vms_vehicle::Method;

const SIZES: [Vec2; 2] = [vec2(1060., 680.), vec2(1500., 900.)];

#[test]
fn optional_preview_compares_without_a_record() {
    let mut t = App::sized(&["vms", "--preview"], SIZES[0], Part::Everything);
    t.window.ctx.set_pixels_per_point(1.25);
    t.settle();
    t.click_text("비교");
    t.click_text("비교 기준으로 저장");
    let base = t.work.run.case.clone();
    t.click_text("탄탄하게");
    std::thread::sleep(std::time::Duration::from_millis(220));
    t.frame(vec![]);
    t.finish();
    assert_eq!(t.work.pinned.as_ref().unwrap().case, base);
    assert_ne!(t.work.run.case, base);
    assert!(t.work.calculated() && t.work.run.run_id.is_none());
    assert!(t.sees("기준 교체"));
}

#[test]
fn exports_follow_recorded_signals_and_current_batch_independently() {
    for size in SIZES {
        let mut t = App::sized(&["vms", "--preview"], size, Part::Everything);
        assert!(
            t.work
                .export_hint(Export::Signals)
                .unwrap_err()
                .contains("임시")
        );
        assert!(t.work.export_hint(Export::Batch).is_err());
        t.click_text("여러 조건 비교");
        t.work.config.options.backend = Backend::Cpu;
        t.work.config.samples = [2, 2];
        t.click_text("배치 실행  F5");
        t.finish();
        assert!(t.work.run.run_id.is_none());
        assert!(t.work.export_hint(Export::Batch).is_ok());
        t.work.config.samples = [3, 2];
        assert!(t.work.export_hint(Export::Batch).is_err());
        t.work.config.samples = [2, 2];
        assert!(t.work.export_hint(Export::Batch).is_ok());
        let _job = t.hold_job(false);
        assert!(t.work.export_hint(Export::Batch).is_err());
    }
}

#[test]
fn batch_shortcut_is_distinct_from_single_button() {
    for size in SIZES {
        let mut t = App::sized(&["vms", "--fresh"], size, Part::Everything);
        t.click_text("여러 조건 비교");
        t.work.config.options.backend = Backend::Cpu;
        t.work.config.samples = [2, 2];
        assert!(t.sees("배치 실행  F5"));
        t.click_text("단일 시험 실행");
        t.finish();
        assert!(t.work.run.run_id.is_some() && t.work.results.is_none());
        assert_eq!(t.work.section, Section::Batch);
        t.key(Key::F5);
        t.finish();
        assert!(t.work.current_search().is_some());
        t.work.draft.method = Method::Rk4;
        t.work.edited();
        t.click_text("배치 실행  F5");
        assert!(!t.work.busy() && t.work.error.is_none());
        t.key(Key::F5);
        assert!(!t.work.busy() && t.work.error.as_ref().unwrap().contains("빠른 계산"));
    }
}

#[test]
fn invalid_input_and_pending_job_do_not_offer_ready_instructions() {
    for size in SIZES {
        let mut t = App::sized(&["vms", "--fresh"], size, Part::Everything);
        t.work.draft.input.speed_kmh = 900.;
        t.work.edited();
        t.settle();
        assert!(t.sees("진입 속도는 0~250 km/h로 지정하세요."));
        assert!(!t.sees("계산 대기") && !t.sees("실행 준비"));
        assert!(!t.texts().iter().any(|(s, _)| s.contains("이전 결과")));
        t.work.draft.input.speed_kmh = 30.;
        t.work.edited();
        t.key(Key::F5);
        t.finish();
        assert!(t.work.calculated());
        let _job = t.hold_job(false);
        assert!(!t.sees("실행 완료"));
    }
}

#[test]
fn comparison_keeps_the_record_across_edits() {
    for size in SIZES {
        let mut t = App::sized(&["vms", "--fresh"], size, Part::Everything);
        t.click_text("비교");
        assert!(t.sees("단일 시험을 실행한 뒤 비교 기준을 저장하세요."));
        t.key(Key::F5);
        t.finish();
        t.key(Key::Space);
        assert!(t.work.playing);
        t.click_text("비교 기준으로 저장");
        let id = t.work.run.run_id.clone().unwrap();
        t.click_text("탄탄하게");
        assert!(t.sees("비교 기준 유지 중 · 바꾼 조건으로 단일 시험을 실행하세요."));
        t.key(Key::F5);
        t.finish();
        assert_eq!(t.work.tab, Tab::Compare);
        assert_eq!(t.work.pinned.as_ref().unwrap().run_id.as_ref(), Some(&id));
        assert_ne!(t.work.run.run_id.as_ref(), Some(&id));
        assert!(t.sees("기준 교체"));
    }
}

#[test]
fn saved_runs_are_reachable_below_the_settings() {
    for size in SIZES {
        let mut t = App::sized(&["vms", "--fresh"], size, Part::Everything);
        t.key(Key::F5);
        t.finish();
        let older = t.work.run.run_id.clone();
        assert!(t.work.export_hint(Export::Signals).is_ok());
        if size.y < 800. {
            // Not among the few quick tests of a low window, but always in the full list.
            assert!(!t.sees("직선 제동"));
            t.click_text(&format!("전체 시나리오  {}", PRESETS.len()));
            t.work.choices.query = "brake-straight".into();
            t.settle();
        }
        t.click_text("직선 제동");
        assert_eq!(t.work.draft.case_id, "brake-straight");
        assert!(t.sees("직선 제동"));
        t.key(Key::F5);
        t.finish();
        t.click_text("왼쪽 방지턱");
        assert!(t.work.export_hint(Export::Signals).is_err());
        t.key(Key::F5);
        t.finish();
        let latest = t.work.run.run_id.clone();
        assert_eq!(t.work.history.runs.len(), 3);
        let heading = t
            .texts()
            .into_iter()
            .find(|(s, _)| s == "최근 실행")
            .unwrap()
            .1;
        t.click(((size.x * 0.158).max(176.) - 28., heading.center().y));
        t.settle();
        t.click_text("핸들과 페달");
        assert_eq!(t.work.section, Section::Wheel);
        let row = |app: &mut App, title: &str| {
            let frame = app.frame(vec![]);
            let y = texts(&frame)
                .find(|(s, _, _)| *s == "최근 실행")
                .unwrap()
                .1
                .bottom();
            texts(&frame)
                .find(|(s, r, clip)| s.ends_with(title) && r.top() > y && clip.contains_rect(*r))
                .unwrap_or_else(|| {
                    panic!(
                        "missing {title} at {size:?}: {:?}",
                        texts(&frame)
                            .filter(|(_, r, _)| r.top() > y && r.left() < 240.)
                            .collect::<Vec<_>>()
                    )
                })
                .1
                .center()
        };
        let pos = row(&mut t, "왼쪽 방지턱");
        t.click(pos);
        t.finish();
        assert!(t.work.from_history && t.work.run.run_id == latest);
        t.frame(vec![Event::PointerMoved(pos), scroll(-200.)]);
        for _ in 0..20 {
            t.frame(vec![]);
        }
        let pos = row(&mut t, "양쪽 방지턱");
        t.click(pos);
        t.finish();
        assert!(t.work.from_history && t.work.run.run_id == older);
        assert!(t.work.export_hint(Export::Signals).is_ok());
    }
}

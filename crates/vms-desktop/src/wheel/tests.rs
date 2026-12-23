use super::*;
use std::time::Instant;
use vms_wheel::Synthetic;

const WIDTH: f32 = 211.;

struct Rig {
    ctx: Context,
    device: Synthetic,
    panel: WheelPanel,
    /// Text and center of everything drawn in the last frame.
    texts: Vec<(String, Pos2)>,
    events: Vec<Event>,
    keep: bool,
    shelf: Shelf,
    time: f64,
}
impl Rig {
    fn new(settings: Settings) -> Self {
        let device = Synthetic::new([Some(0.5), Some(1.), Some(1.), None, None, None]);
        let ctx = Context::default();
        install(&ctx);
        let monitor = Monitor::new(Box::new(device.clone()));
        Self {
            ctx,
            device,
            panel: WheelPanel::with_monitor(settings, monitor),
            texts: Vec::new(),
            events: Vec::new(),
            keep: false,
            shelf: Shelf::new(None),
            time: 0.,
        }
    }
    fn frame(&mut self, input: Vec<egui::Event>) {
        self.time += 0.02;
        let raw = RawInput {
            screen_rect: Some(rect(0., 0., WIDTH, 1600.)),
            time: Some(self.time),
            events: input,
            ..RawInput::default()
        };
        let (panel, events) = (&mut self.panel, &mut self.events);
        let (keep, shelf) = (&mut self.keep, &mut self.shelf);
        let out = self.ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let used = ui
                    .scope(|ui| {
                        events.extend(panel.show(ui, Some(keep)));
                        assert_eq!(shelf.show(ui), None);
                    })
                    .response
                    .rect;
                assert!(used.width() <= WIDTH + 0.5, "{} > {WIDTH}", used.width());
            });
        });
        self.texts.clear();
        for clipped in out.shapes {
            if let egui::Shape::Text(t) = clipped.shape {
                let r = t.visual_bounding_rect();
                self.texts.push((t.galley.text().to_owned(), r.center()));
            }
        }
    }
    fn sees(&self, text: &str) -> bool {
        self.texts.iter().any(|(t, _)| t.contains(text))
    }
    fn until(&mut self, text: &str) {
        let start = Instant::now();
        loop {
            self.frame(vec![]);
            if self.sees(text) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "no {text:?} in {:?}",
                self.texts
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn click(&mut self, text: &str) {
        self.frame(vec![]);
        let found = self.texts.iter().find(|(t, _)| t == text);
        let pos = found
            .unwrap_or_else(|| panic!("no {text:?} in {:?}", self.texts))
            .1;
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
    }
    fn open(&mut self) {
        self.frame(vec![]);
        self.click("장치 찾기");
        self.until("합성 입력 (실물 아님)");
        self.click("합성 입력 (실물 아님): 시험용 핸들");
        self.until("신호 수신 중");
    }
    /// Move an axis and wait until the panel has drawn the new value.
    fn put(&mut self, axis: Axis, value: f64) {
        self.device.set(axis, value);
        let start = Instant::now();
        while self
            .panel
            .monitor
            .status()
            .raw
            .and_then(|r| r[axis as usize])
            != Some(value)
        {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(1));
        }
        self.frame(vec![]);
    }
    fn calibrate(&mut self) {
        self.click("안내에 따라 보정");
        self.click("이 동작 완료");
        for (axis, values) in [
            (Axis::X, &[0.][..]),
            (Axis::X, &[1., 0.5]),
            (Axis::Y, &[0.]),
        ] {
            for &v in values {
                self.put(axis, v);
            }
            self.click("이 동작 완료");
        }
        self.put(Axis::Y, 1.);
        self.put(Axis::Z, 0.);
        self.click("이 동작 완료");
        self.put(Axis::Z, 1.);
    }
}

#[test]
fn an_absent_device_is_never_shown_as_connected() {
    let mut rig = Rig::new(Settings::default());
    rig.device.connect(false);
    rig.frame(vec![]);
    assert!(rig.sees("USB 핸들을 연결한 뒤"));
    rig.click("장치 찾기");
    rig.until("응답하는 장치가 없습니다.");
    assert!(!rig.sees("신호 수신 중") && !rig.sees("기록 시작"));
}

#[test]
fn guided_calibration_then_a_recording_then_unplugging() {
    let mut rig = Rig::new(Settings::default());
    rig.open();
    assert!(rig.sees("먼저 핸들과 페달을 보정하세요."));
    rig.calibrate();
    assert!(matches!(rig.events[..], [Event::SettingsChanged]));
    let saved = rig.panel.settings().calibration.unwrap();
    assert_eq!((saved.steering.left, saved.steering.right), (0., 1.));
    rig.events.clear();

    rig.click("기록 시작");
    rig.until("기록 중");
    rig.put(Axis::X, 0.);
    rig.put(Axis::Y, 0.);
    rig.click("기록 끝내기");
    rig.until("마지막 기록");
    let [Event::Recorded(recording, false)] = &rig.events[..] else {
        panic!("{:?}", rig.events)
    };
    let last = recording.samples.last().unwrap();
    assert_eq!((last.steering, last.throttle, last.brake), (1., 1., 0.));
    assert!(recording.synthetic && recording.samples[0].time_s == 0.);

    rig.device.connect(false);
    rig.until("연결이 끊어졌습니다");
    assert!(!rig.sees("신호 수신 중") && !rig.sees("기록 시작"));
}

#[test]
fn saved_settings_are_reused_and_manual_edits_wait_for_confirmation() {
    let mut rig = Rig::new(Settings::default());
    rig.open();
    rig.calibrate();
    let settings = rig.panel.settings().clone();

    let mut rig = Rig::new(settings.clone());
    rig.open();
    rig.until("브레이크");
    rig.click("직접 설정");
    rig.click("좌우 반전");
    assert_eq!(rig.panel.settings(), &settings);
    rig.click("변경 취소");
    assert_eq!(rig.panel.settings(), &settings);
    rig.click("직접 설정");
    rig.click("좌우 반전");
    rig.click("이 설정 사용");
    let s = rig.panel.settings().calibration.unwrap().steering;
    assert_eq!((s.left, s.right), (1., 0.));
    assert!(matches!(rig.events[..], [Event::SettingsChanged]));
}

#[test]
fn combined_pedals_can_be_chosen_by_hand() {
    let mut rig = Rig::new(Settings::default());
    rig.open();
    rig.click("직접 설정");
    rig.click("두 페달이 한 축을 함께 사용");
    rig.frame(vec![]);
    assert!(rig.sees("구분할 수 없습니다."));
    rig.click("이 설정 사용");
    let pedals = rig.panel.settings().calibration.unwrap().pedals;
    assert!(matches!(pedals, Pedals::Combined { axis: Axis::Y, .. }));
}

#[test]
fn the_saving_choice_is_fixed_when_the_recording_starts() {
    let mut rig = Rig::new(Settings::default());
    rig.open();
    rig.calibrate();
    rig.events.clear();
    assert!(rig.sees("직접 저장한 기록만"));
    rig.click("기록을 이 PC에 보관");
    rig.frame(vec![]);
    assert!(rig.keep && rig.sees("CSV 파일로 저장합니다."));
    rig.click("기록 시작");
    rig.until("끝나면 이 PC에 보관합니다.");
    assert!(!rig.sees("기록을 이 PC에 보관"));
    rig.put(Axis::X, 0.);
    rig.click("기록 끝내기");
    rig.until("마지막 기록");
    let Some(Event::Recorded(recording, true)) = rig.events.pop() else {
        panic!("{:?}", rig.events)
    };
    rig.shelf.record(recording, false).unwrap();
    rig.frame(vec![]);
    assert!(rig.sees("기록 1 (") && rig.sees("앱을 끄면 사라집니다."));
    // Without a folder there is no button to save into it.
    assert!(!rig.sees("이 PC에 보관합니다.") && rig.sees("합성 입력입니다."));
}

#[test]
fn a_hidden_recorder_can_drain_a_disconnect_and_close_without_another_panel_frame() {
    let mut rig = Rig::new(Settings::default());
    rig.open();
    rig.calibrate();
    rig.click("기록을 이 PC에 보관");
    rig.click("기록 시작");
    rig.until("끝나면 이 PC에 보관합니다.");
    rig.put(Axis::X, 0.);
    rig.device.connect(false);
    let ctx = Context::default();
    let start = Instant::now();
    let r = loop {
        if let Some(Event::Recorded(r, true)) = rig.panel.poll(&ctx) {
            break r;
        }
        assert!(start.elapsed() < Duration::from_secs(4));
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(r.end, End::SignalLost);
    assert!(r.samples.len() >= 2);
    assert!(rig.panel.finish().is_none());
}

#[test]
fn closing_during_a_take_delivers_it_exactly_once() {
    let mut rig = Rig::new(Settings::default());
    rig.open();
    rig.calibrate();
    rig.click("기록 시작");
    rig.until("기록 중");
    rig.put(Axis::X, 0.);
    let Some(Event::Recorded(r, false)) = rig.panel.finish() else {
        panic!()
    };
    assert!(r.samples.len() >= 2);
    assert_eq!(r.end, End::Stopped);
    assert!(rig.panel.finish().is_none());
}

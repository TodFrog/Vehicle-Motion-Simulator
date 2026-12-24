//! Shared tools of the UI tests: a window that exists only in memory and the whole application in
//! it. Nothing here opens a native window or a file dialog, and the application is only told about
//! the folder of the test, never about the settings, the garage and the wheel files of the user.
mod cli;
pub mod dump;
pub mod gpu;
pub mod saved;
mod screens;
pub use saved::{VERSIONS, copied};

use crate::{
    app::Workbench,
    args::Args,
    ui, work,
    workspace::paths::{self, Paths},
};
use clap::Parser;
use eframe::egui::{
    self, CentralPanel, Context, Event, Frame, FullOutput, Id, Key, Modifiers, MouseWheelUnit,
    PointerButton, Pos2, RawInput, Rect, Shape, Vec2, ViewportCommand, ViewportEvent, ViewportId,
    vec2,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

/// A window without a screen. Its clock moves by the same step in every frame, so equal input
/// always gives equal output.
pub struct Window {
    pub ctx: Context,
    pub size: Vec2,
    /// Time between two frames, s.
    pub step: f64,
    /// The application has let the window close.
    pub closed: bool,
    /// The next frame carries a request to close the window.
    close: bool,
    clock: f64,
}

/// With the fonts and the style of the application.
pub fn context() -> Context {
    let ctx = Context::default();
    ui::theme::install(&ctx, &paths::font_folder());
    ctx
}

impl Window {
    pub fn new(size: Vec2) -> Self {
        Self {
            ctx: context(),
            size,
            step: 1. / 60.,
            closed: false,
            close: false,
            clock: 0.,
        }
    }
    /// Lets time pass, for example so that the next click is not half of a double click.
    pub fn wait(&mut self, seconds: f64) {
        self.clock += seconds;
    }
    pub fn input(&mut self, events: Vec<Event>) -> RawInput {
        self.clock += self.step;
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.clock),
            events,
            ..RawInput::default()
        };
        if self.close {
            let window = input.viewports.entry(ViewportId::ROOT).or_default();
            window.events.push(ViewportEvent::Close);
        }
        input
    }
    /// Like the native window, it closes in a frame with a request that the application does not
    /// cancel. The application itself asks through the same request, one frame later.
    pub fn frame(&mut self, events: Vec<Event>, draw: impl FnMut(&Context)) -> FullOutput {
        let input = self.input(events);
        let out = self.ctx.run(input, draw);
        let sent = |command| {
            let window = out.viewport_output.get(&ViewportId::ROOT);
            window.is_some_and(|w| w.commands.contains(&command))
        };
        self.closed |= self.close && !sent(ViewportCommand::CancelClose);
        self.close = sent(ViewportCommand::Close);
        out
    }
    pub fn focused(&self) -> Option<Id> {
        self.ctx.memory(|m| m.focused())
    }
}

/// The primary button at this place. Move the pointer there first.
pub fn pointer(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

pub fn key(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

/// Every text of the frame with its bounds and the area it is clipped to.
pub fn texts(out: &FullOutput) -> impl Iterator<Item = (&str, Rect, Rect)> {
    out.shapes.iter().filter_map(|s| match &s.shape {
        Shape::Text(t) => Some((t.galley.text(), t.visual_bounding_rect(), s.clip_rect)),
        _ => None,
    })
}

#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Everything,
    /// The settings column alone, across the whole window.
    Inspector,
}

/// The application with its own empty folder.
pub struct App {
    pub window: Window,
    pub work: Workbench,
    pub part: Part,
    pub dir: tempfile::TempDir,
}

impl App {
    pub fn open(argv: &[&str]) -> Self {
        Self::sized(argv, vec2(1500., 900.), Part::Everything)
    }
    pub fn sized(argv: &[&str], size: Vec2, part: Part) -> Self {
        Self::start(argv, size, part, tempfile::tempdir().unwrap())
    }
    /// With the files of a user: `user` holds the settings, the garage and the wheel files.
    pub fn with_files(argv: &[&str], dir: tempfile::TempDir) -> Self {
        fs::create_dir_all(dir.path().join("user")).unwrap();
        Self::start(argv, vec2(1500., 900.), Part::Everything, dir)
    }
    fn start(argv: &[&str], size: Vec2, part: Part, dir: tempfile::TempDir) -> Self {
        let window = Window::new(size);
        let mut app = Self {
            work: start(&window.ctx, argv, dir.path()),
            window,
            part,
            dir,
        };
        app.settle();
        app
    }
    /// Close the application and start it again in the same window and folder.
    pub fn restart(&mut self, argv: &[&str]) {
        self.work = start(&self.window.ctx, argv, self.dir.path());
    }
    /// Opens or closes the details of the present settings page.
    pub fn details(&mut self, open: bool) {
        self.work.choices.open[self.work.section] = open;
    }
    pub fn frame(&mut self, events: Vec<Event>) -> FullOutput {
        let (work, part) = (&mut self.work, self.part);
        self.window.frame(events, |ctx| show(work, part, ctx))
    }
    /// The first frames of a new page still find out their sizes.
    pub fn settle(&mut self) {
        for _ in 0..3 {
            self.frame(vec![]);
        }
    }
    /// Until the present job is over. Needs the whole application, which collects the result.
    pub fn finish(&mut self) {
        assert!(self.part == Part::Everything);
        let start = Instant::now();
        while self.work.busy() {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "UI job timed out"
            );
            std::thread::sleep(Duration::from_millis(3));
            self.frame(vec![]);
        }
        assert!(self.work.error.is_none(), "{:?}", self.work.error);
        self.frame(vec![]);
    }

    /// Puts a job for the present input in place. It ends when its result is sent.
    pub fn hold_job(&mut self, preview: bool) -> mpsc::Sender<Result<work::Output, String>> {
        let (job, end) = work::Job::held(preview, &self.work.draft, self.work.setup());
        self.work.job = Some(job);
        end
    }
    /// The close button of the window.
    pub fn close(&mut self) {
        self.window.close = true;
        self.frame(vec![]);
    }
    pub fn sees(&mut self, text: &str) -> bool {
        self.texts().iter().any(|(t, _)| t.trim() == text)
    }
    pub fn click(&mut self, pos: impl Into<Pos2>) -> FullOutput {
        let pos = pos.into();
        self.frame(vec![Event::PointerMoved(pos), pointer(pos, true)]);
        self.frame(vec![pointer(pos, false)])
    }
    /// Clicks the first visible text that reads exactly `text`.
    pub fn click_text(&mut self, text: &str) -> FullOutput {
        let texts = self.texts();
        let found = texts.iter().find(|(t, _)| t.trim() == text);
        let (_, area) = found.unwrap_or_else(|| panic!("{text} is not visible: {texts:?}"));
        self.click(area.center())
    }
    /// Visible texts with their bounds.
    pub fn texts(&mut self) -> Vec<(String, Rect)> {
        let out = self.frame(vec![]);
        texts(&out)
            .filter(|(_, r, clip)| clip.intersects(*r))
            .map(|(text, r, _)| (text.to_owned(), r))
            .collect()
    }
    pub fn key(&mut self, key: Key) {
        self.press(key, Modifiers::NONE);
    }
    pub fn press(&mut self, code: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![key(code, pressed, modifiers)]);
        }
    }
    /// Turns the mouse wheel over the middle of the window.
    pub fn wheel(&mut self, y: f32) {
        let pos = (0.5 * self.window.size).to_pos2();
        self.frame(vec![Event::PointerMoved(pos), scroll(y)]);
    }
    /// Focus after each press of Tab, for one round through everything that takes it.
    pub fn round(&mut self, modifiers: Modifiers) -> Vec<Id> {
        let mut seen = Vec::new();
        for _ in 0..400 {
            self.press(Key::Tab, modifiers);
            let Some(id) = self.window.focused() else {
                continue;
            };
            if seen.first() == Some(&id) {
                return seen;
            }
            seen.push(id);
        }
        panic!("the focus never came back to the first field");
    }
}

pub fn scroll(y: f32) -> Event {
    Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0., y),
        modifiers: Modifiers::NONE,
    }
}

pub fn show(work: &mut Workbench, part: Part, ctx: &Context) {
    if part == Part::Everything {
        return work.show(ctx);
    }
    CentralPanel::default()
        .frame(Frame::NONE)
        .show(ctx, |ui| work.inspector(ui, ctx.screen_rect()));
}

fn start(ctx: &Context, argv: &[&str], dir: &Path) -> Workbench {
    let mut args = Args::parse_from(argv);
    args.runs_dir = dir.join("runs");
    let paths = Paths::new(Some(dir.join("user")).filter(|d| d.exists()), &args);
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    Workbench::new(&cc, &args, paths).unwrap()
}

/// Reads a file that holds a single case and refuses one with an experiment.
pub fn read_case(path: &Path) -> vms_runner::Result<vms_runner::full::Case> {
    use vms_runner::full;
    full::parse(&vms_runner::read_file(path, full::CASE_LIMIT)?)
}

/// A made-up drive: straight on, then a little to the left.
pub fn driver() -> vms_lab::experiment::Driver {
    use vms_lab::experiment::{Driver, Pedals};
    Driver {
        samples: vec![
            Pedals::default(),
            Pedals {
                time_s: 15.,
                steering: 0.001,
                ..Default::default()
            },
        ],
        steer_scale_deg: 17.,
        max_brake_nm: 1700.,
        ..Driver::default()
    }
}

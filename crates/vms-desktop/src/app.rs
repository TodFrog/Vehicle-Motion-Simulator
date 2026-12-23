//! Native workbench shell. An edited draft never relabels a completed trace.
use crate::{
    pages::Section,
    results::Tab,
    scene::{Scene, View},
    signals::Signal,
    ui::{icons::*, names, theme::*, widgets::*},
    work::{self, Job, Output, Request, Run, Search, SweepConfig, dialogs},
    workspace::{
        messages,
        preferences::{Panel, Studio},
        scenario_edits,
    },
};
use eframe::egui::*;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use vms_runner::full::scenarios;
pub use vms_runner::full::scenarios::ALL as PRESETS;
use vms_runner::{self as runner, full::Case};
use vms_vehicle::{Method, Track};

mod draft;
mod exit;
mod files;
mod footer;
mod header;
mod inspector;
mod jobs;
mod playback;
mod shortcuts;
mod sidebar;
mod startup;
mod transport;
mod viewport;
mod wheel;
mod windows;
pub(crate) use exit::Exit;
pub use startup::views;

pub struct Workbench {
    pub equipment: crate::workspace::equipment::Equipment,
    pub map_editor: crate::map_editor::Editor,
    pub from_history: bool,
    pub garage: crate::garage::Garage,
    pub movie: crate::movie::Movie,
    pub(crate) replay_map: crate::map_editor::Replay,
    pub draft: Case,
    pub setup: Arc<work::Setup>,
    pub initial: Case,
    pub run: Run,
    pub pinned: Option<Box<Run>>,
    pub studio: Studio,
    pub config: SweepConfig,
    pub results: Option<Box<Search>>,
    pub root: PathBuf,
    pub tab: Tab,
    pub section: Section,
    pub time: f64,
    pub rate: f64,
    pub playing: bool,
    pub looping: bool,
    pub error: Option<String>,
    pub log: VecDeque<String>,
    pub job: Option<Job>,
    pub history: Vec<(String, String)>,
    pub adapter: String,
    pub selected_preset: Option<usize>,
    pub load_files: bool,
    pub show_help: bool,
    pub(crate) scene: Scene,
    pub(crate) view: View,
    last_frame: Instant,
    first_frame: bool,
    pub(crate) exit: Exit,
    message: String,
    dragging_since: Option<Instant>,
    pub(crate) pose_pending: bool,
    requested_run: Option<Section>,
}

#[cfg(test)]
pub fn preset(i: usize) -> Case {
    scenarios::apply(&PRESETS[i], &scenario_edits::base()).expect("verified built-in test")
}
impl Workbench {
    pub(crate) fn has_trace(&self) -> bool {
        // A valid run always includes the initial and at least one later sample.
        self.run.samples.len() > 1
    }
    pub fn calculated(&self) -> bool {
        self.has_trace() && !self.equipment.dirty && self.draft == self.run.case
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn note(&mut self, s: impl Into<String>) {
        self.message = s.into();
        self.log.push_front(self.message.clone());
        self.log.truncate(80);
    }
    pub fn fail(&mut self, e: impl ToString) {
        let message = e.to_string();
        self.note(message.clone());
        self.error = Some(message);
    }

    pub fn recommended_signals(&self) -> [Signal; 2] {
        let case = &self.run.case;
        if let Some(channels) = Signal::for_scenario(case) {
            return channels;
        }
        let c = &case.input;
        if c.controls.brake_nm > 0.
            || c.controls.front_drive_nm != 0.
            || c.controls.rear_drive_nm != 0.
            || c.controls.program.is_some_and(|p| p.pedal > 0.)
        {
            [Signal::Longitudinal, Signal::Speed]
        } else if c.controls.front_steer_deg != 0. || c.controls.rear_steer_deg != 0. {
            [Signal::Lateral, Signal::YawRate]
        } else if c.road.track == Track::Both && self.run.case.terrain.is_none() {
            [Signal::Vertical, Signal::Pitch]
        } else {
            [Signal::Vertical, Signal::Roll]
        }
    }
    pub fn current_search(&self) -> Option<&Search> {
        self.results.as_deref().filter(|result| {
            !self.setup.active() && result.case_input == self.draft && result.config == self.config
        })
    }
    /// A question, a picker or an editor is open. Shortcuts and automatic previews wait for it.
    pub(crate) fn input_taken(&self) -> bool {
        self.exit == Exit::Asking
            || self.studio.panel.is_some()
            || self.garage.is_open()
            || self.map_editor.editor_open()
            || self.equipment.panel.editor_open()
    }
    /// What a frame does before it is drawn.
    fn process(&mut self, ctx: &Context) {
        let dt = self.last_frame.elapsed().as_secs_f64();
        self.last_frame = Instant::now();
        self.poll_job(ctx, dt);
        self.follow_edits(ctx);
        self.first_frame = false;
        self.shortcuts(ctx);
        self.play(ctx, dt);
    }
    pub fn show(&mut self, ctx: &Context) {
        self.process(ctx);
        self.poll_wheel(ctx);
        self.poll_exit(ctx);
        self.refresh_validation();
        self.movie_keys(ctx);
        CentralPanel::default()
            .frame(Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                let s = ui.max_rect();
                let (w, h) = (s.width(), s.height());
                if self.movie.expanded {
                    self.show_movie(ui, s);
                    return;
                }
                let left = (w * 0.158).clamp(176., 250.);
                let right = (w * 0.221).clamp(280., 352.);
                let top = 58.;
                let foot = 29.;
                let body = h - top - foot;
                let signals = (body * 0.491).clamp(244., 626.).min(body - 274.);
                let center = w - left - right;
                let scene_h = body - signals - 49.;
                let p = ui.painter().clone();
                let header = rect(0., 0., w, top);
                let footer = rect(0., h - foot, w, foot);
                let presets = rect(0., top, left, body);
                let settings = rect(w - right, top, right, body);
                let stage = rect(left, top, center, scene_h);
                let timeline = rect(left, stage.bottom(), center, 49.);
                let analysis = rect(left, timeline.bottom(), center, signals);
                for a in [header, presets, settings, timeline] {
                    box_fill(&p, a, PANEL);
                }
                box_fill(&p, footer, RAISED);
                self.header(ui, header);
                self.sidebar(ui, presets);
                if self.section != Section::World {
                    self.equipment.panel.hide_editor();
                }
                if self.section != Section::Map {
                    self.map_editor.hide_editor();
                }
                self.inspector(ui, settings);
                self.viewport(ui, stage);
                self.transport(ui, timeline);
                self.analysis(ui, analysis);
                self.footer(ui, footer);
                for x in [left, w - right] {
                    line(&p, pos2(x, top), pos2(x, h - foot), BORDER);
                }
                for y in [top, h - foot] {
                    line(&p, pos2(0., y), pos2(w, y), BORDER);
                }
            });
        self.pickers(ctx);
        self.garage_window(ctx);
        self.confirm_exit(ctx);
        self.submit_run(ctx);
        self.error_window(ctx);
        self.help_window(ctx);
    }
}

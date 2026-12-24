//! What the application remembers between two starts, in one settings file, and the choices that
//! belong to no single test. No selection is merged into a file or a replay.
use crate::{
    pages::{Open, Section},
    pickers::Panel,
    results::signals::Signal,
    work::SweepConfig,
    workspace::{json_file, scenario_edits::ScenarioEdits},
};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
use vms_runner::{
    self as runner,
    full::{Case, scenarios::ALL},
};
use vms_vehicle::{Input, Method, Params};

/// The settings file has two fields for the pages with open details, in this order. The details of
/// a page that is in neither are closed at every start.
pub const TEST_PAGES: [Section; 4] = [
    Section::Experiment,
    Section::Vehicle,
    Section::Controls,
    Section::Batch,
];
pub const EQUIPMENT_PAGES: [Section; 3] = [Section::World, Section::Computer, Section::Wheel];

/// A new field needs `#[serde(default)]`. Without it, every file of an earlier version would be
/// set aside.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    format: u32,
    scenario: String,
    params: Params,
    speed_kmh: f64,
    step_us: u32,
    duration_us: u32,
    method: String,
    seed: u64,
    edits: ScenarioEdits,
    config: SweepConfig,
    detail: [bool; 4],
    #[serde(default)]
    channels: [Option<Signal>; 2],
    #[serde(default)]
    keep_edits: Option<bool>,
    #[serde(default)]
    equipment: super::equipment::Saved,
    #[serde(default)]
    auto_preview: bool,
}

/// Everything in the settings file that is no part of the draft, and what the pickers show.
#[derive(Default)]
pub struct Choices {
    /// As it is in the settings file. The present one is `Workbench::equipment`.
    pub stored_equipment: super::equipment::Saved,
    pub panel: Option<Panel>,
    pub channels: [Option<Signal>; 2],
    /// Of the pages in `TEST_PAGES` and `EQUIPMENT_PAGES` the settings file keeps this as well.
    pub open: Open,
    pub group: Option<&'static str>,
    pub query: String,
    pub loading_record: bool,
    pub invalid: bool,
    pub keep_edits: bool,
    pub named_error: Option<String>,
    pub search_preset: Option<usize>,
    pub last_custom: Option<usize>,
    pub profile_plot: bool,
    pub auto_preview: bool,
    pub edits: ScenarioEdits,
    path: Option<PathBuf>,
}

impl Choices {
    pub fn reset_edits(&mut self) {
        self.edits.clear();
        self.channels = [None; 2];
        self.open = Open::default();
        self.named_error = None;
        self.group = None;
        self.last_custom = None;
        self.keep_edits = true;
        self.query.clear();
    }
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            keep_edits: true,
            ..Default::default()
        }
    }

    /// An unsupported or damaged file is preserved before a fresh workspace
    /// can replace it. Never truncate an earlier backup or a user file.
    pub fn discard_invalid(&mut self) {
        let path = self.path.take().filter(|path| {
            fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) && json_file::back_up(path)
        });
        *self = Self {
            path,
            invalid: true,
            keep_edits: true,
            ..Default::default()
        };
    }
    pub fn recovery_message(&self) -> &'static str {
        if self.path.is_some() {
            "기존 설정을 별도 백업으로 보존하고 기본 시험을 열었습니다."
        } else {
            "설정 백업을 만들 수 없습니다. 이번에는 Ctrl+S로 시험을 저장하세요."
        }
    }
    pub fn load(&mut self) -> Option<(Case, usize, SweepConfig)> {
        let path = self.path.clone()?;
        // Migrate a valid 0.4 workspace without overwriting the old file.
        let source = if path.exists() {
            path.clone()
        } else if path.ends_with("workbench-v3.json")
            && path.with_file_name("workbench-v2.json").exists()
        {
            path.with_file_name("workbench-v2.json")
        } else if path.ends_with("workbench-v2.json") || path.ends_with("workbench-v3.json") {
            path.with_file_name("workbench-v1.json")
        } else {
            return None;
        };
        if !source.exists() {
            return None;
        }
        let loaded = (|| {
            let bytes = runner::read_file(&source, vms_lab::session::SESSION_LIMIT).ok()?;
            // Every field by name, here and in `save`, so that a new one cannot be forgotten.
            let Preferences {
                format,
                scenario,
                params,
                speed_kmh,
                step_us,
                duration_us,
                method,
                seed,
                edits,
                config,
                detail,
                channels,
                keep_edits,
                equipment,
                auto_preview,
            } = serde_json::from_slice(&bytes).ok()?;
            if format != 1 || !edits.is_known() {
                return None;
            }
            let i = ALL.iter().position(|s| s.id == scenario)?;
            let mut c = Case {
                params,
                step_us,
                duration_us,
                method: Method::parse(&method)?,
                seed,
                ..Case::default()
            };
            c.input.speed_kmh = speed_kmh;
            // Validate the source before asking a procedural generator to use it.
            c.input.road.height_m = 0.;
            c.validate().ok()?;
            self.edits = edits;
            let (_, c) = self.edits.resolve(i, &c).ok()?;
            c.validate().ok()?;
            self.open.set(TEST_PAGES, detail);
            self.open.set(EQUIPMENT_PAGES, equipment.details);
            self.stored_equipment = equipment;
            self.auto_preview = auto_preview;
            self.channels = channels;
            self.keep_edits = keep_edits.unwrap_or(true);
            self.last_custom = Some(i);
            Some((c, i, config))
        })();
        if loaded.is_none() && path == source {
            self.discard_invalid();
        }
        loaded
    }

    /// This start keeps its settings.
    pub fn has_file(&self) -> bool {
        self.path.is_some()
    }

    pub fn save(&self, i: usize, draft: &Case, config: &SweepConfig) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let &Case {
            params,
            input:
                Input {
                    speed_kmh,
                    // The edited ones are in `edits`, by test.
                    road: _,
                    controls: _,
                },
            step_us,
            duration_us,
            seed,
            method,
            // Both come from the test.
            case_id: _,
            terrain: _,
        } = draft;
        let data = Preferences {
            format: 1,
            scenario: ALL[i].id.into(),
            params,
            speed_kmh,
            step_us,
            duration_us,
            method: method.id().into(),
            seed,
            edits: self.edits.clone(),
            config: config.clone(),
            detail: self.open.get(TEST_PAGES),
            channels: self.channels,
            keep_edits: Some(self.keep_edits),
            equipment: self.stored_equipment.clone(),
            auto_preview: self.auto_preview,
        };
        let bytes = serde_json::to_vec(&data)?;
        // Do not let nonfinite input in a different, unfinished test poison the next launch.
        if bytes.len() as u64 > vms_lab::session::SESSION_LIMIT {
            return Err(std::io::Error::other("Workspace exceeds the load limit"));
        }
        let _: Preferences = serde_json::from_slice(&bytes)?;
        json_file::replace(path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        pages::{Extra, PAGES},
        workspace::scenario_edits::base,
    };
    use vms_vehicle::{VehicleKind, catalog::Design};

    #[test]
    fn save_twice_reload_and_revisit_edited_tests() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings").join("workbench-v3.json");
        let mut choices = Choices {
            path: Some(path.clone()),
            auto_preview: true,
            channels: [Some(Signal::RollRate), None],
            keep_edits: false,
            ..Choices::default()
        };
        choices.open.set(TEST_PAGES, [true, false, false, true]);
        let mut base = base();
        base.params = Design::standard(VehicleKind::Suv).params();
        base.params.sprung_mass_kg += 38.;
        base.step_us = 500;
        base.duration_us = 4_700_000;
        base.input.speed_kmh = 37.;
        base.method = Method::Rk4;
        base.seed = u64::MAX - 1;
        let (first, mut bump) = choices.edits.resolve(0, &base).unwrap();
        bump.input.road.height_m = 0.037;
        choices.edits.remember(Some(0), &bump, &first);
        let config = SweepConfig {
            samples: [4, 6],
            scale: [0.6, 1.1],
            ..Default::default()
        };
        choices.save(0, &bump, &config).unwrap();
        let (initial, mut turn) = choices.edits.resolve(3, &bump).unwrap();
        turn.input.controls.front_steer_deg = 1.75;
        choices.edits.remember(Some(3), &turn, &initial);
        choices.save(3, &turn, &config).unwrap();
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        let mut again = Choices {
            path: Some(path),
            ..Default::default()
        };
        let (loaded, i, stored) = again.load().unwrap();
        assert_eq!(i, 3);
        assert_eq!(config, stored);
        assert_eq!(again.open, choices.open);
        assert_eq!(again.channels, choices.channels);
        assert!(again.auto_preview);
        assert_eq!(again.keep_edits, choices.keep_edits);
        assert_eq!(loaded, turn);
        assert_eq!(again.edits.resolve(0, &loaded).unwrap().1, bump);
        for i in 0..ALL.len() {
            let (_, next) = again.edits.resolve(i, &loaded).unwrap();
            assert_eq!(next.params, base.params);
            assert_eq!(next.input.speed_kmh, base.input.speed_kmh);
            assert_eq!(next.method, base.method);
            assert_eq!(next.step_us, base.step_us);
            assert_eq!(next.duration_us, base.duration_us);
            assert_eq!(next.seed, base.seed);
        }
    }

    #[test]
    fn the_details_of_every_page_are_kept() {
        for page in PAGES.iter().filter(|page| page.extra != Extra::MapEditor) {
            let kept = TEST_PAGES.iter().chain(&EQUIPMENT_PAGES);
            let times = kept.filter(|kept| **kept == page.id).count();
            assert_eq!(times, 1, "{}", page.menu);
        }
    }

    #[test]
    fn damaged_or_unknown_preferences_are_kept_and_saving_recovers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workbench-v3.json");
        for (index, bytes) in [b"{bad".as_slice(), br#"{"format":2}"#]
            .into_iter()
            .enumerate()
        {
            fs::write(&path, bytes).unwrap();
            let mut choices = Choices {
                path: Some(path.clone()),
                ..Default::default()
            };
            assert!(choices.load().is_none());
            assert!(choices.invalid && choices.has_file() && choices.edits.is_empty());
            assert_eq!(fs::read(&path).unwrap(), bytes);
            let backup = path.with_extension(format!("backup-{}.json", index + 1));
            choices.save(0, &base(), &SweepConfig::default()).unwrap();
            assert_eq!(fs::read(&backup).unwrap(), bytes);
            assert!(choices.load().is_some());
            assert_eq!(fs::read(&backup).unwrap(), bytes);
        }
    }
}

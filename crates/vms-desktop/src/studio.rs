//! The built-in tests share a vehicle and a clock. Only local road and command
//! edits follow a scenario. No selection is merged into a file or a replay.
use crate::{
    Args,
    app::{Section, Tab, Workbench},
    charts::Signal,
    work::{Request, SweepConfig},
};
use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use vms_runner::{
    self as runner,
    full::{
        Case,
        scenarios::{self, ALL, Scenario},
    },
};
use vms_vehicle::{
    Controls, Params, Road, VehicleKind,
    catalog::{self, Design},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Vehicles,
    Scenarios,
    Solver,
    Reset,
}

pub fn method_name(method: &str) -> &'static str {
    if method == "rk4" {
        "정밀 비교"
    } else {
        "빠른 계산"
    }
}
pub fn base() -> Case {
    Case {
        params: Design::standard(VehicleKind::Sedan).params(),
        duration_us: 6_000_000,
        ..Case::default()
    }
}
/// The kernel stores this multiplier with the tire data. For a driver, grip
/// belongs to the road, so choosing a vehicle must not reset or flag it.
pub fn vehicle_edits(design: Design, current: &Params) -> Vec<&'static str> {
    let mut base = design.params();
    base.mu = current.mu;
    if current.aero.is_some() {
        base.aero = Some(design.aero());
    }
    catalog::edited_fields(&base, current)
}
pub fn startup(args: &Args) -> runner::Result<(Case, usize)> {
    let mut c = base();
    let invalid = |msg| runner::Error::new(2, "INVALID_INPUT", "selection", msg);
    if args.vehicle.as_deref() == Some("ioniq5") {
        c.params = vms_vehicle::ioniq5();
    } else if let Some(id) = &args.vehicle {
        let kind = VehicleKind::ALL
            .into_iter()
            .find(|kind| kind.id() == id)
            .ok_or_else(|| invalid("차종 ID를 확인하세요. vms catalog --json"))?;
        c.params = Design::standard(kind).params();
    }
    let i = if let Some(id) = &args.scenario {
        let i = ALL
            .iter()
            .position(|test| test.id == id)
            .ok_or_else(|| invalid("시험 ID를 확인하세요. vms catalog --json"))?;
        c.input.speed_kmh = ALL[i].speed_kmh;
        c.duration_us = ALL[i].duration_us;
        i
    } else {
        0
    };
    Ok((scenarios::apply(&ALL[i], &c)?, i))
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Edits {
    road: Option<Road>,
    controls: Option<Controls>,
}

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
    edits: BTreeMap<String, Edits>,
    config: SweepConfig,
    detail: [bool; 4],
    #[serde(default)]
    channels: [Option<Signal>; 2],
    #[serde(default)]
    keep_edits: Option<bool>,
    #[serde(default)]
    equipment: crate::cockpit::Saved,
    #[serde(default)]
    auto_preview: bool,
}

#[derive(Default)]
pub struct Studio {
    pub preferences: crate::cockpit::Saved,
    pub panel: Option<Panel>,
    pub channels: [Option<Signal>; 2],
    pub detail: [bool; 4],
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
    edits: BTreeMap<String, Edits>,
    path: Option<PathBuf>,
}

impl Studio {
    pub fn reset_edits(&mut self) {
        self.edits.clear();
        self.channels = [None; 2];
        self.detail = [false; 4];
        self.named_error = None;
        self.group = None;
        self.last_custom = None;
        self.keep_edits = true;
        self.query.clear();
    }
    pub fn new(args: &Args) -> Self {
        let private = !cfg!(test)
            && !args.fresh
            && args.capture.is_none()
            && args.case.is_none()
            && args.case_path.is_none()
            && args.run_id.is_none()
            && args.scenario.is_none()
            && args.vehicle.is_none()
            && args.exercise.is_none();
        let path = if private {
            std::env::var_os("LOCALAPPDATA").map(|root| {
                PathBuf::from(root)
                    .join("VehicleMotionSim")
                    .join("workbench-v3.json")
            })
        } else {
            None
        };
        Self {
            path,
            keep_edits: true,
            ..Default::default()
        }
    }

    fn remember(&mut self, selected: Option<usize>, draft: &Case, initial: &Case) {
        let Some(i) = selected else { return };
        let e = Edits {
            road: (draft.terrain.is_none() && draft.input.road != initial.input.road)
                .then_some(draft.input.road),
            controls: (draft.input.controls != initial.input.controls)
                .then_some(draft.input.controls),
        };
        if e == Edits::default() {
            self.edits.remove(ALL[i].id);
        } else {
            self.edits.insert(ALL[i].id.to_owned(), e);
        }
    }

    /// Returns both the current scenario's untouched baseline and the edited case.
    fn resolve(&self, i: usize, common: &Case) -> runner::Result<(Case, Case)> {
        let initial = scenarios::apply(&ALL[i], common)?;
        let mut next = initial.clone();
        if let Some(e) = self.edits.get(ALL[i].id) {
            if next.terrain.is_none()
                && let Some(r) = e.road
            {
                next.input.road = r;
            }
            if let Some(c) = e.controls {
                next.input.controls = c;
            }
        }
        Ok((initial, next))
    }
    /// An unsupported or damaged file is preserved before a fresh workspace
    /// can replace it. Never truncate an earlier backup or a user file.
    pub fn discard_invalid(&mut self) {
        let path = self.path.take().filter(|path| {
            let Ok(meta) = fs::symlink_metadata(path) else {
                return false;
            };
            if !meta.is_file() {
                return false;
            }
            for i in 1..=1024 {
                let backup = path.with_extension(format!("backup-{i}.json"));
                match fs::hard_link(path, backup) {
                    Ok(()) => return true,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(_) => return false,
                }
            }
            false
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
            let p: Preferences = serde_json::from_slice(&bytes).ok()?;
            if p.format != 1 || p.edits.keys().any(|key| scenarios::find(key).is_none()) {
                return None;
            }
            let i = ALL.iter().position(|s| s.id == p.scenario)?;
            let mut c = Case {
                params: p.params,
                step_us: p.step_us,
                duration_us: p.duration_us,
                method: p.method,
                seed: p.seed,
                ..Case::default()
            };
            c.input.speed_kmh = p.speed_kmh;
            // Validate the source before asking a procedural generator to use it.
            c.input.road.height_m = 0.;
            c.validate().ok()?;
            self.edits = p.edits;
            let (_, c) = self.resolve(i, &c).ok()?;
            c.validate().ok()?;
            self.preferences = p.equipment;
            self.auto_preview = p.auto_preview;
            self.detail = p.detail;
            self.channels = p.channels;
            self.keep_edits = p.keep_edits.unwrap_or(true);
            self.last_custom = Some(i);
            Some((c, i, p.config))
        })();
        if loaded.is_none() && path == source {
            self.discard_invalid();
        }
        loaded
    }

    fn save(
        &self,
        path: &Path,
        i: usize,
        draft: &Case,
        config: &SweepConfig,
    ) -> std::io::Result<()> {
        let data = Preferences {
            format: 1,
            scenario: ALL[i].id.into(),
            params: draft.params,
            speed_kmh: draft.input.speed_kmh,
            step_us: draft.step_us,
            duration_us: draft.duration_us,
            method: draft.method.clone(),
            seed: draft.seed,
            edits: self.edits.clone(),
            config: config.clone(),
            detail: self.detail,
            channels: self.channels,
            keep_edits: Some(self.keep_edits),
            equipment: self.preferences.clone(),
            auto_preview: self.auto_preview,
        };
        let bytes = serde_json::to_vec(&data)?;
        // Do not let nonfinite input in a different, unfinished test poison the next launch.
        if bytes.len() as u64 > vms_lab::session::SESSION_LIMIT {
            return Err(std::io::Error::other("Workspace exceeds the load limit"));
        }
        let _: Preferences = serde_json::from_slice(&bytes)?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp)?;
        let result = (|| {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

impl Workbench {
    pub fn active_scenario(&self) -> Option<&'static Scenario> {
        self.selected_preset.map(|i| &ALL[i])
    }
    pub fn remember_scenario(&mut self) {
        self.studio
            .remember(self.selected_preset, &self.draft, &self.initial);
    }
    pub fn save_preferences(&mut self) {
        if self.studio.path.is_none()
            || self.selected_preset.is_none()
            || self.studio.named_error.is_some()
            || self.draft.validate().is_err()
        {
            return;
        }
        self.remember_scenario();
        if self.setup.active() && self.setup.lab.validate(&self.draft).is_err() {
            return;
        }
        self.studio.preferences = self.rig.snapshot(&self.setup);
        if let (Some(path), Some(i)) = (self.studio.path.as_deref(), self.selected_preset)
            && let Err(e) = self.studio.save(path, i, &self.draft, &self.config)
        {
            eprintln!("Could not save workbench preferences: {e}");
        }
    }
    pub fn select_scenario(&mut self, ctx: &Context, index: usize) {
        if self.busy() {
            return;
        }
        self.remember_scenario();
        match self.studio.resolve(index, &self.draft) {
            Ok((initial, next)) => {
                self.initial = initial;
                self.draft = next;
                self.selected_preset = Some(index);
                if ![0, 1, 3, 4].contains(&index) && ALL[index].id != "lane-double" {
                    self.studio.last_custom = Some(index);
                }
                self.studio.panel = None;
                self.studio.named_error = None;
                self.playing = false;
                self.error = None;
                self.time = if self.draft.input.road.height_m.abs() > 0. {
                    0.48
                } else {
                    0.85
                };
                self.detach_trace();
                if self.draft.validate().is_ok() {
                    self.stage_or_preview(ctx);
                } else {
                    self.note("설정은 유지했습니다. 입력 확인에서 조건을 조정하세요.");
                }
            }
            Err(e) => self.fail(e),
        }
    }
    /// Update generated amplitudes only while the commands are automatic.
    pub fn rebuild(&mut self) {
        let Some(i) = self.selected_preset else {
            return;
        };
        self.remember_scenario();
        if !(1..=1_000).contains(&self.draft.step_us) || !(1..=40_000).contains(&self.draft.ticks())
        {
            return;
        }
        let mut neutral = self.draft.input;
        neutral.road = Road {
            height_m: 0.,
            ..Default::default()
        };
        neutral.controls = Controls::default();
        if vms_vehicle::validate(&self.draft.params, &neutral, self.draft.step_us).is_err() {
            return;
        }
        match self.studio.resolve(i, &self.draft) {
            Ok((initial, next)) => {
                self.initial = initial;
                self.draft = next;
                self.studio.named_error = None;
            }
            Err(e) => self.studio.named_error = Some(e.to_string()),
        }
    }

    pub fn choose_design(&mut self, mut next: Design, keep_edits: bool) {
        if self.busy() {
            return;
        }
        if next.variant.is_some() && next.check().is_err() {
            next.variant = None;
        }
        if let Err(e) = next.check() {
            self.fail(e);
            return;
        }
        let mut target = next.params();
        let current = &self.draft.params;
        target.aero = current.aero.map(|_| next.aero());
        let mut params = if let Some(old) = current.design
            && keep_edits
        {
            let mut source = old.params();
            source.aero = current.aero.map(|_| old.aero());
            catalog::rebase(&source, current, &target)
        } else {
            target
        };
        params.mu = current.mu;
        if current
            .design
            .is_none_or(|d| d.kind != next.kind || d.variant != next.variant)
            || (!keep_edits && next.variant.is_none())
        {
            self.clear_vehicle_name();
        }
        self.draft.params = params;
        self.studio.panel = None;
        self.rebuild();
        self.edited();
    }
    pub fn compare_solver(&mut self, ctx: &Context) {
        if self.busy() {
            return;
        }
        if let Some(problem) = self.studio.named_error.clone() {
            self.fail(problem);
            return;
        }
        if !self.calculated() {
            self.note("현재 조건으로 계산을 마친 뒤 비교하세요.");
            return;
        }
        let mut other = self.run.case.clone();
        other.method = if other.method == "ros2w" {
            "rk4"
        } else {
            "ros2w"
        }
        .into();
        if let Err(e) = other.validate() {
            self.fail(format!(
                "이 조건에서는 두 계산 방법을 비교할 수 없습니다. {}\n{}",
                issue(&other, &e),
                e
            ));
            return;
        }
        self.pinned = Some(Box::new(self.run.clone()));
        self.draft = other;
        self.tab = Tab::Compare;
        self.section = Section::Experiment;
        self.studio.panel = None;
        self.start(ctx, Request::Preview);
    }
}

pub fn issue(c: &Case, e: &runner::Error) -> String {
    if !(1..=1000).contains(&c.step_us) {
        return "계산 간격은 1~1,000 µs로 지정하세요.".into();
    }
    if !c.duration_us.is_multiple_of(c.step_us) || !(1..=40_000).contains(&c.ticks()) {
        return format!(
            "시험 시간은 간격의 정수 배로, 최대 {:.3}초까지 가능합니다.",
            c.step_us as f64 * 0.04
        );
    }
    if !(0.0..=250.0).contains(&c.input.speed_kmh) {
        return "진입 속도는 0~250 km/h로 지정하세요.".into();
    }
    let msg = e.message.to_lowercase();
    if msg.contains("rk4") || msg.contains("reference") {
        return "정밀 비교의 안정 범위를 벗어납니다. 속도를 낮추거나 빠른 계산을 선택하세요."
            .into();
    }
    if msg.contains("grip") {
        return "마찰이 너무 작습니다. 접지력 또는 좌우 마찰 배율을 확인하세요.".into();
    }
    if msg.contains("step") || msg.contains("stabil") {
        return "이 조건은 계산 간격을 더 잘게 하거나 속도를 낮춰야 합니다.".into();
    }
    if msg.contains("brake") {
        return "제동 세기 또는 제동 파형과 시간을 확인하세요.".into();
    }
    match e.path.as_deref().unwrap_or("").split('/').nth(1) {
        Some("controls") => "조향 또는 가감속 값이 사용 범위를 벗어납니다.",
        Some("road") => "노면의 높이, 길이와 계산 간격을 확인하세요.",
        Some("vehicle") => "차량 제원이 사용 범위를 벗어납니다. 세부 설정에서 확인하세요.",
        _ => "현재 입력을 계산하기 어렵습니다. 세부 설정에서 범위를 확인하세요.",
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_twice_reload_and_revisit_edited_tests() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings").join("workbench-v3.json");
        let mut studio = Studio {
            detail: [true, false, false, true],
            auto_preview: true,
            channels: [Some(Signal::RollRate), None],
            keep_edits: false,
            ..Studio::default()
        };
        let mut base = base();
        base.params = Design::standard(VehicleKind::Suv).params();
        base.params.sprung_mass_kg += 38.;
        base.step_us = 500;
        base.duration_us = 4_700_000;
        base.input.speed_kmh = 37.;
        base.method = "rk4".into();
        base.seed = u64::MAX - 1;
        let (first, mut bump) = studio.resolve(0, &base).unwrap();
        bump.input.road.height_m = 0.037;
        studio.remember(Some(0), &bump, &first);
        let config = SweepConfig {
            samples: [4, 6],
            scale: [0.6, 1.1],
            ..Default::default()
        };
        studio.save(&path, 0, &bump, &config).unwrap();
        let (initial, mut turn) = studio.resolve(3, &bump).unwrap();
        turn.input.controls.front_steer_deg = 1.75;
        studio.remember(Some(3), &turn, &initial);
        studio.save(&path, 3, &turn, &config).unwrap();
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        let mut again = Studio {
            path: Some(path),
            ..Default::default()
        };
        let (loaded, i, stored) = again.load().unwrap();
        assert_eq!(i, 3);
        assert_eq!(config, stored);
        assert_eq!(again.detail, studio.detail);
        assert_eq!(again.channels, studio.channels);
        assert!(again.auto_preview);
        assert_eq!(again.keep_edits, studio.keep_edits);
        assert_eq!(loaded, turn);
        assert_eq!(again.resolve(0, &loaded).unwrap().1, bump);
        for i in 0..ALL.len() {
            let (_, next) = again.resolve(i, &loaded).unwrap();
            assert_eq!(next.params, base.params);
            assert_eq!(next.input.speed_kmh, base.input.speed_kmh);
            assert_eq!(next.method, base.method);
            assert_eq!(next.step_us, base.step_us);
            assert_eq!(next.duration_us, base.duration_us);
            assert_eq!(next.seed, base.seed);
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
            let mut studio = Studio {
                path: Some(path.clone()),
                ..Default::default()
            };
            assert!(studio.load().is_none());
            assert!(studio.invalid && studio.path.is_some() && studio.edits.is_empty());
            assert_eq!(fs::read(&path).unwrap(), bytes);
            let backup = path.with_extension(format!("backup-{}.json", index + 1));
            studio
                .save(&path, 0, &base(), &SweepConfig::default())
                .unwrap();
            assert_eq!(fs::read(&backup).unwrap(), bytes);
            assert!(studio.load().is_some());
            assert_eq!(fs::read(&backup).unwrap(), bytes);
        }
    }
}

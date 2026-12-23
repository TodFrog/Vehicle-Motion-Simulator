//! Calibration and driving records, kept apart from scenarios and test files.
//! Records stay in the list until the application closes. They reach the disk
//! only when the user asks for it, always as new files. Nothing is deleted.
use super::*;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use vms_lab::{
    experiment::{Driver, Pedals},
    session,
};
use vms_wheel::Settings;

const FORMAT: u32 = 1;
const CONFIG_LIMIT: u64 = 64 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored<T> {
    format: u32,
    value: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kind {
    #[default]
    Complete,
    Cut,
    Synthetic,
}
impl Kind {
    const ALL: [Self; 3] = [Self::Complete, Self::Cut, Self::Synthetic];
    fn suffix(self) -> &'static str {
        ["", "-cut", "-test"][self as usize]
    }
    fn note(self) -> Option<&'static str> {
        match self {
            Self::Complete => None,
            Self::Cut => Some("연결이 끊기기 전까지의 기록입니다."),
            Self::Synthetic => Some("장치가 아닌 연습용 합성 입력입니다."),
        }
    }
}

struct Entry {
    /// Number within the shelf, or the name of a file opened elsewhere.
    name: Result<u32, String>,
    kind: Kind,
    /// Read from `file` when first selected.
    driver: Option<Arc<Driver>>,
    file: Option<PathBuf>,
    /// Some file already holds these samples.
    saved: bool,
    problem: Option<String>,
}
impl Entry {
    fn title(&self) -> String {
        let name = match &self.name {
            Ok(n) => format!("기록 {n}"),
            Err(name) => name.clone(),
        };
        match &self.driver {
            Some(d) => format!(
                "{name} ({:.1}초)",
                d.samples.last().map_or(0., |s| s.time_s)
            ),
            None => name,
        }
    }
}

pub struct Shelf {
    root: Option<PathBuf>,
    calibration: Option<Settings>,
    auto: bool,
    entries: Vec<Entry>,
    selected: Option<usize>,
}

impl Shelf {
    /// `root` is the folder itself. Without one, everything stays in memory.
    /// Only reads; the folder is created by the first save.
    pub fn new(root: Option<PathBuf>) -> Self {
        let read = root.as_deref();
        let mut entries: Vec<_> = read.map(files).unwrap_or_default();
        entries.sort_by_key(|(n, _, _)| *n);
        Self {
            calibration: read.and_then(|r| load(&r.join("calibration.json")).ok().flatten()),
            auto: read
                .and_then(|r| load(&r.join("options.json")).ok().flatten())
                .unwrap_or(false),
            entries: entries
                .into_iter()
                .map(|(n, kind, file)| Entry {
                    name: Ok(n),
                    kind,
                    driver: None,
                    file: Some(file),
                    saved: true,
                    problem: None,
                })
                .collect(),
            selected: None,
            root,
        }
    }

    pub fn calibration(&self) -> Option<Settings> {
        self.calibration.clone()
    }
    /// The old file stays in place unless the new one is complete.
    pub fn save_calibration(&mut self, settings: &Settings) -> Result<(), String> {
        let root = self.folder()?;
        store(&root.join("calibration.json"), settings)?;
        self.calibration = Some(settings.clone());
        Ok(())
    }

    /// False in runs that must not touch the user's folder.
    pub fn is_local(&self) -> bool {
        self.root.is_some()
    }
    /// The user chose to keep every finished record on this computer.
    pub fn auto(&self) -> bool {
        self.auto && self.is_local()
    }
    pub fn set_auto(&mut self, auto: bool) -> Result<(), String> {
        self.auto = auto;
        store(&self.folder()?.join("options.json"), &auto)
    }

    /// Add a finished recording. `keep` is the choice shown when it started.
    /// On an error the record is still in the list if it is usable at all.
    pub fn record(&mut self, r: Recording, keep: bool) -> Result<&'static str, String> {
        if r.samples.len() < 2 {
            return Err("기록이 너무 짧습니다. 다시 기록하세요.".into());
        }
        let kind = match (r.synthetic, r.end) {
            (true, _) => Kind::Synthetic,
            (_, End::SignalLost) => Kind::Cut,
            _ => Kind::Complete,
        };
        let samples = r.samples.into_iter().map(|s| Pedals {
            time_s: s.time_s,
            steering: s.steering,
            throttle: s.throttle,
            brake: s.brake,
        });
        self.push(
            Driver {
                samples: samples.collect(),
                ..Driver::default()
            },
            kind,
        );
        let last = self.entries.len() - 1;
        self.selected = Some(last);
        if keep {
            self.save(last)?;
            return Ok("운전 기록을 이 PC에 보관했습니다.");
        }
        Ok("운전 기록을 목록에 추가했습니다.")
    }

    /// Open a CSV from anywhere. The file itself is left alone.
    pub fn import(&mut self, path: &Path) -> Result<(), String> {
        let driver = session::read_driver(path)?;
        let name = path.file_stem().unwrap_or(path.as_os_str());
        self.entries.push(Entry {
            name: Err(name.to_string_lossy().into_owned()),
            kind: Kind::Complete,
            driver: Some(Arc::new(driver)),
            file: None,
            saved: true,
            problem: None,
        });
        self.selected = Some(self.entries.len() - 1);
        Ok(())
    }

    /// Take back a driver that a test no longer uses, including its scaling.
    pub fn put_back(&mut self, driver: Driver, select: bool) {
        let same = self.entries.iter().position(|e| {
            e.driver
                .as_ref()
                .is_some_and(|d| d.samples == driver.samples)
        });
        let i = match same {
            Some(i) => {
                self.entries[i].driver = Some(Arc::new(driver));
                i
            }
            None => {
                self.push(driver, Kind::Complete);
                self.entries.len() - 1
            }
        };
        if select {
            self.selected = Some(i);
        }
    }

    pub fn selected(&self) -> Option<Arc<Driver>> {
        self.entries.get(self.selected?)?.driver.clone()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn unsaved(&self) -> usize {
        self.unsaved_from(0)
    }
    /// Without the first entries of the list. New ones are always added at its end.
    pub fn unsaved_from(&self, first: usize) -> usize {
        self.entries[first..].iter().filter(|e| !e.saved).count()
    }

    pub fn keep_all(&mut self) -> Result<(), String> {
        for i in 0..self.entries.len() {
            if !self.entries[i].saved {
                self.save(i)?;
            }
        }
        Ok(())
    }

    /// Write the selected record to a new file chosen by the user.
    pub fn export(&mut self, path: &Path) -> Result<(), String> {
        let entry = self.selected.and_then(|i| self.entries.get_mut(i));
        let entry = entry.ok_or("기록을 먼저 선택하세요.")?;
        let driver = entry.driver.as_ref().ok_or("기록을 먼저 선택하세요.")?;
        session::write_driver(path, driver)?;
        entry.saved = true;
        Ok(())
    }

    /// Record list and the state of the selected one. Returns a failed save.
    pub fn show(&mut self, ui: &mut Ui) -> Option<String> {
        if self.entries.is_empty() {
            note(ui, "아직 기록이 없습니다.", SOFT);
            return None;
        }
        let mut pick = self.selected;
        let title = pick.map_or("기록 선택".into(), |i| self.entries[i].title());
        ComboBox::from_id_salt("shelf")
            .width(ui.available_width() - 8.)
            .truncate()
            .selected_text(title)
            .show_ui(ui, |ui| {
                for (i, entry) in self.entries.iter().enumerate().rev() {
                    ui.selectable_value(&mut pick, Some(i), entry.title());
                }
            });
        if pick != self.selected {
            self.select(pick);
        }
        let selected = self.selected?;
        let entry = &self.entries[selected];
        if let Some(problem) = &entry.problem {
            note(ui, "이 기록 파일을 읽지 못했습니다.", BAD);
            note(ui, problem, SOFT);
            return None;
        }
        if let Some(text) = entry.kind.note() {
            note(ui, text, SOFT);
        }
        if entry.saved {
            return None;
        }
        note(ui, "아직 저장하지 않았습니다. 앱을 끄면 사라집니다.", BAD);
        if self.is_local() && wide(ui, "이 PC에 보관", true) {
            return self.save(selected).err();
        }
        None
    }

    fn select(&mut self, pick: Option<usize>) {
        self.selected = pick;
        let Some(entry) = pick.and_then(|i| self.entries.get_mut(i)) else {
            return;
        };
        if let (None, Some(file)) = (&entry.driver, &entry.file) {
            match session::read_driver(file) {
                Ok(d) => {
                    entry.driver = Some(Arc::new(d));
                    entry.problem = None;
                }
                Err(e) => entry.problem = Some(e),
            }
        }
    }

    fn push(&mut self, driver: Driver, kind: Kind) {
        let last = self.entries.iter().filter_map(|e| e.name.as_ref().ok());
        self.entries.push(Entry {
            name: Ok(last.max().map_or(1, |n| n.saturating_add(1))),
            kind,
            driver: Some(Arc::new(driver)),
            file: None,
            saved: false,
            problem: None,
        });
    }

    fn save(&mut self, i: usize) -> Result<(), String> {
        let folder = self.folder()?.join("recordings");
        let entry = &self.entries[i];
        let Some(driver) = entry.driver.clone() else {
            return Ok(());
        };
        // Another window may have used the number since this list was read.
        let taken = |n: u32| {
            files(self.root.as_deref().unwrap_or(Path::new("")))
                .iter()
                .any(|(used, _, _)| *used == n)
                || self
                    .entries
                    .iter()
                    .enumerate()
                    .any(|(j, e)| j != i && e.name == Ok(n))
        };
        let mut n = *entry.name.as_ref().unwrap_or(&1);
        while taken(n) {
            n = n.checked_add(1).ok_or("기록 번호가 너무 큽니다.")?;
        }
        fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let file = folder.join(format!("drive-{n:04}{}.csv", entry.kind.suffix()));
        session::write_driver(&file, &driver)?;
        let entry = &mut self.entries[i];
        entry.name = Ok(n);
        entry.file = Some(file);
        entry.saved = true;
        Ok(())
    }

    fn folder(&self) -> Result<&Path, String> {
        self.root
            .as_deref()
            .ok_or_else(|| "이번 실행에서는 이 PC에 저장하지 않습니다.".into())
    }
}

/// Records written by this shelf. Other files in the folder are ignored.
fn files(root: &Path) -> Vec<(u32, Kind, PathBuf)> {
    let Ok(dir) = fs::read_dir(root.join("recordings")) else {
        return Vec::new();
    };
    dir.flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let stem = name.strip_prefix("drive-")?.strip_suffix(".csv")?;
            let digits = stem.bytes().take_while(u8::is_ascii_digit).count();
            let kind = Kind::ALL
                .into_iter()
                .find(|k| k.suffix() == &stem[digits..])?;
            Some((stem[..digits].parse().ok()?, kind, e.path()))
        })
        .collect()
}

/// `Ok(None)` when there is no file, an error when it cannot be understood.
fn load<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    if let Err(e) = fs::symlink_metadata(path)
        && e.kind() == ErrorKind::NotFound
    {
        return Ok(None);
    }
    let bytes = vms_runner::read_file(path, CONFIG_LIMIT).map_err(|e| e.to_string())?;
    let stored: Stored<T> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if stored.format != FORMAT {
        return Err(format!("unknown format {}", stored.format));
    }
    Ok(Some(stored.value))
}

/// Replace a settings file in one step. A file that this version cannot read
/// is kept under a backup name first.
fn store<T: Serialize + DeserializeOwned>(path: &Path, value: &T) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    let bytes = serde_json::to_vec(&Stored {
        format: FORMAT,
        value,
    })
    .map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(text)?;
    }
    if load::<T>(path).is_err() {
        let kept = (1..=1024).any(|i| {
            let backup = path.with_extension(format!("backup-{i}.json"));
            fs::hard_link(path, backup).is_ok()
        });
        if !kept {
            return Err("읽을 수 없는 기존 설정 파일을 백업하지 못했습니다.".into());
        }
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp = path.with_extension(format!("{}-{nonce}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp).map_err(text)?;
    let written = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        // Only the temporary file made above.
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vms_wheel::{Sample, Synthetic};

    fn recording(steering: f64, end: End) -> Recording {
        Recording {
            samples: [0., 0.004917, 0.0098]
                .map(|time_s| Sample {
                    time_s,
                    steering,
                    throttle: 0.7,
                    brake: 0.1,
                })
                .to_vec(),
            end,
            synthetic: false,
        }
    }
    fn settings() -> Settings {
        use vms_wheel::Backend;
        let axes = [Some(0.5), Some(1.), Some(1.), None, None, None];
        Settings {
            calibration: Calibration::draft(&Synthetic::new(axes).scan()[0]),
        }
    }
    fn names(dir: &Path) -> Vec<String> {
        let mut out: Vec<_> = fs::read_dir(dir)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().into_string().unwrap())
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out
    }

    #[test]
    fn files_of_earlier_versions_come_back_byte_for_byte() {
        use crate::testkit::saved::{VERSIONS, copied};
        for version in VERSIONS {
            let dir = copied(version);
            let root = dir.path().join("user/wheel");
            let read = |name: &str| fs::read(root.join(name)).unwrap();
            let old = ["calibration.json", "options.json"].map(read);
            let mut shelf = Shelf::new(Some(root.clone()));
            let settings = shelf.calibration().unwrap();
            assert!(settings.calibration.is_some() && shelf.auto());
            shelf.save_calibration(&settings).unwrap();
            shelf.set_auto(true).unwrap();
            assert_eq!(["calibration.json", "options.json"].map(read), old);
            let kinds: Vec<_> = shelf.entries.iter().map(|e| e.kind).collect();
            assert_eq!(kinds, Kind::ALL);
            for i in 0..kinds.len() {
                shelf.select(Some(i));
                let copy = dir.path().join(format!("{i}.csv"));
                shelf.export(&copy).unwrap();
                let file = shelf.entries[i].file.clone().unwrap();
                assert_eq!(fs::read(copy).unwrap(), fs::read(file).unwrap());
            }
        }
    }

    #[test]
    fn calibration_survives_and_an_unreadable_file_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("wheel");
        let mut shelf = Shelf::new(Some(root.clone()));
        assert!(shelf.calibration().is_none() && !root.exists());
        shelf.save_calibration(&Settings::default()).unwrap();
        shelf.save_calibration(&settings()).unwrap();
        assert_eq!(
            Shelf::new(Some(root.clone())).calibration(),
            Some(settings())
        );
        assert_eq!(names(&root), ["calibration.json"]);

        fs::write(root.join("calibration.json"), "broken").unwrap();
        let mut shelf = Shelf::new(Some(root.clone()));
        assert!(shelf.calibration().is_none());
        shelf.save_calibration(&settings()).unwrap();
        let backup = fs::read_to_string(root.join("calibration.backup-1.json")).unwrap();
        assert_eq!(backup, "broken");
        assert_eq!(Shelf::new(Some(root)).calibration(), Some(settings()));
    }

    #[test]
    fn a_failed_save_is_reported_and_keeps_the_previous_value() {
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join("file");
        fs::write(&blocked, "user data").unwrap();
        let mut shelf = Shelf::new(Some(blocked.clone()));
        assert!(shelf.save_calibration(&settings()).is_err());
        assert!(shelf.calibration().is_none());
        assert!(shelf.record(recording(0., End::Stopped), true).is_err());
        assert!(shelf.selected().is_some() && !shelf.entries[0].saved);
        assert_eq!(fs::read_to_string(blocked).unwrap(), "user data");
        assert!(Shelf::new(None).save_calibration(&settings()).is_err());
    }

    #[test]
    fn records_reach_the_disk_only_by_choice_and_never_replace_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("wheel");
        let mut shelf = Shelf::new(Some(root.clone()));
        assert!(!shelf.auto());
        shelf.record(recording(0.1, End::Stopped), false).unwrap();
        assert!(!root.exists());
        shelf.record(recording(0.2, End::SignalLost), true).unwrap();
        assert_eq!(names(&root.join("recordings")), ["drive-0002-cut.csv"]);

        // A second window saves under the same number first.
        let mut other = Shelf::new(Some(root.clone()));
        other.record(recording(0.3, End::Stopped), true).unwrap();
        shelf.record(recording(0.4, End::Stopped), true).unwrap();
        assert_eq!(
            names(&root.join("recordings")),
            ["drive-0002-cut.csv", "drive-0003.csv", "drive-0004.csv"]
        );
        assert_eq!(shelf.entries.len(), 3);

        shelf.set_auto(true).unwrap();
        let mut again = Shelf::new(Some(root));
        assert!(again.auto() && again.selected().is_none());
        again.select(Some(0));
        assert_eq!(again.selected().unwrap().samples[0].steering, 0.2);
        assert_eq!(again.entries[0].kind, Kind::Cut);
    }

    #[test]
    fn saving_at_exit_keeps_the_selection_and_only_writes_unsaved_entries() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("wheel");
        let mut shelf = Shelf::new(Some(root.clone()));
        shelf.record(recording(0.1, End::Stopped), false).unwrap();
        shelf.record(recording(0.2, End::Stopped), true).unwrap();
        shelf.record(recording(0.3, End::Stopped), false).unwrap();
        shelf.select(Some(1));
        assert_eq!(shelf.unsaved(), 2);
        shelf.keep_all().unwrap();
        shelf.keep_all().unwrap();
        assert_eq!(shelf.unsaved(), 0);
        assert_eq!(shelf.selected().unwrap().samples[0].steering, 0.2);
        assert_eq!(names(&root.join("recordings")).len(), 3);
    }

    #[test]
    fn a_failed_save_at_exit_keeps_the_selection() {
        let dir = tempfile::tempdir().unwrap();
        // A file where the folder of the recordings has to be.
        fs::write(dir.path().join("recordings"), "").unwrap();
        let mut shelf = Shelf::new(Some(dir.path().into()));
        for steering in [0.1, 0.2, 0.3] {
            let made = shelf.record(recording(steering, End::Stopped), false);
            made.unwrap();
        }
        shelf.select(Some(1));
        shelf.keep_all().unwrap_err();
        assert_eq!(shelf.unsaved(), 3);
        assert_eq!(shelf.selected().unwrap().samples[0].steering, 0.2);
    }

    #[test]
    fn a_released_driver_returns_once_with_its_scaling() {
        let mut shelf = Shelf::new(None);
        shelf.record(recording(0.1, End::Stopped), false).unwrap();
        let mut used = (*shelf.selected().unwrap()).clone();
        shelf.record(recording(0.2, End::Stopped), false).unwrap();
        used.steer_scale_deg = 12.;
        shelf.put_back(used.clone(), true);
        assert_eq!(shelf.entries.len(), 2);
        assert_eq!(*shelf.selected().unwrap(), used);
        // One that came with a test file is added rather than dropped.
        used.samples[0].steering = 0.9;
        shelf.put_back(used, false);
        assert_eq!(shelf.entries.len(), 3);
        assert_eq!(shelf.selected().unwrap().steer_scale_deg, 12.);
    }

    #[test]
    fn csv_import_and_export_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.csv");
        let mut shelf = Shelf::new(None);
        shelf.record(recording(0.1, End::Stopped), false).unwrap();
        shelf.export(&path).unwrap();
        assert!(shelf.entries[0].saved);
        let first = shelf.selected().unwrap();
        shelf.record(recording(0.2, End::Stopped), false).unwrap();
        assert!(shelf.export(&path).is_err() && !shelf.entries[1].saved);
        shelf.import(&path).unwrap();
        assert_eq!(shelf.selected().unwrap().samples, first.samples);
        assert_eq!(shelf.entries.len(), 3);
        let mut short = recording(0., End::Stopped);
        short.samples.truncate(1);
        assert!(shelf.record(short, true).is_err());
        assert_eq!(shelf.entries.len(), 3);
    }
}

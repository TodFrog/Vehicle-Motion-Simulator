//! The files of the user on this PC, and the fonts of Windows. Only here is it decided which files a
//! start may use. The rest of the application is handed its paths and never asks for them.
use crate::args::Args;
use std::path::PathBuf;

/// The folder of everything below. Only `native::run` asks for it: every test hands in its own.
pub fn user_folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|v| PathBuf::from(v).join("VehicleMotionSim"))
}

pub fn font_folder() -> PathBuf {
    let windows = std::env::var_os("WINDIR").map_or_else(|| "C:\\Windows".into(), PathBuf::from);
    windows.join("Fonts")
}

/// This start neither reads nor writes what is `None`.
#[derive(Debug, Default, PartialEq)]
pub struct Paths {
    pub settings: Option<PathBuf>,
    pub garage: Option<PathBuf>,
    pub wheel: Option<PathBuf>,
}

impl Paths {
    pub fn new(user: Option<PathBuf>, args: &Args) -> Self {
        let scripted = args.fresh || args.capture.is_some() || args.exercise.is_some();
        let Some(user) = user.filter(|_| !scripted) else {
            return Self::default();
        };
        // A start with a chosen test leaves the settings of the last session alone.
        let chosen = args.case.is_some()
            || args.case_path.is_some()
            || args.run_id.is_some()
            || args.scenario.is_some()
            || args.vehicle.is_some();
        Self {
            settings: (!chosen).then(|| user.join("workbench-v3.json")),
            garage: Some(user.join("garage")),
            wheel: Some(user.join("wheel")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn a_start_only_gets_the_files_it_may_use() {
        let paths = |rest: &[&str]| {
            let argv = std::iter::once("VMS-Desktop").chain(rest.iter().copied());
            Paths::new(Some("user".into()), &Args::parse_from(argv))
        };
        let all = paths(&[]);
        assert_eq!(all.settings, Some("user/workbench-v3.json".into()));
        assert_eq!(all.garage, Some("user/garage".into()));
        assert_eq!(all.wheel, Some("user/wheel".into()));
        assert_eq!(paths(&["--preview", "--panel", "garage"]), all);
        let chosen: [&[&str]; 5] = [
            &["test.json"],
            &["--case", "test.json"],
            &["--run-id", "run-1"],
            &["--scenario", "bump-left"],
            &["--vehicle", "suv"],
        ];
        for rest in chosen {
            let found = paths(rest);
            assert_eq!(found.settings, None, "{rest:?}");
            assert_eq!(
                (found.garage, found.wheel),
                (all.garage.clone(), all.wheel.clone())
            );
        }
        let scripted: [&[&str]; 3] = [
            &["--fresh"],
            &["--capture", "a.png"],
            &["--capture", "a.png", "--exercise", "run"],
        ];
        for rest in scripted {
            assert_eq!(paths(rest), Paths::default(), "{rest:?}");
        }
        assert_eq!(
            Paths::new(None, &Args::parse_from(["VMS-Desktop"])),
            Paths::default()
        );
    }
}

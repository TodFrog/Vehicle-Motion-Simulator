//! The command that the application copies gives the same files as a run in the application.
//!
//! The test follows the steps of the CLI through the libraries. With `VMS_CLI=<vms.exe>` it starts
//! that program instead: `cargo test --release -p vms-desktop same_files_as_the_cli`
use super::*;
use crate::work::Request;
use std::{
    io::Write,
    process::{Command, Stdio},
};
use vms_lab::{experiment, session};
use vms_runner::full;

/// The input inside the copied PowerShell command, and the name of the CLI command.
fn copied(app: &mut App) -> (String, &'static str) {
    let ctx = app.window.ctx.clone();
    app.work.copy_cli(&ctx);
    let out = app.frame(vec![]);
    let mut texts = out.platform_output.commands.iter().filter_map(|c| match c {
        egui::OutputCommand::CopyText(text) => Some(text),
        _ => None,
    });
    let text = texts.next().expect("a command").replace("''", "\0");
    let parts: Vec<_> = text.split('\'').collect();
    let command = ["lab", "run"]
        .into_iter()
        .find(|c| parts[4].contains(&format!(" {c} - ")));
    (
        parts[1].replace('\0', "'"),
        command.expect("a known command"),
    )
}

/// Runs the input like the CLI and returns the folder of the result.
fn run(command: &str, input: &str, root: &Path) -> PathBuf {
    if let Some(exe) = std::env::var_os("VMS_CLI") {
        let mut child = Command::new(exe)
            .args([command, "-", "--json", "--runs-dir"])
            .arg(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
    } else if command == "lab" {
        let session = session::Session::decode(input.as_bytes()).unwrap();
        let result = experiment::simulate(&session.case, &session.lab, || false).unwrap();
        session::save_run(root, &session, &result).unwrap();
    } else {
        let case = full::parse(input.as_bytes()).unwrap();
        full::run(root, &case, None, None).unwrap();
    }
    let mut runs = fs::read_dir(root).unwrap();
    let dir = runs.next().unwrap().unwrap().path();
    assert!(runs.next().is_none());
    dir
}

/// The files of a run, without the name of the run and without times.
fn contents(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap().map(|e| e.unwrap()) {
        let name = entry.file_name().into_string().unwrap();
        let bytes = || fs::read(entry.path()).unwrap();
        let bytes = match name.as_str() {
            "signals.csv" | "frames.jsonl" | "session.json" | "plan.json" | "profile.vmsroad" => {
                bytes()
            }
            "stats.json" => {
                let mut stats: serde_json::Value = serde_json::from_slice(&bytes()).unwrap();
                stats.as_object_mut().unwrap().remove("timing").unwrap();
                stats.to_string().into_bytes()
            }
            // The name of the run, checksums of the other files and times.
            "manifest.json" | "manifest.sha256" | "writer.lock" => continue,
            _ => panic!("unknown file {name}"),
        };
        out.push((name, bytes));
    }
    out.sort();
    out
}

#[test]
fn the_application_writes_the_same_files_as_the_cli() {
    let example = |name| format!("{}/../../examples/lab/{name}", env!("CARGO_MANIFEST_DIR"));
    let (follow, junction) = (example("follow.json"), example("junction.json"));
    let inputs: [&[&str]; 6] = [
        &[],
        &["--scenario", "lane-double"],
        &["--scenario", "rough-broken"],
        &["--vehicle", "ioniq5"],
        &[&follow],
        &[&junction],
    ];
    for argv in inputs {
        let argv: Vec<_> = ["VMS-Desktop"].iter().chain(argv).copied().collect();
        let mut app = App::open(&argv);
        // Changes that only this window knows
        app.work.draft.params.sprung_mass_kg += 12.5;
        app.work.draft.duration_us = 1_500_000;
        app.work.edited();
        let (input, command) = copied(&mut app);
        assert_eq!(command, if argv.len() == 2 { "lab" } else { "run" });
        app.work.start(&app.window.ctx, Request::Persist);
        app.finish();
        let id = app.work.run.run_id.clone().unwrap();
        let ours = contents(&app.work.root.join(id));
        let theirs = contents(&run(command, &input, &app.dir.path().join("cli")));
        assert!(ours.len() > 1);
        for (a, b) in ours.iter().zip(&theirs) {
            assert!(a == b, "{} differs for {argv:?}", a.0);
        }
        assert_eq!(ours.len(), theirs.len());
    }
}

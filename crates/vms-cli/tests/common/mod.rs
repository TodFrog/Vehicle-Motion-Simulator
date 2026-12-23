//! One temporary folder per test, in which the vms executable runs.
#![allow(dead_code)] // Every test file uses its own part of this.

use serde_json::{Value, json};
use std::fmt::Debug;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

pub const BUMP: &str = include_str!("../../../../examples/quarter/bump.json");
pub const REPLAY: &str = include_str!("../../../../examples/quarter/replay.json");
pub const DAT: &str = include_str!("../../../../examples/quarter/synthetic.dat");
pub const MAP: &str = include_str!("../../../../examples/quarter/text.map.json");
pub const HEADER: &str = "time_s,road_z_m,body_z_m,body_vz_mps,wheel_z_m,wheel_vz_mps,body_az_mps2,wheel_az_mps2,susp_compression_m,tire_fz_n";
pub const ADVANCED: &str = include_str!("../../../../examples/full/advanced.json");

const SI: &str = include_str!("../../../../examples/quarter/si.map.json");

/// The words of a command: one text, or a list when a word holds a space.
pub trait Args: Debug {
    fn words(&self) -> Vec<&str>;
}
impl Args for str {
    fn words(&self) -> Vec<&str> {
        self.split_whitespace().collect()
    }
}
impl Args for String {
    fn words(&self) -> Vec<&str> {
        self.as_str().words()
    }
}
impl Args for [&str] {
    fn words(&self) -> Vec<&str> {
        self.to_vec()
    }
}
impl<const N: usize> Args for [&str; N] {
    fn words(&self) -> Vec<&str> {
        self.to_vec()
    }
}
impl Args for Vec<&str> {
    fn words(&self) -> Vec<&str> {
        self.clone()
    }
}

pub fn parse(text: impl AsRef<[u8]>) -> Value {
    serde_json::from_slice(text.as_ref()).unwrap()
}

pub struct Sandbox {
    dir: TempDir,
    options: &'static [&'static str],
}

impl Sandbox {
    /// An empty folder.
    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            options: &[],
        }
    }
    /// Holds the quarter-car examples. The runs go to a folder whose name has
    /// a space and Korean letters.
    pub fn quarter() -> Self {
        let mut s = Self::new();
        s.options = &["--json", "--runs-dir", "결과 폴더"];
        for (file, contents) in [
            ("bump.json", BUMP),
            ("replay.json", REPLAY),
            ("si.json", SI),
            ("source.dat", DAT),
            ("text.json", MAP),
        ] {
            s.write(file, contents);
        }
        s
    }

    pub fn path(&self, file: &str) -> PathBuf {
        self.dir.path().join(file)
    }
    pub fn write(&self, file: &str, data: impl AsRef<[u8]>) {
        fs::write(self.path(file), data).unwrap()
    }
    pub fn bytes(&self, file: &str) -> Vec<u8> {
        fs::read(self.path(file)).unwrap()
    }
    pub fn read(&self, file: &str) -> String {
        String::from_utf8(self.bytes(file)).unwrap()
    }
    pub fn json(&self, file: &str) -> Value {
        parse(self.bytes(file))
    }
    /// An example from the repository with some values replaced.
    pub fn case(&self, file: &str, source: &str, changes: &[(&str, Value)]) {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
        let mut case = parse(fs::read(format!("{path}/{source}")).unwrap());
        for (pointer, value) in changes {
            let (parent, key) = pointer.rsplit_once('/').unwrap();
            case.pointer_mut(parent).unwrap()[key] = value.clone();
        }
        self.write(file, case.to_string());
    }

    /// Runs one command and returns everything it printed.
    pub fn output(&self, args: &(impl Args + ?Sized), stdin: impl AsRef<[u8]>) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_vms"))
            .current_dir(self.dir.path())
            .args(self.options)
            .args(args.words())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A refused command may close stdin first.
        let _ = child.stdin.take().unwrap().write_all(stdin.as_ref());
        child.wait_with_output().unwrap()
    }
    /// Runs one command and checks its exit code and the form of an error.
    pub fn invoke(&self, args: &(impl Args + ?Sized), stdin: impl AsRef<[u8]>, exit: i32) -> Value {
        let out = self.output(args, stdin);
        let notes = String::from_utf8(out.stderr).unwrap();
        let body = parse(&out.stdout);
        assert!(body.is_object(), "{args:?}");
        assert_eq!(out.status.code(), Some(exit), "{args:?}: {body} {notes}");
        if exit != 0 {
            assert_eq!(body["kind"], "error", "{args:?}");
            assert_eq!(body["schema_version"], "1.0", "{args:?}");
            let status = body["status"].as_str().unwrap();
            assert!(["failed", "rejected"].contains(&status), "{args:?}");
            let message = body["error"]["message"].as_str().unwrap();
            assert!(!message.is_empty(), "{args:?}");
        }
        body
    }
    pub fn ok(&self, args: &(impl Args + ?Sized)) -> Value {
        self.invoke(args, "", 0)
    }
    pub fn fail(&self, args: &(impl Args + ?Sized), exit: i32, code: &str) -> Value {
        let body = self.invoke(args, "", exit);
        assert_eq!(body["error"]["code"], code, "{args:?}: {body}");
        body
    }

    /// Replays the first 4 ms of the measured road.
    pub fn run_short(&self, mode: &str) -> Value {
        let mut case = parse(REPLAY);
        case["solver"]["duration_us"] = json!(4000);
        case["road"]["interpolation"] = json!(mode);
        self.write("short.json", case.to_string());
        self.ok("run short.json --source source.dat --map text.json")
    }
}

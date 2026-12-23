//! Small files that are always written as a whole, so that a crash or a full disk leaves either
//! the old content or the new one.
use std::{
    fs,
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Writes a complete file beside `path`, whose folder has to exist, and returns its name.
pub fn beside(path: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let temporary = path.with_extension(format!("{}-{now}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temporary)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written.map(|()| temporary)
}

/// Replaces `path` in one step, or creates it together with its folder.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temporary = beside(path, bytes)?;
    let done = fs::rename(&temporary, path);
    if done.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    done
}

/// Keeps a file that this version cannot read under the next free backup name. On `false` it must
/// not be replaced.
pub fn back_up(path: &Path) -> bool {
    for i in 1..=1024 {
        let backup = path.with_extension(format!("backup-{i}.json"));
        match fs::hard_link(path, backup) {
            Ok(()) => return true,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(_) => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_replacement_keeps_the_old_file_and_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new folder").join("settings.json");
        let names = || {
            let entries = fs::read_dir(path.parent().unwrap()).unwrap();
            entries.map(|e| e.unwrap().file_name()).collect::<Vec<_>>()
        };
        replace(&path, b"one").unwrap();
        replace(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(names(), ["settings.json"]);
        // A folder that is not empty cannot be replaced by a file.
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        fs::write(path.join("inside"), "user data").unwrap();
        assert!(replace(&path, b"three").is_err());
        assert_eq!(names(), ["settings.json"]);
        assert_eq!(fs::read(path.join("inside")).unwrap(), b"user data");
    }

    #[test]
    fn every_backup_gets_its_own_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert!(!back_up(&path));
        for text in ["first", "second"] {
            replace(&path, text.as_bytes()).unwrap();
            assert!(back_up(&path));
        }
        let kept = |i| fs::read_to_string(path.with_extension(format!("backup-{i}.json"))).unwrap();
        assert_eq!([kept(1), kept(2)], ["first", "second"]);
    }
}

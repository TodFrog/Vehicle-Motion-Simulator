//! Bounded reads, and writes that never replace a file.
use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

pub const INPUT_LIMIT: u64 = 1024 * 1024;
pub const DATA_LIMIT: u64 = 32 * 1024 * 1024;

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn read_bounded(reader: impl Read, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(Error::io)?;
    if bytes.len() as u64 > limit {
        return Err(Error::new(
            2,
            "INPUT_TOO_LARGE",
            "read",
            format!("limit {limit} bytes"),
        ));
    }
    Ok(bytes)
}

pub fn read_file(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let f = File::open(path).map_err(|e| Error::io(e).at(path.display()))?;
    if !f.metadata().map_err(Error::io)?.is_file() {
        return Err(Error::new(2, "NOT_FILE", "read", "use a regular file").at(path.display()));
    }
    read_bounded(f, limit).map_err(|e| e.at(path.display()))
}

pub fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    create_new(path, |file| file.write_all(bytes), File::sync_all)
}

/// Checks that `write_new` can create this file, before long work whose result
/// would be lost otherwise. Leaves nothing behind.
pub fn check_new(path: &Path) -> Result<()> {
    create_new(path, |_| Ok(()), |_| Ok(()))?;
    std::fs::remove_file(path).map_err(|e| Error::io(e).at(path.display()))
}

/// Creates a file and fills it. An incomplete file is removed, so that the
/// same command can be repeated. A written file stays when only the flush
/// fails: some network drives accept data but cannot confirm it.
fn create_new(
    path: &Path,
    fill: impl FnOnce(&mut File) -> std::io::Result<()>,
    flush: impl FnOnce(&File) -> std::io::Result<()>,
) -> Result<()> {
    let mut file = File::create_new(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            Error::new(
                3,
                "ALREADY_EXISTS",
                "storage",
                "refusing to overwrite output",
            )
            .at(path.display())
        } else {
            Error::io(e).at(path.display())
        }
    })?;
    if let Err(e) = fill(&mut file) {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(Error::io(e).at(path.display()));
    }
    flush(&file).map_err(|e| {
        Error::io(format!(
            "the file was written, but the disk did not confirm it: {e}"
        ))
        .at(path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_could_not_be_completed_is_removed() {
        let name = format!("vms-runner-out-{}.json", std::process::id());
        let path = std::env::temp_dir().join(name);
        let half = |file: &mut File| {
            file.write_all(b"half")?;
            Err(std::io::ErrorKind::StorageFull.into())
        };
        let error = create_new(&path, half, File::sync_all);
        assert_eq!(error.unwrap_err().code, "IO_ERROR");
        write_new(&path, b"complete").unwrap();
        assert_eq!(write_new(&path, b"x").unwrap_err().code, "ALREADY_EXISTS");
        assert_eq!(std::fs::read(&path).unwrap(), b"complete");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_written_file_stays_when_only_the_flush_fails() {
        let name = format!("vms-runner-flush-{}.json", std::process::id());
        let path = std::env::temp_dir().join(name);
        let refuse = |_: &File| Err(std::io::ErrorKind::Unsupported.into());
        let error = create_new(&path, |file| file.write_all(b"complete"), refuse).unwrap_err();
        let kept = std::fs::read(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(kept.expect("the file was removed"), b"complete");
        assert_eq!((error.exit, error.code), (6, "IO_ERROR"));
        assert!(error.message.contains("written"), "{}", error.message);
    }
}

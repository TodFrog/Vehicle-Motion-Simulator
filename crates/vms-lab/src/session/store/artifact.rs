//! A file of a run folder that is written in pieces.
use super::{Part, err};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Write},
    path::Path,
};

pub(super) struct Artifact {
    file: Option<File>,
    hash: Sha256,
    remaining: u64,
}

impl Write for Artifact {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() as u64 > self.remaining {
            return Err(io::Error::other("experiment artifact size limit exceeded"));
        }
        if let Some(file) = &mut self.file {
            file.write_all(buf)?;
        }
        self.hash.update(buf);
        self.remaining -= buf.len() as u64;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.as_mut().map_or(Ok(()), Write::flush)
    }
}

impl Artifact {
    // Replay uses the same encoders and bounds without creating files.
    pub(super) fn new(dir: Option<&Path>, part: &Part) -> Result<Self, String> {
        Ok(Self {
            file: dir
                .map(|d| File::create_new(d.join(part.name)))
                .transpose()
                .map_err(err)?,
            hash: Sha256::new(),
            remaining: part.limit,
        })
    }
    pub(super) fn finish(self) -> Result<String, String> {
        if let Some(file) = self.file {
            file.sync_all().map_err(err)?;
        }
        Ok(format!("{:x}", self.hash.finalize()))
    }
}

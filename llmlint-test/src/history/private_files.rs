//! Files only this account may read, which is how everything kept is kept.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::Path;

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;

use crate::error::{Error, IoAction, Result};

pub(crate) fn pack(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes)?;
    encoder.finish()
}

/// What was packed at `path`; `None` where it is gone or damaged.
pub(crate) fn unpack(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    GzDecoder::new(fs::read(path).ok()?.as_slice())
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

/// The name and size of each file directly in `directory`, none when it is absent.
pub(crate) fn files_in(directory: &Path) -> Result<Vec<(String, u64)>> {
    let failed = |e| Error::io(IoAction::List, directory, e);
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(failed(e)),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(failed)?;
        // One removed since it was listed is simply no longer there.
        let Ok(found) = entry.metadata() else {
            continue;
        };
        if let (true, Ok(name)) = (found.is_file(), entry.file_name().into_string()) {
            files.push((name, found.len()));
        }
    }
    Ok(files)
}

/// The bytes every file under `directory` takes together.
pub(crate) fn tree_size(directory: &Path) -> Result<u64> {
    let mut total = files_in(directory)?.iter().map(|(_, size)| size).sum();
    if let Ok(entries) = fs::read_dir(directory) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                total += tree_size(&entry.path())?;
            }
        }
    }
    Ok(total)
}

/// How a file nobody else may read is opened: on Unix, for this account alone.
/// Windows gives it what its directory passes on, which in the user's own data
/// directory is the same.
pub(crate) fn private_options() -> OpenOptions {
    #[cfg(unix)]
    {
        let mut options = OpenOptions::new();
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
    }
    #[cfg(not(unix))]
    OpenOptions::new()
}

/// Make sure `path` is a directory. Each one made is, on Unix, this account's alone.
pub(crate) fn private_directory(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(path)
        .map_err(|e| Error::io(IoAction::Create, path, e))
}

/// Remove the file at `path`, one already gone being removed.
pub(crate) fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(Error::io(IoAction::Remove, path, e)),
        _ => Ok(()),
    }
}

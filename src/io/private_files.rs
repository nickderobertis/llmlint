//! Files only this account may read, which is how everything llmlint keeps is kept,
//! and how they are packed and counted.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::Path;

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;

use crate::errors::{io_err, Result};

pub(crate) fn pack(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(bytes)
        .and_then(|()| encoder.finish())
        .map_err(|e| io_err("compressing", e))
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
    let failed = |e| io_err(format!("reading {}", directory.display()), e);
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

/// How a file nobody else may read is opened: on Unix, for this account alone. Windows
/// gives it what its directory passes on, which in the user's own data directory is
/// the same; one placed in a shared directory is as open as that is.
pub(crate) fn unix_private_options() -> OpenOptions {
    #[cfg(unix)]
    {
        let mut options = OpenOptions::new();
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
    }
    #[cfg(not(unix))]
    OpenOptions::new()
}

/// Make sure `path` is a directory, on Unix one only this account can open.
pub(crate) fn unix_private_directory(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(path)
        .map_err(|e| io_err(format!("creating {}", path.display()), e))?;
    close(path);
    Ok(())
}

/// Take every other account's access to `path` away. Best-effort: another
/// account's file cannot be changed, and is not this run's to refuse over.
pub(crate) fn close(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(found) = fs::metadata(path) {
            let mode = found.permissions().mode();
            if mode & 0o077 != 0 {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o700));
            }
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

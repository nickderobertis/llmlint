//! Where the two programs llmlint-test runs are found: `llmlint`, and the
//! `oneharness` its judge (and llmlint) runs through.
//!
//! A binary the settings name is used as named. With none named, each is
//! looked for on PATH first, so the llmlint a user has chosen is always the
//! one tested, then beside llmlint-test's own binary, where a tool
//! environment (`pip install llmlint-test-cli`, `uv tool install`, `pipx`)
//! puts the ones it installed with it. Found in neither, the command stops
//! naming what is missing and how to install it.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::error::{Error, Program, Result};
use crate::names::NonBlank;

/// Where a program was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Named by its setting.
    Configured,
    /// Found on PATH.
    Path,
    /// Found beside llmlint-test's own binary.
    Beside,
}

/// A program to run, and where it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    /// What to run: the configured value as written, else the absolute path
    /// found.
    pub program: NonBlank,
    /// Where it came from.
    pub source: Source,
}

impl Located {
    /// The directory a program found beside llmlint-test sits in, which a
    /// child process looking for it on PATH would not search: `None` for one
    /// configured or found on PATH.
    pub fn beside_dir(&self) -> Option<&Path> {
        match self.source {
            Source::Beside => Path::new(&*self.program).parent(),
            Source::Configured | Source::Path => None,
        }
    }
}

/// The file a program's binary has on this platform (`llmlint.exe` on
/// Windows).
fn file_name(program: Program) -> String {
    format!("{program}{}", std::env::consts::EXE_SUFFIX)
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// The directory llmlint-test's own binary is in, when the OS says.
pub fn own_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
}

/// Locate `program` from this process's PATH and its own directory.
pub fn locate(program: Program, configured: Option<&NonBlank>) -> Result<Located> {
    locate_in(
        program,
        configured,
        std::env::var_os("PATH").as_deref(),
        own_dir().as_deref(),
    )
}

/// Locate `program`: `configured` when set, else the first executable of its
/// name on `path` (a PATH value), else the one in `beside`.
pub fn locate_in(
    program: Program,
    configured: Option<&NonBlank>,
    path: Option<&OsStr>,
    beside: Option<&Path>,
) -> Result<Located> {
    if let Some(configured) = configured {
        return Ok(Located {
            program: configured.clone(),
            source: Source::Configured,
        });
    }
    let name = file_name(program);
    let on_path = path
        .into_iter()
        .flat_map(std::env::split_paths)
        .filter(|dir| !dir.as_os_str().is_empty())
        // A relative entry is resolved against this process's directory now,
        // so the program run later, from a repository or snapshot directory,
        // is the one checked here.
        .filter_map(|dir| std::path::absolute(dir).ok())
        .map(|dir| dir.join(&name))
        .find(|candidate| is_executable(candidate));
    let found = on_path
        .map(|p| (p, Source::Path))
        .or_else(|| {
            beside
                .map(|dir| dir.join(&name))
                .filter(|candidate| is_executable(candidate))
                .map(|p| (p, Source::Beside))
        })
        .ok_or_else(|| Error::NotFound {
            what: program,
            beside: beside.map(Path::to_path_buf),
        })?;
    let (found, source) = found;
    let text = found.to_str().ok_or_else(|| Error::Setting {
        setting: program.setting().to_string(),
        reason: format!(
            "{program} was found at {}, a path that is not UTF-8; name it with this setting",
            found.display()
        ),
    })?;
    Ok(Located {
        program: NonBlank::try_from(text).map_err(|reason| Error::Setting {
            setting: program.setting().to_string(),
            reason,
        })?,
        source,
    })
}

/// `path` (a PATH value) with `dir` appended, for a child that must find a
/// program llmlint-test found beside itself without shadowing anything on
/// PATH.
pub fn path_with(path: Option<&OsStr>, dir: &Path) -> Result<OsString> {
    let mut dirs: Vec<PathBuf> = path.into_iter().flat_map(std::env::split_paths).collect();
    dirs.push(dir.to_path_buf());
    std::env::join_paths(dirs).map_err(|e| Error::Setting {
        setting: "PATH".to_string(),
        reason: format!(
            "cannot add {} to PATH for llmlint: {e}; name oneharness with llmlint's own \
             oneharness setting instead",
            dir.display()
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory holding an executable named as `program`'s binary is.
    fn dir_with(program: Program) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join(file_name(program));
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        dir
    }

    fn path_of(dirs: &[&Path]) -> OsString {
        std::env::join_paths(dirs).unwrap()
    }

    /// The lookup order, for each program: the configured binary, then PATH,
    /// then beside llmlint-test, each winning over everything after it.
    #[test]
    fn a_configured_binary_wins_then_path_then_beside_llmlint_test() {
        for program in [Program::Llmlint, Program::Oneharness] {
            let on_path = dir_with(program);
            let beside = dir_with(program);
            let expected = |dir: &tempfile::TempDir| {
                dir.path()
                    .join(file_name(program))
                    .to_str()
                    .unwrap()
                    .to_string()
            };
            let path = path_of(&[on_path.path()]);
            let configured = NonBlank::try_from("/opt/chosen/bin").unwrap();

            let got =
                locate_in(program, Some(&configured), Some(&path), Some(beside.path())).unwrap();
            assert_eq!(got.source, Source::Configured, "{program}");
            assert_eq!(&*got.program, "/opt/chosen/bin");
            assert_eq!(got.beside_dir(), None);

            let got = locate_in(program, None, Some(&path), Some(beside.path())).unwrap();
            assert_eq!(got.source, Source::Path, "{program}");
            assert_eq!(&*got.program, expected(&on_path));
            assert_eq!(got.beside_dir(), None);

            let empty = tempfile::tempdir().unwrap();
            let path = path_of(&[empty.path()]);
            let got = locate_in(program, None, Some(&path), Some(beside.path())).unwrap();
            assert_eq!(got.source, Source::Beside, "{program}");
            assert_eq!(&*got.program, expected(&beside));
            assert_eq!(got.beside_dir(), Some(beside.path()));
        }
    }

    /// PATH is searched in order, an entry without the program skipped.
    #[test]
    fn the_first_path_entry_holding_it_wins() {
        let empty = tempfile::tempdir().unwrap();
        let first = dir_with(Program::Llmlint);
        let second = dir_with(Program::Llmlint);
        let path = path_of(&[empty.path(), first.path(), second.path()]);
        let got = locate_in(Program::Llmlint, None, Some(&path), None).unwrap();
        assert_eq!(
            Path::new(&*got.program),
            first.path().join(file_name(Program::Llmlint))
        );
    }

    /// A relative PATH entry is found as the absolute path it names from
    /// this process's directory, so a child run from another directory runs
    /// the same binary.
    #[cfg(unix)]
    #[test]
    fn a_relative_path_entry_is_found_as_an_absolute_path() {
        let dir = dir_with(Program::Llmlint);
        let cwd = std::env::current_dir().unwrap();
        let up = cwd.components().count() - 1;
        let relative: PathBuf = std::iter::repeat_n(Path::new(".."), up)
            .collect::<PathBuf>()
            .join(dir.path().strip_prefix("/").unwrap());
        let got = locate_in(Program::Llmlint, None, Some(relative.as_os_str()), None).unwrap();
        assert_eq!(got.source, Source::Path);
        let found = Path::new(&*got.program);
        assert!(found.is_absolute(), "{found:?}");
        assert_eq!(
            found.canonicalize().unwrap(),
            dir.path().join("llmlint").canonicalize().unwrap()
        );
    }

    /// A file of the name that cannot be executed is not the program.
    #[cfg(unix)]
    #[test]
    fn a_non_executable_file_of_the_name_is_passed_over() {
        let plain = tempfile::tempdir().unwrap();
        std::fs::write(plain.path().join("llmlint"), "not a program").unwrap();
        let beside = dir_with(Program::Llmlint);
        let path = path_of(&[plain.path()]);
        let got = locate_in(Program::Llmlint, None, Some(&path), Some(beside.path())).unwrap();
        assert_eq!(got.source, Source::Beside);
    }

    /// Found nowhere, the error names the program, where it looked and how to
    /// install it.
    #[test]
    fn a_program_found_nowhere_is_named_with_how_to_install_it() {
        let empty = tempfile::tempdir().unwrap();
        let path = path_of(&[empty.path()]);
        let err = locate_in(Program::Llmlint, None, Some(&path), Some(empty.path()))
            .unwrap_err()
            .to_string();
        assert!(err.contains("cannot find llmlint"), "{err}");
        assert!(err.contains(&empty.path().display().to_string()), "{err}");
        assert!(err.contains("pip install llmlint-cli"), "{err}");
        assert!(err.contains("llmlint.bin"), "{err}");
        let err = locate_in(Program::Oneharness, None, None, None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("cannot find oneharness"), "{err}");
        assert!(err.contains("pip install oneharness-cli"), "{err}");
        assert!(err.contains("judge.oneharness_bin"), "{err}");
    }

    #[test]
    fn a_found_directory_is_appended_to_path_not_put_before_it() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let joined = path_with(Some(&path_of(&[a.path()])), b.path()).unwrap();
        let dirs: Vec<PathBuf> = std::env::split_paths(&joined).collect();
        assert_eq!(dirs, [a.path().to_path_buf(), b.path().to_path_buf()]);
    }

    /// A directory PATH cannot hold (one naming the separator) is refused,
    /// with how to do without it.
    #[cfg(unix)]
    #[test]
    fn a_directory_path_cannot_hold_is_refused() {
        let err = path_with(None, Path::new("/opt/odd:dir"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("cannot add /opt/odd:dir to PATH"), "{err}");
        assert!(err.contains("oneharness setting"), "{err}");
    }

    /// A program found at a path that is not UTF-8 cannot be handed on as a
    /// setting's text: the error names it and the setting to use instead.
    /// Not on macOS, whose filesystems refuse a name that is not UTF-8, so no
    /// program can be found at one there.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_program_found_at_a_non_utf8_path_is_refused_naming_the_setting() {
        use std::os::unix::ffi::OsStrExt;
        let root = tempfile::tempdir().unwrap();
        let odd = root.path().join(OsStr::from_bytes(b"bin-\xff"));
        std::fs::create_dir(&odd).unwrap();
        let program = dir_with(Program::Oneharness);
        std::fs::copy(
            program.path().join(file_name(Program::Oneharness)),
            odd.join(file_name(Program::Oneharness)),
        )
        .unwrap();
        let err = locate_in(Program::Oneharness, None, None, Some(&odd))
            .unwrap_err()
            .to_string();
        assert!(err.contains("a path that is not UTF-8"), "{err}");
        assert!(err.contains("judge.oneharness_bin"), "{err}");
    }
}

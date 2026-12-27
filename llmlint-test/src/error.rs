//! The errors that stop a whole command (exit 2, or 1 for a refused `register`): a bad setting or case file, an
//! llmlint too old for what this package reads, a repository that cannot be
//! read. A refused or failed *case* is not an error: it is part of the report.

use std::path::PathBuf;

use crate::names::{CaseName, LlmlintVersion};

/// A failure that stops a command before or outside any one case.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A setting, from any layer, that does not resolve to a valid value.
    #[error("setting {setting}: {reason}")]
    Setting {
        /// The setting's dotted path, or the layer it came from.
        setting: String,
        /// What is wrong with it.
        reason: String,
    },
    /// A settings or case file that cannot be read or parsed.
    #[error("{}: {reason}", path.display())]
    File {
        /// The file.
        path: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
    /// A case file holding something no case may hold.
    #[error("{}: case {case:?}: {reason}", path.display())]
    Case {
        /// The case file.
        path: PathBuf,
        /// The case's name.
        case: CaseName,
        /// What is wrong with it.
        reason: String,
    },
    /// A request that names something that is not there or not allowed.
    #[error("{0}")]
    Usage(String),
    /// A process the settings name could not be started.
    #[error(
        "cannot run {what} ({program}): {reason}; set the binary with the setting that names it"
    )]
    Spawn {
        /// What it was meant to be.
        what: Program,
        /// The program as configured.
        program: String,
        /// Why it could not start.
        reason: String,
    },
    /// A program llmlint-test runs is not configured, and is neither on PATH
    /// nor beside llmlint-test's own binary.
    #[error(
        "cannot find {what}: no `{what}` is on PATH{}. {}, or name it with the `{}` setting",
        .beside.as_ref().map(|dir| format!(" or beside llmlint-test in {}", dir.display())).unwrap_or_default(),
        .what.install_hint(),
        .what.setting()
    )]
    NotFound {
        /// The program missing.
        what: Program,
        /// The directory llmlint-test's own binary is in, also searched.
        beside: Option<PathBuf>,
    },
    /// A process printed output that is not UTF-8, which no report it prints
    /// can be.
    #[error("{what} ({program}) printed output that is not UTF-8: {reason}")]
    Output {
        /// What it was meant to be.
        what: Program,
        /// The program as configured.
        program: String,
        /// Where the output stopped being UTF-8.
        reason: String,
    },
    /// The llmlint the settings name does not support what this package reads.
    #[error(
        "{version} ({bin}) is too old for llmlint-test: it lacks {missing}. Install llmlint \
         {min} or newer (`pip install --upgrade llmlint-cli`), or point llmlint.bin at one",
        min = crate::llmlint::MIN_LLMLINT
    )]
    LlmlintTooOld {
        /// What `llmlint --version` printed.
        version: LlmlintVersion,
        /// The binary as configured.
        bin: String,
        /// What it lacks.
        missing: String,
    },
    /// llmlint failed at something llmlint-test needs from the user's checkout.
    #[error("llmlint {command} failed in {}: {reason}", cwd.display())]
    Llmlint {
        /// The llmlint command line, after the binary.
        command: String,
        /// Where it ran.
        cwd: PathBuf,
        /// Its error.
        reason: String,
    },
    /// A git read through onevcs failed.
    #[error("reading the repository at {}: {reason}", repo.display())]
    Repository {
        /// The repository.
        repo: PathBuf,
        /// What onevcs reported.
        reason: String,
    },
    /// `register` refused the commit, for the reason a case on it would be
    /// refused (exit 1, as a refused case fails `run`).
    #[error("{}", .0.message)]
    Refused(crate::validate::Refusal),
    /// The index of what discovery plugins gave could not be read.
    #[error("{0}")]
    Discovery(String),
    /// A filesystem operation failed.
    #[error("{action} {}: {reason}", path.display())]
    Io {
        /// What was being done.
        action: IoAction,
        /// The path.
        path: PathBuf,
        /// The OS error.
        reason: String,
    },
}

impl From<llmlint::errors::Error> for Error {
    fn from(error: llmlint::errors::Error) -> Self {
        Error::Discovery(error.to_string())
    }
}

impl Error {
    /// A filesystem error at `path`.
    pub fn io(action: IoAction, path: impl Into<PathBuf>, error: std::io::Error) -> Self {
        Error::Io {
            action,
            path: path.into(),
            reason: error.to_string(),
        }
    }

    /// A git read or write through onevcs failed in `repo`.
    pub fn repository(repo: &std::path::Path, error: onevcs::Error) -> Self {
        Error::Repository {
            repo: repo.to_path_buf(),
            reason: error.to_string(),
        }
    }

    /// The exit code a command ending in this error returns.
    pub fn exit_code(&self) -> u8 {
        match self {
            Error::Refused(_) => 1,
            _ => 2,
        }
    }
}

/// This package's result.
pub type Result<T> = std::result::Result<T, Error>;

/// What a failed filesystem operation was doing, as its error says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IoAction {
    /// Copy a file.
    Copy,
    /// Create a file or directory.
    Create,
    /// Make a symlink.
    Link,
    /// List a directory.
    List,
    /// Read a file, directory entry or variable.
    Read,
    /// Remove a file or directory.
    Remove,
    /// Replace a file by renaming another over it.
    Replace,
    /// Resolve a path to its canonical form.
    Resolve,
    /// Write a file.
    Write,
    /// Walk the repository for its instruction files.
    FindInstructionFiles,
    /// Name a file found in a tree by its repository path.
    NameFile,
    /// Place a carried file under a commit's directory.
    PlaceCarriedFile,
}

impl std::fmt::Display for IoAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            IoAction::Copy => "copy",
            IoAction::Create => "create",
            IoAction::Link => "link",
            IoAction::List => "list",
            IoAction::Read => "read",
            IoAction::Remove => "remove",
            IoAction::Replace => "replace",
            IoAction::Resolve => "resolve",
            IoAction::Write => "write",
            IoAction::FindInstructionFiles => "find the instruction files in",
            IoAction::NameFile => "name a file in",
            IoAction::PlaceCarriedFile => "place a carried file under the commit's directory",
        })
    }
}

/// A program llmlint-test runs: the two the settings name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    /// `llmlint.bin`.
    Llmlint,
    /// `judge.oneharness_bin`.
    Oneharness,
}

impl Program {
    /// The setting that names this program's binary.
    pub fn setting(self) -> &'static str {
        match self {
            Program::Llmlint => "llmlint.bin",
            Program::Oneharness => "judge.oneharness_bin",
        }
    }

    /// How a user installs it, as the error that cannot find it says.
    pub fn install_hint(self) -> String {
        match self {
            Program::Llmlint => format!(
                "Install llmlint {} or newer with `pip install llmlint-cli` (which brings \
                 oneharness too) or `cargo install llmlint --locked`",
                crate::llmlint::MIN_LLMLINT
            ),
            Program::Oneharness => "Install oneharness with `pip install oneharness-cli` \
                 (`pip install llmlint-cli` brings it too)"
                .to_string(),
        }
    }
}

impl std::fmt::Display for Program {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Program::Llmlint => "llmlint",
            Program::Oneharness => "oneharness",
        })
    }
}

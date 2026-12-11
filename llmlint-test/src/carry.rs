//! Which of today's files every case carries onto its historical tree, as they
//! stand in the user's working tree (uncommitted edits and untracked files
//! included): the instruction files, and every local file today's llmlint
//! resolution reads, taken from what the user's llmlint itself reports.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{Error, Result};
use crate::llmlint::{LocalFile, Today};
use crate::repo::slash;

// llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] oneharness owns these names and reports no command that lists them; its `config_files` (through llmlint's fingerprint) already name every file it resolves, so this list is used only to drop a historical one from a snapshot and to carry the one at the root, and a name oneharness adds would only leave such a historical file in the judged tree, which the placement journeys would show
/// oneharness's project config names, discovered from a directory.
pub const HARNESS_NAMES: &[&str] = &["oneharness.toml", ".oneharness.toml"];
// llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate]

/// What a carried file is.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// An instruction file (`AGENTS.md`, `CLAUDE.md`, ...).
    Instruction,
    /// An llmlint config.
    Config,
    /// A local file a config's `plugins:` entry loads (a rules file).
    Plugin,
    /// A oneharness config file.
    HarnessConfig,
}

impl Kind {
    /// How a report names it.
    pub fn noun(self) -> &'static str {
        match self {
            Kind::Instruction => "instruction file",
            Kind::Config => "llmlint config",
            Kind::Plugin => "rules file",
            Kind::HarnessConfig => "oneharness config",
        }
    }
}

/// How a carried file's historical place is found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    /// Discovered by its directory: placed at that directory's historical
    /// location, following moves.
    ByDirectory,
    /// Named by a config's relative path: placed at that path from where the
    /// config was placed.
    ByReference {
        /// The naming config's current, repository-relative path.
        config: String,
        /// The path as the config writes it.
        reference: String,
    },
    /// Resolved from the run's directory (the repository root): placed at its
    /// current path.
    Fixed,
}

/// One file every case carries.
#[derive(Debug, Clone)]
pub struct Carried {
    /// Its current path, repository-relative and `/`-separated.
    pub current: String,
    /// Where it is read from, in the user's working tree.
    pub source: PathBuf,
    /// What it is.
    pub kind: Kind,
    /// How its place is found.
    pub how: How,
}

/// A file today's resolution reads that no snapshot can carry, warned about
/// in every case (unless ignored or acknowledged).
#[derive(Debug, Clone)]
pub struct Unreachable {
    /// How it is named: repository-relative inside it, else absolute.
    pub path: String,
    /// What it is.
    pub kind: Kind,
    /// Why it cannot be carried.
    pub reason: String,
}

/// Everything today's resolution carries.
#[derive(Debug, Clone, Default)]
pub struct CarrySet {
    /// The files carried, in a stable order (configs before what they load).
    pub files: Vec<Carried>,
    /// The files that cannot be.
    pub unreachable: Vec<Unreachable>,
    /// Every config file name: llmlint's (as `config --sources` reports
    /// them) and oneharness's. A snapshot drops its historical files of these.
    pub config_names: Vec<String>,
}

/// `path` relative to `root` when inside it (both canonical).
fn inside(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root).ok().map(slash)
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Every instruction file in the working tree, repository-relative: a file or
/// a symlink named one of `names` that git does not ignore, tracked or not. A
/// gitignored one (a local note, one in `target/` or an installed dependency)
/// is not discovered.
pub fn instruction_files(root: &Path, names: &[String]) -> Result<Vec<String>> {
    let mut found = BTreeSet::new();
    for entry in ignore::WalkBuilder::new(root)
        .hidden(false)
        .follow_links(false)
        .filter_entry(|entry| entry.file_name() != ".git")
        .build()
    {
        // An unreadable directory could hide an instruction file every case
        // would then judge without.
        let entry = entry.map_err(|e| Error::Io {
            action: "find the instruction files in".to_string(),
            path: root.to_path_buf(),
            reason: e.to_string(),
        })?;
        if entry.file_type().is_none_or(|kind| kind.is_dir()) {
            continue;
        }
        if !names.iter().any(|name| entry.file_name() == name.as_str()) {
            continue;
        }
        if let Ok(relative) = entry.path().strip_prefix(root) {
            found.insert(slash(relative));
        }
    }
    Ok(found.into_iter().collect())
}

/// Resolve today's carried files in the checkout at `root`.
pub fn resolve(root: &Path, names: &[String], today: &Today) -> Result<CarrySet> {
    let root = std::fs::canonicalize(root).map_err(|e| Error::io("resolve", root, e))?;
    let mut set = CarrySet {
        config_names: today
            .config_names
            .iter()
            .cloned()
            .chain(HARNESS_NAMES.iter().map(|name| name.to_string()))
            .collect(),
        ..CarrySet::default()
    };
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for current in instruction_files(&root, names)? {
        seen.insert(current.clone());
        set.files.push(Carried {
            source: root.join(&current),
            current,
            kind: Kind::Instruction,
            how: How::ByDirectory,
        });
    }

    for file in &today.local_files {
        resolve_local(&root, file, &mut set, &mut seen);
    }

    let mut harness: Vec<PathBuf> = today
        .oneharness_config
        .iter()
        .map(|named| {
            let named = Path::new(named);
            if named.is_absolute() {
                named.to_path_buf()
            } else {
                root.join(named)
            }
        })
        .collect();
    harness.extend(today.oneharness_files.iter().cloned());
    // The one oneharness discovers from the run's directory, carried whether
    // or not a config's named files take its place today.
    harness.extend(
        HARNESS_NAMES
            .iter()
            .map(|name| root.join(name))
            .filter(|path| path.is_file()),
    );
    for path in harness {
        let path = canonical(&path);
        let Some(current) = inside(&root, &path) else {
            // Outside the repository: used where it is.
            continue;
        };
        if seen.insert(current.clone()) {
            set.files.push(Carried {
                source: path,
                current,
                kind: Kind::HarnessConfig,
                how: How::Fixed,
            });
        }
    }
    Ok(set)
}

fn resolve_local(root: &Path, file: &LocalFile, set: &mut CarrySet, seen: &mut BTreeSet<String>) {
    match file {
        LocalFile::Config { path, .. } => {
            let path = canonical(Path::new(path));
            match inside(root, &path) {
                Some(current) => {
                    if seen.insert(current.clone()) {
                        set.files.push(Carried {
                            source: path,
                            current,
                            kind: Kind::Config,
                            how: How::ByDirectory,
                        });
                    }
                }
                None => set.unreachable.push(Unreachable {
                    path: slash(&path),
                    kind: Kind::Config,
                    reason: "it sits outside the repository, where llmlint finds it by walking \
                             up from the checkout; a snapshot sits elsewhere, so it is not found \
                             there"
                        .to_string(),
                }),
            }
        }
        LocalFile::Plugin {
            path,
            referenced_by,
            reference,
        } => {
            if Path::new(reference).is_absolute() {
                // Named by an absolute path: the snapshot's config reads it where it is.
                return;
            }
            let path = canonical(Path::new(path));
            let by_path = canonical(Path::new(referenced_by));
            let Some(config) = inside(root, &by_path) else {
                // Loaded by a config outside the repository, which is not carried.
                return;
            };
            match inside(root, &path) {
                Some(current) => {
                    let how = How::ByReference {
                        config,
                        reference: reference.clone(),
                    };
                    if seen.insert(format!("{current}\u{0}{how:?}")) {
                        set.files.push(Carried {
                            source: path,
                            current,
                            kind: Kind::Plugin,
                            how,
                        });
                    }
                }
                None => set.unreachable.push(Unreachable {
                    path: slash(&path),
                    kind: Kind::Plugin,
                    reason: format!(
                        "{config} loads it by the relative path {reference:?}, which leaves the \
                         repository, so it cannot be reached from a snapshot and {config} will \
                         not load as today; name it by an absolute path"
                    ),
                }),
            }
        }
    }
}

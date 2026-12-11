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

/// llmlint's config file names (its `CONFIG_NAMES`), the historical files of
/// which a snapshot drops in favour of today's.
pub const CONFIG_NAMES: &[&str] = &[
    "llmlint.yml",
    "llmlint.yaml",
    ".llmlint.yml",
    ".llmlint.yaml",
];

/// oneharness's project config names, discovered from a directory.
pub const HARNESS_NAMES: &[&str] = &["oneharness.toml", ".oneharness.toml"];

/// What a carried file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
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
}

/// `path` relative to `root` when inside it (both canonical).
fn inside(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root).ok().map(slash)
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Every instruction file in the working tree, repository-relative: a file or
/// a symlink named one of `names` in any directory git does not ignore. The
/// file itself may be untracked or gitignored (a harness reads it all the
/// same); a gitignored directory (`target/`) is never searched.
pub fn instruction_files(root: &Path, names: &[String]) -> Vec<String> {
    let mut found = BTreeSet::new();
    for entry in ignore::WalkBuilder::new(root)
        .hidden(false)
        .follow_links(false)
        .filter_entry(|entry| entry.file_name() != ".git")
        .build()
        .flatten()
    {
        if !entry.file_type().is_some_and(|kind| kind.is_dir()) {
            continue;
        }
        for name in names {
            let path = entry.path().join(name);
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if !(meta.is_file() || meta.file_type().is_symlink()) {
                continue;
            }
            if let Ok(relative) = path.strip_prefix(root) {
                found.insert(slash(relative));
            }
        }
    }
    found.into_iter().collect()
}

/// Resolve today's carried files in the checkout at `root`.
pub fn resolve(root: &Path, names: &[String], today: &Today) -> Result<CarrySet> {
    let root = std::fs::canonicalize(root).map_err(|e| Error::io("resolve", root, e))?;
    let mut set = CarrySet::default();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for current in instruction_files(&root, names) {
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
    let path = canonical(Path::new(&file.path));
    match file.kind.as_str() {
        "config" => match inside(root, &path) {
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
                reason: "it sits outside the repository, where llmlint finds it by walking up \
                         from the checkout; a snapshot sits elsewhere, so it is not found \
                         there"
                    .to_string(),
            }),
        },
        "plugin" => {
            let (Some(by), Some(reference)) = (&file.referenced_by, &file.reference) else {
                return;
            };
            if Path::new(reference).is_absolute() {
                // Named by an absolute path: the snapshot's config reads it where it is.
                return;
            }
            let by_path = canonical(Path::new(by));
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
        _ => {}
    }
}

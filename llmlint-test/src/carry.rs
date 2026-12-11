//! Which of today's files every case carries onto its historical tree, as they
//! stand in the user's working tree (uncommitted edits and untracked files
//! included): the instruction files, and every local file today's llmlint
//! resolution reads, taken from what the user's llmlint itself reports.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{Error, Result};
use crate::llmlint::{LocalFile, Referrer, Today};
use crate::names::{FileName, NonBlank, RepoFile};
use crate::repo::repo_file;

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
        /// The naming config's current path.
        config: RepoFile,
        /// The path as the config writes it.
        reference: NonBlank,
    },
    /// Resolved from the run's directory (the repository root): placed at its
    /// current path.
    Fixed,
}

/// One file every case carries.
#[derive(Debug, Clone)]
pub struct Carried {
    /// Its current path.
    pub current: RepoFile,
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
    /// Where it is: outside the repository, or reached from outside it, so
    /// always absolute.
    pub path: PathBuf,
    /// What it is.
    pub kind: Kind,
    /// Why it cannot be carried.
    pub reason: Unreachability,
}

/// Why a file today's resolution reads cannot be carried into a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unreachability {
    /// A config outside the repository, which llmlint finds by walking up
    /// from the checkout and so does not find from a snapshot.
    ConfigOutside,
    /// A rules file a carried config names by a relative path that leaves the
    /// repository.
    ReferenceLeaves {
        /// The config naming it.
        config: RepoFile,
        /// The path as the config writes it.
        reference: NonBlank,
    },
}

impl std::fmt::Display for Unreachability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unreachability::ConfigOutside => f.write_str(
                "it sits outside the repository, where llmlint finds it by walking up from the \
                 checkout; a snapshot sits elsewhere, so it is not found there",
            ),
            Unreachability::ReferenceLeaves { config, reference } => write!(
                f,
                "{config} loads it by the relative path \"{reference}\", which leaves the \
                 repository, so it cannot be reached from a snapshot and {config} will not load \
                 as today; name it by an absolute path"
            ),
        }
    }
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
    pub config_names: Vec<FileName>,
}

/// The file `path` names relative to `root` when inside it (both canonical),
/// `None` when outside. A path inside that names no repository file (not
/// UTF-8, say) is refused, naming it, never taken for one outside.
fn inside(root: &Path, path: &Path) -> Result<Option<RepoFile>> {
    let Ok(relative) = path.strip_prefix(root) else {
        return Ok(None);
    };
    repo_file(relative)
        .map(Some)
        .map_err(|reason| Error::Repository {
            repo: root.to_path_buf(),
            reason,
        })
}

/// `path` with every symlink resolved, as `root` is, so the two compare. A
/// file today's resolution reads that cannot be resolved is an error naming
/// it. On Windows it is spelled `C:\...`, never the verbatim `\\?\C:\...`
/// `std::fs::canonicalize` gives, so a warning names it as a user writes it.
fn canonical(path: &Path) -> Result<PathBuf> {
    dunce::canonicalize(path).map_err(|e| Error::io(crate::error::IoAction::Resolve, path, e))
}

/// `path` with its directory's symlinks resolved, as `root` is, and its own
/// name kept: a symlinked file is known by the name it is found under.
fn canonical_dir(path: &Path) -> Result<PathBuf> {
    match (path.parent(), path.file_name()) {
        (Some(dir), Some(name)) => Ok(canonical(dir)?.join(name)),
        _ => canonical(path),
    }
}

/// The file a symlinked config at `path` (known as `config`) links to by a
/// relative path, carried as a file that config names by that path, so the
/// link placed with the config still leads to today's rules. A link by an
/// absolute path is read where it leads, as an absolute `plugins:` entry is.
fn linked_config(root: &Path, path: &Path, config: RepoFile, set: &mut CarrySet) -> Result<()> {
    let is_link = std::fs::symlink_metadata(path)
        .map_err(|e| Error::io(crate::error::IoAction::Read, path, e))?
        .file_type()
        .is_symlink();
    if !is_link {
        return Ok(());
    }
    let link =
        std::fs::read_link(path).map_err(|e| Error::io(crate::error::IoAction::Read, path, e))?;
    if link.is_absolute() {
        return Ok(());
    }
    let reference = crate::repo::slash(&link)
        .and_then(NonBlank::try_from)
        .map_err(|reason| Error::Repository {
            repo: root.to_path_buf(),
            reason,
        })?;
    let target = canonical(path)?;
    match inside(root, &target)? {
        Some(current) => set.files.push(Carried {
            source: target,
            current,
            kind: Kind::Config,
            how: How::ByReference { config, reference },
        }),
        None => set.unreachable.push(Unreachable {
            path: target,
            kind: Kind::Config,
            reason: Unreachability::ReferenceLeaves { config, reference },
        }),
    }
    Ok(())
}

/// Every instruction file in the working tree, repository-relative: a file or
/// a symlink named one of `names` that git does not ignore, tracked or not. A
/// gitignored one (a local note, one in `target/` or an installed dependency)
/// is not discovered.
pub fn instruction_files(root: &Path, names: &[FileName]) -> Result<Vec<RepoFile>> {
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
            action: crate::error::IoAction::FindInstructionFiles,
            path: root.to_path_buf(),
            reason: e.to_string(),
        })?;
        if entry.file_type().is_none_or(|kind| kind.is_dir()) {
            continue;
        }
        if !names.iter().any(|name| entry.file_name() == &**name) {
            continue;
        }
        if let Some(file) = inside(root, entry.path())? {
            found.insert(file);
        }
    }
    Ok(found.into_iter().collect())
}

/// Resolve today's carried files in the checkout at `root`.
pub fn resolve(root: &Path, names: &[FileName], today: &Today) -> Result<CarrySet> {
    let root = dunce::canonicalize(root)
        .map_err(|e| Error::io(crate::error::IoAction::Resolve, root, e))?;
    let mut set = CarrySet {
        config_names: today
            .config_names
            .iter()
            .cloned()
            .chain(
                HARNESS_NAMES
                    .iter()
                    .map(|name| FileName::try_from(*name).expect("a file name")),
            )
            .collect(),
        ..CarrySet::default()
    };
    let mut seen: BTreeSet<RepoFile> = BTreeSet::new();

    for current in instruction_files(&root, names)? {
        seen.insert(current.clone());
        set.files.push(Carried {
            source: root.join(&*current),
            current,
            kind: Kind::Instruction,
            how: How::ByDirectory,
        });
    }

    for file in &today.local_files {
        resolve_local(&root, file, &mut set, &mut seen)?;
    }

    let mut harness: Vec<PathBuf> = today
        .oneharness_config
        .iter()
        .map(|named| {
            let named = Path::new(&**named);
            if named.is_absolute() {
                named.to_path_buf()
            } else {
                root.join(named)
            }
        })
        .collect();
    harness.extend(today.oneharness_files.iter().map(|file| file.to_path_buf()));
    // The one oneharness discovers from the run's directory, carried whether
    // or not a config's named files take its place today.
    harness.extend(
        HARNESS_NAMES
            .iter()
            .map(|name| root.join(name))
            .filter(|path| path.is_file()),
    );
    for path in harness {
        let path = canonical(&path)?;
        let Some(current) = inside(&root, &path)? else {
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

fn resolve_local(
    root: &Path,
    file: &LocalFile,
    set: &mut CarrySet,
    seen: &mut BTreeSet<RepoFile>,
) -> Result<()> {
    match file {
        LocalFile::Config { path, .. } => {
            // Known by the name llmlint discovered it under: a symlinked
            // config stays a symlink at that name, never its target's path.
            let path = canonical_dir(path)?;
            match inside(root, &path)? {
                Some(current) => {
                    if seen.insert(current.clone()) {
                        set.files.push(Carried {
                            source: path.clone(),
                            current: current.clone(),
                            kind: Kind::Config,
                            how: How::ByDirectory,
                        });
                        linked_config(root, &path, current, set)?;
                    }
                }
                None => set.unreachable.push(Unreachable {
                    path,
                    kind: Kind::Config,
                    reason: Unreachability::ConfigOutside,
                }),
            }
        }
        LocalFile::Plugin {
            path,
            referenced_by,
            reference,
        } => {
            if Path::new(&**reference).is_absolute() {
                // Named by an absolute path: the snapshot's config reads it where it is.
                return Ok(());
            }
            let Referrer::Local(referenced_by) = referenced_by else {
                // A remote plugin names a local file only by its absolute
                // path, handled above; nothing else of it is carried.
                return Ok(());
            };
            let path = canonical(path)?;
            let by_path = canonical(referenced_by)?;
            let Some(config) = inside(root, &by_path)? else {
                // Loaded by a config outside the repository, which is not carried.
                return Ok(());
            };
            match inside(root, &path)? {
                Some(current) => {
                    let how = How::ByReference {
                        config,
                        reference: reference.clone(),
                    };
                    // Loaded the same way twice (two configs' merged
                    // `plugins:`), it is carried once.
                    let known = set
                        .files
                        .iter()
                        .any(|file| file.current == current && file.how == how);
                    if !known {
                        set.files.push(Carried {
                            source: path,
                            current,
                            kind: Kind::Plugin,
                            how,
                        });
                    }
                }
                None => set.unreachable.push(Unreachable {
                    path,
                    kind: Kind::Plugin,
                    reason: Unreachability::ReferenceLeaves {
                        config,
                        reference: reference.clone(),
                    },
                }),
            }
        }
    }
    Ok(())
}

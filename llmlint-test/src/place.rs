//! Steps 3 and 4 of a case: lay today's carried files over the snapshot at
//! their historical places, record that, then apply the commit's own change.
//!
//! A file discovered by its directory goes to that directory's historical
//! location, found by following the directory's tracked files back from HEAD
//! to the commit through each first-parent commit's renames; a file a config
//! names by a relative path goes to that path from where the config went; a
//! oneharness config resolved from the run's directory keeps its path. A file
//! whose place is not exactly one location is not carried, with a warning.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::Instant;

use onevcs::history::{self, Change, Commit, Snapshot};
use serde::Serialize;

use crate::carry::{Carried, CarrySet, How, Kind};
use crate::error::{Error, Result};
use crate::names::{CarriedFile, FileName, NonBlank, NoticeKey, RepoDir, RepoFile, WarningKey};
use crate::repo::{repo_file, slash, touched, Repo};
use crate::validate::{Refusal, RefusalKind};

/// Something a case's preparation noticed, under its stable key: a
/// [`WarningKey`], which fails the case under `--deny-warnings` unless
/// acknowledged, or a [`NoticeKey`], which never does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct Note<K> {
    /// The stable key (`instruction-not-placed:<path>`).
    pub key: K,
    /// What happened and why.
    pub message: String,
}

/// Where one carried file was placed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct Placement {
    /// Its current path.
    pub current: RepoFile,
    /// Where it sits in the judged tree.
    pub at: RepoFile,
    /// What it is.
    pub kind: Kind,
}

/// The instruction settings one case resolves to.
#[derive(Debug, Clone, Default)]
pub struct ResolvedInstructions {
    /// The instruction file names.
    pub names: Vec<FileName>,
    /// Current file -> historical directory.
    pub map: BTreeMap<RepoFile, RepoDir>,
    /// Current files never carried.
    pub ignore: Option<globset::GlobSet>,
}

impl ResolvedInstructions {
    fn ignored(&self, path: &str) -> bool {
        self.ignore.as_ref().is_some_and(|set| set.is_match(path))
    }
}

/// A case's preparation, laid out.
#[derive(Debug, Default)]
pub struct Plan {
    /// Every carried file placed, in carry order.
    pub placements: Vec<Placement>,
    /// Warnings, unacknowledged and acknowledged alike.
    pub warnings: Vec<Note<WarningKey>>,
    /// Notices.
    pub notices: Vec<Note<NoticeKey>>,
    /// Paths the commit changes whose change is left out of the judged tree.
    pub exclude: BTreeSet<RepoFile>,
    /// Every path the commit changes.
    pub changed: BTreeSet<RepoFile>,
    /// Commits walked following moves.
    pub commits_walked: usize,
    /// Seconds spent following moves.
    pub follow_secs: f64,
    sources: HashMap<RepoFile, PathBuf>,
    /// The config file names whose historical files the judged tree drops.
    config_names: BTreeSet<FileName>,
}

/// `dir/name`, or `name` at the root.
fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// The file `name` in the repository directory `dir`, or why the two name no
/// file in the repository: a name that reads as a drive at the root
/// (`C:notes`, a valid name in a subdirectory on Unix) does not.
fn file_in(dir: &str, name: &str) -> std::result::Result<RepoFile, String> {
    RepoFile::try_from(join(dir, name))
}

/// The directory of a repository-relative path (`""` at the root).
fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn base_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// `dir/reference` collapsed lexically, or `None` when it leaves the root or
/// names no file. Only on Windows is a `\` a separator, as llmlint reads it.
fn resolve_reference(dir: &str, reference: &str) -> Option<RepoFile> {
    let reference = if cfg!(windows) {
        reference.replace('\\', "/")
    } else {
        reference.to_string()
    };
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in reference.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    RepoFile::try_from(parts.join("/")).ok()
}

/// The historical directories (in the commit's tree) the tracked files of
/// each directory in `dirs` came from, following moves back from HEAD.
fn follow(
    repo: &Repo,
    commit: &Commit,
    dirs: &BTreeSet<String>,
    plan: &mut Plan,
) -> Result<BTreeMap<String, BTreeSet<String>>> {
    let started = Instant::now();
    let head_files = repo.head_files()?;
    let file = |path: &Path| {
        repo_file(path).map_err(|reason| Error::Repository {
            repo: repo.root.clone(),
            reason,
        })
    };
    // For each directory: its tracked files, each with how many trailing path
    // components lie below the directory (1 for a direct child).
    let mut tracked: Vec<(String, String, usize)> = Vec::new();
    for dir in dirs {
        let prefix = format!("{dir}/");
        let children: Vec<&RepoFile> = head_files
            .iter()
            .filter(|f| f.starts_with(&prefix) && !f[prefix.len()..].contains('/'))
            .collect();
        let chosen: Vec<&RepoFile> = if children.is_empty() {
            head_files
                .iter()
                .filter(|f| f.starts_with(&prefix))
                .collect()
        } else {
            children
        };
        for file in chosen {
            let depth = file[prefix.len()..].split('/').count();
            tracked.push((dir.clone(), file.to_string(), depth));
        }
    }
    // Paths as they stand in each older tree; `None` once a file was added.
    let mut paths: Vec<Option<String>> = tracked.iter().map(|(_, f, _)| Some(f.clone())).collect();
    if !tracked.is_empty() && repo.head.id != commit.id {
        let walk = repo.first_parents_since(&commit.id)?;
        refuse_cut_short(repo, commit, &walk, dirs)?;
        let mut reached = repo.head.id.clone();
        for step in &walk {
            plan.commits_walked += 1;
            let changes = repo.commit_changes(step)?;
            let mut renamed: HashMap<RepoFile, RepoFile> = HashMap::new();
            let mut added: BTreeSet<RepoFile> = BTreeSet::new();
            for change in changes.iter() {
                match change {
                    Change::Renamed { from, to } => {
                        renamed.insert(file(to)?, file(from)?);
                    }
                    Change::Added { path } => {
                        added.insert(file(path)?);
                    }
                    _ => {}
                }
            }
            for path in paths.iter_mut() {
                let Some(current) = path.as_ref() else {
                    continue;
                };
                if let Some(from) = renamed.get(current.as_str()) {
                    *path = Some(from.to_string());
                } else if added.contains(current.as_str()) {
                    *path = None;
                }
            }
            match step.parents.first() {
                Some(older) => reached = older.clone(),
                None => {
                    paths.iter_mut().for_each(|p| *p = None);
                    break;
                }
            }
        }
        // A commit merged in from a side branch: the walk stops at a commit in
        // its history, from which the paths move forward to the commit itself.
        if reached != commit.id && paths.iter().any(Option::is_some) {
            plan.commits_walked += 1;
            let changes = repo.changes(Some(&reached), &commit.id)?;
            let mut renamed: HashMap<RepoFile, RepoFile> = HashMap::new();
            let mut deleted: BTreeSet<RepoFile> = BTreeSet::new();
            for change in changes.iter() {
                match change {
                    Change::Renamed { from, to } => {
                        renamed.insert(file(from)?, file(to)?);
                    }
                    Change::Deleted { path } => {
                        deleted.insert(file(path)?);
                    }
                    _ => {}
                }
            }
            for path in paths.iter_mut() {
                let Some(current) = path.as_ref() else {
                    continue;
                };
                if let Some(to) = renamed.get(current.as_str()) {
                    *path = Some(to.to_string());
                } else if deleted.contains(current.as_str()) {
                    *path = None;
                }
            }
        }
    }
    let mut out: BTreeMap<String, BTreeSet<String>> =
        dirs.iter().map(|d| (d.clone(), BTreeSet::new())).collect();
    for ((dir, _, depth), path) in tracked.iter().zip(paths) {
        let Some(path) = path else { continue };
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() > *depth {
            let historical = parts[..parts.len() - depth].join("/");
            out.entry(dir.clone()).or_default().insert(historical);
        }
    }
    plan.follow_secs += started.elapsed().as_secs_f64();
    Ok(out)
}

/// Refuse a walk back from HEAD that a shallow clone cuts short before the
/// history `commit` shares with it: past the cut no move can be followed.
fn refuse_cut_short(
    repo: &Repo,
    commit: &Commit,
    walk: &[Commit],
    dirs: &BTreeSet<String>,
) -> Result<()> {
    let Some(remedy) = repo.shallow_remedy()? else {
        return Ok(());
    };
    let Some(older) = walk.last().and_then(|step| step.parents.first()) else {
        return Ok(());
    };
    if repo.commit(&older.0)?.is_some() {
        return Ok(());
    }
    let dirs: Vec<String> = dirs.iter().map(|dir| format!("{dir}/")).collect();
    Err(Error::Refused(Refusal::new(
        RefusalKind::HistoryMissing,
        format!(
            "the history between HEAD and commit {}, which says where {} stood then, is not in \
             this shallow clone. {remedy} Then run again",
            commit.id.0,
            dirs.join(", ")
        ),
    )))
}

fn not_placed_key(kind: Kind, current: &RepoFile) -> WarningKey {
    match kind {
        Kind::Instruction => WarningKey::InstructionNotPlaced(current.clone()),
        _ => WarningKey::CarriedNotPlaced(CarriedFile::Repo(current.clone())),
    }
}

fn needs_note(kind: Kind) -> &'static str {
    match kind {
        Kind::Plugin => " A carried config loads it, so that config will not load as today.",
        _ => "",
    }
}

/// Lay out a case: where each carried file goes, what is left out of the
/// judged tree, and every warning and notice. Reads history; writes nothing.
pub fn plan(
    repo: &Repo,
    commit: &Commit,
    carry: &CarrySet,
    rules: &ResolvedInstructions,
) -> Result<Plan> {
    let mut plan = Plan::default();
    let base = commit.parents.first();
    for change in repo.changes(base, &commit.id)?.iter() {
        let files = touched(change).map_err(|reason| Error::Repository {
            repo: repo.root.clone(),
            reason,
        })?;
        plan.changed.extend(files);
    }

    for unreachable in &carry.unreachable {
        let path = slash(&unreachable.path).map_err(|reason| Error::Repository {
            repo: repo.root.clone(),
            reason,
        })?;
        if rules.ignored(&path) {
            continue;
        }
        let file = CarriedFile::try_from(path.as_str()).map_err(|reason| Error::Repository {
            repo: repo.root.clone(),
            reason,
        })?;
        plan.warnings.push(Note {
            key: WarningKey::CarriedNotPlaced(file),
            message: format!(
                "{} {} is not carried: {}",
                unreachable.kind.noun(),
                path,
                unreachable.reason
            ),
        });
    }

    let wanted: Vec<&Carried> = carry
        .files
        .iter()
        .filter(|file| !rules.ignored(&file.current))
        .collect();
    let dirs: BTreeSet<String> = wanted
        .iter()
        .filter(|file| file.how == How::ByDirectory && !rules.map.contains_key(&file.current))
        .map(|file| parent(&file.current).to_string())
        .filter(|dir| !dir.is_empty())
        .collect();
    let history = follow(repo, commit, &dirs, &mut plan)?;

    // Current path -> where it went, for configs a reference resolves from.
    let mut placed: HashMap<RepoFile, RepoFile> = HashMap::new();
    let mut taken: HashMap<RepoFile, RepoFile> = HashMap::new();
    let mut not_placed = |plan: &mut Plan, file: &Carried, why: String| {
        plan.warnings.push(Note {
            key: not_placed_key(file.kind, &file.current),
            message: format!(
                "{} {} is not carried: {why}.{} Map it to a historical directory with \
                 instructions.map, or leave it out with instructions.ignore.",
                file.kind.noun(),
                file.current,
                needs_note(file.kind)
            ),
        });
    };

    for file in &wanted {
        let at = if let Some(dir) = rules.map.get(&file.current) {
            placed_in(&mut plan, file, dir, &mut not_placed)
        } else {
            match &file.how {
                How::Fixed => Some(file.current.clone()),
                How::ByDirectory => {
                    let dir = parent(&file.current);
                    if dir.is_empty() {
                        Some(file.current.clone())
                    } else {
                        let found: Vec<String> = history
                            .get(dir)
                            .map(|dirs| dirs.iter().cloned().collect())
                            .unwrap_or_default();
                        match found.as_slice() {
                            [historical] => placed_in(&mut plan, file, historical, &mut not_placed),
                            [] => {
                                not_placed(
                                    &mut plan,
                                    file,
                                    format!(
                                        "its directory {dir}/ has no historical counterpart \
                                         at commit {}",
                                        commit.id.0
                                    ),
                                );
                                None
                            }
                            _ => {
                                let listed: Vec<String> =
                                    found.iter().map(|d| format!("{d}/")).collect();
                                not_placed(
                                    &mut plan,
                                    file,
                                    format!(
                                        "its directory {dir}/ was split across several \
                                         historical directories ({})",
                                        listed.join(", ")
                                    ),
                                );
                                None
                            }
                        }
                    }
                }
                // Placed below, once the configs naming it are.
                How::ByReference { .. } => continue,
            }
        };
        let Some(at) = at else { continue };
        place_one(
            &mut plan,
            &mut placed,
            &mut taken,
            file,
            at,
            &mut not_placed,
        );
    }

    // A file configs name by relative paths goes where those paths lead from
    // the configs' places, once each naming config is settled (a rules file a
    // rules file loads waits for its loader); it must lead to one place.
    let mut pending: BTreeMap<RepoFile, Vec<&Carried>> = BTreeMap::new();
    for file in &wanted {
        if matches!(file.how, How::ByReference { .. }) && !rules.map.contains_key(&file.current) {
            pending.entry(file.current.clone()).or_default().push(file);
        }
    }
    // Files left out with the config that loads them, down the chain.
    let mut left_out: BTreeSet<RepoFile> = BTreeSet::new();
    // References from inside a loop of rules files (llmlint loads each once),
    // checked once both ends are placed.
    let mut looped: Vec<(&Carried, &RepoFile, &NonBlank)> = Vec::new();
    let waits = |file: &Carried, pending: &BTreeMap<RepoFile, Vec<&Carried>>| match &file.how {
        How::ByReference { config, .. } => pending.contains_key(config),
        _ => false,
    };
    loop {
        let mut ready: Vec<RepoFile> = pending
            .iter()
            .filter(|(_, refs)| refs.iter().all(|file| !waits(file, &pending)))
            .map(|(current, _)| current.clone())
            .collect();
        if ready.is_empty() {
            // Only loops remain, each file waiting on another. Enter one
            // where a settled config loads it, placing it by that config's
            // references alone; one no settled config loads is reached by
            // nothing carried.
            let Some(entry) = pending
                .iter()
                .find(|(_, refs)| refs.iter().any(|file| !waits(file, &pending)))
                .or_else(|| pending.iter().next())
                .map(|(current, _)| current.clone())
            else {
                break;
            };
            ready.push(entry);
        }
        for current in ready {
            let Some(refs) = pending.remove(&current) else {
                continue;
            };
            let mut targets: BTreeSet<Option<RepoFile>> = BTreeSet::new();
            let mut unplaced: BTreeSet<&str> = BTreeSet::new();
            let mut from_loop = 0usize;
            for file in &refs {
                if let How::ByReference { config, reference } = &file.how {
                    if pending.contains_key(config) {
                        looped.push((file, config, reference));
                        from_loop += 1;
                        continue;
                    }
                    match placed.get(config) {
                        Some(config_at) => {
                            targets.insert(resolve_reference(parent(config_at), reference));
                        }
                        // A config the settings leave out takes its files with it,
                        // and so does each file left out that way.
                        None if rules.ignored(config) || left_out.contains(config) => {}
                        None => {
                            unplaced.insert(config);
                        }
                    }
                }
            }
            let Some(&file) = refs.first() else {
                continue;
            };
            if targets.is_empty() {
                if from_loop == refs.len() {
                    not_placed(
                        &mut plan,
                        file,
                        "only rules files loading one another in a loop load it, and no carried \
                         config loads any of them"
                            .to_string(),
                    );
                } else if unplaced.is_empty() {
                    left_out.insert(current);
                } else {
                    let configs: Vec<&str> = unplaced.into_iter().collect();
                    not_placed(
                        &mut plan,
                        file,
                        format!(
                            "the config that loads it ({}) is not carried, so it has no place \
                             to be loaded from",
                            configs.join(", ")
                        ),
                    );
                }
                continue;
            }
            if targets.contains(&None) {
                not_placed(
                    &mut plan,
                    file,
                    "a config names it by a relative path that leaves the repository from \
                     where the config was placed"
                        .to_string(),
                );
                continue;
            }
            let targets: Vec<RepoFile> = targets.into_iter().flatten().collect();
            let [at] = targets.as_slice() else {
                not_placed(
                    &mut plan,
                    file,
                    format!(
                        "the configs naming it were placed apart, so it would belong at \
                         several places ({})",
                        targets
                            .iter()
                            .map(|t| t.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
                continue;
            };
            place_one(
                &mut plan,
                &mut placed,
                &mut taken,
                file,
                at.clone(),
                &mut not_placed,
            );
        }
    }

    // A reference from inside a loop must lead where its file was placed, or
    // the loop loads another file in the snapshot than it does today.
    for (file, config, reference) in looped {
        let (Some(config_at), Some(at)) = (placed.get(config), placed.get(&file.current)) else {
            continue;
        };
        let leads = resolve_reference(parent(config_at), reference);
        if leads.as_ref() == Some(at) {
            continue;
        }
        let at = at.clone();
        placed.remove(&file.current);
        taken.remove(&at);
        plan.sources.remove(&at);
        plan.placements.retain(|p| p.current != file.current);
        not_placed(
            &mut plan,
            file,
            format!(
                "{config}, in a loop of rules files loading one another, loads it by the \
                 relative path \"{reference}\", which leads from where {config} was placed to {}, \
                 not to {at}, where it was placed",
                leads.map_or_else(|| "outside the repository".to_string(), |l| l.to_string())
            ),
        );
    }

    // What the commit changes among the judged tree's carried kinds.
    let instruction_names: BTreeSet<&str> = rules.names.iter().map(|name| &**name).collect();
    plan.config_names = carry.config_names.iter().cloned().collect();
    let config_names = plan.config_names.clone();
    let placed_at: BTreeMap<&str, Kind> =
        plan.placements.iter().map(|p| (&*p.at, p.kind)).collect();
    for path in plan.changed.clone() {
        let name = base_name(&path);
        if let Some(kind) = placed_at.get(&*path) {
            if *kind != Kind::Instruction {
                plan.exclude.insert(path.clone());
                plan.warnings.push(Note {
                    key: WarningKey::ConfigChanged(path.clone()),
                    message: format!(
                        "commit {} changes {path}, where today's {} is placed; the rules under \
                         test are today's, so it stays at today's version and the commit's \
                         change to it is left out of the judged diff",
                        commit.id.0,
                        kind.noun()
                    ),
                });
            }
        } else if config_names.contains(name) {
            plan.exclude.insert(path.clone());
            plan.warnings.push(Note {
                key: WarningKey::ConfigChanged(path.clone()),
                message: format!(
                    "commit {} changes {path}, a config today's checkout does not carry there; \
                     the rules under test are today's, so it is left out of the judged tree and \
                     diff",
                    commit.id.0
                ),
            });
        }
        if instruction_names.contains(name) {
            plan.notices.push(Note {
                key: NoticeKey::InstructionChanged(path.clone()),
                message: format!(
                    "commit {} changes the instruction file {path}; the judged tree keeps the \
                     commit's version, so a rule about that change is judged on the change \
                     itself",
                    commit.id.0
                ),
            });
        }
    }
    // An instruction file the commit changes keeps the commit's version.
    let changed = plan.changed.clone();
    plan.placements
        .retain(|p| !(p.kind == Kind::Instruction && changed.contains(&*p.at)));
    Ok(plan)
}

/// Where `file` goes in the historical directory `dir`: its own name there,
/// or `None` with a warning when that names no file in the repository.
fn placed_in(
    plan: &mut Plan,
    file: &Carried,
    dir: &str,
    not_placed: &mut impl FnMut(&mut Plan, &Carried, String),
) -> Option<RepoFile> {
    match file_in(dir, base_name(&file.current)) {
        Ok(at) => Some(at),
        Err(reason) => {
            not_placed(
                plan,
                file,
                format!("its place in {dir:?} names no file in the repository: {reason}"),
            );
            None
        }
    }
}

fn place_one(
    plan: &mut Plan,
    placed: &mut HashMap<RepoFile, RepoFile>,
    taken: &mut HashMap<RepoFile, RepoFile>,
    file: &Carried,
    at: RepoFile,
    not_placed: &mut impl FnMut(&mut Plan, &Carried, String),
) {
    if let Some(other) = taken.get(&at) {
        not_placed(
            plan,
            file,
            format!("{other} is already placed at {at}, where it would go"),
        );
        return;
    }
    taken.insert(at.clone(), file.current.clone());
    placed.insert(file.current.clone(), at.clone());
    plan.sources.insert(at.clone(), file.source.clone());
    plan.placements.push(Placement {
        current: file.current.clone(),
        at,
        kind: file.kind,
    });
}

/// Every file in the snapshot at `tree`, repository-relative. One that cannot
/// be read fails the case: skipping it would leave a historical config or
/// instruction file in the judged tree.
fn tree_files(tree: &Path) -> Result<Vec<String>> {
    history::worktree_files(tree)
        .map_err(|e| Error::repository(tree, e))?
        .iter()
        .map(|file| {
            slash(&file.path).map_err(|reason| Error::Io {
                action: crate::error::IoAction::NameFile,
                path: tree.to_path_buf(),
                reason,
            })
        })
        .collect()
}

/// Copy `source` to `at` (repository-relative) in `tree`, a symlink as a
/// symlink. A historical directory on the way that is a symlink is refused:
/// writing through it could land outside the snapshot.
fn copy_one(tree: &Path, source: &Path, at: &str) -> Result<()> {
    let target = tree.join(at);
    let mut dir = tree.to_path_buf();
    let mut relative = PathBuf::new();
    for part in parent(at).split('/').filter(|p| !p.is_empty()) {
        dir.push(part);
        relative.push(part);
        match std::fs::symlink_metadata(&dir) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(Error::Io {
                    action: crate::error::IoAction::PlaceCarriedFile,
                    path: relative,
                    reason: format!(
                        "{at} would be written through this symlinked directory of the \
                         commit's tree; map the file elsewhere with instructions.map, or \
                         leave it out with instructions.ignore"
                    ),
                });
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(Error::io(crate::error::IoAction::Read, &dir, e)),
        }
    }
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| Error::io(crate::error::IoAction::Create, dir, e))?;
    }
    if std::fs::symlink_metadata(&target).is_ok() {
        std::fs::remove_file(&target)
            .map_err(|e| Error::io(crate::error::IoAction::Replace, &target, e))?;
    }
    let meta = std::fs::symlink_metadata(source)
        .map_err(|e| Error::io(crate::error::IoAction::Read, source, e))?;
    if meta.file_type().is_symlink() {
        let link = std::fs::read_link(source)
            .map_err(|e| Error::io(crate::error::IoAction::Read, source, e))?;
        #[cfg(unix)]
        return std::os::unix::fs::symlink(&link, &target)
            .map_err(|e| Error::io(crate::error::IoAction::Link, &target, e));
        // Windows creates a symlink only with Developer Mode or the privilege;
        // without them the file's contents stand in for the link. Testing that
        // needs a Windows host lacking the privilege, which no CI runner is
        // (GitHub's run as administrators): a job of its own, for a fallback
        // that is the same std::fs::copy every other placement performs and
        // the placement journeys prove. The symlink journey proves the link.
        #[cfg(windows)]
        {
            if std::os::windows::fs::symlink_file(&link, &target).is_ok() {
                return Ok(());
            }
        }
    }
    std::fs::copy(source, &target)
        .map(|_| ())
        .map_err(|e| Error::io(crate::error::IoAction::Copy, &target, e))
}

/// Seconds the steps of [`apply`] took.
#[derive(Debug, Default, Clone, Copy)]
pub struct Applied {
    /// Removing historical carried kinds and placing today's files.
    pub place_secs: f64,
    /// Recording that as the snapshot's HEAD, then applying the commit's change.
    pub apply_secs: f64,
}

/// Steps 3 and 4 on an open snapshot: drop the historical files of the
/// carried kinds (except a path the commit changes), place today's files,
/// record that, then stage the commit's change over it.
pub fn apply(
    snapshot: &mut Snapshot,
    commit: &Commit,
    plan: &Plan,
    rules: &ResolvedInstructions,
) -> Result<Applied> {
    let started = Instant::now();
    let tree = snapshot.path().to_path_buf();
    let instruction_names: BTreeSet<&str> = rules.names.iter().map(|name| &**name).collect();
    for path in tree_files(&tree)? {
        let name = base_name(&path);
        let config_kind = plan.config_names.contains(name);
        let instruction = instruction_names.contains(name);
        let keep = instruction && plan.changed.contains(path.as_str());
        if (config_kind || instruction) && !keep {
            let full = tree.join(&path);
            std::fs::remove_file(&full)
                .map_err(|e| Error::io(crate::error::IoAction::Remove, &full, e))?;
        }
    }
    for placement in &plan.placements {
        let source = &plan.sources[&placement.at];
        copy_one(&tree, source, &placement.at)?;
    }
    let place_secs = started.elapsed().as_secs_f64();
    let started = Instant::now();
    let lift = |e: onevcs::Error| Error::repository(&tree, e);
    snapshot
        .record("llmlint-test: the commit's parent, with today's instructions and configs")
        .map_err(lift)?;
    let restore: Vec<PathBuf> = plan
        .changed
        .iter()
        .filter(|path| !plan.exclude.contains(*path))
        .map(|path| PathBuf::from(&**path))
        .collect();
    if !restore.is_empty() {
        snapshot.restore_paths(&commit.id, &restore).map_err(lift)?;
    }
    Ok(Applied {
        place_secs,
        apply_secs: started.elapsed().as_secs_f64(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_resolves_from_its_config_and_never_leaves_the_root() {
        let file = |path: &str| Some(RepoFile::try_from(path).unwrap());
        assert_eq!(
            resolve_reference("svc", "../rules/a.yml"),
            file("rules/a.yml")
        );
        assert_eq!(resolve_reference("", "./a.yml"), file("a.yml"));
        assert_eq!(resolve_reference("a/b", "c/./d.yml"), file("a/b/c/d.yml"));
        assert_eq!(resolve_reference("", "../a.yml"), None);
        assert_eq!(resolve_reference("svc", ".."), None);
        // A literal `\` names no other path outside Windows.
        if cfg!(windows) {
            assert_eq!(resolve_reference("", r"rules\a.yml"), file("rules/a.yml"));
        } else {
            assert_eq!(resolve_reference("", r"rules\a.yml"), None);
        }
    }

    #[test]
    fn a_path_joins_its_directory_and_names_its_parent() {
        assert_eq!(join("", "AGENTS.md"), "AGENTS.md");
        assert_eq!(parent("a/b/AGENTS.md"), "a/b");
        assert_eq!(parent("AGENTS.md"), "");
    }

    #[test]
    fn a_place_naming_no_repository_file_is_a_warning_not_a_panic() {
        // `C:notes` is a file name in a subdirectory on Unix, but a drive at
        // the root: mapping it there must warn and carry nothing.
        let file = Carried {
            current: RepoFile::try_from("svc/C:notes").unwrap(),
            source: PathBuf::from("svc/C:notes"),
            kind: Kind::Instruction,
            how: How::ByDirectory,
        };
        let mut plan = Plan::default();
        let mut warned = Vec::new();
        let mut not_placed = |_: &mut Plan, file: &Carried, why: String| {
            warned.push((file.current.to_string(), why));
        };
        assert_eq!(placed_in(&mut plan, &file, "", &mut not_placed), None);
        assert_eq!(
            placed_in(&mut plan, &file, "api", &mut not_placed),
            Some(RepoFile::try_from("api/C:notes").unwrap())
        );
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert_eq!(warned[0].0, "svc/C:notes");
        assert!(warned[0].1.contains("names no file"), "{warned:?}");
    }
}

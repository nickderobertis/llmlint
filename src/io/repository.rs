//! What git says of the repository a directory is in. Every answer is
//! best-effort: a fact git cannot give is absent, never an error.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::history::documents::{CommitId, FilePath, RepositoryId};
use crate::history::identity::repository_of;
use crate::io::diff::git_command;

/// A checkout, as far as its history and `origin` go.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checkout {
    /// The hosted repository `origin` names.
    pub repository: Option<RepositoryId>,
    /// The commit checked out.
    pub commit: Option<CommitId>,
    /// The newest commit on that line the fetched `origin` holds.
    pub held: Option<CommitId>,
}

/// Reads checkouts, each once.
#[derive(Debug, Default)]
pub struct Checkouts {
    /// By the top of the work tree, as git names it.
    seen: BTreeMap<PathBuf, Checkout>,
}

impl Checkouts {
    /// The checkout `directory` is in, and the directory's path inside it, `None` at
    /// its root.
    pub fn of(&mut self, directory: &Path) -> Option<(Checkout, Option<FilePath>)> {
        let answer = git(
            directory,
            &["rev-parse", "--show-toplevel", "--show-prefix"],
        )?;
        let (top, prefix) = answer.split_once('\n')?;
        let checkout = self
            .seen
            .entry(PathBuf::from(top))
            .or_insert_with(|| read(directory));
        let inside = prefix.trim_end_matches('\n').trim_end_matches('/');
        Some((
            checkout.clone(),
            FilePath::try_from(inside.to_string()).ok(),
        ))
    }
}

fn read(directory: &Path) -> Checkout {
    Checkout {
        repository: git(directory, &["remote", "get-url", "origin"])
            .and_then(|address| repository_of(&address)),
        commit: commit(directory, "HEAD"),
        held: held(directory),
    }
}

/// The full id of the commit `revision` names.
pub fn commit(directory: &Path, revision: &str) -> Option<CommitId> {
    let revision = format!("{revision}^{{commit}}");
    let id = git(directory, &["rev-parse", "--verify", "--quiet", &revision])?;
    CommitId::try_from(id.trim().to_string()).ok()
}

fn held(directory: &Path) -> Option<CommitId> {
    let fetched = git(
        directory,
        &["for-each-ref", "--count=1", "refs/remotes/origin/"],
    )?;
    if fetched.trim().is_empty() {
        return None;
    }
    let own = git(
        directory,
        &[
            "rev-list",
            "--boundary",
            "HEAD",
            "--not",
            "--remotes=origin",
        ],
    )?;
    if own.trim().is_empty() {
        return commit(directory, "HEAD");
    }
    // Where commits of this checkout's own meet ones `origin` holds.
    let met: Vec<&str> = own.lines().filter_map(|l| l.strip_prefix('-')).collect();
    if met.is_empty() {
        return None;
    }
    let mut newest = vec!["rev-list", "--no-walk=sorted"];
    newest.extend(met);
    let sorted = git(directory, &newest)?;
    CommitId::try_from(sorted.lines().next()?.to_string()).ok()
}

fn git(directory: &Path, args: &[&str]) -> Option<String> {
    let output = git_command("git", directory).args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

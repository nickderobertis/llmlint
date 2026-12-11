//! The user's repository, read only through onevcs's `history` module, with
//! the reads several cases share cached for one command.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use onevcs::history::{self, Change, Commit};
use onevcs::Sha;

use crate::error::{Error, Result};
use crate::names::RepoFile;

/// The user's checkout, and what one command has read of its history.
#[derive(Debug)]
pub struct Repo {
    /// The working tree's root.
    pub root: PathBuf,
    /// The checkout's HEAD commit (H).
    pub head: Commit,
    head_files: OnceLock<BTreeSet<RepoFile>>,
    history: OnceLock<Vec<Commit>>,
    shallow: OnceLock<bool>,
    commits: Mutex<HashMap<String, Option<Commit>>>,
    changes: Mutex<HashMap<String, Arc<Vec<Change>>>>,
}

/// Lift an onevcs error into this package's, naming the repository.
fn read_error(repo: &Path) -> impl Fn(onevcs::Error) -> Error + '_ {
    move |error| Error::repository(repo, error)
}

/// The working tree root holding `start`: the nearest directory, `start` or
/// above, with a `.git` entry (a directory, or a worktree's file).
pub fn find_root(start: &Path) -> Result<PathBuf> {
    let start = std::path::absolute(start)
        .map_err(|e| Error::io(crate::error::IoAction::Resolve, start, e))?;
    start
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            Error::Usage(format!(
                "{} is not inside a git repository; run llmlint-test in the repository whose \
                 commits the cases register",
                start.display()
            ))
        })
}

/// A path as git spells it: `/`-separated. A path that is not UTF-8 is
/// refused, naming it, rather than placed or compared under a mangled name.
/// Only Windows separates with `\`; elsewhere it is a literal character of a
/// name, kept so the repository-path grammar refuses it rather than aliasing
/// another path.
pub fn slash(path: &Path) -> std::result::Result<String, String> {
    path.to_str()
        .map(|text| {
            if cfg!(windows) {
                text.replace('\\', "/")
            } else {
                text.to_string()
            }
        })
        .ok_or_else(|| {
            format!(
                "{} is not UTF-8, so no case can name or place it",
                path.display()
            )
        })
}

/// A path git or the working tree reports, as a repository file: refused,
/// naming it, when it is not UTF-8 or names no file in the repository.
pub fn repo_file(path: &Path) -> std::result::Result<RepoFile, String> {
    RepoFile::try_from(slash(path)?)
}

impl Repo {
    /// Open the checkout holding `start`.
    pub fn open(start: &Path) -> Result<Repo> {
        let root = find_root(start)?;
        let head = history::commit(&root, "HEAD")
            .map_err(read_error(&root))?
            .ok_or_else(|| {
                Error::Usage(format!(
                    "the repository at {} has no commit at HEAD",
                    root.display()
                ))
            })?;
        Ok(Repo {
            root,
            head,
            head_files: OnceLock::new(),
            history: OnceLock::new(),
            shallow: OnceLock::new(),
            commits: Mutex::new(HashMap::new()),
            changes: Mutex::new(HashMap::new()),
        })
    }

    fn lift(&self) -> impl Fn(onevcs::Error) -> Error + '_ {
        read_error(&self.root)
    }

    /// The commit `rev` names, if present.
    pub fn commit(&self, rev: &str) -> Result<Option<Commit>> {
        if let Some(known) = self.commits.lock().expect("lock").get(rev) {
            return Ok(known.clone());
        }
        let found = history::commit(&self.root, rev).map_err(self.lift())?;
        self.commits
            .lock()
            .expect("lock")
            .insert(rev.to_string(), found.clone());
        Ok(found)
    }

    /// Whether `ancestor` is in `descendant`'s history.
    pub fn is_ancestor(&self, ancestor: &Sha, descendant: &Sha) -> Result<bool> {
        history::is_ancestor(&self.root, ancestor, descendant).map_err(self.lift())
    }

    /// Whether the checkout is a shallow clone.
    pub fn is_shallow(&self) -> Result<bool> {
        if let Some(known) = self.shallow.get() {
            return Ok(*known);
        }
        let shallow = history::is_shallow(&self.root).map_err(self.lift())?;
        Ok(*self.shallow.get_or_init(|| shallow))
    }

    /// Every path tracked at HEAD.
    pub fn head_files(&self) -> Result<&BTreeSet<RepoFile>> {
        if let Some(files) = self.head_files.get() {
            return Ok(files);
        }
        let listed = history::changes(&self.root, None, &self.head.id).map_err(self.lift())?;
        let files = listed
            .into_iter()
            .filter_map(|change| match change {
                Change::Added { path } => Some(repo_file(&path)),
                _ => None,
            })
            .collect::<std::result::Result<BTreeSet<_>, _>>()
            .map_err(|reason| Error::Repository {
                repo: self.root.clone(),
                reason,
            })?;
        Ok(self.head_files.get_or_init(|| files))
    }

    /// Every commit in HEAD's history, newest first.
    pub fn history(&self) -> Result<&[Commit]> {
        if let Some(all) = self.history.get() {
            return Ok(all);
        }
        let all = history::log(&self.root, None, &self.head.id, false).map_err(self.lift())?;
        Ok(self.history.get_or_init(|| all))
    }

    /// The commits HEAD's first-parent chain holds that `commit` does not,
    /// newest first.
    pub fn first_parents_since(&self, commit: &Sha) -> Result<Vec<Commit>> {
        history::log(&self.root, Some(commit), &self.head.id, true).map_err(self.lift())
    }

    /// The changes from `from`'s tree (the empty tree for `None`) to `to`'s.
    pub fn changes(&self, from: Option<&Sha>, to: &Sha) -> Result<Arc<Vec<Change>>> {
        let key = format!(
            "{}..{}",
            from.map_or("", |sha| sha.0.as_str()),
            to.0.as_str()
        );
        if let Some(known) = self.changes.lock().expect("lock").get(&key) {
            return Ok(Arc::clone(known));
        }
        let read = Arc::new(history::changes(&self.root, from, to).map_err(self.lift())?);
        self.changes
            .lock()
            .expect("lock")
            .insert(key, Arc::clone(&read));
        Ok(read)
    }

    /// The changes a commit made against its first parent.
    pub fn commit_changes(&self, commit: &Commit) -> Result<Arc<Vec<Change>>> {
        self.changes(commit.parents.first(), &commit.id)
    }

    /// Read each of `commits`' changes against its first parent into the
    /// cache, `workers` at a time, so cases following moves through the same
    /// history read each commit once between them. A failed read is left for
    /// the case that needs it to report.
    pub fn prefetch_changes(&self, commits: &[Commit], workers: usize) {
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..workers.clamp(1, commits.len().max(1)) {
                scope.spawn(|| {
                    while let Some(commit) =
                        commits.get(next.fetch_add(1, std::sync::atomic::Ordering::SeqCst))
                    {
                        // Only a cache fill: a failed read is not cached, so
                        // the case that needs this commit reads it again and
                        // reports the error itself.
                        let _ = self.commit_changes(commit);
                    }
                });
            }
        });
    }

    /// The likely counterpart of a commit that left the checkout's history: the
    /// newest commit in HEAD's history with the same subject line.
    pub fn counterpart(&self, subject: Option<&str>) -> Result<Option<Commit>> {
        let Some(subject) = subject.filter(|s| !s.trim().is_empty()) else {
            return Ok(None);
        };
        Ok(self
            .history()?
            .iter()
            .find(|commit| commit.summary == subject)
            .cloned())
    }
}

/// The files a change touches: both sides of a rename. A path git reports
/// that names no file in the repository is refused, naming it.
pub fn touched(change: &Change) -> std::result::Result<Vec<RepoFile>, String> {
    let paths = match change {
        Change::Added { path }
        | Change::Deleted { path }
        | Change::Modified { path }
        | Change::TypeChanged { path } => vec![path],
        Change::Renamed { from, to } => vec![from, to],
    };
    paths.into_iter().map(|path| repo_file(path)).collect()
}

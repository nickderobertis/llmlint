//! The user's repository, reached only through onevcs's `history` module, with
//! the reads several cases share cached for one command.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use onevcs::history::{self, Change, ChangeFetch, ChangeNumber, Commit};
use onevcs::Sha;

use crate::error::{Error, Result};
use crate::names::{PullRequest, RepoFile};
use crate::patch::Patch;

/// The user's checkout, and what one command has read of its history.
#[derive(Debug)]
pub struct Repo {
    /// The working tree's root.
    pub root: PathBuf,
    /// The checkout's HEAD commit (H).
    pub head: Commit,
    head_files: OnceLock<BTreeSet<RepoFile>>,
    histories: Mutex<HashMap<String, Arc<Vec<Commit>>>>,
    shallow_remedy: OnceLock<Option<String>>,
    commits: Mutex<HashMap<String, Option<Commit>>>,
    changes: Mutex<HashMap<String, Arc<Vec<Change>>>>,
}

/// Lift an onevcs error into this package's, naming the repository.
fn read_error(repo: &Path) -> impl Fn(onevcs::Error) -> Error + '_ {
    move |error| Error::repository(repo, error)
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
        let root = history::worktree_root(start)
            .map_err(read_error(start))?
            .ok_or_else(|| {
                Error::Usage(format!(
                    "{} is not inside a git repository; run llmlint-test in the repository whose \
                     commits the cases register",
                    start.display()
                ))
            })?;
        // Spelled as every other path here is, so the two compare.
        let root = dunce::canonicalize(&root)
            .map_err(|e| Error::io(crate::error::IoAction::Resolve, &root, e))?;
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
            histories: Mutex::new(HashMap::new()),
            shallow_remedy: OnceLock::new(),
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

    /// Whether `commit` is `tip` or in its history. A shallow clone that holds
    /// commits from below its boundary (a fetched pull request's) is read
    /// through that boundary, so none of them reads as rewritten out.
    pub fn holds(&self, tip: &Sha, commit: &Sha) -> Result<bool> {
        let mut seen = BTreeSet::from([tip.0.clone()]);
        let mut tips = vec![tip.clone()];
        while let Some(tip) = tips.pop() {
            if history::is_ancestor(&self.root, commit, &tip).map_err(self.lift())? {
                return Ok(true);
            }
            if self.shallow_remedy()?.is_none() {
                break;
            }
            let above = self.history(&tip)?;
            let ids: BTreeSet<&str> = above.iter().map(|c| c.id.0.as_str()).collect();
            for parent in above.iter().flat_map(|c| &c.parents) {
                if !ids.contains(parent.0.as_str())
                    && seen.insert(parent.0.clone())
                    && self.commit(&parent.0)?.is_some()
                {
                    tips.push(parent.clone());
                }
            }
        }
        Ok(false)
    }

    /// How to bring in the history a shallow clone lacks; `None` when the
    /// checkout is not one.
    pub fn shallow_remedy(&self) -> Result<Option<&str>> {
        if self.shallow_remedy.get().is_none() {
            let remedy = history::shallow_remedy(&self.root).map_err(self.lift())?;
            self.shallow_remedy.get_or_init(|| remedy);
        }
        Ok(self.shallow_remedy.get().and_then(Option::as_deref))
    }

    /// The head of `pull_request` as the checkout already holds it, read with
    /// no network access.
    pub fn pull_request_head(&self, pull_request: PullRequest) -> Result<Option<Sha>> {
        history::change_head(&self.root, ChangeNumber(pull_request.number())).map_err(self.lift())
    }

    /// Fetch every one of `pull_requests`' histories from `origin` in one call.
    /// No branch, HEAD, index or working tree is touched.
    pub fn fetch_pull_requests(
        &self,
        pull_requests: &BTreeSet<PullRequest>,
    ) -> Result<BTreeMap<PullRequest, ChangeFetch>> {
        let numbers: Vec<ChangeNumber> = pull_requests
            .iter()
            .map(|pull_request| ChangeNumber(pull_request.number()))
            .collect();
        let fetched = history::fetch_changes(&self.root, &numbers).map_err(self.lift())?;
        // A commit absent before may be here now.
        self.commits
            .lock()
            .expect("lock")
            .retain(|_, commit| commit.is_some());
        Ok(fetched
            .into_iter()
            .map(|answer| (PullRequest::from(answer.change.0), answer.outcome))
            .collect())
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

    /// Every commit in `tip`'s history, newest first.
    fn history(&self, tip: &Sha) -> Result<Arc<Vec<Commit>>> {
        if let Some(known) = self.histories.lock().expect("lock").get(&tip.0) {
            return Ok(Arc::clone(known));
        }
        let read = Arc::new(history::log(&self.root, None, tip, false).map_err(self.lift())?);
        self.histories
            .lock()
            .expect("lock")
            .insert(tip.0.clone(), Arc::clone(&read));
        Ok(read)
    }

    /// The commits HEAD's first-parent chain holds that `commit` does not,
    /// newest first, past a shallow clone's boundary as far as the clone holds
    /// them.
    pub fn first_parents_since(&self, commit: &Sha) -> Result<Vec<Commit>> {
        let since =
            |tip: &Sha| history::log(&self.root, Some(commit), tip, true).map_err(self.lift());
        let mut walk = since(&self.head.id)?;
        if self.shallow_remedy()?.is_none() {
            return Ok(walk);
        }
        while let Some(older) = walk.last().and_then(|step| step.parents.first()).cloned() {
            if self.commit(&older.0)?.is_none() || self.holds(commit, &older)? {
                break;
            }
            walk.extend(since(&older)?);
        }
        Ok(walk)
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

    /// A commit's own change, as a diff against its first parent.
    pub fn commit_patch(&self, commit: &Commit) -> Result<Patch> {
        let bytes =
            history::patch(&self.root, commit.parents.first(), &commit.id).map_err(self.lift())?;
        Patch::read(&bytes).map_err(|reason| Error::Repository {
            repo: self.root.clone(),
            reason,
        })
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

    /// The likely counterpart of a commit that left `tip`'s history: the
    /// newest commit there with the same subject line.
    pub fn counterpart(&self, tip: &Sha, subject: Option<&str>) -> Result<Option<Commit>> {
        let Some(subject) = subject.filter(|s| !s.trim().is_empty()) else {
            return Ok(None);
        };
        Ok(self
            .history(tip)?
            .iter()
            .find(|commit| commit.summary == subject)
            .cloned())
    }
}

/// The paths a change touches: both sides of a rename.
pub fn paths(change: &Change) -> Vec<&Path> {
    match change {
        Change::Added { path }
        | Change::Deleted { path }
        | Change::Modified { path }
        | Change::TypeChanged { path } => vec![path],
        Change::Renamed { from, to } => vec![from, to],
    }
}

/// [`paths`], as repository files. A path git reports that names no file in the
/// repository is refused, naming it.
pub fn touched(change: &Change) -> std::result::Result<Vec<RepoFile>, String> {
    paths(change).into_iter().map(repo_file).collect()
}

//! Step 1 of every case, before anything else and with no model turn: is the
//! registered commit still the one the case was registered on, in the history
//! the case names (the checkout's, or a pull request's), with the stored base
//! as its only parent? A refusal says what moved; a shallow clone's missing
//! history is never called a rewrite.

use std::collections::{BTreeMap, BTreeSet};

use onevcs::history::{ChangeFetch, Commit};
use onevcs::Sha;
use serde::{Deserialize, Serialize};

use crate::at::At;
use crate::cases::Case;
use crate::error::{Error, Result};
use crate::names::{CaseName, CommitId, NonBlank, PullRequest, RuleName};
use crate::repo::Repo;

/// What kind of refusal a [`Refusal`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RefusalKind {
    /// The commit is gone from a full clone: history was rewritten.
    CommitMissing,
    /// The commit or its base is not in a shallow clone.
    HistoryMissing,
    /// The commit is readable but not in the history it was registered from:
    /// HEAD's, or its pull request's.
    NotInHistory,
    /// The history of the pull request the case names could not be had.
    PullRequestUnavailable,
    /// The commit is a merge.
    MergeCommit,
    /// The stored base is not the commit's only parent.
    BaseMismatch,
    /// `register` was given something that names no commit.
    NotACommit,
    /// An expectation names a rule no config declares today.
    UnknownRule,
    /// An expectation decided from a rule's rationale, whose rationales are off.
    RationalesOff,
    /// An `at` expectation names a place that is not in the commit's change.
    PlaceNotInChange,
}

impl std::fmt::Display for RefusalKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let word = serde_json::to_value(self).expect("a kind serializes");
        f.write_str(word.as_str().expect("a kind is a string"))
    }
}

/// Why a case (or a commit given to `register`) is refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Refusal {
    /// What kind it is.
    pub kind: RefusalKind,
    /// What moved, and what to do.
    pub message: String,
}

impl Refusal {
    /// A refusal of `kind`, saying `message`.
    pub fn new(kind: RefusalKind, message: String) -> Self {
        Refusal { kind, message }
    }
}

fn short(sha: &Sha) -> &str {
    &sha.0[..sha.0.len().min(12)]
}

/// Who asks whether a commit can be a case's, as a refusal names it.
#[derive(Debug, Clone, Copy)]
pub enum Asker<'a> {
    /// A case in a case file.
    Case(&'a CaseName),
    /// `register`, with the revision it was given.
    Register(&'a str),
}

impl std::fmt::Display for Asker<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Asker::Case(name) => write!(f, "case {name:?}"),
            Asker::Register(rev) => write!(f, "commit {rev:?}"),
        }
    }
}

/// The history a case's commit must be in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Within {
    /// HEAD's.
    Head,
    /// A pull request's, up to its head.
    PullRequest {
        /// The pull request.
        pull_request: PullRequest,
        /// Its head commit.
        head: Sha,
    },
}

impl Within {
    fn tip<'a>(&'a self, repo: &'a Repo) -> &'a Sha {
        match self {
            Within::Head => &repo.head.id,
            Within::PullRequest { head, .. } => head,
        }
    }

    /// `, nor in pull request #12's history (head 1a2b3c4d5e6f)`, or nothing
    /// for HEAD's.
    pub fn nor_clause(&self) -> String {
        match self {
            Within::Head => String::new(),
            Within::PullRequest { pull_request, head } => {
                format!(", nor in {pull_request}'s history (head {})", short(head))
            }
        }
    }
}

/// What one command knows of a pull request's history.
#[derive(Debug, Default)]
struct Known {
    /// The head the clone held before any fetch.
    local: Option<Sha>,
    /// What `origin`'s host answered, when it was asked.
    fetched: Option<ChangeFetch>,
}

/// The pull requests one command's cases name, their histories made available.
#[derive(Debug, Default)]
pub struct PullRequests(BTreeMap<PullRequest, Known>);

impl PullRequests {
    /// Make the history of every pull request in `wanted` available, each with
    /// a revision it should hold. Those the clone already holds with that
    /// commit are left alone; the rest are fetched in one call.
    pub fn gather<'a>(
        repo: &Repo,
        wanted: impl IntoIterator<Item = (PullRequest, &'a str)>,
    ) -> Result<PullRequests> {
        let mut known: BTreeMap<PullRequest, Known> = BTreeMap::new();
        let mut missing = BTreeSet::new();
        for (pull_request, rev) in wanted {
            let local = match known.get(&pull_request) {
                Some(seen) => seen.local.clone(),
                None => repo.pull_request_head(pull_request)?,
            };
            if !held(repo, local.as_ref(), rev)? {
                missing.insert(pull_request);
            }
            known.entry(pull_request).or_default().local = local;
        }
        if !missing.is_empty() {
            for (pull_request, outcome) in repo.fetch_pull_requests(&missing)? {
                known.entry(pull_request).or_default().fetched = Some(outcome);
            }
        }
        Ok(PullRequests(known))
    }

    /// The history `rev` must be in: HEAD's with no `pull_request`, else that
    /// pull request's, or the refusal saying why it could not be had. A failed
    /// fetch refuses only a commit the clone's own copy does not hold.
    pub fn within(
        &self,
        repo: &Repo,
        pull_request: Option<PullRequest>,
        rev: &str,
        asker: Asker<'_>,
    ) -> Result<std::result::Result<Within, Refusal>> {
        let Some(pull_request) = pull_request else {
            return Ok(Ok(Within::Head));
        };
        let known = self.0.get(&pull_request);
        let local = known.and_then(|known| known.local.as_ref());
        let head = match known.and_then(|known| known.fetched.as_ref()) {
            Some(ChangeFetch::Available { head }) => head,
            Some(failed) => match local {
                Some(head) if held(repo, Some(head), rev)? => head,
                _ => return Ok(Err(unavailable(asker, pull_request, failed))),
            },
            None => match local {
                Some(head) => head,
                None => {
                    return Err(Error::Repository {
                        repo: repo.root.clone(),
                        reason: format!("{pull_request} was never asked for"),
                    })
                }
            },
        };
        Ok(Ok(Within::PullRequest {
            pull_request,
            head: head.clone(),
        }))
    }
}

/// Whether the clone's copy of a pull request, at `head`, holds `rev`.
fn held(repo: &Repo, head: Option<&Sha>, rev: &str) -> Result<bool> {
    match (head, repo.commit(rev)?) {
        (Some(head), Some(commit)) => repo.holds(head, &commit.id),
        _ => Ok(false),
    }
}

/// The refusal for a pull request whose history `failed` to be had.
fn unavailable(asker: Asker<'_>, pull_request: PullRequest, failed: &ChangeFetch) -> Refusal {
    // git's words, its line breaks and advice paragraphs run together.
    let line = |detail: &str| detail.split_whitespace().collect::<Vec<_>>().join(" ");
    let why = match failed {
        ChangeFetch::NoOrigin => "this clone has no `origin` remote to fetch it from; add the \
                                  repository it was opened on as `origin`"
            .to_string(),
        ChangeFetch::UnsupportedHost { identity } => format!(
            "`origin` is {identity}, on a host llmlint-test cannot fetch pull requests from"
        ),
        ChangeFetch::NotOnHost => {
            "`origin`'s host has no pull request of that number; correct the number".to_string()
        }
        ChangeFetch::Denied { detail } => format!(
            "`origin`'s host refused access; check the credentials git uses for `origin` ({})",
            line(detail)
        ),
        ChangeFetch::Unreachable { detail } => format!(
            "`origin`'s host could not be reached; run again once it can be ({})",
            line(detail)
        ),
        // An answer a later onevcs adds: passed on as it is.
        other => format!("{other:?}"),
    };
    Refusal::new(
        RefusalKind::PullRequestUnavailable,
        format!("{asker}: the history of {pull_request} is unavailable: {why}"),
    )
}

/// The sentence naming a likely counterpart in the history the commit left, or
/// nothing.
fn counterpart_clause(repo: &Repo, within: &Within, subject: Option<&str>) -> Result<String> {
    let history = match within {
        Within::Head => "today's history".to_string(),
        Within::PullRequest { pull_request, .. } => format!("{pull_request}'s history now"),
    };
    Ok(match repo.counterpart(within.tip(repo), subject)? {
        Some(found) => {
            let parent = found
                .parents
                .first()
                .map_or_else(|| "none, a root commit".to_string(), |p| p.0.clone());
            format!(
                "; its likely counterpart in {history} is {} (parent {parent}), with \
                 the same subject {:?}: register that commit instead",
                found.id.0, found.summary
            )
        }
        None => String::new(),
    })
}

/// The refusal for a commit that is not in the clone at all.
fn absent(
    repo: &Repo,
    commit_id: &CommitId,
    within: &Within,
    subject: Option<&str>,
    asker: Asker<'_>,
) -> Result<Refusal> {
    let nor = within.nor_clause();
    if let Some(remedy) = repo.shallow_remedy()? {
        return Ok(Refusal::new(
            RefusalKind::HistoryMissing,
            format!(
                "{asker}: commit {commit_id} is not in this shallow clone{nor}, so the history \
                 it needs is missing. {remedy} Then run again"
            ),
        ));
    }
    let counterpart = counterpart_clause(repo, within, subject)?;
    Ok(Refusal::new(
        RefusalKind::CommitMissing,
        match within {
            Within::Head => format!(
                "{asker}: commit {commit_id} is no longer in the repository, so history was \
                 rewritten{counterpart}"
            ),
            Within::PullRequest { .. } => format!(
                "{asker}: commit {commit_id} is no longer in the repository{nor}: the pull \
                 request was force-pushed or rewritten. Re-register the case at a commit it \
                 holds now{counterpart}"
            ),
        },
    ))
}

/// The checks a commit must pass to be a case's commit, in order: present, in
/// the history it was registered from, not a merge. `register` applies exactly
/// these.
pub fn check_commit(
    repo: &Repo,
    commit_id: &CommitId,
    within: &Within,
    subject: Option<&NonBlank>,
    asker: Asker<'_>,
) -> Result<std::result::Result<Commit, Refusal>> {
    let subject = subject.map(|s| &**s);
    let Some(commit) = repo.commit(commit_id)? else {
        return Ok(Err(absent(repo, commit_id, within, subject, asker)?));
    };
    let tip = within.tip(repo);
    if !repo.holds(tip, &commit.id)? {
        let counterpart = counterpart_clause(repo, within, subject)?;
        let (id, tip) = (&commit.id.0, short(tip));
        return Ok(Err(Refusal::new(
            RefusalKind::NotInHistory,
            match (within, asker) {
                (Within::Head, _) => format!(
                    "{asker}: commit {id} is no longer part of the checkout's history (HEAD \
                     {tip}): it was reordered or rewritten out of it{counterpart}"
                ),
                (Within::PullRequest { pull_request, .. }, Asker::Case(_)) => format!(
                    "{asker}: commit {id} is no longer part of {pull_request}'s history (head \
                     {tip}): the pull request was force-pushed or rewritten. Re-register the \
                     case at a commit it holds now{counterpart}"
                ),
                (Within::PullRequest { pull_request, .. }, Asker::Register(_)) => format!(
                    "{asker}: commit {id} is not part of {pull_request}'s history (head {tip}); \
                     register a commit it holds now, or name the pull request that holds this one"
                ),
            },
        )));
    }
    if commit.parents.len() > 1 {
        let parents: Vec<&str> = commit.parents.iter().map(|p| p.0.as_str()).collect();
        return Ok(Err(Refusal::new(
            RefusalKind::MergeCommit,
            format!(
                "{asker}: commit {} is a merge (parents {}); register the commit that brought \
                 the change in on its branch, or a squash of it, instead",
                commit.id.0,
                parents.join(", ")
            ),
        )));
    }
    Ok(Ok(commit))
}

/// Step 1 for a case: the history it names, [`check_commit`], then the stored
/// base against the commit's actual parents, then the base's presence.
pub fn check_case(
    repo: &Repo,
    pull_requests: &PullRequests,
    case: &Case,
) -> Result<std::result::Result<Commit, Refusal>> {
    let base = case.base.as_deref();
    let asker = Asker::Case(&case.name);
    let within = match pull_requests.within(repo, case.pull_request, &case.commit, asker)? {
        Ok(within) => within,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let subject = case.subject.as_ref();
    let commit = match check_commit(repo, &case.commit, &within, subject, asker)? {
        Ok(commit) => commit,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let actual: Vec<&str> = commit.parents.iter().map(|p| p.0.as_str()).collect();
    let matches = match base {
        Some(base) => actual == [base],
        None => actual.is_empty(),
    };
    if !matches {
        let actual = if actual.is_empty() {
            "none (a root commit)".to_string()
        } else {
            actual.join(", ")
        };
        return Ok(Err(Refusal::new(
            RefusalKind::BaseMismatch,
            format!(
                "{asker}: the stored base is {} but commit {}'s actual parent is {actual}; the \
                 stored base was edited, or the commit is not the one registered. Re-register \
                 the commit (`llmlint-test register`) to store its real parent",
                base.unwrap_or("null (a root commit)"),
                commit.id.0
            ),
        )));
    }
    // The base is the commit's parent here, which a full clone always holds
    // (git keeps a commit's parents with it); only a shallow clone's boundary
    // commit lacks its parent, and that is history missing, never a rewrite.
    if let (Some(base), Some(remedy)) = (base, repo.shallow_remedy()?) {
        if repo.commit(base)?.is_none() {
            return Ok(Err(Refusal::new(
                RefusalKind::HistoryMissing,
                format!(
                    "{asker}: base {base} is not in this shallow clone, so the history the case \
                     needs is missing. {remedy} Then run again"
                ),
            )));
        }
    }
    Ok(Ok(commit))
}

/// A refusal for a rule today's configs do not declare.
pub fn unknown_rule(name: &CaseName, rule: &RuleName) -> Refusal {
    Refusal::new(
        RefusalKind::UnknownRule,
        format!(
            "case {name:?}: an expectation names rule {rule:?}, which no config llmlint loads \
             today declares; fix the rule's name"
        ),
    )
}

/// A refusal for a place the commit's change does not hold, saying `why`.
pub fn place_not_in_change(name: &CaseName, rule: &RuleName, at: &At, why: &str) -> Refusal {
    Refusal::new(
        RefusalKind::PlaceNotInChange,
        format!("case {name:?}: rule {rule:?} is expected at {at}: {why}"),
    )
}

/// Which setting turned a rule's rationales off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RationalesOffBy {
    /// The rule's own `rationale: false`, which wins over every run setting.
    Rule,
    /// The run's setting: today's config, the environment or `llmlint.args`.
    Run,
}

/// An expectation only a rule's rationale can decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NeedsRationale {
    /// A `rationale`.
    Rationale,
    /// An `at` on a rule the case expects to pass, of which llmlint names no
    /// line.
    PassingPlace,
}

/// A refusal for an expectation needing the rationale of a rule whose
/// rationales are off.
pub fn rationales_off(
    name: &CaseName,
    rule: &RuleName,
    needs: NeedsRationale,
    by: RationalesOffBy,
) -> Refusal {
    let expectation = match needs {
        NeedsRationale::Rationale => format!("a rationale expectation on rule {rule:?}"),
        NeedsRationale::PassingPlace => {
            format!("an `at` expectation on rule {rule:?}, which the case expects to pass,")
        }
    };
    let why = if by == RationalesOffBy::Rule {
        format!(
            "rule {rule:?} turns its own rationale off (`rationale: false`), which wins over \
             every run setting; set the rule's `rationale: true` to turn it on"
        )
    } else {
        "rationales are off for this run (`rationales: false` in today's config, \
         LLMLINT_RATIONALES, or `--no-rationales` in llmlint.args); `llmlint.args: \
         [--rationales]` turns them on for the run, and a rule's own `rationale` setting \
         wins over it"
            .to_string()
    };
    Refusal::new(
        RefusalKind::RationalesOff,
        format!("case {name:?}: {expectation} cannot be decided, because {why}"),
    )
}

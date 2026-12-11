//! Step 1 of every case, before anything else and with no model turn: is the
//! registered commit still the one the case was registered on, in the
//! checkout's history, with the stored base as its only parent? A refusal says
//! what moved; a shallow clone's missing history is never called a rewrite.

use onevcs::history::Commit;
use onevcs::Sha;
use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::names::{CaseName, CommitId, NonBlank, RuleName};
use crate::repo::Repo;

/// What kind of refusal a [`Refusal`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RefusalKind {
    /// The commit is gone from a full clone: history was rewritten.
    CommitMissing,
    /// The commit or its base is not in a shallow clone.
    HistoryMissing,
    /// The commit is readable but not in HEAD's history.
    NotInHistory,
    /// The commit is a merge.
    MergeCommit,
    /// The stored base is not the commit's only parent.
    BaseMismatch,
    /// `register` was given something that names no commit.
    NotACommit,
    /// An expectation names a rule no config declares today.
    UnknownRule,
    /// A rationale expectation on a rule whose rationales are off.
    RationalesOff,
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

/// The sentence naming a likely counterpart, or nothing.
fn counterpart_clause(repo: &Repo, subject: Option<&str>) -> Result<String> {
    Ok(match repo.counterpart(subject)? {
        Some(found) => {
            let parent = found
                .parents
                .first()
                .map_or_else(|| "none, a root commit".to_string(), |p| p.0.clone());
            format!(
                "; its likely counterpart in today's history is {} (parent {parent}), with \
                 the same subject {:?}: register that commit instead",
                found.id.0, found.summary
            )
        }
        None => String::new(),
    })
}

/// The checks a commit must pass to be a case's commit, in order: present,
/// in HEAD's history, not a merge. `register` applies exactly these.
pub fn check_commit(
    repo: &Repo,
    commit_id: &CommitId,
    subject: Option<&NonBlank>,
    label: &str,
) -> Result<std::result::Result<Commit, Refusal>> {
    let subject = subject.map(|s| &**s);
    let Some(commit) = repo.commit(commit_id)? else {
        if repo.is_shallow()? {
            return Ok(Err(Refusal::new(
                RefusalKind::HistoryMissing,
                format!(
                    "{label}: commit {commit_id} is not in this shallow clone, so the history \
                     it needs is missing; fetch more history (`git fetch --deepen=<n>`, or \
                     `git fetch --unshallow`) and run again"
                ),
            )));
        }
        return Ok(Err(Refusal::new(
            RefusalKind::CommitMissing,
            format!(
                "{label}: commit {commit_id} is no longer in the repository, so history was \
                 rewritten{}",
                counterpart_clause(repo, subject)?
            ),
        )));
    };
    if !repo.is_ancestor(&commit.id, &repo.head.id)? {
        return Ok(Err(Refusal::new(
            RefusalKind::NotInHistory,
            format!(
                "{label}: commit {} is no longer part of the checkout's history (HEAD {}): it \
                 was reordered or rewritten out of it{}",
                commit.id.0,
                short(&repo.head.id),
                counterpart_clause(repo, subject)?
            ),
        )));
    }
    if commit.parents.len() > 1 {
        let parents: Vec<&str> = commit.parents.iter().map(|p| p.0.as_str()).collect();
        return Ok(Err(Refusal::new(
            RefusalKind::MergeCommit,
            format!(
                "{label}: commit {} is a merge (parents {}); register the commit that brought \
                 the change in on its branch, or a squash of it, instead",
                commit.id.0,
                parents.join(", ")
            ),
        )));
    }
    Ok(Ok(commit))
}

/// Step 1 for a case: [`check_commit`], then the stored base against the
/// commit's actual parents, then the base's presence.
pub fn check_case(
    repo: &Repo,
    name: &CaseName,
    commit_id: &CommitId,
    base: Option<&CommitId>,
    subject: Option<&NonBlank>,
) -> Result<std::result::Result<Commit, Refusal>> {
    let base = base.map(|b| &**b);
    let label = format!("case {name:?}");
    let commit = match check_commit(repo, commit_id, subject, &label)? {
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
                "{label}: the stored base is {} but commit {}'s actual parent is {actual}; the \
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
    if let Some(base) = base {
        if repo.commit(base)?.is_none() && repo.is_shallow()? {
            return Ok(Err(Refusal::new(
                RefusalKind::HistoryMissing,
                format!(
                    "{label}: base {base} is not in this shallow clone, so the history the \
                     case needs is missing; fetch more history (`git fetch --deepen=<n>`, or \
                     `git fetch --unshallow`) and run again"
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

/// Which setting turned a rule's rationales off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RationalesOffBy {
    /// The rule's own `rationale: false`, which wins over every run setting.
    Rule,
    /// The run's setting: today's config, the environment or `llmlint.args`.
    Run,
}

/// A refusal for a rationale expectation on a rule whose rationales are off.
pub fn rationales_off(name: &CaseName, rule: &RuleName, by: RationalesOffBy) -> Refusal {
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
        format!(
            "case {name:?}: a rationale expectation on rule {rule:?} cannot be decided, \
             because {why}"
        ),
    )
}
